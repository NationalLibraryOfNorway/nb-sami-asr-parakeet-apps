import AVFoundation
import SwiftUI
import UniformTypeIdentifiers

@main
struct SamiScribeApp: App {
    init() { SessionFiles.removeStaleFiles() }

    var body: some Scene {
        WindowGroup {
            Studio()
                .tint(Palette.teal)
                .preferredColorScheme(.light)
        }
    }
}

enum Palette {
    static let paper = Color(red: 0.965, green: 0.970, blue: 0.955)
    static let ink = Color(red: 0.065, green: 0.165, blue: 0.18)
    static let teal = Color(red: 0.025, green: 0.395, blue: 0.375)
    static let mint = Color(red: 0.64, green: 0.89, blue: 0.8)
    static let coral = Color(red: 1.0, green: 0.49, blue: 0.40)
}

private struct Studio: View {
    @Environment(\.scenePhase) private var scenePhase
    @AppStorage(AppLanguage.preferenceKey) private var language: AppLanguage = .english
    @State private var recorder = Recorder()
    @State private var importing = false
    @State private var showingInfo = false
    @State private var copied = false
    @AppStorage("defaultTimestamps") private var defaultTimestamps = true
    @AppStorage("defaultSpeakers") private var defaultSpeakers = false
    @AppStorage("showConfidence") private var showConfidence = false
    @AppStorage("confidencePercentages") private var percentages = false
    @AppStorage("exportFormat") private var format: TranscriptFormat = .txt
    @AppStorage("playbackSpeed") private var speed = 1.0
    @AppStorage("followPlayback") private var follow = true
    @State private var recent = RecentFiles()
    @State private var showingSettings = false
    @State private var searching = false
    @State private var search = TranscriptSearch()
    @State private var export: SessionExport?
    @State private var confirming = false
    @State private var recordOptions = false
    @State private var pending: Transition?

    private var preview: Bool {
        !recorder.busy && recorder.hasSelectedFile && recorder.segments.isEmpty
    }

    private var sourceName: String { recorder.sourceName(in: language) }

