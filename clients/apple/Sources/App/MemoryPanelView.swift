import SwiftUI

struct MemoryPanelView: View {
    @EnvironmentObject private var store: EndpointStore

    @State private var expandedSlugs: Set<String> = []
    @State private var showForm = false
    @State private var editingSlug: String?
    @State private var formName = ""
    @State private var formType = "project"
    @State private var formDescription = ""
    @State private var formBody = ""
    @State private var saving = false
    @State private var errorText: String?

    private static let memoryTypes: [(id: String, label: String)] = [
        ("project", "项目"),
        ("user", "用户"),
        ("feedback", "反馈"),
        ("reference", "参考"),
    ]

    private var currentMemoryPolicy: MemoryPolicyDTO {
        store.currentProject?.defaultPolicy?.memory ?? MemoryPolicyDTO()
    }

    private var memoryEnabled: Bool {
        !(currentMemoryPolicy.disabled ?? false)
    }

    private var autoExtractEnabled: Bool {
        !(currentMemoryPolicy.autoExtractDisabled ?? false)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            VStack(alignment: .leading, spacing: 6) {
                Toggle("启用长期记忆", isOn: Binding(
                    get: { memoryEnabled },
                    set: { enabled in
                        updateMemoryPolicy { $0.disabled = !enabled }
                    }
                ))
                .toggleStyle(.switch)
                .controlSize(.small)

                Toggle("回合后自动提取记忆", isOn: Binding(
                    get: { autoExtractEnabled },
                    set: { enabled in
                        updateMemoryPolicy { $0.autoExtractDisabled = !enabled }
                    }
                ))
                .toggleStyle(.switch)
                .controlSize(.small)
                .disabled(!memoryEnabled)

                HStack {
                    Text("辅助模型")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    Spacer()
                    Picker("", selection: $store.auxiliaryID) {
                        Text("跟随主模型").tag("")
                        ForEach(store.modelProfiles) { p in
                            Text(p.name.isEmpty ? p.model : p.name).tag(p.id)
                        }
                    }
                    .labelsHidden()
                    .controlSize(.small)
                    .frame(maxWidth: 160)
                }
            }
            .padding(8)
            .background(RoundedRectangle(cornerRadius: 6).fill(Color.secondary.opacity(0.06)))

            HStack(spacing: 6) {
                Button {
                    editingSlug = nil
                    formName = ""
                    formType = "project"
                    formDescription = ""
                    formBody = ""
                    showForm.toggle()
                } label: {
                    Label(showForm && editingSlug == nil ? "收起" : "新增", systemImage: "plus")
                }
                .controlSize(.small)

                Button {
                    runAction { try await store.extractMemoriesFromCurrentSession() }
                } label: {
                    Label("从会话提取", systemImage: "sparkles")
                }
                .controlSize(.small)
                .disabled(store.memoryActionBusy || store.selectedSessionID.isEmpty)

                Button {
                    runAction { try await store.consolidateMemories(force: true) }
                } label: {
                    Label("立即整合", systemImage: "arrow.triangle.merge")
                }
                .controlSize(.small)
                .disabled(store.memoryActionBusy || store.memories.count < 2)
            }

            if store.memoryConsolidationState.hasBackup {
                HStack {
                    Text("存在上次整合备份")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                    Spacer()
                    Button("回退上次整合") {
                        runAction { try await store.rollbackMemoryConsolidation() }
                    }
                    .controlSize(.small)
                    .disabled(store.memoryActionBusy)
                }
            }

            if store.memoryActionBusy {
                HStack(spacing: 6) {
                    ProgressView().controlSize(.small)
                    Text("正在处理记忆…").font(.caption).foregroundStyle(.secondary)
                }
            }
            if let notice = store.memoryActionNotice, !notice.isEmpty {
                Text(notice)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            if let err = errorText, !err.isEmpty {
                Text(err)
                    .font(.caption)
                    .foregroundStyle(.red)
            }

            if showForm {
                VStack(alignment: .leading, spacing: 6) {
                    Text(editingSlug == nil ? "新增项目记忆" : "编辑记忆：\(editingSlug!)")
                        .font(.callout.weight(.semibold))
                    TextField("名称", text: $formName)
                        .textFieldStyle(.roundedBorder)
                        .controlSize(.small)
                    Picker("类型", selection: $formType) {
                        ForEach(Self.memoryTypes, id: \.id) { t in
                            Text("\(t.label) (\(t.id))").tag(t.id)
                        }
                    }
                    .controlSize(.small)
                    TextField("一句话描述（用于目录与召回筛选）", text: $formDescription)
                        .textFieldStyle(.roundedBorder)
                        .controlSize(.small)
                    TextField("正文内容", text: $formBody, axis: .vertical)
                        .lineLimit(3...8)
                        .textFieldStyle(.roundedBorder)
                        .controlSize(.small)
                    HStack {
                        Button("保存") {
                            let slug = editingSlug ?? ""
                            let mem = MemoryItemDTO(
                                slug: slug,
                                name: formName.trimmingCharacters(in: .whitespacesAndNewlines),
                                memoryType: formType,
                                description: formDescription.trimmingCharacters(in: .whitespacesAndNewlines),
                                body: formBody
                            )
                            let pid = store.selectedProjectID
                            saving = true
                            errorText = nil
                            Task {
                                defer { saving = false }
                                do {
                                    try await store.saveMemory(mem, projectID: pid)
                                    showForm = false
                                    editingSlug = nil
                                } catch {
                                    errorText = error.localizedDescription
                                }
                            }
                        }
                        .disabled(saving || formName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || formBody.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                        .controlSize(.small)

                        Button("取消") {
                            showForm = false
                            editingSlug = nil
                        }
                        .controlSize(.small)
                    }
                }
                .padding(8)
                .background(RoundedRectangle(cornerRadius: 6).fill(Color.accentColor.opacity(0.06)))
            }

            if store.memories.isEmpty {
                Text("暂无项目记忆。")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            } else {
                ForEach(store.memories) { m in
                    VStack(alignment: .leading, spacing: 4) {
                        HStack(spacing: 6) {
                            Button {
                                if expandedSlugs.contains(m.slug) {
                                    expandedSlugs.remove(m.slug)
                                } else {
                                    expandedSlugs.insert(m.slug)
                                }
                            } label: {
                                HStack(spacing: 4) {
                                    Image(systemName: expandedSlugs.contains(m.slug) ? "chevron.down" : "chevron.right")
                                        .font(.caption2)
                                    Text(m.name)
                                        .font(.callout.weight(.semibold))
                                        .lineLimit(1)
                                }
                            }
                            .buttonStyle(.plain)

                            Text(m.memoryType)
                                .font(.caption2)
                                .padding(.horizontal, 5)
                                .padding(.vertical, 1)
                                .background(Capsule().fill(Color.secondary.opacity(0.15)))

                            Text("v\(m.version)")
                                .font(.caption)
                                .foregroundStyle(.secondary)

                            Spacer()

                            Button {
                                editingSlug = m.slug
                                formName = m.name
                                formType = m.memoryType
                                formDescription = m.description
                                formBody = m.body
                                showForm = true
                            } label: {
                                Image(systemName: "pencil").font(.caption)
                            }
                            .buttonStyle(.borderless)
                            .help("编辑记忆")

                            Button(role: .destructive) {
                                store.deleteMemory(slug: m.slug)
                            } label: {
                                Image(systemName: "trash").font(.caption)
                            }
                            .buttonStyle(.borderless)
                            .help("删除记忆")
                        }
                        if !m.description.isEmpty {
                            Text(m.description)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                        if expandedSlugs.contains(m.slug) {
                            Text(m.body)
                                .font(.callout)
                                .textSelection(.enabled)
                                .padding(.top, 2)
                        }
                    }
                    .padding(8)
                    .background(RoundedRectangle(cornerRadius: 6).fill(Color.secondary.opacity(0.08)))
                }
            }

            Text("共 \(store.memories.count) 条记忆 · 距上次整合新增写入 \(store.memoryConsolidationState.writesSinceLastConsolidation) 次")
                .font(.caption2)
                .foregroundStyle(.secondary)
        }
        .task(id: store.selectedProjectID) {
            await store.refreshMemories()
        }
    }

    private func updateMemoryPolicy(_ mutate: (inout MemoryPolicyDTO) -> Void) {
        var pol = store.currentProject?.defaultPolicy ?? ExecutionPolicyDTO()
        var mem = pol.memory ?? MemoryPolicyDTO()
        mutate(&mem)
        pol.memory = mem
        errorText = nil
        Task {
            do {
                try await store.saveProjectPolicy(pol)
            } catch {
                errorText = error.localizedDescription
            }
        }
    }

    private func runAction(_ op: @escaping () async throws -> String) {
        errorText = nil
        Task {
            do {
                _ = try await op()
            } catch {
                errorText = error.localizedDescription
            }
        }
    }
}
