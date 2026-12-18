package no.nb.samiscribe;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Context;
import android.content.SharedPreferences;
import android.media.AudioDeviceInfo;
import android.media.AudioManager;
import android.view.Gravity;
import android.view.View;
import android.widget.Button;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.Switch;

import java.util.ArrayList;
import java.util.function.Consumer;
import java.util.function.IntConsumer;

/** Persistent controls shared by the toolbar, overflow menu and settings sheet. */
final class SessionSettings {
    private static final float[] RATES = {0.5f, 0.75f, 1f, 1.25f, 1.5f, 2f};
    private static final int[] SKIPS = {5, 10, 15, 30};
    private final Activity host;
    private final SharedPreferences preferences;
    private final Switch timestamps;
    private final Switch speakers;
    private final Switch confidence;
    private final Runnable changed;
    private final Runnable languagePicker;
    final RecentAudio recent;
    private Context ui;
    private String language;

    SessionSettings(Activity host, Switch timestamps, Switch speakers, Switch confidence,
                    Runnable languagePicker, Runnable changed) {
        this.host = host;
        preferences = host.getPreferences(Context.MODE_PRIVATE);
        recent = new RecentAudio(host, preferences);
        this.timestamps = timestamps;
        this.speakers = speakers;
        this.confidence = confidence;
        this.languagePicker = languagePicker;
        this.changed = changed;
    }

    void localize(Context context, String language) {
        ui = context;
        this.language = language;
    }

    private int index(String key, int fallback, int count) {
        int n = preferences.getInt(key, fallback);
        return (n >= 0 && n < count) ? n : fallback;
    }

    boolean follows() { return preferences.getBoolean("follow", true); }
    void follow(boolean enabled) {
        preferences.edit().putBoolean("follow", enabled).apply();
        changed.run();
    }

    float speed() { return RATES[index("speed", 2, RATES.length)]; }
    int skip() { return SKIPS[index("skip", 0, SKIPS.length)]; }
    Transcript.Format format() {
        Transcript.Format[] formats = Transcript.Format.values();
        return formats[index("format", 0, formats.length)];
    }

    private static String label(float speed) {
        return Float.toString(speed).replaceFirst("\\.0$", "") + "×";
    }

    String speedLabel() { return ui.getString(R.string.speed) + "  ·  " + label(speed()); }

    void chooseSpeed() {
        String[] names = new String[RATES.length];
        for (int i = 0; i < names.length; i++) names[i] = label(RATES[i]);
        choices(R.string.speed, names, index("speed", 2, names.length), n -> {
            preferences.edit().putInt("speed", n).apply();
            changed.run();
        });
    }

    void chooseFormat(boolean hasText, boolean hasRecording, Consumer<Transcript.Format> selection) {
        Transcript.Format[] formats = Transcript.Format.values();
        int textOptions = hasText ? formats.length : 0;
        String[] names = new String[textOptions + (hasRecording ? 1 : 0)];
        for (int i = 0; i < textOptions; i++) names[i] = ui.getString(formats[i].label);
        if (hasRecording) names[textOptions] = ui.getString(R.string.export_wav);
        int title = selection == null ? R.string.default_format : hasRecording ? R.string.export : R.string.save;
        choices(title, names, hasText ? format().ordinal() : 0, n -> {
            if (selection == null) preferences.edit().putInt("format", n).apply();
            else selection.accept(n == textOptions ? null : formats[n]);
        });
    }

    private void chooseSkip() {
        String[] names = new String[SKIPS.length];
        for (int i = 0; i < names.length; i++) names[i] = SKIPS[i] + " s";
        choices(R.string.skip_interval, names, index("skip", 0, names.length),
                n -> preferences.edit().putInt("skip", n).apply());
    }

    private void choices(int title, String[] names, int selected, IntConsumer pick) {
        new AlertDialog.Builder(host).setTitle(ui.getString(title))
                .setSingleChoiceItems(names, selected, (dialog, index) -> {
                    dialog.dismiss();
                    pick.accept(index);
                }).setNegativeButton(ui.getString(R.string.dismiss), null).show();
    }

