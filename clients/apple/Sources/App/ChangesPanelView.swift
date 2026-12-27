import SwiftUI

enum ChangesSubtab: String, CaseIterable, Identifiable {
    case session
    case checkpoints
    case git

    var id: String { rawValue }
    var title: String {
        switch self {
        case .session: return "本次改动"
        case .checkpoints: return "检查点"
        case .git: return "Git"
        }
    }
}

struct ChangesPanelView: View {
    @EnvironmentObject private var store: EndpointStore
    @AppStorage("inspector.changes.subtab") private var subtabRaw: String = ChangesSubtab.session.rawValue

    private var subtab: Binding<ChangesSubtab> {
        Binding(
            get: { ChangesSubtab(rawValue: subtabRaw) ?? .session },
            set: { subtabRaw = $0.rawValue }
        )
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Picker("", selection: subtab) {
                ForEach(ChangesSubtab.allCases) { item in
                    Text(item.title).tag(item)
                }
            }
            .pickerStyle(.segmented)
            .labelsHidden()

            switch subtab.wrappedValue {
            case .session:
                SessionChangesSubtab()
            case .checkpoints:
                CheckpointsSubtab()
            case .git:
                GitRepositorySubtab()
            }
        }
        .task(id: "\(store.selectedEndpointID)/\(store.selectedSessionID)/\(store.activeSessionDetail?.fileChanges.count ?? 0)/\(store.activeSessionDetail?.checkpointCount ?? 0)") {
            await store.refreshCheckpoints()
        }
    }
}

// MARK: - Subtab 1: Session Net Changes (F01 + F03)

private struct SessionChangesSubtab: View {
    @EnvironmentObject private var store: EndpointStore
    @State private var expandedPaths: Set<String> = []
    @State private var diffsByPath: [String: [FileUnifiedDiffDTO]] = [:]
    @State private var confirmRevertAll = false
    @State private var actionBusy = false
    @State private var bannerText: String?
    @State private var bannerIsError = false

    private var busy: Bool { store.isRunningTurn || actionBusy || !store.isChangesSyncedForCurrentSession }

    var body: some View {
        let items = store.sessionChanges
        let fallbackChanges = items.isEmpty ? deduplicatedFallbackChanges() : []
        let totalAdded = items.reduce(Int32(0)) { $0 + $1.addedLines }
        let totalRemoved = items.reduce(Int32(0)) { $0 + $1.removedLines }

        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                let count = !items.isEmpty ? items.count : fallbackChanges.count
                Text("共 \(count) 个文件")
                    .font(.subheadline.weight(.semibold))
                if !items.isEmpty {
                    DiffStatBadge(added: totalAdded, removed: totalRemoved)
                }
                Spacer()
                if actionBusy {
                    ProgressView().controlSize(.small)
                }
                if !items.isEmpty {
                    Button("全部还原…", role: .destructive) {
                        confirmRevertAll = true
                    }
                    .controlSize(.small)
                    .disabled(busy)
                }
            }

            if let loadErr = store.changesLoadError {
                ChangesBanner(text: "加载会话变更失败：\(loadErr)", isError: true) {
                    Task { await store.refreshCheckpoints() }
                }
            }
            if let bannerText {
                ChangesBanner(text: bannerText, isError: bannerIsError) {
                    self.bannerText = nil
                }
            }

