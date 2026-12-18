package no.nb.samiscribe;

import android.app.Activity;
import android.app.Instrumentation;
import android.media.MediaPlayer;
import android.net.Uri;
import android.os.Bundle;
import android.os.SystemClock;
import android.text.SpannableStringBuilder;

import org.json.JSONArray;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileOutputStream;
import java.io.RandomAccessFile;
import java.io.InputStream;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.util.HashSet;
import java.util.Locale;
import java.util.Set;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.FutureTask;
import java.util.concurrent.TimeUnit;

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
            checkPause();
            checkContinuation();
            checkConfidence();
            result.putString("result", transcribe(clip));
            finish(Activity.RESULT_OK, result);
        } catch (Throwable problem) {
            result.putString("error", android.util.Log.getStackTraceString(problem));
            finish(Activity.RESULT_CANCELED, result);
        } finally {
            clip.delete();
        }
    }

    private void checkPause() throws Exception {
        // Interrupt reads 2 and 4 with Pause, then resume once and stop while
        // paused. No sample from the paused intervals can reach the recognizer.
        var first = new CountDownLatch(1);
        var second = new CountDownLatch(1);
        var pcm = new java.util.ArrayList<Integer>();
        double[] elapsed = {0};
        var source = new AudioSource(new AudioSource.Sink() {
            @Override public void level(float peak, double seconds) { elapsed[0] = seconds; }
            @Override public void samples(float[] block, int rate) {
                for (float sample : block) pcm.add(Math.round(sample * 32768));
            }
        });
        var mic = new AudioSource.Microphone() {
            int calls, starts;
            boolean released;
            @Override public void start() { ++starts; }
            @Override public int read(short[] data, int offset) {
                data[offset] = (short) ++calls;
                if (calls == 2 || calls == 4) source.setPaused(true);
                if (calls > 4) source.stop();
                return 1;
            }
            @Override public void pause() { (starts == 1 ? first : second).countDown(); }
            @Override public void release() { released = true; }
        };
        var run = new FutureTask<>(() -> source.capture(mic));
        new Thread(run).start();
        try {
            if (!first.await(5, TimeUnit.SECONDS) || !source.isPaused()) throw new AssertionError("Pause failed");
            source.setPaused(false);
            if (!second.await(5, TimeUnit.SECONDS) || !source.isPaused()) throw new AssertionError("Resume failed");
        } finally {
            source.stop();
        }
        int rate = run.get(5, TimeUnit.SECONDS);
        if (mic.starts != 2 || !mic.released || elapsed[0] != 2.0 / rate || !pcm.equals(java.util.Arrays.asList(1, 3))) {
            throw new AssertionError("Pause altered the recording or clock");
        }
    }

    private void checkContinuation() throws Exception {
        var cache = getTargetContext().getCacheDir();
        try (var original = new LiveAudio(cache)) {
            original.append(new float[]{.5f, -.5f, 0}, 16000);
            original.finish();
            byte[] before = wav(original);
            if (original.copyForContinuation(cache, () -> true) != null) {
                throw new AssertionError("Cancelled copy returned a partial WAV");
            }
            try (var staged = original.copyForContinuation(cache, () -> false)) {
                staged.append(new float[]{.25f, -.25f}, 16000);
                staged.finish();
                var bytes = ByteBuffer.wrap(wav(staged)).order(ByteOrder.LITTLE_ENDIAN);
                if (bytes.remaining() != 54 || bytes.getInt(40) != 10 || staged.seconds() != 5.0 / 16000) {
                    throw new AssertionError("Wrong appended WAV length");
                }
                bytes.position(44);
                for (int sample : new int[]{16384, -16384, 0, 8192, -8192}) {
                    if (bytes.getShort() != sample) throw new AssertionError("Wrong appended PCM");
                }
            }
            try (var failed = original.copyForContinuation(cache, () -> false)) {
                if (failed.append(new float[]{1}, 8000)) throw new AssertionError("Mixed sample rates");
            }
            if (!java.util.Arrays.equals(before, wav(original))) throw new AssertionError("Rollback changed WAV");
        }
        // Include trailing silence and a non-integral millisecond boundary.
        double offset = 393598 / 16000.;
        var previous = new JSONArray("[{start:1,end:20,text:'old',speaker:2}]");
        var update = new JSONArray("[{start:1,end:3,text:'new',speaker:1,partial:true,confidence:[0.5]}]");
        var result = Transcript.continued(previous, update, offset, Transcript.highestSpeaker(previous));
        var last = result.getJSONObject(1);
        if (result.length() != 2 || last.getDouble("start") != offset + 1 || last.getDouble("end") != offset + 3
                || last.getInt("speaker") != 3 || !last.getBoolean("partial")
                || last.getJSONArray("confidence").getDouble(0) != .5
                || previous.length() != 1 || update.getJSONObject(0).getDouble("start") != 1
                || Transcript.continued(previous, new JSONArray(), offset, 2).length() != 1) {
            throw new AssertionError("Continuation shifted old text or reused a speaker");
        }
    }

    private void checkConfidence() throws Exception {
        String label = "00:00  ·  Speaker 1\n";
        String text = "Árra  dál!\nMun\u00a0lean\u2003dáppe. Buorre beaivi!";
        var body = new SpannableStringBuilder(label + text);
        var scores = new JSONArray("[0.83,null,0.975,0,1,0.999,0.004]");
        ConfidenceSpan.annotate(body, label.length(), text, scores);
        var spans = body.getSpans(0, body.length(), ConfidenceSpan.class);
        if (spans.length != 6 || !spans[0].label.equals("83%") || !spans[1].label.equals("98%")
                || !spans[2].label.equals("0%") || !spans[3].label.equals(">99%")
                || !spans[4].label.equals(">99%") || !spans[5].label.equals("<1%")
                || body.getSpanStart(spans[0]) != label.length() || body.getSpanStart(spans[1]) != body.toString().indexOf("Mun")
                || !body.toString().equals(label + text)) throw new AssertionError("Word alignment or visible text changed");
        for (var invalid : new JSONArray[]{null, new JSONArray("[0.5]"), new JSONArray("[null,-1,2,'0.5',false,null,null]")}) {
            var clean = new SpannableStringBuilder(text);
            ConfidenceSpan.annotate(clean, 0, text, invalid);
            if (clean.getSpans(0, clean.length(), ConfidenceSpan.class).length != 0) {
                throw new AssertionError("Displayed unavailable or misaligned scores");
            }
        }
        var bands = new SpannableStringBuilder("a b c d e f g");
        ConfidenceSpan.annotate(bands, 0, bands.toString(), new JSONArray("[0.2,0.6,0.7,0.8,0.85,0.9,0.99]"));
        int[] ink = {0xffb42332, 0xffb63a14, 0xffa84706, 0xff945900, 0xff806400, 0xff58730e, 0xff08734b};
        for (int i = 0; i < ink.length; i++) {
            var word = bands.getSpans(2 * i, 2 * i + 1, ConfidenceSpan.class);
            if (word.length != 1 || word[0].getForegroundColor() != ink[i]) {
                throw new AssertionError("Wrong confidence color for band " + i);
            }
        }
        var parts = new JSONArray().put(new org.json.JSONObject().put("text", text).put("start", 0)
                .put("end", 1).put("speaker", 1).put("confidence", scores));
        var ui = AppLanguage.ENGLISH.localize(getTargetContext());
        for (var format : Transcript.Format.values()) {
            String saved = Transcript.export(ui, parts, true, format, body.toString());
            if (saved.contains("%") || saved.contains("confidence") || saved.contains("0.975")) {
                throw new AssertionError("Confidence leaked into " + format);
            }
        }
    }

    private static byte[] wav(LiveAudio audio) throws Exception {
        var bytes = new ByteArrayOutputStream();
        audio.export(bytes);
        return bytes.toByteArray();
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
            int scored = 0;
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
                var confidence = item.optJSONArray("confidence");
                if (confidence != null) {
                    for (int j = 0; j < confidence.length(); j++) if (!confidence.isNull(j)) ++scored;
                }
            }
            if (speakers.size() < (expectTwo ? 2 : 1)) throw new AssertionError("Missing speaker labels");
            checkReplay(recording);
            checkExports(segments);
            return String.format(Locale.ROOT,
                    "%.1fs audio, %.1fs processing, %d updates, %d segments, %d speakers, %d scored words",
                    duration, processing, updates, segments.length(), speakers.size(), scored);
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
