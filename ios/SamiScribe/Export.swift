import SwiftUI

enum TranscriptFormat: String, CaseIterable {
    case txt, srt, vtt, json

    private struct JSONSegment: Encodable {
        let start: Double
        let end: Double
        let text: String
        let speaker: Int?
        let partial: Bool
    }

    private func cueTime(_ milliseconds: Int) -> String {
        let s = milliseconds / 1000
        return String(format: "%02d:%02d:%02d", s / 3600, s / 60 % 60, s % 60)
            + (self == .srt ? "," : ".")
            + String(format: "%03d", milliseconds % 1000)
    }

    func data(_ segments: [Segment], language: AppLanguage, timestamps: Bool, speakers: Bool) throws -> Data {
        if self == .json {
            let encoder = JSONEncoder()
            encoder.outputFormatting = [.prettyPrinted, .sortedKeys, .withoutEscapingSlashes]
            return try encoder.encode(segments.map { segment in
                JSONSegment(start: (segment.start * 1000).rounded() / 1000,
                            end: (segment.end * 1000).rounded() / 1000,
                            text: segment.text,
                            speaker: speakers && segment.speaker > 0 ? segment.speaker : nil,
                            partial: segment.partial)
            })
        }
        let text = segments.enumerated().map { index, segment in
            let speaker = speakers && segment.speaker > 0 ? language.speaker(segment.speaker) : nil
            if self == .txt {
                let time = timestamps ? "[\(clockText(segment.start)) – \(clockText(segment.end))]" : nil
                return [time, speaker, segment.text].compactMap { $0 }.joined(separator: "  ")
            }
            // Subtitle files always carry cue times, even when hidden on screen.
            let start = max(0, Int((segment.start * 1000).rounded()))
            let end = max(start + 80, Int((segment.end * 1000).rounded()))
            var cue = ((speaker.map { $0 + ": " } ?? "") + segment.text)
                .split(whereSeparator: \.isNewline).joined(separator: " ")
                .trimmingCharacters(in: .whitespaces)
            if self == .vtt {
                cue = cue.replacingOccurrences(of: "&", with: "&amp;")
                    .replacingOccurrences(of: "<", with: "&lt;")
                    .replacingOccurrences(of: ">", with: "&gt;")
            }
            let number = self == .srt ? "\(index + 1)\n" : ""
            return "\(number)\(cueTime(start)) --> \(cueTime(end))\n\(cue)\n"
        }.joined(separator: "\n")
        return Data(((self == .vtt ? "WEBVTT\n\n" : "") + text).utf8)
    }
}

/// The native Files picker keeps the exact subtitle extension even on a
/// device without an installed app declaring a UTI for SRT or WebVTT.
struct TranscriptExport: Identifiable {
    let id = UUID()
    private let files: SessionFiles
    let url: URL

    init(_ data: Data, name: String, format: TranscriptFormat) throws {
        files = try SessionFiles()
        url = files.file(name + "." + format.rawValue)
        try data.write(to: url, options: [.atomic, .completeFileProtection])
    }
}

struct SaveTranscript: UIViewControllerRepresentable {
    let export: TranscriptExport

    func makeUIViewController(context: Context) -> UIDocumentPickerViewController {
        UIDocumentPickerViewController(forExporting: [export.url], asCopy: true)
    }

    func updateUIViewController(_ controller: UIDocumentPickerViewController, context: Context) {}
}
