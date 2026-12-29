import AppKit
import SwiftUI

struct ComposerBar: View {
    @EnvironmentObject private var store: EndpointStore
    @Binding var showModelPicker: Bool
    @Binding var showComposerMenu: Bool
    @AppStorage("composer.editorHeight") private var height = 74.0
    @GestureState private var drag: CGFloat = 0
    @FocusState private var focused: Bool
    private struct PendingScopeChange: Identifiable {
        let id = UUID()
        let projectID: String?
        let projectName: String
        let toChatOnly: Bool
    }

    @State private var showProjectPicker = false
    @State private var pendingScopeChange: PendingScopeChange?

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            // 项目选择条在输入框卡片外面，紧贴卡片上沿（与 HarnessStudio 一致）。
            projectBar
            if store.waitingCount > 0 {
                Label("还有 \(store.waitingCount >= 50 ? "50+" : String(store.waitingCount)) 条消息等待本轮结束后依次执行", systemImage: "list.bullet")
                    .font(.callout).foregroundStyle(.secondary).padding(.leading, 8).padding(.bottom, 6)
            }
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
                    if let profile = store.selectedModelProfile, !profile.acceptsImages {
                        Label("当前模型 \(profile.model) 不支持图片输入，请先切换到支持图片的模型", systemImage: "exclamationmark.triangle.fill")
                            .font(.caption)
                            .foregroundStyle(.orange)
                            .padding(.horizontal, 14)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
                TextEditor(text: $store.composerText)
                    .font(.system(size: 14))
                    .scrollContentBackground(.hidden).focusEffectDisabled().focused($focused)
                    .frame(height: min(max(height - drag, 44), 210))
                    .overlay(alignment: .topLeading) {
                        if store.composerText.isEmpty {
                            Text(store.isRunningTurn
                                    ? (store.supportsSessionQueue ? "输入下一条消息，⌘↩ 加入队列…" : "任务运行中，可以先写下一个问题…")
                                    : (store.isChatOnly
                                        ? "纯聊天模式（无工具与项目资源）：输入问题，⌘↩ 发送"
                                        : (store.planMode ? "计划模式（只读）：描述需求，模型将先输出方案供你确认…" : "输入任务，⌘↩ 发送")))
                                .font(.system(size: 14)).foregroundStyle(.tertiary).padding(.leading, 5).allowsHitTesting(
                                    false)
                        }
                    }
                    .padding(.horizontal, 10)
                HStack(spacing: 8) {
                    ComposerPlusButton(showComposerMenu: $showComposerMenu, showModelPicker: $showModelPicker)
                    if store.isChatOnly {
                        HStack(spacing: 5) {
                            Image(systemName: "bubble.left")
                            Text("纯聊天 · 无工具")
                        }
                        .font(.callout.weight(.medium))
                        .foregroundStyle(.secondary)
                    } else {
                        Menu {
                            Picker("权限", selection: $store.permissionMode) {
                                ForEach(PermissionModeDTO.allCases) { mode in Text(mode.displayName).tag(mode) }
                            }.pickerStyle(.inline)
                        } label: {
                            chip("hand.raised", store.permissionMode.displayName)
                                .foregroundStyle(store.permissionMode == .autoApprove ? Color.orange : .secondary)
                        }
                        .fixedSize()
                    }
                    Spacer(minLength: 8)
                    if let profile = store.modelProfiles.first(where: { $0.id == store.selectedModelProfileID }),
                       profile.kind == .chatGPT {
                        let account = ChatGPTQuotaBadge.Account(
                            endpointID: store.selectedEndpointID,
                            profileID: profile.id,
                            email: profile.oauthEmail,
                            connected: profile.oauthConnected,
                            planUsageEnabled: profile.oauthPlanUsageEnabled,
                            reauthRequired: profile.oauthReauthRequired,
                            expiresAtUnixMs: profile.oauthExpiresAtUnixMs,
                            statusHint: profile.credentialStatusHint
                        )
                        ChatGPTQuotaBadge(account: account).id(account)
                    }
                    ComposerModelButton(isPresented: $showModelPicker)
                    VoiceInputButton()
                    sendButton
                }
                .padding(.leading, 14).padding(.trailing, 9).padding(.vertical, 8)
            }
            .background(RoundedRectangle(cornerRadius: 22, style: .continuous).fill(Color(nsColor: .controlBackgroundColor)))
            .overlay(
                RoundedRectangle(cornerRadius: 22).strokeBorder(
                    store.planMode ? Color.primary.opacity(0.3) : Color.primary.opacity(0.12))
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
        .onChange(of: store.selectedSessionID) { showProjectPicker = false }
        .onChange(of: showModelPicker) { if showModelPicker { showProjectPicker = false } }
        .onChange(of: showComposerMenu) { if showComposerMenu { showProjectPicker = false } }
        .alert(
            pendingScopeChange?.toChatOnly == true ? "切换为纯聊天模式？" : "确认项目资源范围",
            isPresented: Binding(get: { pendingScopeChange != nil }, set: { if !$0 { pendingScopeChange = nil } }),
            presenting: pendingScopeChange
        ) { target in
            Button("确认切换") {
                store.bindCurrentSession(toProjectID: target.projectID, chatOnly: target.toChatOnly)
                pendingScopeChange = nil
            }
            Button("取消", role: .cancel) { pendingScopeChange = nil }
        } message: { target in
            if target.toChatOnly {
                Text("将保留当前对话记录，但不再向模型提供工具、仓库、项目规则、技能、记忆或 MCP，并清除原工作区快照与会话授权。")
            } else if store.isChatOnly {
                Text("将当前纯聊天对话绑定到项目「\(target.projectName)」？将保留全部聊天记录，后续轮次将启用该项目的仓库工作区、规则、记忆、技能和 MCP 工具。")
            } else {
                Text("将当前会话切换到项目「\(target.projectName)」？将保留聊天记录，但会清除原项目的工作区快照、MCP 状态与会话临时授权，改用新项目的资源范围。")
            }
        }
    }

