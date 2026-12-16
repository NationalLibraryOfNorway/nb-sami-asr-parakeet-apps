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
    : > "$docs/result.txt"
    xcrun simctl launch --terminate-running-process "$id" "$bundle" -testAudio -interfaceLanguage "$language" "$@"
    seconds=0
    while [ ! -s "$docs/result.txt" ] && [ "$seconds" -lt 120 ]; do
        sleep 1
        seconds=$((seconds + 1))
    done
    test -s "$docs/result.txt" || { echo "Timed out waiting for a transcript" >&2; exit 1; }
    cat "$docs/result.txt"
    echo
    if grep -q "^ERROR " "$docs/result.txt"; then exit 1; fi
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
echo "Simulator smoke checks passed"
