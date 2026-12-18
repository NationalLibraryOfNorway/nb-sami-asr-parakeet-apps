#pragma once
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
// Single worker thread per handle. Pass null for diar_path to skip speaker inference.
// Pass live=1 to request interim results. Input is mono float PCM [-1,1] at a
// constant sample rate (e.g. 44100 or 16000) until finish. One handle per session.
void *sami_open(const char *asr_path, const char *diar_path, int live);
const char *sami_error(void); // on null return, borrowed on calling thread
// Submit up to 30s per call. Call once more with NULL, 0, rate, 1 to flush.
// Borrowed UTF-8 JSON until next call. {} means no change. Otherwise replace ALL
// segments with {"segments":[{"start":0.0,"end":1.2,"speaker":1,
// "text":"Buorre beaivi!","partial":false,"confidence":[0.91,null]}]}.
// Times in seconds. Speaker 0 when unknown/off, else 1..8.
// confidence follows the whitespace-separated words in text. Attached
// punctuation shares the word's position. Null means no reliable score is
// available. Values in [0,1] are the minimum rescaled max_prob of the
// word's tokens, including attached punctuation in the decoder. A score of
// zero is valid. These scores are uncalibrated and may change in partials.
const char *sami_feed(void *session, const float *pcm, int count, int sample_rate, int finish);
void sami_close(void *session);
#ifdef __cplusplus
}
#endif