    private var workspace: some View {
        ScrollViewReader { reader in
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    if !searching {
                        sourceCard
                        controls
                        if recorder.phase == .ready {
                            HStack(alignment: .firstTextBaseline, spacing: 8) {
                                Image(systemName: "info.circle")
                                    .foregroundStyle(Palette.teal)
                                    .accessibilityHidden(true)
                                Text(language["experimental"])
                                    .fixedSize(horizontal: false, vertical: true)
                            }
                            .font(.footnote)
                        }
                        transcriptHeader
                    }
                    if recorder.segments.isEmpty {
                        emptyTranscript
                    } else {
                        transcript
                    }
                    Color.clear.frame(height: 1).id("end")
                }
                .padding(.horizontal, 20)
                .padding(.vertical, 12)
                .frame(maxWidth: 680)
                .frame(maxWidth: .infinity)
            }
            .onChange(of: recorder.segments.last) {
                if recorder.phase == .live { reader.scrollTo("end", anchor: .bottom) }
            }
            .onChange(of: recorder.playback?.activeIndex) {
                if follow && !searching, let index = recorder.playback?.activeIndex {
                    withAnimation(.easeOut(duration: 0.18)) { reader.scrollTo(index) }
                }
            }
            .scrollDismissesKeyboard(.interactively)
            .onChange(of: search.selected) { old, new in
                if let hit = new ?? old, recorder.segments.indices.contains(hit.index) {
                    reader.scrollTo(hit.index, anchor: .top)
                }
            }
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            header
                .padding(.horizontal, 20)
                .padding(.top, 12)
                .padding(.bottom, 8)
                .frame(maxWidth: 680)
            if searching {
                FindBar(language: language, segments: recorder.segments, search: $search, close: closeSearch)
                    .padding(.horizontal, 20).padding(.bottom, 8)
            }
            workspace
        }
        .background(Palette.paper)
        .foregroundStyle(Palette.ink)
        .safeAreaInset(edge: .bottom) {
            if recorder.busy {
                stopBar
            } else if !preview, let player = recorder.playback {
                PlaybackBar(recorder: recorder, player: player, language: language)
                    .padding(.horizontal, 20).padding(.vertical, 10)
                    .frame(maxWidth: 680)
                    .background(.regularMaterial)
                    .overlay(alignment: .top) { Divider() }
            }
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.audio]) { result in
            do { request(.select(try result.get())) }
            catch { recorder.failure = .fileAccess }
        }
        .sheet(item: $export) { item in
            SaveTranscript(export: item) {
                if item.hasTranscript { recorder.transcriptSaved = true }
                if item.hasAudio { recorder.recordingSaved = true }
                if let action = item.followUp { perform(action) }
            }
        }
        .sheet(isPresented: $showingInfo) { Information(language: language) }
        .sheet(isPresented: $showingSettings) { Preferences(recent: recent) }
        .onChange(of: defaultTimestamps) { recorder.timestamps = defaultTimestamps }
        .onChange(of: defaultSpeakers) { recorder.speakers = defaultSpeakers }
        .onChange(of: speed) { recorder.playback?.setSpeed(speed) }
        .confirmationDialog(language["continueQuestion"], isPresented: $recordOptions, titleVisibility: .visible) {
            Button(language["continueRecording"]) {
                Task { await recorder.record(continuing: true) }
            }
            Button(language["newRecording"]) { request(.record) }
            Button(language["cancel"], role: .cancel) {}
        } message: {
            if recorder.speakers { Text(language["speakerReset"]) }
        }
        .alert(language["unsaved"], isPresented: $confirming) {
            Button(saveLabel) { proceed(saving: true) }
            Button(language["discard"], role: .destructive) { proceed(saving: false) }
            Button(language["cancel"], role: .cancel) { pending = nil }
        } message: { Text(language["keepFirst"]) }
        .alert(language["permissionTitle"], isPresented: $recorder.permissionDenied) {
            Button(language["settings"]) {
                if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
            }
            Button(language["cancel"], role: .cancel) {}
        } message: { Text(language["permissionHelp"]) }
        .alert("Sámi Scribe", isPresented: Binding(
            get: { recorder.failure != nil },
            set: { if !$0 { recorder.failure = nil } }
        )) {
            Button(language["ok"]) {}
        } message: { Text(recorder.failure.map { language[$0.rawValue] } ?? "") }
        .onChange(of: scenePhase) {
            if scenePhase == .background {
                recorder.playback?.pause()
                recorder.endRecordingIfNeeded()
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: UIApplication.willTerminateNotification)) { _ in
            SessionFiles.removeStaleFiles()
        }
        .onReceive(NotificationCenter.default.publisher(for: AVAudioSession.routeChangeNotification)
            .receive(on: DispatchQueue.main)) { info in
            if (info.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt) == AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue {
                recorder.playback?.pause()
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: AVAudioSession.interruptionNotification)
            .receive(on: DispatchQueue.main)) { info in
            if (info.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt) == AVAudioSession.InterruptionType.began.rawValue {
                recorder.playback?.pause()
                recorder.endRecordingIfNeeded()
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: .AVAudioEngineConfigurationChange)
            .receive(on: DispatchQueue.main)) { info in
            recorder.engineConfigurationDidChange(info.object as? AVAudioEngine)
        }
        #if DEBUG && targetEnvironment(simulator)
        .task {
            // Simulator smoke test uses a fixture in the app container, never the microphone.
            let args = ProcessInfo.processInfo.arguments
            if args.contains("-testAudio"), recorder.phase == .ready {
                recorder.speakers = args.contains("-speakers")
                recorder.timestamps = !args.contains("-plain")
                let audio = URL.documentsDirectory.appending(path: "test.wav")
                await recorder.runFixture(audio, arguments: args)
            }
        }
        #endif
        .environment(\.locale, Locale(identifier: language.rawValue))
    }

    private var needsText: Bool { !recorder.segments.isEmpty && !recorder.transcriptSaved }
    private var needsAudio: Bool {
        pending != .transcribeAgain && recorder.hasRecording && !recorder.recordingSaved
    }

    private var saveLabel: String {
        if needsAudio && needsText { return language["saveBoth"] }
        return language[needsAudio ? "saveAudio" : "saveText"]
    }

    private func request(_ action: Transition) {
        guard !recorder.busy else { return }
        recorder.playback?.pause()
        pending = action
        if needsText || needsAudio { confirming = true }
        else { proceed(saving: false) }
    }

    // Only advance after Files confirms the copy. A cancelled save, a swipe
    // to dismiss or a failed export all leave the session intact.
    private func proceed(saving: Bool) {
        guard let action = pending else { return }
        defer { pending = nil }
        if saving {
            if needsText { save(format, includeRecording: needsAudio, then: action) }
            else { saveRecording(then: action) }
        } else {
            perform(action)
        }
    }

    private func perform(_ action: Transition) {
        closeSearch()
        switch action {
        case .clear:
            recorder.clear()
            recorder.timestamps = defaultTimestamps
            recorder.speakers = defaultSpeakers
        case .select(let url):
            if recorder.select(url) { recent.remember(url) }
        case .record:
            Task { await recorder.record() }
        case .transcribeAgain:
            recorder.transcribe()
        }
    }

    private func closeSearch() {
        searching = false
        search = TranscriptSearch()
    }

    @ViewBuilder private var sessionCommands: some View {
        if !recorder.busy && (recorder.playback != nil || !recorder.segments.isEmpty) {
            Section {
                if !recorder.segments.isEmpty {
                    Button {
                        recorder.playback?.pause()
                        searching = true
                    } label: { Label(language["find"], systemImage: "magnifyingglass") }
                    .accessibilityIdentifier("find")
                    Button { save(format) } label: {
                        Label(language["saveText"] + " · " + format.rawValue.uppercased(), systemImage: "arrow.down.doc")
                    }
                }
                if recorder.hasRecording {
                    Button { saveRecording() } label: { Label(language["saveAudio"], systemImage: "waveform") }
                }
                if let player = recorder.playback {
                    Menu {
                        PlaybackCommands(language: language, recorder: recorder, player: player)
                    } label: { Label(language["playback"], systemImage: "play.circle") }
                    if !preview {
                        Button { request(.transcribeAgain) } label: {
                            Label(language["again"], systemImage: "arrow.clockwise")
                        }.accessibilityIdentifier("transcribeAgain")
                    }
                }
                Button { request(.clear) } label: { Label(language["new"], systemImage: "square.and.pencil") }
            }
        }
    }

    private var more: some View {
        Menu {
            sessionCommands
            if !recorder.busy && recent.enabled && !recent.files.isEmpty {
                Menu {
                    ForEach(recent.files) { file in
                        Button {
                            do { request(.select(try file.resolve())) }
                            catch { recorder.failure = .fileAccess }
                        } label: { Text(verbatim: file.name) }
                    }
                    Divider()
                    Button(language["forget"], action: recent.clear)
                } label: { Label(language["recent"], systemImage: "clock") }
            }
            Section {
                Button { showingSettings = true } label: {
                    Label(language["settings"], systemImage: "gearshape")
                }.accessibilityIdentifier("preferences").disabled(recorder.busy)
                Button { showingInfo = true } label: {
                    Label(language["help"], systemImage: "info.circle")
                }
            }
        } label: {
            Image(systemName: "ellipsis.circle").font(.title3).frame(width: 44, height: 44)
        }
        .menuOrder(.fixed)
        .accessibilityLabel(language["more"])
        .accessibilityIdentifier("more")
    }

    private var header: some View {
        HStack(spacing: 8) {
            Image("BrandMark")
                .resizable()
                .frame(width: 40, height: 40)
                .accessibilityHidden(true)
            Text(verbatim: "Sámi Scribe")
                .font(.system(.title, design: .rounded, weight: .bold))
                .accessibilityAddTraits(.isHeader)
                .lineLimit(1)
                .minimumScaleFactor(0.65)
            Spacer(minLength: 0)
            Menu {
                Section(language["language"]) {
                    Picker(language["language"], selection: $language) {
                        ForEach(AppLanguage.allCases, id: \.self) { option in
                            Text(verbatim: option.name).tag(option)
                        }
                    }
                    .pickerStyle(.inline)
                }
            } label: {
                Image(systemName: "globe").font(.title3).frame(width: 44, height: 44)
            }
            .accessibilityLabel(language["language"])
            .accessibilityValue(language.name)
            .accessibilityIdentifier("languageMenu")
            more
        }
    }

    private var sourceCard: some View {
        VStack(spacing: 16) {
            HStack {
                Text(language["northernSami"]).font(.headline)
                Spacer()
                Label(language["onDevice"], systemImage: "lock.fill")
                    .font(.caption.weight(.medium))
                    .foregroundStyle(Palette.mint)
            }
            if recorder.busy {
                activeSource
            } else {
                if preview, let player = recorder.playback {
                    HStack {
                        Image(systemName: "waveform")
                        Text(verbatim: sourceName).lineLimit(1).truncationMode(.middle)
                        Spacer()
                        Button { request(.clear) } label: {
                            Image(systemName: "xmark.circle.fill").frame(width: 40, height: 40)
                        }.accessibilityLabel(language["clearFile"])
                    }
                    PlaybackBar(recorder: recorder, player: player, language: language)
                        .tint(Palette.mint)
                } else if recorder.segments.isEmpty {
                    Waveform(samples: recorder.history, listening: false)
                }
                ViewThatFits(in: .horizontal) {
                    HStack(spacing: 10) { actions }
                    VStack(spacing: 10) { actions }
                }
            }
        }
        .padding(18)
        .foregroundStyle(.white)
        .background(Palette.ink, in: RoundedRectangle(cornerRadius: 24))
    }

    @ViewBuilder private var actions: some View {
        Button {
            if preview {
                recorder.transcribe()
            } else if recorder.hasRecording {
                recorder.playback?.pause()
                recordOptions = true
            } else {
                request(.record)
            }
        } label: {
            Label(language[preview ? "transcribe" : "record"], systemImage: preview ? "text.bubble" : "mic.fill")
                .fixedSize(horizontal: true, vertical: false)
                .padding(.horizontal, 12)
                .frame(maxWidth: .infinity, minHeight: 50)
                .background(Palette.coral, in: RoundedRectangle(cornerRadius: 14))
        }
        .foregroundStyle(Palette.ink)
        .font(.headline)
        .accessibilityIdentifier(preview ? "transcribe" : "record")

        Button {
            recorder.playback?.pause()
            importing = true
        } label: {
            Label(language[preview ? "change" : "import"], systemImage: "folder")
                .fixedSize(horizontal: true, vertical: false)
                .padding(.horizontal, 12)
                .frame(maxWidth: .infinity, minHeight: 50)
                .background(.white.opacity(0.13), in: RoundedRectangle(cornerRadius: 14))
        }
        .font(.headline)
        .accessibilityIdentifier("import")
    }

    @ViewBuilder private var activeSource: some View {
        if recorder.isRecording {
            Waveform(samples: recorder.history, listening: true)
                .opacity(recorder.paused ? 0.45 : 1)
            let listening = recorder.phase == .opening ? "recordingLoading" : "listening"
            Text(language[recorder.paused ? "paused" : listening])
                .font(.subheadline)
                .multilineTextAlignment(.center)
        } else {
            if !sourceName.isEmpty { Text(verbatim: sourceName).lineLimit(1).truncationMode(.middle) }
            if let duration = recorder.duration {
                ProgressView(value: min(recorder.elapsed, duration), total: duration)
                    .tint(Palette.mint)
            } else {
                ProgressView().tint(.white)
            }
        }
    }

    private var stopBar: some View {
        HStack(spacing: 8) {
            if recorder.isRecording {
                Circle().fill(recorder.paused ? Palette.teal : Palette.coral).frame(width: 10, height: 10)
                TimelineView(.periodic(from: .now, by: 0.25)) { _ in
                    Text(verbatim: clockText(recorder.recordingTime))
                        .monospacedDigit()
                        .accessibilityIdentifier("recordingTime")
                }
                Spacer(minLength: 0)
                Button(action: recorder.togglePause) {
                    Label(language[recorder.paused ? "resume" : "pause"],
                          systemImage: recorder.paused ? "play.fill" : "pause.fill")
                        .padding(.horizontal, 12)
                        .frame(minHeight: 44)
                        .background(Palette.mint, in: Capsule())
                        .foregroundStyle(Palette.ink)
                }
                .accessibilityIdentifier("pauseRecording")
            } else {
                Text(status)
                Spacer()
            }
            if recorder.phase == .stopping || recorder.phase == .requesting {
                ProgressView()
            } else {
                Button(action: recorder.stop) {
                    Label(language[recorder.isRecording ? "stop" : "cancel"], systemImage: "stop.fill")
                        .padding(.horizontal, 12)
                        .frame(minHeight: 44)
                        .background(Palette.coral, in: Capsule())
                        .foregroundStyle(Palette.ink)
                }
                .accessibilityIdentifier("stop")
            }
        }
        .font(.headline)
        .lineLimit(1)
        .minimumScaleFactor(0.7)
        .padding(.horizontal, 16).padding(.vertical, 10)
        .frame(maxWidth: .infinity)
        .background(.regularMaterial)
        .overlay(alignment: .top) { Divider() }
    }

    private var status: String {
        switch recorder.phase {
        case .ready, .preview: return language["ready"]
        case .requesting: return language["requesting"]
        case .opening: return language["loading"]
        case .stopping: return language["finishing"]
        case .live: return language["listening"]
        case .file: return "\(language["transcribing"]) · \(clockText(recorder.elapsed))"
        case .done: return language["complete"]
        case .cancelled: return language["stopped"]
        }
    }

    private var controls: some View {
        VStack(spacing: 10) {
            Toggle(isOn: $recorder.timestamps) {
                Label(language["timestamps"], systemImage: "clock")
            }.accessibilityIdentifier("timestamps")
            Divider()
            Toggle(isOn: $recorder.speakers) {
                VStack(alignment: .leading, spacing: 4) {
                    Label(language["speakers"], systemImage: "person.2")
                    if !recorder.segments.isEmpty && !recorder.detectedSpeakers && !recorder.busy {
                        Text(language["nextSession"]).font(.caption).foregroundStyle(Palette.ink.opacity(0.72))
                    }
                }
            }
            .disabled(recorder.busy && !recorder.detectedSpeakers)
            Divider()
            Toggle(isOn: $showConfidence) {
                VStack(alignment: .leading, spacing: 4) {
                    Label(language["confidence"], systemImage: "paintpalette")
                    if showConfidence {
                        HStack(spacing: 4) {
                            Text(language["confidenceLow"])
                            ForEach(TranscriptSearch.colors.indices, id: \.self) { i in
                                Circle().fill(TranscriptSearch.colors[i]).frame(width: 7, height: 7)
                            }
                            Text(language["confidenceHigh"])
                        }
                        .font(.caption)
                        if !percentages {
                            Text(language["confidenceHint"]).font(.caption).foregroundStyle(Palette.ink.opacity(0.72))
                        }
                    }
                }
            }
            .accessibilityIdentifier("confidence")
            .accessibilityLabel(language["confidence"])
            .accessibilityHint(language["confidenceHint"])
        }
        .padding(16)
        .background(.white, in: RoundedRectangle(cornerRadius: 18))
    }

    private func copy(_ text: String) {
        UIPasteboard.general.setItems([[UTType.utf8PlainText.identifier: text]], options: [.localOnly: true])
        copied = true
        Task {
            try? await Task.sleep(for: .seconds(2))
            copied = false
        }
    }

    private var transcriptHeader: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 4) {
                Text(language["transcript"])
                    .font(.title2.bold()).accessibilityAddTraits(.isHeader)
                    .minimumScaleFactor(0.8)
                    .frame(maxWidth: .infinity, alignment: .leading)
                if !recorder.segments.isEmpty {
                    Button {
                        copy(recorder.transcript(in: language))
                    } label: {
                        Image(systemName: copied ? "checkmark" : "doc.on.doc").frame(width: 40, height: 44)
                    }
                    .accessibilityLabel(copied ? language["copied"] : language["copy"])
                    ShareLink(item: recorder.transcript(in: language)) {
                        Image(systemName: "square.and.arrow.up").frame(width: 40, height: 44)
                    }
                    .accessibilityLabel(language["share"])
                }
                if !recorder.busy && !preview && (!recorder.segments.isEmpty || recorder.playback != nil) {
                    if !recorder.segments.isEmpty || recorder.hasRecording {
                        Menu {
                            if !recorder.segments.isEmpty {
                                ForEach(TranscriptFormat.allCases, id: \.self) { format in
                                    Button(language[format.rawValue]) { save(format) }
                                        .accessibilityIdentifier("save-" + format.rawValue)
                                }
                            }
                            if recorder.hasRecording {
                                if !recorder.segments.isEmpty { Divider() }
                                Button(language["saveAudio"]) { saveRecording() }
                                    .accessibilityIdentifier("save-wav")
                            }
                        } label: {
                            Image(systemName: "arrow.down.doc").frame(width: 40, height: 44)
                        }
                        .accessibilityLabel(language["export"])
                        .accessibilityIdentifier("export")
                    }
                    Button { request(.clear) } label: {
                        Image(systemName: "trash").frame(width: 40, height: 44)
                    }.accessibilityLabel(language[recorder.segments.isEmpty ? "clearFile" : "clearTranscript"])
                }
            }
            if !recorder.busy && !preview && !sourceName.isEmpty {
                Text(verbatim: "\(status) · \(clockText(recorder.elapsed)) · \(sourceName)")
                    .lineLimit(1).truncationMode(.middle)
                    .font(.subheadline).foregroundStyle(Palette.ink.opacity(0.72))
            }
        }
    }

    private var emptyTranscript: some View {
        VStack(spacing: 14) {
            if recorder.phase != .ready {
                Image(systemName: "text.quote").font(.title).foregroundStyle(Palette.teal)
            }
            if recorder.busy {
                Text(language[recorder.paused ? "pauseHint" : "waiting"])
            } else if recorder.phase == .preview {
                Text(language["previewHelp"])
            } else if recorder.phase == .done {
                Text(language["noSpeech"])
            } else {
                Text(language["empty"])
            }
        }
        .multilineTextAlignment(.center)
        .foregroundStyle(Palette.ink.opacity(0.72))
        .padding(.horizontal, 24)
        .padding(.vertical, recorder.phase == .ready ? 0 : 24)
        .frame(maxWidth: .infinity)
    }

    private func save(_ format: TranscriptFormat, includeRecording: Bool = false, then action: Transition? = nil) {
        recorder.playback?.pause()
        do {
            let data = try recorder.exportData(format, in: language)
            let base = recorder.hasSelectedFile ? (sourceName as NSString).deletingPathExtension : "SamiScribe"
            let audio = includeRecording ? recorder.playback?.audio : nil
            guard !includeRecording || audio?.isRecording == true else { throw CocoaError(.fileReadNoSuchFile) }
            export = try SessionExport(data, name: base, format: format, recording: audio, followUp: action)
        } catch {
            recorder.failure = .exportError
        }
    }

    private func saveRecording(then action: Transition? = nil) {
        guard let player = recorder.playback, player.audio.isRecording else { return }
        player.pause()
        export = SessionExport(recording: player.audio, followUp: action)
    }

    private var transcript: some View {
        let playable = !recorder.busy && recorder.timestamps && recorder.playback != nil
        let current = recorder.playback?.activeIndex
        return LazyVStack(alignment: .leading, spacing: 4) {
            ForEach(Array(recorder.segments.enumerated()), id: \.offset) { index, segment in
                let scored = showConfidence && segment.confidence != nil
                let content = row(segment, at: index, playable: playable, active: index == current)
                let item = Group {
                    if playable {
                        Button { recorder.play(from: segment.start) } label: { content }
                            .buttonStyle(.plain)
                            .accessibilityHint(language["playSegment"])
                            .accessibilityIdentifier("segment-\(index)")
                    } else if scored {
                        content
                    } else {
                        content.textSelection(.enabled)
                    }
                }
                Group {
                    if scored {
                        item.contextMenu {
                            // Always copy the original words, even with numbers visible.
                            Button { copy(segment.text) } label: {
                                Label(language["copySegment"], systemImage: "doc.on.doc")
                            }
                        } preview: {
                            Text(search.line(segment.text, at: index, confidence: segment.confidence, percentages: true))
                                .lineSpacing(5)
                                .frame(width: 280, alignment: .leading)
                                .fixedSize(horizontal: false, vertical: true)
                                .padding()
                                .background(Palette.paper)
                        }
                    } else {
                        item
                    }
                }
                .id(index)
            }
        }
    }

    private func row(_ segment: Segment, at index: Int, playable: Bool, active: Bool) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            let live = segment.partial && !recorder.paused
            if recorder.timestamps || (recorder.speakers && segment.speaker > 0) || live {
                HStack(spacing: 10) {
                    if playable {
                        Image(systemName: active ? "waveform" : "play.fill")
                            .foregroundStyle(Palette.teal).accessibilityHidden(true)
                    }
                    if recorder.speakers && segment.speaker > 0 {
                        Text(language.speaker(segment.speaker)).foregroundStyle(Palette.teal)
                    }
                    if recorder.timestamps {
                        Text("\(clockText(segment.start)) – \(clockText(segment.end))")
                            .monospacedDigit().foregroundStyle(Palette.ink.opacity(0.72))
                    }
                    if live { Text(language["live"]).foregroundStyle(Palette.teal) }
                }.font(.caption.weight(.semibold))
            }
            Text(search.line(segment.text, at: index, confidence: showConfidence ? segment.confidence : nil,
                             percentages: percentages))
                .lineSpacing(4)
                .opacity(segment.partial && !showConfidence ? 0.65 : 1)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.vertical, 9)
        .padding(.horizontal, 10)
        .background(active ? Palette.mint.opacity(0.44) : Color.clear, in: RoundedRectangle(cornerRadius: 12))
        .contentShape(Rectangle())
        .accessibilityAddTraits(active ? .isSelected : [])
    }
}