            if items.isEmpty && fallbackChanges.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    Text("当前会话暂无文件改动")
                        .font(.callout.weight(.medium))
                        .foregroundStyle(.secondary)
                    Text("智能体通过 write_file、edit_file 或前台 bash 修改的工作区文件会自动记录原始基线，并在此展示行级 Diff 与单文件还原按钮。")
                        .font(.caption)
                        .foregroundStyle(.tertiary)
                }
                .padding(.vertical, 8)
            }

            ForEach(items) { item in
                let isExpanded = expandedPaths.contains(item.relativePath)
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 6) {
                        Button {
                            togglePath(item.relativePath)
                        } label: {
                            HStack(spacing: 6) {
                                Image(systemName: isExpanded ? "chevron.down" : "chevron.right")
                                    .font(.caption2.weight(.semibold))
                                    .foregroundStyle(.secondary)
                                    .frame(width: 10)
                                ChangeKindPill(kind: item.changeKind)
                                Text(item.relativePath)
                                    .font(.callout.monospaced())
                                    .lineLimit(1)
                                    .truncationMode(.middle)
                                if item.touchCount > 1 {
                                    Text("×\(item.touchCount)")
                                        .font(.caption2.monospaced())
                                        .foregroundStyle(.secondary)
                                }
                                Spacer(minLength: 4)
                                DiffStatBadge(added: item.addedLines, removed: item.removedLines)
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)

                        Button("还原") {
                            revertSingle(item.relativePath)
                        }
                        .controlSize(.mini)
                        .disabled(busy)
                        .help("还原此文件到本会话修改前的状态（自动保存备份快照）")
                    }

                    if isExpanded {
                        if let diffs = diffsByPath[item.relativePath] {
                            ForEach(diffs) { d in
                                UnifiedDiffCodeView(diff: d)
                            }
                        } else {
                            HStack(spacing: 6) {
                                ProgressView().controlSize(.small)
                                Text("正在加载 Diff…").font(.caption).foregroundStyle(.secondary)
                            }
                        }
                    }
                }
                .padding(8)
                .background(RoundedRectangle(cornerRadius: 8).fill(Color.secondary.opacity(0.07)))
            }

            // Fallback when checkpoints were disabled during the run: show deduplicated tool diffs without raw Git patch.
            ForEach(fallbackChanges) { ch in
                DisclosureGroup {
                    RawDiffTextView(text: ch.unifiedDiff)
                } label: {
                    HStack(spacing: 6) {
                        ChangeKindPill(kind: ch.changeKind)
                        Text(ch.path)
                            .font(.callout.monospaced())
                            .lineLimit(1)
                            .truncationMode(.middle)
                        Spacer()
                        Text(ch.toolName)
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                        DiffStatBadge(added: ch.addedLines, removed: ch.removedLines)
                    }
                }
                .padding(8)
                .background(RoundedRectangle(cornerRadius: 8).fill(Color.secondary.opacity(0.07)))
            }
        }
        .alert("还原当前会话的全部改动？", isPresented: $confirmRevertAll) {
            Button("取消", role: .cancel) {}
            Button("全部还原", role: .destructive) {
                revertAll()
            }
        } message: {
            Text("将把当前会话涉及的 \(items.count) 个文件恢复到修改前的状态，并更新会话工作区快照。系统会自动生成一份「回滚前备份」检查点。")
        }
    }

    private func deduplicatedFallbackChanges() -> [FileChangeDiffDTO] {
        let all = store.activeSessionDetail?.fileChanges ?? []
        var latestByPath: [String: FileChangeDiffDTO] = [:]
        for ch in all {
            latestByPath[ch.path] = ch
        }
        return latestByPath.values.sorted { $0.path < $1.path }
    }

    private func togglePath(_ path: String) {
        if expandedPaths.contains(path) {
            expandedPaths.remove(path)
            return
        }
        expandedPaths.insert(path)
        Task {
            if let diffs = try? await store.loadCheckpointDiff(relativePath: path) {
                diffsByPath[path] = diffs
            }
        }
    }

    private func revertSingle(_ path: String) {
        actionBusy = true
        Task {
            defer { actionBusy = false }
            do {
                let res = try await store.revertSessionFiles(paths: [path], revertAll: false)
                expandedPaths.remove(path)
                diffsByPath.removeValue(forKey: path)
                let bak = res.backupCheckpointId.isEmpty ? "" : "（已自动备份 \(res.backupCheckpointId)）"
                setBanner("已还原 \(path)\(bak)", isError: false)
            } catch {
                setBanner(error.localizedDescription, isError: true)
            }
        }
    }

    private func revertAll() {
        actionBusy = true
        Task {
            defer { actionBusy = false }
            do {
                let res = try await store.revertSessionFiles(revertAll: true)
                expandedPaths.removeAll()
                diffsByPath.removeAll()
                let total = res.restoredFiles.count + res.deletedFiles.count
                setBanner("已还原 \(total) 个文件（可在「检查点」恢复回滚前备份）", isError: false)
            } catch {
                setBanner(error.localizedDescription, isError: true)
            }
        }
    }

    private func setBanner(_ text: String, isError: Bool) {
        bannerText = text
        bannerIsError = isError
    }
}

// MARK: - Subtab 2: Checkpoints Timeline & Rewind (F02 + F03)

private struct CheckpointsSubtab: View {
    @EnvironmentObject private var store: EndpointStore
    @AppStorage("checkpoints.rewindMessages") private var rewindMessages = false
    @State private var manualTitle = ""
    @State private var expandedIDs: Set<String> = []
    @State private var diffsByCP: [String: [FileUnifiedDiffDTO]] = [:]
    @State private var pendingRestore: CheckpointRecordDTO?
    @State private var compareFromID: String = ""
    @State private var compareToID: String = ""
    @State private var comparisonDiffs: [FileUnifiedDiffDTO]?
    @State private var actionBusy = false
    @State private var bannerText: String?
    @State private var bannerIsError = false

    private var busy: Bool { store.isRunningTurn || actionBusy || !store.isChangesSyncedForCurrentSession }

