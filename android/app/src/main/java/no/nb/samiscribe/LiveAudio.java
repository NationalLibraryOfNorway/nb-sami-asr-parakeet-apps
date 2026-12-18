package no.nb.samiscribe;

import java.io.File;
import java.io.FileDescriptor;
import java.io.IOException;
import java.io.RandomAccessFile;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.file.Files;
import java.util.function.BooleanSupplier;

/** Bounded RAM, session-only replay. No named file ever contains microphone data. */
final class LiveAudio implements AutoCloseable {
    private RandomAccessFile audio;
    private int rate;
    private long frames;
    private boolean finalized;
    private ByteBuffer buffer = ByteBuffer.allocate(0);

    LiveAudio(File cacheDir) {
        try {
            File path = File.createTempFile("session", ".wav", cacheDir);
            audio = new RandomAccessFile(path, "rw");
            Files.delete(path.toPath());
            audio.seek(44);
        } catch (IOException e) {
            close();
        }
    }

    double seconds() { return rate == 0 ? 0 : frames / (double) rate; }

    // Keep the original file available for rollback until the new take has
    // finalized. Never copy a recording into RAM or extend a playback FD in place.
    LiveAudio copyForContinuation(File cacheDir, BooleanSupplier cancelled) throws AudioProblem {
        var copy = new LiveAudio(cacheDir);
        try {
            if (audio == null || copy.audio == null || !finalized) throw new IOException();
            var input = audio.getChannel();
            long end = 44 + 2 * frames;
            for (long offset = 44; offset < end;) {
                if (cancelled.getAsBoolean()) {
                    copy.close();
                    return null;
                }
                long n = input.transferTo(offset, Math.min(end - offset, 1024 * 1024), copy.audio.getChannel());
                if (n <= 0) throw new IOException();
                offset += n;
            }
            copy.frames = frames;
            copy.rate = rate;
            return copy;
        } catch (IOException e) {
            copy.close();
            throw new AudioProblem(R.string.continue_failed);
        }
    }

    boolean append(float[] samples, int sampleRate) {
        if (audio == null || finalized) return false;
        try {
            if ((rate != 0 && rate != sampleRate) || audio.getFilePointer() + 2L * samples.length > Integer.MAX_VALUE) {
                close();
                return false;
            }
            rate = sampleRate;
            if (buffer.capacity() < 2 * samples.length) {
                buffer = ByteBuffer.allocate(2 * samples.length).order(ByteOrder.LITTLE_ENDIAN);
            }
            buffer.clear();
            for (float sample : samples) {
                buffer.putShort((short) Math.max(-32768, Math.min(32767, Math.round(sample * 32768))));
            }
            audio.write(buffer.array(), 0, buffer.position());
            frames += samples.length;
            return true;
        } catch (IOException e) {
            // Disk pressure must not interrupt live transcription.
            close();
            return false;
        }
    }

    FileDescriptor finish() {
        if (audio == null || rate == 0) return null;
        try {
            if (finalized) {
                audio.seek(0);
                return audio.getFD();
            }
            int size = (int) audio.length();
            if (size != 44 + 2L * frames) throw new IOException();
            var header = ByteBuffer.allocate(44).order(ByteOrder.LITTLE_ENDIAN);
            header.putInt(0x46464952).putInt(size - 8).putInt(0x45564157); // RIFF, WAVE
            header.putInt(0x20746d66).putInt(16).putShort((short) 1).putShort((short) 1); // fmt, PCM mono
            header.putInt(rate).putInt(rate * 2).putShort((short) 2).putShort((short) 16);
            header.putInt(0x61746164).putInt(size - 44); // data
            audio.seek(0);
            audio.write(header.array());
            audio.seek(0);
            finalized = true;
            return audio.getFD();
        } catch (IOException e) {
            close();
            return null;
        }
    }

    // A positional read leaves the current playback position on the shared FD untouched.
    void export(OutputStream output) throws IOException {
        var file = audio.getChannel();
        var data = ByteBuffer.allocate(64 * 1024);
        for (long offset = 0, size = file.size(); offset < size;) {
            data.clear();
            int count = file.read(data, offset);
            if (count < 1) throw new IOException("Incomplete recording");
            output.write(data.array(), 0, count);
            offset += count;
        }
    }

    int replay(AudioSource source, AudioSource.Sink sink) throws Exception {
        var file = audio.getChannel();
        var data = ByteBuffer.allocate(2 * rate).order(ByteOrder.LITTLE_ENDIAN);
        for (long offset = 44, size = file.size(); offset < size && !source.isStopped();) {
            data.clear().limit((int) Math.min(data.capacity(), size - offset));
            while (data.hasRemaining()) {
                int count = file.read(data, offset);
                if (count < 1) throw new IOException("Incomplete recording");
                offset += count;
            }
            data.flip();
            float[] samples = new float[data.remaining() / 2];
            float peak = 0;
            for (int i = 0; i < samples.length; ++i) {
                samples[i] = data.getShort() / 32768f;
                peak = Math.max(peak, Math.abs(samples[i]));
            }
            sink.samples(samples, rate);
            sink.level(peak, (offset - 44) / (2. * rate));
        }
        return rate;
    }

    @Override public void close() {
        if (audio == null) return;
        try {
            audio.close();
        } catch (IOException ignored) { }
        audio = null;
    }
}
