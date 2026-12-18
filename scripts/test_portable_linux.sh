#!/usr/bin/env bash
# Only the host needs Xvfb, xauth, xdotool, ImageMagick and Tesseract (English).
set -euo pipefail

if [[ ${1:-} != --in-xvfb ]]; then
    [[ $# == 2 && -x $1 && -r $2 && $EUID != 0 ]] || {
        echo "Run as a regular user with an executable .run and a two-speaker WAV" >&2
        exit 2
    }
    for image in ubuntu:22.04 debian:12-slim ubuntu:24.04; do
        xvfb-run -a -s '-screen 0 1280x900x24 -nolisten tcp -extension MIT-SHM' \
            bash "$0" --in-xvfb "$@" "$image"
    done
    exit 0
fi
shift

image=$3
shot="linux-${image/:/-}.png"
echo "Testing $image with networking disabled"
name="sami-smoke-$$"
trap 'docker rm -f "$name" >/dev/null 2>&1 || true' EXIT
options=(--rm --init --name "$name" --network none --user "$(id -u):$(id -g)"
    --workdir /tmp --env HOME=/tmp/home --shm-size 256m
    --volume "$(realpath "$1"):/app.run:ro" --volume "$(realpath "$2"):/sample.wav:ro")

# Expose only this private X server and its cookie, leaving Docker and WebKit isolation intact.
socket=/tmp/.X11-unix/X${DISPLAY#:}
docker run "${options[@]}" --hostname "$(hostname)" --env DISPLAY --env XAUTHORITY=/tmp/auth \
    --volume "$socket:$socket:ro" --volume "$XAUTHORITY:/tmp/auth:ro" "$image" \
    sh -ec 'getconf GNU_LIBC_VERSION; mkdir -m 700 "$HOME"; exec /app.run' &
gui=$!
window=$(timeout 90 xdotool search --sync --onlyvisible --limit 1 --name 'Scribe')
xdotool windowfocus "$window"

# A visible GTK window by itself can still contain a blank or crashed WebKit view.
wait_for_text() {
    local words
    for _ in {1..30}; do
        kill -0 "$gui"
        sleep .5
        import -silent -window "$window" "$shot"
        words=$(convert "$shot" -resize 200% png:- | OMP_THREAD_LIMIT=1 tesseract stdin stdout -l eng --psm 11)
        if grep -Eiq "$1" <<<"$words" && grep -Eiq "$2" <<<"$words"; then return 0; fi
    done
    printf 'Missing expected UI text in %s\n%s\n' "$shot" "$words" >&2
    return 1
}
wait_for_text 'Transcript|Ready to transcribe' 'Ready to record|microphone|Start recording'
# Click the Audio files tab in the default 1110 x 740 window and verify a change of mode.
xdotool mousemove --window "$window" 280 146 click 1
wait_for_text 'Transcript|Ready to transcribe' 'Choose audio files|drop files here|Transcribe file'
echo "Verified live and file controls in $shot"

# Require the oldest supported systems to reuse the GUI's cache for both
# inference modes. This unprivileged user can no longer unpack another copy.
if [[ $image == ubuntu:24.04 ]]; then exit 0; fi
docker exec "$name" sh -ec 'chmod a-w "$HOME/.cache/sami-scribe"'
for mode in file live; do
    args=(--transcribe /sample.wav --speakers)
    if [[ $mode == live ]]; then args+=(--live); fi
    timeout 420 docker exec "$name" /app.run "${args[@]}" | python3 -c '
import json, sys
segments = json.load(sys.stdin)["segments"]
if len({s["speaker"] for s in segments if s.get("speaker")}) < 2:
    sys.exit("Expected two speakers")
if not all(s["text"].strip() and 0 <= s["start"] <= s["end"] for s in segments):
    sys.exit("Missing text or invalid timestamps")
print("Verified", sys.argv[1], len(segments), "segments in", sys.argv[2])
' "$mode" "$image"
done