private struct PlaybackBar: View {
    let recorder: Recorder
    let player: Playback
    let language: AppLanguage
    @AppStorage("playbackSpeed") private var speed = 1.0

    var body: some View {
        HStack(spacing: 6) {
            Button { recorder.play(from: 0) } label: {
                Image(systemName: "backward.end.fill").frame(width: 40, height: 44)
            }
            .accessibilityIdentifier("playAll")
            .accessibilityLabel(language["playAll"])
            Button {
                if player.playing { player.pause() }
                else { recorder.play() }
            } label: {
                Image(systemName: player.playing ? "pause.fill" : "play.fill")
                    .font(.headline)
                    .foregroundStyle(Palette.ink)
                    .frame(width: 44, height: 44).background(Palette.mint, in: Circle())
            }
            .accessibilityIdentifier("playPause")
            .accessibilityLabel(language[player.playing ? "pause" : "play"])
            VStack(spacing: 0) {
                Slider(value: Binding(get: { player.position }, set: { player.seek($0) }),
                       in: 0...player.duration)
                    .accessibilityLabel(language["position"])
                    .accessibilityValue(clockText(player.position))
                HStack {
                    Text(verbatim: clockText(player.position)).accessibilityIdentifier("playPosition")
                    Spacer()
                    Text(verbatim: clockText(player.duration))
                }
                .font(.caption.monospacedDigit())
            }
            .padding(.leading, 7)
            Menu {
                PlaybackCommands(language: language, recorder: recorder, player: player)
            } label: {
                Text(verbatim: speed.formatted(.number.locale(Locale(identifier: language.rawValue))) + "×")
                    .font(.subheadline.monospacedDigit().weight(.medium))
                    .frame(minWidth: 44, minHeight: 44)
            }
            .menuOrder(.fixed)
            .accessibilityIdentifier("playbackOptions")
            .accessibilityLabel(language["playback"])
        }
    }
}

