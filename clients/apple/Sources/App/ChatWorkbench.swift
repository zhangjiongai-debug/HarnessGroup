import AppKit
import SwiftUI

struct ChatWorkbenchColumn: View {
    @EnvironmentObject private var store: EndpointStore
    @Binding var showModelPicker: Bool
    @Binding var showComposerMenu: Bool
    let details: Bool
    @State private var follow = true

    var body: some View {
        VStack(spacing: 0) {
            if let goal = store.goalCondition { GoalBar(goal: goal) }
            if let error = store.connectionError, store.isConnected || store.activeSessionDetail?.messages.isEmpty == false
            {
                HStack {
                    Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                    Text(error).lineLimit(3).textSelection(.enabled).help(error)
                    Spacer()
                    Button("重试") { Task { await store.connectToSelectedEndpoint() } }
                    Button {
                        store.connectionError = nil
                    } label: {
                        Image(systemName: "xmark")
                    }.buttonStyle(.plain)
                }
                .font(.callout).padding(10).background(Color.orange.opacity(0.10), in: RoundedRectangle(cornerRadius: 10))
                .padding(.horizontal)
            }
            if (store.activeSessionDetail?.messages.isEmpty ?? true) && store.liveDraft == nil
                && store.pendingInterrupts.isEmpty
            {
                WelcomeView()
            } else {
                transcript.id(store.selectedSessionID)
            }
            if let start = store.compactStartedAt {
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text("正在压缩上下文…")
                    TimelineView(.periodic(from: start, by: 1)) { tick in
                        Text(EndpointStore.durationText(since: start, to: tick.date))
                    }
                    Spacer()
                }
                .monospacedDigit().font(.callout).foregroundStyle(.secondary)
                .padding(.horizontal, 22).padding(.bottom, 6)
            } else if store.isRunningTurn || store.submitting {
                HStack {
                    ProgressView().controlSize(.small)
                    Text(
                        store.submitting
                            ? "正在提交…" : store.runStatusDetail.isEmpty ? store.runStatus.badgeText : store.runStatusDetail
                    )
                    .font(.callout).foregroundStyle(.secondary).lineLimit(2)
                    Spacer()
                }.padding(.horizontal, 22).padding(.bottom, 6)
            }
            if let notice = store.composerNotice {
                HStack {
                    Text(notice).font(.callout).foregroundStyle(.secondary).lineLimit(2)
                    Spacer()
                    Button { store.composerNotice = nil } label: { Image(systemName: "xmark") }.buttonStyle(.plain)
                }
                .padding(.horizontal, 22).padding(.bottom, 6)
            }
            if store.canApprovePlan { PlanApprovalBar() }
            ComposerBar(showModelPicker: $showModelPicker, showComposerMenu: $showComposerMenu)
        }
        .onChange(of: store.selectedSessionID) { follow = true }
    }

    private var transcript: some View {
        GeometryReader { viewport in
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 18) {
                        ForEach(store.activeSessionDetail?.messages ?? []) { message in
                            MessageBubbleView(message: message, details: details)
                        }
                        if let draft = store.liveDraft { LiveDraftBubbleView(draft: draft) }
                        ForEach(store.pendingInterrupts) { ApprovalCardView(request: $0) }
                        Color.clear.frame(height: 1).id("end")
                    }
                    .padding(20)
                    .frame(maxWidth: 880)
                    .frame(maxWidth: .infinity)
                    .background {
                        GeometryReader { bounds in
                            Color.clear.onChange(of: bounds.frame(in: .named("chat"))) { old, frame in
                                if frame.maxY <= viewport.size.height + 40 {
                                    follow = true
                                } else if frame.minY > old.minY && frame.height == old.height {
                                    follow = false
                                } else if follow && frame.height > old.height {
                                    proxy.scrollTo("end", anchor: .bottom)
                                }
                            }
                        }
                    }
                }
                .coordinateSpace(name: "chat")
                .onAppear { proxy.scrollTo("end", anchor: .bottom) }
                .onChange(of: store.activeSessionDetail?.messages.last?.id) {
                    if follow || store.submitting { proxy.scrollTo("end", anchor: .bottom) }
                }
                .onChange(of: store.liveDraft?.text) {
                    if follow { proxy.scrollTo("end", anchor: .bottom) }
                }
                .onChange(of: store.pendingInterrupts.count) {
                    if !store.pendingInterrupts.isEmpty { proxy.scrollTo("end", anchor: .bottom) }
                }
                .overlay(alignment: .bottom) {
                    if !follow {
                        Button {
                            follow = true; proxy.scrollTo("end", anchor: .bottom)
                        } label: {
                            Image(systemName: "arrow.down").padding(9).background(.regularMaterial, in: Circle())
                        }
                        .buttonStyle(.plain).help("回到最新消息").padding(8)
                    }
                }
            }
        }
    }
}

