import ApplicationServices
import AVFoundation
import SwiftUI

enum VoiceWindow {
    static let preference = "voice.includeWindow"

    // Read only the selection and title of the last other foreground window.
    // Do not traverse surrounding controls or retrieve the entire field value.
    static func capture(pid: pid_t) -> [String] {
        guard AXIsProcessTrusted(), !Task.isCancelled else { return [] }
        let app = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(app, 0.15)
        func read(_ el: AXUIElement, _ attr: String) -> CFTypeRef? {
            guard !Task.isCancelled else { return nil }
            var value: CFTypeRef?
            guard AXUIElementCopyAttributeValue(el, attr as CFString, &value) == .success else { return nil }
            return value
        }
        func element(_ name: String) -> AXUIElement? {
            guard let result = read(app, name), CFGetTypeID(result) == AXUIElementGetTypeID() else { return nil }
            let el = result as! AXUIElement
            AXUIElementSetMessagingTimeout(el, 0.15)
            return el
        }
        guard let field = element(kAXFocusedUIElementAttribute),
              let role = read(field, kAXRoleAttribute) as? String,
              !VoiceInputSupport.sensitive(role) else { return [] }
        // A failed subrole lookup must not turn a secure field into a readable one.
        var subrole: CFTypeRef?
        let status = AXUIElementCopyAttributeValue(field, kAXSubroleAttribute as CFString, &subrole)
        guard status == .success || status == .attributeUnsupported || status == .noValue,
              !VoiceInputSupport.sensitive(subrole as? String ?? "") else { return [] }
        for attr in [kAXTitleAttribute, kAXDescriptionAttribute, kAXIdentifierAttribute, "AXPlaceholderValue"] {
            if let label = read(field, attr) as? String, VoiceInputSupport.sensitive(label) { return [] }
        }
        if read(field, "AXProtectedContent") as? Bool == true { return [] }
        var pieces = [String]()
        if let window = element(kAXFocusedWindowAttribute), let title = read(window, kAXTitleAttribute) as? String {
            guard !VoiceInputSupport.sensitive(title) else { return [] }
            pieces.append(String(title.prefix(120)))
        }
        if let selected = read(field, kAXSelectedTextAttribute) as? String,
           !VoiceInputSupport.sensitive(String(selected.prefix(1600))) {
            pieces.append(String(selected.prefix(280)))
        }
        return [pieces.joined(separator: " ")]
    }
}

struct VoiceInputButton: View {
    @EnvironmentObject private var store: EndpointStore
    @Environment(\.openSettings) private var openSettings
    @AppStorage("settings.selectedTab") private var tab = SettingsTab.models
    @AppStorage(VoiceWindow.preference) private var includeWindow = false
    @AppStorage("voice.disclosureAccepted") private var accepted = false
    @State private var confirming = false
    @State private var failure: String?
    @State private var recorder: AVAudioRecorder?
    @State private var operation: Task<Void, Never>?
    @State private var capture: Task<[String], Never>?
    @State private var lastApp: NSRunningApplication?
    @State private var source: [String] = []

    private var profile: ModelProfileDTO? {
        VoiceInputSupport.profile(in: store.modelProfiles, selectedID: store.selectedModelProfileID)
    }
    private var identity: [String] {
        [store.selectedEndpointID, store.selectedSessionID, profile?.id ?? "", profile?.baseUrl ?? ""]
    }

