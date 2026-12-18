//! Continue a finalized recording without changing its sample clock or PCM.
use crate::playback::Source;
use anyhow::{bail, ensure, Context, Result};
use std::f64::consts::PI;

pub fn append_recording(previous: &Source, take: Source) -> Result<Source> {
    let (
        Source::Recording { rate, samples },
        Source::Recording {
            rate: input_rate,
            samples: input,
        },
    ) = (previous, take)
    else {
        bail!("Only microphone recordings can be joined");
    };
    let rate = *rate;
    ensure!(
        (8000..=384000).contains(&rate) && (8000..=384000).contains(&input_rate),
        "Unsupported microphone sample rate"
    );
    ensure!(
        !samples.is_empty() && !input.is_empty(),
        "Empty microphone recording"
    );
    // Round the new duration once, even for a fractional ratio such as 48/44.1.
    let frames = (input.len() as u128 * rate as u128 + input_rate as u128 / 2) / input_rate as u128;
    let frames = usize::try_from(frames.max(1))?;
    let mut joined = Vec::new();
    joined.try_reserve_exact(
        samples
            .len()
            .checked_add(frames)
            .context("Recording too long")?,
    )?;
    joined.extend_from_slice(samples);
    if rate == input_rate {
        joined.extend_from_slice(&input);
    } else {
        convert(&input, input_rate, &mut joined, rate, frames);
    }
    Ok(Source::Recording {
        rate,
        samples: joined,
    })
}

// A windowed sinc suppresses frequencies above the new Nyquist limit when
// switching microphones. Repeat edge values so a constant signal stays flat.
fn convert(input: &[i16], from: usize, out: &mut Vec<i16>, to: usize, frames: usize) {
    let scale = (from as f64 / to as f64).max(1.);
    let radius = (10. * scale).ceil() as usize;
    let cutoff = 0.94 / scale;
    let phases = if from.is_multiple_of(to) { 1 } else { 512 };
    let kernels: Vec<_> = (0..phases)
        .map(|p| {
            let fraction = p as f64 / phases as f64;
            let mut kernel: Vec<_> = (0..2 * radius)
                .map(|tap| {
                    let x = PI * (tap as f64 - (radius - 1) as f64 - fraction);
                    let sinc = if x == 0. {
                        cutoff
                    } else {
                        (x * cutoff).sin() / x
                    };
                    (sinc * (1. + (x / radius as f64).cos())) as f32
                })
                .collect();
            let sum: f32 = kernel.iter().sum();
            kernel.iter_mut().for_each(|weight| *weight /= sum);
            kernel
        })
        .collect();
    let (mut index, mut phase) = (0, 0);
    for _ in 0..frames {
        let kernel = &kernels[phase * phases / to];
        let value: f32 = kernel
            .iter()
            .enumerate()
            .map(|(i, weight)| {
                let pos = (index + i).saturating_sub(radius - 1).min(input.len() - 1);
                input[pos] as f32 * weight
            })
            .sum();
        out.push(value.round() as i16);
        phase += from;
        index += phase / to;
        phase %= to;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn recording(rate: usize, samples: &[i16]) -> Source {
        Source::Recording {
            rate,
            samples: samples.to_vec(),
        }
    }

    #[test]
    fn same_rate_join_preserves_every_sample_and_trailing_silence() -> Result<()> {
        let before = recording(48_000, &[i16::MIN, 17, 0, 0]);
        let after = recording(48_000, &[i16::MAX, -123]);
        let Source::Recording { rate, samples } = append_recording(&before, after)? else {
            unreachable!()
        };
        assert_eq!(rate, 48_000);
        assert_eq!(samples, [i16::MIN, 17, 0, 0, i16::MAX, -123]);
        Ok(())
    }

    #[test]
    fn changed_input_rate_preserves_prefix_and_duration() -> Result<()> {
        for (rate, input_rate) in [
            (16_000, 48_000),
            (44_100, 48_000),
            (48_000, 44_100),
            (48_000, 8_000),
        ] {
            let first = [i16::MIN, -25, i16::MAX, 0];
            let before = recording(rate, &first);
            let frames = input_rate / 3 + 17;
            let take = recording(input_rate, &vec![1234; frames]);
            let Source::Recording { rate: out, samples } = append_recording(&before, take)? else {
                unreachable!()
            };
            assert_eq!(out, rate);
            let (prefix, tail) = samples.split_at(first.len());
            assert_eq!(prefix, first);
            assert!(tail.iter().all(|&x| x == 1234));
            let exact = frames as f64 / input_rate as f64 * rate as f64;
            assert!((tail.len() as f64 - exact).abs() <= 0.5);
        }
        Ok(())
    }

    #[test]
    fn downsampling_filters_out_of_band_audio() -> Result<()> {
        // A 12 kHz tone sampled at 48 kHz must not fold into speech at 4 kHz.
        let tone = [0, 16_000, 0, -16_000].repeat(1200);
        let joined = append_recording(&recording(16_000, &[1]), recording(48_000, &tone))?;
        let Source::Recording { samples, .. } = joined else {
            unreachable!()
        };
        assert!(samples[21..1581].iter().all(|x| x.unsigned_abs() < 160));
        Ok(())
    }

    #[test]
    fn invalid_take_leaves_the_original_available() {
        let prior = recording(16_000, &[2, -3]);
        assert!(append_recording(&prior, recording(0, &[1])).is_err());
        assert!(append_recording(&prior, recording(16_000, &[])).is_err());
        assert!(append_recording(&prior, Source::File("input.wav".into())).is_err());
        assert!(matches!(prior, Source::Recording { samples, .. } if samples == [2, -3]));
    }
}
