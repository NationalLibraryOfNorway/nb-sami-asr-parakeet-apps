package no.nb.samiscribe;

import android.app.Activity;
import android.content.Context;
import android.text.Editable;
import android.text.Spannable;
import android.text.TextWatcher;
import android.text.style.BackgroundColorSpan;
import android.view.View;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;
import android.widget.ScrollView;
import android.widget.TextView;

import java.util.ArrayList;

/** Find text as displayed. Keep offsets intact for Sámi case pairs and highlighted spans. */
final class TranscriptSearch {
    private final View bar, next, previous, close;
    private final EditText query;
    private final TextView transcript, count;
    private final ScrollView scroll;
    private final ArrayList<Integer> matches = new ArrayList<>();
    private final BackgroundColorSpan highlight = new BackgroundColorSpan(0xffffd681);
    private int index;

    TranscriptSearch(Activity app) {
        bar = app.findViewById(R.id.search);
        query = bar.findViewById(R.id.query);
        next = bar.findViewById(R.id.next);
        previous = bar.findViewById(R.id.previous);
        close = bar.findViewById(R.id.close_search);
        count = bar.findViewById(R.id.matches);
        transcript = app.findViewById(R.id.transcript);
        scroll = app.findViewById(R.id.scroll);
        close.setOnClickListener(v -> hide());
        next.setOnClickListener(v -> select(index + 1));
        previous.setOnClickListener(v -> select(index - 1));
        query.setOnEditorActionListener((v, action, event) -> {
            keyboard().hideSoftInputFromWindow(query.getWindowToken(), 0);
            select(index);
            return true;
        });
        query.addTextChangedListener(new TextWatcher() {
            @Override public void beforeTextChanged(CharSequence s, int start, int count, int after) {}
            @Override public void onTextChanged(CharSequence s, int start, int before, int count) {}
            @Override public void afterTextChanged(Editable s) { refresh(); }
        });
    }

    private InputMethodManager keyboard() {
        return query.getContext().getSystemService(InputMethodManager.class);
    }

    void localize(Context ui) {
        query.setHint(ui.getString(R.string.find));
        next.setContentDescription(ui.getString(R.string.next_match));
        previous.setContentDescription(ui.getString(R.string.previous_match));
        close.setContentDescription(ui.getString(R.string.close));
    }

    boolean visible() { return bar.getVisibility() == View.VISIBLE; }

    void show() {
        bar.setVisibility(View.VISIBLE);
        query.requestFocus();
        query.selectAll();
        query.post(() -> keyboard().showSoftInput(query, InputMethodManager.SHOW_IMPLICIT));
        refresh();
    }

    void hide() {
        if (!visible()) return;
        keyboard().hideSoftInputFromWindow(query.getWindowToken(), 0);
        query.setText("");
        bar.setVisibility(View.GONE);
    }

    void refresh() {
        if (!visible()) return;
        String needle = query.getText().toString();
        String text = transcript.getText().toString();
        matches.clear();
        if (!needle.isEmpty()) {
            for (int i = 0; i <= text.length() - needle.length(); ++i) {
                if (text.regionMatches(true, i, needle, 0, needle.length())) {
                    matches.add(i);
                    i += needle.length() - 1;
                }
            }
        }
        next.setEnabled(matches.size() > 1);
        previous.setEnabled(matches.size() > 1);
        select(0);
    }

    private void select(int selected) {
        if (!(transcript.getText() instanceof Spannable body)) return;
        body.removeSpan(highlight);
        int length = query.length();
        if (matches.isEmpty()) {
            count.setText(length == 0 ? "" : count.getContext().getString(R.string.match_count, 0, 0));
            return;
        }
        index = Math.floorMod(selected, matches.size());
        int offset = matches.get(index);
        body.setSpan(highlight, offset, offset + length, Spannable.SPAN_EXCLUSIVE_EXCLUSIVE);
        count.setText(count.getContext().getString(R.string.match_count, index + 1, matches.size()));
        transcript.post(() -> {
            if (visible() && body.getSpanStart(highlight) == offset) reveal(scroll, transcript, offset, offset + length);
        });
    }

    static void reveal(ScrollView scroll, TextView text, int start, int end) {
        var layout = text.getLayout();
        if (layout == null || start < 0 || end <= start || end > text.length()) return;
        int[] line = new int[2], viewport = new int[2];
        text.getLocationInWindow(line);
        scroll.getLocationInWindow(viewport);
        int offset = line[1] - viewport[1] + text.getTotalPaddingTop();
        int top = offset + layout.getLineTop(layout.getLineForOffset(start));
        int bottom = offset + layout.getLineBottom(layout.getLineForOffset(end - 1));
        if (top < 0 || bottom > scroll.getHeight()) {
            scroll.smoothScrollBy(0, top - Math.round(16 * text.getResources().getDisplayMetrics().density));
        }
    }
}
