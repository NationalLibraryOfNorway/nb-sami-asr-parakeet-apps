import AVFoundation
import Observation
import UIKit

func clockText(_ value: Double) -> String {
    let n = max(0, Int(value))
    if n >= 3600 { return String(format: "%d:%02d:%02d", n / 3600, n / 60 % 60, n % 60) }
    return String(format: "%02d:%02d", n / 60, n % 60)
}

@MainActor @Observable
final class Recorder {
    enum Phase { case ready, preview, requesting, opening, live, file, stopping, done, cancelled }
    private(set) var playback: Playback?
    var timestamps = UserDefaults.standard.object(forKey: "defaultTimestamps") as? Bool ?? true
    var speakers = UserDefaults.standard.bool(forKey: "defaultSpeakers")
    var failure: RecordingError?
    var permissionDenied = false
    var transcriptSaved = false
    var recordingSaved = false

    private(set) var phase: Phase = .ready
    private enum InputName {
        case microphone, file(String)
        #if DEBUG && targetEnvironment(simulator)
        case replay
        #endif
    }
    private var inputName: InputName?
    func sourceName(in language: AppLanguage) -> String {
        switch inputName {
        case .file(let name): return name
        case .microphone: return language["microphone"]
        #if DEBUG && targetEnvironment(simulator)
        case .replay: return "Live replay"
        #endif
        case nil: return ""
        }
    }

    private(set) var segments = [Segment]()
    private(set) var elapsed: Double = 0
    private(set) var duration: Double?
    private(set) var history = [Float](repeating: 0, count: 44)
    private var liveInput: LiveInput?
    private(set) var paused = false
    var isRecording: Bool { liveInput != nil }
    var recordingTime: Double { (previousTake?.player.duration ?? 0) + (liveInput?.duration ?? 0) }

    // The existing player owns the original protected WAV and finalized cues.
    // Keep both and their saved flags until the combined file can be played.
    @MainActor private struct PreviousTake {
        let player: Playback
        let phase: Phase
        let detectedSpeakers: Bool
        let lastSpeaker: Int

        func adding(_ segments: [Segment]) -> [Segment] {
            player.segments + segments.map { cue in
                Segment(start: player.duration + cue.start, end: player.duration + cue.end,
                        speaker: cue.speaker > 0 ? lastSpeaker + cue.speaker : 0,
                        text: cue.text, partial: cue.partial, confidence: cue.confidence)
            }
        }
    }
    private var previousTake: PreviousTake?
    private(set) var detectedSpeakers = false
    private let microphone = Microphone()
    private var worker: Thread?
    private var savedIdlePreference = false

    var busy: Bool {
        switch phase {
        case .ready, .preview, .done, .cancelled: return false
        default: return true
        }
    }

    func exportData(_ format: TranscriptFormat, in language: AppLanguage) throws -> Data {
        try format.data(segments, language: language, timestamps: timestamps, speakers: speakers)
    }

    func transcript(in language: AppLanguage) -> String {
        guard let data = try? exportData(.txt, in: language) else { return "" }
        return String(decoding: data, as: UTF8.self)
    }

    func play(from time: Double? = nil) {
        guard !busy else { return }
        do { try playback?.play(from: time) }
        catch { failure = .playbackError }
    }

    var hasRecording: Bool { playback?.audio.isRecording == true }

    var hasSelectedFile: Bool {
        if case .file = inputName { return playback != nil }
        return false
    }

    func clear() {
        guard !busy else { return }
        playback?.pause()
        playback = nil
        phase = .ready
        inputName = nil
        segments.removeAll()
        transcriptSaved = false
        recordingSaved = false
        elapsed = 0
        duration = nil
        detectedSpeakers = false
        history = [Float](repeating: 0, count: 44)
    }

    func record(continuing: Bool = false) async {
        guard !busy, !continuing || hasRecording else { return }
        playback?.pause()
        let previous = phase
        phase = .requesting
        guard await AVAudioApplication.requestRecordPermission() else {
            phase = previous
            permissionDenied = true
            return
        }
        guard UIApplication.shared.applicationState != .background else {
            phase = previous
            return
        }
        phase = previous
        do {
            startCapture(try microphone.start(), name: .microphone, continuing: continuing)
        } catch {
            failure = error as? RecordingError ?? .microphoneStart
        }
    }

    private func startCapture(_ input: LiveInput, name: InputName, continuing: Bool) {
        if continuing {
            guard let playback, playback.audio.isRecording else {
                microphone.stop()
                input.finish()
                failure = .appendError
                return
            }
            previousTake = PreviousTake(player: playback, phase: phase, detectedSpeakers: detectedSpeakers,
                                        lastSpeaker: segments.map(\.speaker).max() ?? 0)
            self.playback = nil
            elapsed = playback.duration
            duration = nil
            history = [Float](repeating: 0, count: 44)
        } else {
            clear()
        }
        liveInput = input
        start(.microphone(input, previous: previousTake?.player.audio), name: name)
    }

