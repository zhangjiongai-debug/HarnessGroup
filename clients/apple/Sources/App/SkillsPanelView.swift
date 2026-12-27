import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct SkillEditorContext: Identifiable {
    let id = UUID()
    let isNew: Bool
    let existingID: String
    let initialScope: String
    let initialSkillMd: String
    let initialBundledFiles: [SkillFileDTO]
}

struct SkillsPanelView: View {
    @EnvironmentObject private var store: EndpointStore
    @State private var expandedID: String?
    @State private var newName = ""
    @State private var newScope = "project"
    @State private var inlineError: String?
    @State private var editorContext: SkillEditorContext?
    @State private var pendingDelete: SkillBundleDTO?
    @State private var refreshing = false

    private var isChatOnly: Bool { store.isChatOnly }
    private var busy: Bool { store.isRunningTurn }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            VStack(alignment: .leading, spacing: 4) {
                Text("技能").font(.headline)
                Text("系统提示里展示技能清单，运行时按需 load_skill 展开正文；同名优先级为 仓库 > 项目 > 全局。")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            if isChatOnly {
                Text("当前为纯聊天会话，不加载项目或全局技能。绑定项目后即可启用。")
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .padding(10)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(RoundedRectangle(cornerRadius: 8).fill(Color.secondary.opacity(0.08)))
            }

            HStack(spacing: 6) {
                Button {
                    refreshing = true
                    Task {
                        defer { refreshing = false }
                        await store.refreshSkills()
                    }
                } label: {
                    Label("刷新", systemImage: "arrow.clockwise")
                }
                .controlSize(.small)
                .disabled(refreshing)

                Button {
                    importSkillPackage()
                } label: {
                    Label("导入…", systemImage: "square.and.arrow.down")
                }
                .controlSize(.small)
                .help("导入 SKILL.md、技能目录或 .zip 压缩包（自动保留附属脚本及执行位）")
            }

            // Quick create bar
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 6) {
                    TextField("新技能名（英文，如 deploy-check）", text: $newName)
                        .textFieldStyle(.roundedBorder)
                        .controlSize(.small)
                        .onChange(of: newName) { _, _ in inlineError = nil }
                    Picker("", selection: $newScope) {
                        Text("项目").tag("project")
                        Text("全局").tag("global")
                    }
                    .labelsHidden()
                    .pickerStyle(.segmented)
                    .controlSize(.small)
                    .frame(width: 96)
                    Button("新建") { startNewSkill() }
                        .controlSize(.small)
                        .disabled(newName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
                if let inlineError {
                    Text(inlineError).font(.caption).foregroundStyle(.red)
                }
            }

            // Per-turn selection controls
            if !store.skills.isEmpty && !isChatOnly {
                let selectedCount = store.effectiveSelectedSkillIDs.count
                let totalCount = store.skills.count
                VStack(alignment: .leading, spacing: 6) {
                    HStack {
                        Text(selectionStatusText(selected: selectedCount, total: totalCount))
                            .font(.caption.weight(.medium))
                            .foregroundStyle(store.hasCustomTurnSkillSelection ? Color.accentColor : .secondary)
                        Spacer()
                        Button("全选") { store.selectAllTurnSkills() }
                            .buttonStyle(.borderless)
                            .font(.caption)
                        Button("全不选") { store.clearTurnSkills() }
                            .buttonStyle(.borderless)
                            .font(.caption)
                        if store.hasCustomTurnSkillSelection {
                            Button("默认") { store.resetTurnSkillSelection() }
                                .buttonStyle(.borderless)
                                .font(.caption)
                        }
                    }
                    if store.hasCustomTurnSkillSelection && !(store.activeSessionDetail?.messages.isEmpty ?? true) {
                        Text("提示：会话中途更改单轮技能会在下一轮重建模型前缀缓存。")
                            .font(.caption2)
                            .foregroundStyle(.secondary)
                    }
                }
                .padding(8)
                .background(RoundedRectangle(cornerRadius: 8).fill(Color.accentColor.opacity(0.06)))
            }

            if store.skills.isEmpty {
                Text("暂无控制端技能。点「新建」编写带 YAML 头信息的 SKILL.md，或点「导入…」导入本地技能包；仓库内 skills/*/SKILL.md 也会在运行时自动发现。")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            } else {
                ForEach(store.skills) { sk in
                    skillCard(sk)
                }
            }
        }
        .sheet(item: $editorContext) { ctx in
            SkillEditorSheet(
                context: ctx,
                projectID: store.selectedProjectID,
                onSave: { bundle in
                    try await store.saveSkill(bundle, projectID: store.selectedProjectID, replaceBundledFiles: true)
                }
            )
        }
        .alert(
            "删除技能「\(pendingDelete?.name ?? "")」？",
            isPresented: Binding(
                get: { pendingDelete != nil },
                set: { if !$0 { pendingDelete = nil } }
            ),
            presenting: pendingDelete
        ) { target in
            Button("删除", role: .destructive) {
                Task {
                    do {
                        try await store.deleteSkill(skillID: target.id)
                        if expandedID == target.id { expandedID = nil }
                    } catch {
                        inlineError = "删除失败：\(error.localizedDescription)"
                    }
                }
            }
            Button("取消", role: .cancel) {}
        } message: { target in
            let scopeWarning = target.scope == "global" ? "这是全局技能，删除后将影响所有项目。" : "此操作将从控制端移除该技能及其附属文件。"
            Text(scopeWarning)
        }
    }

    @ViewBuilder
    private func skillCard(_ sk: SkillBundleDTO) -> some View {
        let isGlobal = sk.scope == "global"
        let selected = store.isTurnSkillSelected(sk.id)
        let expanded = expandedID == sk.id

        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                if !isChatOnly {
                    Toggle("", isOn: Binding(
                        get: { selected },
                        set: { _ in store.toggleTurnSkill(sk.id) }
                    ))
                    .labelsHidden()
                    .toggleStyle(.checkbox)
                    .help("本轮任务是否下发此技能")
                }

                Text(sk.name)
                    .font(.callout.weight(.semibold))
                    .lineLimit(1)

                Text(isGlobal ? "全局" : "项目")
                    .font(.caption2.weight(.medium))
                    .padding(.horizontal, 5)
                    .padding(.vertical, 1)
                    .background(
                        Capsule().fill(isGlobal ? Color.purple.opacity(0.14) : Color.blue.opacity(0.14))
                    )
                    .foregroundStyle(isGlobal ? .purple : .blue)

                if !sk.bundledFiles.isEmpty {
                    let hasExec = sk.bundledFiles.contains(where: \.executable)
                    Label("\(sk.bundledFiles.count)", systemImage: hasExec ? "terminal" : "paperclip")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                        .help("包含 \(sk.bundledFiles.count) 个附属文件")
                }

                Spacer()

                Button {
                    editorContext = SkillEditorContext(
                        isNew: false,
                        existingID: sk.id,
                        initialScope: isGlobal ? "global" : "project",
                        initialSkillMd: normalizedEditorMarkdown(for: sk),
                        initialBundledFiles: sk.bundledFiles
                    )
                } label: {
                    Image(systemName: "square.and.pencil")
                }
                .buttonStyle(.borderless)
                .help("编辑技能正文与附属文件")

                Button(role: .destructive) {
                    pendingDelete = sk
                } label: {
                    Image(systemName: "trash")
                }
                .buttonStyle(.borderless)
                .disabled(busy)
                .help(busy ? "运行中，暂不能删除" : "删除技能")
            }

            if !sk.description.isEmpty {
                Text(sk.description)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            if expanded {
                Divider()
                Text(sk.skillMd)
                    .font(.caption.monospaced())
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading)

                if !sk.bundledFiles.isEmpty {
                    VStack(alignment: .leading, spacing: 3) {
                        Text("附属文件").font(.caption.weight(.semibold)).foregroundStyle(.secondary)
                        ForEach(sk.bundledFiles) { bf in
                            HStack(spacing: 6) {
                                Image(systemName: bf.executable ? "terminal" : "doc")
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                                Text(bf.relPath)
                                    .font(.caption.monospaced())
                                    .lineLimit(1)
                                Spacer()
                                if bf.executable {
                                    Text("+x")
                                        .font(.caption2.monospaced().weight(.semibold))
                                        .foregroundStyle(.green)
                                }
                                Text("\(bf.content.count) B")
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                            }
                        }
                    }
                    .padding(.top, 4)
                }
            }
        }
        .padding(9)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 8)
                .fill(Color.secondary.opacity(selected ? 0.08 : 0.04))
        )
        .contentShape(Rectangle())
        .onTapGesture {
            expandedID = expanded ? nil : sk.id
        }
    }

    private func selectionStatusText(selected: Int, total: Int) -> String {
        if !store.hasCustomTurnSkillSelection {
            return "本轮启用：默认（\(selected)/\(total)）"
        }
        if selected == 0 {
            return "本轮启用：已禁用全部控制端技能（0/\(total)）"
        }
        return "本轮已选：\(selected)/\(total)"
    }

    private func normalizedEditorMarkdown(for sk: SkillBundleDTO) -> String {
        if sk.skillMd.trimmingCharacters(in: .whitespacesAndNewlines).hasPrefix("---") {
            return sk.skillMd
        }
        let desc = sk.description.isEmpty ? "技能说明" : sk.description
        return "---\nname: \(sk.name)\ndescription: \(desc)\n---\n\n\(sk.skillMd)"
    }

    private func startNewSkill() {
        inlineError = nil
        do {
            let valid = try SkillDocument.validatedName(newName)
            editorContext = SkillEditorContext(
                isNew: true,
                existingID: "",
                initialScope: newScope,
                initialSkillMd: SkillDocument.template(name: valid),
                initialBundledFiles: []
            )
            newName = ""
        } catch {
            inlineError = error.localizedDescription
        }
    }

    private func importSkillPackage() {
        inlineError = nil
        let panel = NSOpenPanel()
        panel.title = "导入技能（SKILL.md、技能目录或 .zip 包）"
        panel.canChooseFiles = true
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = false
        panel.allowedContentTypes = [.zip, .plainText, .item]
        guard panel.runModal() == .OK, let url = panel.url else { return }

        do {
            let imported = try SkillDocument.importPackage(from: url, scope: newScope)
            editorContext = SkillEditorContext(
                isNew: true,
                existingID: "",
                initialScope: imported.scope,
                initialSkillMd: imported.skillMd,
                initialBundledFiles: imported.bundledFiles
            )
        } catch {
            inlineError = "导入失败：\(error.localizedDescription)"
        }
    }
}

