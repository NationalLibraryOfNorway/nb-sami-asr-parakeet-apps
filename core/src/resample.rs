// Streaming windowed-sinc resampler. Keep the fractional cursor in integer
// units so that arbitrary microphone callback boundaries never shift word times.
use super::RATE;
use std::f64::consts::PI;

pub struct Resampler {
    pub rate: usize,
    buffer: Vec<f32>,
    cursor: usize,
    half: usize,
    kernels: Vec<Vec<f32>>,
}

impl Resampler {
    pub fn new(rate: usize) -> Self {
        let scale = (rate as f64 / RATE as f64).max(1.0);
        let half = (10.0 * scale).ceil() as usize;
        let cutoff = 0.94 / scale;
        let phases = if rate.is_multiple_of(RATE) { 1 } else { 512 };
        let kernels = (0..phases)
            .map(|p| {
                let frac = p as f64 / phases as f64;
                let mut k: Vec<_> = (0..2 * half)
                    .map(|j| {
                        let x = j as f64 - (half - 1) as f64 - frac;
                        let window = 0.5 + 0.5 * (PI * x / half as f64).cos();
                        let sinc = if x == 0.0 {
                            cutoff
                        } else {
                            (PI * cutoff * x).sin() / (PI * x)
                        };
                        (window * sinc) as f32
                    })
                    .collect();
                let gain: f32 = k.iter().sum();
                k.iter_mut().for_each(|v| *v /= gain);
                k
            })
            .collect();
        Self {
            rate,
            buffer: vec![0.; half - 1],
            cursor: 0,
            half,
            kernels,
        }
    }

    pub fn push(&mut self, audio: &[f32], finish: bool) -> Vec<f32> {
        let clean = audio
            .iter()
            .map(|&v| if v.is_finite() { v.clamp(-1., 1.) } else { 0. });
        if self.rate == RATE {
            return clean.collect();
        }
        self.buffer.extend(clean);
        if finish {
            self.buffer.resize(self.buffer.len() + self.half, 0.);
        }
        let mut out = Vec::with_capacity(audio.len() * RATE / self.rate + 32);
        while self.cursor / RATE + 2 * self.half <= self.buffer.len() {
            let i = self.cursor / RATE;
            let k = &self.kernels[(self.cursor % RATE) * self.kernels.len() / RATE];
            out.push(self.buffer[i..].iter().zip(k).map(|(x, w)| x * w).sum());
            self.cursor += self.rate;
        }
        self.buffer.drain(..self.cursor / RATE);
        self.cursor %= RATE;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partition_invariant() {
        for rate in [8000, 16000, 22050, 44100, 48000, 96000] {
            let input: Vec<f32> = (0..rate).map(|i| (i as f32 * 0.1).sin()).collect();
            let once = Resampler::new(rate).push(&input, true);
            let mut src = Resampler::new(rate);
            let mut many = vec![];
            for chunk in input.chunks(127) {
                many.extend(src.push(chunk, false));
            }
            many.extend(src.push(&[], true));
            assert_eq!(many.len(), RATE);
            assert_eq!(many, once);
        }
    }

    #[test]
    fn suppresses_aliases() {
        let signal: Vec<f32> = (0..4800)
            .map(|i| (i as f32 * std::f32::consts::FRAC_PI_2).sin())
            .collect();
        let out = Resampler::new(48000).push(&signal, true);
        assert!(out[20..1580].iter().all(|v| v.abs() < 0.01));
    }
}
