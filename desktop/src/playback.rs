//! Local playback. A single worker owns the decoder and output device. The
//! device callback consumes bounded PCM and never opens a file or calls the UI.
use crate::audio::Reader;
use anyhow::{bail, ensure, Context, Result};
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    FromSample, Sample, SampleFormat, SizedSample,
};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    fmt,
    path::PathBuf,
    sync::{mpsc, Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

pub enum Source {
    File(PathBuf),
    Recording { rate: usize, samples: Vec<i16> },
}

impl fmt::Debug for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::File(_) => "File",
            Self::Recording { .. } => "Recording",
        })
    }
}

impl Source {
    fn duration(&self) -> Result<Option<f64>> {
        match self {
            Self::File(path) => Ok(Reader::open(path)?.duration),
            Self::Recording { rate, samples } => Ok(Some(samples.len() as f64 / *rate as f64)),
        }
    }
}

enum Command {
    Load(u64, Option<Source>),
    Play(Option<f64>),
    Pause,
    Seek(f64),
    Stop,
}

pub struct Player {
    commands: mpsc::Sender<Command>,
    id: u64,
}

impl Player {
    pub fn new(emit: impl Fn(Value) + Send + 'static) -> Self {
        let (commands, rx) = mpsc::channel();
        // Closing the last sender stops the worker and releases the stream.
        thread::spawn(move || {
            let mut state = State::default();
            let mut last = Instant::now();
            loop {
                let command = if state.output.is_some() {
                    match rx.recv_timeout(Duration::from_millis(8)) {
                        Ok(cmd) => Some(cmd),
                        Err(mpsc::RecvTimeoutError::Timeout) => None,
                        Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    }
                } else {
                    let Ok(cmd) = rx.recv() else { return };
                    Some(cmd)
                };
                let urgent = command.is_some();
                let err = state.update(command).err();
                if err.is_some() {
                    state.output = None;
                }
                if urgent || state.output.is_none() || last.elapsed() >= Duration::from_millis(45) {
                    emit(json!({
                        "event":"playback", "source":state.id, "playing":state.output.is_some(),
                        "position":state.position,"duration":state.duration,"ended":state.ended,
                        "error":err.map(|e|format!("{e:#}"))
                    }));
                    last = Instant::now();
                }
            }
        });
        Self { commands, id: 0 }
    }

    pub fn load(&mut self, source: Option<Source>) -> u64 {
        self.id += 1;
        let _ = self.commands.send(Command::Load(self.id, source));
        self.id
    }

    pub fn play(&self, from: Option<f64>) {
        let _ = self.commands.send(Command::Play(from));
    }

    pub fn pause(&self) {
        let _ = self.commands.send(Command::Pause);
    }

    pub fn seek(&self, seconds: f64) {
        let _ = self.commands.send(Command::Seek(seconds));
    }

    pub fn stop(&self) {
        let _ = self.commands.send(Command::Stop);
    }
}

#[derive(Default)]
struct State {
    id: u64,
    source: Option<Source>,
    duration: Option<f64>,
    position: f64,
    ended: bool,
    output: Option<Output>,
}

impl State {
    fn update(&mut self, command: Option<Command>) -> Result<()> {
        if let Some(cmd) = command {
            let playing = self.output.is_some();
            if let Some(output) = self.output.take() {
                self.position = output.position();
            }
            let (seconds, resume) = match cmd {
                Command::Load(id, source) => {
                    *self = Self {
                        id,
                        source,
                        ..Self::default()
                    };
                    if let Some(source) = &self.source {
                        self.duration = source.duration()?;
                    }
                    return Ok(());
                }
                Command::Pause => return Ok(()),
                Command::Stop => (0., false),
                Command::Seek(seconds) => (seconds, playing),
                Command::Play(from) => (
                    from.unwrap_or(if self.ended { 0. } else { self.position }),
                    true,
                ),
            };
            self.position = seconds.clamp(0., self.duration.unwrap_or(f64::MAX));
            self.ended = self.duration.is_some_and(|end| self.position >= end);
            if resume && !self.ended {
                if let Some(source) = &self.source {
                    self.output = Some(Output::start(source, self.position)?);
                }
            }
        }
        if let (Some(output), Some(source)) = (&mut self.output, &self.source) {
            let drained = output.pump(source)?;
            self.position = output.position();
            if drained {
                self.output = None;
                self.ended = true;
                self.duration = Some(self.position);
            }
        }
        Ok(())
    }
}

struct Output {
    stream: cpal::Stream,
    queue: Arc<Mutex<Queue>>,
    errors: mpsc::Receiver<cpal::StreamError>,
    reader: Option<Reader>,
    skip: f64,
    cursor: usize,
    start: f64,
    rate: usize,
    started: bool,
}

