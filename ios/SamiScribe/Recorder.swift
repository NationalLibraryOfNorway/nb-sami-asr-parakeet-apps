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
    enum Phase { case ready, requesting, opening, live, file, stopping, done, cancelled }
    var timestamps = true
    var speakers = false
    var failure: RecordingError?
    var permissionDenied = false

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
    private(set) var recordingSince: Date?
    private(set) var detectedSpeakers = false
    private let microphone = Microphone()
    private var worker: Thread?
    private var savedIdlePreference = false

    var busy: Bool {
        switch phase {
        case .ready, .done, .cancelled: return false
        default: return true
        }
    }

    func transcript(in language: AppLanguage) -> String {
        segments.map { segment in
            var parts = [String]()
            if timestamps { parts.append("[\(clockText(segment.start)) – \(clockText(segment.end))]") }
            if speakers && segment.speaker > 0 { parts.append(language.speaker(segment.speaker)) }
            parts.append(segment.text)
            return parts.joined(separator: "  ")
        }.joined(separator: "\n")
    }

    func clear() {
        guard !busy else { return }
        phase = .ready
        inputName = nil
        segments.removeAll()
        elapsed = 0
        duration = nil
        detectedSpeakers = false
        history = [Float](repeating: 0, count: 44)
    }

    func record() async {
        guard !busy else { return }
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
            let input = try microphone.start()
            recordingSince = Date()
            start(.microphone(input), name: .microphone)
        } catch {
            failure = error as? RecordingError ?? .microphoneStart
        }
    }

    func open(_ url: URL) {
        guard !busy else { return }
        start(.file(url), name: .file(url.lastPathComponent))
    }

    #if DEBUG && targetEnvironment(simulator)
    // Exercise the same tap, converter and live engine as recording without
    // requesting access to a physical microphone. Use a short fixture.
    func replay(_ url: URL) throws {
        let file = try AVAudioFile(forReading: url)
        let input = LiveInput(format: file.processingFormat)
        guard file.length > 0, file.length <= 4096 * 256,
              let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: 4096)
        else { throw RecordingError.fileAccess }
        // Keep the entire fixture below the live backlog limit. This path is
        // compiled only for the Debug simulator target.
        var remaining = file.length
        while remaining > 0 {
            try file.read(into: buffer, frameCount: AVAudioFrameCount(min(remaining, 4096)))
            guard buffer.frameLength > 0 else { break }
            remaining -= Int64(buffer.frameLength)
            input.receive(buffer, AVAudioTime(hostTime: 0))
        }
        input.finish()
        recordingSince = Date()
        start(.microphone(input), name: .replay)
    }
    #endif

    private func start(_ source: Source, name: InputName) {
        clear()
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
            if phase != .stopping { phase = recordingSince == nil ? .file : .live }
        case let .progress(seconds, segments, volume):
            elapsed = seconds
            if let segments { self.segments = segments }
            if recordingSince != nil {
                history.removeFirst()
                history.append(volume)
            }
        case let .ended(error, cancelled):
            microphone.stop()
            recordingSince = nil
            worker = nil
            UIApplication.shared.isIdleTimerDisabled = savedIdlePreference
            phase = (cancelled || error != nil) ? .cancelled : .done
            if !cancelled { failure = error }
            #if DEBUG && targetEnvironment(simulator)
            if ProcessInfo.processInfo.arguments.contains("-testAudio") {
                let output = URL.documentsDirectory.appending(path: "result.txt")
                let language = UserDefaults.standard.string(forKey: AppLanguage.preferenceKey)
                    .flatMap(AppLanguage.init(rawValue:)) ?? .english
                let result = error.map { "ERROR " + language[$0.rawValue] } ?? transcript(in: language)
                try? result.write(to: output, atomically: true, encoding: .utf8)
            }
            #endif
        }
    }

    func stop() {
        guard busy, phase != .requesting, phase != .stopping else { return }
        phase = .stopping
        if recordingSince != nil {
            recordingSince = nil
            microphone.stop() // Let the worker drain queued audio and flush the last sentence.
        } else {
            worker?.cancel()
        }
    }

    func engineConfigurationDidChange(_ engine: AVAudioEngine?) {
        guard let engine, microphone.owns(engine), !engine.isRunning else { return }
        endRecordingIfNeeded()
    }

    func endRecordingIfNeeded() {
        if recordingSince != nil { stop() }
    }
}
