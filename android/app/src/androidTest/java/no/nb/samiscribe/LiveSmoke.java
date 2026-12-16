package no.nb.samiscribe;

import android.app.Activity;
import android.app.Instrumentation;
import android.net.Uri;
import android.os.Bundle;
import android.os.SystemClock;

import org.json.JSONArray;

import java.io.File;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.util.HashSet;
import java.util.Locale;
import java.util.Set;

/** Device test that streams a known speech file without accessing a microphone. */
public final class LiveSmoke extends Instrumentation {
    private int updates;
    private double duration;
    private boolean interim;
    private boolean expectTwo;

    @Override public void onCreate(Bundle parameters) {
        expectTwo = "true".equals(parameters.getString("twoSpeakers"));
        start();
    }

    @Override public void onStart() {
        Bundle result = new Bundle();
        File clip = new File(getTargetContext().getCacheDir(), "test.audio");
        try (InputStream input = getContext().getAssets().open("fixture.audio")) {
            Files.copy(input, clip.toPath(), StandardCopyOption.REPLACE_EXISTING);
            result.putString("result", transcribe(clip));
            finish(Activity.RESULT_OK, result);
        } catch (Throwable problem) {
            result.putString("error", android.util.Log.getStackTraceString(problem));
            finish(Activity.RESULT_CANCELED, result);
        } finally {
            clip.delete();
        }
    }

    private String transcribe(File clip) throws Exception {
        try (SpeechEngine engine = new SpeechEngine(getTargetContext(), true, true)) {
            long start = SystemClock.elapsedRealtime();
            AudioSource audio = new AudioSource(new AudioSource.Sink() {
                @Override public void level(float peak, double seconds) {}
                @Override public void samples(float[] pcm, int rate) throws Exception {
                    duration += pcm.length / (double) rate;
                    JSONArray update = engine.feed(pcm, rate);
                    if (update == null) return;
                    ++updates;
                    for (int i = 0; i < update.length(); ++i) {
                        if (update.getJSONObject(i).getBoolean("partial")) interim = true;
                    }
                }
            });
            int rate = audio.file(getTargetContext(), Uri.fromFile(clip));
            JSONArray segments = engine.feed(null, rate);
            double processing = (SystemClock.elapsedRealtime() - start) / 1000.0;
            if (!interim || segments.length() == 0) throw new AssertionError("No interim or final speech");
            Set<Integer> speakers = new HashSet<>();
            double last = 0;
            for (int i = 0; i < segments.length(); i++) {
                var item = segments.getJSONObject(i);
                double first = item.getDouble("start"), end = item.getDouble("end");
                if (first < last || end < first || end > duration + 0.1
                        || item.getBoolean("partial") || item.getString("text").trim().isEmpty()) {
                    throw new AssertionError("Invalid final segment " + i);
                }
                last = first;
                int speaker = item.getInt("speaker");
                if (speaker > 0) speakers.add(speaker);
            }
            if (speakers.size() < (expectTwo ? 2 : 1)) throw new AssertionError("Missing speaker labels");
            return String.format(Locale.ROOT,
                    "%.1fs audio, %.1fs processing, %d updates, %d segments, %d speakers",
                    duration, processing, updates, segments.length(), speakers.size());
        }
    }
}