    var body: some View {
        HStack(spacing: 5) {
            if operation != nil {
                Button(action: cancel) { Image(systemName: "xmark.circle").frame(width: 24, height: 28) }
                    .help("取消语音输入").accessibilityLabel("取消语音输入")
                if recorder != nil {
                    Button(action: finish) {
                        Label("停止录音", systemImage: "stop.circle.fill").foregroundStyle(.red)
                    }.help("停止录音并识别")
                } else {
                    ProgressView().controlSize(.small).frame(width: 28).accessibilityLabel("正在准备或识别语音")
                }
            } else {
                Button {
                    if profile == nil { tab = .models; openSettings() }
                    else if accepted { start() }
                    else { confirming = true }
                } label: {
                    Image(systemName: "mic.fill").font(.system(size: 16)).frame(width: 28, height: 30).contentShape(Circle())
                }
                .help(profile.map { "语音输入 · 通过当前控制端使用「\($0.name)」转写，最长 3 分钟" } ?? "语音输入需要在模型设置中配置千问和 API 密钥")
                .accessibilityLabel("语音输入")
            }
        }
        .buttonStyle(.plain)
        .onReceive(NSWorkspace.shared.notificationCenter.publisher(for: NSWorkspace.didActivateApplicationNotification)) { note in
            guard includeWindow, let app = note.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication,
                  app.activationPolicy == .regular, app.processIdentifier != ProcessInfo.processInfo.processIdentifier else { return }
            lastApp = app
        }
        .onChange(of: identity) { cancel() }
        .onChange(of: includeWindow) { if !includeWindow { lastApp = nil; cancel() } }
        .onDisappear { cancel() }
        .alert("使用千问语音输入？", isPresented: $confirming) {
            Button("取消", role: .cancel) {}
            Button("开始录音") { accepted = true; start() }
        } message: {
            Text("停止录音后，音频、界面词、工作区名称、会话标题和部分草稿将经当前控制端发送给千问。转写结果只加入草稿。窗口文字需在通用设置中另行开启。")
        }
        .alert("语音输入失败", isPresented: Binding(get: { failure != nil }, set: { if !$0 { failure = nil } })) {
            Button("好") { failure = nil }
        } message: { Text(failure ?? "") }
    }

    private func start() {
        guard operation == nil, profile != nil else { return }
        source = identity
        operation = Task { @MainActor in
            let allowed = await AVCaptureDevice.requestAccess(for: .audio)
            guard !Task.isCancelled else { return }
            guard allowed else {
                cancel()
                failure = "请在系统设置的「隐私与安全性 → 麦克风」中允许 HarnessGroup 访问。"
                return
            }
            let url = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString + ".wav")
            do {
                let audio = try AVAudioRecorder(url: url, settings: [
                    AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: 16000, AVNumberOfChannelsKey: 1,
                    AVLinearPCMBitDepthKey: 16, AVLinearPCMIsBigEndianKey: false, AVLinearPCMIsFloatKey: false
                ])
                recorder = audio
                guard audio.record(forDuration: 180) else { throw CocoaError(.fileWriteUnknown) }
                if includeWindow, let app = lastApp, !app.isTerminated {
                    let pid = app.processIdentifier
                    capture = Task.detached { VoiceWindow.capture(pid: pid) }
                }
                try await Task.sleep(for: .seconds(180))
                finish()
            } catch {
                if !Task.isCancelled {
                    cancel()
                    try? FileManager.default.removeItem(at: url)
                    failure = "无法开始录音，请检查麦克风。"
                }
            }
        }
    }

    private func finish() {
        guard let audio = recorder, let client = store.activeClient, let profile, identity == source else { cancel(); return }
        operation?.cancel()
        audio.stop()
        recorder = nil
        defer { try? FileManager.default.removeItem(at: audio.url) }
        guard let data = try? Data(contentsOf: audio.url), !VoiceInputSupport.isSilent(data) else {
            cancel()
            failure = "没有录到声音，请检查麦克风后重试。"
            return
        }
        operation = Task { @MainActor in
            defer { if !Task.isCancelled { operation = nil; capture = nil } }
            let window = await capture?.value ?? []
            guard !Task.isCancelled, identity == source, client === store.activeClient else { return }
            let hints = VoiceInputSupport.hints(workspace: store.currentProject?.name ?? "",
                title: store.activeSessionDetail?.summary?.title ?? "", draft: store.composerText,
                window: includeWindow && AXIsProcessTrusted() ? window : [])
            do {
                let text = try await client.transcribe(profileID: profile.id, audio: data, context: hints)
                guard !Task.isCancelled, identity == source, client === store.activeClient else { return }
                store.composerText += (store.composerText.isEmpty ? "" : " ") + text
            } catch {
                if !Task.isCancelled { failure = "未能转写，请检查千问密钥、语音模型权限和控制端连接后重试。" }
            }
        }
    }

    private func cancel() {
        operation?.cancel()
        operation = nil
        capture?.cancel()
        capture = nil
        if let audio = recorder {
            audio.stop()
            try? FileManager.default.removeItem(at: audio.url)
            recorder = nil
        }
    }
}
