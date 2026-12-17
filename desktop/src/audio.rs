use anyhow::{bail, ensure, Context, Result};
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    Sample, SampleFormat,
};
use sami::{Session, Transcript};
use std::{
    fs::File,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
use symphonia::core::{
    audio::SampleBuffer,
    codecs::Decoder,
    errors::Error,
    formats::{FormatReader, SeekMode, SeekTo},
    io::MediaSourceStream,
    probe::Hint,
    units::TimeBase,
};

pub enum Update {
    Text(Transcript),
    FileProgress(f64, Option<f64>),
    Listening,
    Meter(f32),
}

// Keep playback and recognition on the same track and decoded sample timeline.
pub struct Reader {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn Decoder>,
    id: u32,
    timebase: Option<TimeBase>,
    start: u64,
    pub duration: Option<f64>,
}

impl Reader {
    pub fn open(path: &Path) -> Result<Self> {
        let source = MediaSourceStream::new(
            Box::new(File::open(path).context("Could not open this audio file")?),
            Default::default(),
        );
        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }
        let format = symphonia::default::get_probe()
            .format(&hint, source, &Default::default(), &Default::default())
            .context("Unsupported audio. Try WAV, MP3, M4A or FLAC")?
            .format;
        let (track, decoder) = format
            .tracks()
            .iter()
            .find_map(|track| {
                symphonia::default::get_codecs()
                    .make(&track.codec_params, &Default::default())
                    .ok()
                    .map(|decoder| (track, decoder))
            })
            .context("No supported audio track. Try a PCM WAV file")?;
        let params = &track.codec_params;
        let timebase = params
            .time_base
            .filter(|t| t.numer > 0 && t.denom > 0)
            .or_else(|| {
                params
                    .sample_rate
                    .filter(|r| *r > 0)
                    .map(|r| TimeBase::new(1, r))
            });
        let duration = timebase
            .zip(params.n_frames.filter(|n| *n > 0))
            .map(|(tb, n)| {
                let time = tb.calc_time(n);
                time.seconds as f64 + time.frac
            });
        Ok(Self {
            id: track.id,
            start: params.start_ts,
            format,
            decoder,
            timebase,
            duration,
        })
    }

    // Seek to a packet before the target, allowing codec preroll. The caller
    // discards the remaining samples. Unindexed formats can decode from zero.
    pub fn seek(&mut self, seconds: f64) -> Result<f64> {
        let tb = self.timebase.context("Missing track timebase")?;
        let ts = tb.calc_timestamp(seconds.into()).saturating_add(self.start);
        let hit = self.format.seek(
            SeekMode::Accurate,
            SeekTo::TimeStamp {
                track_id: self.id,
                ts,
            },
        )?;
        self.decoder.reset();
        let actual = tb.calc_time(hit.actual_ts.saturating_sub(self.start));
        Ok(actual.seconds as f64 + actual.frac)
    }

    pub fn next(&mut self) -> Result<Option<(usize, Vec<f32>)>> {
        let packet = loop {
            match self.format.next_packet() {
                Ok(p) if p.track_id() == self.id => break p,
                Ok(_) => continue,
                Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                    return Ok(None)
                }
                Err(e) => return Err(e.into()),
            }
        };
        let decoded = self
            .decoder
            .decode(&packet)
            .context("Could not decode audio data")?;
        let spec = *decoded.spec();
        let rate = spec.rate as usize;
        let channels = spec.channels.count();
        ensure!(channels > 0 && rate > 0, "Invalid audio format");
        let mut buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        buf.copy_interleaved_ref(decoded);
        let mono = buf
            .samples()
            .chunks_exact(channels)
            .map(|c| c.iter().sum::<f32>() / channels as f32)
            .collect();
        Ok(Some((rate, mono)))
    }
}

