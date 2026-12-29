import SwiftUI

/// 设置 → 外部智能体（ACP）：管理控制层 ACP 配置，并在目标工作节点自动检测与测试适配器（X01–X02）。
struct AcpSettingsView: View {
    let endpointID: String
    @EnvironmentObject private var store: EndpointStore
    @State private var agents: [AcpAgentConfigDTO] = []
    @State private var selection: String?
    @State private var draft: AcpAgentConfigDTO?
    @State private var argsText = ""
    @State private var envText = ""
    @State private var selectedWorkerID = ""
    @State private var loading = false
    @State private var saving = false
    @State private var testing = false
    @State private var detecting = false
    @State private var loadingModelKeys: Set<ProbeKey> = []
    @State private var manualModelInput = false
    @State private var modelOptions: [ProbeKey: ModelOptions] = [:]
    @State private var modelLoadMessage: String?
    @State private var statusBanner: (ok: Bool, message: String)?
    @State private var detectMessage = ""

    private struct ProbeKey: Hashable {
        let endpointID: String
        let workerID: String
        let agentID: String
    }

    private struct ModelOptions {
        let models: [AcpOptionDTO]
        let efforts: [AcpOptionDTO]
        let defaultModelID: String?
        let warning: String?
    }

    private var currentAgentKey: ProbeKey {
        ProbeKey(endpointID: endpointID, workerID: selectedWorkerID, agentID: draft?.id ?? "")
    }

    private var loadingModels: Bool {
        loadingModelKeys.contains(currentAgentKey)
    }

    private var currentAvailableModels: [AcpOptionDTO] {
        modelOptions[currentAgentKey]?.models ?? []
    }

    private var currentAvailableEfforts: [AcpOptionDTO] {
        modelOptions[currentAgentKey]?.efforts ?? []
    }

    private var defaultModelMenuTitle: String {
        if let defID = modelOptions[currentAgentKey]?.defaultModelID, !defID.isEmpty {
            if let match = currentAvailableModels.first(where: { $0.id == defID }) {
                return "默认（跟随智能体：\(match.name)）"
            }
            return "默认（跟随智能体：\(defID)）"
        }
        return "默认（跟随智能体）"
    }

    private var onlineWorkers: [WorkerNodeInfoDTO] {
        store.workers(for: endpointID).filter(\.online)
    }

