import AppKit
import SwiftUI

struct ComposerBar: View {
    @EnvironmentObject private var store: EndpointStore
    @Binding var showModelPicker: Bool
    @Binding var showComposerMenu: Bool
    @AppStorage("composer.editorHeight") private var height = 74.0
    @GestureState private var drag: CGFloat = 0
    @FocusState private var focused: Bool
    @State private var showProjectPicker = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            // 项目选择条在输入框卡片外面，紧贴卡片上沿（与 HarnessStudio 一致）。
            projectBar
            if store.waitingCount > 0 {
                Label("等待执行 · \(store.waitingCount >= 50 ? "50+" : String(store.waitingCount)) 条", systemImage: "list.bullet")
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
                                    : (store.planMode ? "计划模式（只读）：描述需求，模型将先输出方案供你确认…" : "输入任务，⌘↩ 发送"))
                                .font(.system(size: 14)).foregroundStyle(.tertiary).padding(.leading, 5).allowsHitTesting(
                                    false)
                        }
                    }
                    .padding(.horizontal, 10)
                HStack(spacing: 8) {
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
                    Spacer(minLength: 8)
                    if let profile = store.modelProfiles.first(where: { $0.id == store.selectedModelProfileID }),
                       profile.kind == .chatGPT {
                        let account = ChatGPTQuotaBadge.Account(
                            endpointID: store.selectedEndpointID, profileID: profile.id, email: profile.oauthEmail,
                            status: profile.credentialStatusHint.map { "请在模型设置中检查 ChatGPT 登录和套餐授权（\($0)）。" })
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
    }

    /// 当前会话是否绑定了非默认项目（默认项目按 HarnessStudio 的做法显示为「选择项目」）。
    private var assignedProject: ProjectDTO? {
        guard let p = store.currentProject, !SidebarCatalog.isDefaultProject(id: p.id, name: p.name) else { return nil }
        return p
    }

    /// 输入框上方的项目选择条：左侧项目按钮，右侧输入/输出 token 统计。
    private var projectBar: some View {
        let assigned = assignedProject
        return HStack(spacing: 8) {
            Button {
                showModelPicker = false
                showComposerMenu = false
                showProjectPicker.toggle()
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: "folder")
                        .font(.system(size: 12, weight: .medium))
                    Text(assigned?.name ?? "选择项目")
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
            .disabled(!store.isConnected)
            .help(assigned.map { "项目：\($0.name)\n点击切换" } ?? "选择项目（可选）")
            .accessibilityIdentifier("composer-project-button")
            .overlay(alignment: .bottomLeading) {
                if showProjectPicker {
                    ComposerProjectPopover(
                        selectedProjectID: assigned?.id,
                        onSelect: { id in
                            showProjectPicker = false
                            if id != store.selectedProjectID { store.selectProject(id) }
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
        let auxiliary = current.auxiliary
        let prefix = current.estimated ? "≈" : ""
        let total = auxiliary.reduce(Int64(0)) { $0 + $1.usage.inputTokens + $1.usage.outputTokens }
        let auxPart = total > 0 ? " · 辅助 \(SidebarCatalog.tokenText(total))" : ""
        let input = current.input, output = current.output
        let cacheRead = current.cache, cacheWrite = current.cacheWrite
        let count =
            store.activeSessionDetail?.messages.count
            ?? Int(store.sessions.first { $0.id == store.selectedSessionID }?.messageCount ?? 0)
        let cachePart = cacheRead > 0 ? "（缓存 \(SidebarCatalog.tokenText(cacheRead))）" : ""
        var help = "当前阶段主对话：输入 \(input) / 输出 \(output)（缓存读 \(cacheRead)，缓存写 \(cacheWrite)）"
        if current.estimated { help += "\n压缩后文本估算，不含图片及系统提示；下一轮使用实际用量。" }
        if total > 0 {
            let compact = auxiliary.filter(\.isCompaction)
            let cin = compact.reduce(Int64(0)) { $0 + $1.usage.inputTokens }
            let cout = compact.reduce(Int64(0)) { $0 + $1.usage.outputTokens }
            help += "\n辅助调用历史累计：共 \(total) tokens · 压缩输入 \(cin) / 输出 \(cout)"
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