    /// 当前会话是否绑定了非默认项目（纯聊天或默认项目显示对应状态）。
    private var assignedProject: ProjectDTO? {
        guard !store.isChatOnly, let p = store.currentProject, !SidebarCatalog.isDefaultProject(id: p.id, name: p.name) else { return nil }
        return p
    }

    private func requestProjectBinding(projectID: String?, chatOnly: Bool) {
        if chatOnly == store.isChatOnly && (chatOnly || projectID == store.selectedProjectID) {
            return
        }
        if !store.supportsSessionState {
            if let projectID, !chatOnly, projectID != store.selectedProjectID {
                store.selectProject(projectID)
            }
            return
        }
        let hasMessages = !(store.activeSessionDetail?.messages.isEmpty ?? true)
        let projectName = projectID.flatMap { pid in store.projects.first(where: { $0.id == pid })?.name } ?? "默认工作区"
        if hasMessages || (!store.isChatOnly && !chatOnly) {
            pendingScopeChange = PendingScopeChange(projectID: projectID, projectName: projectName, toChatOnly: chatOnly)
        } else {
            store.bindCurrentSession(toProjectID: projectID, chatOnly: chatOnly)
        }
    }

    /// 输入框上方的项目选择条：左侧项目/纯聊天按钮，右侧输入/输出 token 统计。
    private var projectBar: some View {
        let assigned = assignedProject
        let pillTitle = store.isChatOnly ? "纯聊天" : (assigned?.name ?? "选择项目")
        let pillIcon = store.isChatOnly ? "bubble.left" : "folder"
        return HStack(spacing: 8) {
            Button {
                showModelPicker = false
                showComposerMenu = false
                showProjectPicker.toggle()
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: pillIcon)
                        .font(.system(size: 12, weight: .medium))
                    Text(pillTitle)
                        .font(.callout.weight(.medium))
                        .lineLimit(1)
                        .truncationMode(.middle)
                    Image(systemName: "chevron.up")
                        .font(.system(size: 9, weight: .semibold))
                        .foregroundStyle(Color.secondary)
                }
                .foregroundStyle(assigned != nil ? Color.primary : Color.secondary)
                .padding(.horizontal, 10)
                .padding(.vertical, 5)
                .background(Capsule().fill(Color.primary.opacity(0.06)))
                .contentShape(Capsule())
            }
            .buttonStyle(.plain)
            .layoutPriority(1)
            .disabled(!store.hasAnyConnectedEndpoint || store.isRunningTurn || store.submitting)
            .help(
                store.isRunningTurn
                    ? "任务运行中，结束后可绑定或切换项目"
                    : (store.isChatOnly
                        ? "纯聊天模式（点击绑定项目并保留对话）"
                        : (assigned.map { "项目：\($0.name)\n点击切换项目或纯聊天" } ?? "选择项目（可选）"))
            )
            .accessibilityIdentifier("composer-project-button")
            .overlay(alignment: .bottomLeading) {
                if showProjectPicker {
                    ComposerProjectPopover(
                        selectedEndpointID: store.selectedEndpointID,
                        selectedProjectID: assigned?.id,
                        isChatOnly: store.isChatOnly,
                        onSelectChatOnly: store.supportsSessionState ? {
                            showProjectPicker = false
                            requestProjectBinding(projectID: nil, chatOnly: true)
                        } : nil,
                        onSelect: { epID, id in
                            showProjectPicker = false
                            if epID == store.selectedEndpointID {
                                requestProjectBinding(projectID: id, chatOnly: false)
                            } else {
                                store.focusProject(endpointID: epID, projectID: id)
                            }
                        },
                        onCreateProject: {
                            showProjectPicker = false
                            store.editProject(new: true)
                        },
                        onClose: { showProjectPicker = false }
                    )
                    .offset(y: -34)
                    .transition(.opacity)
                }
            }
            .zIndex(2)

