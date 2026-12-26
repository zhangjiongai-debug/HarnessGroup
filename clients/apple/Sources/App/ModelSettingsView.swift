import SwiftUI

struct ModelSettingsView: View {
    let endpointID: String
    @EnvironmentObject private var store: EndpointStore
    @State private var profile = ModelProfileDTO()
    @State private var apiKey = ""
    @State private var original: ModelProfileDTO?
    @State private var pending: ModelProfileDTO?
    @State private var saving = false
    @State private var confirmingDelete = false
    @State private var error: String?
    @State private var saved = false
    @State private var options: [CatalogModel] = []
    @State private var showingMigration = false
    @State private var showingModels = false
    @State private var showingCompactionModels = false
    @State private var showingSubagentLightModels = false
    @State private var headerDraft = ""
    @State private var testing = false
    @State private var probeResult = ""
    private var parsedHeaders: [String: String]? {
        if headerDraft.trimmed.isEmpty { return [:] }
        return try? JSONDecoder().decode([String: String].self, from: Data(headerDraft.utf8))
    }
    @State private var fetchError: String?
    @State private var fetchTask: Task<Void, Never>?
    @State private var fetched = false

    private var endpointProfiles: [ModelProfileDTO] { store.modelProfiles(for: endpointID) }
    private var current: ModelProfileDTO? { endpointProfiles.first { $0.id == profile.id } }
    private var changed: Bool { profile != original || !apiKey.isEmpty || parsedHeaders == nil }
    private var canSave: Bool {
        !profile.name.trimmed.isEmpty && !profile.model.trimmed.isEmpty && profile.baseUrl.isServiceURL
            && profile.maxTokens >= 0 && parsedHeaders != nil
    }

