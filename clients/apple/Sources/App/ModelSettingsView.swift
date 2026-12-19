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
    @State private var showingModels = false
    @State private var fetchError: String?
    @State private var fetchTask: Task<Void, Never>?
    @State private var fetched = false

    private var current: ModelProfileDTO? { store.modelProfiles.first { $0.id == profile.id } }
    private var changed: Bool { profile != original || !apiKey.isEmpty }
    private var canSave: Bool {
        !profile.name.trimmed.isEmpty && !profile.model.trimmed.isEmpty && profile.baseUrl.isServiceURL
            && profile.maxTokens >= 0
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 0) {
                sidebar.frame(width: 220)
                Divider()
                VStack(spacing: 0) {
                    HStack {
                        Text(profile.id.isEmpty ? "新建模型" : "模型配置").font(.headline)
                        Spacer()
                        Label(store.currentEndpoint.baseURL, systemImage: "server.rack")
                            .font(.caption).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                    }.padding(.horizontal, 20).padding(.vertical, 12)
                    editor
                    Divider()
                    controls
                }
            }
            .disabled(saving || store.isConnecting || store.updatingReasoning)
            Divider()
            compactionSettingsBar
                .disabled(store.isConnecting)
        }
        .onChange(of: current?.reasoningEffort) { _, _ in
            guard let current, original?.id == current.id else { return }
            if profile.reasoningEffort == original?.reasoningEffort {
                profile.reasoningEffort = current.reasoningEffort
            }
            original?.reasoningEffort = current.reasoningEffort
        }
        .onChange(of: profile.baseUrl) { resetCatalog() }
        .onChange(of: profile.kind) { _, newKind in
            if newKind == .chatGPT {
                if !profile.baseUrl.isServiceURL || profile.baseUrl.trimmed.contains("deepseek") || profile.baseUrl.trimmed.contains("anthropic") {
                    profile.baseUrl = ChatGPTOAuthClient.defaultAPIBase
                }
                profile.stream = true
                apiKey = ""
            }
            resetCatalog()
        }
        .onChange(of: apiKey) { resetCatalog() }
        .onDisappear {
            fetchTask?.cancel(); fetchTask = nil
        }
        .onAppear {
            if !store.isConnecting && original == nil { selectActiveProfile() }
        }
        .onChange(of: store.isConnecting) { _, connecting in
            if !connecting && original == nil { selectActiveProfile() }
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
            Text("将从当前控制层删除「\(profile.name)」和已保存的密钥。使用该配置的其他客户端也会受到影响。")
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
                    ForEach(store.modelProfiles) { item in
                        Button {
                            if profile.id != item.id { select(item) }
                        } label: {
                            HStack {
                                VStack(alignment: .leading, spacing: 4) {
                                    Text(item.name).fontWeight(.medium)
                                    Text(item.model).font(.caption).foregroundStyle(.secondary)
                                }.lineLimit(1)
                                Spacer()
                                HStack(spacing: 6) {
                                    if item.id == store.compactionSettings.modelProfileId {
                                        Image(systemName: "rectangle.compress.vertical")
                                            .font(.caption)
                                            .foregroundStyle(.secondary)
                                            .help("用于压缩上下文")
                                    }
                                    if item.id == store.selectedModelProfileID {
                                        Image(systemName: "checkmark").foregroundStyle(.tint).help("当前用于处理任务")
                                    }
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
                    Button("ChatGPT 登录（使用 ChatGPT 套餐）") {
                        add("ChatGPT", .chatGPT, ChatGPTOAuthClient.defaultAPIBase)
                    }
                    Button("OpenAI Responses") { add("OpenAI", .openAIResponses, "https://api.openai.com/v1") }
                    Button("Anthropic Messages") { add("Anthropic", .anthropic, "https://api.anthropic.com") }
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
                    Button("设为任务模型") { store.selectedModelProfileID = profile.id }
                        .disabled(changed).controlSize(.small).help("将此模型用于处理任务")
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
            Section {
                Toggle("设为控制层默认模型", isOn: $profile.isDefault)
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
                if profile.kind.usesResponsesAPI {
                    Picker("推理强度", selection: $profile.reasoningLevel) {
                        ForEach(ReasoningLevel.allCases) { level in Text(level.title).tag(level) }
                    }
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
            TextField("模型 ID", text: $profile.model, prompt: Text("输入或选择模型")).font(.callout.monospaced())
            Button {
                showingModels = true
            } label: {
                Image(systemName: "chevron.up.chevron.down")
            }
            .disabled(options.isEmpty)
            .help("从列表选择模型")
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

    private func resetCatalog() {
        fetchTask?.cancel()
        fetchTask = nil
        fetchError = nil
        showingModels = false
        fetched = false
        options = apiKey.trimmed.isEmpty ? ModelCatalog.cached(endpointID: endpointID, profile: profile) : []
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

    private func fetchModels(autoSelectFirst: Bool = false) {
        fetchError = nil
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
                    fetchError = "服务未返回可用模型，可手动输入模型 ID。"
                    return
                }
                options = result
                fetched = true
                if useSaved { ModelCatalog.cache(result, endpointID: endpointID, profile: profile) }
                if autoSelectFirst && profile.model.trimmed.isEmpty, let first = result.first {
                    profile.model = first.id
                    if let saved = try? await store.saveModelProfile(profile, apiKey: "", endpointID: endpointID) {
                        profile = saved
                        original = saved
                    }
                } else {
                    showingModels = true
                }
            } catch {
                guard !Task.isCancelled else { return }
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

    private var compactionSettingsBar: some View {
        let taskProfile = store.modelProfiles.first { $0.id == store.selectedModelProfileID }
        let effective = store.effectiveCompactionProfile
        let supportsReasoning = effective?.kind.usesResponsesAPI == true
        return VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 14) {
                Label("上下文压缩", systemImage: "rectangle.compress.vertical")
                    .font(.subheadline.weight(.semibold))
                    .fixedSize()
                Picker(
                    "压缩模型",
                    selection: Binding(
                        get: { store.compactionSettings.modelProfileId },
                        set: { store.setCompactionModelProfileID($0) }
                    )
                ) {
                    Text(taskProfile.map { "跟随任务模型（\(compactionOptionTitle($0))）" } ?? "跟随任务模型").tag("")
                    if !store.modelProfiles.isEmpty {
                        Divider()
                        ForEach(store.modelProfiles) { item in
                            Text(compactionOptionTitle(item)).tag(item.id)
                        }
                    }
                }
                .disabled(store.modelProfiles.isEmpty)
                .frame(maxWidth: 340)
                if supportsReasoning {
                    Picker(
                        "思考级别",
                        selection: Binding(
                            get: { store.compactionSettings.reasoningLevel },
                            set: { store.setCompactionReasoningLevel($0) }
                        )
                    ) {
                        Text("跟随所选模型").tag(Optional<ReasoningLevel>.none)
                        Divider()
                        ForEach(ReasoningLevel.allCases) { level in
                            Text(level.title).tag(Optional(level))
                        }
                    }
                    .fixedSize()
                    .help(store.compactionSettings.reasoningLevel?.menuDetail ?? "使用所选压缩模型自身配置的思考级别")
                }
                Spacer(minLength: 0)
            }
            Text(
                supportsReasoning
                    ? "与处理任务的模型和思考级别分开，仅用于「压缩上下文」，修改后立即生效。"
                    : "与处理任务的模型分开，仅用于「压缩上下文」，修改后立即生效。当前所选压缩模型不支持思考级别。"
            )
            .font(.caption)
            .foregroundStyle(.secondary)
        }
        .padding(.horizontal, 18)
        .padding(.vertical, 10)
        .background(.bar)
    }

    private func compactionOptionTitle(_ item: ModelProfileDTO) -> String {
        let model = item.model.trimmed
        if model.isEmpty || model == item.name { return item.name }
        return "\(item.name)（\(model)）"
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
                Task {
                    defer { saving = false }
                    do {
                        let result = try await store.saveModelProfile(profile, apiKey: apiKey, endpointID: endpointID)
                        if let original,
                            ModelCatalog.cacheKey(endpointID: endpointID, profile: original)
                                != ModelCatalog.cacheKey(endpointID: endpointID, profile: result)
                        {
                            ModelCatalog.cache([], endpointID: endpointID, profile: original)
                        }
                        if fetched || !apiKey.trimmed.isEmpty {
                            ModelCatalog.cache(options, endpointID: endpointID, profile: result)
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
        if let item = store.modelProfiles.first(where: { $0.id == store.selectedModelProfileID })
            ?? store.modelProfiles.first
        {
            load(item)
        } else {
            add("DeepSeek Chat", .openAICompatible, "https://api.deepseek.com/v1", "deepseek-chat")
        }
    }

    private func add(_ name: String, _ kind: ProviderKindDTO, _ url: String, _ model: String = "") {
        select(ModelProfileDTO(name: name, kind: kind, baseUrl: url, model: model, isDefault: store.modelProfiles.isEmpty))
    }

    private func load(_ item: ModelProfileDTO) {
        apiKey = ""
        saved = false
        original = item
        profile = item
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
    @State private var query = ""
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        let matches =
            query.trimmed.isEmpty ? options : options.filter { $0.label.localizedCaseInsensitiveContains(query.trimmed) }
        VStack(spacing: 8) {
            TextField("搜索 \(options.count) 个模型", text: $query).textFieldStyle(.roundedBorder)
            ScrollView {
                LazyVStack(spacing: 2) {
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