private struct Waveform: View {
    let samples: [Float]
    let listening: Bool

    var body: some View {
        HStack(spacing: 3) {
            ForEach(samples.indices, id: \.self) { i in
                let t = Double(i)
                let wave = abs(sin(0.19 * t) * sin(1.37 * t)) * 0.63 + abs(sin(0.49 * t)) * 0.24
                Capsule()
                    .fill(i > 29 && !listening ? Palette.coral : Palette.mint)
                    .frame(height: 4 + 56 * (listening ? Double(samples[i]) : wave))
            }
        }
        .frame(height: 60)
        .accessibilityHidden(true)
    }
}

private struct Information: View {
    @Environment(\.dismiss) private var dismiss
    let language: AppLanguage
    var body: some View {
        NavigationStack {
            List {
                Section(language["localTitle"]) {
                    Text(language["experimental"])
                    Text(language["localHelp"])
                    Text(language["liveHelp"])
                    Text(language["continueHelp"] + " " + language["speakerReset"])
                }
                Section(language["playback"]) {
                    Text(language["reviewHelp"])
                    Text(language["confidenceHelp"])
                    Text(language["formats"])
                }
                Section(language["models"]) {
                    Text(language["parakeet"])
                    Text(language["nemotron"])
                }
                Section(language["about"]) {
                    let repo = "https://github.com/NationalLibraryOfNorway/nb-sami-asr-parakeet-apps"
                    if let version = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String {
                        LabeledContent(language["version"], value: version)
                    }
                    Link(language["accuracy"], destination: URL(string: repo + "#transcription-accuracy")!)
                    Link(language["updates"], destination: URL(string: repo + "/releases/latest")!)
                    Link(language["issue"], destination: URL(string: repo + "/issues/new")!)
                }
                Section(language["credits"]) {
                    NavigationLink(language["noticesLink"]) {
                        ScrollView {
                            if let path = Bundle.main.url(forResource: "NOTICE", withExtension: "txt"),
                               let text = try? String(contentsOf: path, encoding: .utf8) {
                                Text(verbatim: text).font(.footnote).textSelection(.enabled).padding()
                            }
                        }.navigationTitle(language["notices"]).navigationBarTitleDisplayMode(.inline)
                    }
                }
            }
            .navigationTitle("Sámi Scribe")
            .toolbar { Button(language["done"]) { dismiss() } }
        }
    }
}