    var body: some View {
        let records = store.checkpoints
        VStack(alignment: .leading, spacing: 10) {
            Toggle("自动记录工具改动检查点", isOn: $store.checkpointsEnabled)
                .font(.callout)

            Toggle("回滚检查点时同步回退对话消息到对应轮次", isOn: $rewindMessages)
                .font(.caption)
                .foregroundStyle(.secondary)

            HStack(spacing: 6) {
                TextField("手动检查点备注（可选）", text: $manualTitle)
                    .textFieldStyle(.roundedBorder)
                Button("创建快照") {
                    createManual()
                }
                .disabled(busy)
            }

            if let loadErr = store.changesLoadError {
                ChangesBanner(text: "加载检查点失败：\(loadErr)", isError: true) {
                    Task { await store.refreshCheckpoints() }
                }
            }
            if let bannerText {
                ChangesBanner(text: bannerText, isError: bannerIsError) {
                    self.bannerText = nil
                }
            }

            let mb = max(1, store.checkpointMaxFileBytes / (1024 * 1024))
            Text("排除范围：\(store.checkpointExcludedDirs.prefix(6).joined(separator: ", ")) 等；单文件上限 \(mb) MiB，最多扫描 \(store.checkpointMaxScanFiles) 个文件。快照由控制端持久化，节点清理后仍可列举与对比。")
                .font(.caption2)
                .foregroundStyle(.tertiary)

            if records.count >= 2 {
                DisclosureGroup("比较两个检查点版本") {
                    VStack(alignment: .leading, spacing: 6) {
                        Picker("基准版本", selection: $compareFromID) {
                            Text("请选择…").tag("")
                            ForEach(records) { cp in
                                Text("\(cp.title) (\(cp.id))").tag(cp.id)
                            }
                        }
                        .controlSize(.small)
                        Picker("目标版本", selection: $compareToID) {
                            Text("请选择…").tag("")
                            ForEach(records) { cp in
                                Text("\(cp.title) (\(cp.id))").tag(cp.id)
                            }
                        }
                        .controlSize(.small)
                        Button("对比差异") {
                            compareVersions()
                        }
                        .controlSize(.small)
                        .disabled(compareFromID.isEmpty || compareToID.isEmpty || compareFromID == compareToID)

                        if let comparisonDiffs {
                            if comparisonDiffs.isEmpty {
                                Text("两个检查点之间无文件差异").font(.caption).foregroundStyle(.secondary)
                            } else {
                                ForEach(comparisonDiffs) { d in
                                    VStack(alignment: .leading, spacing: 4) {
                                        HStack(spacing: 6) {
                                            ChangeKindPill(kind: d.changeKind)
                                            Text(d.path).font(.caption.monospaced()).lineLimit(1)
                                            Spacer()
                                            DiffStatBadge(added: d.addedLines, removed: d.removedLines)
                                        }
                                        UnifiedDiffCodeView(diff: d)
                                    }
                                }
                            }
                        }
                    }
                    .padding(.top, 4)
                }
                .font(.caption.weight(.medium))
            }

            Divider()

            if records.isEmpty {
                Text("暂无检查点。每次 write_file、edit_file 或修改文件的前台 bash 执行前都会自动保存快照，也可点击上方「创建快照」手动打点。")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .padding(.vertical, 6)
            }

            ForEach(records) { cp in
                let isExpanded = expandedIDs.contains(cp.id)
                VStack(alignment: .leading, spacing: 6) {
                    HStack(alignment: .top, spacing: 8) {
                        Image(systemName: icon(for: cp))
                            .foregroundStyle(iconColor(for: cp))
                            .frame(width: 16)
                            .padding(.top, 2)

                        VStack(alignment: .leading, spacing: 3) {
                            HStack(spacing: 6) {
                                Text(cp.title)
                                    .font(.callout.weight(.semibold))
                                    .lineLimit(1)
                                Text(cp.kind.label)
                                    .font(.caption2)
                                    .padding(.horizontal, 5)
                                    .padding(.vertical, 1)
                                    .background(Capsule().fill(iconColor(for: cp).opacity(0.14)))
                                    .foregroundStyle(iconColor(for: cp))
                            }
                            HStack(spacing: 8) {
                                Text(cp.createdDate, format: .dateTime.month().day().hour().minute().second())
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                                if !cp.agentName.isEmpty {
                                    Text(cp.agentName)
                                        .font(.caption2.monospaced())
                                        .foregroundStyle(.secondary)
                                }
                                if let anchor = cp.anchorMessageCount {
                                    Text("锚点 #\(anchor)")
                                        .font(.caption2)
                                        .foregroundStyle(.tertiary)
                                }
                            }
                            HStack(spacing: 8) {
                                if !cp.changes.isEmpty {
                                    Text("\(cp.changes.count) 个文件")
                                        .font(.caption2)
                                        .foregroundStyle(.secondary)
                                    if cp.kind == .tool {
                                        DiffStatBadge(added: cp.totalAddedLines, removed: cp.totalRemovedLines)
                                    }
                                } else if !cp.workspaceSnapshot.isEmpty {
                                    Text("已快照 \(cp.workspaceSnapshot.count) 个工作区文件")
                                        .font(.caption2)
                                        .foregroundStyle(.secondary)
                                }
                            }
                        }

                        Spacer(minLength: 4)

                        if cp.readOnly {
                            Text("历史工作区 · 只读").font(.caption).foregroundStyle(.secondary)
                        } else if cp.kind == .autoBackup {
                            Button("恢复备份") {
                                performRestore(cp)
                            }
                            .controlSize(.small)
                            .disabled(busy)
                        } else {
                            Button(cp.kind == .manual ? "恢复到此快照…" : "回滚到此步前…") {
                                pendingRestore = cp
                            }
                            .controlSize(.small)
                            .disabled(busy)
                        }
                    }
                    .contentShape(Rectangle())
                    .onTapGesture {
                        guard !cp.changes.isEmpty else { return }
                        toggleExpand(cp.id)
                    }

                    if isExpanded && !cp.changes.isEmpty {
                        if let diffs = diffsByCP[cp.id] {
                            ForEach(diffs) { d in
                                VStack(alignment: .leading, spacing: 4) {
                                    HStack(spacing: 6) {
                                        ChangeKindPill(kind: d.changeKind)
                                        Text(d.path)
                                            .font(.caption.monospaced())
                                            .lineLimit(1)
                                        Spacer()
                                        DiffStatBadge(added: d.addedLines, removed: d.removedLines)
                                    }
                                    if cp.kind == .tool {
                                        UnifiedDiffCodeView(diff: d)
                                    }
                                }
                                .padding(.top, 4)
                            }
                        } else {
                            HStack(spacing: 6) {
                                ProgressView().controlSize(.small)
                                Text("正在加载快照差异…").font(.caption).foregroundStyle(.secondary)
                            }
                        }
                    }
                }
                .padding(8)
                .background(RoundedRectangle(cornerRadius: 8).fill(Color.secondary.opacity(0.07)))
            }
        }
        .alert(
            pendingRestore?.kind == .manual ? "恢复到该手动快照？" : "回滚到此检查点之前？",
            isPresented: Binding(get: { pendingRestore != nil }, set: { if !$0 { pendingRestore = nil } })
        ) {
            Button("取消", role: .cancel) { pendingRestore = nil }
            Button("确认回滚", role: .destructive) {
                if let target = pendingRestore {
                    pendingRestore = nil
                    performRestore(target)
                }
            }
        } message: {
            if let target = pendingRestore {
                let msgExtra = (rewindMessages && target.anchorMessageCount != nil)
                    ? "同时会将当前会话消息截断到该步所在轮次之前并修复工具配对。"
                    : "当前对话消息将保留不变。"
                Text("将回退「\(target.title)」及之后的文件改动（回滚前会自动保存一份备份快照）。\(msgExtra)")
            }
        }
    }

