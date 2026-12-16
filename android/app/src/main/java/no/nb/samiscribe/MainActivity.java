package no.nb.samiscribe;

import android.Manifest;
import android.app.Activity;
import android.app.AlertDialog;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.graphics.Typeface;
import android.net.Uri;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.text.SpannableStringBuilder;
import android.text.Spanned;
import android.text.style.ForegroundColorSpan;
import android.text.style.RelativeSizeSpan;
import android.text.style.StyleSpan;
import android.view.View;
import android.view.WindowManager;
import android.widget.Button;
import android.widget.ScrollView;
import android.widget.Switch;
import android.widget.TextView;
import android.widget.Toast;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.BufferedReader;
import java.io.IOException;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

public final class MainActivity extends Activity {
    private static final int PICK_AUDIO = 10, MICROPHONE = 11;
    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    private Button record, file, copy, share;
    private Switch timestamps, speakers;
    private TextView status, time, transcript, empty;
    private Waveform wave;
    private ScrollView scroll;
    private JSONArray segments = new JSONArray();
    private Job job;
    private boolean analyzedSpeakers;

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        setContentView(R.layout.main);
        View root = findViewById(R.id.root);
        root.setOnApplyWindowInsetsListener((view, insets) -> {
            int side = Math.max(dp(18), (getResources().getDisplayMetrics().widthPixels - dp(680)) / 2);
            view.setPadding(side + insets.getSystemWindowInsetLeft(), insets.getSystemWindowInsetTop(),
                    side + insets.getSystemWindowInsetRight(), insets.getSystemWindowInsetBottom());
            return insets.consumeSystemWindowInsets();
        });
        record = findViewById(R.id.record);
        file = findViewById(R.id.file);
        copy = findViewById(R.id.copy);
        share = findViewById(R.id.share);
        timestamps = findViewById(R.id.timestamps);
        speakers = findViewById(R.id.speakers);
        status = findViewById(R.id.status);
        time = findViewById(R.id.time);
        wave = findViewById(R.id.wave);
        scroll = findViewById(R.id.scroll);
        transcript = findViewById(R.id.transcript);
        empty = findViewById(R.id.empty);