pub fn file(
    path: &Path,
    engine: &mut Session,
    stop: &AtomicBool,
    mut emit: impl FnMut(Update),
) -> Result<()> {
    let mut reader = Reader::open(path)?;
    let mut count = 0u64;
    let mut rate = 0;
    let mut last_time = Instant::now();
    loop {
        if stop.load(Ordering::Acquire) {
            return Ok(());
        }
        let Some((sample_rate, mono)) = reader.next()? else {
            break;
        };
        rate = sample_rate;
        for block in mono.chunks(rate) {
            count += block.len() as u64;
            if let Some(t) = engine.feed(block, rate, false)? {
                emit(Update::Text(t))
            }
            if last_time.elapsed().as_millis() > 150 || count == block.len() as u64 {
                emit(Update::FileProgress(
                    count as f64 / rate as f64,
                    reader.duration,
                ));
                last_time = Instant::now();
            }
        }
    }
    ensure!(count > 0, "This file has no audio samples");
    if let Some(t) = engine.feed(&[], rate, true)? {
        emit(Update::Text(t))
    }
    emit(Update::FileProgress(
        count as f64 / rate as f64,
        Some(count as f64 / rate as f64),
    ));
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn input_devices(host: &cpal::Host) -> Result<impl Iterator<Item = cpal::Device>> {
    Ok(host.input_devices()?)
}

#[cfg(target_os = "macos")]
fn input_devices(host: &cpal::Host) -> Result<impl Iterator<Item = cpal::Device>> {
    extern "C" {
        fn scribe_audio_devices(ids: *mut u32, capacity: u32) -> u32;
        fn scribe_has_input(device: u32) -> i32;
    }
    fn snapshot() -> Vec<u32> {
        let mut ids = vec![0; 1024];
        // CoreAudio writes at most capacity AudioDeviceIDs into our buffer.
        let count = unsafe { scribe_audio_devices(ids.as_mut_ptr(), ids.len() as u32) };
        ids.truncate(count as usize);
        ids
    }

    // CPAL 0.16's devices() snapshots kAudioHardwarePropertyDevices in HAL
    // order. Its input_devices() opens an AudioUnit on each candidate. Match
    // by position (input and output names can coincide), rejecting hot-plug
    // changes around CPAL's snapshot. Keep CPAL's own names for selection.
    let ids = snapshot();
    ensure!(!ids.is_empty(), "No audio devices available");
    let devices = host.devices()?;
    ensure!(ids == snapshot(), "Audio devices changed. Try again.");
    Ok(devices
        .zip(ids)
        .filter_map(|(device, id)| (unsafe { scribe_has_input(id) } != 0).then_some(device)))
}

pub fn devices() -> Vec<String> {
    input_devices(&cpal::default_host())
        .into_iter()
        .flatten()
        .filter_map(|d| d.name().ok())
        .collect()
}

#[derive(Debug)]
pub enum CaptureIssue {
    #[cfg(target_os = "macos")]
    Permission,
    Backlog,
}

impl CaptureIssue {
    pub fn key(&self) -> &'static str {
        match self {
            #[cfg(target_os = "macos")]
            Self::Permission => "micPermission",
            Self::Backlog => "backlog",
        }
    }
}

impl std::fmt::Display for CaptureIssue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            #[cfg(target_os = "macos")]
            Self::Permission => {
                "Allow Sámi Scribe in System Settings → Privacy & Security → Microphone."
            }
            Self::Backlog => "Audio processing fell behind. Try disabling speaker labels.",
        })
    }
}

impl std::error::Error for CaptureIssue {}

