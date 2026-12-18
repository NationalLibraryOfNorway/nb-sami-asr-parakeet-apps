import AVFoundation
import Observation

/// Keep microphone replays and files being exported outside Documents and backups.
/// Each object owns just its own private directory. Launch also sweeps leftovers
/// from a previous process killed by the system before deinit could run.
final class SessionFiles {
    private static let root = FileManager.default.temporaryDirectory.appending(path: "ScribeSession")
    private let directory = root.appending(path: UUID().uuidString)

    static func removeStaleFiles() {
        try? FileManager.default.removeItem(at: root)
    }

    init() throws {
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true,
            attributes: [.protectionKey: FileProtectionType.completeUnlessOpen])
    }

    func file(_ name: String) -> URL { directory.appending(path: name) }
    deinit { try? FileManager.default.removeItem(at: directory) }
}

/// Keep scoped file access open for the entire preview, transcription and review.
/// Live audio uses the exact mono samples fed to the recognizer.
final class ReviewAudio {
    let url: URL
    private let scoped: Bool
    private let owner: SessionFiles?
    var isRecording: Bool { owner != nil }

    init(file: URL) {
        url = file
        owner = nil
        scoped = file.startAccessingSecurityScopedResource()
    }

    init(recording: SessionFiles) {
        // One protected PCM WAV serves both on-device playback and export.
        url = recording.file("SamiScribe.wav")
        scoped = false
        owner = recording
    }

    deinit { if scoped { url.stopAccessingSecurityScopedResource() } }
}

final class LiveArchive {
    let audio: ReviewAudio
    private let file: AVAudioFile

    private static let settings: [String: Any] = [
        AVFormatIDKey: kAudioFormatLinearPCM,
        AVSampleRateKey: 16_000,
        AVNumberOfChannelsKey: 1,
        AVLinearPCMBitDepthKey: 16,
        AVLinearPCMIsFloatKey: false,
        AVLinearPCMIsBigEndianKey: false
    ]

    init() throws {
        audio = try ReviewAudio(recording: SessionFiles())
        file = try AVAudioFile(forWriting: audio.url, settings: Self.settings)
    }

    // Build a new WAV off the main thread. Copy signed 16-bit samples in
    // bounded chunks, preserving the original until the result is playable.
    static func join(_ first: ReviewAudio, _ second: ReviewAudio) throws -> ReviewAudio {
        guard first.isRecording, second.isRecording else { throw RecordingError.appendError }
        let audio = try ReviewAudio(recording: SessionFiles())
        let output = try AVAudioFile(forWriting: audio.url, settings: settings,
                                     commonFormat: .pcmFormatInt16, interleaved: true)
        guard let buffer = AVAudioPCMBuffer(pcmFormat: output.processingFormat, frameCapacity: 32_768)
        else { throw RecordingError.appendError }
        for source in [first, second] {
            let input = try AVAudioFile(forReading: source.url, commonFormat: .pcmFormatInt16, interleaved: true)
            guard input.processingFormat == output.processingFormat, input.length > 0 else {
                throw RecordingError.appendError
            }
            var remaining = input.length
            while remaining > 0 {
                guard !Thread.current.isCancelled else { throw RecordingError.appendError }
                let count = min(remaining, Int64(buffer.frameCapacity))
                try input.read(into: buffer, frameCount: AVAudioFrameCount(count))
                guard buffer.frameLength > 0 else { throw RecordingError.appendError }
                try output.write(from: buffer)
                remaining -= Int64(buffer.frameLength)
            }
        }
        return audio
    }

    func append(_ pcm: [Float]) throws {
        guard !pcm.isEmpty else { return }
        guard let buffer = AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: AVAudioFrameCount(pcm.count)),
              let samples = buffer.floatChannelData?[0] else { throw RecordingError.playbackError }
        buffer.frameLength = AVAudioFrameCount(pcm.count)
        pcm.withUnsafeBufferPointer { samples.update(from: $0.baseAddress!, count: $0.count) }
        try file.write(from: buffer)
    }
}

/// One continuous player follows the original timeline, including pauses
/// between cues. Only update the transcript view when the active row changes.
@MainActor @Observable
final class Playback {
    let audio: ReviewAudio
    private let player: AVAudioPlayer
    private(set) var position = 0.0
    private(set) var playing = false
    private(set) var activeIndex: Int?
    var segments: [Segment] = []
    private var ticker: Task<Void, Never>?
    let duration: Double

    func setSpeed(_ speed: Double) {
        player.rate = Float(speed)
    }

    /// The preceding cue in a silent gap is still a valid jump target.
    func adjacent(_ direction: Int) -> Double? {
        if direction < 0 {
            let end = activeIndex ?? segments.endIndex
            return segments[..<end].last(where: { $0.start < position })?.start
        }
        return segments.first(where: { $0.start > position + 0.001 })?.start
    }

    init(_ audio: ReviewAudio) throws {
        self.audio = audio
        player = try AVAudioPlayer(contentsOf: audio.url)
        if audio.isRecording {
            // Derive the append offset from PCM frames, including trailing silence.
            let wav = try AVAudioFile(forReading: audio.url)
            duration = Double(wav.length) / wav.processingFormat.sampleRate
        } else {
            duration = player.duration
        }
        player.enableRate = true
        player.rate = Float(UserDefaults.standard.object(forKey: "playbackSpeed") as? Double ?? 1)
        #if DEBUG && targetEnvironment(simulator)
        if ProcessInfo.processInfo.arguments.contains("-silentPlayback") { player.volume = 0 }
        #endif
        guard player.duration.isFinite, player.duration > 0 else { throw RecordingError.fileEmpty }
    }

    func play(from start: Double? = nil) throws {
        if let start { seek(start) }
        if position >= duration { seek(0) }
        guard !playing else { return }
        let session = AVAudioSession.sharedInstance()
        try session.setCategory(.playback, mode: .spokenAudio)
        try session.setActive(true)
        guard player.play() else {
            try? session.setActive(false, options: .notifyOthersOnDeactivation)
            throw RecordingError.playbackError
        }
        playing = true
        synchronize()
        ticker = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .milliseconds(80))
                guard !Task.isCancelled, let self else { return }
                if !player.isPlaying {
                    pause()
                    seek(duration)
                    return
                }
                synchronize()
            }
        }
    }

    func pause() {
        guard playing else { return }
        ticker?.cancel()
        ticker = nil
        player.pause()
        playing = false
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    func seek(_ seconds: Double) {
        let target = min(duration, max(0, seconds))
        if target >= duration { pause() }
        player.currentTime = target
        synchronize(at: target)
    }

    private func synchronize(at target: Double? = nil) {
        position = target ?? player.currentTime
        var low = 0, high = segments.count
        while low < high {
            let mid = low + (high - low) / 2
            if segments[mid].start <= position { low = mid + 1 } else { high = mid }
        }
        let index = low > 0 && position < segments[low - 1].end ? low - 1 : nil
        if index != activeIndex { activeIndex = index }
    }
}
