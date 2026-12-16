#!/bin/sh
# On an Apple silicon Mac with Xcode, run scripts/setup.py and build the engine
# with cargo build --locked --release -p sami --target aarch64-apple-ios --target aarch64-apple-ios-sim
# Then run scripts/release_ios.sh [output-directory] from the repository root.
set -eu
cd "$(dirname "$0")/.."
if [ "$(uname -m)" != arm64 ] || [ "$(uname -s)" != Darwin ]; then
    echo "Packaging requires an Apple silicon Mac." >&2
    exit 1
fi

version=$(awk '/^MARKETING_VERSION = / {print $3}' ios/App.xcconfig)
test -n "$version"
models=${SAMI_MODELS:-models}
target=${CARGO_TARGET_DIR:-target}
out=${1:-dist/releases}
mkdir -p "$out"
out=$(cd "$out" && pwd -P)
stage=$(mktemp -d "${TMPDIR:-/tmp}/sami-ios.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
kit="SamiScribe-$version-iPhone-Xcode"
sim="SamiScribe-$version-iOS-Simulator-arm64"
ipa="SamiScribe-$version-iPhone-unsigned.ipa"
src="$stage/$kit"
mkdir -p "$src"/assets "$src"/include "$src"/models "$src"/ios/SamiScribe \
    "$src"/ios/SamiScribe.xcodeproj/xcshareddata/xcschemes

# Copy only release inputs. Exclude signing identities, user schemes, test audio
# and files Xcode may have added to the working copy.
cp assets/NOTICE.txt "$src/assets/"
cp include/sami.h "$src/include/"
cp ios/App.xcconfig "$src/ios/"
cp ios/SamiScribe/*.swift "$src/ios/SamiScribe/"
for lang in en se nb nn; do
    mkdir "$src/ios/SamiScribe/$lang.lproj"
    cp "ios/SamiScribe/$lang.lproj/"*.strings "$src/ios/SamiScribe/$lang.lproj/"
done
rsync -r --exclude='.DS_Store' --exclude='._*' ios/SamiScribe/Assets.xcassets "$src/ios/SamiScribe/"
cp ios/SamiScribe.xcodeproj/project.pbxproj "$src/ios/SamiScribe.xcodeproj/"
cp ios/SamiScribe.xcodeproj/xcshareddata/xcschemes/SamiScribe.xcscheme \
    "$src/ios/SamiScribe.xcodeproj/xcshareddata/xcschemes/"
for arch in aarch64-apple-ios aarch64-apple-ios-sim; do
    mkdir -p "$src/target/$arch/release"
    cp "$target/$arch/release/libsami.a" "$src/target/$arch/release/"
done
cp "$models/asr.gguf" "$models/diar.gguf" "$src/models/"
python3 -B - "$src/models" <<'PY'
from pathlib import Path
import sys
sys.path.insert(0, "scripts")
from setup import ASR_SHA, DIAR_SHA, sha256
for name, digest in (("asr.gguf", ASR_SHA), ("diar.gguf", DIAR_SHA)):
    if sha256(Path(sys.argv[1]) / name) != digest:
        sys.exit(f"Unexpected {name} checksum. Run scripts/setup.py first.")
PY

cat > "$src/START HERE.txt" <<'IPHONE'
Sámi Scribe for iPhone

This kit includes the Swift app, the compiled Rust engine and both models.
Use Xcode on a Mac to sign the app for your iPhone running iOS 17 or later.
Choose a version of Xcode that supports the iOS version on your phone.

1. Unzip the kit and keep the folders together. Open ios/SamiScribe.xcodeproj.
2. Connect your iPhone to your Mac and follow the pairing prompts. Enable
   Developer Mode on the phone if Xcode asks.
3. Add your Apple Account in Xcode > Settings > Accounts or Apple Accounts.
4. Select the SamiScribe project, then its SamiScribe target. Open Signing &
   Capabilities. Enable automatic signing, choose your team and set a unique
   bundle identifier, for example org.yourname.samiscribe with your own name.
5. Choose your iPhone as the run destination and press Command-R.

For a quick trial on an Apple silicon Mac, select an iPhone simulator instead.
No signing team is needed for Simulator.

Tap the globe to change the interface language. English is the default.
Tap Import to preview a recording. Choose a different file or tap Transcribe.
For live speech tap Record. Enable speaker labels before you start.
With timestamps on, tap a segment to listen from there, or play the full recording.
Export the result as TXT, JSON, SRT or VTT before leaving the app.

Apple's instructions for running an app and setting up signing
https://developer.apple.com/documentation/xcode/running-your-app-on-simulated-or-physical-devices

Model and runtime credits are in assets/NOTICE.txt.
IPHONE

# Build from the unzipped kit to check that the project is self-contained.
ditto -ck --norsrc --keepParent "$src" "$stage/$kit.zip"
ditto -xk "$stage/$kit.zip" "$stage/Unpacked kit"
unset CARGO_TARGET_DIR SAMI_MODELS
build() {
    xcodebuild -quiet -project "$stage/Unpacked kit/$kit/ios/SamiScribe.xcodeproj" \
        -scheme SamiScribe -configuration Release -destination "generic/platform=$1" \
        -derivedDataPath "$stage/DerivedData" CODE_SIGNING_ALLOWED=NO build
    app="$stage/DerivedData/Build/Products/Release-$2/SamiScribe.app"
    for file in asr.gguf diar.gguf; do
        cmp "$src/models/$file" "$app/$file"
    done
    cmp assets/NOTICE.txt "$app/NOTICE.txt"
    for lang in en se nb nn; do
        plutil -lint "$app/$lang.lproj/Localizable.strings" "$app/$lang.lproj/InfoPlist.strings"
    done
}
build iOS iphoneos

# For teams with an existing Apple signing and provisioning pipeline.
# Keep the simulator app and all profiles out of the unsigned device IPA.
test "$(plutil -extract DTPlatformName raw "$app/Info.plist")" = iphoneos
test "$(lipo -archs "$app/SamiScribe")" = arm64
if [ -e "$app/embedded.mobileprovision" ] || [ -e "$app/_CodeSignature" ] ||
    codesign -d "$app" >/dev/null 2>&1; then
    echo "Expected an unsigned iPhone app without a provisioning profile." >&2
    exit 1
fi
mkdir "$stage/Payload"
ditto --norsrc "$app" "$stage/Payload/SamiScribe.app"
ditto -ck --norsrc --keepParent "$stage/Payload" "$stage/$ipa"

build 'iOS Simulator' iphonesimulator

mkdir -p "$stage/$sim"
simapp="$stage/$sim/SamiScribe.app"
ditto --norsrc "$app" "$simapp"
codesign --force --sign - --timestamp=none "$simapp"
codesign --verify --strict "$simapp"
cat > "$stage/$sim/START HERE.txt" <<'SIMULATOR'
Sámi Scribe for iPhone Simulator on Apple silicon

1. Install Xcode with an iOS 17 or later simulator runtime.
2. Open Xcode > Open Developer Tool > Simulator and start an iPhone.
3. Drag SamiScribe.app from Finder onto the simulated iPhone.
4. Tap Sámi Scribe on its Home Screen. Tap the globe to change the interface
   language. Turn on speaker labels before you import or record audio.
   Both models run locally.
5. Preview imported audio, then tap Transcribe. Tap a timestamped segment
   to play from there. Export the transcript as TXT, JSON, SRT or VTT.

This build runs only in Simulator. For a physical iPhone, use the separate
iPhone Xcode kit to sign the app for your phone.
SIMULATOR
ditto -ck --norsrc --keepParent "$stage/$sim" "$stage/$sim.zip"
ditto -xk "$stage/$sim.zip" "$stage/Unpacked kit"
codesign --verify --strict "$stage/Unpacked kit/$sim/SamiScribe.app"
mv "$stage/$sim.zip" "$stage/$kit.zip" "$stage/$ipa" "$out/"
printf 'Created %s/%s.zip and %s/%s.zip\n' "$out" "$sim" "$out" "$kit"
printf 'Created %s/%s. Apple signing and provisioning are required before installation.\n' "$out" "$ipa"
