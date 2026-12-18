#!/bin/sh
# Use a dedicated test simulator and a short WAV with two successive speakers.
# The fixture paths exist only in the Debug simulator target.
set -eu
if [ "$#" != 3 ]; then
    echo "Usage: ios/test-simulator.sh SIMULATOR_ID DEBUG_APP TWO_SPEAKERS.wav" >&2
    exit 2
fi
id=$1
bundle=org.samiscribe.ios
xcrun simctl install "$id" "$2"
docs="$(xcrun simctl get_app_container "$id" "$bundle" data)/Documents"
cp "$3" "$docs/test.wav"

check_transcript() {
    language=$1
    label=$2
    shift 2
    for file in result.txt review.txt export.txt export.json export.vtt export.srt export.wav; do
        : > "$docs/$file"
    done
    xcrun simctl launch --terminate-running-process "$id" "$bundle" -testAudio -testConfidence -showConfidence YES -interfaceLanguage "$language" "$@"
    seconds=0
    while [ ! -s "$docs/result.txt" ] && [ "$seconds" -lt 120 ]; do
        sleep 1
        seconds=$((seconds + 1))
    done
    test -s "$docs/result.txt" || { echo "Timed out waiting for a transcript" >&2; exit 1; }
    cat "$docs/result.txt"
    echo
    if grep -q "^ERROR " "$docs/result.txt"; then exit 1; fi
    python3 - "$docs" "$1" "$label" "${2:-}" "${3:-}" <<'PYTEST'
import html
import json
from pathlib import Path
import sys
import wave

docs, plain, label = Path(sys.argv[1]), sys.argv[2] == "-plain", sys.argv[3]
with wave.open(str(docs/"test.wav")) as audio:
    duration = audio.getnframes() / audio.getframerate()
continued = sys.argv[5] == "-testContinue"
expected_duration = duration * (2 if continued else 1)
assert abs(float((docs/"review.txt").read_text()) - expected_duration) < 0.001
if sys.argv[4] == "-testLive":
    with wave.open(str(docs/"export.wav")) as audio:
        assert (audio.getnchannels(),audio.getsampwidth(),audio.getframerate()) == (1, 2, 16000)
        assert audio.getnframes() == round(expected_duration * 16000)
        pcm = audio.readframes(audio.getnframes())
        assert any(pcm)
        if continued:
            with wave.open(str(docs/"first.wav")) as original:
                first = original.readframes(original.getnframes())
            # Both takes used the same fixture. Extra samples injected during
            # pauses must be absent and the original PCM must be unchanged.
            assert pcm == first + first
else:
    assert not (docs/"export.wav").stat().st_size
text = (docs/"export.txt").read_text()
assert text == (docs/"result.txt").read_text()
segments = json.loads((docs/"export.json").read_text())
assert len(segments) >= 2 and all(s["text"] and not s["partial"] for s in segments)
assert all("confidence" not in s for s in segments)
assert all(s["text"] in text for s in segments)
assert text.count("%") == sum(s["text"].count("%") for s in segments)
if plain:
    assert all("speaker" not in s for s in segments)
else:
    assert {1, 2} <= {s.get("speaker") for s in segments}

if continued:
    first = json.loads((docs/"first.json").read_text())
    assert len(segments) == 2 * len(first) and segments[:len(first)] == first
    offset = max(s.get("speaker", 0) for s in first)
    for before, after in zip(first, segments[len(first):]):
        assert after["text"] == before["text"]
        for key in ("start", "end"):
            assert abs(after[key] - before[key] - duration) < 0.0011
        if before.get("speaker"):
            assert after["speaker"] == offset + before["speaker"]

def cue_time(value, sep):
    ms = round(value * 1000)
    sec = ms // 1000
    return f"{sec//3600:02}:{sec//60%60:02}:{sec%60:02}{sep}{ms%1000:03}"

for ext, sep in (("srt", ","), ("vtt", ".")):
    blocks = (docs/("export."+ext)).read_text().strip().split("\n\n")
    if ext == "vtt":
        assert blocks.pop(0) == "WEBVTT"
    assert len(segments) == len(blocks)
    for i, (segment, block) in enumerate(zip(segments, blocks), 1):
        lines = block.splitlines()
        if ext == "srt":
            assert lines.pop(0) == str(i)
        end = max(segment["start"] + 0.08, segment["end"])
        assert lines[0] == cue_time(segment["start"], sep) + " --> " + cue_time(end, sep)
        prefix = f"{label} {segment['speaker']}: " if "speaker" in segment else ""
        expected = prefix + segment["text"]
        assert lines[1] == (html.escape(expected, quote=False) if ext == "vtt" else expected)
PYTEST
    if [ "$1" = -plain ]; then
        if grep -Eq '^\[|Speaker [0-9]' "$docs/result.txt"; then
            echo "Unexpected labels in plain text" >&2
            exit 1
        fi
        grep -q '[[:alpha:]]' "$docs/result.txt"
    else
        grep -Eq "^\[00:[0-9]{2} .*$label 1" "$docs/result.txt"
        grep -Eq "^\[00:[0-9]{2} .*$label 2" "$docs/result.txt"
    fi
}

check_translation() {
    check_transcript "$1" "$2" -speakers
    # Only the speaker prefix should change. Compare timings, numbers and words.
    normalized=$(sed "s/]  $2 /]  Speaker /" "$docs/result.txt")
    test "$normalized" = "$reference" || { echo "Transcript changed for $1" >&2; exit 1; }
}

check_transcript en Speaker -speakers
reference=$(cat "$docs/result.txt")
check_translation se Hálli
check_translation nb Taler
check_translation nn Talar
check_transcript en Speaker -plain
check_transcript en Speaker -speakers -testLive
cp "$docs/export.json" "$docs/first.json"
cp "$docs/export.wav" "$docs/first.wav"
check_transcript en Speaker -speakers -testLive -testContinue
echo "Simulator smoke checks passed"