impl Output {
    fn start(source: &Source, start: f64) -> Result<Self> {
        let mut skip = start;
        let mut cursor = 0;
        let reader = match source {
            Source::File(path) => {
                let mut file = Reader::open(path)?;
                if start > 0.2 {
                    // Start decoding a little early to restore codec history.
                    match file.seek(start - 0.2) {
                        Ok(actual) if actual <= start => skip -= actual,
                        _ => file = Reader::open(path)?,
                    }
                }
                Some(file)
            }
            Source::Recording { rate, .. } => {
                cursor = (start * *rate as f64).round() as usize;
                None
            }
        };
        let device = cpal::default_host()
            .default_output_device()
            .context("No audio output device")?;
        let config = device.default_output_config()?;
        let rate = config.sample_rate().0 as usize;
        let channels = config.channels() as usize;
        ensure!(rate > 0 && channels > 0, "Invalid audio output format");
        let queue = Arc::new(Mutex::new(Queue::default()));
        let (tx, errors) = mpsc::channel();
        let data = queue.clone();
        let fail = move |error| {
            let _ = tx.send(error);
        };
        macro_rules! output {
            ($sample:ty) => {
                device.build_output_stream(
                    &config.config(),
                    move |buf: &mut [$sample], info| {
                        let stamp = info.timestamp();
                        let latency = stamp
                            .playback
                            .duration_since(&stamp.callback)
                            .unwrap_or_default();
                        if let Ok(mut q) = data.try_lock() {
                            q.render(
                                buf,
                                channels,
                                rate,
                                (latency.as_secs_f64() * rate as f64).round() as u64,
                            );
                        } else {
                            buf.fill(<$sample>::EQUILIBRIUM);
                        }
                    },
                    fail,
                    None,
                )?
            };
        }
        let stream = match config.sample_format() {
            SampleFormat::F32 => output!(f32),
            SampleFormat::F64 => output!(f64),
            SampleFormat::I8 => output!(i8),
            SampleFormat::I16 => output!(i16),
            SampleFormat::I24 => output!(cpal::I24),
            SampleFormat::I32 => output!(i32),
            SampleFormat::I64 => output!(i64),
            SampleFormat::U8 => output!(u8),
            SampleFormat::U16 => output!(u16),
            SampleFormat::U32 => output!(u32),
            SampleFormat::U64 => output!(u64),
            other => bail!("Unsupported audio output format {other}"),
        };
        Ok(Self {
            stream,
            queue,
            errors,
            reader,
            skip,
            cursor,
            start,
            rate,
            started: false,
        })
    }

    fn position(&self) -> f64 {
        self.start + self.queue.lock().unwrap().audible as f64 / self.rate as f64
    }

    fn pump(&mut self, source: &Source) -> Result<bool> {
        if let Ok(err) = self.errors.try_recv() {
            return Err(err.into());
        }
        // Keep roughly a quarter second buffered. Check commands frequently
        // even when an unindexed container has to decode from the beginning.
        let since = Instant::now();
        while since.elapsed() < Duration::from_millis(8) {
            {
                let q = self.queue.lock().unwrap();
                if q.eof || q.samples.len() > q.rate / 4 {
                    break;
                }
            }
            match source {
                Source::File(_) => {
                    let Some((rate, samples)) = self.reader.as_mut().unwrap().next()? else {
                        self.queue.lock().unwrap().eof = true;
                        break;
                    };
                    ensure!((8000..=384000).contains(&rate), "Unsupported sample rate");
                    let discard = ((self.skip * rate as f64).round() as usize).min(samples.len());
                    self.skip -= discard as f64 / rate as f64;
                    let mut q = self.queue.lock().unwrap();
                    q.rate = rate;
                    q.samples.extend(&samples[discard..]);
                }
                Source::Recording { rate, samples } => {
                    let end = (self.cursor + 4096).min(samples.len());
                    let mut q = self.queue.lock().unwrap();
                    q.rate = *rate;
                    q.samples.extend(
                        samples[self.cursor..end]
                            .iter()
                            .map(|s| s.to_sample::<f32>()),
                    );
                    q.eof = end == samples.len();
                    self.cursor = end;
                }
            }
        }
        let q = self.queue.lock().unwrap();
        let empty = q.samples.is_empty();
        let drained = q.eof && empty && q.audible == q.submitted;
        drop(q);
        if !self.started && !empty {
            self.stream.play()?;
            self.started = true;
        }
        Ok(drained)
    }
}

#[derive(Default)]
struct Queue {
    samples: VecDeque<f32>,
    rate: usize,
    phase: usize,
    eof: bool,
    submitted: u64,
    audible: u64,
    silence: u64,
}

