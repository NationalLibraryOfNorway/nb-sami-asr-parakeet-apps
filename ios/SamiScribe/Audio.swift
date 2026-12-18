import AVFoundation

// A worker can report an error after the user has switched languages.
// Pass a stable key to the UI rather than capturing the old display language.
enum RecordingError: String, Error {
    case monoConversion, conversionFailed, noTrack, microphoneChanged, microphoneBacklog
    case microphoneMissing, microphoneStart, fileAccess, fileEmpty, modelsMissing
    case parakeetFailure, nemotronFailure, engineStopped, playbackError, exportError, appendError
}

/// One converter per session preserves resampler state across input buffers.
/// Only the worker touches this converter and its output.
final class AudioResampler {
    private let converter: AVAudioConverter
    private let output: AVAudioPCMBuffer

    init(input: AVAudioFormat) throws {
        guard let target = AVAudioFormat(standardFormatWithSampleRate: 16_000, channels: 1),
              let converter = AVAudioConverter(from: input, to: target),
              let buffer = AVAudioPCMBuffer(pcmFormat: target, frameCapacity: 8_000)
        else { throw RecordingError.monoConversion }
        self.converter = converter
        self.output = buffer
        converter.downmix = true
    }

    /// Supply nil at end of stream so delayed samples are also transcribed.
    func convert(_ input: AVAudioPCMBuffer?) throws -> [Float] {
        var samples = [Float]()
        var pending = input
        while true {
            var conversionError: NSError?
            let status = converter.convert(to: output, error: &conversionError) { _, flag in
                guard let chunk = pending else {
                    flag.pointee = input == nil ? .endOfStream : .noDataNow
                    return nil
                }
                flag.pointee = .haveData
                pending = nil
                return chunk
            }
            if let conversionError { throw conversionError }
            guard status != .error, let channel = output.floatChannelData?[0] else {
                throw RecordingError.conversionFailed
            }
            guard status != .endOfStream, output.frameLength > 0 else { break }
            samples.append(contentsOf: UnsafeBufferPointer(start: channel, count: Int(output.frameLength)))
            if status == .inputRanDry { break }
        }
        return samples
    }
}

/// File decoding is incremental. Never keep a whole recording in memory.
final class AudioFileReader {
    private let file: AVAudioFile
    private let buffer: AVAudioPCMBuffer
    private let resampler: AudioResampler
    private var finished = false
    private var consumed: Int64 = 0
    var duration: Double { Double(file.length) / file.processingFormat.sampleRate }

    init(url: URL) throws {
        file = try AVAudioFile(forReading: url, commonFormat: .pcmFormatFloat32, interleaved: false)
        let format = file.processingFormat
        guard format.sampleRate > 0, format.channelCount > 0,
              let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 16_384)
        else { throw RecordingError.noTrack }
        self.buffer = buffer
        resampler = try AudioResampler(input: format)
    }

    func read() throws -> [Float]? {
        if finished { return nil }
        return try autoreleasepool {
            // AVAudioFile can return a nil Cocoa error on a read past EOF.
            let remaining = file.length - consumed
            if remaining > 0 {
                let count = AVAudioFrameCount(min(remaining, Int64(buffer.frameCapacity)))
                try file.read(into: buffer, frameCount: count)
                consumed += Int64(buffer.frameLength)
            }
            if remaining <= 0 || buffer.frameLength == 0 {
                finished = true
                return try resampler.convert(nil)
            }
            return try resampler.convert(buffer)
        }
    }
}

#if os(iOS)
/// A single consumer blocks on this queue. The tap only copies samples and
/// appends to a bounded backlog so slower phones cannot exhaust memory.
final class LiveInput {
    let format: AVAudioFormat
    private let gate = NSCondition()
    private var buffers = [AVAudioPCMBuffer]()
    private var paused = false
    private var frames: Int64 = 0
    private var closed = false
    private var failure: Error?

    init(format: AVAudioFormat) { self.format = format }

    // Keep the tap and the worker in one session across pauses. Count the
    // input we actually accepted, independent of recognition latency.
    var duration: Double {
        gate.lock()
        defer { gate.unlock() }
        return Double(frames) / format.sampleRate
    }

    func setPaused(_ value: Bool) {
        gate.lock()
        paused = value
        gate.unlock()
    }

    func read() throws -> AVAudioPCMBuffer? {
        gate.lock()
        defer { gate.unlock() }
        while buffers.isEmpty && !closed { gate.wait() }
        if let failure { throw failure }
        return buffers.isEmpty ? nil : buffers.removeFirst()
    }

    func finish(error: Error? = nil) {
        gate.lock()
        if !closed { failure = error }
        closed = true
        gate.signal()
        gate.unlock()
    }

    func receive(_ buffer: AVAudioPCMBuffer, _ time: AVAudioTime) {
        guard buffer.frameLength > 0 else { return }
        guard let copy = AVAudioPCMBuffer(pcmFormat: buffer.format, frameCapacity: buffer.frameLength),
              let source = buffer.floatChannelData, let destination = copy.floatChannelData,
              format == buffer.format else {
            finish(error: RecordingError.microphoneChanged)
            return
        }
        copy.frameLength = buffer.frameLength
        let count = buffer.format.isInterleaved ? 1 : Int(buffer.format.channelCount)
        for channel in 0..<count {
            destination[channel].update(from: source[channel], count: Int(buffer.frameLength) * buffer.stride)
        }
        gate.lock()
        defer { gate.unlock() }
        guard !closed, !paused else { return }
        if buffers.count >= 256 {
            failure = RecordingError.microphoneBacklog
            closed = true
        } else {
            frames += Int64(copy.frameLength)
            buffers.append(copy)
        }
        gate.signal()
    }
}

@MainActor
final class Microphone {
    private var engine: AVAudioEngine?

    func start() throws -> LiveInput {
        let session = AVAudioSession.sharedInstance()
        try session.setCategory(.record, mode: .measurement, options: [.allowBluetooth])
        try session.setActive(true)
        do {
            if UserDefaults.standard.bool(forKey: "preferBuiltInMic") {
                guard let port = session.availableInputs?.first(where: { $0.portType == .builtInMic })
                else { throw RecordingError.microphoneMissing }
                try session.setPreferredInput(port)
            } else if session.preferredInput != nil {
                try session.setPreferredInput(nil)
            }
            let engine = AVAudioEngine()
            let node = engine.inputNode
            let format = node.outputFormat(forBus: 0)
            guard format.sampleRate > 0, format.channelCount > 0 else {
                throw RecordingError.microphoneMissing
            }
            let input = LiveInput(format: format)
            node.installTap(onBus: 0, bufferSize: 4096, format: format,
                            block: input.receive)
            self.engine = engine
            engine.prepare()
            try engine.start()
            return input
        } catch {
            stop()
            try? session.setActive(false, options: .notifyOthersOnDeactivation)
            throw error
        }
    }

    func pause() { engine?.pause() }

    func resume() throws { try engine?.start() }

    func owns(_ candidate: AVAudioEngine) -> Bool { engine === candidate }

    func stop() {
        guard let engine else { return }
        engine.stop()
        engine.inputNode.removeTap(onBus: 0)
        self.engine = nil
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }
}
#endif