    func togglePause() {
        guard let input = liveInput else { return }
        if paused {
            input.setPaused(false)
            do {
                try microphone.resume()
                paused = false
            } catch {
                input.setPaused(true)
                failure = .microphoneStart
            }
        } else {
            input.setPaused(true)
            microphone.pause()
            paused = true
        }
    }

    private func finishCapture() {
        microphone.stop()
        liveInput?.finish()
        liveInput = nil
        paused = false
    }

    @discardableResult
    func select(_ url: URL) -> Bool {
        guard !busy else { return false }
        do {
            let preview = try Playback(ReviewAudio(file: url))
            clear()
            playback = preview
            inputName = .file(url.lastPathComponent)
            phase = .preview
            return true
        } catch {
            failure = error as? RecordingError ?? .fileAccess
            return false
        }
    }

    func transcribe() {
        guard !busy, let file = playback, let name = inputName else { return }
        file.pause()
        file.segments = []
        file.seek(0)
        let alreadySaved = recordingSaved
        clear()
        start(.file(file.audio), name: name)
        recordingSaved = alreadySaved
        playback = file
    }

    private func start(_ source: Source, name: InputName) {
        phase = .opening
        inputName = name
        detectedSpeakers = speakers
        savedIdlePreference = UIApplication.shared.isIdleTimerDisabled
        UIApplication.shared.isIdleTimerDisabled = true
        worker = Transcription.run(source, speakers: speakers) { [weak self] in self?.receive($0) }
    }

    private func receive(_ update: Update) {
        switch update {
        case let .opened(duration):
            self.duration = duration
            if phase != .stopping { phase = isRecording ? .live : .file }
        case .review(let audio):
            playback = audio.flatMap { try? Playback($0) }
        case let .progress(seconds, segments, volume):
            elapsed = (previousTake?.player.duration ?? 0) + seconds
            if let segments { self.segments = previousTake?.adding(segments) ?? segments }
            if isRecording {
                history.removeFirst()
                history.append(volume)
            }
        case let .ended(error, cancelled):
            finishCapture()
            worker = nil
            UIApplication.shared.isIdleTimerDisabled = savedIdlePreference
            phase = (cancelled || error != nil) ? .cancelled : .done
            failure = cancelled ? nil : error
            if let previous = previousTake {
                previousTake = nil
                // Require a complete new take to the nearest 16 kHz sample.
                if !cancelled, error == nil, let playback, elapsed > previous.player.duration,
                   abs(playback.duration - elapsed) < 0.5 / 16_000 {
                    recordingSaved = false
                    if segments != previous.player.segments { transcriptSaved = false }
                    detectedSpeakers = detectedSpeakers || previous.detectedSpeakers
                } else {
                    if !cancelled && error == nil && elapsed > previous.player.duration { failure = .appendError }
                    playback = previous.player
                    segments = previous.player.segments
                    elapsed = previous.player.duration
                    detectedSpeakers = previous.detectedSpeakers
                    phase = previous.phase
                }
            }
            playback?.segments = segments
            if !cancelled && failure == nil && !segments.isEmpty && playback == nil { failure = .playbackError }
        }
    }

    func stop() {
        guard busy, phase != .requesting, phase != .stopping else { return }
        phase = .stopping
        if isRecording {
            finishCapture() // Drain queued audio and flush the last sentence, including when paused.
        } else {
            worker?.cancel()
        }
    }

    func engineConfigurationDidChange(_ engine: AVAudioEngine?) {
        guard let engine, microphone.owns(engine), !engine.isRunning else { return }
        endRecordingIfNeeded()
    }

    func endRecordingIfNeeded() {
        if isRecording { stop() }
    }
}