impl Queue {
    // Advance on output frames, not wall time. Silence inserted when waiting for
    // input must neither advance the transcript nor truncate the last buffer.
    fn render<T: SizedSample + FromSample<f32>>(
        &mut self,
        buf: &mut [T],
        channels: usize,
        rate: usize,
        delay: u64,
    ) {
        self.audible = self.audible.max(
            self.submitted
                .saturating_sub(delay.saturating_sub(self.silence)),
        );
        for frame in buf.chunks_mut(channels) {
            let step = (self.phase + self.rate) / rate;
            if self.samples.is_empty() || (!self.eof && self.samples.len() < step.max(2)) {
                frame.fill(T::EQUILIBRIUM);
                self.silence += 1;
                continue;
            }
            let a = self.samples[0];
            let b = self.samples.get(1).copied().unwrap_or(a);
            let mono = a + (b - a) * self.phase as f32 / rate as f32;
            frame.fill(T::from_sample(mono.clamp(-1., 1.)));
            self.phase = (self.phase + self.rate) % rate;
            for _ in 0..step {
                self.samples.pop_front();
            }
            self.submitted += 1;
            self.silence = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write};

    struct Wav(PathBuf);
    impl Wav {
        // Exactly one second of mono PCM, with no external fixtures.
        fn new(name: &str, values: impl Fn(i16) -> i16) -> Result<Self> {
            let path =
                std::env::temp_dir().join(format!("scribe-{name}-{}.wav", std::process::id()));
            let mut file = fs::File::create_new(&path)?;
            file.write_all(b"RIFF\x24\x7d\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x80\x3e\x00\x00\x00\x7d\x00\x00\x02\x00\x10\x00data\x00\x7d\x00\x00")?;
            let pcm: Vec<_> = (0..16000).flat_map(|x| values(x).to_le_bytes()).collect();
            file.write_all(&pcm)?;
            Ok(Self(path))
        }
    }
    impl Drop for Wav {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    #[test]
    fn waveform_seek_and_replacement() -> Result<()> {
        let wav = Wav::new("seek", |n| n)?;
        let mut reader = Reader::open(&wav.0)?;
        assert_eq!(reader.duration, Some(1.));
        let offset = reader.seek(0.61)?;
        let (hz, samples) = reader.next()?.unwrap();
        assert_eq!(hz, 16000);
        assert!(offset <= 0.61);
        assert_eq!(
            samples[0].to_sample::<i16>(),
            (offset * hz as f64).round() as i16
        );
        let mut state = State::default();
        state.update(Some(Command::Load(1, Some(Source::File(wav.0.clone())))))?;
        state.update(Some(Command::Seek(0.73)))?;
        assert_eq!(state.position, 0.73);
        assert!(state.output.is_none());
        state.update(Some(Command::Load(2, None)))?;
        assert_eq!(state.position, 0.);
        assert_eq!(state.duration, None);
        assert!(state.source.is_none());
        Ok(())
    }

    #[test]
    fn stereo_rate_conversion_and_drain() {
        for rate in [8000, 16000, 22050, 44100, 48000, 96000] {
            let mut queue = Queue {
                samples: vec![0.5; rate].into(),
                rate,
                eof: true,
                ..Queue::default()
            };
            let mut buf = [0i16; 512];
            for _ in 0..188 {
                queue.render(&mut buf, 2, 48000, 256);
                assert!(buf.chunks_exact(2).all(|c| c[0] == c[1]));
                assert_eq!(buf[0], 16384);
            }
            assert_eq!(queue.submitted, 48000);
            assert!(queue.audible < queue.submitted);
            for _ in 0..2 {
                queue.render(&mut buf, 2, 48000, 256);
                assert!(buf.iter().all(|&s| s == 0));
            }
            assert_eq!(queue.audible, 48000);
        }
    }

    #[test]
    #[ignore = "requires an audio output device; plays only synthetic digital silence"]
    fn silent_output() -> Result<()> {
        let wav = Wav::new("silent", |_| 0)?;
        let (tx, rx) = mpsc::channel();
        let mut player = Player::new(move |event| {
            let _ = tx.send(event);
        });
        let wait = |id: u64, wanted: fn(&Value) -> bool| -> Result<Value> {
            let deadline = Instant::now() + Duration::from_secs(8);
            loop {
                let event = rx.recv_timeout(deadline.saturating_duration_since(Instant::now()))?;
                if event["source"] != id {
                    continue;
                }
                ensure!(event["error"].is_null(), "{event}");
                if wanted(&event) {
                    return Ok(event);
                }
            }
        };
        for source in [
            Source::File(wav.0.clone()),
            Source::Recording {
                rate: 16000,
                samples: vec![0; 16000],
            },
        ] {
            let id = player.load(Some(source));
            wait(id, |ev| ev["duration"] == 1.)?;
            player.play(Some(0.2));
            wait(id, |ev| {
                ev["playing"] == true && ev["position"].as_f64().unwrap() >= 0.3
            })?;
            player.pause();
            let paused = wait(id, |ev| ev["playing"] == false)?;
            assert!(paused["position"].as_f64().unwrap() < 1.);
            player.play(None);
            let resumed = wait(id, |ev| ev["playing"] == true)?;
            assert_eq!(paused["position"], resumed["position"]);
            player.seek(0.75);
            wait(id, |ev| ev["playing"] == true && ev["position"] == 0.75)?;
            let end = wait(id, |ev| ev["ended"] == true)?;
            assert!((end["position"].as_f64().unwrap() - 1.).abs() < 0.001);
            player.play(None);
            wait(id, |ev| ev["playing"] == true && ev["position"] == 0.)?;
            player.stop();
            wait(id, |ev| ev["playing"] == false && ev["position"] == 0.)?;
        }
        Ok(())
    }
}