    private func createManual() {
        let title = manualTitle
        actionBusy = true
        Task {
            defer { actionBusy = false }
            do {
                let cp = try await store.createManualCheckpoint(title: title)
                manualTitle = ""
                setBanner("已创建手动快照「\(cp.title)」", isError: false)
            } catch {
                setBanner(error.localizedDescription, isError: true)
            }
        }
    }

    private func toggleExpand(_ cpID: String) {
        if expandedIDs.contains(cpID) {
            expandedIDs.remove(cpID)
            return
        }
        expandedIDs.insert(cpID)
        Task {
            if let diffs = try? await store.loadCheckpointDiff(checkpointID: cpID) {
                diffsByCP[cpID] = diffs
            }
        }
    }

    private func compareVersions() {
        Task {
            do {
                comparisonDiffs = try await store.loadCheckpointDiff(
                    checkpointID: compareFromID,
                    compareToCheckpointID: compareToID
                )
            } catch {
                setBanner(error.localizedDescription, isError: true)
            }
        }
    }

    private func performRestore(_ cp: CheckpointRecordDTO) {
        actionBusy = true
        Task {
            defer { actionBusy = false }
            do {
                let shouldRewind = rewindMessages && cp.kind != .autoBackup
                let res = try await store.restoreCheckpoint(id: cp.id, rewindMessages: shouldRewind)
                var parts: [String] = []
                if !res.restoredFiles.isEmpty { parts.append("还原 \(res.restoredFiles.count) 个文件") }
                if !res.deletedFiles.isEmpty { parts.append("移除 \(res.deletedFiles.count) 个新增文件") }
                if res.messagesRewound { parts.append("消息已回退至 \(res.messageCount) 条") }
                let detail = parts.isEmpty ? "文件无变化" : parts.joined(separator: "，")
                setBanner("已回滚「\(cp.title)」：\(detail)", isError: false)
            } catch {
                setBanner(error.localizedDescription, isError: true)
            }
        }
    }

