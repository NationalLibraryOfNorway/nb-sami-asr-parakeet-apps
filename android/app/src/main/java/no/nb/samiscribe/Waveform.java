package no.nb.samiscribe;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.util.AttributeSet;
import android.view.View;

public final class Waveform extends View {
    private final Paint brush = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final float[] history = new float[30];
    private int cursor;

    public Waveform(Context context, AttributeSet attrs) {
        super(context, attrs);
        brush.setStrokeCap(Paint.Cap.ROUND);
    }

    void reset() {
        java.util.Arrays.fill(history, 0);
        invalidate();
    }

    void push(float peak) {
        history[cursor] = Math.min(1, (float) Math.sqrt(peak * 1.8));
        cursor = (cursor + 1) % history.length;
        invalidate();
    }

    @Override protected void onDraw(Canvas canvas) {
        float step = getWidth() / (float) history.length;
        brush.setStrokeWidth(step * .53f);
        float y = getHeight() / 2f;
        for (int i = 0; i < history.length; ++i) {
            float x = step * (i + .5f);
            float peak = history[(cursor + i) % history.length];
            float h = Math.max(1f, peak * y * .86f);
            brush.setColor(peak > .91f ? 0xFFFFB57D : peak > 0 ? 0xFFD8F6E8 : 0xFF80BAB0);
            canvas.drawLine(x, y - h, x, y + h, brush);
        }
    }
}
