//! Capture can stop and restart independently of the recognizer. The callback
//! only accepts active audio. Its clock counts samples, including queued PCM.
use super::{CaptureIssue, Update};
use crate::playback::Source;
use anyhow::Result;
use cpal::{FromSample, Sample};
use sami::Transcript;
use std::{
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};

#[derive(Default)]
struct Meter {
    frames: AtomicU64,
    peak: AtomicU32,
}

impl Meter {
    fn read(&self, rate: usize, paused: bool) -> Update {
        let elapsed = self.frames.load(Ordering::Acquire) as f64 / rate as f64;
        let level = f32::from_bits(self.peak.swap(0, Ordering::Relaxed));
        Update::Meter(if paused { 0. } else { level }, elapsed)
    }
}

#[derive(Clone)]
pub(super) struct Input {
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    meter: Arc<Meter>,
    audio: mpsc::SyncSender<Vec<f32>>,
    pub(super) errors: mpsc::Sender<anyhow::Error>,
}

impl Input {
    pub(super) fn push<T: Sample>(&self, data: &[T], channels: usize)
    where
        f32: FromSample<T>,
    {
        // Inference can still be busy with a prior block when Pause is clicked.
        if self.stop.load(Ordering::Acquire) || self.paused.load(Ordering::Acquire) {
            return;
        }
        let mut peak = 0f32;
        let mono: Vec<_> = data
            .chunks_exact(channels)
            .map(|frame| {
                let x = frame.iter().map(|&v| v.to_sample::<f32>()).sum::<f32>() / channels as f32;
                peak = peak.max(x.abs());
                x
            })
            .collect();
        let frames = mono.len();
        if self.audio.try_send(mono).is_err() {
            let _ = self.errors.send(CaptureIssue::Backlog.into());
            self.stop.store(true, Ordering::Release);
            return;
        }
        // Positive IEEE floats have the same ordering as their bit patterns.
        self.meter.peak.fetch_max(peak.to_bits(), Ordering::Relaxed);
        self.meter
            .frames
            .fetch_add(frames as u64, Ordering::Release);
    }
}