private struct WelcomeView: View {
    @EnvironmentObject private var store: EndpointStore

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if store.isConnecting || store.loadingSession {
                ProgressView(store.isConnecting ? "正在连接控制层…" : "正在载入会话…").controlSize(.small)
            } else if !store.isConnected {
                Text("无法连接到控制层").font(.headline)
                Text(store.connectionError ?? store.currentEndpoint.baseURL)
                    .foregroundStyle(.secondary).lineLimit(3).textSelection(.enabled)
                HStack {
                    Button("添加控制层…") { store.showAddEndpointSheet = true }
                    Button("重新连接") { Task { await store.connectToSelectedEndpoint() } }
                        .buttonStyle(.borderedProminent)
                }
            } else if let active = store.modelProfiles.first(where: { $0.id == store.selectedModelProfileID }), !active.isCredentialReady {
                if active.kind == .chatGPT {
                    let msg: String = {
                        if active.oauthReauthRequired { return "ChatGPT 登录已失效，请重新登录" }
                        if !active.oauthConnected { return "当前 ChatGPT 模型尚未登录" }
                        return "已登录 ChatGPT，但尚未授权使用套餐额度"
                    }()
                    Label(msg, systemImage: "person.crop.circle.badge.exclamationmark")
                        .foregroundStyle(.orange)
                } else {
                    Label("当前模型尚未配置 API 密钥", systemImage: "key")
                        .foregroundStyle(.orange)
                }
                ModelSettingsButton { Text("配置模型…") }
            } else if store.modelProfiles.isEmpty {
                Label("配置模型后即可开始任务", systemImage: "key")
                    .foregroundStyle(.orange)
                ModelSettingsButton { Text("配置模型…") }
            }
        }
        .padding(20)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .overlay {
            if !store.isRunningTurn && !store.submitting && store.compactStartedAt == nil && store.composerNotice == nil {
                Text("HarnessGroup")
                    .font(.system(size: 64, weight: .heavy, design: .rounded))
                    .foregroundStyle(Color.primary.opacity(0.07))
                    .lineLimit(1)
                    .minimumScaleFactor(0.5)
                    .padding(.horizontal, 20)
                    .allowsHitTesting(false)
                    .accessibilityHidden(true)
            }
        }
    }
}

private struct MessageBubbleView: View {
    @AppStorage("chat.fontSize") private var fontSize = 14.0
    let message: ChatMessageDTO
    let details: Bool

    var body: some View {
        let isUser = message.role == "user"
        let hasOnlyToolResults = isUser && message.blocks.allSatisfy { $0.toolResult != nil }

        let prompt = isUser && !message.synthetic && !hasOnlyToolResults
        VStack(alignment: .leading, spacing: 8) {
            if details || !prompt {
                HStack(spacing: 6) {
                    Image(
                        systemName: hasOnlyToolResults
                            ? "wrench.and.screwdriver" : (isUser ? "person.circle.fill" : "sparkles")
                    )
                    .foregroundStyle(hasOnlyToolResults ? .orange : (isUser ? .blue : .purple))
                    Text(hasOnlyToolResults ? "工具执行结果" : (isUser ? (message.synthetic ? "系统注入" : "用户") : "HarnessGroup"))
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(.secondary)
                    if details && message.createdAtUnixMs > 0 {
                        Text(Date(timeIntervalSince1970: Double(message.createdAtUnixMs) / 1000), style: .time)
                            .font(.caption).foregroundStyle(.secondary)
                    }
                    Spacer()
                    if !message.plainText.isEmpty {
                        Button {
                            NSPasteboard.general.clearContents()
                            NSPasteboard.general.setString(message.plainText, forType: .string)
                        } label: {
                            Image(systemName: "doc.on.doc").foregroundStyle(.secondary)
                        }
                        .help("复制消息").buttonStyle(.plain)
                    }
                }
            }
            ForEach(Array(message.blocks.enumerated()), id: \.offset) { _, block in
                if let thinking = block.thinking, !thinking.isEmpty {
                    DisclosureGroup("思考过程 (\(thinking.count) 字)") {
                        Text(thinking)
                            .font(.caption.monospaced())
                            .foregroundStyle(.secondary)
                            .textSelection(.enabled)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(.top, 4)
                    }
                    .font(.caption)
                    .padding(8)
                    .background(RoundedRectangle(cornerRadius: 8).fill(Color.secondary.opacity(0.08)))
                }

                if let text = block.text, !text.isEmpty {
                    Text(text)
                        .font(.system(size: fontSize))
                        .lineSpacing(4)
                        .textSelection(.enabled)
                }

                if let image = block.image {
                    AttachmentThumb(data: image.inlineBytes, side: isUser ? 160 : 120)
                }

                if let tu = block.toolUse {
                    VStack(alignment: .leading, spacing: 4) {
                        Label("调用工具: \(tu.name)", systemImage: "terminal")
                            .font(.caption.weight(.semibold))
                        if details {
                            Text(tu.inputJson)
                                .font(.caption2.monospaced())
                                .foregroundStyle(.secondary)
                                .textSelection(.enabled)
                        }
                    }
                    .padding(8)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(RoundedRectangle(cornerRadius: 8).fill(Color.purple.opacity(0.07)))
                }

                if let tr = block.toolResult {
                    DisclosureGroup {
                        ScrollView(.horizontal) {
                            Text(tr.content)
                                .font(.caption2.monospaced())
                                .textSelection(.enabled)
                                .padding(.top, 4)
                        }
                    } label: {
                        HStack {
                            Image(systemName: tr.isError ? "xmark.octagon.fill" : "checkmark.circle.fill")
                                .foregroundStyle(tr.isError ? .red : .green)
                            Text(tr.content.components(separatedBy: "\n").first ?? "输出")
                                .font(.caption.monospaced())
                                .lineLimit(1)
                        }
                    }
                    .padding(8)
                    .background(
                        RoundedRectangle(cornerRadius: 8).fill(
                            tr.isError ? Color.red.opacity(0.08) : Color.secondary.opacity(0.07)))
                }
            }
        }
        .padding(prompt ? 13 : 2)
        .background(Color.accentColor.opacity(prompt ? 0.095 : 0), in: RoundedRectangle(cornerRadius: 16))
        .padding(.leading, prompt ? 36 : 0)
        .frame(maxWidth: .infinity, alignment: prompt ? .trailing : .leading)
    }
}

