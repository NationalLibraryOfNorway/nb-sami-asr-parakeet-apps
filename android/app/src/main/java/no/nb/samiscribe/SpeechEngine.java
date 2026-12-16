package no.nb.samiscribe;

import android.content.Context;
import android.content.res.AssetFileDescriptor;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;

/** One instance per transcription, confined to its background worker. */
final class SpeechEngine implements AutoCloseable {
    static { System.loadLibrary("sami_jni"); }
    private static native long open(String asr, String diar, boolean live);
    private static native byte[] process(long session, float[] audio, int rate);
    private static native void destroy(long session);

    private long handle;

    SpeechEngine(Context context, boolean speakers, boolean live) throws IOException {
        String asr = model(context, "asr.gguf");
        String diar = speakers ? model(context, "diar.gguf") : null;
        handle = open(asr, diar, live);
    }

    /** The GGUF loader needs real file paths. Unpack each model once, atomically. */
    private static synchronized String model(Context context, String name) throws IOException {
        File target = new File(context.getNoBackupFilesDir(), name);
        long size;
        try (AssetFileDescriptor fd = context.getAssets().openFd(name)) {
            size = fd.getLength();
        }
        long version = new File(context.getApplicationInfo().sourceDir).lastModified();
        var versions = context.getSharedPreferences("models", Context.MODE_PRIVATE);
        if (target.length() != size || versions.getLong(name, -1) != version) {
            File temp = new File(target.getPath() + ".part");
            try {
                try (InputStream input = context.getAssets().open(name);
                     FileOutputStream output = new FileOutputStream(temp)) {
                    byte[] buf = new byte[256 * 1024];
                    for (int n; (n = input.read(buf)) >= 0;) {
                        if (Thread.currentThread().isInterrupted()) throw new IOException("Cancelled");
                        output.write(buf, 0, n);
                    }
                }
                if (temp.length() != size) throw new IOException("Incomplete model file.");
                Files.move(temp.toPath(), target.toPath(), StandardCopyOption.ATOMIC_MOVE,
                        StandardCopyOption.REPLACE_EXISTING);
                versions.edit().putLong(name, version).apply();
            } finally {
                Files.deleteIfExists(temp.toPath());
            }
        }
        return target.getAbsolutePath();
    }

    /** Pass null once to flush the recognizer. Null result means no change. */
    JSONArray feed(float[] audio, int rate) throws JSONException {
        byte[] response = process(handle, audio, rate);
        if (response == null) return null;
        return new JSONObject(new String(response, StandardCharsets.UTF_8)).getJSONArray("segments");
    }

    @Override public void close() {
        if (handle != 0) destroy(handle);
        handle = 0;
    }
}
