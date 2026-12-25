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
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.openSettings) private var openSettings
    @AppStorage("settings.selectedTab") private var tab = SettingsTab.models
    @AppStorage(VoiceWindow.preference) private var includeWindow = false
    @AppStorage("voice.disclosureAccepted") private var accepted = false
    @State private var hovered = false
    @State private var confirming = false
    @State private var failure: String?
    @State private var recorder: AVAudioRecorder?
    @State private var operation: Task<Void, Never>?
    @State private var capture: Task<[String], Never>?
    @State private var lastApp: NSRunningApplication?
    @State private var source: [String] = []
    @State private var voiceSessionID: String = ""
    @State private var recordStartedAt: Date?

    private var profile: ModelProfileDTO? {
        VoiceInputSupport.profile(in: store.modelProfiles, selectedID: store.selectedModelProfileID)
    }
    private var identity: [String] {
        [store.selectedEndpointID, store.selectedSessionID, profile?.id ?? "", profile?.baseUrl ?? ""]
    }

    private var voiceHelp: String {
        if recorder != nil { return "正在录音，点击停止并识别" }
        if operation != nil { return "正在准备或识别语音，点击取消" }
        return profile.map { "语音输入 · 通过当前控制端使用「\($0.name)」转写，最长 3 分钟" }
            ?? "语音输入需要在模型设置中配置千问和 API 密钥"
    }

    @ViewBuilder private var voiceIcon: some View {
        if recorder != nil {
            Image(systemName: "waveform")
                .foregroundStyle(.red)
                .symbolEffect(.pulse, options: .repeating, isActive: !reduceMotion)
        } else if operation != nil {
            Image(systemName: "waveform")
                .foregroundStyle(.blue)
                .symbolEffect(.variableColor.iterative, options: .repeating, isActive: !reduceMotion)
        } else {
            Image(systemName: "waveform")
                .foregroundStyle(.white)
        }
    }

    var body: some View {
        Button {
            if recorder != nil { finish() }
            else if operation != nil { cancel(reason: "user_button") }
            else if profile == nil { tab = .models; openSettings() }
            else if accepted { start() }
            else { confirming = true }
        } label: {
            voiceIcon
                .font(.system(size: 16, weight: .medium))
                .frame(width: 30, height: 30)
                .background(Circle().fill(Color.primary.opacity(hovered ? 0.10 : 0)))
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .onHover { hovered = $0 }
        .help(voiceHelp)
        .accessibilityLabel(recorder != nil ? "停止录音并识别" : operation != nil ? "取消语音输入" : "语音输入")
        .onReceive(NSWorkspace.shared.notificationCenter.publisher(for: NSWorkspace.didActivateApplicationNotification)) { note in
            guard includeWindow, let app = note.userInfo?[NSWorkspace.applicationUserInfoKey] as? NSRunningApplication,
                  app.activationPolicy == .regular, app.processIdentifier != ProcessInfo.processInfo.processIdentifier else { return }
            lastApp = app
        }
        .onChange(of: identity) { cancel(reason: "identity_changed") }
        .onChange(of: includeWindow) { if !includeWindow { lastApp = nil; cancel(reason: "include_window_disabled") } }
        .onDisappear { cancel(reason: "view_disappeared") }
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
        guard operation == nil, let currentProfile = profile else { return }
        let sid = UUID().uuidString
        voiceSessionID = sid
        recordStartedAt = Date()
        source = identity
        let profileHost = URL(string: currentProfile.baseUrl.trimmingCharacters(in: .whitespacesAndNewlines))?.host?.lowercased() ?? ""
        VoiceDiag.log("voice_record_start", fields: [
            "voice_session_id": sid,
            "profile_id": currentProfile.id,
            "profile_name": currentProfile.name,
            "profile_host": profileHost,
            "endpoint_id": store.selectedEndpointID,
            "session_id": store.selectedSessionID,
            "include_window": includeWindow,
        ])
        operation = Task { @MainActor in
            let allowed = await AVCaptureDevice.requestAccess(for: .audio)
            guard !Task.isCancelled else { return }
            guard allowed else {
                VoiceDiag.log("voice_record_permission_denied", fields: [
                    "voice_session_id": sid,
                    "mic_permission_granted": false,
                ])
                cancel(reason: "permission_denied")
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
                recordStartedAt = Date()
                VoiceDiag.log("voice_recorder_started", fields: [
                    "voice_session_id": sid,
                    "sample_rate": 16000,
                    "channels": 1,
                    "bits_per_sample": 16,
                    "max_duration_sec": 180,
                ])
                if includeWindow, let app = lastApp, !app.isTerminated {
                    let pid = app.processIdentifier
                    capture = Task.detached { VoiceWindow.capture(pid: pid) }
                }
                try await Task.sleep(for: .seconds(180))
                finish()
            } catch {
                if !Task.isCancelled {
                    VoiceDiag.log("voice_record_start_failed", fields: [
                        "voice_session_id": sid,
                        "error_description": VoiceDiag.sanitize(error.localizedDescription, maxLength: 300),
                    ])
                    cancel(reason: "start_failed")
                    try? FileManager.default.removeItem(at: url)
                    failure = "无法开始录音，请检查麦克风。"
                }
            }
        }
    }

    private func finish() {
        let sid = voiceSessionID
        let durationMs = recordStartedAt.map { Int64(Date().timeIntervalSince($0) * 1000) } ?? -1
        guard let audio = recorder, let client = store.activeClient, let profile, identity == source else {
            VoiceDiag.log("voice_record_stop", fields: [
                "voice_session_id": sid,
                "duration_ms": durationMs,
                "guard_passed": false,
                "has_recorder": recorder != nil,
                "has_client": store.activeClient != nil,
                "has_profile": profile != nil,
                "identity_matched": identity == source,
                "will_upload": false,
            ])
            cancel(reason: "finish_guard_failed")
            return
        }
        operation?.cancel()
        audio.stop()
        recorder = nil
        defer { try? FileManager.default.removeItem(at: audio.url) }
        let rawData = try? Data(contentsOf: audio.url)
        let audioBytes = rawData?.count ?? 0
        let peak = rawData.map { VoiceInputSupport.wavPeak($0) } ?? -1
        let silent = rawData.map { VoiceInputSupport.isSilent($0) } ?? true
        let willUpload = rawData != nil && !silent
        VoiceDiag.log("voice_record_stop", fields: [
            "voice_session_id": sid,
            "duration_ms": durationMs,
            "guard_passed": true,
            "audio_readable": rawData != nil,
            "audio_bytes": audioBytes,
            "wav_peak": peak,
            "is_silent": silent,
            "will_upload": willUpload,
        ])
        guard let data = rawData, !silent else {
            cancel(reason: rawData == nil ? "audio_unreadable" : "silent_audio")
            failure = "没有录到声音，请检查麦克风后重试。"
            return
        }
        operation = Task { @MainActor in
            defer { if !Task.isCancelled { operation = nil; capture = nil } }
            let window = await capture?.value ?? []
            guard !Task.isCancelled, identity == source, client === store.activeClient else {
                VoiceDiag.log("voice_transcribe_finished", fields: [
                    "voice_session_id": sid,
                    "outcome": "cancelled_before_upload",
                    "task_cancelled": Task.isCancelled,
                    "identity_matched": identity == source,
                    "client_matched": client === store.activeClient,
                ])
                return
            }
            let hints = VoiceInputSupport.hints(workspace: store.currentProject?.name ?? "",
                title: store.activeSessionDetail?.summary?.title ?? "", draft: store.composerText,
                window: includeWindow && AXIsProcessTrusted() ? window : [])
            VoiceDiag.log("voice_transcribe_begin", fields: [
                "voice_session_id": sid,
                "profile_id": profile.id,
                "audio_bytes": data.count,
                "context_count": hints.count,
                "context_lengths": hints.map { $0.count },
                "window_hints_count": window.count,
            ])
            do {
                let text = try await client.transcribe(profileID: profile.id, audio: data, context: hints, voiceSessionID: sid)
                guard !Task.isCancelled, identity == source, client === store.activeClient else {
                    VoiceDiag.log("voice_transcribe_finished", fields: [
                        "voice_session_id": sid,
                        "outcome": "cancelled_after_response",
                        "task_cancelled": Task.isCancelled,
                        "identity_matched": identity == source,
                        "client_matched": client === store.activeClient,
                        "text_len": text.count,
                    ])
                    return
                }
                store.composerText += (store.composerText.isEmpty ? "" : " ") + text
                VoiceDiag.log("voice_transcribe_finished", fields: [
                    "voice_session_id": sid,
                    "outcome": "success",
                    "text_len": text.count,
                ])
            } catch {
                let msg = VoiceInputSupport.userFacingError(error)
                var category = "other_error"
                var httpStatus: Int?
                if let ce = error as? ConnectClientError {
                    switch ce {
                    case let .serverError(_, _, status):
                        category = "http_\(status)"
                        httpStatus = status
                    default:
                        category = "client_error"
                    }
                } else if error is DecodingError {
                    category = "decode_error"
                } else if (error as NSError).domain == NSURLErrorDomain {
                    category = (error as NSError).code == NSURLErrorCancelled ? "cancelled" : "transport_error"
                }
                var fields: [String: Any] = [
                    "voice_session_id": sid,
                    "outcome": Task.isCancelled ? "cancelled_in_catch" : "failed",
                    "failure_category": category,
                    "task_cancelled": Task.isCancelled,
                    "error_description": VoiceDiag.sanitize(error.localizedDescription, maxLength: 300),
                ]
                if let httpStatus { fields["http_status"] = httpStatus }
                if !Task.isCancelled {
                    fields["ui_alert_shown"] = msg
                    failure = msg
                }
                VoiceDiag.log("voice_transcribe_finished", fields: fields)
            }
        }
    }

    private func cancel(reason: String = "unknown") {
        let hadOp = operation != nil
        let hadRec = recorder != nil
        if hadOp || hadRec {
            VoiceDiag.log("voice_record_cancel", fields: [
                "voice_session_id": voiceSessionID,
                "reason": reason,
                "had_operation": hadOp,
                "had_recorder": hadRec,
            ])
        }
        operation?.cancel()
        operation = nil
        capture?.cancel()
        capture = nil
        if let audio = recorder {
            audio.stop()
            try? FileManager.default.removeItem(at: audio.url)
            recorder = nil
        }
        recordStartedAt = nil
    }
}
