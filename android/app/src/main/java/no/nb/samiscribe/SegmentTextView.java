package no.nb.samiscribe;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.util.AttributeSet;
import android.widget.TextView;

/** Highlight the entire active cue, including wrapped lines and the time label. */
public final class SegmentTextView extends TextView {
    private final Paint fill = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final float dp;
    private int first = -1, last;

    public SegmentTextView(Context context, AttributeSet attrs) {
        super(context, attrs);
        dp = getResources().getDisplayMetrics().density;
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