        var prefs = getPreferences(MODE_PRIVATE);
        timestamps.setChecked(prefs.getBoolean("times", true));
        speakers.setChecked(prefs.getBoolean("speakers", false));
        timestamps.setOnCheckedChangeListener((button, checked) -> {
            prefs.edit().putBoolean("times", checked).apply();
            render();
        });
        speakers.setOnCheckedChangeListener((button, checked) -> {
            prefs.edit().putBoolean("speakers", checked).apply();
            if (checked && !analyzedSpeakers && segments.length() > 0) {
                toast("Speaker labels will be added to the next transcription.");
            }
            render();
        });
        findViewById(R.id.about).setOnClickListener(v -> about());
        copy.setOnClickListener(v -> {
            String text = transcript.getText().toString();
            if (tooLong(text)) return;
            getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("Transcript", text));
            if (android.os.Build.VERSION.SDK_INT < 33) toast("Copied");
        });
        share.setOnClickListener(v -> {
            String text = transcript.getText().toString();
            if (tooLong(text)) return;
            Intent send = new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text);
            startActivity(Intent.createChooser(send, "Share transcript"));
        });
        file.setOnClickListener(v -> {
            Intent pick = new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("audio/*")
                    .addCategory(Intent.CATEGORY_OPENABLE);
            startActivityForResult(pick, PICK_AUDIO);
        });
        record.setOnClickListener(v -> {
            if (job != null) {
                stop();
            } else if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
                requestPermissions(new String[]{Manifest.permission.RECORD_AUDIO}, MICROPHONE);
            } else {
                confirmStart(null);
            }
        });
        controls();
        render();
    }

    private boolean tooLong(String text) {
        if (text.length() <= 300000) return false;
        toast("Transcript too long to send at once. Select a smaller section to copy.");
        return true;
    }

    @Override public void onRequestPermissionsResult(int code, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(code, permissions, results);
        if (code != MICROPHONE) return;
        if (results.length > 0 && results[0] == PackageManager.PERMISSION_GRANTED) confirmStart(null);
        else toast("Enable microphone access in Settings to use live transcription.");
    }

    @Override protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode == PICK_AUDIO && resultCode == RESULT_OK && data != null && data.getData() != null) {
            confirmStart(data.getData());
        }
    }

    private void confirmStart(Uri uri) {
        if (segments.length() == 0) start(uri);
        else new AlertDialog.Builder(this).setTitle("Replace this transcript?")
                .setMessage("Copy or share it first if you want to keep it.")
                .setPositiveButton("Replace", (dialog, which) -> start(uri))
                .setNegativeButton("Cancel", null).show();
    }

    private void start(Uri uri) {
        if (job != null) return;
        analyzedSpeakers = speakers.isChecked();
        job = new Job(uri, analyzedSpeakers);
        segments = new JSONArray();
        scroll.scrollTo(0, 0);
        time.setText(R.string.time_zero);
        wave.reset();
        status.setText("Preparing on-device models…");
        empty.setText(uri == null ? "Wait for “Listening” before speaking." : "Opening your audio file…");
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        controls();
        render();
        worker.execute(job);
    }

    private void stop() {
        job.source.stop();
        status.setText(job.live ? "Finishing transcript…" : "Cancelling…");
        record.setEnabled(false);
    }

    private void controls() {
        boolean busy = job != null;
        speakers.setEnabled(!busy);
        file.setVisibility(busy ? View.GONE : View.VISIBLE);
        record.setEnabled(true);
        record.setText(!busy ? R.string.record : job.live ? R.string.stop : R.string.cancel);
        record.setCompoundDrawablesRelativeWithIntrinsicBounds(busy ? R.drawable.stop : R.drawable.record, 0, 0, 0);
        record.setBackgroundTintList(android.content.res.ColorStateList.valueOf(
                getColor(busy ? R.color.danger : R.color.teal)));
    }

    private void render() {
        boolean hasText = segments.length() != 0;
        empty.setVisibility(hasText ? View.GONE : View.VISIBLE);
        transcript.setVisibility(hasText ? View.VISIBLE : View.GONE);
        for (Button button : new Button[]{copy, share}) {
            button.setEnabled(hasText);
            button.setAlpha(hasText ? 1f : .45f);
        }
        var body = new SpannableStringBuilder();
        for (int i = 0; i < segments.length(); i++) {
            JSONObject part = segments.optJSONObject(i);
            if (part == null) continue;
            if (body.length() > 0) body.append("\n\n");
            int label = body.length();
            if (timestamps.isChecked()) body.append(clock(part.optDouble("start", 0)));
            int speaker = part.optInt("speaker", 0);
            if (speakers.isChecked() && speaker > 0) {
                if (body.length() > label) body.append("  ·  ");
                body.append("Speaker ").append(Integer.toString(speaker));
            }
            int flag = Spanned.SPAN_EXCLUSIVE_EXCLUSIVE;
            if (body.length() > label) {
                body.setSpan(new ForegroundColorSpan(getColor(R.color.teal)), label, body.length(), flag);
                body.setSpan(new StyleSpan(Typeface.BOLD), label, body.length(), flag);
                body.setSpan(new RelativeSizeSpan(.78f), label, body.length(), flag);
                body.append("\n");
            }
            int start = body.length();
            body.append(part.optString("text"));
            if (part.optBoolean("partial") && body.length() > start) {
                body.setSpan(new ForegroundColorSpan(getColor(R.color.muted)), start, body.length(), flag);
                body.setSpan(new StyleSpan(Typeface.ITALIC), start, body.length(), flag);
            }
        }
        boolean follow = !scroll.canScrollVertically(1);
        transcript.setText(body);
        if (job != null && job.live && follow) scroll.post(() -> scroll.fullScroll(View.FOCUS_DOWN));
    }

    private static String clock(double seconds) {
        long s = (long) seconds;
        String minutes = String.format(Locale.ROOT, "%02d:%02d", (s / 60) % 60, s % 60);
        return s < 3600 ? minutes : (s / 3600) + ":" + minutes;
    }

    private void about() {
        StringBuilder text = new StringBuilder("Audio is processed on this device. Recordings and transcripts "
                + "are not saved automatically. Turn on Speakers before starting to estimate who spoke when.\n\n");
        try (var input = new BufferedReader(new InputStreamReader(getAssets().open("NOTICE.txt"),
                StandardCharsets.UTF_8))) {
            for (String line; (line = input.readLine()) != null;) text.append(line).append('\n');
        } catch (IOException e) {
            text.append("Model credits unavailable.");
        }
        new AlertDialog.Builder(this).setTitle("Sámi Scribe").setMessage(text)
                .setPositiveButton("Close", null).show();
    }

    private int dp(int value) { return Math.round(value * getResources().getDisplayMetrics().density); }
    private void toast(String message) { Toast.makeText(this, message, Toast.LENGTH_LONG).show(); }

    @Override protected void onStop() {
        if (job != null && job.live && !job.source.isStopped()) stop();
        super.onStop();
    }

    @Override protected void onDestroy() {
        if (job != null) job.source.stop();
        job = null;
        worker.shutdownNow();
        super.onDestroy();
    }

    private final class Job implements Runnable, AudioSource.Sink {
        final AudioSource source = new AudioSource(this);
        final Uri uri;
        final boolean live, diarize;
        SpeechEngine engine;
        double duration;

        Job(Uri uri, boolean diarize) {
            this.uri = uri;
            this.live = uri == null;
            this.diarize = diarize;
        }

        void ui(Runnable update) {
            runOnUiThread(() -> { if (job == this) update.run(); });
        }

        @Override public void run() {
            try (SpeechEngine session = new SpeechEngine(getApplicationContext(), diarize, live)) {
                engine = session;
                String name = live ? "Listening" : "Transcribing · " + filename();
                ui(() -> {
                    if (!source.isStopped()) status.setText(name);
                    empty.setText(live ? "Listening for speech…" : "Transcribing on this device…");
                });
                int rate = live ? source.microphone() : source.file(getApplicationContext(), uri);
                boolean cancel = !live && source.isStopped();
                if (!cancel && duration > 0) samples(null, rate);
                ui(() -> finish(cancel ? "Import cancelled" : "Finished", null));
            } catch (Exception | LinkageError e) {
                ui(() -> finish("Unable to transcribe", e));
            }
        }

        private String filename() {
            try (Cursor cursor = getContentResolver().query(uri,
                    new String[]{OpenableColumns.DISPLAY_NAME}, null, null, null)) {
                if (cursor != null && cursor.moveToFirst()) return cursor.getString(0);
            } catch (RuntimeException ignored) {
                // Some document providers omit display names.
            }
            return "Audio file";
        }

        @Override public void samples(float[] pcm, int rate) throws Exception {
            if (pcm != null) duration += pcm.length / (double) rate;
            JSONArray update = engine.feed(pcm, rate);
            if (update != null) ui(() -> {
                segments = update;
                render();
            });
        }

        @Override public void level(float peak, double seconds) {
            ui(() -> {
                wave.push(peak);
                time.setText(clock(seconds));
            });
        }

        void finish(String message, Throwable error) {
            getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            job = null;
            time.setText(clock(duration));
            status.setText(message);
            controls();
            if (error == null) {
                if (segments.length() == 0) empty.setText(duration == 0 ? getString(R.string.empty)
                        : "No speech detected. Try a clearer recording.");
            } else {
                empty.setText(R.string.empty);
                String reason = error.getMessage();
                if (reason == null || reason.isEmpty()) reason = "Try another audio file or input.";
                new AlertDialog.Builder(MainActivity.this).setTitle(message).setMessage(reason)
                        .setPositiveButton("Close", null).show();
            }
        }
    }
}