    private func setBanner(_ text: String, isError: Bool) {
        bannerText = text
        bannerIsError = isError
    }

    private func icon(for cp: CheckpointRecordDTO) -> String {
        switch cp.kind {
        case .manual: return "bookmark.fill"
        case .autoBackup: return "arrow.uturn.backward.circle.fill"
        case .tool, .unspecified:
            return cp.toolName == "bash" ? "terminal" : "square.and.pencil"
        }
    }

    private func iconColor(for cp: CheckpointRecordDTO) -> Color {
        switch cp.kind {
        case .manual: return .purple
        case .autoBackup: return .orange
        case .tool, .unspecified: return .accentColor
        }
    }
}

// MARK: - Subtab 3: User-Facing Git Operations (F04)

private struct GitRepositorySubtab: View {
    @EnvironmentObject private var store: EndpointStore
    @State private var loading = false
    @State private var actionBusy = false
    @State private var commitMessage = ""
    @State private var bannerMessage: String?
    @State private var bannerIsError = false
    @State private var expandedFileIDs: Set<String> = []
    @State private var fileDiffs: [String: [FileUnifiedDiffDTO]] = [:]
    @State private var expandedCommitHash: String?
    @State private var commitDiffs: [String: [FileUnifiedDiffDTO]] = [:]
    @State private var pendingDiscard: GitFileItemDTO?

