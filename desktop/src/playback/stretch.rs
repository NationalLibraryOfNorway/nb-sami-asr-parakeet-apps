//! Streaming waveform similarity overlap-add (WSOLA) for mono speech.
//! The nominal input position follows the output clock, independently of
//! local alignment choices. Seeking or changing speed starts a new stream.

pub(super) struct Stretch {
    pub rate: usize,
    speed: f64,
    hop: usize,
    radius: usize,
    fade: Vec<f32>,
    input: Vec<f32>,
    output: Vec<f32>,
    overlap: Vec<f32>,
    base: usize,
    written: usize,
}

impl Stretch {
    pub fn new(rate: usize, speed: f64) -> Self {
        // Emit 20 ms at a time. Search ±8 ms for the best match to the
        // previous grain's 12 ms tail. At 2× we need 40 ms of lookahead.
        let hop = rate / 50;
        let radius = rate * 8 / 1000;
        let fade = (0..hop - radius)
            .map(|i| {
                let t = (i + 1) as f32 / (hop - radius + 1) as f32;
                0.5 - 0.5 * (std::f32::consts::PI * t).cos()
            })
            .collect();
        Self {
            rate,
            speed,
            hop,
            radius,
            fade,
            input: Vec::new(),
            output: Vec::new(),
            overlap: Vec::new(),
            base: 0,
            written: 0,
        }
    }

    fn next_position(&self) -> usize {
        (self.written as f64 * self.speed).round() as usize
    }

    /// Keep a hop of history for slower playback near EOF. A final partial
    /// hop is sized from the complete source length, not from packet sizes.
    pub fn process(&mut self, data: &[f32], eof: bool) -> &[f32] {
        self.input.extend_from_slice(data);
        self.output.clear();
        let total = self.base + self.input.len();
        let target = (total as f64 / self.speed).round() as usize;
        while self.written < target && (eof || self.next_position() + 2 * self.hop <= total) {
            let count = self.hop.min(target - self.written).min(self.input.len());
            let nominal = self.next_position() - self.base;
            let start = self.best_match(nominal, count);
            let block = &self.input[start..start + count];
            let common = self.overlap.len().min(count);
            for (i, &sample) in block.iter().take(common).enumerate() {
                let old = self.overlap[i];
                self.output.push(old + (sample - old) * self.fade[i]);
            }
            self.output.extend_from_slice(&block[common..]);
            self.written += count;
            let rest = &self.input[start + count..];
            self.overlap.clear();
            self.overlap
                .extend_from_slice(&rest[..rest.len().min(self.fade.len())]);
        }

        let discard = self.next_position().saturating_sub(self.hop).min(total);
        self.input.drain(..discard - self.base);
        self.base = discard;
        &self.output
    }

    fn best_match(&self, nominal: usize, count: usize) -> usize {
        let last = self.input.len() - count;
        let center = nominal.min(last);
        let width = self.overlap.len().min(count);
        if width == 0 {
            return center;
        }
        // Stride only the similarity measurement, never the played samples.
        // This keeps the search affordable even for 96 kHz and 192 kHz files.
        let step = (self.rate / 12_000).max(1);
        let prev = &self.overlap[..width];
        let energy: f32 = prev.iter().step_by(step).map(|s| s * s).sum();
        if energy < 1e-8 {
            return center;
        }
        let mut best = center;
        let mut best_score = f32::NEG_INFINITY;
        for i in center.saturating_sub(self.radius)..=(center + self.radius).min(last) {
            let next = &self.input[i..i + width];
            let mut dot = 0.;
            let mut norm = energy;
            for (&a, &b) in prev.iter().zip(next).step_by(step) {
                dot += a * b;
                norm += b * b;
            }
            // Normalized similarity favors phase and energy continuity. In
            // nearly identical regions stay close to the ideal source time.
            let score = 2. * dot / norm - 0.01 * i.abs_diff(center) as f32 / self.radius as f32;
            if score > best_score {
                best = i;
                best_score = score;
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pitch_and_timing_survive_packet_boundaries() {
        let rate = 16000;
        let signal: Vec<_> = (0..19613)
            .map(|i| (std::f32::consts::TAU * 220. * i as f32 / rate as f32).sin())
            .collect();
        for speed in [0.5, 0.75, 1., 1.25, 1.5, 2.] {
            let mut stretch = Stretch::new(rate, speed);
            let mut audio = Vec::new();
            for block in signal.chunks(113) {
                audio.extend_from_slice(stretch.process(block, false));
                assert!(stretch.input.len() < 3 * stretch.hop);
            }
            audio.extend_from_slice(stretch.process(&[], true));
            assert_eq!(audio.len(), (signal.len() as f64 / speed).round() as usize);
            let mut one_packet = Stretch::new(rate, speed);
            assert_eq!(audio, one_packet.process(&signal, true), "{speed}×");
            let crossings = audio.windows(2).filter(|s| s[0] <= 0. && s[1] > 0.).count();
            let hz = crossings as f64 * rate as f64 / audio.len() as f64;
            assert!((hz - 220.).abs() < 3., "{speed}× output was {hz} Hz");
        }
    }

    #[test]
    fn silence_and_short_clips_have_exact_durations() {
        for rate in [8000, 11025, 44100, 48000, 96000, 384000] {
            for speed in [0.5, 0.75, 1.25, 1.5, 2.] {
                for len in [0, 1, 23, rate / 50, rate + 5] {
                    let mut stretch = Stretch::new(rate, speed);
                    let audio = stretch.process(&vec![0.; len], true);
                    assert_eq!(audio.len(), (len as f64 / speed).round() as usize);
                    assert!(audio.iter().all(|&s| s == 0.));
                }
            }
        }
    }
}