#if DEBUG && targetEnvironment(simulator)
extension Recorder {
    // Use the real queue, resampler, worker and WAV writer without requesting
    // microphone access. Fixtures must fit in the bounded live input queue.
    private func replay(_ url: URL, continuing: Bool, testPauses: Bool) throws {
        let file = try AVAudioFile(forReading: url)
        let input = LiveInput(format: file.processingFormat)
        guard file.length > 0, file.length <= 4096 * 256,
              let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: 4096)
        else { throw RecordingError.fileAccess }
        startCapture(input, name: .replay, continuing: continuing)
        defer { stop() }
        var remaining = file.length
        while remaining > 0 {
            try file.read(into: buffer, frameCount: AVAudioFrameCount(min(remaining, 4096)))
            guard buffer.frameLength > 0 else { break }
            remaining -= Int64(buffer.frameLength)
            if testPauses && remaining % 3 == 0 {
                let checkpoint = recordingTime
                togglePause()
                input.receive(buffer, AVAudioTime(hostTime: 0))
                guard paused, checkpoint == recordingTime else { throw RecordingError.appendError }
                togglePause()
            }
            input.receive(buffer, AVAudioTime(hostTime: 0))
        }
        if testPauses { togglePause() } // Stop must work while paused, too.
    }

    private func waitForResult() async throws {
        while busy { try await Task.sleep(for: .milliseconds(50)) }
        if let failure { throw failure }
    }

    private func checkContinuation(_ url: URL) async throws {
        guard let original = playback, hasRecording else { throw RecordingError.appendError }
        transcriptSaved = true
        recordingSaved = true
        let format = try AVAudioFile(forReading: url).processingFormat
        for error: RecordingError? in [nil, .microphoneChanged] {
            let input = LiveInput(format: format)
            startCapture(input, name: .replay, continuing: true)
            input.finish(error: error)
            stop()
            do { try await waitForResult() }
            catch RecordingError.microphoneChanged where error == .microphoneChanged { failure = nil }
            guard playback === original, segments == original.segments, transcriptSaved, recordingSaved
            else { throw RecordingError.appendError }
        }
        try replay(url, continuing: true, testPauses: true)
        try await waitForResult()
        guard playback !== original, !recordingSaved, !transcriptSaved,
              segments.starts(with: original.segments),
              segments.dropFirst(original.segments.count).contains(where: { $0.confidence != nil }),
              playback?.segments == segments else { throw RecordingError.appendError }
    }

    private func checkConfidence() throws {
        var search = TranscriptSearch()
        let example = Segment(start: 0, end: 1, speaker: 0, text: "Čájet  sáni!\tja", partial: false,
                              confidence: [0.83, nil, 0.975])
        search.find("ČÁJET  SÁNI", in: [example])
        let scored = search.line(example.text, at: 0, confidence: example.confidence, percentages: true)
        let missing = search.line(example.text, at: 0, confidence: nil)
        let mismatch = search.line(example.text, at: 0, confidence: [1, 0])
        let edges = search.line("A B C D E F G", at: 1, confidence: [0, 0.003, 0.99, 0.996, 1, -1, 2],
                                percentages: true)
        let colored = search.line("A B C D E F G", at: 1, confidence: [0, 0.55, 0.7, 0.8, 0.85, 0.9, 1])
        guard String(scored.characters) == "Čájet\u{202F}83%  sáni!\tja\u{202F}98%",
              String(edges.characters) == "A\u{202F}0% B\u{202F}<1% C\u{202F}99% D\u{202F}>99% E\u{202F}>99% F G",
              String(colored.characters) == "A B C D E F G",
              colored.runs.compactMap({ $0.foregroundColor }) == TranscriptSearch.colors,
              scored.runs.contains(where: { $0.backgroundColor != nil }),
              String(missing.characters) == example.text, missing == mismatch else {
            throw RecordingError.engineStopped
        }
        // Real fixture audio must include at least one displayable score.
        guard segments.contains(where: { segment in
            let line = search.line(segment.text, at: -1, confidence: segment.confidence)
            return line.runs.contains(where: { $0.foregroundColor != nil })
        }) else { throw RecordingError.engineStopped }
    }

    func runFixture(_ url: URL, arguments: [String]) async {
        let output = URL.documentsDirectory.appending(path: "result.txt")
        let language = UserDefaults.standard.string(forKey: AppLanguage.preferenceKey)
            .flatMap(AppLanguage.init(rawValue:)) ?? .english
        do {
            if arguments.contains("-testLive") {
                let append = arguments.contains("-testContinue")
                try replay(url, continuing: false, testPauses: append)
                try await waitForResult()
                if append { try await checkContinuation(url) }
            } else {
                guard select(url), !hasRecording else { throw RecordingError.fileAccess }
                if arguments.contains("-preview") { return }
                transcribe()
                try await waitForResult()
            }
            if arguments.contains("-testConfidence") { try checkConfidence() }
            for format in TranscriptFormat.allCases {
                let path = URL.documentsDirectory.appending(path: "export." + format.rawValue)
                try exportData(format, in: language).write(to: path, options: .atomic)
            }
            if let audio = playback?.audio, audio.isRecording {
                let path = URL.documentsDirectory.appending(path: "export.wav")
                try? FileManager.default.removeItem(at: path)
                try FileManager.default.copyItem(at: audio.url, to: path)
            }
            let review = URL.documentsDirectory.appending(path: "review.txt")
            try String(playback?.duration ?? 0).write(to: review, atomically: true, encoding: .utf8)
            try transcript(in: language).write(to: output, atomically: true, encoding: .utf8)
        } catch {
            try? "ERROR \(error)".write(to: output, atomically: true, encoding: .utf8)
        }
    }
}
#endif
