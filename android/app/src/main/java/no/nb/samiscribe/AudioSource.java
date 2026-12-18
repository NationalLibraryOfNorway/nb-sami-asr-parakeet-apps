package no.nb.samiscribe;

import android.annotation.SuppressLint;
import android.content.Context;
import android.media.AudioDeviceInfo;
import android.media.AudioFormat;
import android.media.AudioRecord;
import android.media.MediaCodec;
import android.media.MediaExtractor;
import android.media.MediaFormat;
import android.media.MediaRecorder;
import android.net.Uri;
import android.os.Process;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.util.ArrayList;
import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicReference;

/** Incremental mono PCM input. The shared engine resamples to 16 kHz. */
final class AudioSource {
    interface Sink {
        void samples(float[] pcm, int rate) throws Exception;
        void level(float peak, double seconds);
    }

    interface Microphone {
        void start() throws AudioProblem;
        int read(short[] buffer, int offset);
        void pause();
        void release();
    }

    private static final int RATE = 16000;
    private static final int BLOCK = RATE / 10;
    private final AtomicBoolean stopped = new AtomicBoolean();
    private final Sink sink;
    private volatile boolean paused;
    private volatile int pauseCount;

    AudioSource(Sink sink) { this.sink = sink; }
    synchronized void stop() {
        stopped.set(true);
        notifyAll();
    }
    boolean isStopped() { return stopped.get(); }
    boolean isPaused() { return paused; }

    synchronized void setPaused(boolean value) {
        if (stopped.get() || paused == value) return;
        paused = value;
        if (paused) ++pauseCount;
        notifyAll();
    }

    private synchronized int awaitResume() throws InterruptedException {
        while (paused && !stopped.get()) wait();
        return pauseCount;
    }

    @SuppressLint("MissingPermission") // The activity requests RECORD_AUDIO before starting this worker.
    int microphone(AudioDeviceInfo preferred) throws Exception {
        if (stopped.get()) return RATE;
        final int channels = AudioFormat.CHANNEL_IN_MONO;
        final int format = AudioFormat.ENCODING_PCM_16BIT;
        int minimum = AudioRecord.getMinBufferSize(RATE, channels, format);
        if (minimum <= 0) throw new AudioProblem(R.string.no_16khz);
        AudioRecord mic = new AudioRecord(MediaRecorder.AudioSource.VOICE_RECOGNITION,
                RATE, channels, format, Math.max(minimum * 2, RATE));
        if (mic.getState() != AudioRecord.STATE_INITIALIZED) {
            mic.release();
            throw new AudioProblem(R.string.mic_unavailable);
        }

        if (preferred != null && !mic.setPreferredDevice(preferred)) {
            mic.release();
            throw new AudioProblem(R.string.mic_unavailable);
        }

        return capture(new Microphone() {
            @Override public void start() throws AudioProblem {
                mic.startRecording();
                if (mic.getRecordingState() != AudioRecord.RECORDSTATE_RECORDING) {
                    throw new AudioProblem(R.string.mic_busy);
                }
            }
            @Override public int read(short[] buffer, int offset) {
                // Short device reads bound pause latency without increasing the
                // frequency of JNI, waveform or disk updates.
                int count = Math.min(RATE / 100, buffer.length - offset);
                return mic.read(buffer, offset, count, AudioRecord.READ_BLOCKING);
            }
            @Override public void pause() { mic.stop(); }
            @Override public void release() { mic.release(); }
        });
    }

    // Keep the recognizer and its bounded queue alive across pauses. Stop the
    // device itself, so neither samples nor elapsed time accumulate during a pause.
    int capture(Microphone mic) throws Exception {
        var queue = new ArrayBlockingQueue<float[]>(300);
        var problem = new AtomicReference<Exception>();
        Thread capture = new Thread(() -> {
            Process.setThreadPriority(Process.THREAD_PRIORITY_AUDIO);
            try {
                short[] buffer = new short[BLOCK];
                long total = 0;
                while (!stopped.get()) {
                    int take = awaitResume();
                    if (stopped.get()) break;
                    mic.start();
                    while (!stopped.get() && take == pauseCount) {
                        int n = 0;
                        while (n < buffer.length && !stopped.get() && take == pauseCount) {
                            int count = mic.read(buffer, n);
                            // Discard only the read spanning the boundary. Keep
                            // earlier samples even if Resume was already pressed.
                            if (take != pauseCount || stopped.get()) break;
                            if (count <= 0) throw new AudioProblem(R.string.mic_interrupted);
                            n += count;
                        }
                        if (n == 0) break;
                        float[] block = new float[n];
                        float peak = 0;
                        for (int i = 0; i < n; ++i) {
                            block[i] = buffer[i] / 32768f;
                            peak = Math.max(peak, Math.abs(block[i]));
                        }
                        if (!queue.offer(block)) throw new AudioProblem(R.string.too_slow);
                        total += n;
                        sink.level(peak, total / (double) RATE);
                    }
                    mic.pause();
                }
            } catch (Exception e) {
                problem.set(e);
            } finally {
                mic.release();
            }
        }, "SamiCapture");
        capture.start();
        try {
            var pending = new ArrayList<float[]>();
            while (capture.isAlive() || !queue.isEmpty()) {
                float[] pcm = queue.poll(150, TimeUnit.MILLISECONDS);
                if (pcm == null) continue;
                // When inference lags, submit the entire backlog in order. This
                // skips obsolete previews while retaining every audio sample.
                if (queue.drainTo(pending, 299) > 0) {
                    int count = pcm.length;
                    for (float[] block : pending) count += block.length;
                    int offset = pcm.length;
                    pcm = java.util.Arrays.copyOf(pcm, count);
                    for (float[] block : pending) {
                        System.arraycopy(block, 0, pcm, offset, block.length);
                        offset += block.length;
                    }
                    pending.clear();
                }
                sink.samples(pcm, RATE);
            }
            if (problem.get() != null) throw problem.get();
        } finally {
            stop();
            capture.join();
        }
        return RATE;
    }

