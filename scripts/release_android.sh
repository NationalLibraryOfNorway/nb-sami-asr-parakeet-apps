#!/bin/sh
# Build the Rust libraries for both Android targets first (see android/README.md).
# Pass a PKCS12/JKS keystore and key alias. apksigner prompts for the password.
set -eu
cd "$(dirname "$0")/.."
if [ "$#" -ne 2 ]; then
    echo "Usage: scripts/release_android.sh /path/to/keystore key-alias" >&2
    exit 2
fi
test -f "$1" || { echo "Keystore not found" >&2; exit 1; }
tools="${ANDROID_HOME:?Set ANDROID_HOME}/build-tools/${BUILD_TOOLS_VERSION:-35.0.0}"
version=$(awk -F"'" '/versionName /{print $2}' android/app/build.gradle)
test -n "$version"
out="dist/releases/SamiScribe-$version-Android.apk"
mkdir -p dist/releases
temp=$(mktemp -d "${TMPDIR:-/tmp}/sami-apk.XXXXXXXX")
trap 'rm -rf "$temp"' EXIT
(cd android && ./gradlew :app:assembleRelease)
"$tools/zipalign" -P 16 -f 4 android/app/build/outputs/apk/release/app-release-unsigned.apk "$temp/aligned.apk"
"$tools/apksigner" sign --ks "$1" --ks-key-alias "$2" --v4-signing-enabled false \
    --out "$temp/release.apk" "$temp/aligned.apk"
"$tools/zipalign" -c -P 16 4 "$temp/release.apk"
"$tools/apksigner" verify --verbose --print-certs "$temp/release.apk"
mv "$temp/release.apk" "$out"
echo "$out"
