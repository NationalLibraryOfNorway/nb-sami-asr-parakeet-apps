//! Shared incremental Northern Sámi transcription engine. All timekeeping uses
//! the audio sample clock. A Session owns exactly one recording's speaker cache.
mod ffi;
mod native;
mod resample;

use anyhow::{ensure, Result};
use native::Native;
use resample::Resampler;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const RATE: usize = 16000;
const UPDATE: usize = RATE * 2;
const CONTEXT: usize = RATE;

#[derive(Debug, Serialize, Clone)]
pub struct Segment {
    pub start: f64,
    pub end: f64,
    pub speaker: u8,
    pub text: String,
    pub partial: bool,
    /// One score per whitespace-separated display word. Callers may clear
    /// this vector before serializing a user-facing transcript.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub confidence: Vec<Option<f32>>,
}

impl Segment {
    fn push_word(&mut self, word: &Word) {
        let attach = !self.text.is_empty() && word.w.starts_with([',', '.', '!', '?', ':', ';']);
        if !self.text.is_empty() && !attach {
            self.text.push(' ');
        }
        self.text.push_str(&word.w);

        // A separate punctuation suffix shares the preceding display word's
        // slot. Only map a score when a single model word identifies it.
        let mut parts = word.w.split_whitespace();
        if let Some(first) = parts.next() {
            let lexical = first.chars().any(char::is_alphanumeric);
            if !attach {
                let score = word
                    .conf
                    .filter(|score| lexical && first == word.w && (0.0..=1.0).contains(score))
                    .map(|score| score as f32);
                self.confidence.push(score);
            } else if lexical {
                // Two lexical fragments joined without a space.
                if let Some(last) = self.confidence.last_mut() {
                    *last = None;
                }
            }
        }
        self.confidence.extend(parts.map(|_| None));
    }
}
#[derive(Debug, Serialize)]
pub struct Transcript {
    pub segments: Vec<Segment>,
}

#[derive(Deserialize, Debug)]
struct Recognition {
    text: String,
    words: Vec<Word>,
}
impl Recognition {
    fn into_words(self, start: f64, end: f64) -> Vec<Word> {
        if self.words.is_empty() && !self.text.trim().is_empty() {
            vec![Word {
                w: self.text,
                start,
                end,
                conf: None,
            }]
        } else {
            self.words
        }
    }
}
#[derive(Deserialize, Debug)]
struct Word {
    w: String,
    start: f64,
    end: f64,
    conf: Option<f64>,
}
#[derive(Deserialize, Debug)]
struct Turn {
    speaker: u8,
    start: f64,
    end: f64,
}
#[derive(Deserialize)]
struct DiarUpdate {
    closed: Vec<Turn>,
    active: Vec<Turn>,
    until: f64,
}

#[derive(Default)]
struct Speakers {
    closed: Vec<Turn>,
    active: Vec<Turn>,
    until: f64,
}
impl Speakers {
    fn update(&mut self, update: DiarUpdate) {
        self.active = update.active;
        self.closed.extend(update.closed);
        self.until = update.until;
    }
    fn label(&self, words: &[Word], stable: usize, finished: bool, diar: bool) -> Transcript {
        let mut turns: Vec<_> = self.closed.iter().chain(&self.active).collect();
        turns.sort_unstable_by(|a, b| a.start.total_cmp(&b.start));
        let mut first = 0;
        let mut segments: Vec<Segment> = vec![];
        for (i, word) in words.iter().enumerate() {
            // Greatest speech overlap wins. In short gaps prefer the nearest turn.
            while first < turns.len() && turns[first].end < word.start - 0.6 {
                first += 1
            }
            let mut best = -0.6;
            let mut speaker = 0;
            for turn in &turns[first..] {
                if turn.start > word.end + 0.6 {
                    break;
                }
                let score = word.end.min(turn.end) - word.start.max(turn.start);
                if score > best {
                    best = score;
                    speaker = turn.speaker
                }
            }
            let partial = !finished && (i >= stable || (diar && word.end > self.until));
            if let Some(s) = segments.last_mut() {
                if s.speaker == speaker
                    && s.partial == partial
                    && word.start - s.end < 1.1
                    && word.end - s.start <= 10.0
                    && !(s.end - s.start > 3.0 && s.text.ends_with(['.', '!', '?']))
                {
                    s.push_word(word);
                    s.end = s.end.max(word.end);
                    continue;
                }
            }
            let mut segment = Segment {
                start: word.start,
                end: word.end,
                text: String::new(),
                speaker,
                partial,
                confidence: Vec::new(),
            };
            segment.push_word(word);
            segments.push(segment);
        }
        Transcript { segments }
    }
}

