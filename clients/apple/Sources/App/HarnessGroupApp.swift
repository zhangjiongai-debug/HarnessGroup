import AppKit
import SwiftUI

final class HarnessGroupAppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.regular)
        NSApp.activate(ignoringOtherApps: true)
    }

    func applicationWillTerminate(_ notification: Notification) {
        LocalDaemonSupervisor.shared.shutdownIfOwned()
    }
}

@main
struct HarnessGroupApp: App {
    @NSApplicationDelegateAdaptor(HarnessGroupAppDelegate.self) private var appDelegate
    @StateObject private var store = EndpointStore()

    var body: some Scene {
        Window("HarnessGroup", id: "main") {
            MainWorkbenchView()
                .environmentObject(store)
                .frame(minWidth: 1040, minHeight: 680)
                .onAppear {
                    store.bootstrap()
                }
        }
        .defaultSize(width: 1380, height: 860)
        .commands {
            CommandGroup(replacing: .newItem) {
                Button("新建会话") {
                    store.createNewSession()
                }
                .keyboardShortcut("n", modifiers: .command)

                Button("添加远程控制层…") {
                    store.showAddEndpointSheet = true
                }
                .keyboardShortcut("n", modifiers: [.command, .shift])

                if store.currentEndpoint.isLocal {
                    Button("打开本机工作区目录…") {
                        store.chooseLocalDirectoryForCurrentProject()
                    }
                    .keyboardShortcut("o", modifiers: .command)
                }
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

                Button("模型与密钥配置…") {
                    store.showSettingsSheet = true
                }
                .keyboardShortcut(",", modifiers: .command)
            }
        }
    }
}
