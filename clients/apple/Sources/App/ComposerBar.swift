import AppKit
import SwiftUI

struct ComposerBar: View {
    @EnvironmentObject private var store: EndpointStore
    @Binding var showModelPicker: Bool
    @Binding var showComposerMenu: Bool
    @AppStorage("composer.editorHeight") private var height = 74.0
    @GestureState private var drag: CGFloat = 0
    @FocusState private var focused: Bool

    var body: some View {
        VStack(spacing: 7) {
            HStack {
                Menu {
                    Picker("工作区", selection: Binding(get: { store.selectedProjectID }, set: { store.selectProject($0) })) {
                        ForEach(store.projects) { Text($0.name).tag($0.id) }
                    }.pickerStyle(.inline)
                    Divider()
                    Button("编辑工作区…") { store.editProject(new: false) }
                    Button("新建工作区…") { store.editProject(new: true) }
                } label: {
                    chip("folder", store.currentProject?.name ?? "选择工作区")
                }
                Spacer(minLength: 5)
                Menu {
                    Picker("计算节点", selection: $store.targetWorkerID) {
                        Text("自动调度").tag("")
                        ForEach(store.workers) { worker in
                            Text("\(worker.workerId) · \(worker.os)/\(worker.arch)").tag(worker.id).disabled(!worker.online)
                        }
                    }.pickerStyle(.inline)
                } label: {
                    chip("cpu", store.targetWorkerID.isEmpty ? "自动调度" : store.targetWorkerID)
                }
            }
            .foregroundStyle(.secondary).padding(.horizontal, 6).disabled(!store.isConnected)
            VStack(spacing: 4) {
                Capsule().fill(.secondary.opacity(0.32)).frame(width: 34, height: 3)
                    .frame(maxWidth: .infinity, minHeight: 14).contentShape(Rectangle())
                    .onHover { inside in
                        if inside { NSCursor.resizeUpDown.push() } else { NSCursor.pop() }
                    }
                    .gesture(
                        DragGesture(minimumDistance: 1, coordinateSpace: .global)
                            .updating($drag) { value, state, _ in state = value.translation.height }
                            .onEnded { height = min(max(height - $0.translation.height, 44), 210) }
                    )
                    .help("上下拖动调整输入框高度")
                if !store.composerAttachments.isEmpty {
                    ComposerAttachmentStrip()
                        .padding(.horizontal, 12)
                        .padding(.top, 6)
                }
                TextEditor(text: $store.composerText)
                    .font(.system(size: 14))
                    .scrollContentBackground(.hidden).focusEffectDisabled().focused($focused)
                    .frame(height: min(max(height - drag, 44), 210))
                    .overlay(alignment: .topLeading) {
                        if store.composerText.isEmpty {
                            Text(store.isRunningTurn
                                    ? "任务运行中，可以先写下一个问题…"
                                    : (store.planMode ? "计划模式（只读）：描述需求，模型将先输出方案供你确认…" : "输入任务，⌘↩ 发送"))
                                .font(.system(size: 14)).foregroundStyle(.tertiary).padding(.leading, 5).allowsHitTesting(
                                    false)
                        }
                    }
                    .padding(.horizontal, 10)
                HStack(spacing: 10) {
                    ComposerPlusButton(showComposerMenu: $showComposerMenu, showModelPicker: $showModelPicker)
                    Menu {
                        Picker("权限", selection: $store.permissionMode) {
                            ForEach(PermissionModeDTO.allCases) { mode in Text(mode.displayName).tag(mode) }
                        }.pickerStyle(.inline)
                    } label: {
                        chip("hand.raised", store.permissionMode.displayName)
                            .foregroundStyle(store.permissionMode == .autoApprove ? Color.orange : .secondary)
                    }
                    .fixedSize()
                    Spacer(minLength: 0)
                    ComposerModelButton(isPresented: $showModelPicker)
                    sendButton
                }
                .padding(.leading, 14).padding(.trailing, 9).padding(.vertical, 8)
            }
            .background(Color(nsColor: .controlBackgroundColor), in: RoundedRectangle(cornerRadius: 22))
            .overlay(
                RoundedRectangle(cornerRadius: 22).strokeBorder(
                    focused ? Color.accentColor.opacity(0.48) : Color.primary.opacity(0.14))
            )
            .shadow(color: .black.opacity(0.035), radius: 5, y: 2)
        }
        .menuStyle(.borderlessButton).menuIndicator(.visible)
        .padding(.horizontal, 16).padding(.bottom, 15).padding(.top, 5)
        .onChange(of: store.activeSessionDetail?.summary?.id) { focused = true }
        .onDrop(of: [.fileURL, .image], isTargeted: nil) { providers in
            ComposerImageInput.handleDrop(providers, store: store)
        }
        .background(ComposerPasteMonitor(store: store))
    }

    private func chip(_ icon: String, _ name: String) -> some View {
        HStack(spacing: 5) {
            Image(systemName: icon)
            Text(name).lineLimit(1).truncationMode(.middle)
            Image(systemName: "chevron.down").font(.system(size: 9, weight: .medium))
        }
        .font(.callout.weight(.medium)).contentShape(Rectangle())
    }

    @ViewBuilder private var sendButton: some View {
        if store.isRunningTurn {
            Button {
                store.stopActiveRun()
            } label: {
                Image(systemName: "stop.fill").foregroundStyle(.white).frame(width: 31, height: 31).background(
                    .red, in: Circle())
            }.buttonStyle(.plain).help("停止任务（⌘.）")
        } else {
            Button {
                store.sendTurn()
            } label: {
                Image(systemName: "arrow.up").font(.body.bold()).foregroundStyle(.white)
                    .frame(width: 31, height: 31).background(
                        store.canSend ? Color.accentColor : Color.secondary.opacity(0.45), in: Circle())
            }
            .buttonStyle(.plain).keyboardShortcut(.return, modifiers: .command)
            .disabled(!store.canSend).help("发送（⌘↩）")
        }
    }
}