    private var status: GitWorkspaceStatusDTO { store.gitStatus ?? GitWorkspaceStatusDTO() }
    private var busy: Bool { store.isRunningTurn || actionBusy || !store.isGitStatusSyncedForCurrentSession }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if !status.isRepo && !loading {
                VStack(alignment: .leading, spacing: 10) {
                    Text("当前工作区尚未初始化 Git 仓库")
                        .font(.callout.weight(.semibold))
                    Text("你仍可在「本次改动」和「检查点」审阅文件 Diff 与回滚；如需分支、暂存与提交管理，可在此初始化 Git 仓库。")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    if let bannerMessage {
                        ChangesBanner(text: bannerMessage, isError: bannerIsError) {
                            self.bannerMessage = nil
                        }
                    }
                    HStack {
                        Button("初始化 Git 仓库 (git init)") {
                            runAction {
                                let res = try await store.runGitAction(.initRepo)
                                setBanner(res.message.isEmpty ? "已初始化 Git 仓库" : res.message, isError: false)
                            }
                        }
                        .disabled(busy)
                        Button("刷新") { Task { await refresh() } }
                            .disabled(loading)
                    }
                }
                .padding(10)
                .background(RoundedRectangle(cornerRadius: 8).fill(Color.secondary.opacity(0.07)))
            } else {
                gitHeaderBar
                deliveryStatusStrip
                commitComposer

                if let bannerMessage {
                    ChangesBanner(text: bannerMessage, isError: bannerIsError) {
                        self.bannerMessage = nil
                    }
                } else if !status.lastPushError.isEmpty {
                    ChangesBanner(text: "上次推送失败：\(status.lastPushError)", isError: true) {}
                }

                if status.staged.isEmpty && status.unstaged.isEmpty && !loading {
                    Text("工作树干净，没有未提交的更改")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .padding(.vertical, 4)
                }

                if !status.staged.isEmpty {
                    gitSectionHeader(title: "已暂存的更改 (\(status.staged.count))", actionTitle: "全部取消暂存") {
                        runAction {
                            _ = try await store.runGitAction(.unstage, all: true)
                            setBanner("已取消全部暂存", isError: false)
                        }
                    }
                    ForEach(status.staged) { item in
                        gitFileCard(item)
                    }
                }

                if !status.unstaged.isEmpty {
                    gitSectionHeader(title: "未暂存的更改 (\(status.unstaged.count))", actionTitle: "全部暂存") {
                        runAction {
                            _ = try await store.runGitAction(.stage, all: true)
                            setBanner("已暂存全部更改", isError: false)
                        }
                    }
                    ForEach(status.unstaged) { item in
                        gitFileCard(item)
                    }
                }

                if !status.recentCommits.isEmpty {
                    Divider()
                    DisclosureGroup("最近提交（\(status.recentCommits.count)）") {
                        VStack(alignment: .leading, spacing: 6) {
                            ForEach(status.recentCommits) { c in
                                commitRow(c)
                            }
                        }
                        .padding(.top, 6)
                    }
                    .font(.subheadline.weight(.semibold))
                }
            }
        }
        .task(id: "\(store.selectedEndpointID)/\(store.selectedSessionID)/\(store.activeSessionDetail?.latestDiffPatch.hashValue ?? 0)") {
            await refresh()
        }
        .alert(
            "放弃文件改动？",
            isPresented: Binding(get: { pendingDiscard != nil }, set: { if !$0 { pendingDiscard = nil } })
        ) {
            Button("取消", role: .cancel) { pendingDiscard = nil }
            Button("放弃改动", role: .destructive) {
                if let item = pendingDiscard {
                    pendingDiscard = nil
                    runAction {
                        let res = try await store.runGitAction(.discard, paths: [item.path])
                        let bak = res.backupCheckpointId.isEmpty ? "" : "（备份 \(res.backupCheckpointId)）"
                        setBanner("已放弃 \(item.path) 的改动\(bak)", isError: false)
                    }
                }
            }
        } message: {
            if let item = pendingDiscard {
                Text("将丢弃「\(item.path)」尚未暂存的修改。系统会自动在检查点中保存一份备份以防误删。")
            }
        }
    }

    private var gitHeaderBar: some View {
        HStack(spacing: 6) {
            HStack(spacing: 4) {
                Image(systemName: "arrow.triangle.branch")
                    .font(.caption.weight(.semibold))
                Text(status.branch.isEmpty ? "HEAD" : status.branch)
                    .font(.callout.monospaced().weight(.semibold))
                    .lineLimit(1)
                if status.ahead > 0 || status.behind > 0 {
                    Text("↑\(status.ahead) ↓\(status.behind)")
                        .font(.caption2.monospaced())
                        .foregroundStyle(.secondary)
                }
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 3)
            .background(Capsule().fill(Color.accentColor.opacity(0.14)))

            if loading || actionBusy {
                ProgressView().controlSize(.small)
            }
            Spacer()
            Button {
                Task { await refresh() }
            } label: {
                Image(systemName: "arrow.clockwise")
            }
            .controlSize(.small)
            .disabled(loading)
            .help("刷新 Git 状态")

            if !status.upstream.isEmpty {
                Button("拉取") {
                    runAction {
                        let res = try await store.runGitAction(.pull)
                        setBanner(res.message.isEmpty ? "已拉取最新提交" : res.message, isError: false)
                    }
                }
                .controlSize(.small)
                .disabled(busy)
            }

            Button("推送") {
                runAction {
                    let res = try await store.runGitAction(.push)
                    setBanner(res.message.isEmpty ? "推送成功" : res.message, isError: false)
                }
            }
            .controlSize(.small)
            .disabled(busy)
        }
    }

    private var deliveryStatusStrip: some View {
        HStack(spacing: 6) {
            let color = deliveryColor(status.deliveryState)
            Text(status.deliveryState.badgeText)
                .font(.caption2.weight(.semibold))
                .padding(.horizontal, 6)
                .padding(.vertical, 2)
                .background(Capsule().fill(color.opacity(0.15)))
                .foregroundStyle(color)
            if status.ahead > 0 {
                Text("\(status.ahead) 个本地提交尚未推送")
                    .font(.caption2)
                    .foregroundStyle(.orange)
            }
            Spacer()
            if !status.headSha.isEmpty {
                Text(String(status.headSha.prefix(7)))
                    .font(.caption2.monospaced())
                    .foregroundStyle(.tertiary)
            }
        }
    }

    private func deliveryColor(_ state: GitDeliveryStateDTO) -> Color {
        switch state {
        case .pushed, .clean: return .green
        case .committedUnpushed: return .orange
        case .uncommitted: return .blue
        case .notARepo, .unspecified: return .secondary
        }
    }

    private var commitComposer: some View {
        let trimmed = commitMessage.trimmingCharacters(in: .whitespacesAndNewlines)
        let hasStaged = !status.staged.isEmpty
        let hasUnstaged = !status.unstaged.isEmpty
        let buttonTitle: String = {
            if hasStaged { return "提交已暂存 (\(status.staged.count))" }
            if hasUnstaged { return "暂存全部并提交 (\(status.unstaged.count))" }
            return "提交"
        }()

        return VStack(alignment: .leading, spacing: 6) {
            TextField("提交说明（Commit Message）", text: $commitMessage)
                .textFieldStyle(.roundedBorder)
            HStack {
                Spacer()
                Button(buttonTitle) {
                    let msg = trimmed
                    runAction {
                        let res = try await store.runGitAction(
                            .commit,
                            commitMessage: msg,
                            stageAllIfEmpty: !hasStaged
                        )
                        commitMessage = ""
                        setBanner(res.message.isEmpty ? "提交成功（待推送）" : res.message, isError: false)
                    }
                }
                .controlSize(.small)
                .disabled(busy || trimmed.isEmpty || (!hasStaged && !hasUnstaged))
            }
        }
    }

    private func gitSectionHeader(title: String, actionTitle: String, action: @escaping () -> Void) -> some View {
        HStack {
            Text(title)
                .font(.caption.weight(.semibold))
                .foregroundStyle(.secondary)
            Spacer()
            Button(actionTitle, action: action)
                .font(.caption)
                .buttonStyle(.borderless)
                .disabled(busy)
        }
    }

    @ViewBuilder
    private func gitFileCard(_ item: GitFileItemDTO) -> some View {
        let isExpanded = expandedFileIDs.contains(item.id)
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                Button {
                    toggleFileDiff(item)
                } label: {
                    HStack(spacing: 6) {
                        Image(systemName: isExpanded ? "chevron.down" : "chevron.right")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(.secondary)
                            .frame(width: 10)
                        ChangeKindPill(kind: item.statusCode, labelOverride: item.badgeLabel)
                        Text(item.path)
                            .font(.callout.monospaced())
                            .lineLimit(1)
                            .truncationMode(.middle)
                        Spacer(minLength: 4)
                        if item.addedLines > 0 || item.removedLines > 0 {
                            DiffStatBadge(added: item.addedLines, removed: item.removedLines)
                        }
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)

                if item.staged {
                    Button {
                        runAction { _ = try await store.runGitAction(.unstage, paths: [item.path]) }
                    } label: {
                        Image(systemName: "minus.circle")
                    }
                    .buttonStyle(.borderless)
                    .disabled(busy)
                    .help("取消暂存")
                } else {
                    Button {
                        runAction { _ = try await store.runGitAction(.stage, paths: [item.path]) }
                    } label: {
                        Image(systemName: "plus.circle")
                    }
                    .buttonStyle(.borderless)
                    .disabled(busy)
                    .help("暂存此文件")

                    Button {
                        pendingDiscard = item
                    } label: {
                        Image(systemName: "arrow.uturn.backward")
                    }
                    .buttonStyle(.borderless)
                    .disabled(busy)
                    .help("放弃未暂存的修改（自动备份）")
                }
            }

            if isExpanded {
                if let diffs = fileDiffs[item.id] {
                    ForEach(diffs) { d in
                        UnifiedDiffCodeView(diff: d)
                    }
                } else {
                    HStack(spacing: 6) {
                        ProgressView().controlSize(.small)
                        Text("正在加载 Diff…").font(.caption).foregroundStyle(.secondary)
                    }
                }
            }
        }
        .padding(8)
        .background(RoundedRectangle(cornerRadius: 8).fill(Color.secondary.opacity(0.07)))
    }

    @ViewBuilder
    private func commitRow(_ c: GitCommitItemDTO) -> some View {
        let expanded = expandedCommitHash == c.hash
        VStack(alignment: .leading, spacing: 5) {
            Button {
                if expanded {
                    expandedCommitHash = nil
                } else {
                    expandedCommitHash = c.hash
                    if commitDiffs[c.hash] == nil {
                        let h = c.hash
                        Task {
                            if let res = try? await store.runGitAction(.commitDiff, commitHash: h) {
                                commitDiffs[h] = res.diffs
                            }
                        }
                    }
                }
            } label: {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Text(c.shortHash)
                        .font(.caption.monospaced().weight(.semibold))
                        .foregroundStyle(Color.accentColor)
                    if c.unpushed {
                        Text("未推送")
                            .font(.caption2)
                            .padding(.horizontal, 4)
                            .background(Capsule().fill(Color.orange.opacity(0.18)))
                            .foregroundStyle(.orange)
                    }
                    Text(c.subject)
                        .font(.caption)
                        .lineLimit(1)
                    Spacer(minLength: 4)
                    Text(c.relativeDate)
                        .font(.caption2)
                        .foregroundStyle(.tertiary)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            if expanded {
                if let diffs = commitDiffs[c.hash] {
                    if diffs.isEmpty {
                        Text("无文件差异").font(.caption2).foregroundStyle(.secondary)
                    }
                    ForEach(diffs) { d in
                        VStack(alignment: .leading, spacing: 3) {
                            HStack {
                                ChangeKindPill(kind: d.changeKind)
                                Text(d.path).font(.caption.monospaced()).lineLimit(1)
                                Spacer()
                                DiffStatBadge(added: d.addedLines, removed: d.removedLines)
                            }
                            UnifiedDiffCodeView(diff: d)
                        }
                    }
                } else {
                    ProgressView().controlSize(.small)
                }
            }
        }
        .padding(6)
        .background(RoundedRectangle(cornerRadius: 6).fill(Color.secondary.opacity(0.05)))
    }

    private func toggleFileDiff(_ item: GitFileItemDTO) {
        if expandedFileIDs.contains(item.id) {
            expandedFileIDs.remove(item.id)
            return
        }
        expandedFileIDs.insert(item.id)
        Task {
            if let res = try? await store.runGitAction(.diff, paths: [item.path], staged: item.staged) {
                fileDiffs[item.id] = res.diffs
            }
        }
    }

    private func runAction(_ work: @escaping () async throws -> Void) {
        actionBusy = true
        Task {
            defer { actionBusy = false }
            do {
                try await work()
                fileDiffs.removeAll()
                expandedFileIDs.removeAll()
            } catch {
                setBanner(error.localizedDescription, isError: true)
            }
        }
    }

    private func refresh() async {
        loading = true
        defer { loading = false }
        do {
            _ = try await store.refreshGitStatus()
        } catch {
            setBanner(error.localizedDescription, isError: true)
        }
    }

    private func setBanner(_ text: String, isError: Bool) {
        bannerMessage = text
        bannerIsError = isError
    }
}

