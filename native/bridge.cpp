#include "bridge.h"

#include "diar_pcm_stream.hpp"
#include "ggml_graph.hpp"
#include "model.hpp"
#include "transcription_json.hpp"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <iomanip>
#include <limits>
#include <locale>
#include <memory>
#include <sstream>
#include <stdexcept>
#include <vector>

namespace {
struct Engine {
    std::unique_ptr<pk::Model> asr;
    std::unique_ptr<pk::DiarizationModel> diar;
    std::unique_ptr<pk::DiarPcmStream> stream;
    std::string result;
};

// No allocation needed to report exceptions (including std::bad_alloc) to Rust.
thread_local char failure[512] = {};

template <typename Result, typename Function>
Result checked(Result fallback, Function run) noexcept {
    failure[0] = 0;
    try {
        return run();
    } catch (const std::exception& e) {
        std::snprintf(failure, sizeof(failure), "%s", e.what());
    } catch (...) {
        std::snprintf(failure, sizeof(failure), "Unknown native inference error");
    }
    return fallback;
}

Engine& engine(void* ctx) {
    if (!ctx) throw std::invalid_argument("Missing inference context");
    return *static_cast<Engine*>(ctx);
}

// Avoid the system's locale-specific decimal separator in JSON, including
// when the host app uses a locale with decimal commas.
std::ostringstream json_stream() {
    std::ostringstream out;
    out.imbue(std::locale::classic());
    out << std::fixed << std::setprecision(4);
    return out;
}

// In the pinned Parakeet TDT decoder, word.conf is the minimum rescaled
// max_prob over emitted tokens. The default-constructed score is zero even
// when no tokens are known. Check provenance and keep genuine zero scores.
void confidence(std::ostream& out, const pk::Transcription& transcript, const pk::Word& word) {
    const auto valid = [](float score) {
        return std::isfinite(score) && score >= 0.0f && score <= 1.0f;
    };
    const auto& tokens = transcript.tokens;
    if (!valid(word.conf) || word.tok_first < 0 || word.tok_last < word.tok_first ||
        static_cast<size_t>(word.tok_last) >= tokens.size() ||
        // std::min in group_words can silently skip a NaN.
        !std::all_of(tokens.begin() + word.tok_first, tokens.begin() + word.tok_last + 1,
                     [&](const auto& token) { return valid(token.conf); })) {
        out << "null";
        return;
    }
    // Keep the original timestamp formatting and round-trip the float score.
    const auto precision = out.precision();
    const auto flags = out.flags();
    out << std::defaultfloat << std::setprecision(std::numeric_limits<float>::max_digits10)
        << word.conf;
    out.flags(flags);
    out.precision(precision);
}

void segments(std::ostream& out, const std::vector<pk::StreamingSpeakerSegment>& items) {
    out << '[';
    bool first = true;
    for (const auto& turn : items) {
        if (!first) out << ',';
        first = false;
        out << "{\"speaker\":" << turn.speaker + 1
            << ",\"start\":" << turn.start << ",\"end\":" << turn.end << '}';
    }
    out << ']';
}
}  // namespace

const char* ss_error() {
    return failure;
}

void* ss_open(const char* asr, const char* diar, int threads) {
    return checked<void*>(nullptr, [&] {
        if (!asr || !*asr) throw std::invalid_argument("Missing Parakeet path");
        pk::set_num_threads(std::clamp(threads, 1, 16));
        auto e = std::make_unique<Engine>();
        e->asr = pk::Model::load(asr);
        if (!e->asr || e->asr->config().arch != "tdt")
            throw std::runtime_error("Cannot load the North Sámi Parakeet TDT model");
        if (diar && *diar) {
            e->diar = pk::DiarizationModel::load(diar);
            if (!e->diar)
                throw std::runtime_error("Cannot load the prepared Nemotron 3 Diarization model");
        }
        return e.release();
    });
}

void ss_close(void* ctx) {
    delete static_cast<Engine*>(ctx);
}

const char* ss_transcribe(void* ctx, const float* pcm, int n) {
    return checked<const char*>(nullptr, [&] {
        auto& e = engine(ctx);
        if (n <= 0 || !pcm) throw std::invalid_argument("Expected nonempty PCM");
        std::vector<float> audio(pcm, pcm + n);
        // Keep short final tails valid for the STFT and encoder.
        if (audio.size() < 1600) audio.resize(1600, 0);
        const auto transcript = e.asr->transcribe_with_timestamps(audio, 16000);
        auto out = json_stream();
        std::string text;
        pk::append_json_string(text, transcript.text);
        out << "{\"text\":" << text << ",\"words\":[";
        bool first = true;
        for (const auto& word : transcript.words) {
            if (!first) out << ',';
            first = false;
            text.clear();
            pk::append_json_string(text, word.text);
            out << "{\"w\":" << text << ",\"start\":" << word.start
                << ",\"end\":" << word.end << ",\"conf\":";
            confidence(out, transcript, word);
            out << '}';
        }
        out << "]}";
        e.result = out.str();
        return e.result.c_str();
    });
}

int ss_reset_diar(void* ctx, int live) {
    return checked(-1, [&] {
        auto& e = engine(ctx);
        if (!e.diar) throw std::runtime_error("Diarization model was not loaded");
        const auto latency = live ? pk::DiarLatency::Low : pk::DiarLatency::Model;
        e.stream = std::make_unique<pk::DiarPcmStream>(*e.diar, latency);
        return 0;
    });
}

const char* ss_diarize(void* ctx, const float* pcm, int n, int last) {
    return checked<const char*>(nullptr, [&] {
        auto& e = engine(ctx);
        if (!e.stream || e.stream->finished())
            throw std::runtime_error("Start a new diarization stream before feeding samples");
        if (n < 0 || (n > 0 && !pcm)) throw std::invalid_argument("Invalid PCM");
        std::vector<pk::StreamingSpeakerSegment> closed;
        e.stream->feed(pcm, n, last != 0, closed);
        auto out = json_stream();
        out << "{\"until\":" << e.stream->diarized_until() << ",\"closed\":";
        segments(out, closed);
        out << ",\"active\":";
        segments(out, e.stream->open_segments());
        out << '}';
        e.result = out.str();
        return e.result.c_str();
    });
}