pub struct Session {
    engine: Native,
    live: bool,
    diar: bool,
    finished: bool,
    source: Option<Resampler>,
    speakers: Speakers,
    words: Vec<Word>,
    stable: usize,
    // buffer starts at 'base' (absolute samples). 'committed' is an offset
    // within it. Keep left context but emit each side of a cut only once.
    buffer: Vec<f32>,
    base: usize,
    committed: usize,
    since_update: usize,
    pending_diar: Vec<f32>,
}
impl Session {
    pub fn open(asr: &Path, diar: Option<&Path>, live: bool) -> Result<Self> {
        Ok(Self {
            engine: Native::new(asr, diar, live)?,
            live,
            diar: diar.is_some(),
            finished: false,
            source: None,
            speakers: Speakers::default(),
            words: vec![],
            stable: 0,
            buffer: vec![],
            base: 0,
            committed: 0,
            since_update: 0,
            pending_diar: vec![],
        })
    }
    pub fn feed(&mut self, mono: &[f32], rate: usize, finish: bool) -> Result<Option<Transcript>> {
        ensure!(!self.finished, "Session is already finished");
        ensure!(
            (8000..=384000).contains(&rate),
            "Unsupported sample rate {rate}"
        );
        ensure!(
            mono.len() <= rate * 30,
            "Feed audio in blocks of at most 30 seconds"
        );
        let src = self.source.get_or_insert_with(|| Resampler::new(rate));
        ensure!(src.rate == rate, "Sample rate changed during recording");
        let samples = src.push(mono, finish);
        self.buffer.extend_from_slice(&samples);
        self.since_update += samples.len();
        if self.diar {
            self.pending_diar.extend_from_slice(&samples)
        }
        let window = RATE * if self.live { 9 } else { 22 };
        if !finish && self.buffer.len() < window && (!self.live || self.since_update < UPDATE) {
            return Ok(None);
        }
        self.since_update = 0;
        if self.diar {
            self.speakers
                .update(self.engine.diarize(&self.pending_diar, finish)?);
            self.pending_diar.clear();
        }
        self.words.truncate(self.stable);
        while self.buffer.len() >= window {
            let cut = quiet_cut(&self.buffer[..window]);
            self.decode(window, cut)?;
            self.stable = self.words.len();
            let drop = cut - CONTEXT;
            self.buffer.drain(..drop);
            self.base += drop;
            self.committed = CONTEXT;
        }
        if finish || (self.live && self.buffer.len() >= self.committed + UPDATE) {
            self.decode(self.buffer.len(), self.buffer.len())?;
        }
        self.finished = finish;
        Ok(Some(self.speakers.label(
            &self.words,
            self.stable,
            finish,
            self.diar,
        )))
    }
    fn decode(&mut self, n: usize, cut: usize) -> Result<()> {
        if n <= self.committed
            || !self.buffer[self.committed..n]
                .iter()
                .any(|x| x.abs() > 0.0003)
        {
            return Ok(());
        }
        let recognition = self.engine.transcribe(&self.buffer[..n])?;
        let seconds = |n: usize| n as f64 / RATE as f64;
        let offset = seconds(self.base);
        let boundary = seconds(self.committed);
        for mut word in recognition.into_words(boundary, seconds(cut)) {
            word.w = word.w.trim().to_owned();
            let center = (word.start + word.end) * 0.5;
            if word.w.is_empty() || center < boundary || (cut < n && center >= seconds(cut)) {
                continue;
            }
            word.start = offset + word.start.clamp(boundary, seconds(cut));
            word.end = (offset + word.end.min(seconds(cut))).max(word.start);
            if let Some(prev) = self.words.last() {
                if prev.w.eq_ignore_ascii_case(&word.w) && word.start - prev.start < 0.16 {
                    continue;
                }
            }
            self.words.push(word);
        }
        Ok(())
    }
}

