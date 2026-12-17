package no.nb.samiscribe;

import android.content.ContentResolver;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.net.Uri;

import org.json.JSONArray;
import org.json.JSONException;

import java.util.ArrayList;
import java.util.List;

/** Only explicitly opted-in documents retain access between sessions. */
final class RecentAudio {
    private static final String FILES = "recentDocuments";
    private static final String ENABLED = "rememberDocuments";
    private static final int READ = Intent.FLAG_GRANT_READ_URI_PERMISSION;
    private final ContentResolver resolver;
    private final SharedPreferences preferences;
    private final List<Uri> uris = new ArrayList<>();
    private final List<String> names = new ArrayList<>();

    RecentAudio(Context context, SharedPreferences preferences) {
        resolver = context.getContentResolver();
        this.preferences = preferences;
        if (!enabled()) return;
        try {
            var entries = new JSONArray(preferences.getString(FILES, "[]"));
            for (int i = 0; i < entries.length(); ++i) {
                var pair = entries.getJSONArray(i);
                String name = pair.getString(1);
                uris.add(Uri.parse(pair.getString(0)));
                names.add(name);
            }
        } catch (JSONException ex) {
            clear();
        }
    }

    boolean enabled() { return preferences.getBoolean(ENABLED, false); }
    void enable(boolean remember) {
        preferences.edit().putBoolean(ENABLED, remember).apply();
        if (!remember) clear();
    }

    String[] names() { return names.toArray(new String[0]); }
    Uri uri(int i) { return uris.get(i); }

    void remember(Uri uri, String name) {
        if (!enabled() || uri == null || name == null) return;
        try {
            resolver.takePersistableUriPermission(uri, READ);
        } catch (SecurityException | IllegalArgumentException ignored) {
            // Temporary providers still work for preview and transcription.
            return;
        }
        int existing = uris.indexOf(uri);
        if (existing >= 0) {
            uris.remove(existing);
            names.remove(existing);
        }
        uris.add(0, uri);
        names.add(0, name);
        if (uris.size() > 10) {
            release(uris.remove(10));
            names.remove(10);
        }
        var entries = new JSONArray();
        for (int i = 0; i < uris.size(); ++i) {
            entries.put(new JSONArray().put(uris.get(i).toString()).put(names.get(i)));
        }
        preferences.edit().putString(FILES, entries.toString()).apply();
    }

    void clear() {
        for (Uri uri : uris) release(uri);
        uris.clear();
        names.clear();
        preferences.edit().remove(FILES).apply();
    }

    private void release(Uri uri) {
        try {
            resolver.releasePersistableUriPermission(uri, READ);
        } catch (SecurityException | IllegalArgumentException ignored) {
            // The grant may already be revoked.
        }
    }
}
