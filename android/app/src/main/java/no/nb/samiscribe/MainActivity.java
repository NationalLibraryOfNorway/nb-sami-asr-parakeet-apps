package no.nb.samiscribe;

import android.Manifest;
import android.app.Activity;
import android.app.AlertDialog;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.database.Cursor;
import android.graphics.Typeface;
import android.net.Uri;
import android.os.Bundle;
import android.provider.OpenableColumns;
import android.text.SpannableStringBuilder;
import android.text.TextPaint;
import android.text.method.LinkMovementMethod;
import android.text.style.ClickableSpan;
import android.text.Spanned;
import android.text.style.ForegroundColorSpan;
import android.text.style.RelativeSizeSpan;
import android.text.style.StyleSpan;
import android.view.Menu;
import android.view.MenuItem;
import android.view.View;
import android.view.WindowManager;
import android.webkit.MimeTypeMap;
import android.widget.Button;
import android.widget.ImageButton;
import android.widget.PopupMenu;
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
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

public final class MainActivity extends Activity {
    private static final int PICK_AUDIO = 10, MICROPHONE = 11, SAVE_TRANSCRIPT = 12, SAVE_RECORDING = 13;
    private static final String REPOSITORY = "https://github.com/NationalLibraryOfNorway/nb-sami-asr-parakeet-apps";
    private SessionSettings settings;
    private TranscriptSearch search;
    private Uri sourceUri;
    private LiveAudio liveClip;
    private boolean savedText, savedAudio, saving;
    private Runnable afterSave;
    private static final String LANGUAGE = "interfaceLanguage";
    private AppLanguage language;
    private Context ui;
    private int statusId = R.string.ready, emptyId = R.string.empty;
    private String sourceName;
    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    private Button record, pause, file;
    private ImageButton copy, share, save;
    private Transcript.Format exportFormat;
    private Playback player, preview;
    private AlertDialog previewDialog;
    private int[] starts = {}, ends = {};
    private int highlighted = -1;
    private int selectionColor;
    private Switch timestamps, speakers, confidence;
    private TextView status, time, empty, disclaimer;
    private SegmentTextView transcript;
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
        pause = findViewById(R.id.pause_recording);
        file = findViewById(R.id.file);
        copy = findViewById(R.id.copy);
        share = findViewById(R.id.share);
        save = findViewById(R.id.save);

        timestamps = findViewById(R.id.timestamps);
        speakers = findViewById(R.id.speakers);
        confidence = findViewById(R.id.confidence);
        status = findViewById(R.id.status);
        time = findViewById(R.id.time);
        wave = findViewById(R.id.wave);
        scroll = findViewById(R.id.scroll);
        transcript = findViewById(R.id.transcript);
        empty = findViewById(R.id.empty);
        disclaimer = findViewById(R.id.disclaimer);
        selectionColor = transcript.getHighlightColor();

