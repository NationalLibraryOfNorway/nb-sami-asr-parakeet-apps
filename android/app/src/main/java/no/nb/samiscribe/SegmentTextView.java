package no.nb.samiscribe;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.text.Selection;
import android.text.Spannable;
import android.text.Spanned;
import android.util.AttributeSet;
import android.view.GestureDetector;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.ViewGroup;
import android.widget.PopupWindow;
import android.widget.TextView;

/** Highlight the entire active cue, including wrapped lines and the time label. */
public final class SegmentTextView extends TextView {
    private final Paint fill = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final float dp;
    private int first = -1, last;
    private final GestureDetector gestures;
    private PopupWindow score;
    private ConfidenceSpan shown;
    private boolean held;
    private final Runnable dismiss = this::hideScore;

    public SegmentTextView(Context context, AttributeSet attrs) {
        super(context, attrs);
        dp = getResources().getDisplayMetrics().density;
        gestures = new GestureDetector(context, new GestureDetector.SimpleOnGestureListener() {
            @Override public boolean onDown(MotionEvent e) { return true; }
            @Override public void onLongPress(MotionEvent e) {
                // Timed segments use a normal tap to play. In plain text,
                // leave long presses to Android's selection controls.
                if (!isTextSelectable()) held = showScore(e);
            }
            @Override public boolean onSingleTapUp(MotionEvent e) {
                return isTextSelectable() && !hasSelection() && showScore(e);
            }
        });
    }

    // TextView retains native click, span activation and selection handling.
    // The tooltip additionally needs the specific word under the pointer.
    @android.annotation.SuppressLint("ClickableViewAccessibility")
    @Override public boolean onTouchEvent(MotionEvent event) {
        int action = event.getActionMasked();
        if (action == MotionEvent.ACTION_DOWN || action == MotionEvent.ACTION_CANCEL) {
            held = false;
            hideScore();
        }
        gestures.onTouchEvent(event);
        if (held && action == MotionEvent.ACTION_UP) {
            // Cancel the pending link click when inspecting a timed word.
            MotionEvent cancel = MotionEvent.obtain(event);
            cancel.setAction(MotionEvent.ACTION_CANCEL);
            super.onTouchEvent(cancel);
            cancel.recycle();
            if (getText() instanceof Spannable body) Selection.removeSelection(body);
            held = false;
            return true;
        }
        return super.onTouchEvent(event);
    }

    @Override public boolean onHoverEvent(MotionEvent event) {
        int tool = event.getToolType(0);
        if (tool == MotionEvent.TOOL_TYPE_MOUSE || tool == MotionEvent.TOOL_TYPE_STYLUS) {
            if (event.getActionMasked() == MotionEvent.ACTION_HOVER_EXIT || !showScore(event)) hideScore();
        }
        return super.onHoverEvent(event);
    }

    private boolean showScore(MotionEvent event) {
        var layout = getLayout();
        if (layout == null || !isAttachedToWindow() || !(getText() instanceof Spanned body)) return false;
        int offset = getOffsetForPosition(event.getX(), event.getY());
        if (offset < 0) return false;
        int line = layout.getLineForOffset(offset);
        float x = event.getX() - getTotalPaddingLeft();
        if (x < layout.getLineLeft(line) || x > layout.getLineRight(line)) return false;
        var hits = body.getSpans(offset, offset, ConfidenceSpan.class);
        if (hits.length == 0) return false;
        if (shown == hits[0]) return true;
        hideScore();
        shown = hits[0];
        var tag = new TextView(getContext());
        tag.setText(shown.label);
        tag.setTextSize(15);
        tag.setTextColor(Color.WHITE);
        tag.setBackgroundResource(R.drawable.deck);
        int pad = Math.round(7 * dp);
        tag.setPadding(2 * pad, pad, 2 * pad, pad);
        tag.measure(MeasureSpec.UNSPECIFIED, MeasureSpec.UNSPECIFIED);
        score = new PopupWindow(tag, ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        score.setTouchable(false);
        int[] origin = new int[2];
        getLocationInWindow(origin);
        int left = origin[0] + Math.round(event.getX()) - tag.getMeasuredWidth() / 2;
        int top = origin[1] + getTotalPaddingTop() + layout.getLineTop(line) - tag.getMeasuredHeight() - pad;
        score.showAtLocation(this, Gravity.TOP | Gravity.START, left, top);
        if (event.getActionMasked() == MotionEvent.ACTION_DOWN || event.getActionMasked() == MotionEvent.ACTION_UP) {
            postDelayed(dismiss, 2200);
        }
        return true;
    }

    void hideScore() {
        removeCallbacks(dismiss);
        if (score != null) score.dismiss();
        score = null;
        shown = null;
    }

    @Override protected void onDetachedFromWindow() {
        hideScore();
        super.onDetachedFromWindow();
    }

    void mark(int start, int end) {
        first = start;
        last = end;
        invalidate();
    }

    @Override protected void onDraw(Canvas canvas) {
        var layout = getLayout();
        if (first >= 0 && last > first && layout != null && last <= getText().length()) {
            int offset = getTotalPaddingTop();
            int y = offset + layout.getLineTop(layout.getLineForOffset(first));
            int bottom = offset + layout.getLineBottom(layout.getLineForOffset(last - 1));
            fill.setColor(getContext().getColor(R.color.pale));
            canvas.drawRoundRect(0, y, getWidth(), bottom, 7 * dp, 7 * dp, fill);
            fill.setColor(getContext().getColor(R.color.teal));
            canvas.drawRoundRect(0, y, 3 * dp, bottom, 2 * dp, 2 * dp, fill);
        }
        super.onDraw(canvas);
    }
}
