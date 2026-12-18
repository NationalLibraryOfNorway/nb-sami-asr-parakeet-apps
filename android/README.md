<p align="center">
  <img src="../assets/icon.svg" width="108" height="83" alt="A Northern Sámi speech waveform in the colors of the Sámi flag">
</p>

<h1 align="center">Sámi Scribe for Android</h1>

> [!IMPORTANT]
> **Sámi Scribe is experimental.** We make no guarantees of any kind. This is not an official app of the National Library of Norway, and the library does not maintain it.

The [signed release APK](https://github.com/NationalLibraryOfNorway/nb-sami-asr-parakeet-apps/releases/download/v0.3.1/SamiScribe-0.3.1-Android.apk) supports Android 9 and newer on 64-bit ARM and x86 devices.
Both speech models are in the APK. The app asks for microphone access only when
you tap **Record**. It has no network permission. Allow roughly 2 GB of free
storage for the app and its private model copies, plus extra space for installation
and updates. Use a recent device with at least 4 GB of RAM for testing.

<p align="center">
  <a href="../assets/screenshots/android.png">
    <img src="../assets/screenshots/android.png" width="270" alt="Sámi Scribe on Android showing a Northern Sámi transcript with timestamps and two speakers">
  </a>
</p>

## Try it

Download the APK on your device, open it in Files and follow Android’s install prompts.
If you previously installed a debug APK, save any active transcript first. Android
requires you to uninstall a build signed with a different key before installing
this release. Future updates signed with the same release key can install in place.

With one test device connected by USB, you can also run this from the download folder.

```sh
adb install -r SamiScribe-0.3.1-Android.apk
```

* Tap the [globe at the top right](../assets/screenshots/android-language.png)
  to choose **English** (default), **Davvisámegiella** (Northern Sámi),
  **Norsk bokmål** or **Norsk nynorsk**. The app remembers your choice. You
  can switch during transcription. Controls and speaker labels change, while
  the Northern Sámi words, timestamps and speaker numbers stay the same.
* Turn on **Speakers** before starting to run Nemotron. Labels are anonymous
  and reset for each recording. You can show or hide labels on an analyzed
  transcript. Enabling this after a run without speaker analysis applies to
  your next recording.
* Tap **Import audio** and choose a file from the Android document picker.
  Use the [preview controls](../assets/screenshots/android-preview.png) to play or seek.
  Tap **Choose another** to change files or **Transcribe** to begin.
  The phone’s media codecs determine format support. Try PCM WAV, MP3 or
  AAC in M4A.
* Tap **Record** and wait for **Listening**. Interim text appears in italics.
  Keep the app in the foreground. **Stop recording** or leaving the app ends
  microphone access and processes remaining audio. On slower hardware the app
  combines pending audio blocks and can lag. If the 30-second queue fills,
  capture stops and reports an error instead of silently omitting samples.
* **Timestamps** are on by default. Once transcription finishes, tap a timed
  segment to start playback there. The highlight follows the audio through
  the next segments. Use the bottom player to pause, resume, seek or play
  from the beginning. Hiding timestamps disables segment navigation.
* Tap the [download icon](../assets/screenshots/android-export.png) above the
  transcript to save a text file, SRT or WebVTT subtitles, or JSON segments
  using the Android document picker.
  This works after a file or live session. Plain text, **Copy** and **Share**
  follow both display switches. Subtitles and JSON always include timing.
  Turn **Speakers** off to omit speaker labels and IDs from all formats.
* Save the transcript before replacing it or closing the app. Imported files
  stay with their provider. For microphone replay the app uses a private
  temporary audio file with its name removed before any samples are written.
  Android frees the audio when the session is replaced or the app closes.
  If storage runs out, transcription can continue without replay.

## Recording and menus in Android 0.4.0

These options are available when building the 0.4.0 source. The signed 0.3.1
download above still uses the **info** button for credits.

### Show word confidence

Turn on [**Word confidence**](../assets/screenshots/android-confidence.png)
below **Timestamps** and **Speakers**, or in **Settings**, to color the words
by the model’s confidence. Seven shades run
from red (lower confidence) through amber to green (higher confidence).
A high score can still accompany an error. Words without a score keep
their normal text color.

To see a percentage, press and hold a word in a playable timed segment.
A regular tap still plays the audio. During live transcription or with
timestamps hidden, tap a word instead. You can also hover with a mouse
or stylus. Scores that round to 100% appear as `>99%`. Very small positive
scores that round to zero appear as `<1%`.

The switch starts off. You can change it during live transcription or
while reviewing a recording or file. The app remembers your choice. Search,
copy, sharing and all four transcript exports use the original text without
the colors or percentages.

### Pause and continue a recording

* During live transcription, tap **Pause** to turn off microphone capture.
  **Resume** continues the same session. The timer, saved audio and timestamps
  exclude the pause. The app can finish processing speech recorded before
  you paused. Tap **Stop recording** at any time, including while paused, to
  review or save the recording.
* To add more audio after stopping, tap **Record** and choose **Continue
  recording**. The app keeps the existing transcript and appends the new audio
  at the end of the recording, including any silence already recorded. Playback
  and WAV export cover the whole recording. Save again to keep the additions.
  **Start a new recording** offers to save any unsaved work first.
  Imported files cannot be extended.
* Each addition after a stop uses the current **Speakers** setting. Speaker
  matching starts over and labels continue after the highest existing number.
  To match voices across the entire recording, enable **Speakers** and choose
  **⋮ → Transcribe again**.
* Continuing needs enough temporary storage for a copy of the recording.
  If you cancel, stop before any new audio arrives or encounter an error, the
  app keeps the previous recording and transcript intact.

### More options

Tap **⋮** beside the globe. This menu stays visible while you scroll through a
long recording. Unavailable commands become active when an audio file or
finished transcript is available.

* **Find in transcript** searches the displayed text without regard to case.
  The arrows jump between matches. Use **×** to return to the transcript.
* **Playback** lets you jump to adjacent timestamped segments, skip backward
  or forward, and change the speed from 0.5× to 2×. Turn off **Follow playback**
  to read elsewhere while the current segment stays highlighted.
* **Transcribe again** runs the current file or microphone recording through
  the models with the current speaker setting. To start over with a blank
  screen, use **New transcription**.
* **Save transcript** uses your preferred format. The download icon offers
  all four transcript formats. After recording, tap the download icon or
  **⋮** and choose **Save recording (.wav)** to keep the microphone audio
  as a separate mono PCM file, even if no speech was detected.
* **Settings** remembers the app language, preferred microphone, timestamps,
  speakers, default export format, playback speed, automatic scrolling and
  skip interval (5, 10, 15 or 30 seconds). If a preferred microphone is
  disconnected, the system chooses an available microphone.
* **Remember recent files** starts off. Enable it in Settings to use
  **Open recent** for up to ten imported documents. Android must allow
  continued access to the document. Clear the list or switch this setting off
  to remove saved references and release persistent permissions.
* **Help** includes the quick guide, model information, version and licenses.
  Links marked ↗ open GitHub in your browser and may require signing in.

**Back** offers to stop an active transcription for review. Before leaving or
replacing unsaved work you can **Save**, **Discard** or **Cancel**. If both text
and microphone audio need saving, Android asks where to save each file.
Cancelling either picker keeps the session open. Android can still stop a
background app without warning, so save important work before switching apps.

## Build from source

Use JDK 17, Android SDK Platform 36.1, Build Tools 35.0.0, NDK r28c,
CMake, a current Rust toolchain, Git and Python 3. The included Gradle
wrapper runs Gradle 8.13. In Android Studio's SDK Manager, select
**Show Package Details** to install specific versions.

From the repository root, adjust the SDK location for your system.

```sh
export ANDROID_HOME="$HOME/Library/Android/sdk"
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/28.2.13676358"
rustup target add aarch64-linux-android x86_64-linux-android
python3 scripts/setup.py
cargo build --release -p sami --target aarch64-linux-android --target x86_64-linux-android
cd android
./gradlew :app:assembleDebug
```

Gradle links the Rust static libraries via JNI and signs the debug APK at
`app/build/outputs/apk/debug/app-debug.apk`. Rebuild both Rust targets after
native or Rust changes. Optional environment variables `CARGO_TARGET_DIR` and
`SAMI_MODELS` must point to absolute directories. A debug APK signed with
a different key cannot update the supplied test APK in place.

## Device smoke test

This optional instrumentation test runs a local speech file through Android
decoding, the streaming Rust engine and Nemotron. It checks interim results,
nonempty final text, segment times, speaker labels, replay duration, subtitle
syntax, JSON output, WAV export, replay sample fidelity and segment navigation.
It uses a simulated microphone to check pause, resume and stop while paused.
It also checks recording rollback, PCM concatenation, exact time offsets and
speaker numbering across takes. The test verifies confidence alignment and
checks that the scores stay out of exported files.
Use an audible clip of at least 10 seconds. The fixture is included only in the
test APK.

From this directory with one unlocked emulator or test phone attached, run

```sh
export SAMI_TEST_AUDIO=/absolute/path/to/speech.wav
./gradlew :app:installDebug :app:installDebugAndroidTest
adb shell am instrument -w no.nb.samiscribe.test/no.nb.samiscribe.LiveSmoke
```

For known two-speaker audio, insert `-e twoSpeakers true` after `-w`.
Success prints counts and instrumentation code `-1`. The timing measures
processing of a file in streaming mode, excluding model setup. It does
not measure microphone latency.
