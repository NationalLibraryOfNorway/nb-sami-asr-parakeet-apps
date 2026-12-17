package no.nb.samiscribe;

import android.app.Activity;
import android.app.Instrumentation;
import android.media.MediaPlayer;
import android.net.Uri;
import android.os.Bundle;
import android.os.SystemClock;

import org.json.JSONArray;

import java.io.File;
import java.io.FileOutputStream;
import java.io.RandomAccessFile;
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
        try (SpeechEngine engine = new SpeechEngine(getTargetContext(), true, true);
             LiveAudio recording = new LiveAudio(getTargetContext().getCacheDir())) {
            long start = SystemClock.elapsedRealtime();
            AudioSource audio = new AudioSource(new AudioSource.Sink() {
                @Override public void level(float peak, double seconds) {}
                @Override public void samples(float[] pcm, int rate) throws Exception {
                    recording.append(pcm, rate);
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
            checkReplay(recording);
            checkExports(segments);
            return String.format(Locale.ROOT,
                    "%.1fs audio, %.1fs processing, %d updates, %d segments, %d speakers",
                    duration, processing, updates, segments.length(), speakers.size());
        }
    }

    private void checkReplay(LiveAudio recording) throws Exception {
        MediaPlayer player = new MediaPlayer();
        try {
            player.setDataSource(recording.finish());
            player.prepare();
            File exported = new File(getTargetContext().getCacheDir(), "check.wav");
            try {
                try (var stream = new FileOutputStream(exported)) {
                    recording.export(stream);
                }
                checkWave(exported, recording);
            } finally {
                exported.delete();
            }
            if (Math.abs(player.getDuration() - duration * 1000) > 10) {
                throw new AssertionError("Wrong replay length");
            }
        } finally {
            player.release();
        }
    }

    private void checkWave(File exported, LiveAudio recording) throws Exception {
        try (var file = new RandomAccessFile(exported, "r")) {
            if (file.readInt() != 0x52494646 || Integer.reverseBytes(file.readInt()) != file.length() - 8
                    || file.readInt() != 0x57415645) throw new AssertionError("Invalid RIFF/WAV");
            file.seek(24);
            int sampleRate = Integer.reverseBytes(file.readInt());
            file.seek(40);
            int size = Integer.reverseBytes(file.readInt());
            if (size != file.length() - 44 || Math.abs(size / (2.0 * sampleRate) - duration) > .001) {
                throw new AssertionError("Wrong WAV duration");
            }
            // Re-transcription must receive the original PCM without changing the saved WAV.
            var sink = new AudioSource.Sink() {
                @Override public void level(float peak, double seconds) {}
                @Override public void samples(float[] pcm, int rate) throws Exception {
                    if (rate != sampleRate) throw new AssertionError("Replay sample rate changed");
                    for (float sample : pcm) {
                        if (Math.round(sample * 32768) != Short.reverseBytes(file.readShort())) {
                            throw new AssertionError("Replay differs from saved waveform");
                        }
                    }
                }
            };
            recording.replay(new AudioSource(sink), sink);
            if (file.getFilePointer() != file.length()) throw new AssertionError("Short replay");
        }
    }

    private void checkExports(JSONArray segments) throws Exception {
        var ui = AppLanguage.ENGLISH.localize(getTargetContext());
        String srt = Transcript.export(ui, segments, true, Transcript.Format.SRT, "");
        String vtt = Transcript.export(ui, segments, false, Transcript.Format.VTT, "");
        String json = Transcript.export(ui, segments, false, Transcript.Format.JSON, "");
        if (!srt.startsWith("1\n") || !srt.contains("Speaker ") || !srt.contains(",")
                || !vtt.startsWith("WEBVTT\n\n") || vtt.contains("Speaker ") || !vtt.contains(".")
                || srt.split(" --> ").length != segments.length() + 1
                || vtt.split(" --> ").length != segments.length() + 1
                || new JSONArray(json).length() != segments.length() || json.contains("\"speaker\"")) {
            throw new AssertionError("Unexpected export content");
        }
        var adjacent = new JSONArray("[{start:1,end:2},{start:2,end:3}]");
        if (Transcript.activeIndex(adjacent, 999) != -1 || Transcript.activeIndex(adjacent, 1000) != 0
                || Transcript.activeIndex(adjacent, 2000) != 1 || Transcript.activeIndex(adjacent, 3000) != -1) {
            throw new AssertionError("Cue boundary mismatch");
        }
        var gapped = new JSONArray("[{start:1,end:2},{start:3,end:4}]");
        if (Transcript.adjacent(gapped, 0, true) != 1000 || Transcript.adjacent(gapped, 1800, true) != 3000
                || Transcript.adjacent(gapped, 2000, false) != 1000 || Transcript.adjacent(gapped, 3000, false) != 1000
                || Transcript.adjacent(gapped, 3000, true) != -1 || Transcript.adjacent(gapped, 1500, false) != -1) {
            throw new AssertionError("Segment navigation mismatch");
        }
    }
}
