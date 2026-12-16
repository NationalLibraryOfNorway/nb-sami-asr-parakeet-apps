#include "sami.h"
#include <jni.h>
#include <cstring>
#include <vector>

namespace {
void error(JNIEnv *env) {
    auto message = sami_error();
    env->ThrowNew(env->FindClass("java/lang/IllegalStateException"),
                  message && *message ? message : "Speech recognition failed");
}
}

extern "C" JNIEXPORT jlong JNICALL
Java_no_nb_samiscribe_SpeechEngine_open(JNIEnv *env, jclass, jstring asr, jstring diar, jboolean live) {
    auto a = env->GetStringUTFChars(asr, nullptr);
    if (!a) return 0;
    auto d = diar ? env->GetStringUTFChars(diar, nullptr) : nullptr;
    auto handle = (!diar || d) ? sami_open(a, d, live) : nullptr;
    env->ReleaseStringUTFChars(asr, a);
    if (d) env->ReleaseStringUTFChars(diar, d);
    if (!handle && !env->ExceptionCheck()) error(env);
    return reinterpret_cast<jlong>(handle);
}

extern "C" JNIEXPORT jbyteArray JNICALL
Java_no_nb_samiscribe_SpeechEngine_process(JNIEnv *env, jclass, jlong session, jfloatArray audio, jint rate) {
    // Copy before inference so no Java array stays pinned while the network runs.
    jsize n = audio ? env->GetArrayLength(audio) : 0;
    std::vector<float> pcm(n);
    if (n) env->GetFloatArrayRegion(audio, 0, n, pcm.data());
    if (env->ExceptionCheck()) return nullptr;
    auto json = sami_feed(reinterpret_cast<void *>(session), n ? pcm.data() : nullptr, n, rate, !audio);
    if (!json) {
        error(env);
        return nullptr;
    }
    if (!std::strcmp(json, "{}")) return nullptr;
    // JNI strings use modified UTF-8. Return bytes to preserve all Unicode.
    auto size = static_cast<jsize>(std::strlen(json));
    auto bytes = env->NewByteArray(size);
    if (bytes) env->SetByteArrayRegion(bytes, 0, size, reinterpret_cast<const jbyte *>(json));
    return bytes;
}

extern "C" JNIEXPORT void JNICALL
Java_no_nb_samiscribe_SpeechEngine_destroy(JNIEnv *, jclass, jlong session) {
    sami_close(reinterpret_cast<void *>(session));
}