pub(super) fn run<S>(
    rate: usize,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    mut open: impl FnMut(Input) -> Result<S>,
    mut feed: impl FnMut(&[f32], bool) -> Result<Option<Transcript>>,
    mut emit: impl FnMut(Update),
) -> Result<Option<Source>> {
    let (audio, rx) = mpsc::sync_channel(2048);
    let (errors, failures) = mpsc::channel();
    let input = Input {
        stop,
        paused,
        meter: Arc::default(),
        audio,
        errors,
    };
    if input.stop.load(Ordering::Acquire) {
        return Ok(None);
    }
    let mut stream = if input.paused.load(Ordering::Acquire) {
        None
    } else {
        Some(open(input.clone())?)
    };
    emit(Update::Listening);
    if stream.is_none() {
        emit(Update::Paused(true));
    }
    let mut restarting_at = None;
    let mut last = Instant::now();
    let mut samples = Vec::new();
    let mut accept = |data: &[f32]| {
        samples.extend(data.iter().map(|&x| x.clamp(-1., 1.).to_sample::<i16>()));
        feed(data, false)
    };
    while !input.stop.load(Ordering::Acquire) {
        if let Ok(e) = failures.try_recv() {
            if restarting_at.is_some() {
                break;
            }
            return Err(e);
        }
        let pause = input.paused.load(Ordering::Acquire);
        if pause && stream.is_some() {
            // CPAL pause may be a no-op on ALSA. Releasing the stream also
            // prevents any buffered samples from the gap reaching the next take.
            drop(stream.take());
            restarting_at = None;
            emit(input.meter.read(rate, true));
            emit(Update::Paused(true));
        } else if !pause && stream.is_none() {
            // Some backends acknowledge play() before starting the device.
            // Wait for a new frame before reporting a successful restart.
            restarting_at = Some(input.meter.frames.load(Ordering::Acquire));
            let Ok(restarted) = open(input.clone()) else {
                break;
            };
            stream = Some(restarted);
        }
        if restarting_at.is_some_and(|n| input.meter.frames.load(Ordering::Acquire) > n) {
            restarting_at = None;
            last = Instant::now();
            emit(Update::Paused(false));
        }
        if stream.is_some()
            && restarting_at.is_none()
            && last.elapsed() >= Duration::from_millis(50)
            && !input.paused.load(Ordering::Acquire)
            && !input.stop.load(Ordering::Acquire)
        {
            emit(input.meter.read(rate, false));
            last = Instant::now();
        }
        if let Ok(data) = rx.recv_timeout(Duration::from_millis(25)) {
            if let Some(t) = accept(&data)? {
                emit(Update::Text(t));
            }
        }
    }
    drop(stream);
    // A restart can fail synchronously or through the error callback.
    // Either way, finish the previous audio as if the user pressed Stop.
    if restarting_at.is_some() {
        if !input.stop.load(Ordering::Acquire) {
            emit(Update::ResumeFailed);
        }
    } else if let Ok(e) = failures.try_recv() {
        return Err(e);
    }
    for data in rx.try_iter() {
        if let Some(t) = accept(&data)? {
            emit(Update::Text(t));
        }
    }
    if let Some(t) = feed(&[], true)? {
        emit(Update::Text(t));
    }
    Ok((!samples.is_empty()).then_some(Source::Recording { rate, samples }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;

    #[derive(PartialEq)]
    enum AfterPause {
        Resume,
        Stop,
        Unplug,
        AsyncError,
    }

    // Fake stream ownership and callback order, with two blocks still queued
    // when the user pauses. No device, model, or wall clock sleeps needed.
    fn scenario(action: AfterPause) -> Result<()> {
        let stop = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));
        let device = Rc::new(());
        let mut opens = 0;
        let mut pcm = vec![];
        let mut finalizations = 0;
        let mut events = vec![];
        let take = run(
            16_000,
            stop.clone(),
            paused.clone(),
            |input| {
                assert_eq!(Rc::strong_count(&device), 1);
                opens += 1;
                if opens == 1 {
                    input.push(&[0.5f32; 1600], 2);
                    input.push(&[0.25f32; 800], 1);
                    paused.store(true, Ordering::Release);
                    input.push(&[1f32; 3200], 1);
                } else {
                    assert_eq!(opens, 2);
                    if action == AfterPause::Unplug {
                        let _ = input.errors.send(anyhow::anyhow!("device gone"));
                        anyhow::bail!("cannot reopen device");
                    }
                    if action == AfterPause::AsyncError {
                        let _ = input
                            .errors
                            .send(anyhow::anyhow!("playback device unavailable"));
                        return Ok(device.clone());
                    }
                    input.push(&[-0.125f32; 1600], 1);
                    // The old peak must not escape after a restart.
                    assert!(matches!(
                        input.meter.read(16_000, false),
                        Update::Meter(0.125, 0.2)
                    ));
                }
                Ok(device.clone())
            },
            |block, finish| {
                assert_eq!(finalizations, 0);
                if finish {
                    assert!(block.is_empty());
                    finalizations += 1;
                }
                pcm.extend_from_slice(block);
                Ok(None)
            },
            |event| match event {
                Update::Listening => events.push("start"),
                Update::Meter(level, elapsed) => {
                    assert_eq!((level, elapsed), (0., 0.1));
                    events.push("frozen");
                }
                Update::Paused(true) => {
                    assert_eq!(Rc::strong_count(&device), 1);
                    events.push("pause");
                    if action == AfterPause::Stop {
                        stop.store(true, Ordering::Release);
                    } else {
                        paused.store(false, Ordering::Release);
                    }
                }
                Update::Paused(false) => {
                    assert_eq!(Rc::strong_count(&device), 2);
                    events.push("resume");
                    stop.store(true, Ordering::Release);
                }
                Update::ResumeFailed => events.push("failed"),
                _ => panic!("unexpected capture event"),
            },
        )?;
        let mut expected = vec![0.5f32; 800];
        expected.extend([0.25; 800]);
        let mut expected_events = vec!["start", "frozen", "pause"];
        match action {
            AfterPause::Resume => {
                expected.extend([-0.125; 1600]);
                expected_events.push("resume");
            }
            AfterPause::Stop => assert_eq!(opens, 1),
            AfterPause::Unplug | AfterPause::AsyncError => expected_events.push("failed"),
        }
        assert_eq!(events, expected_events);
        assert_eq!(Rc::strong_count(&device), 1);
        assert_eq!(finalizations, 1);
        assert_eq!(pcm, expected);
        let Some(Source::Recording { rate, samples }) = take else {
            panic!("missing audio");
        };
        assert_eq!(rate, 16_000);
        assert_eq!(
            samples,
            expected
                .iter()
                .map(|x| x.to_sample::<i16>())
                .collect::<Vec<_>>()
        );
        Ok(())
    }

    #[test]
    fn pause_excludes_gap_and_resumes_one_session() -> Result<()> {
        scenario(AfterPause::Resume)
    }
    #[test]
    fn stop_while_paused_drains_queued_audio() -> Result<()> {
        scenario(AfterPause::Stop)
    }
    #[test]
    fn failed_restart_retains_audio() -> Result<()> {
        scenario(AfterPause::Unplug)
    }
    #[test]
    fn async_restart_error_retains_audio() -> Result<()> {
        scenario(AfterPause::AsyncError)
    }
}