    private ArrayList<AudioDeviceInfo> inputs() {
        var devices = new ArrayList<AudioDeviceInfo>();
        var manager = host.getSystemService(AudioManager.class);
        for (var input : manager.getDevices(AudioManager.GET_DEVICES_INPUTS)) {
            switch (input.getType()) {
                case AudioDeviceInfo.TYPE_BUILTIN_MIC, AudioDeviceInfo.TYPE_USB_DEVICE,
                        AudioDeviceInfo.TYPE_USB_HEADSET, AudioDeviceInfo.TYPE_WIRED_HEADSET,
                        AudioDeviceInfo.TYPE_BLUETOOTH_SCO, AudioDeviceInfo.TYPE_BLE_HEADSET,
                        AudioDeviceInfo.TYPE_LINE_ANALOG -> devices.add(input);
                default -> { /* Skip loopback and non-microphone routes. */ }
            }
        }
        return devices;
    }

    private String key(AudioDeviceInfo input) {
        return input.getType() + "/" + input.getProductName() + "/" + input.getAddress();
    }

    AudioDeviceInfo microphone() {
        String preferred = preferences.getString("microphone", "");
        if (!preferred.isEmpty()) {
            for (var input : inputs()) if (preferred.equals(key(input))) return input;
        }
        return null;
    }

    private String micTitle(AudioDeviceInfo input) {
        if (input == null) return ui.getString(R.string.system_default);
        String model = input.getProductName().toString();
        if (input.getType() != AudioDeviceInfo.TYPE_BUILTIN_MIC) return model;
        return model + " · " + ui.getString(R.string.builtin);
    }

    private void chooseMicrophone() {
        var devices = inputs();
        devices.add(0, null);
        String[] names = new String[devices.size()];
        int current = 0;
        for (int i = 0; i < devices.size(); ++i) {
            var device = devices.get(i);
            names[i] = micTitle(device);
            if (device != null && key(device).equals(preferences.getString("microphone", ""))) current = i;
        }
        choices(R.string.microphone, names, current, n -> preferences.edit()
                .putString("microphone", n == 0 ? "" : key(devices.get(n))).apply());
    }

    void show() {
        var list = new LinearLayout(host);
        list.setOrientation(LinearLayout.VERTICAL);
        var scroll = new ScrollView(host);
        scroll.addView(list);
        var dialog = new AlertDialog.Builder(host).setTitle(ui.getString(R.string.settings))
                .setView(scroll).setPositiveButton(ui.getString(R.string.close), null).create();
        option(dialog, list, R.string.interface_language, language, languagePicker);
        option(dialog, list, R.string.microphone, micTitle(microphone()), this::chooseMicrophone);
        toggle(list, R.string.timestamps, timestamps.isChecked(), timestamps::setChecked);
        toggle(list, R.string.speakers, speakers.isChecked(), speakers::setChecked).setEnabled(speakers.isEnabled());
        toggle(list, R.string.confidence, confidence.isChecked(), confidence::setChecked)
                .setTooltipText(ui.getString(R.string.confidence_hint));
        toggle(list, R.string.remember, recent.enabled(), recent::enable);
        option(dialog, list, R.string.default_format, ui.getString(format().label),
                () -> chooseFormat(true, false, null));
        toggle(list, R.string.follow, follows(), this::follow);
        option(dialog, list, R.string.speed, label(speed()), this::chooseSpeed);
        option(dialog, list, R.string.skip_interval, skip() + " s", this::chooseSkip);
        dialog.show();
    }

    private void option(AlertDialog dialog, LinearLayout list, int title, String value, Runnable choose) {
        var button = new Button(host, null, android.R.attr.borderlessButtonStyle);
        button.setGravity(Gravity.START | Gravity.CENTER_VERTICAL);
        button.setAllCaps(false);
        button.setText(ui.getString(R.string.setting_row, ui.getString(title), value));
        button.setTextColor(host.getColor(R.color.teal));
        button.setOnClickListener(v -> {
            dialog.dismiss();
            choose.run();
        });
        row(list, button);
    }

    private Switch toggle(LinearLayout list, int title, boolean checked, Consumer<Boolean> onChange) {
        var toggle = new Switch(host);
        toggle.setText(ui.getString(title));
        toggle.setChecked(checked);
        toggle.setOnCheckedChangeListener((v, enabled) -> onChange.accept(enabled));
        row(list, toggle);
        return toggle;
    }

    private void row(LinearLayout list, View view) {
        int unit = Math.round(8 * host.getResources().getDisplayMetrics().density);
        view.setMinimumHeight(6 * unit);
        view.setPaddingRelative(3 * unit, unit, 3 * unit, unit);
        list.addView(view, LinearLayout.LayoutParams.MATCH_PARENT, LinearLayout.LayoutParams.WRAP_CONTENT);
    }
}
