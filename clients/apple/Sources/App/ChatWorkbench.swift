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
            if !store.isChatOnly, let goal = store.goalCondition { GoalBar(goal: goal) }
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
                && store.pendingInterrupts.isEmpty && !store.isRunningTurn && !store.submitting && store.compactStartedAt == nil && store.compactResult == nil
            {
                WelcomeView()
            } else if details {
                transcript.id(store.selectedSessionID)
            } else {
                compactProgressView.id(store.selectedSessionID)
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
        .task(id: "\(store.selectedEndpointID)/\(store.selectedSessionID)/\(store.isConnected)") {
            if store.isConnected { await store.loadBackgroundTasks() }
        }
        .onChange(of: store.selectedSessionID) { follow = true }
    }

    @ViewBuilder private var agentCards: some View {
        let runningSubagents = store.backgroundTasks.filter { $0.kind == "subagent" && $0.status == "running" }.count
        if runningSubagents > 0 {
            HStack(spacing: 8) {
                ProgressView().controlSize(.small)
                Text("正在运行 \(runningSubagents) 个子任务")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                Spacer()
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .background(Color.secondary.opacity(0.08), in: RoundedRectangle(cornerRadius: 10))
        }
        ForEach(store.backgroundTasks.filter {
            $0.kind == "acp"
                && ($0.status == "running" || $0.runId == store.backgroundTasks.first?.runId)
        }) { BackgroundTaskCard(task: $0) }
    }

    private var compactReceipt: some View {
        let duration = store.compactDuration.map { "（\($0)）" } ?? ""
        return Label("上下文压缩完成" + duration, systemImage: "checkmark.circle")
            .font(.callout).foregroundStyle(.secondary)
            .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder private var runProgress: some View {
        if let result = store.compactResult {
            Text(result)
                .font(.callout).foregroundStyle(.secondary)
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
        } else if let start = store.compactStartedAt {
            HStack(spacing: 8) {
                ProgressView().controlSize(.small)
                Text("正在压缩上下文…")
                TimelineView(.periodic(from: start, by: 1)) { tick in
                    Text(EndpointStore.durationText(since: start, to: tick.date))
                }
                Spacer()
            }
            .monospacedDigit().font(.callout).foregroundStyle(.secondary)

        } else if store.isRunningTurn || store.submitting {
            HStack(spacing: 10) {
                Text(
                    store.submitting
                        ? "正在提交…" : store.runStatusDetail.isEmpty ? store.runStatus.badgeText : store.runStatusDetail
                )
                .lineLimit(2)
                if let start = store.runStartedAt {
                    TimelineView(.periodic(from: start, by: 1)) { tick in
                        compactElapsedText(from: start, to: tick.date)
                    }
                }
                Spacer()
            }
            .monospacedDigit()
            .font(.callout)
            .foregroundStyle(.secondary)
        } else {
            if !store.goalUnverifiedReason.isEmpty && store.goalCondition == nil {
                HStack(spacing: 8) {
                    Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                    Text(store.goalUnverifiedReason)
                        .font(.callout)
                        .foregroundStyle(.primary)
                        .textSelection(.enabled)
                    Spacer()
                }
                .padding(10)
                .background(Color.orange.opacity(0.10), in: RoundedRectangle(cornerRadius: 10))
            }
            if let pauseText = store.resumablePauseText {
                PauseNoticeRow(
                    text: pauseText,
                    date: store.runEndedAt,
                    onContinue: { store.continueRun() }
                )
            } else if store.runStatus == .paused {
                PauseNoticeRow(
                    text: store.pauseDetail.isEmpty ? "任务已暂停" : store.pauseDetail,
                    date: store.runEndedAt,
                    onContinue: nil
                )
            }
        }
    }

    /// Compact conversation view (精简显示), aligned 1:1 with HarnessStudio's progressView:
    /// shows only user prompt bubbles, completed final replies, round/elapsed timer, todo checklist,
    /// and pending approvals — hiding intermediate tool calls, tool results, and thinking blocks.
    private var compactProgressView: some View {
        let messages = store.activeSessionDetail?.messages ?? []
        let requests = messages.indices.filter { messages[$0].isTaskAnchor }
        let latestID = requests.last.map { messages[$0].id }
        let todos = store.activeSessionDetail?.todos ?? []
        let running = store.isRunningTurn || store.submitting

        return ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: 14) {
                    ForEach(requests.indices, id: \.self) { turn in
                        let request = messages[requests[turn]]
                        compactRequestBubble(request).id(request.id)
                        if request.isCompactSummary { compactReceipt }
                        if turn + 1 < requests.count {
                            let endIdx = requests[turn + 1] - 1
                            if endIdx > requests[turn] {
                                let reply = messages[endIdx]
                                if reply.role == "assistant", !reply.hasToolUse, !reply.plainText.isEmpty {
                                    compactAssistantReply(reply.plainText)
                                }
                            }
                        }
                    }

                    agentCards
                    if !todos.isEmpty {
                        let doneCount = todos.filter { $0.status == .completed }.count
                        VStack(alignment: .leading, spacing: 6) {
                            Text("已完成 \(doneCount) / \(todos.count) 步")
                                .font(.callout.weight(.medium))
                                .foregroundStyle(.secondary)
                            ForEach(Array(todos.enumerated()), id: \.element.id) { index, item in
                                let done = item.status == .completed
                                let current = item.status == .inProgress
                                HStack(alignment: .top, spacing: 8) {
                                    Group {
                                        if done {
                                            Image(systemName: "checkmark.circle")
                                                .foregroundStyle(Color.primary.opacity(0.75))
                                        } else if current {
                                            FourDotSpinner(size: 14, animated: running)
                                        } else {
                                            Image(systemName: "circle")
                                                .foregroundStyle(Color.secondary)
                                        }
                                    }
                                    .frame(width: 15, height: 15)
                                    .padding(.top, 1)
                                    Text("第 \(index + 1) 步　\(item.content)")
                                        .foregroundStyle(done ? Color.secondary : Color.primary)
                                        .textSelection(.enabled)
                                    if current && !running {
                                        Text("停在此步")
                                            .font(.caption)
                                            .foregroundStyle(.secondary)
                                    }
                                }
                            }
                        }
                    }

                    if !running, let reply = messages.last, reply.role == "assistant",
                       !reply.hasToolUse, !reply.plainText.isEmpty
                    {
                        compactAssistantReply(reply.plainText)
                    }

                    runProgress
                    ForEach(store.pendingInterrupts) { ApprovalCardView(request: $0) }
                    Color.clear.frame(height: 1).id("compact-end")
                }
                .padding(20)
                .frame(maxWidth: 880, alignment: .leading)
                .frame(maxWidth: .infinity)
            }
            .onChange(of: store.compactStartedAt) { proxy.scrollTo("compact-end", anchor: .bottom) }
            .onChange(of: store.compactResult) {
                if store.compactResult != nil { proxy.scrollTo("compact-end", anchor: .bottom) }
            }
            .onChange(of: latestID, initial: true) { _, id in
                if let id { proxy.scrollTo(id, anchor: .top) }
            }
            .onChange(of: store.pendingInterrupts.count) {
                if !store.pendingInterrupts.isEmpty { proxy.scrollTo("compact-end", anchor: .bottom) }
            }
            .onChange(of: store.runStatus) {
                if store.runStatus == .paused || store.canContinueRun {
                    proxy.scrollTo("compact-end", anchor: .bottom)
                }
            }
        }
    }

    private func compactRequestBubble(_ message: ChatMessageDTO) -> some View {
        let text = message.taskRequestText
        let images = message.blocks.compactMap(\.image)
        return VStack(alignment: .trailing, spacing: 6) {
            if !text.isEmpty {
                Text(text)
                    .textSelection(.enabled)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .background(Color.accentColor.opacity(0.14), in: RoundedRectangle(cornerRadius: 12))
            }
            ForEach(Array(images.enumerated()), id: \.offset) { _, img in
                if let data = img.inlineBytes, let nsImg = NSImage(data: data) {
                    Image(nsImage: nsImg)
                        .resizable()
                        .aspectRatio(contentMode: .fit)
                        .frame(maxWidth: 180, maxHeight: 140)
                        .clipShape(RoundedRectangle(cornerRadius: 8))
                }
            }
        }
        .padding(.leading, 40)
        .frame(maxWidth: .infinity, alignment: .trailing)
    }

    private func compactAssistantReply(_ text: String) -> some View {
        Text((try? AttributedString(markdown: text, options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace))) ?? AttributedString(text))
            .textSelection(.enabled)
            .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func compactElapsedText(from start: Date, to end: Date) -> some View {
        let seconds = max(0, Int(end.timeIntervalSince(start)))
        return Text("耗时 " + String(format: "%02d:%02d:%02d", seconds / 3600, seconds / 60 % 60, seconds % 60))
    }

    private var transcript: some View {
        GeometryReader { viewport in
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 18) {
                        ForEach(store.activeSessionDetail?.messages ?? []) { message in
                            MessageBubbleView(message: message, details: details)
                            if message.isCompactSummary { compactReceipt }
                        }
                        if let draft = store.liveDraft { LiveDraftBubbleView(draft: draft) }
                        agentCards
                        runProgress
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
                .onChange(of: store.compactStartedAt) {
                    if follow { proxy.scrollTo("end", anchor: .bottom) }
                }
                .onChange(of: store.compactResult) {
                    if follow { proxy.scrollTo("end", anchor: .bottom) }
                }
                .onChange(of: store.liveDraft?.text) {
                    if follow { proxy.scrollTo("end", anchor: .bottom) }
                }
                .onChange(of: store.pendingInterrupts.count) {
                    if !store.pendingInterrupts.isEmpty { proxy.scrollTo("end", anchor: .bottom) }
                }
                .onChange(of: store.runStatus) {
                    if follow && (store.runStatus == .paused || store.canContinueRun) {
                        proxy.scrollTo("end", anchor: .bottom)
                    }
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
                        VStack(alignment: .leading, spacing: 6) {
                            ScrollView(.horizontal) {
                                Text(tr.content)
                                    .font(.caption2.monospaced())
                                    .textSelection(.enabled)
                                    .padding(.top, 4)
                            }
                            if !tr.images.isEmpty {
                                HStack(spacing: 8) {
                                    ForEach(Array(tr.images.enumerated()), id: \.offset) { _, img in
                                        AttachmentThumb(data: img.inlineBytes, side: 120)
                                    }
                                }
                            }
                        }
                    } label: {
                        HStack(spacing: 6) {
                            Image(systemName: tr.isError ? "xmark.octagon.fill" : "checkmark.circle.fill")
                                .foregroundStyle(tr.isError ? .red : .green)
                            if tr.isError {
                                Text("错误")
                                    .font(.caption2.weight(.semibold))
                                    .padding(.horizontal, 5).padding(.vertical, 1)
                                    .background(Color.red.opacity(0.16), in: Capsule())
                                    .foregroundStyle(.red)
                            }
                            if !tr.images.isEmpty {
                                Text("\(tr.images.count) 张图片")
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                            }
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

struct ApprovalCardView: View {
    @EnvironmentObject private var store: EndpointStore
    let request: InterruptRequestDTO
    @State private var denyFeedback = ""
    @State private var showRawInput = false

    private var isDoomLoop: Bool { request.toolName == "doom_loop" }
    private var isBash: Bool { request.toolName == "bash" }
    private var isBrowserTakeover: Bool { request.isBrowserTakeover }
    private var isBrowserPayment: Bool { request.isBrowserPayment }

    private var parsedInput: [String: Any] {
        guard let data = request.inputJson.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            return [:]
        }
        return obj
    }

    private var bypassesSandbox: Bool {
        (parsedInput["bypass_sandbox"] as? Bool) == true
    }

    private var conciseSummary: String {
        if let cmd = parsedInput["command"] as? String, !cmd.isEmpty {
            return cmd
        }
        if let path = parsedInput["path"] as? String, !path.isEmpty {
            return path
        }
        if let name = parsedInput["name"] as? String, !name.isEmpty {
            return name
        }
        return request.inputJson
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 6) {
                Image(systemName: isDoomLoop ? "arrow.triangle.2.circlepath.circle.fill" : "hand.raised.fill")
                    .foregroundStyle(.orange)
                if request.agentName == "subagent" {
                    Text("子智能体")
                        .font(.caption2.weight(.semibold))
                        .padding(.horizontal, 6).padding(.vertical, 2)
                        .background(Color.purple.opacity(0.15), in: Capsule())
                        .foregroundStyle(.purple)
                }
                Text(isBrowserTakeover
                     ? "浏览器人工接管 · 等待你操作"
                     : (isBrowserPayment
                        ? "浏览器支付/下单确认"
                        : (isDoomLoop ? "死循环保护 · 疑似重复空转" : "需要审批 · \(request.toolName)")))
                    .font(.subheadline.weight(.bold))
                if bypassesSandbox {
                    Text("脱离沙箱")
                        .font(.caption2.weight(.semibold))
                        .padding(.horizontal, 6).padding(.vertical, 2)
                        .background(Color.red.opacity(0.15), in: Capsule())
                        .foregroundStyle(.red)
                }
                Spacer()
            }
            if !request.reason.isEmpty {
                Text(request.reason)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            Text(conciseSummary)
                .font(.caption.monospaced())
                .padding(8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(RoundedRectangle(cornerRadius: 6).fill(Color.black.opacity(0.05)))
                .textSelection(.enabled)

            if conciseSummary != request.inputJson {
                DisclosureGroup("完整参数 JSON", isExpanded: $showRawInput) {
                    Text(request.inputJson)
                        .font(.caption2.monospaced())
                        .foregroundStyle(.secondary)
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .font(.caption2)
            }

            VStack(alignment: .leading, spacing: 8) {
                if isBrowserTakeover {
                    HStack(spacing: 8) {
                        Button("打开接管窗口") {
                            store.openBrowserFloatManually()
                        }
                        .buttonStyle(.borderedProminent)
                        .tint(.orange)

                        Button("完成，交还给 AI") {
                            store.setBrowserController(.ai)
                        }
                        .buttonStyle(.bordered)
                        Spacer()
                    }
                } else {
                    HStack(spacing: 6) {
                        Button(isDoomLoop ? "继续执行" : "允许一次") {
                            store.resolveInterrupt(request, decision: .allowOnce)
                        }
                        .buttonStyle(.borderedProminent)

                        if isDoomLoop {
                            Button("本轮不再提示") {
                                store.resolveInterrupt(request, decision: .allowForRun)
                            }
                            .buttonStyle(.bordered)
                        } else if !isBash && !isBrowserPayment {
                            Button("本轮允许") {
                                store.resolveInterrupt(request, decision: .allowForRun)
                            }
                            .buttonStyle(.bordered)

                            Button("本会话允许") {
                                store.resolveInterrupt(request, decision: .allowForSession)
                            }
                            .buttonStyle(.bordered)
                        }
                        Spacer()
                    }
                }

                if !request.suggestedPrefix.isEmpty {
                    HStack(spacing: 6) {
                        Button("本会话允许前缀「\(request.suggestedPrefix)」") {
                            store.resolveInterrupt(request, decision: .allowPrefixSession, prefix: request.suggestedPrefix)
                        }
                        .buttonStyle(.bordered)

                        if store.currentProject != nil {
                            Button("保存为项目规则") {
                                store.resolveInterrupt(request, decision: .allowPrefixRule, prefix: request.suggestedPrefix)
                            }
                            .buttonStyle(.bordered)
                        }
                    }
                }

                HStack(spacing: 6) {
                    TextField("拒绝理由或替代指导（可选，将反馈给模型）", text: $denyFeedback)
                        .textFieldStyle(.roundedBorder)
                        .font(.caption)
                    Button(isDoomLoop ? "暂停任务" : "拒绝", role: .destructive) {
                        store.resolveInterrupt(request, decision: .deny, feedback: denyFeedback)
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

private struct PauseNoticeRow: View {
    let text: String
    let date: Date?
    let onContinue: (() -> Void)?

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "pause.circle.fill")
                .foregroundStyle(.orange)
            Text(text)
                .font(.callout)
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
            if let onContinue {
                Button("继续运行", action: onContinue)
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                    .accessibilityIdentifier("continue-paused-run-button")
            }
            Spacer()
            if let date {
                Text(date, format: .dateTime.hour().minute().second())
                    .font(.caption2)
                    .foregroundStyle(.tertiary)
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 9)
        .background(Color.orange.opacity(0.09), in: RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(Color.orange.opacity(0.28), lineWidth: 1))
    }
}

/// 2×2 四圆点顺时针灰度渐变旋转动画，用于正在执行的步骤与运行中会话指示。
struct FourDotSpinner: View {
    var size: CGFloat = 14
    var animated: Bool = true

    private static let interval: TimeInterval = 0.22
    // 顺时针顺序：左上(0)、右上(1)、右下(2)、左下(3)
    private static let opacities: [Double] = [0.95, 0.58, 0.34, 0.16]

    var body: some View {
        if animated {
            TimelineView(.periodic(from: .now, by: Self.interval)) { context in
                let step = Int(floor(context.date.timeIntervalSinceReferenceDate / Self.interval))
                dotGrid(step: step)
            }
        } else {
            dotGrid(step: 3)
        }
    }

    private func dotGrid(step: Int) -> some View {
        let dotSize = size * 0.34
        let gap = size * 0.15
        return VStack(spacing: gap) {
            HStack(spacing: gap) {
                dot(index: 0, step: step, diameter: dotSize)
                dot(index: 1, step: step, diameter: dotSize)
            }
            HStack(spacing: gap) {
                dot(index: 3, step: step, diameter: dotSize)
                dot(index: 2, step: step, diameter: dotSize)
            }
        }
        .frame(width: size, height: size)
        .animation(.easeInOut(duration: 0.18), value: step)
        .accessibilityHidden(true)
    }

    private func dot(index: Int, step: Int, diameter: CGFloat) -> some View {
        let trail = ((step - index) % 4 + 4) % 4
        return Circle()
            .fill(Color.primary.opacity(Self.opacities[trail]))
            .frame(width: diameter, height: diameter)
    }
}
