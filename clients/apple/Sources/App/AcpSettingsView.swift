import SwiftUI

/// 设置 → 外部智能体（ACP）：管理控制层 ACP 配置，并在目标工作节点自动检测与测试适配器（X01–X02）。
struct AcpSettingsView: View {
    private static let globalConfigSelectionID = "__acp_global_model_config__"

    let endpointID: String
    @EnvironmentObject private var store: EndpointStore
    @State private var agents: [AcpAgentConfigDTO] = []
    @State private var globalConfig = AcpGlobalConfigDTO()
    @State private var savedGlobalConfig = AcpGlobalConfigDTO()
    @State private var savingGlobalConfig = false
    @State private var globalStatusBanner: (ok: Bool, message: String)?
    @State private var selection: String?
    @State private var draft: AcpAgentConfigDTO?
    @State private var argsText = ""
    @State private var envText = ""
    @State private var selectedWorkerID = ""
    @State private var loading = false
    @State private var saving = false
    @State private var testing = false
    @State private var detecting = false
    @State private var statusBanner: (ok: Bool, message: String)?
    @State private var detectMessage = ""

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
                    Section("全局通用配置") {
                        HStack(spacing: 8) {
                            Image(systemName: "slider.horizontal.3")
                                .foregroundStyle(.secondary)
                            VStack(alignment: .leading, spacing: 2) {
                                Text("模型与思考强度").fontWeight(.medium)
                                Text(savedGlobalConfig.hasAnyValue ? "已配置全局模型" : "跟随智能体默认")
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                                    .lineLimit(1)
                            }
                        }
                        .tag(Self.globalConfigSelectionID)
                    }

                    Section("外部智能体") {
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
                    .disabled(selection == nil || selection == Self.globalConfigSelectionID || saving)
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
        .task(id: endpointID) {
            await reload()
        }
    }