        var prefs = getPreferences(MODE_PRIVATE);
        timestamps.setChecked(prefs.getBoolean("times", true));
        speakers.setChecked(prefs.getBoolean("speakers", false));
        confidence.setChecked(prefs.getBoolean("confidence", false));
        confidence.setOnCheckedChangeListener((button, checked) -> {
            prefs.edit().putBoolean("confidence", checked).apply();
            if (!checked) transcript.hideScore();
            render();
        });
        timestamps.setOnCheckedChangeListener((button, checked) -> {
            prefs.edit().putBoolean("times", checked).apply();
            render();
        });
        speakers.setOnCheckedChangeListener((button, checked) -> {
            prefs.edit().putBoolean("speakers", checked).apply();
            if (checked && !analyzedSpeakers && segments.length() > 0) {
                toast(R.string.speakers_next);
            }
            render();
        });
        search = new TranscriptSearch(this);
        settings = new SessionSettings(this, timestamps, speakers, confidence, this::chooseLanguage, () -> {
            if (player != null) {
                player.speed(settings.speed());
                if (settings.follows()) {
                    highlighted = -1;
                    highlightAt(player.position());
                }
            }
        });
        if (android.os.Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT, this::back);
        }
        findViewById(R.id.more).setOnClickListener(this::more);
        findViewById(R.id.interface_language).setOnClickListener(v -> chooseLanguage());
        copy.setOnClickListener(v -> {
            String text = transcript.getText().toString();
            if (tooLong(text)) return;
            getSystemService(ClipboardManager.class).setPrimaryClip(
                    ClipData.newPlainText(ui.getString(R.string.transcript), text));
            if (android.os.Build.VERSION.SDK_INT < 33) toast(R.string.copied);
        });
        save.setOnClickListener(v -> settings.chooseFormat(segments.length() > 0, liveClip != null,
                format -> export(format, null)));
        share.setOnClickListener(v -> {
            String text = transcript.getText().toString();
            if (tooLong(text)) return;
            Intent send = new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, text);
            startActivity(Intent.createChooser(send, ui.getString(R.string.share_transcript)));
        });
        file.setOnClickListener(v -> pickAudio());
        pause.setOnClickListener(v -> togglePause());
        record.setOnClickListener(v -> {
            if (job != null) {
                stop();
            } else if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
                requestPermissions(new String[]{Manifest.permission.RECORD_AUDIO}, MICROPHONE);
            } else {
                chooseRecording();
            }
        });
        applyLanguage(AppLanguage.fromTag(prefs.getString(LANGUAGE, "")));
    }

    private void chooseLanguage() {
        AppLanguage[] choices = AppLanguage.values();
        String[] names = new String[choices.length];
        for (int i = 0; i < choices.length; i++) names[i] = choices[i].displayName;
        new AlertDialog.Builder(this).setTitle(ui.getString(R.string.interface_language))
                .setSingleChoiceItems(names, language.ordinal(), (dialog, index) -> {
                    dialog.dismiss();
                    AppLanguage selected = choices[index];
                    if (selected == language) return;
                    getPreferences(MODE_PRIVATE).edit().putString(LANGUAGE, selected.locale.getLanguage()).apply();
                    applyLanguage(selected);
                })
                .setNegativeButton(ui.getString(R.string.dismiss), null).show();
    }

    private void applyLanguage(AppLanguage selected) {
        // Keep this Activity, its audio worker, timers and original recognition segments alive.
        language = selected;
        ui = selected.localize(this);
        findViewById(R.id.root).setLayoutDirection(ui.getResources().getConfiguration().getLayoutDirection());
        View picker = findViewById(R.id.interface_language);
        picker.setContentDescription(ui.getString(R.string.language_action, selected.displayName));
        picker.setTooltipText(ui.getString(R.string.interface_language));
        describe(findViewById(R.id.more), R.string.more);
        search.localize(ui);
        settings.localize(ui, selected.displayName);
        TextView subtitle = findViewById(R.id.subtitle);
        subtitle.setText(ui.getString(R.string.subtitle, ui.getString(R.string.language),
                ui.getString(R.string.privacy)));
        TextView heading = findViewById(R.id.transcript_heading);
        heading.setText(ui.getString(R.string.transcript));
        disclaimer.setText(ui.getString(R.string.disclaimer));
        timestamps.setText(ui.getString(R.string.timestamps));
        speakers.setText(ui.getString(R.string.speakers));
        confidence.setText(ui.getString(R.string.confidence));
        confidence.setTooltipText(ui.getString(R.string.confidence_hint));
        file.setText(ui.getString(R.string.import_file));
        describe(copy, R.string.copy);
        describe(share, R.string.share);
        if (player != null) player.localize(ui);
        for (TextView view : new TextView[]{subtitle, heading, timestamps, speakers, confidence, file,
                status, empty, disclaimer, record, pause}) view.setTextLocale(selected.locale);
        messages(statusId, emptyId);
        controls();
        render();
    }

    private void messages(int statusId, int emptyId) {
        this.statusId = statusId;
        this.emptyId = emptyId;
        if (statusId == R.string.transcribing_file) {
            String name = sourceName == null ? ui.getString(R.string.audio_file) : sourceName;
            status.setText(ui.getString(statusId, name));
        } else {
            status.setText(ui.getString(statusId));
        }
        empty.setText(ui.getString(emptyId));
        disclaimer.setVisibility(statusId == R.string.ready ? View.VISIBLE : View.GONE);
    }

    private boolean tooLong(String text) {
        if (text.length() <= 300000) return false;
        toast(R.string.too_long);
        return true;
    }

    @Override public void onRequestPermissionsResult(int code, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(code, permissions, results);
        if (code != MICROPHONE) return;
        if (results.length > 0 && results[0] == PackageManager.PERMISSION_GRANTED) chooseRecording();
        else toast(R.string.enable_mic);
    }

    private void describe(View view, int title) {
        view.setContentDescription(ui.getString(title));
        view.setTooltipText(view.getContentDescription());
    }

    private void pickAudio() {
        if (player != null) player.pause();
        Intent pick = new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("audio/*")
                .addCategory(Intent.CATEGORY_OPENABLE);
        startActivityForResult(pick, PICK_AUDIO);
    }

    @Override protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (resultCode != RESULT_OK || data == null || data.getData() == null) {
            if (requestCode == SAVE_TRANSCRIPT || requestCode == SAVE_RECORDING) endExport(false);
            return;
        }
        if (requestCode == PICK_AUDIO) preview(data.getData());
        if (requestCode == SAVE_TRANSCRIPT || requestCode == SAVE_RECORDING) writeExport(data.getData(), requestCode);
    }

    private void preview(Uri uri) {
        View controls = getLayoutInflater().inflate(R.layout.player, null);
        var dialog = new AlertDialog.Builder(this).setTitle(ui.getString(R.string.audio_file))
                .setView(controls)
                .setPositiveButton(ui.getString(R.string.transcribe), (d, i) -> confirmStart(uri))
                .setNeutralButton(ui.getString(R.string.change), (d, i) -> pickAudio())
                .setNegativeButton(ui.getString(R.string.dismiss), null).create();
        previewDialog = dialog;
        var audio = new Playback(controls, ui, ignored -> {}, () -> toast(R.string.playback_failed));
        audio.speed(settings.speed());
        preview = audio;
        dialog.setOnDismissListener(d -> {
            audio.close();
            if (preview == audio) {
                preview = null;
                previewDialog = null;
            }
        });
        dialog.show();
        worker.execute(() -> {
            String name = filename(uri);
            if (name != null) runOnUiThread(() -> {
                if (dialog.isShowing()) dialog.setTitle(name);
            });
        });
        audio.load(uri, worker);
    }

    private String filename(Uri uri) {
        try (Cursor cursor = getContentResolver().query(uri,
                new String[]{OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (cursor != null && cursor.moveToFirst()) return cursor.getString(0);
        } catch (RuntimeException ignored) {
            // Some document providers omit display names.
        }
        return null;
    }

    // A null format denotes the WAV recording, never a text conversion.
    private void export(Transcript.Format format, Runnable success) {
        if (job != null || saving || (format == null ? liveClip == null : segments.length() == 0)) return;
        String base = sourceName == null ? "SamiScribe" : sourceName.replaceFirst("[.][^.]+$", "");
        String extension = format == null ? "wav" : format.extension();
        String filename = base.replace('/', '_') + "." + extension;
        // Use the provider's canonical type so duplicate names get "(1)" before the extension.
        String mime = MimeTypeMap.getSingleton().getMimeTypeFromExtension(extension);
        if (mime == null) mime = format == null ? "audio/wav" : format.mime;
        Intent save = new Intent(Intent.ACTION_CREATE_DOCUMENT)
                .setType(mime)
                .addCategory(Intent.CATEGORY_OPENABLE).putExtra(Intent.EXTRA_TITLE, filename);
        exportFormat = format;
        saving = true;
        afterSave = success;
        controls();
        render();
        try {
            startActivityForResult(save, format == null ? SAVE_RECORDING : SAVE_TRANSCRIPT);
        } catch (RuntimeException error) {
            endExport(false);
            toast(R.string.export_failed);
        }
    }

    private void endExport(boolean success) {
        Runnable resume = afterSave;
        afterSave = null;
        saving = false;
        controls();
        render();
        if (success && resume != null) resume.run();
    }

    private void writeExport(Uri uri, int request) {
        if (!saving) return;
        var format = exportFormat;
        var snapshot = segments;
        var audio = liveClip;
        boolean labels = speakers.isChecked();
        Context localized = ui;
        String displayed = format == Transcript.Format.TXT ? transcript.getText().toString() : "";
        worker.execute(() -> {
            boolean success = false;
            try {
                String text = request == SAVE_RECORDING ? null
                        : Transcript.export(localized, snapshot, labels, format, displayed);
                try (var output = getContentResolver().openOutputStream(uri, "wt")) {
                    if (output == null) throw new IOException("Cannot open destination");
                    if (text == null) audio.export(output);
                    else output.write(text.getBytes(StandardCharsets.UTF_8));
                }
                success = true;
            } catch (IOException | org.json.JSONException | RuntimeException ignored) {
                // Leave both the recording and the transcript intact if saving fails.
            }
            boolean saved = success;
            runOnUiThread(() -> {
                if (isDestroyed()) return;
                if (saved && request == SAVE_RECORDING) savedAudio = true;
                if (saved && request == SAVE_TRANSCRIPT) savedText = true;
                toast(saved ? (request == SAVE_RECORDING ? R.string.recording_saved : R.string.saved)
                        : R.string.export_failed);
                endExport(saved);
            });
        });
    }

    private void confirmStart(Uri uri) {
        protect(false, () -> start(uri, null));
    }

    private void chooseRecording() {
        if (job != null || saving) return;
        if (liveClip == null || sourceUri != null) {
            confirmStart(null);
            return;
        }
        if (player != null) player.pause();
        String[] options = {ui.getString(R.string.continue_recording), ui.getString(R.string.new_recording)};
        new AlertDialog.Builder(this).setTitle(ui.getString(R.string.record))
                .setItems(options, (dialog, index) -> {
                    if (index == 0) continueRecording();
                    else confirmStart(null);
                })
                .setNegativeButton(ui.getString(R.string.dismiss), null).show();
    }

    private void continueRecording() {
        if (job != null || saving || liveClip == null || sourceUri != null) return;
        search.hide();
        closePlayer();
        begin(new Job(null, null, speakers.isChecked(), liveClip));
    }

    // When both files need saving, resume the action only after both pickers
    // and both writes succeed. Cancelling either one returns to review.
    private void protect(boolean keepRecording, Runnable action) {
        if (job != null || saving) return;
        boolean text = segments.length() > 0 && !savedText;
        boolean audio = !keepRecording && liveClip != null && !savedAudio;
        if (!text && !audio) {
            action.run();
            return;
        }
        if (player != null) player.pause();
        int message = audio ? (text ? R.string.lose_both : R.string.lose_audio) : R.string.lose_text;
        new AlertDialog.Builder(this).setTitle(ui.getString(R.string.save_changes))
                .setMessage(ui.getString(message))
                .setPositiveButton(ui.getString(R.string.save_first), (dialog, which) -> {
                    Runnable next = audio ? () -> export(null, action) : action;
                    if (text) export(settings.format(), next);
                    else next.run();
                })
                .setNeutralButton(ui.getString(R.string.discard), (dialog, which) -> action.run())
                .setNegativeButton(ui.getString(R.string.dismiss), null).show();
    }

    private void reset(boolean keepRecording) {
        search.hide();
        closePlayer();
        if (!keepRecording) {
            if (liveClip != null) liveClip.close();
            liveClip = null;
            savedAudio = false;
        }
        savedText = false;
        sourceUri = null;
        sourceName = null;
        analyzedSpeakers = false;
        segments = new JSONArray();
        scroll.scrollTo(0, 0);
        time.setText(R.string.time_zero);
        wave.reset();
        messages(R.string.ready, R.string.empty);
        controls();
        render();
    }

    private void start(Uri uri, LiveAudio replay) {
        if (job != null || saving) return;
        reset(replay != null);
        analyzedSpeakers = speakers.isChecked();
        begin(new Job(uri, replay, analyzedSpeakers, null));
    }

    private void begin(Job next) {
        job = next;
        messages(R.string.preparing, job.live ? R.string.wait : R.string.opening);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        controls();
        render();
        worker.execute(job);
    }

    private void stop() {
        job.source.stop();
        messages(job.live ? R.string.finishing : R.string.cancelling, emptyId);
        controls();
    }

    private void togglePause() {
        if (job == null || !job.live || job.source.isStopped()) return;
        boolean paused = !job.source.isPaused();
        job.source.setPaused(paused);
        messages(paused ? R.string.paused : R.string.listening,
                paused ? R.string.pause_hint : R.string.waiting_for_speech);
        controls();
    }

    private void controls() {
        boolean busy = job != null;
        boolean review = player != null;
        View deck = findViewById(R.id.deck);
        int padding = dp(review ? 10 : 20);
        deck.setPadding(dp(18), padding, dp(18), padding);
        TextView source = findViewById(R.id.source);
        source.setVisibility(review ? View.VISIBLE : View.GONE);
        source.setText(sourceName == null ? ui.getString(R.string.finished) : sourceName);
        time.setTextSize(review ? 18 : 38);
        status.setVisibility(review ? View.GONE : View.VISIBLE);
        wave.getLayoutParams().height = dp(review ? 26 : 56);
        wave.requestLayout();
        speakers.setEnabled(!busy && !saving);
        timestamps.setEnabled(!saving);
        confidence.setEnabled(!saving);
        file.setEnabled(!saving);
        findViewById(R.id.more).setEnabled(!saving);
        findViewById(R.id.interface_language).setEnabled(!saving);
        file.setVisibility(busy ? View.GONE : View.VISIBLE);
        boolean live = busy && job.live;
        boolean paused = live && job.source.isPaused();
        pause.setVisibility(live ? View.VISIBLE : View.GONE);
        pause.setEnabled(live && !job.source.isStopped() && statusId != R.string.preparing);
        pause.setText(ui.getString(paused ? R.string.resume_recording : R.string.pause));
        pause.setCompoundDrawablesRelativeWithIntrinsicBounds(paused ? R.drawable.play : R.drawable.pause, 0, 0, 0);
        record.setEnabled(!saving && (!busy || !job.source.isStopped()));
        record.setText(ui.getString(!busy ? R.string.record : job.live ? R.string.stop : R.string.cancel));
        record.setCompoundDrawablesRelativeWithIntrinsicBounds(busy ? R.drawable.stop : R.drawable.record, 0, 0, 0);
        record.setBackgroundTintList(android.content.res.ColorStateList.valueOf(
                getColor(busy ? R.color.danger : R.color.teal)));
    }

    private void closePlayer() {
        if (player != null) player.close();
        player = null;
        findViewById(R.id.player).setVisibility(View.GONE);
    }

    private boolean openPlayer(Uri uri, LiveAudio audio) {
        var recording = audio == null ? null : audio.finish();
        if (audio != null && recording != null) liveClip = audio;
        if (uri == null && recording == null) {
            if (audio != null) audio.close();
            liveClip = null;
            toast(R.string.playback_failed);
            return false;
        }
        View controls = findViewById(R.id.player);
        controls.setVisibility(View.VISIBLE);
        player = new Playback(controls, ui, this::highlightAt, () -> {
            closePlayer();
            controls();
            render();
            toast(R.string.playback_failed);
        });
        player.speed(settings.speed());
        if (uri != null) player.load(uri, worker);
        else player.load(recording);
        return true;
    }

    private void render() {
        boolean hasText = segments.length() != 0;
        describe(save, liveClip == null ? R.string.save : R.string.export);
        empty.setVisibility(hasText ? View.GONE : View.VISIBLE);
        transcript.setVisibility(hasText ? View.VISIBLE : View.GONE);
        for (View button : new View[]{copy, share, save}) {
            boolean enabled = button == save ? job == null && !saving && (hasText || liveClip != null) : hasText;
            button.setEnabled(enabled);
            button.setAlpha(enabled ? 1f : .45f);
        }
        boolean interactive = player != null && hasText && timestamps.isChecked();
        starts = new int[segments.length()];
        ends = new int[segments.length()];
        var body = new SpannableStringBuilder();
        for (int i = 0; i < segments.length(); i++) {
            JSONObject part = segments.optJSONObject(i);
            if (part == null) continue;
            if (body.length() > 0) {
                body.append("\n\n");
                body.setSpan(new RelativeSizeSpan(.42f), body.length() - 1, body.length(), Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
            }
            int label = starts[i] = body.length();
            if (timestamps.isChecked()) body.append(Transcript.clock(part.optDouble("start", 0)));
            int speaker = part.optInt("speaker", 0);
            if (speakers.isChecked() && speaker > 0) {
                if (body.length() > label) body.append("  ·  ");
                body.append(ui.getString(R.string.speaker, speaker));
            }
            int flag = Spanned.SPAN_EXCLUSIVE_EXCLUSIVE;
            if (body.length() > label) {
                body.setSpan(new ForegroundColorSpan(getColor(R.color.teal)), label, body.length(), flag);
                body.setSpan(new StyleSpan(Typeface.BOLD), label, body.length(), flag);
                body.setSpan(new RelativeSizeSpan(.78f), label, body.length(), flag);
                body.append("\n");
            }
            int start = body.length();
            String text = part.optString("text");
            body.append(text);
            ends[i] = body.length();
            if (interactive && ends[i] > label) {
                int ms = (int) Math.round(part.optDouble("start", 0) * 1000);
                body.setSpan(new ClickableSpan() {
                    @Override public void updateDrawState(TextPaint paint) {}
                    @Override public void onClick(View widget) {
                        if (player != null) player.playAt(ms);
                    }
                }, label, ends[i], flag);
            }
            if (part.optBoolean("partial") && body.length() > start) {
                body.setSpan(new ForegroundColorSpan(getColor(R.color.muted)), start, body.length(), flag);
                body.setSpan(new StyleSpan(Typeface.ITALIC), start, body.length(), flag);
            }
            if (confidence.isChecked()) {
                ConfidenceSpan.annotate(body, start, text, part.optJSONArray("confidence"));
            }
        }
        boolean follow = !scroll.canScrollVertically(1);
        highlighted = -1;
        transcript.mark(-1, -1);
        transcript.setHighlightColor(interactive ? android.graphics.Color.TRANSPARENT : selectionColor);
        transcript.setTextIsSelectable(!interactive);
        if (interactive) transcript.setMovementMethod(LinkMovementMethod.getInstance());
        transcript.setText(body, TextView.BufferType.SPANNABLE);
        search.refresh();
        if (interactive) highlightAt(player.position());
        if (job != null && job.live && follow) scroll.post(() -> scroll.fullScroll(View.FOCUS_DOWN));
    }

    private void highlightAt(int ms) {
        if (!timestamps.isChecked() || segments.length() == 0) return;
        int next = Transcript.activeIndex(segments, ms);
        if (next == highlighted) return;
        highlighted = next;
        if (next < 0) {
            transcript.mark(-1, -1);
            return;
        }
        transcript.mark(starts[next], ends[next]);
        transcript.post(() -> {
            if (next == highlighted && settings.follows() && !search.visible()) {
                TranscriptSearch.reveal(scroll, transcript, starts[next], ends[next]);
            }
        });
    }

    private MenuItem item(Menu menu, String title, boolean enabled, Runnable callback) {
        return menu.add(title).setEnabled(enabled).setOnMenuItemClickListener(row -> {
            callback.run();
            return true;
        });
    }

    private void more(View anchor) {
        var popup = new PopupMenu(this, anchor);
        Menu menu = popup.getMenu();
        boolean idle = job == null;
        boolean text = idle && segments.length() > 0;
        item(menu, ui.getString(R.string.find), text, () -> {
            if (player != null) player.pause();
            search.show();
        });
        if (player != null) {
            var playback = menu.addSubMenu(ui.getString(R.string.playback));
            boolean timed = timestamps.isChecked() && text;
            int pos = player.position();
            item(playback, settings.speedLabel(), true, settings::chooseSpeed);
            item(playback, ui.getString(R.string.follow), true, () -> settings.follow(!settings.follows()))
                    .setCheckable(true).setChecked(settings.follows());
            item(playback, ui.getString(R.string.previous_segment),
                    timed && Transcript.adjacent(segments, pos, false) >= 0, () -> jump(false));
            item(playback, ui.getString(R.string.next_segment),
                    timed && Transcript.adjacent(segments, pos, true) >= 0, () -> jump(true));
            item(playback, ui.getString(R.string.skip_back, settings.skip()), true, () -> skip(-1));
            item(playback, ui.getString(R.string.skip_forward, settings.skip()), true, () -> skip(1));
        }
        item(menu, ui.getString(R.string.again), idle && (sourceUri != null || liveClip != null),
                () -> protect(true, () -> start(sourceUri, liveClip)));
        item(menu, ui.getString(R.string.save) + " (." + settings.format().extension() + ")", text,
                () -> export(settings.format(), null));
        if (liveClip != null) {
            item(menu, ui.getString(R.string.export_wav), idle, () -> export(null, null));
        }
        if (settings.recent.enabled()) {
            String[] names = settings.recent.names();
            item(menu, ui.getString(R.string.recent), idle && names.length > 0, () -> {
                if (player != null) player.pause();
                new AlertDialog.Builder(this).setTitle(ui.getString(R.string.recent))
                        .setItems(names, (d, n) -> preview(settings.recent.uri(n)))
                        .setNeutralButton(ui.getString(R.string.clear_history), (d, n) -> settings.recent.clear())
                        .setNegativeButton(ui.getString(R.string.dismiss), null).show();
            });
        }
        item(menu, ui.getString(R.string.clear), idle && (text || liveClip != null || sourceUri != null),
                () -> protect(false, () -> reset(false)));
        item(menu, ui.getString(R.string.settings), true, settings::show);
        var help = menu.addSubMenu(ui.getString(R.string.help));
        item(help, ui.getString(R.string.quick_start), true, () -> new AlertDialog.Builder(this)
                .setTitle(ui.getString(R.string.quick_start))
                .setMessage(ui.getString(R.string.instructions) + "\n\n" + ui.getString(R.string.confidence_hint))
                .setPositiveButton(ui.getString(R.string.close), null).show());
        item(help, ui.getString(R.string.about), true, this::about);
        item(help, ui.getString(R.string.accuracy), idle, () -> openWebsite("#transcription-accuracy"));
        item(help, ui.getString(R.string.updates), idle, () -> openWebsite("/releases/latest"));
        item(help, ui.getString(R.string.report), idle, () -> openWebsite("/issues/new"));
        popup.show();
    }

    private void skip(int direction) {
        if (player != null) player.skip(direction * settings.skip() * 1000);
    }

    private void jump(boolean next) {
        if (player == null) return;
        int target = Transcript.adjacent(segments, player.position(), next);
        if (target >= 0) player.playAt(target);
    }

    private void openWebsite(String suffix) {
        try {
            startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(REPOSITORY + suffix)));
        } catch (android.content.ActivityNotFoundException ignored) {
            toast(R.string.no_browser);
        }
    }

    private String version() {
        try {
            return getPackageManager().getPackageInfo(getPackageName(), 0).versionName;
        } catch (PackageManager.NameNotFoundException ignored) {
            return "";
        }
    }

    // Android 13+ uses the platform dispatcher registered in onCreate. Older versions enter here.
    @android.annotation.SuppressLint("GestureBackNavigation")
    @SuppressWarnings("deprecation")
    @Override public void onBackPressed() { back(); }

    private void back() {
        if (search.visible()) search.hide();
        else if (saving) toast(R.string.saving);
        else if (job != null) {
            if (!job.source.isStopped()) {
                var current = job;
                new AlertDialog.Builder(this).setTitle(ui.getString(job.live ? R.string.stop : R.string.cancel))
                        .setMessage(ui.getString(R.string.stop_first))
                        .setPositiveButton(ui.getString(job.live ? R.string.stop : R.string.cancel),
                                (d, i) -> { if (job == current) stop(); })
                        .setNegativeButton(ui.getString(R.string.dismiss), null).show();
            }
        } else protect(false, this::finish);
    }

    private void about() {
        StringBuilder text = new StringBuilder(ui.getString(R.string.disclaimer)).append("\n\n")
                .append(ui.getString(R.string.about_text)).append("\n\n");
        try (var input = new BufferedReader(new InputStreamReader(getAssets().open("NOTICE.txt"),
                StandardCharsets.UTF_8))) {
            for (String line; (line = input.readLine()) != null;) text.append(line).append('\n');
        } catch (IOException e) {
            text.append(ui.getString(R.string.no_credits));
        }
        new AlertDialog.Builder(this).setTitle(ui.getString(R.string.app_name) + " " + version()).setMessage(text)
                .setPositiveButton(ui.getString(R.string.close), null).show();
    }

    private int dp(int value) { return Math.round(value * getResources().getDisplayMetrics().density); }
    private void toast(int message) { Toast.makeText(this, ui.getString(message), Toast.LENGTH_LONG).show(); }

    @Override protected void onStop() {
        if (preview != null) preview.pause();
        if (player != null) player.pause();
        if (job != null && job.live && !job.source.isStopped()) stop();
        super.onStop();
    }

    @Override protected void onDestroy() {
        closePlayer();
        if (liveClip != null) liveClip.close();
        if (preview != null) preview.close();
        if (previewDialog != null) previewDialog.dismiss();
        if (job != null) job.source.stop();
        job = null;
        worker.shutdownNow();
        super.onDestroy();
    }

    private final class Job implements Runnable, AudioSource.Sink {
        final AudioSource source = new AudioSource(this);
        final Uri uri;
        final LiveAudio replay;
        final LiveAudio previous;
        final JSONArray previousText;
        final double offset;
        final int lastSpeaker;
        final boolean live, diarize;
        SpeechEngine engine;
        LiveAudio recording;
        double duration;

        Job(Uri uri, LiveAudio replay, boolean diarize, LiveAudio previous) {
            this.uri = uri;
            this.replay = replay;
            this.live = uri == null && replay == null;
            this.diarize = diarize;
            this.previous = previous;
            previousText = previous == null ? null : segments;
            offset = previous == null ? 0 : previous.seconds();
            lastSpeaker = previous == null ? 0 : Transcript.highestSpeaker(previousText);
        }

        void ui(Runnable update) {
            runOnUiThread(() -> { if (job == this) update.run(); });
        }

        @Override public void run() {
            try (SpeechEngine session = new SpeechEngine(getApplicationContext(), diarize, live)) {
                engine = session;
                if (live) {
                    recording = previous == null ? new LiveAudio(getCacheDir())
                            : previous.copyForContinuation(getCacheDir(), source::isStopped);
                    if (recording == null) {
                        ui(() -> finishContinuation(0));
                        return;
                    }
                }
                String name = uri == null ? null : filename(uri);
                ui(() -> {
                    if (source.isStopped()) return;
                    sourceName = name;
                    sourceUri = uri;
                    messages(live ? R.string.listening : R.string.transcribing_file,
                            live ? R.string.waiting_for_speech : R.string.transcribing);
                    controls();
                });
                int rate = live ? source.microphone(settings.microphone())
                        : replay != null ? replay.replay(source, this) : source.file(getApplicationContext(), uri);
                boolean cancel = !live && source.isStopped();
                if (!cancel && duration > 0) samples(null, rate);
                runOnUiThread(() -> {
                    if (job != this) {
                        if (recording != null) recording.close();
                        return;
                    }
                    if (previous != null) {
                        finishContinuation(0);
                        return;
                    }
                    if (replay != null) openPlayer(null, replay);
                    else if (!cancel && duration > 0) {
                        openPlayer(uri, recording);
                        settings.recent.remember(uri, sourceName);
                    } else if (recording != null) recording.close();
                    finish(cancel ? R.string.cancelled : R.string.finished, 0);
                });
            } catch (Exception | LinkageError e) {
                int reason = e instanceof AudioProblem problem ? problem.messageId
                        : engine == null ? R.string.models_failed
                        : live ? R.string.mic_unavailable : R.string.try_file;
                runOnUiThread(() -> {
                    if (job != this) {
                        if (recording != null) recording.close();
                        return;
                    }
                    if (previous != null) {
                        finishContinuation(reason);
                        return;
                    }
                    // If capture was interrupted, preserve audio already received for export.
                    if (replay != null) openPlayer(null, replay);
                    else if (recording != null && duration > 0) openPlayer(null, recording);
                    else if (recording != null) recording.close();
                    finish(R.string.failed, reason);
                });
            }
        }

        @Override public void samples(float[] pcm, int rate) throws Exception {
            if (pcm != null) {
                duration += pcm.length / (double) rate;
                if (live) {
                    boolean stored = recording.append(pcm, rate);
                    if (!stored && previous != null) throw new AudioProblem(R.string.continue_failed);
                }
            }
            JSONArray update = engine.feed(pcm, rate);
            if (update == null) return;
            var combined = previous == null ? update : Transcript.continued(previousText, update, offset, lastSpeaker);
            ui(() -> {
                segments = combined;
                render();
            });
        }

        @Override public void level(float peak, double seconds) {
            ui(() -> {
                wave.push(peak);
                time.setText(Transcript.clock(offset + seconds));
            });
        }

        void finishContinuation(int problem) {
            if (problem == 0 && duration > 0 && openPlayer(null, recording)) {
                previous.close();
                savedAudio = false;
                if (segments.length() > previousText.length()) savedText = false;
                analyzedSpeakers |= diarize;
                duration = recording.seconds();
            } else {
                // Zero samples, an interrupted capture or an invalid new WAV
                // leaves the original audio, transcript and saved flags intact.
                if (problem == 0 && duration > 0) problem = R.string.continue_failed;
                if (recording != null) recording.close();
                duration = offset;
                segments = previousText;
                openPlayer(null, previous);
            }
            finish(problem == 0 ? R.string.finished : R.string.failed, problem);
        }

        void finish(int message, int problem) {
            getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            job = null;
            time.setText(Transcript.clock(duration));
            messages(message, problem != 0 || duration == 0 ? R.string.empty : R.string.no_speech);
            controls();
            render();
            if (problem != 0) {
                String explanation = ui.getString(problem);
                if (previous != null) explanation += "\n\n" + ui.getString(R.string.kept_recording);
                new AlertDialog.Builder(MainActivity.this).setTitle(ui.getString(message))
                        .setMessage(explanation)
                        .setPositiveButton(ui.getString(R.string.close), null).show();
            }
        }
    }
}
