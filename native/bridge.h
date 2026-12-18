#ifndef SAMI_BRIDGE_H
#define SAMI_BRIDGE_H

#ifdef __cplusplus
extern "C" {
#endif

// All model paths are UTF-8. A context accepts calls from one thread at a time.
// The JSON strings are borrowed until the next call on that context. A null
// pointer or nonzero status indicates failure. Read ss_error on the same thread.
void* ss_open(const char* asr, const char* diar_or_null, int threads);
void ss_close(void* ctx);
const char* ss_error(void);

// Input is normalized mono PCM sampled at 16 kHz. Word timestamps in seconds
// are relative to the beginning of this buffer. Each call is independent.
// Each words[] entry has w, start, end and conf. conf is the minimum rescaled
// token max_prob in [0,1], or null if token metadata is missing or invalid.
const char* ss_transcribe(void* ctx, const float* pcm, int n);

// Start a fresh speaker cache per recording. Live mode uses 1.04s input latency.
// File mode uses the checkpoint's longer context (21.12s).
int ss_reset_diar(void* ctx, int live);

// Feed disjoint, consecutive samples, passing last=1 (and optionally n=0) once
// at the end. Append closed segments and replace active segments on every call.
// Times in seconds are absolute from the stream start. Speaker IDs start at 1.
const char* ss_diarize(void* ctx, const float* pcm, int n, int last);

#ifdef __cplusplus
}
#endif
#endif
