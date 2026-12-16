package no.nb.samiscribe;

import java.io.File;
import java.io.FileDescriptor;
import java.io.IOException;
import java.io.RandomAccessFile;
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

    @Override public void close() {
        if (audio == null) return;
        try {
            audio.close();
        } catch (IOException ignored) { }
        audio = null;
    }
}