private struct LiveDraftBubbleView: View {
    @AppStorage("chat.fontSize") private var fontSize = 14.0
    let draft: LiveStreamingDraft

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 6) {
                ProgressView().controlSize(.mini)
                Text("正在回复…")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(.purple)
            }
            if !draft.thinking.isEmpty {
                Text(draft.thinking)
                    .font(.caption.monospaced())
                    .foregroundStyle(.secondary)
                    .padding(8)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(RoundedRectangle(cornerRadius: 8).fill(Color.secondary.opacity(0.08)))
            }
            if !draft.text.isEmpty {
                Text(draft.text)
                    .font(.system(size: fontSize))
                    .textSelection(.enabled)
            }
            ForEach(draft.activeTools) { tool in
                VStack(alignment: .leading, spacing: 2) {
                    Label("正在生成工具参数: \(tool.name)", systemImage: "hammer")
                        .font(.caption.weight(.semibold))
                    if !tool.args.isEmpty {
                        Text(tool.args)
                            .font(.caption2.monospaced())
                            .foregroundStyle(.secondary)
                            .lineLimit(4)
                    }
                }
                .padding(8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(RoundedRectangle(cornerRadius: 8).fill(Color.purple.opacity(0.08)))
            }
        }
        .padding(12)
        .background(RoundedRectangle(cornerRadius: 10).fill(Color(nsColor: .controlBackgroundColor)))
    }
}

private struct ApprovalCardView: View {
    @EnvironmentObject private var store: EndpointStore
    let request: InterruptRequestDTO

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Image(systemName: "hand.raised.fill")
                    .foregroundStyle(.orange)
                Text("需要审批 · \(request.toolName)")
                    .font(.subheadline.weight(.bold))
                Spacer()
            }
            Text(request.reason)
                .font(.caption)
                .foregroundStyle(.secondary)

            Text(request.inputJson)
                .font(.caption.monospaced())
                .padding(8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(RoundedRectangle(cornerRadius: 6).fill(Color.black.opacity(0.05)))
                .textSelection(.enabled)

            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    Button("允许一次") {
                        store.resolveInterrupt(request, decision: .allowOnce)
                    }
                    .buttonStyle(.borderedProminent)

                    Button("本轮全部允许") {
                        store.resolveInterrupt(request, decision: .allowAlways)
                    }
                    .buttonStyle(.bordered)

                    Spacer()

                    Button("拒绝", role: .destructive) {
                        store.resolveInterrupt(request, decision: .deny)
                    }
                    .buttonStyle(.bordered)
                }
                if !request.suggestedPrefix.isEmpty {
                    Button("始终允许前缀 \(request.suggestedPrefix)") {
                        store.resolveInterrupt(request, decision: .allowPrefix, prefix: request.suggestedPrefix)
                    }
                    .buttonStyle(.bordered)
                }

            }
            .controlSize(.small)
        }
        .padding(14)
        .background(RoundedRectangle(cornerRadius: 10).fill(Color.orange.opacity(0.12)))
        .overlay(RoundedRectangle(cornerRadius: 10).stroke(Color.orange.opacity(0.45), lineWidth: 1))
    }
}