// MARK: - Shared Diff & Badge Components

private struct ChangesBanner: View {
    let text: String
    let isError: Bool
    let dismiss: () -> Void

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: isError ? "exclamationmark.triangle.fill" : "checkmark.circle.fill")
            Text(text)
                .font(.caption)
                .textSelection(.enabled)
            Spacer()
            Button(action: dismiss) {
                Image(systemName: "xmark").font(.caption2)
            }
            .buttonStyle(.plain)
        }
        .foregroundStyle(isError ? Color.red : Color.green)
        .padding(8)
        .background(RoundedRectangle(cornerRadius: 7).fill((isError ? Color.red : Color.green).opacity(0.1)))
    }
}

private struct ChangeKindPill: View {
    let kind: String
    var labelOverride: String? = nil

    private var label: String {
        if let labelOverride { return labelOverride }
        switch kind.lowercased() {
        case "created", "added", "a": return "新增"
        case "deleted", "d": return "删除"
        case "renamed", "r": return "重命名"
        case "?": return "未跟踪"
        default: return "修改"
        }
    }

    private var color: Color {
        switch kind.lowercased() {
        case "created", "added", "a", "?": return .green
        case "deleted", "d": return .red
        case "renamed", "r": return .purple
        default: return .orange
        }
    }

    var body: some View {
        Text(label)
            .font(.caption2.weight(.semibold))
            .padding(.horizontal, 5)
            .padding(.vertical, 1)
            .background(RoundedRectangle(cornerRadius: 4).fill(color.opacity(0.15)))
            .foregroundStyle(color)
    }
}

