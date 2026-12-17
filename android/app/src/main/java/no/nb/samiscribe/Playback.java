package no.nb.samiscribe;

import android.content.Context;
import android.content.res.AssetFileDescriptor;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.media.MediaPlayer;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.view.View;
import android.widget.ImageButton;
import android.widget.SeekBar;
import android.widget.TextView;

import java.io.FileDescriptor;
import java.io.IOException;
import java.util.concurrent.Executor;
import java.util.function.IntConsumer;

/** One continuous player per source. Only UI updates are polled; audio never stops at a cue boundary. */
final class Playback implements AutoCloseable {
    private final MediaPlayer media = new MediaPlayer();
    private final Handler main = new Handler(Looper.getMainLooper());
    private final AudioManager audio;
    private final AudioFocusRequest focus;
    private final ImageButton play, restart;
    private final SeekBar seek;
    private final TextView elapsed;
    private final IntConsumer position;
    private final Runnable failure;
    private Context ui;
    private boolean ready, playing, seeking, dragging, closed;
    private int duration, current = -1;
    private float speed = 1;

    Playback(View controls, Context ui, IntConsumer position, Runnable failure) {
        this.position = position;
        this.failure = failure;
        play = controls.findViewById(R.id.play);
        restart = controls.findViewById(R.id.restart);
        seek = controls.findViewById(R.id.seek);
        elapsed = controls.findViewById(R.id.elapsed);
        audio = ui.getSystemService(AudioManager.class);
        var attrs = new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA)
                .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH).build();
        focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                .setAudioAttributes(attrs).setWillPauseWhenDucked(true)
                .setOnAudioFocusChangeListener(change -> {
                    if (change < 0) pause();
                }).build();
        media.setAudioAttributes(attrs);
        media.setOnErrorListener((player, what, extra) -> {
            failed();
            return true;
        });
        media.setOnPreparedListener(player -> {
            if (closed) return;
            ready = true;
            duration = Math.max(0, player.getDuration());
            seek.setMax(duration);
            setEnabled(true);
            display(-1);
        });
        media.setOnSeekCompleteListener(player -> seeking = false);
        media.setOnCompletionListener(player -> {
            if (closed || seeking) return;
            pause();
            display(-1);
        });
        play.setOnClickListener(v -> {
            if (playing) pause();
            else playAt(current);
        });
        restart.setOnClickListener(v -> playAt(0));
        seek.setOnSeekBarChangeListener(new SeekBar.OnSeekBarChangeListener() {
            @Override public void onStartTrackingTouch(SeekBar bar) { dragging = true; }
            @Override public void onProgressChanged(SeekBar bar, int ms, boolean fromUser) {
                if (!fromUser) return;
                display(ms);
                if (!dragging) moveTo(ms);
            }
            @Override public void onStopTrackingTouch(SeekBar bar) {
                dragging = false;
                moveTo(bar.getProgress());
            }
        });
        setEnabled(false);
        localize(ui);
        display(-1);
    }

    private void setEnabled(boolean enabled) {
        for (View view : new View[]{play, restart, seek}) {
            view.setEnabled(enabled);
            view.setAlpha(enabled ? 1f : .45f);
        }
    }

    void localize(Context context) {
        ui = context;
        button();
        restart.setContentDescription(ui.getString(R.string.restart));
        restart.setTooltipText(restart.getContentDescription());
        seek.setContentDescription(ui.getString(R.string.position));
    }

    private void button() {
        play.setImageResource(playing ? R.drawable.pause : R.drawable.play);
        play.setContentDescription(ui.getString(playing ? R.string.pause : R.string.play));
        play.setTooltipText(play.getContentDescription());
    }

    void load(Uri uri, Executor worker) {
        // A remote document provider can take seconds to open the file.
        var resolver = ui.getContentResolver();
        worker.execute(() -> {
            try {
                AssetFileDescriptor source = resolver.openAssetFileDescriptor(uri, "r");
                main.post(() -> {
                    try (source) {
                        if (closed) return;
                        if (source == null) throw new IOException("Missing audio");
                        media.setDataSource(source);
                        media.prepareAsync();
                    } catch (IOException | RuntimeException e) {
                        failed();
                    }
                });
            } catch (IOException | RuntimeException e) {
                main.post(this::failed);
            }
        });
    }

    void load(FileDescriptor file) {
        try {
            media.setDataSource(file);
            media.prepareAsync();
        } catch (IOException | RuntimeException e) {
            failed();
        }
    }

    private void failed() {
        if (closed) return;
        close();
        failure.run();
    }

    private void moveTo(int ms) {
        if (!ready || closed) return;
        seeking = true;
        media.seekTo(ms, MediaPlayer.SEEK_CLOSEST);
        display(ms);
    }

    void playAt(int ms) {
        if (!ready || closed) return;
        if (!playing && audio.requestAudioFocus(focus) != AudioManager.AUDIOFOCUS_REQUEST_GRANTED) {
            failure.run();
            return;
        }
        try {
            moveTo(ms < 0 || ms >= duration ? 0 : ms);
            if (!playing) {
                media.start();
                applySpeed();
                playing = true;
                button();
                main.post(tick);
            }
        } catch (IllegalStateException e) {
            failed();
        }
    }

    void skip(int offset) {
        moveTo((int) Math.max(0, Math.min(duration, (long) Math.max(0, current) + offset)));
    }

    void speed(float rate) {
        speed = rate;
        // A non-zero PlaybackParams speed starts the player even while paused.
        if (playing) applySpeed();
    }

    private void applySpeed() {
        try {
            media.setPlaybackParams(media.getPlaybackParams().setSpeed(speed).setPitch(1f));
        } catch (IllegalArgumentException | IllegalStateException unsupported) {
            android.widget.Toast.makeText(ui, ui.getString(R.string.speed_failed),
                    android.widget.Toast.LENGTH_LONG).show();
        }
    }

    private final Runnable tick = new Runnable() {
        @Override public void run() {
            if (!playing || closed) return;
            if (!seeking && !dragging) display(media.getCurrentPosition());
            main.postDelayed(this, 80);
        }
    };

    private void display(int ms) {
        current = ms;
        seek.setProgress(Math.max(0, ms));
        elapsed.setText(ui.getString(R.string.timer_pair, Transcript.clock(Math.max(0, ms) / 1000.),
                Transcript.clock(duration / 1000.)));
        position.accept(ms);
    }

    int position() { return current; }

    void pause() {
        if (!playing || closed) return;
        playing = false;
        main.removeCallbacks(tick);
        media.pause();
        audio.abandonAudioFocusRequest(focus);
        button();
    }

    @Override public void close() {
        if (closed) return;
        closed = true;
        main.removeCallbacks(tick);
        if (playing) audio.abandonAudioFocusRequest(focus);
        media.release();
        setEnabled(false);
    }
}