    @ViewBuilder private var editor: some View {
        if selection == Self.globalConfigSelectionID {
            globalConfigEditor
        } else if draft != nil {
            Form {
                Section("基本配置") {
                    TextField("名称", text: bind(\.name, default: ""), prompt: Text("例如 gemini 或 claude-code"))
                    TextField("命令", text: bind(\.command, default: ""), prompt: Text("例如 gemini 或 /opt/homebrew/bin/claude-code-acp"))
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
                        .disabled(testing || (draft?.command ?? "").trimmingCharacters(in: .whitespaces).isEmpty)

                        Spacer()
                    }

                    if let banner = statusBanner {
                        Text(banner.message)
                            .font(.caption)
                            .foregroundStyle(banner.ok ? Color.green : Color.red)
                            .textSelection(.enabled)
                    }

                    Text("外部智能体通过 ACP 协议接入（如 Gemini CLI：gemini --experimental-acp；Claude Code：claude-code-acp；Codex：codex-acp）。对话中主智能体可用 delegate_agent 或 subagent(agent: \"acp:名称\") 委派任务；其权限请求、文件读写、终端命令均受工作端权限、审批卡片、沙箱与检查点管控，并在「活动」面板记录审计日志。")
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
                Text("点「自动检测」在目标工作节点查找已安装的 Gemini CLI、Claude Code ACP、Codex ACP 等，或点 + 手动添加。")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    .padding(.horizontal, 24)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private var globalConfigChanged: Bool {
        globalConfig.mainModel.trimmingCharacters(in: .whitespacesAndNewlines) != savedGlobalConfig.mainModel
            || globalConfig.mainReasoningEffort != savedGlobalConfig.mainReasoningEffort
            || globalConfig.subagentModel.trimmingCharacters(in: .whitespacesAndNewlines) != savedGlobalConfig.subagentModel
            || globalConfig.subagentReasoningEffort != savedGlobalConfig.subagentReasoningEffort
            || globalConfig.compactionModel.trimmingCharacters(in: .whitespacesAndNewlines) != savedGlobalConfig.compactionModel
            || globalConfig.compactionReasoningEffort != savedGlobalConfig.compactionReasoningEffort
    }

    private var globalConfigEditor: some View {
        Form {
            Section("主模型") {
                TextField(
                    "模型名称 / ID",
                    text: $globalConfig.mainModel,
                    prompt: Text("留空由外部智能体决定，例如 gemini-3-pro")
                )
                .font(.callout.monospaced())
                Picker("思考强度", selection: $globalConfig.mainReasoningEffort) {
                    ForEach(AcpReasoningEffortOption.allCases) { opt in
                        Text(opt.title).tag(opt.rawValue)
                    }
                }
            }

            Section("Subagent 模型") {
                TextField(
                    "模型名称 / ID",
                    text: $globalConfig.subagentModel,
                    prompt: Text("留空由外部智能体决定，例如 gemini-3-flash")
                )
                .font(.callout.monospaced())
                Picker("思考强度", selection: $globalConfig.subagentReasoningEffort) {
                    ForEach(AcpReasoningEffortOption.allCases) { opt in
                        Text(opt.title).tag(opt.rawValue)
                    }
                }
            }

            Section("压缩上下文模型") {
                TextField(
                    "模型名称 / ID",
                    text: $globalConfig.compactionModel,
                    prompt: Text("留空由外部智能体决定，例如 gemini-2.5-flash")
                )
                .font(.callout.monospaced())
                Picker("思考强度", selection: $globalConfig.compactionReasoningEffort) {
                    ForEach(AcpReasoningEffortOption.allCases) { opt in
                        Text(opt.title).tag(opt.rawValue)
                    }
                }
            }

            Section {
                HStack(spacing: 10) {
                    Button(savingGlobalConfig ? "保存中…" : "保存") {
                        Task { await saveGlobalConfig() }
                    }
                    .keyboardShortcut("s", modifiers: .command)
                    .disabled(savingGlobalConfig || !globalConfigChanged)

                    Button("清空恢复默认") {
                        globalConfig = AcpGlobalConfigDTO()
                        globalStatusBanner = nil
                    }
                    .disabled(savingGlobalConfig || !globalConfig.hasAnyValue)

                    Spacer()
                }

                if let banner = globalStatusBanner {
                    Text(banner.message)
                        .font(.caption)
                        .foregroundStyle(banner.ok ? Color.green : Color.red)
                        .textSelection(.enabled)
                }

                Text("此配置保存在控制层数据库中，属于全局配置；所有用户调用任意外部 ACP 智能体（如 Antigravity）时统一生效。调用外部智能体时会通过 ACP 协议（session/set_model、session/set_config_option）以及 HARNESS_ACP_* 环境变量透传给外部智能体；留空表示不覆盖，沿用外部智能体默认设置。")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
    }

    private func saveGlobalConfig() async {
        savingGlobalConfig = true
        globalStatusBanner = nil
        defer { savingGlobalConfig = false }
        do {
            let payload = AcpGlobalConfigDTO(
                mainModel: globalConfig.mainModel.trimmingCharacters(in: .whitespacesAndNewlines),
                mainReasoningEffort: globalConfig.mainReasoningEffort,
                subagentModel: globalConfig.subagentModel.trimmingCharacters(in: .whitespacesAndNewlines),
                subagentReasoningEffort: globalConfig.subagentReasoningEffort,
                compactionModel: globalConfig.compactionModel.trimmingCharacters(in: .whitespacesAndNewlines),
                compactionReasoningEffort: globalConfig.compactionReasoningEffort
            )
            let saved = try await store.saveAcpGlobalConfig(payload, endpointID: endpointID)
            savedGlobalConfig = saved
            globalConfig = saved
            globalStatusBanner = (true, "已保存全局 ACP 模型配置")
        } catch is CancellationError {
            return
        } catch {
            globalStatusBanner = (false, "保存失败：\(error.localizedDescription)")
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
        globalStatusBanner = nil
        guard let id, id != Self.globalConfigSelectionID, let a = agents.first(where: { $0.id == id }) else {
            draft = nil
            argsText = ""
            envText = ""
            return
        }
        draft = a
        argsText = a.args.joined(separator: "\n")
        let sortedEnv = (a.env ?? [:]).sorted { $0.key < $1.key }
        envText = sortedEnv.map { "\($0.key)=\($0.value)" }.joined(separator: "\n")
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
        return d
    }

    private func reload(selectID: String? = nil) async {
        loading = true
        defer { loading = false }
        do {
            async let listTask = store.listAcpAgents(endpointID: endpointID)
            async let cfgTask = store.getAcpGlobalConfig(endpointID: endpointID)
            let list = try await listTask
            let cfg = (try? await cfgTask) ?? AcpGlobalConfigDTO()
            agents = list
            savedGlobalConfig = cfg
            globalConfig = cfg
            if let sid = selectID, list.contains(where: { $0.id == sid }) {
                selection = sid
            } else if let current = selection,
                      current == Self.globalConfigSelectionID || list.contains(where: { $0.id == current }) {
                selection = current
            } else {
                selection = list.first?.id ?? Self.globalConfigSelectionID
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

    private func testConnection() async {
        guard let payload = buildPayload() else { return }
        testing = true
        statusBanner = nil
        defer { testing = false }
        do {
            let wid = selectedWorkerID.isEmpty ? nil : selectedWorkerID
            let res = try await store.testAcpAgent(payload, workerID: wid, endpointID: endpointID)
            statusBanner = (res.ok, res.message)
        } catch is CancellationError {
            return
        } catch {
            statusBanner = (false, error.localizedDescription)
        }
    }
}