private struct DiffStatBadge: View {
    let added: Int32
    let removed: Int32

    var body: some View {
        HStack(spacing: 4) {
            if added > 0 {
                Text("+\(added)")
                    .font(.caption2.monospaced().weight(.semibold))
                    .foregroundStyle(.green)
            }
            if removed > 0 {
                Text("-\(removed)")
                    .font(.caption2.monospaced().weight(.semibold))
                    .foregroundStyle(.red)
            }
        }
    }
}

private struct UnifiedDiffCodeView: View {
    let diff: FileUnifiedDiffDTO

    var body: some View {
        if diff.isBinary {
            Text("二进制文件已变更（不展示文本差异）")
                .font(.caption)
                .foregroundStyle(.secondary)
                .padding(6)
        } else if diff.unifiedDiff.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            Text("无文本行差异")
                .font(.caption)
                .foregroundStyle(.secondary)
                .padding(6)
        } else {
            RawDiffTextView(text: diff.unifiedDiff)
        }
    }
}

private struct RawDiffTextView: View {
    let text: String

    var body: some View {
        let lines = text.components(separatedBy: "\n")
        ScrollView(.horizontal) {
            VStack(alignment: .leading, spacing: 1) {
                ForEach(Array(lines.enumerated()), id: \.offset) { _, line in
                    Text(line.isEmpty ? " " : line)
                        .font(.system(size: 11, design: .monospaced))
                        .foregroundStyle(lineColor(line))
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 4)
                        .background(lineBackground(line))
                        .textSelection(.enabled)
                }
            }
            .padding(.vertical, 4)
        }
        .background(RoundedRectangle(cornerRadius: 6).fill(Color(nsColor: .textBackgroundColor)))
        .overlay(RoundedRectangle(cornerRadius: 6).stroke(Color.primary.opacity(0.08)))
    }

    private func lineColor(_ line: String) -> Color {
        if line.hasPrefix("@@") { return .blue }
        if line.hasPrefix("+") && !line.hasPrefix("+++") { return .green }
        if line.hasPrefix("-") && !line.hasPrefix("---") { return .red }
        if line.hasPrefix("---") || line.hasPrefix("+++") || line.hasPrefix("diff ") { return .secondary }
        return .primary
    }

    private func lineBackground(_ line: String) -> Color {
        if line.hasPrefix("+") && !line.hasPrefix("+++") { return Color.green.opacity(0.10) }
        if line.hasPrefix("-") && !line.hasPrefix("---") { return Color.red.opacity(0.10) }
        if line.hasPrefix("@@") { return Color.blue.opacity(0.08) }
        return .clear
    }
}