pub fn record(
    device: Option<&str>,
    engine: &mut Session,
    stop: Arc<AtomicBool>,
    mut emit: impl FnMut(Update),
) -> Result<Option<crate::playback::Source>> {
    #[cfg(target_os = "macos")]
    {
        extern "C" {
            fn request_microphone() -> i32;
        }
        ensure!(
            unsafe { request_microphone() } == 1,
            CaptureIssue::Permission
        );
    }
    if stop.load(Ordering::Acquire) {
        return Ok(None);
    }
    let host = cpal::default_host();
    let mic = match device.filter(|d| !d.is_empty()) {
        Some(name) => input_devices(&host)?.find(|d| d.name().as_deref().ok() == Some(name)),
        None => host.default_input_device(),
    }
    .context("Microphone unavailable. Connect a microphone or choose another input.")?;
    let supported = mic
        .default_input_config()
        .context("Cannot access the microphone. Check microphone permissions.")?;
    let rate = supported.sample_rate().0 as usize;
    let channels = supported.channels() as usize;
    let (tx, rx) = mpsc::sync_channel::<Vec<f32>>(2048);
    let (error_tx, errors) = mpsc::channel::<anyhow::Error>();
    let failed = error_tx.clone();
    let on_error = move |e: cpal::StreamError| {
        let _ = failed.send(e.into());
    };
    let stopped = stop.clone();
    let send = move |mono: Vec<f32>| {
        if stopped.load(Ordering::Acquire) {
            return;
        }
        if tx.try_send(mono).is_err() {
            let _ = error_tx.send(CaptureIssue::Backlog.into());
            stopped.store(true, Ordering::Release);
        }
    };
    macro_rules! input {
        ($sample:ty) => {
            mic.build_input_stream(
                &supported.config(),
                move |data: &[$sample], _| {
                    send(
                        data.chunks_exact(channels)
                            .map(|c| {
                                c.iter().map(|&v| v.to_sample::<f32>()).sum::<f32>()
                                    / channels as f32
                            })
                            .collect(),
                    )
                },
                on_error,
                None,
            )?
        };
    }
    let stream = match supported.sample_format() {
        SampleFormat::F32 => input!(f32),
        SampleFormat::F64 => input!(f64),
        SampleFormat::I8 => input!(i8),
        SampleFormat::I16 => input!(i16),
        SampleFormat::I32 => input!(i32),
        SampleFormat::U8 => input!(u8),
        SampleFormat::U16 => input!(u16),
        SampleFormat::U32 => input!(u32),
        other => {
            bail!("This microphone uses the unsupported format {other}. Choose a different input.")
        }
    };
    stream.play().context("Cannot start the microphone")?;
    emit(Update::Listening);
    let mut last = Instant::now();
    let mut peak = 0f32;
    // Keep only the samples actually fed into this session. Conversion and
    // allocation happen off the real-time input callback, never on disk.
    let mut recording = Vec::new();
    let mut feed = |data: &[f32]| -> Result<_> {
        recording.extend(data.iter().map(|&x| x.clamp(-1., 1.).to_sample::<i16>()));
        engine.feed(data, rate, false)
    };
    while !stop.load(Ordering::Acquire) {
        if let Ok(e) = errors.try_recv() {
            return Err(e);
        }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(data) => {
                for x in &data {
                    peak = peak.max(x.abs())
                }
                if last.elapsed().as_millis() >= 50 {
                    emit(Update::Meter(peak));
                    peak = 0.;
                    last = Instant::now();
                }
                if let Some(t) = feed(&data)? {
                    emit(Update::Text(t))
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => bail!("Microphone disconnected"),
            _ => (),
        }
    }
    drop(stream);
    // Stop taking new samples, then drain everything already captured.
    if let Ok(e) = errors.try_recv() {
        return Err(e);
    }
    for data in rx.try_iter() {
        if let Some(t) = feed(&data)? {
            emit(Update::Text(t))
        }
    }
    if let Some(t) = engine.feed(&[], rate, true)? {
        emit(Update::Text(t))
    }
    Ok(
        (!recording.is_empty()).then_some(crate::playback::Source::Recording {
            rate,
            samples: recording,
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    // This requires real weights and two speakers. Keep recordings out of Git.
    #[test]
    #[ignore = "set SAMI_TEST_AUDIO and prepare both models first"]
    fn two_speaker_recording() -> Result<()> {
        let path = std::env::var_os("SAMI_TEST_AUDIO").context("Set SAMI_TEST_AUDIO")?;
        for (live, diar) in [(false, false), (false, true), (true, true)] {
            let mut session = crate::engine(diar, live)?;
            let mut result = None;
            let mut provisional = false;
            let mut duration = 0.;
            file(
                Path::new(&path),
                &mut session,
                &AtomicBool::new(false),
                |ev| match ev {
                    Update::Text(t) => {
                        provisional |= t.segments.iter().any(|s| s.partial);
                        result = Some(t);
                    }
                    Update::FileProgress(pos, _) => duration = pos,
                    _ => (),
                },
            )?;
            let segments = result.unwrap().segments;
            assert!(!segments.is_empty());
            if live {
                assert!(provisional)
            }
            let mut speakers = BTreeSet::new();
            let mut start = 0.;
            for s in &segments {
                assert!(s.start >= start && s.end >= s.start && s.end <= duration + 0.001);
                assert!(!s.partial && !s.text.is_empty());
                if s.speaker != 0 {
                    speakers.insert(s.speaker);
                }
                start = s.start;
            }
            if diar {
                assert!(speakers.len() >= 2)
            } else {
                assert!(speakers.is_empty())
            }
        }
        Ok(())
    }
}
