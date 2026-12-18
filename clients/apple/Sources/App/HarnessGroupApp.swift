import AppKit
import SwiftUI

final class HarnessGroupAppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
        NSApp.activate(ignoringOtherApps: true)
    }
}

@main
struct HarnessGroupApp: App {
    @NSApplicationDelegateAdaptor(HarnessGroupAppDelegate.self) private var appDelegate
    @StateObject private var store = EndpointStore()
    @StateObject private var updater = AppUpdater()

    var body: some Scene {
        Window("HarnessGroup", id: "main") {
            MainWorkbenchView()
                .environmentObject(store)
                .environmentObject(updater)
                .frame(minWidth: 1040, minHeight: 680)
                .onAppear {
                    store.bootstrap()
                }
        }
        .defaultSize(width: 1380, height: 860)
        .commands {
            CommandGroup(after: .appInfo) {
                Button("检查版本更新…") {
                    updater.openSheetAndCheckForUpdates()
                }
                .keyboardShortcut("u", modifiers: [.command, .shift])
            }

            CommandGroup(replacing: .newItem) {
                Button("新建会话") {
                    store.createNewSession()
                }
                .keyboardShortcut("n", modifiers: .command)
                .disabled(!store.isConnected || store.isConnecting)

                Button("添加控制层端点…") {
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
                    withAnimation { store.showInspector.toggle() }
                }
                .keyboardShortcut("i", modifiers: [.command, .option])

                Divider()

                Button("检查版本更新…") {
                    updater.openSheetAndCheckForUpdates()
                }
            }
        }

        Settings {
            SettingsView()
                .environmentObject(store)
                .frame(width: 800, height: 600)
        }
    }
}
