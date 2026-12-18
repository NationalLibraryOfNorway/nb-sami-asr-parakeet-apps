package no.nb.samiscribe;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.util.AttributeSet;
import android.widget.Switch;

/** Use only the space left between the translated label and the native thumb. */
public final class ConfidenceSwitch extends Switch {
    private final Paint ink = new Paint(Paint.ANTI_ALIAS_FLAG);

    public ConfidenceSwitch(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    @Override protected void onDraw(Canvas canvas) {
        super.onDraw(canvas);
        var layout = getLayout();
        if (!isChecked() || layout == null || layout.getLineCount() != 1) return;
        float dp = getResources().getDisplayMetrics().density;
        float left = getCompoundPaddingLeft() + layout.getLineRight(0) + 14 * dp;
        float right = getWidth() - getCompoundPaddingRight() - 8 * dp;
        float step = Math.min(13 * dp, (right - left) / ConfidenceSpan.INK.length);
        if (step < 6 * dp) return;
        for (int color : ConfidenceSpan.INK) {
            ink.setColor(color);
            canvas.drawCircle(left + step / 2, getHeight() / 2f, step * .39f, ink);
            left += step;
        }
    }
}
