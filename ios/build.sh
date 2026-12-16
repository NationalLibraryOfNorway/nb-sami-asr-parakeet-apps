#!/bin/sh
# Run python3 scripts/setup.py and rustup target add first. See ios/README.md.
set -eu
cd "$(dirname "$0")/.."
case "${1:-device}" in
    device)
        target=aarch64-apple-ios
        platform=iOS
        sdk=iphoneos
        config=Release
        ;;
    simulator)
        case "$(uname -m)" in
            arm64) target=aarch64-apple-ios-sim ;;
            x86_64) target=x86_64-apple-ios ;;
            *) echo "Unsupported iOS simulator host" >&2; exit 1 ;;
        esac
        platform='iOS Simulator'
        sdk=iphonesimulator
        config=Debug
        ;;
    *) echo "Usage: ios/build.sh [device|simulator]" >&2; exit 2 ;;
esac
cargo build --locked --release -p sami --target "$target"
target_dir=$(cd "${CARGO_TARGET_DIR:-target}" && pwd -P)
models=$(cd "${SAMI_MODELS:-models}" && pwd -P)
derived="${SAMI_DERIVED_DATA:-$target_dir/ios-xcode}"
xcodebuild -project ios/SamiScribe.xcodeproj -scheme SamiScribe \
    -configuration "$config" -destination "generic/platform=$platform" \
    -derivedDataPath "$derived" CODE_SIGNING_ALLOWED=NO \
    CARGO_TARGET_DIR="$target_dir" SAMI_MODELS="$models" build
app="$derived/Build/Products/$config-$sdk/SamiScribe.app"
if [ "$sdk" = iphoneos ]; then
    mkdir -p dist/ios
    ditto "$app" dist/ios/SamiScribe.app
    printf '\nUnsigned iPhone build at %s/dist/ios/SamiScribe.app\n' "$PWD"
else
    printf '\nSimulator build at %s\n' "$app"
fi
