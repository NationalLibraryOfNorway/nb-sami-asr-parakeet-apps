package no.nb.samiscribe;

import android.content.Context;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.util.Locale;

final class Transcript {
    enum Format {
        TXT(R.string.txt, "text/plain"),
        SRT(R.string.srt, "application/x-subrip"),
        VTT(R.string.vtt, "text/vtt"),
        JSON(R.string.json, "application/json");

        final int label;
        final String mime;

        Format(int label, String mime) {
            this.label = label;
            this.mime = mime;
        }

        String extension() { return name().toLowerCase(Locale.ROOT); }
    }

    static String clock(double seconds) {
        long s = (long) seconds;
        String minutes = String.format(Locale.ROOT, "%02d:%02d", (s / 60) % 60, s % 60);
        return s < 3600 ? minutes : (s / 3600) + ":" + minutes;
    }

    static int highestSpeaker(JSONArray parts) {
        int highest = 0;
        for (int i = 0; i < parts.length(); ++i) {
            highest = Math.max(highest, parts.optJSONObject(i).optInt("speaker"));
        }
        return highest;
    }

    // Each live update replaces the current take. The previous takes never
    // change, including their original speaker labels and any trailing silence.
    static JSONArray continued(JSONArray previous, JSONArray update, double offset, int lastSpeaker)
            throws JSONException {
        var result = new JSONArray();
        for (int i = 0; i < previous.length(); ++i) result.put(previous.getJSONObject(i));
        for (int i = 0; i < update.length(); ++i) {
            JSONObject part = update.getJSONObject(i);
            var shifted = new JSONObject(part, new String[]{"text", "partial", "speaker", "confidence"});
            shifted.put("start", offset + part.getDouble("start"));
            shifted.put("end", offset + part.getDouble("end"));
            if (part.optInt("speaker") > 0) shifted.put("speaker", lastSpeaker + part.getInt("speaker"));
            result.put(shifted);
        }
        return result;
    }

    private static String time(long millis, boolean vtt) {
        return String.format(Locale.ROOT, "%02d:%02d:%02d%c%03d",
                millis / 3600000, millis / 60000 % 60, millis / 1000 % 60,
                vtt ? '.' : ',', millis % 1000);
    }

    private static int firstAfter(JSONArray parts, int millis) {
        int left = 0, right = parts.length();
        while (left < right) {
            int middle = (left + right) >>> 1;
            if (Math.round(parts.optJSONObject(middle).optDouble("start") * 1000) <= millis) {
                left = middle + 1;
            } else {
                right = middle;
            }
        }
        return left;
    }

    static int adjacent(JSONArray parts, int millis, boolean next) {
        // From a pause between segments, previous means the last cue that finished.
        int index = firstAfter(parts, millis);
        if (!next) index -= activeIndex(parts, millis) >= 0 ? 2 : 1;
        return index < 0 || index >= parts.length() ? -1
                : (int) Math.round(parts.optJSONObject(index).optDouble("start") * 1000);
    }

    static int activeIndex(JSONArray parts, int millis) {
        int left = firstAfter(parts, millis);
        if (left == 0 || millis >= Math.round(parts.optJSONObject(left - 1).optDouble("end") * 1000)) return -1;
        return left - 1;
    }

    static String export(Context ui, JSONArray parts, boolean speakers, Format format, String displayed)
            throws JSONException {
        if (format == Format.TXT) return displayed;
        boolean vtt = format == Format.VTT;
        var body = new StringBuilder(vtt ? "WEBVTT\n\n" : "");
        var json = new JSONArray();
        for (int i = 0; i < parts.length(); i++) {
            JSONObject part = parts.getJSONObject(i);
            long start = Math.round(part.getDouble("start") * 1000);
            long end = Math.round(part.getDouble("end") * 1000);
            int speaker = speakers ? part.optInt("speaker") : 0;
            String text = part.getString("text");
            if (format == Format.JSON) {
                JSONObject row = new JSONObject().put("start", start / 1000.).put("end", end / 1000.)
                        .put("text", text).put("partial", part.optBoolean("partial"));
                if (speaker != 0) row.put("speaker", speaker);
                json.put(row);
                continue;
            }
            if (!vtt) body.append(i + 1).append('\n');
            body.append(time(start, vtt)).append(" --> ").append(time(Math.max(end, start + 80), vtt)).append('\n');
            if (speaker != 0) body.append(ui.getString(R.string.speaker, speaker)).append(": ");
            text = text.trim().replaceAll("[\\r\\n]+", " ");
            if (vtt) text = text.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;");
            body.append(text).append("\n\n");
        }
        return format == Format.JSON ? json.toString(2) : body.toString();
    }
}
