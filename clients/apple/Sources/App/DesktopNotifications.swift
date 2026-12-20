import ApplicationServices
import SwiftUI
import UserNotifications

@MainActor
final class DesktopNotifications {
    static let preference = "notifications.runResults"
    static var enabled: Bool { UserDefaults.standard.bool(forKey: preference) }

    private let historyKey = "notifications.consumedRuns"
    private var history: RunNoticeHistory
    private var monitors: [RunNotice: Task<Void, Never>] = [:]

    init() {
        let data = UserDefaults.standard.data(forKey: historyKey) ?? Data()
        history = RunNoticeHistory(recent: (try? JSONDecoder().decode([RunNotice].self, from: data)) ?? [])
    }

    func removeEndpoint(_ id: String) {
        for key in monitors.keys.filter({ $0.endpoint == id }) {
            monitors.removeValue(forKey: key)?.cancel()
        }
    }

    // The workbench streams a single run. Only poll queued or detached runs
    // while notifications are enabled, and stop as soon as the stream reports a result.
    func track(_ notice: RunNotice, client: HarnessConnectClient, streaming: @escaping @MainActor () -> Bool) {
        guard Self.enabled, !notice.run.isEmpty, monitors[notice] == nil, !history.recent.contains(notice) else { return }
        monitors[notice] = Task { [weak self] in
            defer { self?.monitors[notice] = nil }
            var delay = 3
            while !Task.isCancelled && Self.enabled {
                try? await Task.sleep(for: .seconds(delay))
                guard !Task.isCancelled, Self.enabled else { return }
                if streaming() { continue }
                do {
                    let record = try await client.getRun(runID: notice.run)
                    guard !Task.isCancelled, record.runId == notice.run, record.sessionId == notice.session else { return }
                    if record.status.isTerminal {
                        self?.finish(notice, status: record.status)
                        return
                    }
                    delay = 5
                } catch ConnectClientError.serverError(_, _, 404) {
                    return
                } catch {
                    delay = min(60, delay * 2)
                }
            }
        }
    }

    func finish(_ notice: RunNotice, status: RunStatusDTO) {
        guard status.isTerminal, !history.recent.contains(notice) else { return }
        monitors.removeValue(forKey: notice)?.cancel()
        let title = history.consume(notice, status: status, enabled: Self.enabled, active: NSApp.isActive)
        UserDefaults.standard.set(try? JSONEncoder().encode(history.recent), forKey: historyKey)
        guard let title, Bundle.main.bundleIdentifier != nil else { return }
        Task {
            let center = UNUserNotificationCenter.current()
            let settings = await center.notificationSettings()
            guard settings.authorizationStatus == .authorized, Self.enabled, !NSApp.isActive else { return }
            let content = UNMutableNotificationContent()
            content.title = title
            content.body = "点击返回对应会话"
            content.userInfo = notice.payload
            content.sound = .default
            try? await center.add(UNNotificationRequest(identifier: UUID().uuidString, content: content, trigger: nil))
        }
    }
}

struct DesktopFeatureSettings: View {
    @AppStorage(DesktopNotifications.preference) private var notifications = false
    @AppStorage(VoiceWindow.preference) private var window = false
    @State private var denied = false
    @State private var requesting = false
    @State private var trusted = AXIsProcessTrusted()

    var body: some View {
        Section("语音与通知") {
            Toggle("在后台通知任务完成或失败", isOn: Binding(get: { notifications }, set: { on in
                if !on { notifications = false; denied = false; return }
                requesting = true
                Task {
                    defer { requesting = false }
                    let granted = (try? await UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound])) == true
                    notifications = granted
                    denied = !granted
                }
            })).disabled(requesting)
            if denied {
                Text("请在系统设置的「通知」中允许 HarnessGroup 发送通知。").foregroundStyle(.orange)
            }
            Toggle("用上一个前台窗口的标题和选中文字辅助语音识别", isOn: $window)
                .onChange(of: window) { _, enabled in
                    if enabled { trusted = AXIsProcessTrustedWithOptions(["AXTrustedCheckOptionPrompt": true] as CFDictionary) }
                }
            Text("仅在录音时读取，随音频经控制端发送给千问。请勿选中私密内容。关闭后仍可使用语音输入。")
                .font(.caption).foregroundStyle(.secondary)
            if window && !trusted {
                Text("未授权辅助功能，将跳过窗口文字。").font(.caption).foregroundStyle(.orange)
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            trusted = AXIsProcessTrusted()
            refreshPermission()
        }
        .onAppear { refreshPermission() }
    }

    private func refreshPermission() {
        guard notifications, !requesting else { return }
        Task {
            let status = await UNUserNotificationCenter.current().notificationSettings()
            denied = notifications && status.authorizationStatus == .denied
        }
    }
}
