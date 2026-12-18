import SwiftUI

/// Store only file-provider bookmarks, and only for files the user opts in to
/// remembering. Microphone audio and the transcript never enter this list.
struct RecentAudio: Codable, Identifiable {
    let name: String
    let bookmark: Data
    var id: Data { bookmark }

    init(_ url: URL) throws {
        name = url.lastPathComponent
        bookmark = try url.bookmarkData(options: .minimalBookmark)
    }

    func resolve() throws -> URL {
        var stale = false
        return try URL(resolvingBookmarkData: bookmark, bookmarkDataIsStale: &stale)
    }
}

@Observable
final class RecentFiles {
    private static let key = "recentAudio"
    var enabled = UserDefaults.standard.bool(forKey: "rememberFiles") {
        didSet {
            UserDefaults.standard.set(enabled, forKey: "rememberFiles")
            if !enabled { clear() }
        }
    }
    private(set) var files = [RecentAudio]()

    init() {
        if enabled, let data = UserDefaults.standard.data(forKey: Self.key),
           let items = try? JSONDecoder().decode([RecentAudio].self, from: data) {
            files = items
        }
    }

    func remember(_ url: URL) {
        guard enabled, let item = try? RecentAudio(url) else { return }
        files.removeAll { $0.id == item.id || (try? $0.resolve()) == url }
        files.insert(item, at: 0)
        files = Array(files.prefix(10))
        UserDefaults.standard.set(try? JSONEncoder().encode(files), forKey: Self.key)
    }

    func clear() {
        files = []
        UserDefaults.standard.removeObject(forKey: Self.key)
    }
}

private struct SpeedPicker: View {
    let language: AppLanguage
    @AppStorage("playbackSpeed") private var speed = 1.0

    var body: some View {
        Picker(language["speed"], selection: $speed) {
            ForEach([0.5, 0.75, 1, 1.25, 1.5, 2], id: \.self) { value in
                Text(verbatim: value.formatted(.number.locale(Locale(identifier: language.rawValue))) + "×").tag(value)
            }
        }
    }
}

struct PlaybackCommands: View {
    let language: AppLanguage
    let recorder: Recorder
    let player: Playback
    @AppStorage("followPlayback") private var follow = true
    @AppStorage("skipInterval") private var interval = 5

    @ViewBuilder private func jump(_ direction: Int) -> some View {
        let start = player.adjacent(direction)
        Button {
            if let start { recorder.play(from: start) }
        } label: {
            Label(language[direction < 0 ? "previousSegment" : "nextSegment"],
                  systemImage: direction < 0 ? "backward.end" : "forward.end")
        }
        .disabled(start == nil)
    }

    @ViewBuilder private func skip(_ direction: Int) -> some View {
        Button {
            player.seek(player.position + Double(interval * direction))
        } label: {
            let text = language[direction < 0 ? "skipBack" : "skipAhead"]
            Label(String(format: text, interval), systemImage: direction < 0 ? "gobackward" : "goforward")
        }
    }

    var body: some View {
        Section {
            Menu {
                SpeedPicker(language: language)
            } label: { Label(language["speed"], systemImage: "speedometer") }
            .menuOrder(.fixed)
            Toggle(language["follow"], isOn: $follow)
        }
        Section {
            if !player.segments.isEmpty {
                jump(-1)
                jump(1)
            }
            skip(-1)
            skip(1)
        }
    }
}

struct Preferences: View {
    @Environment(\.dismiss) private var dismiss
    @AppStorage(AppLanguage.preferenceKey) private var language: AppLanguage = .english
    @AppStorage("exportFormat") private var format: TranscriptFormat = .txt
    @AppStorage("skipInterval") private var interval = 5
    @AppStorage("followPlayback") private var follow = true
    @AppStorage("defaultTimestamps") private var timestamps = true
    @AppStorage("defaultSpeakers") private var speakers = false
    @AppStorage("showConfidence") private var showConfidence = false
    @AppStorage("confidencePercentages") private var percentages = false
    @AppStorage("preferBuiltInMic") private var builtIn = false
    @Bindable var recent: RecentFiles

    var body: some View {
        NavigationStack {
            Form {
                Section(language["general"]) {
                    Picker(language["language"], selection: $language) {
                        ForEach(AppLanguage.allCases, id: \.self) { Text(verbatim: $0.name).tag($0) }
                    }
                    Picker(language["format"], selection: $format) {
                        ForEach(TranscriptFormat.allCases, id: \.self) { Text(language[$0.rawValue]).tag($0) }
                    }
                    Toggle(language["remember"], isOn: $recent.enabled)
                        .accessibilityIdentifier("rememberFiles")
                    if !recent.files.isEmpty {
                        Button(language["forget"], action: recent.clear)
                    }
                }
                Section(language["defaults"]) {
                    Picker(language["microphone"], selection: $builtIn) {
                        Text(language["systemDefault"]).tag(false)
                        Text(language["builtIn"]).tag(true)
                    }
                    Toggle(language["timestamps"], isOn: $timestamps)
                        .accessibilityIdentifier("defaultTimestamps")
                    Toggle(language["speakers"], isOn: $speakers)
                        .accessibilityIdentifier("defaultSpeakers")
                    Toggle(language["confidence"], isOn: $showConfidence)
                        .accessibilityIdentifier("showConfidence")
                    if showConfidence {
                        Toggle(language["confidenceNumbers"], isOn: $percentages)
                            .accessibilityIdentifier("confidencePercentages")
                    }
                }
                Section(language["playback"]) {
                    SpeedPicker(language: language)
                    Toggle(language["follow"], isOn: $follow)
                        .accessibilityIdentifier("followPlayback")
                    Picker(language["skipInterval"], selection: $interval) {
                        ForEach([5, 10, 15, 30], id: \.self) { Text(verbatim: "\($0) s").tag($0) }
                    }
                }
            }
            .navigationTitle(language["settings"])
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { Button(language["done"]) { dismiss() } }
        }
    }
}