    var body: some View {
        HStack(spacing: 0) {
            VStack(alignment: .leading, spacing: 0) {
                HStack(spacing: 6) {
                    Picker("目标节点", selection: $selectedWorkerID) {
                        Text("自动选择在线节点").tag("")
                        ForEach(onlineWorkers) { w in
                            Text(w.hostname.isEmpty ? w.workerId : "\(w.hostname) (\(w.workerId))")
                                .tag(w.workerId)
                        }
                    }
                    .labelsHidden()
                    .controlSize(.small)
                }
                .padding(.horizontal, 8)
                .padding(.top, 8)

                List(selection: $selection) {
                    ForEach(agents) { a in
                        VStack(alignment: .leading, spacing: 2) {
                            Text(a.name).fontWeight(.medium)
                            Text(a.enabled ? a.commandPreview : "已停用")
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                        .tag(a.id)
                    }
                }
                HStack(spacing: 6) {
                    Button {
                        addDraft()
                    } label: {
                        Image(systemName: "plus")
                    }
                    .help("手动添加外部智能体")

                    Button {
                        Task { await deleteSelected() }
                    } label: {
                        Image(systemName: "minus")
                    }
                    .disabled(selection == nil || saving)
                    .help("删除所选外部智能体")

                    Spacer()

                    Button(detecting ? "检测中…" : "自动检测") {
                        Task { await detect() }
                    }
                    .disabled(detecting)
                }
                .padding(8)

                if !detectMessage.isEmpty {
                    Text(detectMessage)
                        .font(.caption)
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 8)
                        .padding(.bottom, 8)
                }
            }
            .frame(width: 240)

            Divider()

            editor
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
        .onChange(of: selection) { _, id in
            loadDraft(id: id)
        }
        .onChange(of: selectedWorkerID) { _, _ in
            statusBanner = nil
            loadModelOptions()
        }
        .task(id: endpointID) {
            await reload()
        }
    }

    @ViewBuilder private var editor: some View {
        if draft != nil {
            Form {
                Section("基本配置") {
                    TextField("名称", text: bind(\.name, default: ""), prompt: Text("例如 grok-build 或 claude-code"))
                    TextField("命令", text: bind(\.command, default: ""), prompt: Text("例如 grok 或 /opt/homebrew/bin/claude-code-acp"))
                    VStack(alignment: .leading, spacing: 4) {
                        Text("参数（每行一个）").font(.caption).foregroundStyle(.secondary)
                        TextEditor(text: $argsText)
                            .font(.body.monospaced())
                            .frame(height: 54)
                            .overlay(RoundedRectangle(cornerRadius: 6).stroke(.quaternary))
                    }
                    VStack(alignment: .leading, spacing: 4) {
                        Text("环境变量（每行 KEY=VALUE；含 KEY/TOKEN/SECRET 等敏感键在控制层加密保存且不明文回显）")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        if let secrets = draft?.secretEnvKeys, !secrets.isEmpty {
                            VStack(alignment: .leading, spacing: 4) {
                                Text("已加密保存的敏感键（留空保留原值，重新输入可覆盖，点 × 移除）：")
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                                HStack(spacing: 6) {
                                    ForEach(secrets, id: \.self) { key in
                                        HStack(spacing: 3) {
                                            Image(systemName: "lock.fill").font(.system(size: 9))
                                            Text(key).font(.caption2.monospaced())
                                            Button {
                                                draft?.secretEnvKeys?.removeAll { $0 == key }
                                            } label: {
                                                Image(systemName: "xmark.circle.fill").font(.system(size: 10))
                                            }
                                            .buttonStyle(.plain)
                                            .help("移除已保存的敏感键 \(key)")
                                        }
                                        .padding(.horizontal, 6)
                                        .padding(.vertical, 2)
                                        .background(Color.orange.opacity(0.12), in: Capsule())
                                    }
                                }
                            }
                        }
                        TextEditor(text: $envText)
                            .font(.body.monospaced())
                            .frame(height: 58)
                            .overlay(RoundedRectangle(cornerRadius: 6).stroke(.quaternary))
                    }
                    TextField("默认模式 ID（可选）", text: bindOptional(\.defaultMode))
                    TextField("认证方式 ID（可选，需要登录时调用 authenticate）", text: bindOptional(\.authMethodID))
                    Toggle("把当前工作区选定的 MCP 服务器传给它", isOn: bind(\.passMcpServers, default: true))
                    Toggle("启用", isOn: bind(\.enabled, default: true))
                }

                Section("模型与思考强度") {
                    HStack(spacing: 8) {
                        Button {
                            Task { await fetchAvailableModels(silent: false) }
                        } label: {
                            HStack(spacing: 4) {
                                if loadingModels {
                                    ProgressView().controlSize(.small)
                                } else {
                                    Image(systemName: "arrow.clockwise")
                                }
                                Text(loadingModels ? "读取中…" : (currentAvailableModels.isEmpty ? "从 ACP 读取可用模型" : "刷新可用模型"))
                            }
                        }
                        .controlSize(.small)
                        .disabled(loadingModels || testing || (draft?.command ?? "").trimmingCharacters(in: .whitespaces).isEmpty)

                        if !currentAvailableModels.isEmpty {
                            Button(manualModelInput ? "切换下拉选择" : "手动输入") {
                                manualModelInput.toggle()
                            }
                            .controlSize(.small)
                        }

                        Spacer()

                        if let msg = modelLoadMessage, !msg.isEmpty {
                            Text(msg)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                    }

                    if let warning = modelOptions[currentAgentKey]?.warning, !warning.isEmpty {
                        Text(warning)
                            .font(.caption)
                            .foregroundStyle(.orange)
                            .fixedSize(horizontal: false, vertical: true)
                            .textSelection(.enabled)
                    }

                    modelFieldRow(title: "主模型", binding: bindOptional(\.mainModel))
                    reasoningEffortPicker(
                        title: "主模型思考强度",
                        binding: bindOptional(\.mainReasoningEffort)
                    )

                    modelFieldRow(title: "Subagent 模型", binding: bindOptional(\.subagentModel))
                    reasoningEffortPicker(
                        title: "Subagent 思考强度",
                        binding: bindOptional(\.subagentReasoningEffort)
                    )

                    modelFieldRow(title: "压缩上下文模型", binding: bindOptional(\.compactionModel))
                    reasoningEffortPicker(
                        title: "压缩上下文思考强度",
                        binding: bindOptional(\.compactionReasoningEffort)
                    )

                    HStack(spacing: 8) {
                        Text("此配置与当前外部智能体绑定，保存在控制层数据库中，对所有用户调用该外部智能体时统一生效；留空沿用外部智能体默认设置。")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        Spacer()
                        Button("清空恢复默认") {
                            draft?.mainModel = ""
                            draft?.mainReasoningEffort = ""
                            draft?.subagentModel = ""
                            draft?.subagentReasoningEffort = ""
                            draft?.compactionModel = ""
                            draft?.compactionReasoningEffort = ""
                        }
                        .controlSize(.small)
                        .disabled(saving || !(draft?.hasModelConfig ?? false))
                    }
                }

                Section {
                    HStack(spacing: 10) {
                        Button(saving ? "保存中…" : "保存") {
                            Task { await save() }
                        }
                        .keyboardShortcut("s", modifiers: .command)
                        .disabled(
                            saving
                            || (draft?.name ?? "").trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                            || (draft?.command ?? "").trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                        )

                        Button(testing ? "测试中…" : "在目标节点测试连接") {
                            Task { await testConnection() }
                        }
                        .disabled(testing || loadingModels || (draft?.command ?? "").trimmingCharacters(in: .whitespaces).isEmpty)

                        Spacer()
                    }

                    if let banner = statusBanner {
                        Text(banner.message)
                            .font(.caption)
                            .foregroundStyle(banner.ok ? Color.green : Color.red)
                            .textSelection(.enabled)
                    }

                    Text("外部智能体通过 ACP 接入，例如 Grok Build（grok agent stdio）、Claude Code（claude-code-acp）和 Codex（codex-acp）。主智能体可用 delegate_agent 或 subagent(agent: \"acp:名称\") 委派任务。权限请求、文件读写和终端命令受工作端权限、审批、沙箱和检查点管控，审计日志可在「活动」面板查看。")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
            }
            .formStyle(.grouped)
        } else if loading {
            ProgressView("正在加载外部智能体配置…")
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            VStack(spacing: 8) {
                Text("还没有外部智能体").foregroundStyle(.secondary)
                Text("点「自动检测」在目标工作节点查找已安装的 Grok Build、Claude Code ACP、Codex ACP 等，或点 + 手动添加。")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    .padding(.horizontal, 24)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    @ViewBuilder
    private func modelFieldRow(title: String, binding: Binding<String>) -> some View {
        let models = currentAvailableModels
        if !models.isEmpty && !manualModelInput {
            let current = binding.wrappedValue.trimmingCharacters(in: .whitespacesAndNewlines)
            Picker(title, selection: binding) {
                Text(defaultModelMenuTitle).tag("")
                ForEach(models) { m in
                    Text(m.displayLabel).tag(m.id)
                }
                if !current.isEmpty && !models.contains(where: { $0.id == current }) {
                    Text("\(current)（当前配置）").tag(current)
                }
            }
        } else {
            TextField(title, text: binding, prompt: Text("留空由外部智能体决定"))
                .font(.callout.monospaced())
        }
    }

    @ViewBuilder
    private func reasoningEffortPicker(title: String, binding: Binding<String>) -> some View {
        let efforts = currentAvailableEfforts
        if !efforts.isEmpty {
            let current = binding.wrappedValue.trimmingCharacters(in: .whitespacesAndNewlines)
            Picker(title, selection: binding) {
                Text("默认（跟随智能体）").tag("")
                ForEach(efforts) { opt in
                    Text(opt.displayLabel).tag(opt.id)
                }
                if !current.isEmpty && !efforts.contains(where: { $0.id == current }) {
                    Text("\(current)（当前配置）").tag(current)
                }
            }
        } else {
            Picker(title, selection: binding) {
                ForEach(AcpReasoningEffortOption.allCases) { opt in
                    Text(opt.title).tag(opt.rawValue)
                }
            }
        }
    }

    private func bind<T>(_ kp: WritableKeyPath<AcpAgentConfigDTO, T>, default fallback: T) -> Binding<T> {
        Binding(
            get: { draft?[keyPath: kp] ?? fallback },
            set: { newValue in
                guard draft != nil else { return }
                draft?[keyPath: kp] = newValue
            }
        )
    }

    private func bindOptional(_ kp: WritableKeyPath<AcpAgentConfigDTO, String?>) -> Binding<String> {
        Binding(
            get: { draft?[keyPath: kp] ?? "" },
            set: { newValue in
                guard draft != nil else { return }
                draft?[keyPath: kp] = newValue
            }
        )
    }

    private func loadDraft(id: String?) {
        statusBanner = nil
        modelLoadMessage = nil
        manualModelInput = false
        guard let id, let a = agents.first(where: { $0.id == id }) else {
            draft = nil
            argsText = ""
            envText = ""
            return
        }
        draft = a
        argsText = a.args.joined(separator: "\n")
        let sortedEnv = (a.env ?? [:]).sorted { $0.key < $1.key }
        envText = sortedEnv.map { "\($0.key)=\($0.value)" }.joined(separator: "\n")
        loadModelOptions()
    }

    private func loadModelOptions() {
        modelLoadMessage = nil
        manualModelInput = false
        guard let a = draft else { return }
        if let cached = modelOptions[currentAgentKey], !cached.models.isEmpty, cached.warning == nil {
            modelLoadMessage = "已读取 \(cached.models.count) 个可用模型"
        } else if !a.id.hasPrefix("draft_"), a.enabled, !a.command.trimmingCharacters(in: .whitespaces).isEmpty, !onlineWorkers.isEmpty {
            Task { await fetchAvailableModels(silent: true) }
        }
    }

    private func addDraft() {
        var name = "agent"
        var idx = 2
        while agents.contains(where: { $0.name.lowercased() == name.lowercased() }) {
            name = "agent-\(idx)"
            idx += 1
        }
        let item = AcpAgentConfigDTO(id: "draft_\(UUID().uuidString.prefix(8))", name: name, command: "")
        agents.append(item)
        selection = item.id
        loadDraft(id: item.id)
    }

    private func buildPayload() -> AcpAgentConfigDTO? {
        guard var d = draft else { return nil }
        if d.id.hasPrefix("draft_") {
            d.id = ""
        }
        d.name = d.name.trimmingCharacters(in: .whitespacesAndNewlines)
        d.command = d.command.trimmingCharacters(in: .whitespacesAndNewlines)
        d.args = argsText
            .split(separator: "\n")
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
        var env: [String: String] = [:]
        for line in envText.split(separator: "\n") {
            guard let eq = line.firstIndex(of: "=") else { continue }
            let k = line[..<eq].trimmingCharacters(in: .whitespaces)
            if !k.isEmpty {
                env[k] = String(line[line.index(after: eq)...])
            }
        }
        d.env = env
        d.preserveSecretKeys = d.secretEnvKeys
        d.mainModel = (d.mainModel ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        d.mainReasoningEffort = (d.mainReasoningEffort ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        d.subagentModel = (d.subagentModel ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        d.subagentReasoningEffort = (d.subagentReasoningEffort ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        d.compactionModel = (d.compactionModel ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        d.compactionReasoningEffort = (d.compactionReasoningEffort ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        return d
    }

    private func reload(selectID: String? = nil) async {
        loading = true
        defer { loading = false }
        do {
            let list = try await store.listAcpAgents(endpointID: endpointID)
            agents = list
            if let sid = selectID, list.contains(where: { $0.id == sid }) {
                selection = sid
            } else if let current = selection, list.contains(where: { $0.id == current }) {
                selection = current
            } else {
                selection = list.first?.id
            }
            loadDraft(id: selection)
        } catch is CancellationError {
            return
        } catch {
            statusBanner = (false, "加载失败：\(error.localizedDescription)")
        }
    }

    private func save() async {
        guard let payload = buildPayload() else { return }
        saving = true
        statusBanner = nil
        defer { saving = false }
        do {
            let saved = try await store.upsertAcpAgent(payload, endpointID: endpointID)
            await reload(selectID: saved.id)
            statusBanner = (true, "已保存")
        } catch is CancellationError {
            return
        } catch {
            statusBanner = (false, error.localizedDescription)
        }
    }

    private func deleteSelected() async {
        guard let id = selection else { return }
        if id.hasPrefix("draft_") {
            agents.removeAll { $0.id == id }
            selection = agents.first?.id
            loadDraft(id: selection)
            return
        }
        saving = true
        defer { saving = false }
        do {
            try await store.deleteAcpAgent(id: id, endpointID: endpointID)
            await reload()
        } catch is CancellationError {
            return
        } catch {
            statusBanner = (false, "删除失败：\(error.localizedDescription)")
        }
    }

    private func detect() async {
        detecting = true
        detectMessage = ""
        defer { detecting = false }
        do {
            let wid = selectedWorkerID.isEmpty ? nil : selectedWorkerID
            let res = try await store.detectAcpAgents(workerID: wid, save: true, endpointID: endpointID)
            let savedCount = res.saved ?? 0
            if res.agents.isEmpty {
                detectMessage = res.detail ?? "未在目标工作节点检测到已安装的 ACP 智能体"
            } else {
                let names = res.agents.map(\.name).joined(separator: "、")
                detectMessage = "找到 \(names)，新增保存 \(savedCount) 个"
            }
            await reload()
        } catch is CancellationError {
            return
        } catch {
            detectMessage = "检测失败：\(error.localizedDescription)"
        }
    }

    private func applyProbeModels(_ res: AcpTestResponseDTO, forKey key: ProbeKey) {
        guard !key.agentID.isEmpty else { return }
        let models = res.availableModels ?? []
        modelOptions[key] = ModelOptions(
            models: models,
            efforts: res.availableReasoningEfforts ?? [],
            defaultModelID: res.defaultModelID,
            warning: res.sessionWarning
        )
        if !models.isEmpty {
            manualModelInput = false
            modelLoadMessage = "已读取 \(models.count) 个模型选项"
        } else {
            modelLoadMessage = nil
        }
    }

    private func fetchAvailableModels(silent: Bool) async {
        guard let payload = buildPayload(), !payload.command.isEmpty else { return }
        let key = currentAgentKey
        guard loadingModelKeys.insert(key).inserted else { return }
        if !silent {
            modelLoadMessage = nil
        }
        defer { loadingModelKeys.remove(key) }
        do {
            let wid = selectedWorkerID.isEmpty ? nil : selectedWorkerID
            let res = try await store.testAcpAgent(payload, workerID: wid, endpointID: endpointID)
            guard currentAgentKey == key else { return }
            if res.ok {
                applyProbeModels(res, forKey: key)
                if (res.availableModels ?? []).isEmpty && res.sessionWarning == nil && !silent {
                    modelLoadMessage = "该外部智能体未返回可用模型列表（可手动输入）"
                }
            } else if !silent {
                modelLoadMessage = "读取失败：\(res.message)"
            }
        } catch is CancellationError {
            return
        } catch {
            if !silent && currentAgentKey == key {
                modelLoadMessage = "读取失败：\(error.localizedDescription)"
            }
        }
    }

    private func testConnection() async {
        guard let payload = buildPayload() else { return }
        let key = currentAgentKey
        testing = true
        statusBanner = nil
        defer { testing = false }
        do {
            let wid = selectedWorkerID.isEmpty ? nil : selectedWorkerID
            let res = try await store.testAcpAgent(payload, workerID: wid, endpointID: endpointID)
            guard currentAgentKey == key else { return }
            if res.ok {
                applyProbeModels(res, forKey: key)
            }
            statusBanner = (res.ok && res.sessionWarning == nil, res.message)
        } catch is CancellationError {
            return
        } catch {
            if currentAgentKey == key {
                statusBanner = (false, error.localizedDescription)
            }
        }
    }
}
