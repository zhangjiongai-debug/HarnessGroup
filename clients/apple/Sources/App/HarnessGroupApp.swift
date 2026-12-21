import AppKit
import SwiftUI
import UserNotifications

@MainActor
final class HarnessGroupAppDelegate: NSObject, NSApplicationDelegate, UNUserNotificationCenterDelegate {
    weak var store: EndpointStore?
    private var pendingNotice: RunNotice?

    func applicationWillFinishLaunching(_ notification: Notification) {
        if Bundle.main.bundleIdentifier != nil {
            UNUserNotificationCenter.current().delegate = self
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
        guard let store, let notice = pendingNotice else { return }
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
            MainWorkbenchView()
                .environmentObject(store)
                .environmentObject(updater)
                .environmentObject(clusterUpdater)
                .frame(minWidth: 0, maxWidth: .infinity, minHeight: 0, maxHeight: .infinity)
                .onAppear {
                    appDelegate.openWindow = openWindow
                    appDelegate.store = store
                    appDelegate.routePendingNotice()
                    if !store.isConnected && !store.isConnecting {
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

                Divider()

                Button("检查版本更新…") {
                    openWindow(id: "main")
                    updater.openSheetAndCheckForUpdates()
                }
            }
        }

        Settings {
            SettingsView()
                .environmentObject(store)
                .environmentObject(updater)
                .environmentObject(clusterUpdater)
                .frame(width: 800, height: 600)
        }
    }
}
