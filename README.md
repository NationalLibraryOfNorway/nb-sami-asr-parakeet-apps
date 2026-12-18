<p align="center">
  <img src="assets/icon.svg" width="108" height="83" alt="A Northern Sámi speech waveform in the colors of the Sámi flag">
</p>

<h1 align="center">Sámi Scribe</h1>

> [!IMPORTANT]
> **Sámi Scribe is experimental.** We make no guarantees of any kind. This is not an official app of the National Library of Norway, and the library does not maintain it.

Sámi Scribe transcribes Northern Sámi from a microphone or audio file. It runs both neural networks locally on the CPU. The desktop app uses Rust, a webview and an embedded interface. The Android and iPhone apps use native controls and the same Rust engine.

[Sámi Scribe 0.4.0](#menus-and-recording-export-in-040) adds native menus, transcript search, adjustable playback and WAV export. You can pause a live recording, add to it after stopping and [color words by confidence](#word-confidence). On desktop, you can [transcribe several files](#transcribe-several-files-on-desktop) with separate or continuous timestamps.

## Download and install

[**Sámi Scribe 0.4.0**](https://github.com/NationalLibraryOfNorway/nb-sami-asr-parakeet-apps/releases/tag/v0.4.0) includes both speech models in every app download (about 0.8–1 GB each). Choose one package below. Sign in to GitHub with an account that can access this repository. Verify your download against the [SHA-256 checksums](https://github.com/NationalLibraryOfNorway/nb-sami-asr-parakeet-apps/releases/download/v0.4.0/SHA256SUMS.txt).

| Platform | Download | Getting started |
|---|---|---|
| macOS 12+ | [Universal DMG](https://github.com/NationalLibraryOfNorway/nb-sami-asr-parakeet-apps/releases/download/v0.4.0/SamiScribe-0.4.0-macOS-universal.dmg) | Open the disk image and drag Sámi Scribe to Applications. Supports Apple silicon and Intel. |
| Windows | [x64 ZIP](https://github.com/NationalLibraryOfNorway/nb-sami-asr-parakeet-apps/releases/download/v0.4.0/SamiScribe-0.4.0-Windows-x64.zip) · [ARM64 ZIP](https://github.com/NationalLibraryOfNorway/nb-sami-asr-parakeet-apps/releases/download/v0.4.0/SamiScribe-0.4.0-Windows-arm64.zip) | Extract the whole ZIP and open `sami-scribe.exe`. Keep the `models` folder next to it. Requires [WebView2](https://developer.microsoft.com/en-us/microsoft-edge/webview2/). |
| Linux (glibc 2.35+) | [x64 standalone](https://github.com/NationalLibraryOfNorway/nb-sami-asr-parakeet-apps/releases/download/v0.4.0/SamiScribe-0.4.0-Linux-x64-glibc2.35.run) · [ARM64 standalone](https://github.com/NationalLibraryOfNorway/nb-sami-asr-parakeet-apps/releases/download/v0.4.0/SamiScribe-0.4.0-Linux-arm64-glibc2.35.run) | Works with the stock glibc on Ubuntu 22.04 and Debian 12. Make the file executable and run it. [Linux instructions](#run-on-linux) |
| Android 9+ | [Signed APK](https://github.com/NationalLibraryOfNorway/nb-sami-asr-parakeet-apps/releases/download/v0.4.0/SamiScribe-0.4.0-Android.apk) | Open on a 64-bit ARM or x86 device and follow the install prompts. [Android instructions](android/README.md) |
| iPhone with iOS 17+ | [Xcode kit](https://github.com/NationalLibraryOfNorway/nb-sami-asr-parakeet-apps/releases/download/v0.4.0/SamiScribe-0.4.0-iPhone-Xcode.zip) | Unzip on a Mac. Open `ios/SamiScribe.xcodeproj`, [sign with your Apple Account](ios/README.md) and run on your iPhone. The Rust libraries are already built. |
| iPhone Simulator | [Apple silicon ZIP](https://github.com/NationalLibraryOfNorway/nb-sami-asr-parakeet-apps/releases/download/v0.4.0/SamiScribe-0.4.0-iOS-Simulator-arm64.zip) | Start an iPhone in Xcode’s Simulator and drag the unzipped `SamiScribe.app` onto it. |

If you already manage iOS signing, the [prebuilt unsigned iPhone IPA](https://github.com/NationalLibraryOfNorway/nb-sami-asr-parakeet-apps/releases/download/v0.4.0/SamiScribe-0.4.0-iPhone-unsigned.ipa) requires your own Apple signing certificate and provisioning profile before installation. For personal use, choose the Xcode kit above.

For Intel or AMD PCs, choose **x64**. For Windows on Snapdragon or an ARM Linux machine, choose **ARM64**. The x64 Windows and Linux builds require AVX2, FMA, F16C and BMI2. The Mac app is ad hoc signed and has not been notarized. [Apple explains first-open security messages](https://support.apple.com/en-us/102445). The Windows binary is unsigned.

## Run on Linux

On **Ubuntu 22.04**, **Debian 12** and newer systems, download the file ending in **`-glibc2.35.run`**. You can keep your system’s glibc. Choose x64 for `x86_64` or ARM64 for `aarch64` in the output of `uname -m`. In your download folder, run the following commands for x64. For ARM64, change `x64` to `arm64` in both lines.

```sh
chmod +x SamiScribe-0.4.0-Linux-x64-glibc2.35.run
./SamiScribe-0.4.0-Linux-x64-glibc2.35.run
```

The standalone executable includes Parakeet, Nemotron, GTK 3, WebKitGTK and a software graphics fallback. It runs offline without sudo, a package manager or FUSE. It requires a 64-bit Linux desktop with glibc 2.35 or later. To check your version, run `getconf GNU_LIBC_VERSION`. Your desktop provides the display, system file picker and access to audio devices.

First launch verifies and unpacks about 1.2 GB into `${XDG_CACHE_HOME:-$HOME/.cache}/sami-scribe/`. Later launches reuse those files. If your cache is mounted `noexec`, set `XDG_CACHE_HOME` to a private, writable directory that allows execution. You can delete the app’s cache after quitting. The app rebuilds it on demand.

[See the standalone app running on Ubuntu 22.04](assets/screenshots/linux.png).

Ubuntu 24.04 users who prefer an entry in the applications menu can install the optional [x64 DEB](https://github.com/NationalLibraryOfNorway/nb-sami-asr-parakeet-apps/releases/download/v0.4.0/SamiScribe-0.4.0-Linux-x64.deb) or [ARM64 DEB](https://github.com/NationalLibraryOfNorway/nb-sami-asr-parakeet-apps/releases/download/v0.4.0/SamiScribe-0.4.0-Linux-arm64.deb) instead.

## Menus and recording export in 0.4.0

The [0.4.0 downloads](#download-and-install) include the controls below. The file queue is available on desktop. For mobile controls, see the [Android guide](android/README.md) or [iPhone guide](ios/README.md).

### Transcribe several files on desktop

1. Choose **Audio files** or **File → Open Audio Files…** and select one or more recordings. You can also drop files onto the window. **Add files** and subsequent drops append to the list.
2. Click a file to preview it. Drag the dotted handles or use the arrows to change the order. The **×** removes a file from the list and leaves the original on disk.
3. Choose **Transcribe all**. The app works through the list in order, on your device. Click a timed segment to hear the right recording.

**Continuous timestamps** starts off for each new list. You can switch it on or off before or after transcription, including from the **View** menu. Changing it updates the times and export options immediately.

| Timing | Playback and export |
|---|---|
| **Off** (default) | Each recording starts at zero. Choose a destination folder and the app creates a new **Transcripts** folder with numbered files in queue order, such as **01-interview.srt**. |
| **On** | Each recording starts at the end of the previous one, including all silence. After transcription you can play and seek across the entire list and export one combined TXT, SRT, WebVTT or JSON file. |

| Arrange the recordings | Follow playback on one timeline |
|:---:|:---:|
| [![Three recordings with reorder controls and continuous timestamps off](assets/screenshots/desktop-queue.png)](assets/screenshots/desktop-queue.png) | [![Continuous playback in the third file with the active segment highlighted](assets/screenshots/desktop-continuous.png)](assets/screenshots/desktop-continuous.png) |

In this example, the first recording and a silent clip together last 12.35 seconds. The third recording’s first subtitle moves from **00:00:00.240** to **00:00:12.590**. Speaker analysis runs independently for each recording. Combined transcripts give each file new speaker numbers, even if the same person returns.

**Cancel** stops the queue. You can still export completed transcripts and any words already available from the current file. Separate exports include empty results for completed silent files and skip recordings the app never reached.

### Pause or add to a recording

- **Pause** freezes the recording timer. **Resume** keeps the same transcript and speaker analysis. Time spent paused adds no silence to the WAV or gaps to subtitle timestamps. **Stop** works while paused, too.
- After **Stop**, choose **Start recording → Continue Recording** on desktop or **Record → Continue recording** on [Android](assets/screenshots/android-continue.png) or [iPhone](assets/screenshots/iphone-continue.png). On desktop you can also use **Transcription → Continue Recording**.
- New audio starts at the end of the recording, wherever you left the playback slider. You can listen to the combined recording and export one WAV and one transcript. Export again to keep additions made after your last save.

| Paused on desktop | After Stop on desktop |
|:---:|:---:|
| [![Resume and Stop controls](assets/screenshots/desktop-paused.png)](assets/screenshots/desktop-paused.png) | [![Continue Recording alongside the options to start over](assets/screenshots/desktop-continue.png)](assets/screenshots/desktop-continue.png) |

You can continue a live recording while it remains open in the app. Imported files cannot be extended. After **Stop**, speaker analysis starts fresh and uses new numbers for the added take. To match speakers across takes, enable speaker analysis and choose **Transcribe Again** for the combined recording.

### Word confidence

Turn on **Word confidence** to color individual words in a live or finished transcript. Red marks lower scores, amber marks intermediate scores and green marks higher scores. Words without a score keep the usual text color. The switch starts off and remembers your choice. You can change it without running the model again.

- **Desktop** — Hover over a word to see its percentage and raw score. The switch is also available under **View → Show Word Confidence**.
- **Android** — Press and hold a word in a playable segment. During recording or with timestamps hidden, tap the word.
- **iPhone** — Press and hold a segment to preview its percentages. To keep them visible, enable **Show percentages** in Settings.

[![Desktop live transcript with word colors and a 53% confidence tooltip on the hovered word](assets/screenshots/desktop-confidence.png)](assets/screenshots/desktop-confidence.png)

| Android | iPhone |
|:---:|:---:|
| <a href="assets/screenshots/android-confidence.png"><img src="assets/screenshots/android-confidence.png" width="246" alt="Android with confidence colors enabled"></a> | <a href="assets/screenshots/iphone-confidence.png"><img src="assets/screenshots/iphone-confidence.png" width="254" alt="iPhone with the word confidence switch and color scale"></a> |

Use the colors to find words worth checking against the audio. **Even a green word can be wrong.** Parakeet uses the [lowest token score in each word](https://github.com/mudler/parakeet.cpp/blob/01abde80dd018570f7590bf59fcb46a495e8c0c2/src/transcription.cpp#L190-L243). These scores can change during live transcription and are not calibrated probabilities of correctness. Sámi Scribe applies [whisper.cpp’s seven color bands](https://github.com/ggml-org/whisper.cpp/blob/master/examples/cli/cli.cpp#L386-L391) to Parakeet’s scores, with darker shades for light backgrounds.

Colors and scores stay on screen. Copy, Share, TXT, JSON, SRT and WebVTT keep the same text and timing.

### Keep the microphone audio

Press **Stop** and wait for the recording to finish. On desktop choose **Export → Recording (.wav)** or **File → Export Recording…**. On [Android](assets/screenshots/android-wav-nn.png) or [iPhone](assets/screenshots/iphone-wav.png), use the download icon or the **⋮ / …** menu and choose **Save recording**. You can save the audio even if no words were recognized. Changing playback speed leaves the saved recording at its original speed.

[![Desktop Export menu with Recording (.wav) below TXT, SRT, WebVTT and JSON](assets/screenshots/desktop-wav.png)](assets/screenshots/desktop-wav.png)

The recording and the transcript are separate files. If you start over with unsaved work, you can save, discard or cancel. When saving both, desktop and Android ask for two destinations. iPhone asks for one folder. Cancelling leaves the session open. WAV export uses mono 16-bit PCM. The desktop WAV limit is about 4 GiB. Android keeps up to 2 GiB for replay and export, subject to available storage. Save before leaving a mobile app, since the operating system can close it in the background.

| Android | iPhone |
|:---:|:---:|
| <a href="assets/screenshots/android-menu.png"><img src="assets/screenshots/android-menu.png" width="246" alt="Android menu with Save recording (.wav)"></a> | <a href="assets/screenshots/iphone-menu.png"><img src="assets/screenshots/iphone-menu.png" width="254" alt="iPhone More menu with Save recording, Transcribe again and Settings"></a> |

### Desktop shortcuts

| Action | macOS | Windows and Linux |
|---|---|---|
| New transcription / Open audio | ⌘N / ⌘O | Ctrl+N / Ctrl+O |
| Start or stop the microphone | ⌘R | Ctrl+R |
| Pause or resume recording | ⇧⌘P | Ctrl+Shift+P |
| Transcribe selected files / Cancel | ⌘Return / Esc | Ctrl+Enter / Esc |
| Transcribe the current audio again | ⇧⌘R | Ctrl+Shift+R |
| Save transcript / Choose export format | ⌘S / ⇧⌘E | Ctrl+S / Ctrl+Shift+E |
| Find / Next match / Previous match | ⌘F / ⌘G / ⇧⌘G | Ctrl+F / Ctrl+G / Ctrl+Shift+G |
| Copy entire transcript | ⇧⌘C | Ctrl+Shift+C |
| Show timestamps / Speaker labels | ⌘T / ⇧⌘D | Ctrl+T / Ctrl+Shift+D |
| Play or pause / Restart | Space / Shift+Space | Space / Shift+Space |
| Skip backward or forward | ← / → | ← / → |
| Previous or next timed segment | ⌘← / ⌘→ | Ctrl+← / Ctrl+→ |
| Settings | ⌘, | Ctrl+, |
| Close window / Quit | ⌘W / ⌘Q | Ctrl+W / Ctrl+Q |

Open **Help → Keyboard Shortcuts** for the full list. **Transcription → Enable Speaker Diarization** controls the next analysis. Use **Transcribe Again** to apply it to a finished recording. **View → Show Speaker Labels** changes which labels appear in an existing result. On macOS, closing the main window ends that session and leaves the app available in the Dock.

### Settings and privacy

Open **Sámi Scribe → Settings** on Mac, **Edit → Settings** on Windows and Linux or **⋮ / … → Settings** on your phone. Set the language, preferred input, default transcript format, timestamps, speaker analysis, word confidence and playback options. Choose a speed from 0.5× to 2× and a skip interval of 5, 10, 15 or 30 seconds. Turn off **Follow Playback** to read elsewhere while audio continues.

| General settings with recent files enabled | Playback settings |
|:---:|:---:|
| ![Language, export format and recent files](assets/screenshots/settings.png) | ![Default speed, follow playback and skip interval](assets/screenshots/playback-settings.png) |

**Remember recent files** starts off. If enabled, **Open Recent** keeps references to up to ten imports on the device. Clearing the list or turning the setting off removes these references and leaves the original audio intact. Live sessions never enter the list.

Transcription works offline. On desktop, **Help → Check for Updates** contacts GitHub only when you choose it. If GitHub requires repository access, use **View Releases on GitHub** and sign in through your browser. The app sends no audio or transcript with the check.

## App language

All three apps start in **English**, regardless of the device language. Select the **globe** at the top right to change the language. The app remembers your choice on that device.

| Menu choice | Language | Speaker label | Preview |
|---|---|---|---|
| English | English | Speaker 1 | [Desktop](assets/screenshots/desktop.png) |
| Davvisámegiella | Northern Sámi | Hálli 1 | [Desktop](assets/screenshots/desktop-se.png) |
| Norsk bokmål | Norwegian Bokmål | Taler 1 | [Android](assets/screenshots/android-nb.png) |
| Norsk nynorsk | Norwegian Nynorsk | Talar 1 | [iPhone](assets/screenshots/iphone-nn.png) |

You can switch during a session. Controls and speaker labels change immediately, including the labels in text you copy or share. The app keeps transcribing Northern Sámi. The words, timestamps and speaker numbers stay the same. System dialogs may use the device language.

## Screenshots

The 0.4.0 welcome screens on [desktop](assets/screenshots/desktop-welcome.png), [Android](assets/screenshots/android-welcome.png) and [iPhone](assets/screenshots/iphone-welcome.png) show the experimental notice. You can also read it in **About**.

All three apps transcribed two [Northern Sámi recordings](https://huggingface.co/spaces/NbAiLab/f5-tts-north-sami/tree/main). The timestamps and speaker labels show the change to **Speaker 2** at **00:11**.

[![Desktop player at 00:12 with Speaker 2 highlighted in a two-speaker transcript](assets/screenshots/desktop.png)](assets/screenshots/desktop.png)

| Android | iPhone |
|:---:|:---:|
| <a href="assets/screenshots/android.png"><img src="assets/screenshots/android.png" width="270" alt="Android app playing a Northern Sámi recording with Speaker 2 highlighted"></a> | <a href="assets/screenshots/iphone.png"><img src="assets/screenshots/iphone.png" width="285" alt="iPhone showing playback controls and the current segment highlighted"></a> |

## Use the apps

1. Enable **Speaker labels** (**Speakers** on Android) before starting if you want to separate speakers. Nemotron assigns anonymous numbers within one recording. The same number in another recording can refer to a different person.
2. For a recording, choose **Audio files** on desktop, **Import audio** on Android or **Import** on iPhone. Desktop also accepts drag and drop and [multiple recordings](#transcribe-several-files-on-desktop). Press **Play** to check the audio. You can seek, pause or choose a different file before selecting **Transcribe**. [Desktop preview](assets/screenshots/preview.png) · [Android preview](assets/screenshots/android-preview.png) · [iPhone preview](assets/screenshots/iphone-preview.png)
3. For live speech, choose **Live mic → Start recording** on desktop or **Record** on mobile. Allow microphone access and keep the app in the foreground. Interim words may change. Use [Pause and Resume](#pause-or-add-to-a-recording) for breaks. Press **Stop** to finish processing the last words. [Paused on Android](assets/screenshots/android-paused.png) · [Paused on iPhone](assets/screenshots/iphone-paused.png)

### Listen and follow the transcript

**Timestamps** are on by default. After a file or live session, click or tap a segment to start playback at its timestamp. Audio continues into the following segments, preserving pauses in the recording. The highlight follows the current segment and scrolls it into view. Use the player to pause, resume, seek or restart from the beginning. On desktop you can also focus a timed segment and press Enter or Space.

Hiding timestamps turns off segment navigation. You can hide and restore speakers after an analyzed session. If the session ran with speaker analysis off, enable it and transcribe the audio again.

### Export a transcript

Use **Export** on desktop or the download icon beside the transcript on [Android](assets/screenshots/android-export.png) or [iPhone](assets/screenshots/iphone-export.png). Choose a format and a save location before closing the app or starting another session. The same options work for imported files and live speech.

| Format | Saved content |
|---|---|
| Plain text (`.txt`) | Text with the timestamps and speaker labels currently shown |
| SubRip (`.srt`) | Numbered subtitle cues with start and end times |
| WebVTT (`.vtt`) | Timed captions for web video and compatible players |
| JSON (`.json`) | Segments with text, start and end times in seconds, and optional speaker numbers |

Subtitle files and JSON keep their timing even if you hide timestamps. Hide speakers to omit their labels or numbers in any format. **Copy** and mobile **Share** use the plain text view.

WAV with PCM audio works across platforms. Desktop decoding also supports common MP3, FLAC, AAC/M4A and Ogg Vorbis files via Symphonia. Container contents matter. Mobile uses the codecs provided by the operating system.

### Audio and privacy

Processing stays on your device. The apps keep the current audio available for review without building a recording history. Keep imported files accessible until you finish reviewing them.

Live replay uses memory on desktop (about 345 MB per hour at 48 kHz), an anonymous temporary file on Android and a protected temporary file on iPhone. Replacing the session or closing the app releases replay audio. On iPhone, the next launch also removes temporary files left by an interrupted session. Saving, copying and sharing text moves it to the destination you choose.

## Build the desktop app

For Android and iPhone builds see the [Android guide](android/README.md) and [iOS guide](ios/README.md). Maintainers can follow the [release checklist](RELEASING.md).

Install Rust through rustup (tested with 1.94.0), Git, Python 3.9+, CMake and a C++17 compiler. The model setup needs network access once. Reserve several GB for dependencies, temporary files and build products. Both models together occupy about 849 MB per packaged app.

- **macOS** requires the Apple command line tools. The universal build needs both Rust targets. Package the app to include its microphone usage description and local signature.
- **Windows** uses the MSVC Rust toolchain, Visual Studio 2022 C++ tools, a Windows SDK and WebView2. For ARM64 install the ARM64 components and ClangCL. Use a short local checkout path.
- **Linux** requires WebKitGTK 4.1, GTK 3 and ALSA. On Ubuntu 24.04 install the following packages.

```sh
sudo apt-get install build-essential cmake git python3 pkg-config libgtk-3-dev libwebkit2gtk-4.1-dev libasound2-dev libxdo-dev
```

Intel macOS uses the SSE4.2 build. On x86-64 Windows and Linux use a recent CPU with AVX2, FMA, F16C and BMI2. On ARM64 use a native ARM64 toolchain. From the repository root, run the following commands. Windows users can substitute `py -3` for `python3`.

```sh
rustup toolchain install 1.94.0
rustup override set 1.94.0
python3 scripts/setup.py
python3 scripts/package.py
```

The packaging script produces a self-contained app under `dist/macos` or an executable and adjacent model folder under `dist/<system>-<machine>`. Keep these files together. For a Mac bundle supporting both architectures, run the following after setup.

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
python3 scripts/package.py --universal
open "dist/macos/Sámi Scribe.app"
```

The Mac package is ad hoc signed for local testing. Distribution on other Macs may require Developer ID signing and notarization. For phone setup see [Android](android/README.md) and [iPhone](ios/README.md).

### Development and tests

Run `python3 scripts/check_locales.py` to check translations for missing keys, mismatched placeholders and inconsistent speaker labels across platforms. This check runs without the models.

```sh
cargo run --locked --release
cargo test --locked --release --workspace
cargo clippy --locked --workspace --all-targets --release -- -D warnings
```

Use a 15–30 second recording with two distinct, successive speakers to exercise the real models. The ignored test checks file transcription with and without diarization, live provisional text, final segment times and two speaker IDs. It reads a local file and never starts the microphone.

```sh
SAMI_TEST_AUDIO=/absolute/path/to/two-speakers.wav cargo test --locked --release -p sami-scribe two_speaker_recording -- --ignored
```

To exercise an output device with one second of synthetic silence, run `cargo test --locked --release -p sami-scribe silent_output -- --ignored`. With Node, Playwright and its Chromium browser installed, `node scripts/test_desktop_ui.cjs` checks the desktop page with simulated native events, including queue order, separate and continuous timing across silent files, batch exports, confidence colors and hover scores, search across colored words, score-free exports, pause and resume, stopping while paused, continuation, recovery from a failed take, source replacement, seeking, highlighting, all three desktop menu layouts, multilingual settings, search, transcript and WAV export, and recovery after a failed or cancelled save.

On macOS and Linux, the desktop executable can also emit final JSON on standard output. Add `--live` to replay the file through the microphone processing mode without pacing it in real time.

```sh
cargo run --locked --release -- --transcribe /absolute/path/to/audio.wav --speakers
```

For compile checks without downloading weights use `python3 scripts/setup.py --sources-only`. A manual GitHub Actions workflow builds and runs model-independent tests on Windows, Linux and macOS. To use external directories, set absolute paths in `PARAKEET_DIR`, `SAMI_MODELS` and `CARGO_TARGET_DIR` before setup and keep them set while building.

## Transcription accuracy

On the full [Northern Sámi WebDataset test split](https://huggingface.co/datasets/NbAiLab/nb-asr-north-sami-webdata/tree/31b004187eecb37df636239ccde49d0497f39e6a/test), the app’s Q5_K model scored **27.33% word error rate (WER)** and the [original NeMo checkpoint](https://huggingface.co/NbAiLab/nb-sami-asr-north-parakeet-e20-lr1p25e-3-g4/tree/a0719a7512a9b85f1d6ec7e608b1d9a976d9016e) scored **27.28%**. Q5_K made three more word errors across 6,360 reference words (1,738 versus 1,735).

| Test source | Clips | Reference words | NeMo FP32 WER | Q5_K WER | Δ (points) |
|---|---:|---:|---:|---:|---:|
| `giellagas-culture` | 134 | 2,109 | 42.29% | 42.82% | +0.52 |
| `divvun-oahpa` | 663 | 3,451 | 18.84% | 18.57% | −0.26 |
| `divvun-misc` | 93 | 800 | 24.12% | 24.25% | +0.12 |
| **Full test set** | **890** | **6,360** | **27.28%** | **27.33%** | **+0.05** |

Lower WER is better. Δ is Q5_K minus NeMo in percentage points, calculated before rounding.

**Why did the first 56 clips score 48.61%?** All came from `giellagas-culture`, the source with the highest error rate for both models. On those exact recordings NeMo made 372 errors in 790 reference words (**47.09% WER**). Q5_K made 384 (**48.61% WER**). The difference on that shard was 1.52 percentage points. The larger drop to 27.33% on the full test set reflects the mix of sources.

Both systems transcribed the same WAV files on an Apple Silicon Mac with speaker labels off. The comparison used the desktop app in file mode and NeMo Toolkit 2.7.3 in FP32 on CPU. After case folding and Unicode word tokenization, we summed substitutions, deletions and insertions across clips and divided by the total number of reference words.

### Local accuracy check

If you already have access to a Northern Sámi WebDataset test shard, run the following command on macOS. On Linux, substitute the path to the packaged executable.

```sh
python3 scripts/evaluate.py "dist/macos/Sámi Scribe.app/Contents/MacOS/sami-scribe" /path/to/test/data-00000-of-00016.tar.gz
```

The evaluator transcribes each WAV independently, reading the matching JSON `text` field. It case-folds both strings, extracts Unicode word tokens, and divides total word-level edit distance by total reference words. It reports aggregate counts only. Add `--live` for incremental decoding or `--limit 3` for a quick check. Use locally authorized data and keep private recordings and reference text outside the checkout. Results from a single shard may vary significantly from a full evaluation.

## Models and processing

- [NbAiLab Northern Sámi Parakeet TDT](https://huggingface.co/NbAiLab/nb-sami-asr-north-parakeet-e20-lr1p25e-3-g4) supplies the Q5_K weights. The setup script verifies the portable archive and extracts only `model.gguf`. It never executes that archive. The associated [Northern Sámi WebDataset](https://huggingface.co/datasets/NbAiLab/nb-asr-north-sami-webdata) is access-controlled. It is not needed to build or run the apps.
- [NVIDIA Nemotron 3 Diarization](https://huggingface.co/nvidia/Nemotron-3-Diarization) supplies the Q8_0 weights. The [adapter](native/prepare_diar.py) maps GGUF metadata and tensor names and adds the expected Hann window. It copies the checkpoint tensor bytes unchanged. The engine can assign up to eight speaker numbers. Simultaneous speech is reduced to one label per word.
- [parakeet.cpp](https://github.com/mudler/parakeet.cpp) and [ggml](https://github.com/ggml-org/ggml) provide CPU inference through the [native bridge](native/bridge.h). Source revisions, download URLs and SHA-256 digests are pinned in [setup.py](scripts/setup.py). See [model and runtime notices](assets/NOTICE.txt) for attribution and license information.

The [Rust engine](core/src/lib.rs) receives mono PCM, resamples to 16 kHz when necessary and aligns the model's word times to speaker turns. It selects a quiet cut in overlapping windows and keeps one second of preceding audio for context. File recognition uses windows of up to 22 seconds. Live mode re-decodes a moving window of up to nine seconds, requesting interim results after roughly two seconds of new audio. Nemotron processes each sample once with a continuous speaker cache. The mobile apps call [the same API](include/sami.h) over JNI or Swift's C interop.

## What to expect

In 0.4.0 tests on macOS, Android Emulator and iPhone Simulator, we recorded the same two-speaker sample twice using prerecorded input. Pausing, resuming and continuing after Stop produced a single 49.19975-second WAV. All 787,196 samples matched the input, and the second take’s subtitles shifted by the first take’s duration (24.599875 seconds), rounded to milliseconds.

For 0.4.0, the [Windows and Ubuntu release checks](https://github.com/NationalLibraryOfNorway/nb-sami-asr-parakeet-apps/actions/runs/50267952827) ran the extracted x64 and ARM64 packages through file transcription and live replay with both speakers. The Mac disk image passed the same checks on Apple silicon and under Rosetta. We installed the signed APK on an ARM64 Android 17 emulator with 16 KB pages and checked two-speaker SRT export. We built both iOS apps from the extracted Xcode kit and launched the packaged app in iPhone Simulator. These mobile checks used virtual devices.

The [standalone Linux tests](https://github.com/NationalLibraryOfNorway/nb-sami-asr-parakeet-apps/actions/runs/50267945144) verify file transcription, live replay, timestamps and speaker labels on Ubuntu 22.04 and Debian 12. They also open the interface and switch modes on both systems and Ubuntu 24.04. These tests run without networking. Replay tests use a WAV and do not measure microphone latency.

Speech recognition can omit or repeat words at boundaries, especially during overlap, noise or code switching. Segment times are approximate. Review important transcripts against the audio. A speaker label indicates estimated voice activity and does not establish identity.

The Mac, Android emulator and iPhone simulator all produced two distinct speaker labels on a 24.6-second test made from the two [reference recordings](https://huggingface.co/spaces/NbAiLab/f5-tts-north-sami/tree/main). Real-time speed depends on CPU, temperature, load and speaker analysis. In the 0.1.0 benchmark, live replay with speaker labels took 7.7 seconds on Apple Silicon, 38.8 seconds for the x86-64 build under Rosetta and 48–64 seconds on the Android emulator. These are unpaced single-recording checks. The Rosetta result does not measure native Intel hardware. Physical phone throughput and microphone quality remain unverified. If text falls behind, disable speakers for the next run or transcribe a recording in file mode.
