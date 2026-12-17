package no.nb.samiscribe;

import java.io.File;
import java.io.FileDescriptor;
import java.io.IOException;
import java.io.RandomAccessFile;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.file.Files;

/** Bounded RAM, session-only replay. No named file ever contains microphone data. */
final class LiveAudio implements AutoCloseable {
    private RandomAccessFile audio;
    private int rate;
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

    void append(float[] samples, int sampleRate) {
        if (audio == null) return;
        try {
            if (audio.getFilePointer() + 2L * samples.length > Integer.MAX_VALUE) {
                close();
                return;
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
        } catch (IOException e) {
            // Disk pressure must not interrupt live transcription.
            close();
        }
    }

    FileDescriptor finish() {
        if (audio == null || rate == 0) return null;
        try {
            int size = (int) audio.length();
            var header = ByteBuffer.allocate(44).order(ByteOrder.LITTLE_ENDIAN);
            header.putInt(0x46464952).putInt(size - 8).putInt(0x45564157); // RIFF, WAVE
            header.putInt(0x20746d66).putInt(16).putShort((short) 1).putShort((short) 1); // fmt, PCM mono
            header.putInt(rate).putInt(rate * 2).putShort((short) 2).putShort((short) 16);
            header.putInt(0x61746164).putInt(size - 44); // data
            audio.seek(0);
            audio.write(header.array());
            audio.seek(0);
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