    int file(Context context, Uri uri) throws Exception {
        var input = new MediaExtractor();
        try {
            input.setDataSource(context, uri, null);
            for (int i = 0; i < input.getTrackCount(); i++) {
                MediaFormat track = input.getTrackFormat(i);
                String mime = track.getString(MediaFormat.KEY_MIME);
                if (mime == null || !mime.startsWith("audio/")) continue;
                input.selectTrack(i);
                var stream = new PcmStream();
                if (MediaFormat.MIMETYPE_AUDIO_RAW.equals(mime)) {
                    ByteBuffer pcm = ByteBuffer.allocateDirect(1024 * 1024);
                    while (!stopped.get()) {
                        int n = input.readSampleData(pcm, 0);
                        if (n < 0) break;
                        pcm.position(0).limit(n);
                        stream.accept(pcm, track);
                        pcm.clear();
                        if (!input.advance()) break;
                    }
                } else {
                    decode(input, track, mime, stream);
                }
                if (stream.rate == 0 && !stopped.get()) throw new AudioProblem(R.string.track_empty);
                return stream.rate;
            }
            throw new AudioProblem(R.string.track_missing);
        } finally {
            input.release();
        }
    }

    private void decode(MediaExtractor input, MediaFormat track, String mime, PcmStream stream)
            throws Exception {
        MediaCodec decoder = MediaCodec.createDecoderByType(mime);
        try {
            decoder.configure(track, null, null, 0);
            decoder.start();
            MediaCodec.BufferInfo info = new MediaCodec.BufferInfo();
            boolean eof = false;
            while (!stopped.get()) {
                int slot = eof ? -1 : decoder.dequeueInputBuffer(10000);
                if (slot >= 0) {
                    int n = input.readSampleData(decoder.getInputBuffer(slot), 0);
                    if (n < 0) {
                        decoder.queueInputBuffer(slot, 0, 0, 0, MediaCodec.BUFFER_FLAG_END_OF_STREAM);
                        eof = true;
                    } else {
                        decoder.queueInputBuffer(slot, 0, n, input.getSampleTime(), 0);
                        input.advance();
                    }
                }
                int index = decoder.dequeueOutputBuffer(info, 10000);
                if (index >= 0) {
                    try {
                        if (info.size > 0) {
                            ByteBuffer pcm = decoder.getOutputBuffer(index);
                            pcm.position(info.offset).limit(info.offset + info.size);
                            stream.accept(pcm, decoder.getOutputFormat(index));
                        }
                    } finally {
                        decoder.releaseOutputBuffer(index, false);
                    }
                    if ((info.flags & MediaCodec.BUFFER_FLAG_END_OF_STREAM) != 0) break;
                }
            }
        } finally {
            decoder.release();
        }
    }

    private final class PcmStream {
        int rate;
        long total;
        long lastUpdate;
        long lastSamples;

        void accept(ByteBuffer pcm, MediaFormat format) throws Exception {
            int hz = format.getInteger(MediaFormat.KEY_SAMPLE_RATE);
            if (rate != 0 && hz != rate) throw new AudioProblem(R.string.rate_change);
            rate = hz;
            int channels = format.getInteger(MediaFormat.KEY_CHANNEL_COUNT);
            int encoding = format.containsKey(MediaFormat.KEY_PCM_ENCODING)
                    ? format.getInteger(MediaFormat.KEY_PCM_ENCODING) : AudioFormat.ENCODING_PCM_16BIT;
            int bytes = switch (encoding) {
                case AudioFormat.ENCODING_PCM_8BIT -> 1;
                case AudioFormat.ENCODING_PCM_16BIT -> 2;
                case AudioFormat.ENCODING_PCM_24BIT_PACKED -> 3;
                case AudioFormat.ENCODING_PCM_FLOAT, AudioFormat.ENCODING_PCM_32BIT -> 4;
                default -> throw new AudioProblem(R.string.unsupported_audio);
            };
            pcm.order(ByteOrder.nativeOrder());
            float[] mono = new float[pcm.remaining() / (bytes * channels)];
            float peak = 0;
            for (int i = 0; i < mono.length; ++i) {
                float sum = 0;
                for (int c = 0; c < channels; ++c) {
                    sum += switch (encoding) {
                        case AudioFormat.ENCODING_PCM_8BIT -> ((pcm.get() & 255) - 128) / 128f;
                        case AudioFormat.ENCODING_PCM_FLOAT -> pcm.getFloat();
                        case AudioFormat.ENCODING_PCM_32BIT -> pcm.getInt() / 2147483648f;
                        case AudioFormat.ENCODING_PCM_24BIT_PACKED ->
                                ((pcm.get() & 255) + ((pcm.get() & 255) << 8) + (pcm.get() << 16)) / 8388608f;
                        default -> pcm.getShort() / 32768f;
                    };
                }
                mono[i] = sum / channels;
                peak = Math.max(peak, Math.abs(mono[i]));
            }
            if (mono.length == 0) return;
            sink.samples(mono, hz);
            total += mono.length;
            long time = android.os.SystemClock.elapsedRealtime();
            if (time - lastUpdate > 100 || total - lastSamples >= rate / 4) {
                lastUpdate = time;
                lastSamples = total;
                sink.level(peak, total / (double) hz);
            }
        }
    }
}