private struct SkillEditorSheet: View {
    @Environment(\.dismiss) private var dismiss
    let context: SkillEditorContext
    let projectID: String
    let onSave: (SkillBundleDTO) async throws -> Void

    @State private var scope: String
    @State private var skillMd: String
    @State private var bundledFiles: [SkillFileDTO]
    @State private var saving = false
    @State private var errorMessage: String?
    @State private var confirmDiscard = false

    @State private var showNewBundled = false
    @State private var newBundledPath = "scripts/run.sh"
    @State private var newBundledContent = "#!/usr/bin/env bash\nset -euo pipefail\n"
    @State private var newBundledExecutable = true
    @State private var editingBundledIndex: Int?
    @State private var editingBundledText = ""

    init(
        context: SkillEditorContext,
        projectID: String,
        onSave: @escaping (SkillBundleDTO) async throws -> Void
    ) {
        self.context = context
        self.projectID = projectID
        self.onSave = onSave
        _scope = State(initialValue: context.initialScope)
        _skillMd = State(initialValue: context.initialSkillMd)
        _bundledFiles = State(initialValue: context.initialBundledFiles)
    }

    private var isDirty: Bool {
        scope != context.initialScope
            || skillMd != context.initialSkillMd
            || bundledFiles != context.initialBundledFiles
    }

