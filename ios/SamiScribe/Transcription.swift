import Foundation

struct Segment: Decodable, Equatable {
    let start: Double
    let end: Double
    let speaker: Int
    let text: String
    let partial: Bool
    let confidence: [Double?]?
}

enum Source {
    case microphone(LiveInput, previous: ReviewAudio?)
    case file(ReviewAudio)
}

enum Update {
    case opened(duration: Double?)
    case review(ReviewAudio?)
    case progress(seconds: Double, segments: [Segment]?, volume: Float)
    case ended(error: RecordingError?, cancelled: Bool)
}

/// The C handle and all borrowed strings stay on this worker thread.
private final class Session {
    private struct Result: Decodable { let segments: [Segment]? }
    private let handle: UnsafeMutableRawPointer
    private let decoder = JSONDecoder()

    init(live: Bool, speakers: Bool) throws {
        guard let asr = Bundle.main.path(forResource: "asr", ofType: "gguf"),
              let diar = Bundle.main.path(forResource: "diar", ofType: "gguf") else {
            throw RecordingError.modelsMissing
        }
        guard let handle = sami_open(asr, speakers ? diar : nil, live ? 1 : 0) else {
            throw Self.failure()
        }
        self.handle = handle
    }

    deinit { sami_close(handle) }

    private static func failure() -> RecordingError {
        let detail = sami_error().map { String(cString: $0) } ?? ""
        if detail.contains("Parakeet") { return .parakeetFailure }
        if detail.contains("Nemotron") { return .nemotronFailure }
        return .engineStopped
    }

    func feed(_ pcm: [Float], finish: Bool) throws -> [Segment]? {
        let response = pcm.withUnsafeBufferPointer {
            sami_feed(handle, finish ? nil : $0.baseAddress, Int32($0.count), 16_000, finish ? 1 : 0)
        }
        guard let response else { throw Self.failure() }
        let data = Data(bytes: response, count: strlen(response))
        return try decoder.decode(Result.self, from: data).segments
    }
}

enum Transcription {
    static func run(
        _ source: Source, speakers: Bool, deliver: @escaping @MainActor (Update) -> Void
    ) -> Thread {
        let thread = Thread {
            func send(_ update: Update) {
                DispatchQueue.main.async { deliver(update) }
            }
            do {
                try process(source, speakers: speakers, send: send)
                send(.ended(error: nil, cancelled: Thread.current.isCancelled))
            } catch {
                let failure = error as? RecordingError ?? (error is DecodingError ? .engineStopped : .fileAccess)
                send(.ended(error: failure, cancelled: Thread.current.isCancelled))
            }
        }
        thread.qualityOfService = .userInitiated
        thread.name = "Sámi Scribe transcription"
        thread.stackSize = 8 * 1024 * 1024
        thread.start()
        return thread
    }

    private static func process(_ source: Source, speakers: Bool, send: (Update) -> Void) throws {
        let live: Bool
        let read: () throws -> [Float]?
        let duration: Double?
        var previous: ReviewAudio?
        switch source {
        case .file(let audio):
            let reader = try AudioFileReader(url: audio.url)
            guard reader.duration > 0 else { throw RecordingError.fileEmpty }
            live = false
            duration = reader.duration
            read = reader.read
        case .microphone(let input, let recording):
            previous = recording
            live = true
            duration = nil
            let resampler = try AudioResampler(input: input.format)
            var drained = false
            read = {
                if drained { return nil }
                let buffer = try input.read()
                drained = buffer == nil
                return try autoreleasepool { try resampler.convert(buffer) }
            }
        }

        guard !Thread.current.isCancelled else { return }
        let session = try Session(live: live, speakers: speakers)
        send(.opened(duration: duration))
        // An initial transcript can survive an unavailable replay. An append
        // requires both pieces of audio so playback and text cannot diverge.
        var archive = live ? try? LiveArchive() : nil
        if previous != nil && archive == nil { throw RecordingError.appendError }
        var sampleCount = 0
        var lastSent = Date.distantPast
        while !Thread.current.isCancelled {
            let buffer = try read()
            guard !Thread.current.isCancelled else { return }
            if buffer?.isEmpty == true { continue }
            let pcm = buffer ?? []
            do { try archive?.append(pcm) }
            catch {
                if previous != nil { throw RecordingError.appendError }
                archive = nil
            }
            sampleCount += pcm.count
            let segments = try autoreleasepool { try session.feed(pcm, finish: buffer == nil) }
            if live || segments != nil || buffer == nil || Date().timeIntervalSince(lastSent) >= 0.15 {
                lastSent = Date()
                let energy = live ? pcm.reduce(Float.zero) { $0 + $1 * $1 } : 0
                let volume = min(1, 7 * sqrt(energy / Float(max(1, pcm.count))))
                send(.progress(seconds: Double(sampleCount) / 16_000, segments: segments, volume: volume))
            }
            if buffer == nil { break }
        }
        if live && !Thread.current.isCancelled {
            let audio = archive?.audio
            archive = nil // Flush and close the writer before opening the player.
            if let previous, let audio, sampleCount > 0 {
                do { send(.review(try LiveArchive.join(previous, audio))) }
                catch { throw RecordingError.appendError }
            } else if previous == nil {
                send(.review(audio))
            }
        }
    }
}