            Spacer(minLength: 8)
            usageSummary
        }
        .padding(.horizontal, 4)
        .padding(.bottom, 5)
        .zIndex(2)
    }

    private var usageSummary: some View {
        let current = ConversationUsage(store.activeSessionDetail)
        let prefix = current.estimated ? "≈" : ""
        let auxTotal = current.currentAuxiliaryTotal
        let auxPart = auxTotal > 0 ? " · 辅助 \(SidebarCatalog.tokenText(auxTotal))" : ""
        let input = current.input, output = current.output
        let cacheRead = current.cache, cacheWrite = current.cacheWrite
        let count =
            store.activeSessionDetail?.messages.count
            ?? Int(store.sessions.first { $0.id == store.selectedSessionID }?.messageCount ?? 0)
        let cachePart = cacheRead > 0 ? "（缓存 \(SidebarCatalog.tokenText(cacheRead))）" : ""
        var help = "当前阶段主对话：输入 \(input) / 输出 \(output)（缓存读 \(cacheRead)，缓存写 \(cacheWrite)）"
        if current.estimated { help += "\n压缩后文本估算，不含图片及系统提示；下一轮使用实际用量。" }
        if !current.currentAuxiliaryBreakdown.isEmpty {
            let parts = current.currentAuxiliaryBreakdown.map {
                "\($0.label) \($0.callCount)次(\($0.inputTokens)/\($0.outputTokens))"
            }.joined(separator: " · ")
            help += "\n当前阶段辅助调用（共 \(auxTotal) tokens）：\(parts)"
        }
        if current.historyMainInput + current.historyMainOutput > input + output {
            help += "\n历史累计主对话（含压缩前）：输入 \(current.historyMainInput) / 输出 \(current.historyMainOutput)"
        }
        if !current.auxiliaryBreakdown.isEmpty && current.historyAuxiliaryTotal > auxTotal {
            let parts = current.auxiliaryBreakdown.map {
                "\($0.label) \($0.callCount)次(\($0.inputTokens)/\($0.outputTokens))"
            }.joined(separator: " · ")
            help += "\n历史累计辅助调用（含压缩前，共 \(current.historyAuxiliaryTotal) tokens）：\(parts)"
        }
        if let last = current.lastModel, !last.model.isEmpty {
            help += "\n最近模型：" + (last.providerName.isEmpty ? "" : "\(last.providerName) · ") + last.model
        }
        return Text(
            "输入 \(prefix)\(SidebarCatalog.tokenText(input))\(cachePart) · 输出 \(SidebarCatalog.tokenText(output))\(auxPart) tokens · \(count) 条消息"
        )
        .font(.caption)
        .foregroundStyle(.secondary)
        .monospacedDigit()
        .lineLimit(1)
        .truncationMode(.head)
        .help(help)
        .accessibilityIdentifier("composer-usage-summary")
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
                Image(systemName: "stop.fill").font(.system(size: 11, weight: .bold)).foregroundStyle(.white)
                    .frame(width: 32, height: 32).background(Circle().fill(Color.red))
            }.buttonStyle(.plain).help("停止（⌘.）")
        }
        if !store.isRunningTurn || (store.supportsSessionQueue && (store.canSend || store.submitting)) {
            Button {
                store.sendTurn()
            } label: {
                Image(systemName: store.isRunningTurn ? "text.badge.plus" : "arrow.up").font(.system(size: 14, weight: .bold)).foregroundStyle(.white)
                    .frame(width: 32, height: 32).background(
                        Circle().fill(store.canSend ? Color.accentColor : Color.secondary.opacity(0.35)))
            }
            .buttonStyle(.plain).keyboardShortcut(.return, modifiers: .command)
            .disabled(!store.canSend).help(store.isRunningTurn ? "加入队列（⌘Enter）" : "发送（⌘Enter）")
        }
    }
}