    var body: some View {
        HStack(spacing: 0) {
            sidebar.frame(width: 220)
            Divider()
            VStack(spacing: 0) {
                HStack {
                    Text(profile.id.isEmpty ? "新建模型" : "模型配置").font(.headline)
                    Spacer()
                    Label(
                        store.usesServerModels ? store.directory.address : (store.endpoint(for: endpointID)?.baseURL ?? ""),
                        systemImage: "externaldrive.connected.to.line.below"
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .help("模型配置统一保存在 harness-server 的 SQLite 数据库中，控制端启动时加载至内存")
                    if store.usesServerModels {
                        Button { showingMigration = true } label: {
                            Label("从控制端迁移…", systemImage: "square.and.arrow.down.on.square")
                        }
                        .disabled(changed || testing)
                        .help(changed ? "请先保存或放弃当前修改" : "将指定控制端 SQLite 中的全部模型配置（含密钥与凭据）迁移到 harness-server")
                    }
                }.padding(.horizontal, 20).padding(.vertical, 12)
                editor
                Divider()
                controls
            }
        }
        .disabled(saving || (store.usesServerModels ? store.directoryBusy : store.isConnecting))
        .sheet(isPresented: $showingMigration, onDismiss: {
            if let updated = endpointProfiles.first(where: { $0.id == profile.id }) {
                load(updated)
            } else {
                selectActiveProfile()
            }
        }) {
            ModelMigrationView()
        }
        .onChange(of: current?.reasoningLevel) { _, _ in
            guard let current, original?.id == current.id else { return }
            if profile.reasoningLevel == original?.reasoningLevel {
                profile.reasoningLevel = current.reasoningLevel
            }
            original?.reasoningLevel = current.reasoningLevel
        }
        .onChange(of: profile.baseUrl) { resetCatalog() }
        .onChange(of: profile.kind) { _, newKind in
            if newKind == .chatGPT {
                if !profile.baseUrl.isServiceURL || profile.baseUrl.trimmed.contains("deepseek") || profile.baseUrl.trimmed.contains("anthropic") || profile.baseUrl.trimmed.contains("googleapis.com") {
                    profile.baseUrl = ChatGPTOAuthClient.defaultAPIBase
                }
                profile.stream = true
                apiKey = ""
            } else if newKind == .gemini {
                if !profile.baseUrl.isServiceURL || profile.baseUrl.trimmed.contains("openai.com") || profile.baseUrl.trimmed.contains("deepseek") || profile.baseUrl.trimmed.contains("anthropic") {
                    profile.baseUrl = "https://generativelanguage.googleapis.com/v1beta"
                }
            }
            resetCatalog()
        }
        .onChange(of: apiKey) { resetCatalog() }
        .onDisappear {
            fetchTask?.cancel(); fetchTask = nil
        }
        .onAppear {
            let busy = store.usesServerModels ? store.directoryBusy : store.isConnecting
            if !busy && original == nil { selectActiveProfile() }
        }
        .onChange(of: store.directoryReady) { _, ready in
            if store.usesServerModels && ready && original == nil { selectActiveProfile() }
        }
        .onChange(of: store.isConnecting) { _, connecting in
            if !store.usesServerModels && !connecting && original == nil { selectActiveProfile() }
        }
        .alert(
            "放弃未保存的修改？", isPresented: Binding(get: { pending != nil }, set: { if !$0 { pending = nil } }),
            presenting: pending
        ) { next in
            Button("取消", role: .cancel) {}
            Button("放弃修改", role: .destructive) { load(next) }
        } message: { _ in
            Text("切换配置后，当前表单中未保存的修改将丢失。")
        }
        .alert("删除模型配置？", isPresented: $confirmingDelete) {
            Button("取消", role: .cancel) {}
            Button("删除", role: .destructive) { remove() }
        } message: {
            Text("将从 harness-server 删除「\(profile.name)」和已保存的密钥。所有控制端与客户端都会同步生效。")
        }
        .alert("操作失败", isPresented: Binding(get: { error != nil }, set: { if !$0 { error = nil } })) {
            Button("好", role: .cancel) {}
        } message: {
            Text(error ?? "")
        }
    }

    private func select(_ item: ModelProfileDTO) {
        if original != nil && changed { pending = item } else { load(item) }
    }

    private var sidebar: some View {
        VStack(alignment: .leading, spacing: 0) {
            ScrollView {
                VStack(spacing: 4) {
                    ForEach(endpointProfiles) { item in
                        Button {
                            if profile.id != item.id { select(item) }
                        } label: {
                            HStack {
                                VStack(alignment: .leading, spacing: 4) {
                                    Text(item.name).fontWeight(.medium)
                                    Text(item.model).font(.caption).foregroundStyle(.secondary)
                                }.lineLimit(1)
                                Spacer()
                                if item.id == store.selectedModelProfileID {
                                    Image(systemName: "checkmark").foregroundStyle(.tint).help("当前用于对话")
                                }
                            }.padding(.vertical, 9)
                        }
                        .buttonStyle(HoverRow(selected: profile.id == item.id))
                    }
                    if profile.id.isEmpty {
                        Label(profile.name.isEmpty ? "新建模型" : profile.name, systemImage: "pencil")
                            .lineLimit(1).padding(10).frame(maxWidth: .infinity, alignment: .leading)
                            .background(Color.accentColor.opacity(0.11), in: RoundedRectangle(cornerRadius: 9))
                    }
                }.padding(10)
            }
            Divider()
            HStack {
                Menu {
                    Button("DeepSeek Chat") {
                        add("DeepSeek Chat", .openAICompatible, "https://api.deepseek.com/v1", "deepseek-chat")
                    }
                    Button("千问（百炼）") { add("千问", .openAICompatible, "https://dashscope.aliyuncs.com/compatible-mode/v1") }
                    Button("xAI") { add("xAI", .openAICompatible, "https://api.x.ai/v1") }
                    Button("ChatGPT 登录（使用 ChatGPT 套餐）") {
                        add("ChatGPT", .chatGPT, ChatGPTOAuthClient.defaultAPIBase)
                    }
                    Button("OpenAI Responses") { add("OpenAI", .openAIResponses, "https://api.openai.com/v1") }
                    Button("Anthropic Messages") { add("Anthropic", .anthropic, "https://api.anthropic.com") }
                    Button("Gemini Interactions") { add("Gemini", .gemini, "https://generativelanguage.googleapis.com/v1beta") }
                    Divider()
                    Button("自定义 OpenAI 兼容接口") { add("自定义", .openAICompatible, "https://") }
                } label: {
                    Image(systemName: "plus")
                }
                .menuStyle(.borderlessButton).frame(width: 32).help("从预设添加模型")
                Button {
                    confirmingDelete = true
                } label: {
                    Image(systemName: "minus")
                }
                .buttonStyle(.borderless).disabled(current == nil).help("删除模型")
                Spacer()
                if current != nil && store.selectedModelProfileID != profile.id {
                    Button("使用此模型") { store.selectModel(profile.id) }
                        .disabled(changed).controlSize(.small)
                }
            }.padding(10)
        }
    }

    private var editor: some View {
        Form {
            Section {
                TextField("名称", text: $profile.name)
                Picker("接口类型", selection: $profile.kind) {
                    ForEach(ProviderKindDTO.allCases) { Text($0.displayName).tag($0) }
                }
                if profile.kind != .chatGPT {
                    TextField("Base URL", text: $profile.baseUrl).font(.callout.monospaced())
                    SecureField("API 密钥", text: $apiKey, prompt: Text(profile.hasApiKey ? "已配置 · 留空保留原密钥" : "未设置"))
                } else {
                    ChatGPTAccountSection(
                        endpointID: endpointID,
                        profile: $profile,
                        ensureSavedProfile: ensureSavedForChatGPT,
                        onProfileUpdated: applyOAuthProfileUpdate,
                        onSignedIn: { fetchModels(autoSelectFirst: true) }
                    )
                }
                modelListField
                HStack {
                    Button(testing ? "推理中…" : "测试推理连接") {
                        let id = profile.id
                        testing = true
                        probeResult = ""
                        Task {
                            defer { testing = false }
                            do {
                                try await store.testModel(id, endpointID: endpointID)
                                if profile.id == id { probeResult = "已收到模型回复" }
                            } catch {
                                if profile.id == id { probeResult = error.localizedDescription }
                            }
                        }
                    }.disabled(testing || changed || current == nil)
                    Text(changed || current == nil ? "保存配置后可测试" : (probeResult.isEmpty ? "发送一次简短请求，可能产生费用" : probeResult))
                        .font(.caption).foregroundStyle(.secondary)
                }
                if profile.kind.supportsReasoning {
                    let choices = ReasoningOptions(profile: profile, catalog: options)
                    let selected = choices.validated(profile.reasoningLevel)
                    Picker("任务思考级别", selection: Binding(get: { selected }, set: { profile.reasoningLevel = $0 })) {
                        ForEach(choices.pickerLevels(including: selected)) { level in Text(choices.title(level)).tag(level).help(choices.detail(level)) }
                    }
                }
                compactionModelField
                if profile.kind.supportsReasoning {
                    let choices = ReasoningOptions(profile: profile, catalog: options, compaction: true)
                    let selected = profile.compactionReasoningLevel.map(choices.validated)
                    Picker("压缩思考级别", selection: Binding(get: { selected }, set: { profile.compactionReasoningLevel = $0 })) {
                        Text("跟随任务模型").tag(Optional<ReasoningLevel>.none)
                        Divider()
                        ForEach(choices.pickerLevels(including: selected)) { level in Text(choices.title(level)).tag(Optional(level)).help(choices.detail(level)) }
                    }
                    .help(selected.map(choices.detail) ?? "使用与任务模型相同的思考级别")
                }
                subagentLightModelField
            } footer: {
                if let fetchError {
                    Text(fetchError).foregroundStyle(.orange).textSelection(.enabled)
                } else if profile.kind != .chatGPT && !profile.baseUrl.isServiceURL {
                    Text("请填写完整的 HTTP 或 HTTPS 地址。").foregroundStyle(.orange)
                } else if profile.kind == .chatGPT && !profile.isCredentialReady {
                    Text("登录后可自动获取 ChatGPT 套餐可用模型列表。").foregroundStyle(.secondary)
                } else {
                    if !options.isEmpty {
                        Text("可选 \(options.count) 个模型，也可手动输入模型 ID。")
                    } else {
                        Text(usesSavedConnection ? "控制层使用已保存的配置获取模型列表。" : "控制层将使用当前填写的地址和密钥查询，不会自动保存。")
                    }
                }
            }
            if let vendor = profile.billingVendor {
                if let current, current.baseUrl == profile.baseUrl, current.kind == profile.kind {
                    BillingSection(endpointID: endpointID, profile: current, vendor: vendor).id([current.id, current.baseUrl])
                } else {
                    Text("保存模型后，可为它单独配置余额查询凭据。").foregroundStyle(.secondary)
                }
            }
            Section {
                if profile.kind != .chatGPT {
                    Toggle("自定义温度", isOn: Binding(get: { profile.temperature != nil },
                        set: { profile.temperature = $0 ? 0.7 : nil }))
                    if let temperature = profile.temperature {
                        TextField("温度", value: Binding(get: { temperature }, set: { profile.temperature = $0 }), format: .number)
                    }
                }
                TextField("额外请求头", text: $headerDraft, prompt: Text(#"{"X-Project":"demo"}"#), axis: .vertical)
                    .font(.callout.monospaced())
                    .onChange(of: headerDraft) { _, _ in
                        if let headers = parsedHeaders, headers != (profile.extraHeaders ?? [:]) {
                            profile.extraHeaders = headers.isEmpty ? nil : headers
                        }
                    }
                if parsedHeaders == nil { Text("请输入键和值均为字符串的 JSON 对象。").foregroundStyle(.orange) }
                Text("请求头随模型配置明文保存，请勿填写密钥。").font(.caption).foregroundStyle(.secondary)
                Toggle("设为默认模型", isOn: $profile.isDefault)
                if profile.kind != .chatGPT {
                    Toggle("流式输出", isOn: $profile.stream)
                    HStack {
                        Toggle(
                            "限制单次输出", isOn: Binding(get: { profile.maxTokens > 0 }, set: { profile.maxTokens = $0 ? 8192 : 0 }))
                        if profile.maxTokens > 0 {
                            TextField("Token", value: $profile.maxTokens, format: .number.grouping(.never))
                                .labelsHidden().frame(width: 85).multilineTextAlignment(.trailing)
                            Text("Token").foregroundStyle(.secondary)
                        }
                    }
                }
                if profile.kind == .openAICompatible {
                    Toggle("使用 max_completion_tokens", isOn: $profile.useMaxCompletionTokens)
                }
            }
        }.formStyle(.grouped)
    }

    private var usesSavedConnection: Bool {
        !profile.id.isEmpty && apiKey.trimmed.isEmpty && profile.baseUrl.trimmed == original?.baseUrl.trimmed
            && profile.kind == original?.kind
    }

    private var modelListField: some View {
        HStack(spacing: 8) {
            TextField("任务模型", text: $profile.model, prompt: Text("输入或选择模型")).font(.callout.monospaced())
            Button {
                showingModels = true
            } label: {
                Image(systemName: "chevron.up.chevron.down")
            }
            .disabled(options.isEmpty)
            .help("从列表选择任务模型")
            .popover(isPresented: $showingModels, arrowEdge: .bottom) {
                ModelOptionsView(options: options, selected: $profile.model)
            }
            Button(fetchTask == nil ? "获取模型列表" : "取消获取") {
                if fetchTask != nil {
                    fetchTask?.cancel()
                    fetchTask = nil
                } else {
                    fetchModels()
                }
            }.disabled(profile.kind == .chatGPT ? (profile.id.isEmpty || !profile.isCredentialReady) : !profile.baseUrl.isServiceURL)
        }
    }

    private var compactionModelField: some View {
        HStack(spacing: 8) {
            TextField("压缩模型", text: $profile.compactionModel, prompt: Text("留空自动选择")).font(.callout.monospaced())
            if !profile.compactionModel.isEmpty {
                Button {
                    profile.compactionModel = ""
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .foregroundStyle(.secondary)
                }
                .buttonStyle(.plain)
                .help("清除，改为自动选择")
            }
            Button {
                showingCompactionModels = true
            } label: {
                Image(systemName: "chevron.up.chevron.down")
            }
            .disabled(options.isEmpty)
            .help("从同一供应商的模型列表选择压缩模型")
            .popover(isPresented: $showingCompactionModels, arrowEdge: .bottom) {
                ModelOptionsView(options: options, selected: $profile.compactionModel, allowClear: true)
            }
        }
    }

    private var subagentLightModelField: some View {
        HStack(spacing: 8) {
            TextField("子任务轻量模型", text: $profile.subagentLightModel, prompt: Text("留空跟随主模型")).font(.callout.monospaced())
            if !profile.subagentLightModel.isEmpty {
                Button {
                    profile.subagentLightModel = ""
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .foregroundStyle(.secondary)
                }
                .buttonStyle(.plain)
                .help("清除，改为跟随主模型")
            }
            Button {
                showingSubagentLightModels = true
            } label: {
                Image(systemName: "chevron.up.chevron.down")
            }
            .disabled(options.isEmpty)
            .help("从同一供应商的模型列表选择子任务低级别模型")
            .popover(isPresented: $showingSubagentLightModels, arrowEdge: .bottom) {
                ModelOptionsView(options: options, selected: $profile.subagentLightModel, allowClear: true)
            }
        }
    }

    private func resetCatalog() {
        fetchTask?.cancel()
        fetchTask = nil
        fetchError = nil
        showingModels = false
        showingCompactionModels = false
        showingSubagentLightModels = false
        fetched = false
        let scope = store.modelCacheScope(for: endpointID)
        options = apiKey.trimmed.isEmpty ? ModelCatalog.cached(endpointID: scope, profile: profile) : []
        if profile.kind == .chatGPT && !profile.id.isEmpty && profile.isCredentialReady
            && !ReasoningOptions(profile: profile, catalog: options).hasCatalogLevels
        {
            fetchModels(autoSelectFirst: false, showPopover: false)
        }
    }

    private func ensureSavedForChatGPT() async throws -> ModelProfileDTO {
        var draft = profile
        if draft.name.trimmed.isEmpty { draft.name = "ChatGPT" }
        draft.baseUrl = ChatGPTOAuthClient.defaultAPIBase
        draft.stream = true
        if !draft.id.isEmpty && original?.kind == .chatGPT && !changed {
            return draft
        }
        let saved = try await store.saveModelProfile(draft, apiKey: "", endpointID: endpointID)
        profile = saved
        original = saved
        return saved
    }

    private func applyOAuthProfileUpdate(_ updated: ModelProfileDTO) {
        profile.id = updated.id
        profile.oauthConnected = updated.oauthConnected
        profile.oauthEmail = updated.oauthEmail
        profile.oauthPlanUsageEnabled = updated.oauthPlanUsageEnabled
        profile.oauthExpiresAtUnixMs = updated.oauthExpiresAtUnixMs
        profile.oauthReauthRequired = updated.oauthReauthRequired
        original?.id = updated.id
        original?.oauthConnected = updated.oauthConnected
        original?.oauthEmail = updated.oauthEmail
        original?.oauthPlanUsageEnabled = updated.oauthPlanUsageEnabled
        original?.oauthExpiresAtUnixMs = updated.oauthExpiresAtUnixMs
        original?.oauthReauthRequired = updated.oauthReauthRequired
    }

    private func fetchModels(autoSelectFirst: Bool = false, showPopover: Bool = true) {
        if showPopover { fetchError = nil }
        let useSaved = profile.kind == .chatGPT || usesSavedConnection
        let source: ModelCatalog.Source =
            useSaved
            ? .saved(id: profile.id)
            : .preview(kind: profile.kind, baseUrl: profile.baseUrl.trimmed, apiKey: apiKey.trimmed)
        fetchTask = Task {
            defer { if !Task.isCancelled { fetchTask = nil } }
            do {
                let result = try await store.listProviderModels(source, endpointID: endpointID)
                guard !Task.isCancelled else { return }
                guard !result.isEmpty else {
                    if showPopover { fetchError = "服务未返回可用模型，可手动输入模型 ID。" }
                    return
                }
                options = result
                fetched = true
                let scope = store.modelCacheScope(for: endpointID)
                if useSaved { ModelCatalog.cache(result, endpointID: scope, profile: profile) }
                if autoSelectFirst && profile.model.trimmed.isEmpty, let first = result.first {
                    profile.model = first.id
                    if let saved = try? await store.saveModelProfile(profile, apiKey: "", endpointID: endpointID) {
                        profile = saved
                        original = saved
                    }
                } else if showPopover {
                    showingModels = true
                }
            } catch {
                guard !Task.isCancelled else { return }
                guard showPopover else { return }
                if case ConnectClientError.serverError(let code, let message, let status) = error {
                    fetchError =
                        status == 404 && code != "not_found" || code == "unimplemented"
                        ? "当前控制层尚不支持获取模型列表，请更新控制层。" : message
                } else {
                    fetchError = error.localizedDescription
                }
            }
        }
    }

    private var controls: some View {
        HStack {
            if saving {
                ProgressView().controlSize(.small)
            } else if saved && !changed {
                Label("已保存", systemImage: "checkmark.circle").foregroundStyle(.green)
            } else if changed || current == nil {
                Text("尚未保存").foregroundStyle(.secondary)
            }
            Spacer()
            Button("还原") { if let original { load(original) } }
                .disabled(!changed)
            Button("保存配置") {
                saving = true
                profile.name = profile.name.trimmed
                profile.baseUrl = profile.baseUrl.trimmed
                profile.model = profile.model.trimmed
                profile.compactionModel = profile.compactionModel.trimmed
                profile.subagentLightModel = profile.subagentLightModel.trimmed
                Task {
                    defer { saving = false }
                    do {
                        var draft = profile
                        if draft.kind == .chatGPT && !options.isEmpty {
                            let mainChoices = ReasoningOptions(profile: draft, catalog: options)
                            if mainChoices.hasCatalogLevels {
                                draft.reasoningLevel = mainChoices.validated(draft.reasoningLevel)
                            }
                            let compression = ReasoningOptions(profile: draft, catalog: options, compaction: true)
                            if compression.hasCatalogLevels {
                                draft.compactionReasoningLevel = draft.compactionReasoningLevel.map(compression.validated)
                            }
                        }
                        let result = try await store.saveModelProfile(draft, apiKey: apiKey, endpointID: endpointID)
                        let scope = store.modelCacheScope(for: endpointID)
                        if let original,
                            ModelCatalog.cacheKey(endpointID: scope, profile: original)
                                != ModelCatalog.cacheKey(endpointID: scope, profile: result)
                        {
                            ModelCatalog.cache([], endpointID: scope, profile: original)
                        }
                        if fetched || !apiKey.trimmed.isEmpty {
                            ModelCatalog.cache(options, endpointID: scope, profile: result)
                        }
                        load(result)
                        saved = true
                    } catch { self.error = error.localizedDescription }
                }
            }
            .keyboardShortcut("s", modifiers: .command)
            .buttonStyle(.borderedProminent)
            .disabled(fetchTask != nil || (!changed && current != nil) || !canSave)
        }.padding(.horizontal, 18).padding(.vertical, 12)
    }

    private func selectActiveProfile() {
        if let item = endpointProfiles.first(where: { $0.id == store.selectedModelProfileID })
            ?? endpointProfiles.first(where: \.isDefault)
            ?? endpointProfiles.first
        {
            load(item)
        } else {
            add("DeepSeek Chat", .openAICompatible, "https://api.deepseek.com/v1", "deepseek-chat")
        }
    }

    private func add(_ name: String, _ kind: ProviderKindDTO, _ url: String, _ model: String = "") {
        select(ModelProfileDTO(name: name, kind: kind, baseUrl: url, model: model, isDefault: endpointProfiles.isEmpty))
    }

    private func load(_ item: ModelProfileDTO) {
        apiKey = ""
        saved = false
        original = item
        profile = item
        headerDraft = ""
        if let headers = item.extraHeaders, !headers.isEmpty, let data = try? JSONEncoder().encode(headers) {
            headerDraft = String(decoding: data, as: UTF8.self)
        }
        probeResult = ""
        resetCatalog()
    }

    private func remove() {
        saving = true
        Task {
            defer { saving = false }
            do {
                try await store.deleteModelProfile(profile.id, endpointID: endpointID)
                original = nil
                selectActiveProfile()
            } catch { self.error = error.localizedDescription }
        }
    }
}

extension String {
    var trimmed: String { trimmingCharacters(in: .whitespacesAndNewlines) }

    var isServiceURL: Bool {
        guard let url = URLComponents(string: trimmed) else { return false }
        return ["http", "https"].contains(url.scheme?.lowercased()) && url.host?.isEmpty == false
            && url.user == nil && url.password == nil && url.fragment == nil
    }
}

private struct ModelOptionsView: View {
    let options: [CatalogModel]
    @Binding var selected: String
    var allowClear: Bool = false
    @State private var query = ""
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let matches =
            query.trimmed.isEmpty ? options : options.filter { $0.label.localizedCaseInsensitiveContains(query.trimmed) }
        VStack(spacing: 8) {
            TextField("搜索 \(options.count) 个模型", text: $query).textFieldStyle(.roundedBorder)
            ScrollView {
                LazyVStack(spacing: 2) {
                    if allowClear && query.trimmed.isEmpty {
                        Button {
                            selected = ""
                            dismiss()
                        } label: {
                            HStack {
                                Text("跟随任务模型（留空）").foregroundStyle(.secondary)
                                Spacer()
                                if selected.trimmed.isEmpty { Image(systemName: "checkmark").foregroundStyle(.tint) }
                            }
                        }.buttonStyle(HoverRow(selected: selected.trimmed.isEmpty))
                        Divider().padding(.vertical, 2)
                    }
                    if matches.isEmpty { Text("没有匹配的模型").foregroundStyle(.secondary).padding() }
                    ForEach(matches) { item in
                        Button {
                            selected = item.id
                            dismiss()
                        } label: {
                            HStack {
                                Text(item.label).lineLimit(1).truncationMode(.middle)
                                Spacer()
                                if selected == item.id { Image(systemName: "checkmark").foregroundStyle(.tint) }
                            }
                        }.buttonStyle(HoverRow(selected: item.id == selected)).help(item.label)
                    }
                }
            }.frame(height: min(300, CGFloat(options.count) * 34))
        }.padding(12).frame(width: 380)
    }
}

private struct BillingSection: View {
    let endpointID: String
    let profile: ModelProfileDTO
    let vendor: BillingVendor
    @EnvironmentObject private var store: EndpointStore
    @State private var account = ""
    @State private var secret = ""
    @State private var configured: Bool?
    @State private var busy = false
    @State private var failed = false

    var body: some View {
        Section {
            TextField(vendor == .qwen ? "AccessKey ID" : "Team ID", text: $account)
            SecureField(vendor == .qwen ? "AccessKey Secret" : "Management Key", text: $secret)
            HStack {
                Text(failed ? "操作失败，请检查凭据格式和控制端版本" : configured.map { $0 ? "已配置" : "未配置" } ?? "正在读取…")
                    .font(.caption).foregroundStyle(failed ? Color.orange : .secondary)
                Spacer()
                if configured == true {
                    Button("清除", role: .destructive) { Task { await update("clear") } }
                }
                Button("保存余额凭据") { Task { await update("save") } }
                    .disabled(account.trimmed.isEmpty || secret.trimmed.isEmpty)
            }
        } header: {
            Text(vendor == .qwen ? "阿里云账户余额" : "xAI 预付余额")
        } footer: {
            Text("独立于模型密钥，单独保存到 harness-server 并加密。请仅授予账单读取权限。更改服务地址或接口类型会清除余额凭据。")
        }
        .disabled(busy)
        .task { await update("status") }
    }

    private func update(_ action: String) async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        do {
            configured = try await store.billingSettings(
                profile,
                action: action,
                account: action == "save" ? account.trimmed : "",
                secret: action == "save" ? secret.trimmed : "",
                endpointID: endpointID
            )
            failed = false
            if action != "status" { account = ""; secret = "" }
        } catch { failed = true }
    }
}
