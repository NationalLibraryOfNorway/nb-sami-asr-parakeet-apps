import AVFoundation
import SwiftUI
import UniformTypeIdentifiers

@main
struct SamiScribeApp: App {
    var body: some Scene {
        WindowGroup {
            Studio()
                .tint(Palette.teal)
                .preferredColorScheme(.light)
        }
    }
}

private enum Palette {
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
    @State private var confirmingClear = false
    @State private var replacing = false
    @State private var pendingURL: URL?

    private var sourceName: String { recorder.sourceName(in: language) }

    private var workspace: some View {
        ScrollViewReader { reader in
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    sourceCard
                    controls
                    transcriptHeader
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
        }
    }

    var body: some View {
        VStack(spacing: 0) {
            header
                .padding(.horizontal, 20)
                .padding(.top, 12)
                .padding(.bottom, 8)
                .frame(maxWidth: 680)
            workspace
        }
        .background(Palette.paper)
        .foregroundStyle(Palette.ink)
        .safeAreaInset(edge: .bottom) {
            if recorder.busy {
                stopBar
            }
        }
        .fileImporter(isPresented: $importing, allowedContentTypes: [.audio]) { result in
            do { begin(try result.get()) }
            catch { recorder.failure = error as? RecordingError ?? .fileAccess }
        }
        .sheet(isPresented: $showingInfo) { Information(language: language) }
        .alert(language["replaceTitle"], isPresented: $replacing) {
            Button(language["replace"], role: .destructive) { begin(pendingURL, confirmed: true) }
            Button(language["cancel"], role: .cancel) { pendingURL = nil }
        } message: { Text(language["keepFirst"]) }
        .alert(language["clearTitle"], isPresented: $confirmingClear) {
            Button(language["clear"], role: .destructive) { recorder.clear() }
            Button(language["cancel"], role: .cancel) {}
        }
        .alert(language["permissionTitle"], isPresented: $recorder.permissionDenied) {
            Button(language["settings"]) {
                if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
            }
            Button(language["cancel"], role: .cancel) {}
        } message: { Text(language["permissionHelp"]) }
        .alert(language["interrupted"], isPresented: Binding(
            get: { recorder.failure != nil },
            set: { if !$0 { recorder.failure = nil } }
        )) {
            Button(language["ok"]) {}
        } message: { Text(recorder.failure.map { language[$0.rawValue] } ?? "") }
        .onChange(of: scenePhase) {
            if scenePhase == .background { recorder.endRecordingIfNeeded() }
        }
        .onReceive(NotificationCenter.default.publisher(for: AVAudioSession.interruptionNotification)
            .receive(on: DispatchQueue.main)) { info in
            if (info.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt) == AVAudioSession.InterruptionType.began.rawValue {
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
                if args.contains("-testLive") {
                    do { try recorder.replay(audio) }
                    catch { recorder.failure = error as? RecordingError ?? .fileAccess }
                } else {
                    recorder.open(audio)
                }
            }
        }
        #endif
        .environment(\.locale, Locale(identifier: language.rawValue))
    }

    private func begin(_ url: URL?, confirmed: Bool = false) {
        if !confirmed && !recorder.segments.isEmpty {
            pendingURL = url
            replacing = true
            return
        }
        pendingURL = nil
        if let url { recorder.open(url) }
        else { Task { await recorder.record() } }
    }

