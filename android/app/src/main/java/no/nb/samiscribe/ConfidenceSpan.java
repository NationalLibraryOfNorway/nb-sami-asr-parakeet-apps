package no.nb.samiscribe;

import android.text.SpannableStringBuilder;
import android.text.Spanned;
import android.text.style.ForegroundColorSpan;

import org.json.JSONArray;

import java.util.regex.Pattern;

/** Style the original letters without inserting characters into selection, search or export. */
final class ConfidenceSpan extends ForegroundColorSpan {
    private static final Pattern WORD = Pattern.compile("\\S+");
    static final int[] INK = {
            0xffb42332, 0xffb63a14, 0xffa84706, 0xff945900, 0xff806400, 0xff58730e, 0xff08734b
    };
    final String label;

    private ConfidenceSpan(double score) {
        // Use the seven cubic probability bands used by whisper.cpp.
        super(INK[Math.min(6, (int) (7 * score * score * score))]);
        long rounded = Math.round(score * 100);
        if (rounded == 100) label = ">99%";
        else if (rounded == 0 && score > 0) label = "<1%";
        else label = rounded + "%";
    }

    static void annotate(SpannableStringBuilder body, int offset, String text, JSONArray scores) {
        if (scores == null || scores.length() == 0) return;
        var words = WORD.matcher(text);
        int count = 0;
        while (words.find()) ++count;
        // Never let one missing array entry shift every later color.
        if (count != scores.length()) return;
        words.reset();
        int i = 0;
        while (words.find()) {
            Object value = scores.opt(i++);
            if (!(value instanceof Number number)) continue;
            double score = number.doubleValue();
            if (!Double.isFinite(score) || score < 0 || score > 1) continue;
            body.setSpan(new ConfidenceSpan(score), offset + words.start(), offset + words.end(),
                    Spanned.SPAN_EXCLUSIVE_EXCLUSIVE);
        }
    }
}
