# Preparing a Sámi Scribe release

Use the repository root and a clean, short build path. The executable and model
files go into GitHub Release assets. Never commit signing material, test clips,
transcripts, build products or model weights.

## Before packaging

1. Set the same version in the desktop and core Cargo manifests, the lockfile,
   `scripts/package.py`, Android's `versionName` and iOS's `MARKETING_VERSION`.
   Increase the Android version code and iOS build number for updates.
2. Run `python3 scripts/setup.py` and the [desktop tests](README.md#development-and-tests).
   Keep the model notices in the packages. The two GGUF hashes are pinned in
   `scripts/setup.py`.
3. Create a GitHub **draft** release with the matching tag, for example
   `gh release create v0.4.0 --draft --target main --title "Sámi Scribe 0.4.0" --notes "Packaging in progress"`.
   Record the exact commit for the release before publication.

## Windows and Ubuntu

From **Actions → Package Windows and Linux → Run workflow**, select `main`
and enter the draft tag. The default matrix builds natively on Windows and
Ubuntu 24.04 for x64 and ARM64. Use a single runner to retry a failed package.
The workflow builds each executable with the locked Rust dependencies, runs
tests, prepares both models and packages either a ZIP or a DEB.
The packaging script checks the embedded interface logo and Windows or
Linux icon against the files in `assets`. It extracts each package, checks the
installed DEB icon on Linux and transcribes two public [NbAiLab recordings](https://huggingface.co/spaces/NbAiLab/f5-tts-north-sami/tree/main)
in file and live replay modes before attaching it to the draft.

A blank tag runs checks without attaching files. The temporary Actions artifacts
contain just the executable for troubleshooting. End users need the full
packages from Releases. Windows uses a statically linked C runtime and needs
WebView2. Ubuntu packages declare their system library dependencies.

## Standalone Linux

Run **Standalone Linux binaries** on `main` for both architectures. This
workflow is independent of the DEB and Windows builds. Use a matching draft
tag to attach verified downloads automatically. Leave the tag empty to get
one-day `portable-X64` and `portable-ARM64` Actions artifacts for manual review.

```sh
gh workflow run portable-linux.yml --ref main -f tag=v0.4.0
```

For a local build, use a clean checkout on a native Linux x64 or ARM64 host
with Docker, rustup, Python 3 and Git. Run `scripts/build_portable_linux.sh`.
For the offline tests, install Xvfb, xauth, xdotool, ImageMagick and Tesseract
with English recognition data on the host. Run `python3 scripts/release_linux.py --test`
as a regular user with Docker access. The workflow lists the exact packages.

The [builder](scripts/portable/Dockerfile) compiles the Rust launcher, desktop
app and native inference engine inside Ubuntu 22.04. It collects the matching
GTK, WebKit and Mesa libraries and checks the imported symbol versions of
every bundled ELF file, including the launcher and helper processes. References
to glibc newer than 2.35 or private glibc symbols fail the build. Keep the
`-glibc2.35.run` suffix in the download links and checksum file.

The host supplies glibc and its loader. The
Rust launcher checks the embedded ZIP digest before first use and unpacks
to a private cache directory using an atomic rename. The cache’s `licenses/`
directory contains the package and source versions, source links, upstream
copyright files, shared license texts and a record of the WebKit path change.
The unpacked libraries can be inspected or replaced in the cache.

Review the offline tests for each architecture before publication. The same
file must launch and switch modes on Ubuntu 22.04, Debian 12 slim and Ubuntu
24.04. The first two images also run file transcription and live replay with
timestamps and two speakers, reusing the existing cache. The test containers
run unprivileged with networking disabled. Inspect the screenshots in
`gui-X64` and `gui-ARM64`. Rebuild to ship updates to bundled libraries.

### Adding a compatibility build to a published release

Use **Attach additional standalone Linux builds** only if the tagged app and
models are unchanged. Supply the numeric ID of a successful run with a blank
tag and the x64 and ARM64 SHA-256 values from its offline test logs. The
workflow checks that the build came from this repository's main branch,
compares application sources to the release tag, verifies both executables
and the embedded models and notices, and appends the two packages and
`SHA256SUMS-glibc2.35.txt`. Existing assets are preserved. Update the release
notes and README with the new filenames, checksum link and build revision.

## macOS

Use a neutral checkout, Cargo home and dependency paths outside `/Users` so
the executable does not embed personal build paths. On a Mac with both Rust
targets installed, run the following after setup.

```sh
python3 scripts/package.py --universal
scripts/release_mac.sh
```

The helper checks the signature, architecture slices, model hashes and notices,
then makes a compressed DMG with an Applications shortcut. The default build
uses an ad hoc signature. For Developer ID distribution, sign and notarize the
app and disk image with the organization's Apple credentials before publishing.
Check the mounted copy on Apple silicon and Intel or Rosetta.

## Android

Follow the [Android build guide](android/README.md#build-from-source) through
the Cargo build for both targets. Run the helper from the repository root
with the existing release keystore outside the checkout. The Android SDK
tool prompts for its password.

```sh
scripts/release_android.sh /secure/path/release.p12 sami-scribe
```

Use the same signing certificate for updates. Check the SHA-256 certificate
fingerprint printed by `apksigner` against the previous release. The v0.1.0
certificate fingerprint is `546b95397069e75e36429376cdead5c7554bbd24440d49222e887f9aea0a3755`.
Keep a secure backup of the private keystore and its password separately.
Install the release APK on a test device and check file import and both switches.

## iPhone and Simulator

Use an Apple silicon Mac with Xcode and the iOS SDK. Build both libraries.

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
cargo build --locked --release -p sami --target aarch64-apple-ios --target aarch64-apple-ios-sim
scripts/release_ios.sh
```

The helper creates an Xcode kit with prebuilt libraries, a Simulator ZIP
and an unsigned device IPA for teams with a signing pipeline. It builds both destinations from an extracted copy of the kit.
Verify that the Simulator app launches. A physical phone needs a matching
Apple provisioning profile. Use [Xcode signing](ios/README.md) for personal
installation or an authorized Apple Developer team for TestFlight.

## Publish

Upload the Mac, Android and iOS outputs from `dist/releases` to the same draft.
Check the asset names, sizes and GitHub SHA-256 digests against the build
outputs. Include `SHA256SUMS.txt` covering all app packages. Link each platform
in the release notes and README, identify any signing requirements, and
publish only after checking that all expected packages are present. Verify the
published release and tag point to the intended source revision. Access follows
the repository's visibility and permissions.