    private var header: some View {
        HStack(spacing: 8) {
            Image("BrandMark")
                .resizable()
                .frame(width: 40, height: 40)
                .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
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
            Button { showingInfo = true } label: {
                Image(systemName: "info.circle").font(.title3).frame(width: 44, height: 44)
            }.accessibilityLabel(language["about"])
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
                Waveform(samples: recorder.history, listening: false)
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
        Button { begin(nil) } label: {
            Label(language["record"], systemImage: "mic.fill")
                .fixedSize(horizontal: true, vertical: false)
                .frame(maxWidth: .infinity, minHeight: 50)
                .background(Palette.coral, in: RoundedRectangle(cornerRadius: 14))
        }
        .foregroundStyle(Palette.ink)
        .font(.headline)

        Button { importing = true } label: {
            Label(language["import"], systemImage: "folder")
                .fixedSize(horizontal: true, vertical: false)
                .frame(maxWidth: .infinity, minHeight: 50)
                .background(.white.opacity(0.13), in: RoundedRectangle(cornerRadius: 14))
        }
        .font(.headline)
    }

    @ViewBuilder private var activeSource: some View {
        if recorder.recordingSince != nil {
            Waveform(samples: recorder.history, listening: true)
            Text(recorder.phase == .opening ? language["recordingLoading"] : language["listening"])
                .font(.subheadline)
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
        HStack(spacing: 12) {
            if let start = recorder.recordingSince {
                Circle().fill(Palette.coral).frame(width: 11, height: 11)
                Text(start, style: .timer).monospacedDigit().font(.headline)
            } else {
                Text(status).font(.headline)
                Spacer()
            }
            if recorder.phase == .stopping || recorder.phase == .requesting {
                ProgressView()
            } else {
                Button(action: recorder.stop) {
                    Label(recorder.recordingSince == nil ? language["cancel"] : language["stop"], systemImage: "stop.fill")
                        .padding(.horizontal, 18)
                        .padding(.vertical, 12)
                        .background(Palette.coral, in: Capsule())
                        .font(.headline)
                        .foregroundStyle(Palette.ink)
                }
            }
        }
        .padding(.horizontal, 20).padding(.vertical, 10)
        .frame(maxWidth: .infinity)
        .background(.regularMaterial)
        .overlay(alignment: .top) { Divider() }
    }

    private var status: String {
        switch recorder.phase {
        case .ready: return language["ready"]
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
        VStack(spacing: 13) {
            Toggle(isOn: $recorder.timestamps) {
                Label(language["timestamps"], systemImage: "clock")
            }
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
        }
        .padding(16)
        .background(.white, in: RoundedRectangle(cornerRadius: 18))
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
                        UIPasteboard.general.setItems([[UTType.utf8PlainText.identifier: recorder.transcript(in: language)]],
                                                      options: [.localOnly: true])
                        copied = true
                        Task {
                            try? await Task.sleep(for: .seconds(2))
                            copied = false
                        }
                    } label: {
                        Image(systemName: copied ? "checkmark" : "doc.on.doc").frame(width: 40, height: 44)
                    }
                    .accessibilityLabel(copied ? language["copied"] : language["copy"])
                    ShareLink(item: recorder.transcript(in: language)) {
                        Image(systemName: "square.and.arrow.up").frame(width: 40, height: 44)
                    }
                    .accessibilityLabel(language["share"])
                    if !recorder.busy {
                        Button { confirmingClear = true } label: {
                            Image(systemName: "trash").frame(width: 40, height: 44)
                        }.accessibilityLabel(language["clearTranscript"])
                    }
                }
            }
            if !recorder.busy && !sourceName.isEmpty {
                Text(verbatim: "\(status) · \(clockText(recorder.elapsed)) · \(sourceName)")
                    .lineLimit(1).truncationMode(.middle)
                    .font(.subheadline).foregroundStyle(Palette.ink.opacity(0.72))
            }
        }
    }

    private var emptyTranscript: some View {
        VStack(spacing: 14) {
            Image(systemName: "text.quote").font(.title).foregroundStyle(Palette.teal)
            if recorder.busy {
                Text(language["waiting"])
            } else if recorder.phase == .done {
                Text(language["noSpeech"])
            } else {
                Text(language["empty"])
            }
        }
        .multilineTextAlignment(.center)
        .foregroundStyle(Palette.ink.opacity(0.72))
        .padding(24)
        .frame(maxWidth: .infinity)
    }

    private var transcript: some View {
        LazyVStack(alignment: .leading, spacing: 16) {
            ForEach(Array(recorder.segments.enumerated()), id: \.offset) { _, segment in
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 12) {
                        if recorder.speakers && segment.speaker > 0 {
                            Text(language.speaker(segment.speaker)).foregroundStyle(Palette.teal)
                        }
                        if recorder.timestamps {
                            Text("\(clockText(segment.start)) – \(clockText(segment.end))")
                                .monospacedDigit().foregroundStyle(Palette.ink.opacity(0.72))
                        }
                        if segment.partial { Text(language["live"]).foregroundStyle(Palette.teal) }
                    }.font(.caption.weight(.semibold))
                    Text(verbatim: segment.text)
                        .lineSpacing(4)
                        .opacity(segment.partial ? 0.65 : 1)
                        .textSelection(.enabled)
                }
            }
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
                    Text(language["localHelp"])
                    Text(language["liveHelp"])
                }
                Section(language["models"]) {
                    Text(language["parakeet"])
                    Text(language["nemotron"])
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