    private var liveValidationError: String? {
        SkillDocument.validateMarkdown(skillMd)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                Text(context.isNew ? "新建技能" : "编辑技能")
                    .font(.headline)
                Spacer()
                Picker("作用域", selection: $scope) {
                    Text("项目技能").tag("project")
                    Text("全局技能").tag("global")
                }
                .pickerStyle(.segmented)
                .frame(width: 190)
            }

            Text("在下方编辑完整的 SKILL.md（需包含 YAML 头信息的 name 和 description）。保存正文会保留所有附属脚本与可执行权限位。")
                .font(.caption)
                .foregroundStyle(.secondary)

            TextEditor(text: $skillMd)
                .font(.system(size: 13, design: .monospaced))
                .padding(4)
                .background(RoundedRectangle(cornerRadius: 6).stroke(Color.secondary.opacity(0.35)))
                .frame(minHeight: 220)

            if let liveErr = liveValidationError {
                Label(liveErr, systemImage: "exclamationmark.triangle")
                    .font(.caption)
                    .foregroundStyle(.orange)
            }

            Divider()

            // Bundled files section
            VStack(alignment: .leading, spacing: 8) {
                HStack {
                    Text("附属文件（\(bundledFiles.count)）")
                        .font(.callout.weight(.semibold))
                    Spacer()
                    Button {
                        newBundledPath = "scripts/check.sh"
                        newBundledContent = "#!/usr/bin/env bash\nset -euo pipefail\n"
                        newBundledExecutable = true
                        showNewBundled = true
                    } label: {
                        Label("新建脚本/文件", systemImage: "doc.badge.plus")
                    }
                    .controlSize(.small)

                    Button {
                        addLocalBundledFile()
                    } label: {
                        Label("添加本地文件…", systemImage: "paperclip")
                    }
                    .controlSize(.small)
                }

                if bundledFiles.isEmpty {
                    Text("无附属文件。可添加脚本（如 scripts/check.sh）或模板文件，并在执行时展开到技能目录。")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                } else {
                    ScrollView {
                        VStack(alignment: .leading, spacing: 6) {
                            ForEach(Array(bundledFiles.enumerated()), id: \.element.relPath) { idx, bf in
                                HStack(spacing: 8) {
                                    Image(systemName: bf.executable ? "terminal" : "doc")
                                        .foregroundStyle(bf.executable ? .green : .secondary)
                                    Text(bf.relPath)
                                        .font(.caption.monospaced())
                                        .lineLimit(1)
                                    Text("(\(bf.content.count) B)")
                                        .font(.caption2)
                                        .foregroundStyle(.secondary)
                                    Spacer()
                                    Toggle("可执行 (+x)", isOn: Binding(
                                        get: { bundledFiles[idx].executable },
                                        set: { bundledFiles[idx].executable = $0 }
                                    ))
                                    .toggleStyle(.checkbox)
                                    .controlSize(.small)

                                    if let txt = String(data: bf.content, encoding: .utf8) {
                                        Button("编辑") {
                                            editingBundledText = txt
                                            editingBundledIndex = idx
                                        }
                                        .controlSize(.mini)
                                    }

                                    Button(role: .destructive) {
                                        bundledFiles.remove(at: idx)
                                    } label: {
                                        Image(systemName: "trash")
                                    }
                                    .buttonStyle(.borderless)
                                }
                                .padding(6)
                                .background(RoundedRectangle(cornerRadius: 6).fill(Color.secondary.opacity(0.07)))
                            }
                        }
                    }
                    .frame(maxHeight: 130)
                }
            }