struct TranscriptSearch {
    struct Hit: Equatable {
        let index: Int
        let range: Range<String.Index>
    }
    private(set) var matches = [Hit]()
    private(set) var cursor = 0
    var selected: Hit? { matches.isEmpty ? nil : matches[cursor] }

    mutating func find(_ query: String, in segments: [Segment]) {
        matches = []
        cursor = 0
        guard !query.isEmpty else { return }
        for (index, segment) in segments.enumerated() {
            let line = segment.text
            var start = line.startIndex
            while start < line.endIndex,
                  let range = line.range(of: query, options: .caseInsensitive, range: start..<line.endIndex),
                  range.upperBound > start {
                matches.append(Hit(index: index, range: range))
                start = range.upperBound
            }
        }
    }

    mutating func move(_ step: Int) {
        guard !matches.isEmpty else { return }
        cursor = (cursor + matches.count + step) % matches.count
    }

    // Seven light-background colors with the cubic scaling used by whisper.cpp.
    static let colors: [Color] = [0xB42332, 0xB63A14, 0xA84706, 0x945900, 0x806400, 0x58730E, 0x08734B].map { rgb in
        Color(.sRGB, red: Double(rgb >> 16) / 255, green: Double((rgb >> 8) & 255) / 255,
              blue: Double(rgb & 255) / 255, opacity: 1)
    }

    private func percentage(_ score: Double) -> String {
        let rounded = Int((score * 100).rounded())
        if rounded == 100 { return ">99%" }
        if score > 0 && rounded == 0 { return "<1%" }
        return "\(rounded)%"
    }

    // Find against the original text so phrase matches can cross word scores.
    // Append styled copies of the original slices without changing search indices.
    func line(_ text: String, at index: Int, confidence: [Double?]?, percentages: Bool = false) -> AttributedString {
        var source = AttributedString(text)
        if let hit = selected, hit.index == index, let range = Range(hit.range, in: source) {
            source[range].backgroundColor = Color.yellow.opacity(0.65)
            source[range].font = .body.bold()
        }
        guard let confidence else { return source }
        let words = text.split(whereSeparator: \.isWhitespace)
        guard words.count == confidence.count else { return source }

        var result = AttributedString()
        var cursor = source.startIndex
        for (word, score) in zip(words, confidence) {
            guard let score, (0...1).contains(score),
                  let range = Range(word.startIndex..<word.endIndex, in: source) else { continue }
            source[range].foregroundColor = Self.colors[min(6, Int(7 * score * score * score))]
            guard percentages else { continue }
            result.append(AttributedString(source[cursor..<range.upperBound]))
            var percent = AttributedString("\u{202F}" + percentage(score))
            percent.font = .caption2.weight(.medium)
            percent.baselineOffset = 3
            percent.foregroundColor = Palette.ink.opacity(0.72)
            result.append(percent)
            cursor = range.upperBound
        }
        guard percentages else { return source }
        result.append(AttributedString(source[cursor...]))
        return result
    }
}

struct FindBar: View {
    let language: AppLanguage
    let segments: [Segment]
    @Binding var search: TranscriptSearch
    let close: () -> Void
    @State private var query = ""
    @FocusState private var focused: Bool

    var body: some View {
        HStack(spacing: 0) {
            TextField(language["find"], text: $query)
                .textInputAutocapitalization(.never).autocorrectionDisabled()
                .accessibilityIdentifier("query")
                .focused($focused)
                .submitLabel(.search)
                .onSubmit { focused = false }
                .onChange(of: query) { search.find(query, in: segments) }
            if !query.isEmpty {
                Text(search.matches.isEmpty ? "0" : "\(search.cursor + 1)/\(search.matches.count)")
                    .font(.footnote.monospacedDigit())
                    .accessibilityIdentifier("matchCount")
            }
            Button { search.move(-1) } label: {
                Image(systemName: "chevron.up").frame(width: 40, height: 44)
            }.disabled(search.matches.isEmpty).accessibilityLabel(language["findPrevious"])
            Button { search.move(1) } label: {
                Image(systemName: "chevron.down").frame(width: 40, height: 44)
            }.disabled(search.matches.isEmpty).accessibilityLabel(language["findNext"])
            Button(action: close) {
                Image(systemName: "xmark.circle.fill").frame(width: 40, height: 44)
            }.accessibilityLabel(language["done"])
        }
        .padding(.leading, 14)
        .background(.white, in: RoundedRectangle(cornerRadius: 12))
        .onAppear { focused = true }
    }
}
