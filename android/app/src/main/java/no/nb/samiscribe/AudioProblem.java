package no.nb.samiscribe;

import java.io.IOException;

/** Resolve the message in the current UI language when the worker reports an error. */
final class AudioProblem extends IOException {
    final int messageId;

    AudioProblem(int messageId) {
        super("Audio error " + messageId);
        this.messageId = messageId;
    }
}
