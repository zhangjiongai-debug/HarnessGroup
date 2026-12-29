import AppKit
import SwiftUI
import UserNotifications

@MainActor
final class HarnessGroupAppDelegate: NSObject, NSApplicationDelegate, UNUserNotificationCenterDelegate {
    weak var store: EndpointStore?
    private var pendingNotice: RunNotice?
    weak var workbenchAnchor: NSView?
    weak var settingsAnchor: NSView?

    func applicationWillFinishLaunching(_ notification: Notification) {
        for name in [NSWindow.didBecomeKeyNotification, NSWindow.willCloseNotification] {
            NotificationCenter.default.addObserver(self, selector: #selector(updateSettingsOrder(_:)), name: name, object: nil)
        }
        if Bundle.main.bundleIdentifier != nil {
            UNUserNotificationCenter.current().delegate = self
        }
    }

    // Keep Settings above the workbench, not above other apps or unrelated windows.
    @objc private func updateSettingsOrder(_ notification: Notification) {
        guard let main = workbenchAnchor?.window, let settings = settingsAnchor?.window,
              let window = notification.object as? NSWindow,
              window === main || window === settings else { return }

        if notification.name == NSWindow.willCloseNotification {
            if settings.parent === main { main.removeChildWindow(settings) }
        } else if main.isVisible, settings.isVisible, settings.parent == nil {
            main.addChildWindow(settings, ordered: .above)
        }
    }

    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse) async {
        guard response.actionIdentifier == UNNotificationDefaultActionIdentifier,
              let notice = RunNotice(payload: response.notification.request.content.userInfo) else { return }
        await MainActor.run {
            pendingNotice = notice
            openWindow?(id: "main")
            NSApp.activate(ignoringOtherApps: true)
            routePendingNotice()
        }
    }

    func routePendingNotice() {
        guard let store, store.hasUserID, let notice = pendingNotice else { return }
        pendingNotice = nil
        store.openNotification(notice)
    }

    var openWindow: OpenWindowAction?

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
        NSApp.activate(ignoringOtherApps: true)
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        false
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        // A visible Settings window prevents the default Dock action from restoring the workbench.
        guard let openWindow else { return true }
        openWindow(id: "main")
        return false
    }
}

@main
struct HarnessGroupApp: App {
    @NSApplicationDelegateAdaptor(HarnessGroupAppDelegate.self) private var appDelegate
    @Environment(\.openWindow) private var openWindow
    @StateObject private var store = EndpointStore()
    @StateObject private var updater = AppUpdater()
    @StateObject private var clusterUpdater = ClusterUpdater()

    var body: some Scene {
        Window("HarnessGroup", id: "main") {
            Group {
                if store.hasUserID {
                    MainWorkbenchView()
                } else {
                    UserIDPrompt { id in
                        store.start(userID: id)
                        appDelegate.routePendingNotice()
                    }
                }
            }
                .environmentObject(store)
                .environmentObject(updater)
                .environmentObject(clusterUpdater)
                .frame(minWidth: 0, maxWidth: .infinity, minHeight: 0, maxHeight: .infinity)
                .background(WindowAnchor { appDelegate.workbenchAnchor = $0 })
                .onAppear {
                    ClientDiag.logLaunch()
                    appDelegate.openWindow = openWindow
                    appDelegate.store = store
                    appDelegate.routePendingNotice()
                    if store.hasUserID && !store.isConnected && !store.isConnecting {
                        store.bootstrap()
                    }
                    updater.startBackgroundUpdateChecks()
                }
        }
        .defaultSize(width: 1380, height: 860)
        .commands {
            CommandGroup(after: .appInfo) {
                Button("检查版本更新…") {
                    openWindow(id: "main")
                    updater.openSheetAndCheckForUpdates()
                }
                .keyboardShortcut("u", modifiers: [.command, .shift])
            }

            CommandGroup(replacing: .newItem) {
                Button("新建会话") {
                    openWindow(id: "main")
                    store.createNewSession()
                }
                .keyboardShortcut("n", modifiers: .command)
                .disabled(!store.isConnected || store.isConnecting)

                Button("添加控制层端点…") {
                    openWindow(id: "main")
                    store.showAddEndpointSheet = true
                }
                .keyboardShortcut("n", modifiers: [.command, .shift])
                .disabled(!store.hasUserID)
            }

            CommandMenu("智能体") {
                Button("停止当前任务") {
                    store.stopActiveRun()
                }
                .keyboardShortcut(".", modifiers: .command)
                .disabled(!store.isRunningTurn)

                Button("显示/隐藏检查器") {
                    openWindow(id: "main")
                    withAnimation { store.showInspector.toggle() }
                }
                .keyboardShortcut("i", modifiers: [.command, .option])

                Button("显示 AI 浏览器") {
                    openWindow(id: "main")
                    store.showBrowserManually()
                }
                .keyboardShortcut("b", modifiers: [.command, .option])

                Button("显示/隐藏侧边栏") {
                    openWindow(id: "main")
                    NotificationCenter.default.post(name: .harnessToggleSidebar, object: nil)
                }
                .keyboardShortcut("s", modifiers: [.command, .control])

                Button("导出诊断日志…") {
                    openWindow(id: "main")
                    store.exportDiagnosticsBundle()
                }
                .disabled(!store.isConnected || store.exportingDiagnostics)

                Divider()

                Button("检查版本更新…") {
                    openWindow(id: "main")
                    updater.openSheetAndCheckForUpdates()
                }
            }
        }

        Settings {
            Group {
                if store.hasUserID {
                    SettingsView()
                } else {
                    Text("请先在主窗口输入用户 ID")
                }
            }
                .environmentObject(store)
                .environmentObject(updater)
                .environmentObject(clusterUpdater)
                .frame(width: 880, height: 640)
                .background(WindowAnchor { appDelegate.settingsAnchor = $0 })
        }
    }
}

private struct WindowAnchor: NSViewRepresentable {
    let register: (NSView) -> Void

    func makeNSView(context: Context) -> NSView {
        let view = NSView()
        register(view)
        return view
    }

    func updateNSView(_ nsView: NSView, context: Context) {}
}

private struct UserIDPrompt: View {
    let start: (String) -> Void
    @State private var userID = ""
    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            Text("输入用户 ID").font(.title2.bold())
            Text("使用相同的 ID，恢复上次打开的控制端、项目和会话。")
                .foregroundStyle(.secondary)
            TextField("用户 ID", text: $userID)
                .textFieldStyle(.roundedBorder)
                .focused($focused)
            Text("ID 仅用于记住位置，不是登录凭据。请勿输入密码。")
                .font(.callout).foregroundStyle(.secondary)
            Button("进入工作台") { start(userID) }
                .keyboardShortcut(.defaultAction)
                .disabled(userID.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        }
        .frame(maxWidth: 380)
        .padding(32)
        .onAppear { focused = true }
    }
}
