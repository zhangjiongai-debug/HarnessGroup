import SwiftUI

struct ModelAlignmentView: View {
    @EnvironmentObject private var store: EndpointStore
    @Environment(\.dismiss) private var dismiss
    let endpoints: [EndpointConfig]
    @State private var included: Set<String>
    @State private var clients: [String: HarnessConnectClient] = [:]
    @State private var plan: ModelAlignment?
    @State private var results: [ModelAlignment.Result] = []
    @State private var busy = false
    @State private var error: String?
    @State private var confirming = false

    init(endpoints: [EndpointConfig]) {
        self.endpoints = endpoints
        _included = State(initialValue: Set(endpoints.map(\.id)))
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("多控制端模型对齐").font(.title2.bold())
            Text("合并所选控制端的已保存配置，不删除模型。优先按 ID 匹配，再匹配唯一同名配置。API Key 和 ChatGPT 登录不跨端复制，新增后需在各端单独配置。")
                .font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    GroupBox("参与同步的控制端") {
                        ForEach(endpoints) { endpoint in
                            HStack {
                                Toggle(endpoint.name, isOn: Binding(get: { included.contains(endpoint.id) }, set: { enabled in
                                    if enabled { included.insert(endpoint.id) } else { included.remove(endpoint.id) }
                                    plan = nil
                                    results = []
                                    error = nil
                                }))
                                Text(endpoint.baseURL).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                                Spacer()
                                if let snapshot = plan?.snapshots.first(where: { $0.endpointID == endpoint.id }) {
                                    Text("\(snapshot.profiles.count) 个配置").foregroundStyle(.secondary)
                                }
                            }.padding(4)
                        }
                    }
                    if !results.isEmpty {
                        report
                    } else if let error {
                        Label(error, systemImage: "exclamationmark.triangle").foregroundStyle(.red)
                    } else if let plan {
                        preview(plan)
                    } else if !busy {
                        Text(included.count < 2 ? "请连接并勾选至少两个控制端。" : "点击「整合配置」查看合并结果。")
                            .foregroundStyle(.secondary)
                    }
                }.frame(maxWidth: .infinity, alignment: .leading).padding(.trailing, 6)
            }.disabled(busy)
            Divider()
            controls
        }
        .padding(20).frame(width: 740, height: 570)
        .interactiveDismissDisabled(busy)
        .task { if included.count >= 2 { await prepare() } }
        .alert("同步模型配置？", isPresented: $confirming) {
            Button("取消", role: .cancel) {}
            Button("确认同步") { Task { await synchronize() } }
        } message: {
            let copiesHeaders = plan?.targets?.contains { $0.changes.contains { $0.extraHeaders != nil } } == true
            Text("将按所选配置更新 \(included.count) 个控制端，覆盖冲突的设置。" + (copiesHeaders ? "\n注意：额外请求头将连同原值一起复制，可能含敏感信息。请确认所有目标均可信。" : ""))
        }
    }

    private var controls: some View {
        let changes = plan?.targets?.reduce(0) { $0 + $1.changes.count }
        return HStack {
            Button(plan == nil ? "整合配置" : "重新整合") { Task { await prepare() } }
                .disabled(included.count < 2)
            if busy {
                ProgressView().controlSize(.small)
                Text(plan == nil ? "正在读取…" : "正在同步并核对…")
            } else if let changes, results.isEmpty {
                Text(changes == 0 ? "配置已对齐" : "共需写入 \(changes) 项").foregroundStyle(.secondary)
            } else if plan != nil && results.isEmpty {
                Text("请完成所有冲突选择").foregroundStyle(.orange)
            }
            Spacer()
            Button("关闭") { dismiss() }.keyboardShortcut(.cancelAction)
            Button("同步") { confirming = true }
                .buttonStyle(.borderedProminent)
                .disabled((changes ?? 0) == 0 || !results.isEmpty)
        }.disabled(busy)
    }

    @ViewBuilder private func preview(_ value: ModelAlignment) -> some View {
        let conflicts = value.groups.filter(\.conflict)
        Text("合并后 \(value.groups.count) 个配置 · \(conflicts.count) 个配置冲突").font(.headline)
        if value.defaults.count > 1 {
            GroupBox("默认模型不同 · 请选择一个") {
                ForEach(value.defaults) { group in
                    let names = group.sources.filter(\.profile.isDefault).map { name($0.id) }
                    choice(value.defaultID == group.id, action: { plan?.defaultID = group.id }) {
                        Text("\(value.selected(group)?.profile.name ?? group.sources[0].profile.name)  ·  \(names.joined(separator: "、"))")
                    }
                }
            }
        }
        ForEach(conflicts) { group in
            GroupBox("\(group.sources[0].profile.name) · 选择要采用的配置") {
                ForEach(group.sources) { source in
                    choice(value.choices[group.id] == source.id, action: { plan?.choices[group.id] = source.id }) {
                        VStack(alignment: .leading, spacing: 4) {
                            Text("\(name(source.id))  ·  \(source.profile.name)  /  \(source.profile.model)").fontWeight(.medium)
                            Text("\(source.profile.kind.displayName)  ·  \(source.profile.baseUrl)")
                            Text(parameters(source.profile)).font(.caption).foregroundStyle(.secondary)
                        }.fixedSize(horizontal: false, vertical: true)
                    }
                }
            }
        }
        ForEach(value.groups.filter { !$0.conflict }) { group in
            let profile = group.sources[0].profile
            HStack(alignment: .top) {
                Text("\(profile.name)  /  \(profile.model)")
                if value.defaultID == group.id { Text("默认").foregroundStyle(.tint) }
                Spacer()
                Text(group.sources.map { name($0.id) }.joined(separator: "、")).foregroundStyle(.secondary)
            }.help(profile.baseUrl)
        }
    }

    private func choice<Content: View>(_ selected: Bool, action: @escaping () -> Void, @ViewBuilder content: () -> Content) -> some View {
        Button(action: action) {
            HStack(alignment: .top, spacing: 10) {
                Image(systemName: selected ? "checkmark.circle.fill" : "circle")
                    .foregroundStyle(selected ? Color.accentColor : .secondary)
                content()
                Spacer(minLength: 0)
            }.padding(7).contentShape(Rectangle())
        }.buttonStyle(.plain).accessibilityAddTraits(selected ? .isSelected : [])
    }

    private func parameters(_ profile: ModelProfileDTO) -> String {
        let temperature = profile.temperature.map { String($0) } ?? "默认"
        let headers = (profile.extraHeaders ?? [:]).keys.sorted().joined(separator: ", ")
        let parts = [
            profile.stream ? "流式" : "非流式", "温度 \(temperature)",
            "\(profile.useMaxCompletionTokens ? "max_completion_tokens" : "max_tokens") \(profile.maxTokens)",
            "推理 \(profile.providerLevel ?? profile.reasoningEffort ?? "自动")",
            "压缩 \(profile.compactionModel.isEmpty ? "跟随" : profile.compactionModel) / \(profile.compactionProviderLevel ?? profile.compactionReasoningEffort ?? "跟随")",
            "轻量 \(profile.subagentLightModel.isEmpty ? "跟随" : profile.subagentLightModel)",
            headers.isEmpty ? "无额外请求头" : "请求头（值已隐藏）\(headers)"
        ]
        return parts.joined(separator: " · ")
    }

    private var report: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(results.allSatisfy { $0.error == nil } ? "全部控制端已对齐" : "部分配置未对齐，已写入的配置会保留。请处理后重新整合。")
                .font(.headline)
            ForEach(results) { result in
                Label("\(name(result.id))：\(result.error ?? "已核对")", systemImage: result.error == nil ? "checkmark.circle" : "exclamationmark.triangle")
                    .foregroundStyle(result.error == nil ? Color.green : .red)
                if !result.missingCredentials.isEmpty {
                    Text("需配置密钥或登录：\(result.missingCredentials.joined(separator: "、"))").foregroundStyle(.secondary)
                }
            }
        }.textSelection(.enabled)
    }

    private func name(_ id: String) -> String {
        guard let endpoint = endpoints.first(where: { $0.id == id }) else { return id }
        if endpoints.contains(where: { $0.id != id && $0.name == endpoint.name }) {
            return "\(endpoint.name)（\(endpoint.baseURL)）"
        }
        return endpoint.name
    }

    private func checkConnection(_ id: String) throws {
        guard let client = clients[id], store.client(for: id) === client else {
            throw ModelAlignment.Issue(message: "\(name(id))：连接已变化，请重新整合。")
        }
    }

    private func read(_ id: String) async throws -> [ModelProfileDTO] {
        try checkConnection(id)
        do { return try await store.refreshModelProfiles(endpointID: id) }
        catch { throw ModelAlignment.Issue(message: "\(name(id))：\(error.localizedDescription)") }
    }

    private func prepare() async {
        busy = true
        defer { busy = false }
        error = nil
        results = []
        plan = nil
        clients = [:]
        do {
            var snapshots: [ModelAlignment.Snapshot] = []
            for endpoint in endpoints where included.contains(endpoint.id) {
                clients[endpoint.id] = store.client(for: endpoint.id)
                let profiles = try await read(endpoint.id)
                snapshots.append(.init(endpointID: endpoint.id, profiles: profiles))
            }
            guard snapshots.count == included.count else {
                throw ModelAlignment.Issue(message: "控制端连接已变化，请关闭后重新打开多端对齐。")
            }
            plan = try ModelAlignment(snapshots)
        } catch { self.error = error.localizedDescription }
    }

    private func synchronize() async {
        guard let plan, !busy else { return }
        busy = true
        defer { busy = false }
        do {
            results = try await plan.synchronize(read: read, endpointName: name) { id, profile in
                try checkConnection(id)
                _ = try await store.saveModelProfile(profile, apiKey: "", endpointID: id)
            }
        } catch {
            self.plan = nil
            self.error = error.localizedDescription
        }
    }
}