            if let errorMessage {
                Text(errorMessage).font(.callout).foregroundStyle(.red)
            }

            HStack {
                Spacer()
                Button("取消") {
                    if isDirty { confirmDiscard = true } else { dismiss() }
                }
                Button(saving ? "保存中…" : "保存") {
                    save()
                }
                .keyboardShortcut("s", modifiers: .command)
                .disabled(saving || liveValidationError != nil)
            }
        }
        .padding(20)
        .frame(minWidth: 680, minHeight: 540)
        .interactiveDismissDisabled(isDirty)
        .confirmationDialog("有未保存的更改，要放弃吗？", isPresented: $confirmDiscard, titleVisibility: .visible) {
            Button("放弃更改", role: .destructive) { dismiss() }
            Button("继续编辑", role: .cancel) {}
        }
        .sheet(isPresented: $showNewBundled) {
            VStack(alignment: .leading, spacing: 10) {
                Text("新建附属文件").font(.headline)
                TextField("相对路径（如 scripts/check.sh）", text: $newBundledPath)
                    .textFieldStyle(.roundedBorder)
                Toggle("设置可执行权限位 (+x)", isOn: $newBundledExecutable)
                TextEditor(text: $newBundledContent)
                    .font(.system(size: 12, design: .monospaced))
                    .frame(minHeight: 180)
                    .overlay(RoundedRectangle(cornerRadius: 6).stroke(Color.secondary.opacity(0.3)))
                HStack {
                    Spacer()
                    Button("取消") { showNewBundled = false }
                    Button("添加") {
                        addInlineBundledFile()
                    }
                }
            }
            .padding(16)
            .frame(minWidth: 480, minHeight: 340)
        }
        .sheet(isPresented: Binding(
            get: { editingBundledIndex != nil },
            set: { if !$0 { editingBundledIndex = nil } }
        )) {
            if let idx = editingBundledIndex, idx < bundledFiles.count {
                VStack(alignment: .leading, spacing: 10) {
                    Text("编辑附属文件：\(bundledFiles[idx].relPath)").font(.headline)
                    TextEditor(text: $editingBundledText)
                        .font(.system(size: 12, design: .monospaced))
                        .frame(minHeight: 200)
                        .overlay(RoundedRectangle(cornerRadius: 6).stroke(Color.secondary.opacity(0.3)))
                    HStack {
                        Spacer()
                        Button("取消") { editingBundledIndex = nil }
                        Button("确定") {
                            bundledFiles[idx].content = Data(editingBundledText.utf8)
                            editingBundledIndex = nil
                        }
                    }
                }
                .padding(16)
                .frame(minWidth: 480, minHeight: 340)
            }
        }
    }

    private func addInlineBundledFile() {
        errorMessage = nil
        switch SkillDocument.normalizeBundledRelPath(newBundledPath) {
        case .failure(let err):
            errorMessage = err.localizedDescription
        case .success(let clean):
            let file = SkillFileDTO(
                relPath: clean,
                content: Data(newBundledContent.utf8),
                executable: newBundledExecutable
            )
            bundledFiles.removeAll { $0.relPath.caseInsensitiveCompare(clean) == .orderedSame }
            bundledFiles.append(file)
            bundledFiles.sort { $0.relPath < $1.relPath }
            showNewBundled = false
        }
    }

    private func addLocalBundledFile() {
        errorMessage = nil
        let panel = NSOpenPanel()
        panel.title = "选择要附加到技能包的文件"
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = true
        guard panel.runModal() == .OK else { return }
        for url in panel.urls {
            do {
                let isScript = ["sh", "bash", "zsh", "py", "rb", "pl"].contains(url.pathExtension.lowercased())
                let defaultRel = isScript ? "scripts/\(url.lastPathComponent)" : url.lastPathComponent
                let file = try SkillDocument.readBundledFile(from: url, relPath: defaultRel)
                bundledFiles.removeAll { $0.relPath.caseInsensitiveCompare(file.relPath) == .orderedSame }
                bundledFiles.append(file)
            } catch {
                errorMessage = error.localizedDescription
                return
            }
        }
        bundledFiles.sort { $0.relPath < $1.relPath }
    }

    private func save() {
        errorMessage = nil
        do {
            let bundle = try SkillDocument.buildBundle(
                id: context.existingID,
                scope: scope,
                skillMd: skillMd,
                bundledFiles: bundledFiles
            )
            saving = true
            Task {
                defer { saving = false }
                do {
                    try await onSave(bundle)
                    dismiss()
                } catch {
                    errorMessage = error.localizedDescription
                }
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}