// Seek a pause between one and three seconds from the right edge, so both
// recognition windows have acoustic context on the far side of the cut.
fn quiet_cut(samples: &[f32]) -> usize {
    let span = RATE / 8;
    (samples.len() - 3 * RATE..=samples.len() - RATE)
        .step_by(RATE / 40)
        .min_by_key(|&i| {
            samples[i - span / 2..i + span / 2]
                .iter()
                .map(|x| x * x)
                .sum::<f32>()
                .to_bits()
        })
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aligns_turns_and_formats_text() {
        let mut speakers = Speakers::default();
        speakers.update(DiarUpdate {
            until: 2.4,
            closed: vec![Turn {
                start: 0.,
                end: 1.5,
                speaker: 1,
            }],
            active: vec![Turn {
                start: 1.3,
                end: 3.,
                speaker: 2,
            }],
        });
        let words: Vec<Word> = [
            ("Buorre", 0.1, 0.5),
            ("beaivi", 0.5, 0.8),
            ("!", 0.8, 0.9),
            ("Giitu", 1.3, 1.9),
            ("Ođđa", 4., 4.5),
        ]
        .into_iter()
        .map(|(w, start, end)| Word {
            w: w.into(),
            start,
            end,
            conf: Some(0.75),
        })
        .collect();
        let s = speakers.label(&words, 4, false, true).segments;
        assert_eq!(s.len(), 3);
        assert_eq!(s[0].text, "Buorre beaivi!");
        assert_eq!(s[0].confidence, [Some(0.75), Some(0.75)]);
        assert_eq!(s[0].speaker, 1);
        assert_eq!(s[1].speaker, 2);
        assert!(!s[1].partial);
        assert_eq!(s[2].speaker, 0);
        assert!(s[2].partial);
        assert!(!speakers.label(&words, 0, true, true).segments[2].partial);
    }

    #[test]
    fn word_confidence_survives_partial_and_final_grouping() {
        let response: Recognition = serde_json::from_str(
            r#"{
          "text":"Buorre beaivi! Giitu.",
          "words":[
            {"w":"Buorre","start":0.1,"end":0.4,"conf":0.875},
            {"w":"beaivi","start":0.4,"end":0.8,"conf":0.125},
            {"w":"!","start":0.8,"end":0.9,"conf":0.01},
            {"w":"Giitu.","start":1.0,"end":1.5,"conf":0.75}
          ]
        }"#,
        )
        .unwrap();
        let words = response.into_words(0., 1.5);
        let speakers = Speakers::default();
        let live = speakers.label(&words, 3, false, false).segments;
        assert_eq!(live.len(), 2);
        assert_eq!(live[0].text, "Buorre beaivi!");
        assert_eq!(live[0].confidence, [Some(0.875), Some(0.125)]);
        assert_eq!((live[0].start, live[0].end), (0.1, 0.9));
        assert!(live[1].partial);
        assert_eq!(live[1].confidence, [Some(0.75)]);

        let mut final_text = speakers.label(&words, 3, true, false).segments;
        assert_eq!(final_text.len(), 1);
        let segment = &mut final_text[0];
        assert_eq!(segment.text, "Buorre beaivi! Giitu.");
        assert_eq!((segment.start, segment.end), (0.1, 1.5));
        let json = serde_json::to_value(&*segment).unwrap();
        assert_eq!(json["confidence"], serde_json::json!([0.875, 0.125, 0.75]));
        segment.confidence.clear();
        assert!(serde_json::to_value(segment)
            .unwrap()
            .get("confidence")
            .is_none());
    }

    #[test]
    fn invalid_or_missing_scores_are_null_and_real_zero_survives() {
        let mut response: Recognition = serde_json::from_str(
            r#"{
          "text":"", "words":[
            {"w":"a","start":0,"end":1},
            {"w":"b","start":1,"end":2,"conf":null},
            {"w":"c","start":2,"end":3,"conf":0},
            {"w":"d","start":3,"end":4,"conf":1},
            {"w":"e","start":4,"end":5,"conf":-0.1},
            {"w":"f","start":5,"end":6,"conf":1.000000001}
          ]
        }"#,
        )
        .unwrap();
        for conf in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            response.words.push(Word {
                w: "x".into(),
                start: 6.,
                end: 7.,
                conf: Some(conf),
            });
        }
        let transcript = Speakers::default().label(&response.words, 0, true, false);
        let json = serde_json::to_value(transcript).unwrap();
        assert_eq!(
            json["segments"][0]["confidence"],
            serde_json::json!([null, null, 0.0, 1.0, null, null, null, null, null])
        );
    }

    #[test]
    fn fallback_text_keeps_its_timing_and_one_null_per_display_word() {
        let text = "Čájet  mu\tboahtte\u{00a0}beaivvi!";
        let response = Recognition {
            text: text.into(),
            words: vec![],
        };
        let words = response.into_words(1.0, 4.5);
        let segments = Speakers::default().label(&words, 0, true, false).segments;
        assert_eq!(segments.len(), 1);
        let segment = &segments[0];
        assert_eq!(segment.text, text);
        assert_eq!((segment.start, segment.end), (1., 4.5));
        assert_eq!(segment.confidence, [None; 4]);
    }

    #[test]
    fn ambiguous_fragments_never_shift_a_later_score() {
        let words: Vec<_> = ["!", "okta", ".guokte", "golbma njeallje", "vihtta"]
            .into_iter()
            .map(|w| Word {
                w: w.into(),
                start: 0.,
                end: 1.,
                conf: Some(0.25),
            })
            .collect();
        let segments = Speakers::default().label(&words, 0, true, false).segments;
        assert_eq!(segments[0].text, "! okta.guokte golbma njeallje vihtta");
        assert_eq!(segments[0].confidence, [None, None, None, None, Some(0.25)]);
    }

    #[test]
    fn finds_quiet_boundary() {
        let mut audio = vec![0.1; RATE * 9];
        audio[RATE * 7..RATE * 7 + RATE / 4].fill(0.);
        assert!((RATE * 7..RATE * 7 + RATE / 4).contains(&quiet_cut(&audio)));
    }
}
