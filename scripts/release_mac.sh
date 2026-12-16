#!/bin/sh
# Run scripts/package.py --universal first. For distribution, build outside
# /Users (including CARGO_HOME and PARAKEET_DIR) to omit personal build paths.
# Usage from the repository root: scripts/release_mac.sh [output-dir] [app-path]
set -eu
cd "$(dirname "$0")/.."
out=${1:-dist/releases}
app=${2:-"dist/macos/Sámi Scribe.app"}
mkdir -p "$out"

codesign --verify --strict --all-architectures "$app"
lipo "$app/Contents/MacOS/sami-scribe" -verify_arch arm64 x86_64
version=$(python3 -B - "$app/Contents" <<'PY'
from pathlib import Path
import plistlib
import re
import sys

sys.path.insert(0, "scripts")
from setup import ASR_SHA, DIAR_SHA, sha256

root = Path(sys.argv[1])
plist = plistlib.loads((root / "Info.plist").read_bytes())
version = plist["CFBundleShortVersionString"]
if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
    sys.exit("Invalid app version")
if not plist.get("NSMicrophoneUsageDescription"):
    sys.exit("Missing microphone usage description")
exe = root / "MacOS" / plist["CFBundleExecutable"]
if b"/Users/" in exe.read_bytes():
    sys.exit("Found a local home directory path. Rebuild under a neutral path outside /Users.")
resources = root / "Resources"
if not (resources / (plist["CFBundleIconFile"] + ".icns")).is_file():
    sys.exit("Missing application icon")
if (resources / "NOTICE.txt").read_bytes() != Path("assets/NOTICE.txt").read_bytes():
    sys.exit("Unexpected runtime notices")
for name, digest in (("asr.gguf", ASR_SHA), ("diar.gguf", DIAR_SHA)):
    if sha256(resources / "models" / name) != digest:
        sys.exit(f"Unexpected checksum for {name}")
print(version)
PY
)

image="$out/SamiScribe-$version-macOS-universal.dmg"
stage=$(mktemp -d "${TMPDIR:-/tmp}/sami-mac.XXXXXXXX")
mount="$stage/volume"
mkdir "$mount"
attached=0
cleanup() {
    if [ "$attached" -eq 1 ]; then
        hdiutil detach -quiet "$mount" || return 1
    fi
    # Never recursively remove a mount point.
    rmdir "$mount" || return 1
    rm -f "$stage/build.dmg"
    rmdir "$stage"
}
trap cleanup EXIT

# Copy the signed bundle directly to a writable volume to preserve its metadata.
size=$(du -sk "$app" | awk '{ print int($1/1024) + 135 }')
hdiutil create -quiet -size "${size}m" -fs HFS+ -volname "Sámi Scribe" "$stage/build.dmg"
hdiutil attach -quiet -nobrowse -owners off -mountpoint "$mount" "$stage/build.dmg"
attached=1
ditto "$app" "$mount/Sámi Scribe.app"
ln -s /Applications "$mount/Applications"
codesign --verify --strict --all-architectures "$mount/Sámi Scribe.app"
hdiutil detach -quiet "$mount"
attached=0
hdiutil convert -quiet "$stage/build.dmg" -format UDZO -o "$image"
hdiutil verify -quiet "$image"
echo "$image"
