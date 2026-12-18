<p align="center">
  <img src="../assets/icon.svg" width="108" height="83" alt="A Northern Sámi speech waveform in the colors of the Sámi flag">
</p>

<h1 align="center">Sámi Scribe for iPhone</h1>

> [!IMPORTANT]
> **Sámi Scribe is experimental.** We make no guarantees of any kind. This is not an official app of the National Library of Norway, and the library does not maintain it.

The SwiftUI app runs the shared Rust engine on the phone. It bundles roughly 849 MB of model data and needs no server. It targets iOS 17 or later. Performance and memory limits vary by device, especially with speaker labels enabled.

<p align="center">
  <a href="../assets/screenshots/iphone.png">
    <img src="../assets/screenshots/iphone.png" width="285" alt="Sámi Scribe on iPhone showing a Northern Sámi transcript with time ranges and two speakers">
  </a>
  <a href="../assets/screenshots/iphone-confidence.png">
    <img src="../assets/screenshots/iphone-confidence.png" width="285" alt="Word confidence on iPhone with a seven-color scale from low to high and colored Northern Sámi words">
  </a>
</p>

## Install the release on your iPhone

1. Download the [iPhone Xcode kit](https://github.com/NationalLibraryOfNorway/nb-sami-asr-parakeet-apps/releases/download/v0.3.1/SamiScribe-0.3.1-iPhone-Xcode.zip) on your Mac. Extract the entire folder and open `ios/SamiScribe.xcodeproj`. Both models and the compiled Rust libraries are included.
2. Connect your iPhone, sign in with your Apple Account in Xcode settings and select the **SamiScribe** target. In **Signing & Capabilities**, enable automatic signing, choose your team and enter a unique bundle identifier.
3. Select your phone as the destination and press **Command-R**. Follow Xcode’s pairing and Developer Mode prompts if shown.

You can use a free **Personal Team** on your own device. [Apple’s free provisioning profiles expire after seven days](https://developer.apple.com/support/compare-memberships/). Run the project from Xcode again to reinstall. Distribution to other users through TestFlight requires an Apple Developer Program team.

To try the app without a phone, download the [Apple silicon Simulator build](https://github.com/NationalLibraryOfNorway/nb-sami-asr-parakeet-apps/releases/download/v0.3.1/SamiScribe-0.3.1-iOS-Simulator-arm64.zip), start an iPhone in Xcode’s Simulator and drag the unzipped `SamiScribe.app` onto it.

## Prebuilt device package for signing

Teams that already manage their own Apple signing pipeline can download the [unsigned ARM64 IPA](https://github.com/NationalLibraryOfNorway/nb-sami-asr-parakeet-apps/releases/download/v0.3.1/SamiScribe-0.3.1-iPhone-unsigned.ipa). It contains the compiled iPhone app and both models. It requires a matching Apple provisioning profile and code signature before iOS can install it. For personal installation through Xcode, use the kit above.

## Build from source for an iPhone

Use a Mac with full Xcode, a recent stable Rust toolchain, CMake, Git and Python 3. From the repository root, prepare the sources, model files and optimized Rust library.

```sh
python3 scripts/setup.py
rustup target add aarch64-apple-ios
cargo build --locked --release -p sami --target aarch64-apple-ios
```

Open `ios/SamiScribe.xcodeproj` and select the **SamiScribe** target. In **Signing & Capabilities**, select your development team and use a unique bundle identifier. Choose the connected iPhone and run. The Xcode target links the Rust library built above, so repeat the Cargo command after changes to Rust or the native engine.

For an unsigned build check, run `ios/build.sh device` after setup. It compiles the library and writes `dist/ios/SamiScribe.app`. A physical phone requires a signed build from Xcode.

## Simulator

On Apple silicon, run the following from the repository root after setup.

```sh
rustup target add aarch64-apple-ios-sim
ios/build.sh simulator
```

Intel Macs use the `x86_64-apple-ios` Rust target. The build script chooses the simulator architecture from the Mac. Install the printed app path on a booted simulator or run the project from Xcode.

The scripts honor `SAMI_MODELS` and `CARGO_TARGET_DIR` for alternative model and build directories. Xcode's defaults are `models/` and `target/` under the repository root. Set those build settings in Xcode when using other paths.

## Transcribe

The following controls are in the 0.4.0 source build. The downloads above are for 0.3.1.

- Tap the [globe at the top right](../assets/screenshots/iphone-language.png) to choose **English** (default), **Davvisámegiella** (Northern Sámi), **Norsk bokmål** or **Norsk nynorsk**. The app remembers your choice. You can switch during transcription. Controls and speaker labels change immediately while the Northern Sámi words, timestamps and speaker numbers stay the same.
- **Word confidence** is off by default. Turn it on to color words from red for lower scores through amber to green for higher scores. Unscored words keep their usual color. The model can be wrong even when a score is high.
- Press and hold a segment to preview percentages. For continuous display, choose **More → Settings → Word confidence → Show percentages**. Both settings persist across launches. A single tap still plays a timed segment.
- Percentages round to the nearest whole number. Scores that would round to 100% appear as **>99%**. Positive scores below half a percent appear as **<1%**, while zero stays **0%**.
- Choose **Speaker labels** before starting to run NVIDIA Nemotron-3-Diarization. You can hide and restore labels on an analyzed transcript. Enabling this after an unlabeled session applies to the next session.
- Tap **Import** and select an audio file from Files. [Preview the audio](../assets/screenshots/iphone-preview.png) with Play, adjust the position with the slider, or tap **Change file**. Tap **Transcribe** when you are ready. The app uses AVFoundation for decoding and resamples to 16 kHz mono. WAV and M4A are good starting points.
- For live speech, choose **Record**, grant microphone access and keep the app in the foreground. **Pause** freezes the recording timer and stops capture. **Resume** continues with the same speaker analysis. The pause adds no silence to the audio or timestamps.
- **Stop** works while recording or paused. It finishes processing captured audio and makes the recording available for playback and export. A phone call or moving to the background ends microphone capture.

### Add to a stopped recording

While the live recording is still open, choose **Record → Continue recording**. New audio begins at the exact end of the previous recording, including any silence you recorded. The time between takes is skipped. **Start a new recording** replaces the session after any unsaved-work prompt. **Cancel** keeps it as is. You can only continue a recording made in this session, even if an imported file is a WAV from Sámi Scribe.

Each new take after **Stop** uses the current **Speaker labels** setting and starts assigning numbers after the highest existing speaker number. A returning speaker may get a new number. To match speakers across the whole recording, enable **Speaker labels** and choose **More → Transcribe again**.

After stopping again, the player, transcript, subtitles and WAV cover all takes. Save the updated files again to keep a copy. Earlier exports stay as they were. If no audio arrives or the new take fails, the previous recording and transcript remain available.

## Review and export

- **Timestamps** are on by default. Tap a timed segment to listen from that point. The current segment is highlighted as playback continues. Use the player to restart, pause, resume or seek.
- Tap the speed beside the player or choose **More (…) → Playback**. Jump to the previous or next segment, skip by the configured number of seconds or select a speed from 0.5× to 2×. Turn off **Follow playback** to read elsewhere without automatic scrolling.
- Choose **More → Find in transcript** after transcription. Search ignores case and the displayed confidence percentages. Use the arrows to cycle through highlighted matches. While search is open, scrolling follows the selected match.
- Choose **More → Save transcript** to save in the default format. The download icon lets you choose any format. **TXT**, Copy and Share follow the timestamp and speaker switches. Confidence colors and percentages appear only on screen. Copy, Share and all exports, including JSON, keep the original words. **SRT** and **WebVTT** preserve subtitle timings even with timestamps hidden. **JSON** includes each segment’s start and end in seconds. All formats respect the speaker switch.
- Choose **Save recording · WAV** from More or the export menu to save 16 kHz, 16-bit mono PCM to Files, even if no speech was detected. **Transcribe again** runs the current audio through file transcription with the current speaker setting. This works for both imported files and live recordings.
- **New transcription** clears the current session. Before clearing, replacing or reprocessing unsaved work, choose Save, Discard or Cancel. **Save both** copies the transcript and recording to a single folder in Files. Cancelling leaves the current session intact.
- **More → Settings** stores language, default export format, timestamps, speaker labels, word confidence, playback speed, follow mode and skip interval. The main switches override the defaults for the session. Choose **System default** or **Built-in microphone** for your next recording.
- **Remember recent files** is off by default. Enabling it keeps the names and file access bookmarks for up to ten imports on the phone. Choose **More → Open Recent** to reopen a file. Clear the list or switch it off to remove those bookmarks. The originals are unaffected.
- **More → Help and About** includes model credits, version information and links to accuracy results, releases and issue reporting.

Save work before leaving the app. iOS can terminate a background app without a confirmation dialog. Live review uses a protected temporary WAV file, about 2 MB per minute. When you continue a recording, keep enough space for a second copy while the app joins the takes. Clearing or replacing a session removes the replay. On launch the app removes temporary files from interrupted sessions.

## Reproduce the simulator checks

Choose a dedicated booted iPhone simulator with `xcrun simctl list devices` and a short WAV containing two successive Northern Sámi speakers. For the replay check, use 16 kHz mono and under one minute. After building the Debug simulator target, run the following with the actual simulator identifier and file path.

```sh
ios/test-simulator.sh "$SIMULATOR_ID" \
  target/ios-xcode/Build/Products/Debug-iphonesimulator/SamiScribe.app \
  "$TWO_SPEAKER_WAV"
```

The script installs the Debug build and writes the fixture and test output in the app’s simulator container. It checks that all four languages produce the same words, timestamps and speaker numbers with localized speaker labels. It also checks plain text with both switches off, live replay with both switches on, player duration, all four transcript formats including subtitle timing, and the live WAV sample format and duration. The confidence checks cover all seven colors, percentage rounding, missing and misaligned scores, multiword search with accents and clean exports. The continuation check injects extra buffers during pauses, stops while paused and appends the same fixture after an empty and a failed attempt. It checks the combined WAV sample by sample, the exact playback duration, subtitle offsets, new speaker numbers and the saved state. Replay feeds the microphone queue without accessing a hardware microphone. The replay and diagnostic output are excluded from physical-device and Release builds.
