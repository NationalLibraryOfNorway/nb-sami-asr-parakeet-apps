// Run with the two_speakers.wav fixture in parakeet.cpp/tests/fixtures.
// The English fixture tests execution, timing and speaker separation, not
// recognition accuracy for Northern Sámi.
#include "bridge.h"
#include "audio_io.hpp"

#include <algorithm>
#include <iostream>
#include <memory>
#include <string>

int main(int argc, char** argv) {
    pk::Audio file;
    if (argc != 4 || !pk::load_audio_16k_mono(argv[3], file)) {
        std::cerr << "Usage: sami_smoke asr.gguf diar.gguf two_speakers.wav\n";
        return 2;
    }
    std::unique_ptr<void, decltype(&ss_close)> ctx(ss_open(argv[1], argv[2], 6), ss_close);
    const auto fail = []() { std::cerr << ss_error() << '\n'; return 1; };
    if (!ctx) return fail();
    const float* pcm = file.samples.data();
    const int n = static_cast<int>(file.samples.size());
    const char* words = ss_transcribe(ctx.get(), pcm, std::min(n, 16000 * 10));
    if (!words) return fail();
    std::cout << words << '\n';
    const std::string result(words);
    if (result.find("\"start\":") == std::string::npos ||
        result.find("\"conf\":") == std::string::npos ||
        result.find("\"conf\":null") != std::string::npos) return 1;
    for (int live : {0, 1}) {
        if (ss_reset_diar(ctx.get(), live)) return fail();
        std::string turns;
        for (int offset = 0; offset < n; offset += 24000) {
            const char* answer = ss_diarize(ctx.get(), pcm + offset, std::min(24000, n - offset), 0);
            if (!answer) return fail();
            turns += answer;
            std::cout << answer << '\n';
        }
        const char* tail = ss_diarize(ctx.get(), nullptr, 0, 1);
        if (!tail) return fail();
        turns += tail;
        std::cout << tail << '\n';
        if (turns.find("\"speaker\":1") == std::string::npos ||
            turns.find("\"speaker\":2") == std::string::npos ||
            std::string(tail).find("\"active\":[]") == std::string::npos) return 1;
        if (ss_diarize(ctx.get(), nullptr, 0, 1) != nullptr) return 1;
    }
}
