import SwiftUI

enum SettingsTab: String, CaseIterable {
    case projects, models, github, general, endpoints, permissions, hooks, mcp, acp

    var label: (title: String, symbol: String) {
        switch self {
        case .projects: ("项目", "folder")
        case .models: ("模型", "cpu")
        case .github: ("GitHub", "arrow.triangle.branch")
        case .general: ("通用", "gearshape")
        case .endpoints: ("集群管理", "server.rack")
        case .permissions: ("权限与沙箱", "lock.shield")
        case .hooks: ("钩子", "terminal")
        case .mcp: ("MCP", "puzzlepiece.extension")
        case .acp: ("外部智能体", "person.badge.shield.checkmark")
        }
    }
}

struct ModelSettingsButton<Label: View>: View {
    var beforeOpen: () -> Void = {}
    @ViewBuilder var label: () -> Label
    @Environment(\.openSettings) private var openSettings
    @AppStorage("settings.selectedTab") private var tab = SettingsTab.models

    var body: some View {
        Button {
            beforeOpen()
            tab = .models
            openSettings()
        } label: { label() }
    }
}

struct SettingsView: View {
    @EnvironmentObject private var store: EndpointStore
    @AppStorage("settings.selectedTab") private var tab = SettingsTab.models
    @State private var settingsEndpointID: String = ""

    private var effectiveEndpointID: String {
        if !settingsEndpointID.isEmpty, store.endpoints.contains(where: { $0.id == settingsEndpointID }) {
            return settingsEndpointID
        }
        if store.isEndpointConnected(store.selectedEndpointID) {
            return store.selectedEndpointID
        }
        return store.endpoints.first(where: { store.isEndpointConnected($0.id) })?.id ?? store.selectedEndpointID
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 4) {
                ForEach(SettingsTab.allCases, id: \.self) { item in
                    Button {
                        tab = item
                    } label: {
                        VStack(spacing: 4) {
                            Image(systemName: item.label.symbol).font(.system(size: 18)).frame(height: 21)
                            Text(item.label.title).font(.callout)
                        }
                        .frame(width: 80, height: 52)
                        .foregroundStyle(tab == item ? Color.accentColor : .secondary)
                        .background(
                            Color.accentColor.opacity(tab == item ? 0.11 : 0), in: RoundedRectangle(cornerRadius: 10)
                        )
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(tab == item ? .isSelected : [])
                }
            }.padding(.vertical, 8)
            Divider()
            ZStack {
                // Retain unsaved model edits when visiting another tab; models are unified on harness-server.
                serverModels { ModelSettingsView(endpointID: effectiveEndpointID) }
                    .opacity(tab == .models ? 1 : 0)
                    .disabled(tab != .models)
                    .allowsHitTesting(tab == .models)
                    .accessibilityHidden(tab != .models)
                switch tab {
                case .projects: ProjectSettingsView()
                case .models: EmptyView()
                case .github: catalog { epID in GitHubAppSettingsView(endpointID: epID) }
                case .general: GeneralSettingsView()
                case .endpoints: EndpointSettingsView()
                case .permissions: PermissionSettingsView()
                case .hooks: catalog { epID in HooksSettingsView(endpointID: epID) }
                case .mcp: catalog { epID in McpSettingsView(endpointID: epID) }
                case .acp: catalog { epID in AcpSettingsView(endpointID: epID) }
                }
            }
        }
        .onAppear {
            if UserDefaults.standard.string(forKey: "settings.selectedTab") == "workers" {
                tab = .endpoints
            }
            if settingsEndpointID.isEmpty {
                settingsEndpointID = store.selectedEndpointID
            }
        }
    }

    @ViewBuilder private func serverModels<Content: View>(@ViewBuilder content: @escaping () -> Content) -> some View {
        if !store.usesServerModels {
            catalog { _ in content() }
        } else if store.directoryReady {
            content().id(store.directory.address)
        } else {
            VStack(spacing: 12) {
                if store.directoryBusy {
                    ProgressView("正在连接 harness-server…")
                } else {
                    Label("尚未连接 harness-server", systemImage: "network.slash").font(.headline)
                    Text(store.directory.address).foregroundStyle(.secondary)
                    if let err = store.directoryError, !err.isEmpty {
                        Text(err).font(.callout).foregroundStyle(.red).multilineTextAlignment(.center)
                    }
                    HStack(spacing: 10) {
                        Button("重试连接") { Task { await store.refreshDirectory() } }
                        Button("配置目录服务") { tab = .endpoints }
                    }
                }
            }
            .padding()
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    @ViewBuilder private func catalog<Content: View>(@ViewBuilder content: @escaping (String) -> Content) -> some View {
        let epID = effectiveEndpointID
        VStack(spacing: 0) {
            if store.endpoints.count > 1 {
                HStack(spacing: 10) {
                    Text("目标控制层")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                    Picker("", selection: Binding(
                        get: { effectiveEndpointID },
                        set: { settingsEndpointID = $0 }
                    )) {
                        ForEach(store.endpoints) { ep in
                            let status = store.isEndpointConnected(ep.id)
                                ? ""
                                : (store.isEndpointConnecting(ep.id) ? "（连接中）" : "（未连接）")
                            Text(ep.name + status).tag(ep.id)
                        }
                    }
                    .labelsHidden()
                    .frame(maxWidth: 280)
                    Spacer()
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 8)
                Divider()
            }
            if store.isEndpointConnected(epID) {
                content(epID).id(epID)
            } else {
                VStack(spacing: 12) {
                    if store.isEndpointConnecting(epID) {
                        ProgressView("正在连接控制层…")
                    } else {
                        Label("尚未连接控制层", systemImage: "network.slash").font(.headline)
                        Text(store.endpoint(for: epID)?.baseURL ?? store.currentEndpoint.baseURL).foregroundStyle(.secondary)
                        HStack(spacing: 10) {
                            Button("重试连接") { Task { await store.connectEndpoint(epID, focus: false) } }
                            Button("管理控制层") { tab = .endpoints }
                        }
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
    }
}

private struct GeneralSettingsView: View {
    @EnvironmentObject private var store: EndpointStore
    @AppStorage("sidebar.recentCount") private var recentCount = 5
    @AppStorage("chat.fontSize") private var fontSize = 14.0
    @AppStorage("composer.editorHeight") private var editorHeight = 74.0
    @AppStorage("inspector.width") private var inspectorWidth = 326.0

    var body: some View {
        Form {
            ClientUpdateSettingsSection()
            DesktopFeatureSettings()
            Section("运行") {
                HStack {
                    Text("当前工作区 · " + (store.currentProject?.name ?? "默认"))
                    Spacer()
                    Button("继承项目设置") { store.inheritRuntimeSettings() }
                }
                VStack(alignment: .leading, spacing: 4) {
                    HStack {
                        Toggle("限制交互会话最大轮数", isOn: $store.runtimeSettings.limitTurns)
                        Spacer()
                        if store.runtimeSettings.limitTurns {
                            Stepper("\(store.runtimeSettings.maxTurns) 轮", value: $store.runtimeSettings.maxTurns, in: 5...500, step: 5)
                                .monospacedDigit()
                        } else {
                            Text("不限（默认）")
                                .foregroundStyle(.secondary)
                        }
                    }
                    Text("关闭时交互会话不设固定轮数上限，由死循环保护拦截重复空转。")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                Toggle("死循环保护（连续重复调用或空转时询问/暂停）", isOn: $store.runtimeSettings.doomLoopProtection)
                Stepper("后台定时任务轮数上限：\(store.runtimeSettings.backgroundMaxTurns) 轮", value: $store.runtimeSettings.backgroundMaxTurns, in: 10...500, step: 10)
                    .monospacedDigit()
                Stepper("子智能体轮数上限：\(store.runtimeSettings.subagentMaxTurns) 轮", value: $store.runtimeSettings.subagentMaxTurns, in: 5...200, step: 5)
                    .monospacedDigit()
                Stepper("子智能体超时：\(store.runtimeSettings.subagentTimeoutSeconds / 60) 分钟", value: $store.runtimeSettings.subagentTimeoutSeconds, in: 60...7200, step: 60)
                    .monospacedDigit()
                VStack(alignment: .leading, spacing: 6) {
                    HStack {
                        Toggle("自定义上下文压缩字符阈值", isOn: $store.runtimeSettings.customContextLimit)
                        Spacer()
                        if store.runtimeSettings.customContextLimit {
                            Stepper("\(store.runtimeSettings.contextCharLimit / 1000)k 字符", value: $store.runtimeSettings.contextCharLimit, in: 20_000...1_000_000, step: 10_000)
                                .monospacedDigit()
                                .fixedSize()
                        } else {
                            let effective = store.runtimeSettings.effectiveAutoCompactionTokens(forModel: store.selectedModelProfile?.model)
                            Text("自动（当前触发上限 \(effective / 1000)k tokens）")
                                .foregroundStyle(.secondary)
                        }
                    }
                    if !store.runtimeSettings.customContextLimit {
                        HStack {
                            Text("上下文软上限（0 表示不限）")
                            Spacer()
                            Stepper(
                                store.runtimeSettings.contextSoftCapTokens > 0
                                    ? "\(store.runtimeSettings.contextSoftCapTokens / 1000)k tokens"
                                    : "不限",
                                value: $store.runtimeSettings.contextSoftCapTokens,
                                in: 0...400_000,
                                step: 16_000
                            )
                            .monospacedDigit()
                            .fixedSize()
                        }
                    }
                    Text("关闭自定义字符阈值时，按 min(模型窗口 × 80%, 软上限) 与真实 API 输入 token 触发批量压缩，避免超大窗口模型长期不清理旧工具输出。")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                Toggle("后台任务/团队消息完成后自动唤醒智能体", isOn: $store.runtimeSettings.autoWake)
                Text("单次输出 token 上限跟随每个模型独立配置（设置 → 模型，默认自动）。")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Section("高级工具集") {
                Toggle("启用子智能体", isOn: store.toolSwitch(\.subagentEnabled, default: true))
                Toggle("启用项目 MCP 工具", isOn: store.toolSwitch(\.mcpEnabled, default: true))
                Toggle("启用团队工具", isOn: store.toolSwitch(\.teamToolsEnabled))
                Toggle("启用任务图工具", isOn: store.toolSwitch(\.taskGraphToolsEnabled))
                Toggle("启用定时工具", isOn: store.toolSwitch(\.scheduleToolsEnabled))
                Toggle("启用工作流工具", isOn: store.toolSwitch(\.workflowToolsEnabled))
                Text("功能开关仅影响工作端已提供的工具。").font(.caption).foregroundStyle(.secondary)
                Toggle("启用 AI 浏览器（browser_* 工具）", isOn: $store.browserEnabled)
                if store.browserEnabled {
                    HStack {
                        Text("需要你介入时的悬浮窗尺寸")
                        Spacer()
                        Stepper("\(Int(store.browserFloatWidth)) px", value: $store.browserFloatWidth, in: 400...2400, step: 40)
                            .monospacedDigit()
                        Text("×").foregroundStyle(.secondary)
                        Stepper("\(Int(store.browserFloatHeight)) px", value: $store.browserFloatHeight, in: 300...1600, step: 40)
                            .monospacedDigit()
                    }
                    Text("AI 在后台操作浏览器。需要登录、支付确认或接管时，会自动打开悬浮窗。也可按 ⌥⌘B 手动查看。")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                let browserReadyCount = store.workers.filter { $0.online && ($0.browserCapabilities?.available == true) }.count
                let onlineCount = store.workers.filter(\.online).count
                if onlineCount > 0 {
                    Label(
                        browserReadyCount > 0
                            ? "在线工作节点：\(browserReadyCount)/\(onlineCount) 个已检测到 Chromium/Chrome"
                            : "在线工作节点均未检测到 Chrome / Chromium / Edge，浏览器工具调用时将提示安装",
                        systemImage: browserReadyCount > 0 ? "checkmark.circle.fill" : "exclamationmark.triangle"
                    )
                    .font(.caption)
                    .foregroundStyle(browserReadyCount > 0 ? .green : .orange)
                }
                Text("普通编码会话默认隐藏高级工具以减少工具定义开销；单次运行内工具列表保持稳定以保护 Prompt Cache。")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Section("辅助模型与目标评估") {
                Picker("通用辅助模型", selection: $store.auxiliaryID) {
                    Text("跟随主模型").tag("")
                    ForEach(store.modelProfiles) { item in Text(item.name).tag(item.id) }
                }
                Picker("专用压缩模型", selection: $store.compressionID) {
                    Text("自动选择").tag("")
                    ForEach(store.modelProfiles) { item in Text(item.name).tag(item.id) }
                }
                Text("记忆筛选和轻量子任务使用通用辅助模型。压缩自动选择时，依次使用供应商压缩配置、通用辅助模型、主模型。").font(.caption).foregroundStyle(.secondary)
                Stepper("连续阻止上限 \(store.goalBlockLimit) 次", value: $store.goalBlockLimit, in: 1...100)
                Picker(
                    "评估器模型",
                    selection: Binding(
                        get: { store.evaluatorModelProfileID },
                        set: { store.setEvaluatorModelProfileID($0) }
                    )
                ) {
                    Text("与当前模型相同").tag("")
                    if !store.evaluatorModelProfileID.isEmpty,
                       !store.modelProfiles.contains(where: { $0.id == store.evaluatorModelProfileID }) {
                        Text("原评估器不可用，请重新选择").tag(store.evaluatorModelProfileID)
                    }
                    ForEach(store.modelProfiles) { item in
                        Text(item.name).tag(item.id)
                    }
                }
                Text("设定目标后，智能体每次准备结束时由独立评估器检查完成条件；若独立评估器认证失败或响应异常，将明确提示「目标未验证」。")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
            Section("工作台") {
                Picker("每个工作区显示的最近会话", selection: $recentCount) {
                    ForEach([3, 5, 10, 20], id: \.self) { Text("\($0) 个").tag($0) }
                }
                Toggle("显示右侧检查器", isOn: $store.showInspector)
                LabeledContent("检查器宽度") {
                    Slider(value: $inspectorWidth, in: 274...540).frame(width: 200)
                    Text("\(Int(inspectorWidth)) pt").monospacedDigit().frame(width: 60, alignment: .trailing)
                }
            }
            Section("对话") {
                Stepper("正文字号    \(Int(fontSize)) pt", value: $fontSize, in: 12...22)
                Text("这是对话正文的显示效果。").font(.system(size: fontSize))
                LabeledContent("输入框高度") {
                    Slider(value: $editorHeight, in: 44...210).frame(width: 200)
                    Text("\(Int(editorHeight)) pt").monospacedDigit().frame(width: 60, alignment: .trailing)
                }
            }
            Button("恢复默认布局、字号和运行设置") {
                store.showInspector = true
                inspectorWidth = 326
                editorHeight = 74
                fontSize = 14
                recentCount = 5
                store.runtimeSettings = RuntimeSettings()
            }
        }.formStyle(.grouped)
    }
}

private struct PermissionSettingsView: View {
    @EnvironmentObject private var store: EndpointStore
    @State private var newWritablePath = ""
    @State private var newProtectedPath = ""
    @State private var newAllowedPrefix = ""
    @State private var newDeniedPrefix = ""
    @State private var validationError: String?
    @State private var savingProject = false
    @State private var saveNotice: String?

    var body: some View {
        Form {
            Section {
                Picker("权限模式", selection: $store.permissionMode) {
                    ForEach(PermissionModeDTO.allCases) { Text($0.displayName).tag($0) }
                }
                if store.permissionMode == .autoApprove {
                    Label("已选择自动批准，请确认任务和工作区可信。内置强制禁止与自定义禁止前缀、受保护路径仍会拦截。", systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.orange).font(.callout)
                } else if store.permissionMode == .readOnly {
                    Label("只读模式禁止 write_file、edit_file、外部 MCP 工具及非检查类 bash 命令。", systemImage: "lock.shield")
                        .foregroundStyle(.secondary).font(.callout)
                }
            } header: {
                Text("任务执行")
            } footer: {
                Text("规则作用域：命令前缀与沙箱约束 bash 工具；额外可写目录与受保护路径同时约束 write_file、edit_file 及沙箱内 bash；只读模式阻止写入工具与外部 MCP。目录路径按目标 Worker 机器实际路径解释。")
            }

            Section("终端沙箱") {
                Toggle("启用沙箱", isOn: $store.sandboxEnabled)
                Toggle("允许沙箱内联网", isOn: $store.sandboxAllowNetwork).disabled(!store.sandboxEnabled)
                if !store.sandboxEnabled {
                    Label("已关闭沙箱，终端命令的文件与网络访问限制均不会生效。", systemImage: "exclamationmark.shield")
                        .font(.callout).foregroundStyle(.orange)
                }
                if let sb = store.activeSessionDetail?.sandboxStatus {
                    VStack(alignment: .leading, spacing: 4) {
                        HStack(spacing: 8) {
                            Label("最近运行后端：\(sb.backendDisplayName)", systemImage: sb.filesystemRestricted ? "checkmark.shield" : "exclamationmark.shield")
                                .foregroundStyle(sb.filesystemRestricted ? .green : .orange)
                            Text("文件：\(sb.filesystemRestricted ? "已限制" : "未限制")")
                            Text("网络：\(sb.networkRestricted ? "已阻断" : "未限制")")
                        }
                        .font(.caption)
                        if !sb.detail.isEmpty {
                            Text(sb.detail).font(.caption2).foregroundStyle(.secondary)
                        }
                    }
                }
            }

            Section {
                pathListEditor(
                    items: store.extraWritablePaths,
                    placeholder: "例如 /opt/cache 或 ~/workspace-shared（目标 Worker 路径）",
                    draft: $newWritablePath,
                    tint: .primary,
                    onAdd: {
                        switch PermissionRuleValidator.validateExtraWritablePath(newWritablePath) {
                        case .success(let path):
                            validationError = nil
                            if !store.extraWritablePaths.contains(path) {
                                store.extraWritablePaths.append(path)
                            }
                            newWritablePath = ""
                        case .failure(let err):
                            validationError = err.localizedDescription
                        }
                    },
                    onRemove: { path in
                        store.extraWritablePaths.removeAll { $0 == path }
                    }
                )
            } header: {
                Text("额外可写目录")
            } footer: {
                Text("允许 write_file / edit_file / 沙箱内 bash 写入这些目录（路径按目标 Worker 解释，不要求在本机 Mac 存在）。")
            }

            Section {
                pathListEditor(
                    items: store.protectedWritePaths,
                    placeholder: "例如 .env 或 secrets/（相对工作区或 Worker 绝对路径）",
                    draft: $newProtectedPath,
                    tint: .orange,
                    onAdd: {
                        switch PermissionRuleValidator.validateProtectedWritePath(newProtectedPath) {
                        case .success(let path):
                            validationError = nil
                            if !store.protectedWritePaths.contains(path) {
                                store.protectedWritePaths.append(path)
                            }
                            newProtectedPath = ""
                        case .failure(let err):
                            validationError = err.localizedDescription
                        }
                    },
                    onRemove: { path in
                        store.protectedWritePaths.removeAll { $0 == path }
                    }
                )
            } header: {
                Text("受保护写入路径")
            } footer: {
                Text("即使在自动批准模式下也拒绝写入这些路径。")
            }

            Section {
                pathListEditor(
                    items: store.allowedCommandPrefixes,
                    placeholder: "例如 cargo test、git fetch、npm run",
                    draft: $newAllowedPrefix,
                    tint: .primary,
                    onAdd: {
                        switch PermissionRuleValidator.validateAllowedPrefix(newAllowedPrefix) {
                        case .success(let norm):
                            validationError = nil
                            if !store.allowedCommandPrefixes.contains(norm) {
                                store.allowedCommandPrefixes.append(norm)
                            }
                            newAllowedPrefix = ""
                        case .failure(let err):
                            validationError = err.localizedDescription
                        }
                    },
                    onRemove: { prefix in
                        store.allowedCommandPrefixes.removeAll { $0 == prefix }
                    }
                )
            } header: {
                Text("允许的命令前缀（bash 脱离沙箱放行）")
            } footer: {
                Text("自动规范化空白字符，禁止包含管道、重定向或命令替换。破坏性命令仍会触发审批。")
            }

            Section {
                pathListEditor(
                    items: store.deniedCommandPrefixes,
                    placeholder: "例如 git push、rm、curl",
                    draft: $newDeniedPrefix,
                    tint: .red,
                    onAdd: {
                        switch PermissionRuleValidator.validateDeniedPrefix(newDeniedPrefix) {
                        case .success(let norm):
                            validationError = nil
                            if !store.deniedCommandPrefixes.contains(norm) {
                                store.deniedCommandPrefixes.append(norm)
                            }
                            newDeniedPrefix = ""
                        case .failure(let err):
                            validationError = err.localizedDescription
                        }
                    },
                    onRemove: { prefix in
                        store.deniedCommandPrefixes.removeAll { $0 == prefix }
                    }
                )
            } header: {
                Text("禁止的命令前缀（最高优先级）")
            } footer: {
                Text("拒绝规则优先级高于允许前缀与自动批准模式。")
            }

            Section("内置强制禁止项（只读）") {
                DisclosureGroup("查看内置禁止命令与默认敏感路径") {
                    VStack(alignment: .leading, spacing: 6) {
                        Text("强制禁止命令").font(.caption.weight(.semibold))
                        ForEach(PermissionRuleValidator.builtinForbiddenCommands, id: \.self) { cmd in
                            Text("• \(cmd)").font(.caption.monospaced()).foregroundStyle(.red)
                        }
                        Divider()
                        Text("默认受保护敏感路径").font(.caption.weight(.semibold))
                        Text(PermissionRuleValidator.builtinProtectedPaths.joined(separator: "  ·  "))
                            .font(.caption.monospaced()).foregroundStyle(.secondary)
                    }
                    .padding(.vertical, 4)
                }
            }

            if let validationError {
                Section {
                    Label(validationError, systemImage: "exclamationmark.triangle.fill")
                        .foregroundStyle(.red).font(.callout)
                }
            }
            if let saveNotice {
                Section {
                    Label(saveNotice, systemImage: "checkmark.circle.fill")
                        .foregroundStyle(.green).font(.callout)
                }
            }

            Section("持久化与继承") {
                HStack {
                    Button {
                        savingProject = true
                        validationError = nil
                        saveNotice = nil
                        Task {
                            defer { savingProject = false }
                            do {
                                try await store.savePermissionsToProjectDefault()
                                saveNotice = "已保存到工作区「\(store.currentProject?.name ?? "")」默认策略并回读确认"
                            } catch {
                                validationError = "保存项目策略失败：\(error.localizedDescription)"
                            }
                        }
                    } label: {
                        if savingProject {
                            ProgressView().controlSize(.small)
                        } else {
                            Text("保存为项目默认策略")
                        }
                    }
                    .disabled(savingProject || store.currentProject == nil || !store.isConnected)

                    Button("继承项目权限和沙箱") {
                        validationError = nil
                        saveNotice = nil
                        store.inheritPermissions()
                    }
                    .disabled(!store.hasLocalPermissionOverrides)
                }
            }
        }.formStyle(.grouped)
    }

    @ViewBuilder
    private func pathListEditor(
        items: [String],
        placeholder: String,
        draft: Binding<String>,
        tint: Color,
        onAdd: @escaping () -> Void,
        onRemove: @escaping (String) -> Void
    ) -> some View {
        HStack {
            TextField(placeholder, text: draft)
                .font(.callout.monospaced())
                .onSubmit { onAdd() }
            Button("添加") { onAdd() }
                .disabled(draft.wrappedValue.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        }
        if items.isEmpty {
            Text("暂无配置项").font(.caption).foregroundStyle(.secondary)
        } else {
            ForEach(items, id: \.self) { item in
                HStack {
                    Text(item)
                        .font(.callout.monospaced())
                        .foregroundStyle(tint)
                        .textSelection(.enabled)
                    Spacer()
                    Button(role: .destructive) {
                        onRemove(item)
                    } label: {
                        Image(systemName: "minus.circle")
                    }
                    .buttonStyle(.borderless)
                }
            }
        }
    }
}

private struct EndpointSettingsView: View {
    @EnvironmentObject private var store: EndpointStore
    @EnvironmentObject private var clusterUpdater: ClusterUpdater
    @State private var adding = false
    @State private var editing: EndpointConfig?
    @State private var removing: EndpointConfig?
    @State private var cleaningStorage: EndpointConfig?
    @State private var config = ControlDirectory()

    var body: some View {
        Form {
            Section("harness-server · 本机配置") {
                TextField("目录地址", text: $config.address, prompt: Text("http://127.0.0.1:8090"))
                    .onChange(of: config.address) {
                        if config.address != store.directory.address { config.token = "" }
                    }
                SecureField("访问令牌（选填）", text: $config.token)
                HStack {
                    if store.directoryBusy {
                        ProgressView().controlSize(.small)
                    } else if let error = store.directoryError {
                        Text(error).foregroundStyle(.red).textSelection(.enabled)
                    } else if store.directoryReady {
                        Text("已连接 · \(store.endpoints.count) 个控制层").foregroundStyle(.secondary)
                    }
                    Spacer()
                    Button(config == store.directory ? "刷新目录" : "保存并连接") {
                        Task {
                            await store.refreshDirectory(using: config)
                            config = store.directory
                        }
                    }
                    .disabled(ControlDirectory.normalized(config.address) == nil)
                }
            }.disabled(store.directoryBusy)
            Section {
                HStack {
                    Text("共享控制层").font(.headline)
                    Spacer()
                    Button { adding = true } label: { Label("添加控制层…", systemImage: "plus") }
                        .disabled(!store.directoryReady || store.directoryBusy || config != store.directory)
                }
                .listRowBackground(Color.clear)
            }
            ForEach(store.endpoints) { endpoint in
                let result = clusterUpdater.workerUpdates[endpoint.id]
                let updates = result ?? EndpointWorkerUpdates()
                let rows = updates.rows(for: store.workers(for: endpoint.id))
                let ready = store.isEndpointConnected(endpoint.id) && !store.isEndpointConnecting(endpoint.id)
                let checked = result != nil && updates.pendingAction != .check && updates.checkError == nil
                let noWorkers = ready && checked && rows.isEmpty
                Section {
                    ControlEndpointRow(endpoint: endpoint, noWorkers: noWorkers,
                                       edit: { editing = endpoint }, remove: { removing = endpoint },
                                       cleanStorage: { cleaningStorage = endpoint })
                        .disabled(config != store.directory || store.directoryBusy)
                    if !noWorkers {
                        EndpointWorkersView(endpoint: endpoint, updates: updates, rows: rows)
                            .padding(.leading, 30)
                    }
                }
            }
        }
        .formStyle(.grouped)
        .onAppear { config = store.directory }
        .onChange(of: store.endpoints) { old, updated in
            for ep in old where !updated.contains(where: { $0.id == ep.id && $0.baseURL == ep.baseURL }) {
                clusterUpdater.forgetControl(ep.id)
            }
        }
        .sheet(isPresented: $adding) { AddRemoteEndpointSheet() }
        .sheet(item: $editing) { AddRemoteEndpointSheet(editing: $0) }
        .sheet(item: $cleaningStorage) { StorageCleanupSheet(endpoint: $0) }
        .alert(
            "移除控制层？", isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
            presenting: removing
        ) { ep in
            Button("移除", role: .destructive) {
                Task { try? await store.performDirectoryRequest(.remove(id: ep.id)) }
            }
            Button("取消", role: .cancel) {}
        } message: {
            Text("从共享目录移除 \($0.baseURL)，其他客户端刷新后也会移除。控制层上的数据会保留。")
        }
    }
}

private extension EndpointConfig {
    var controlRowName: String? {
        let label = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let slashes = CharacterSet(charactersIn: "/")
        let address = baseURL.trimmingCharacters(in: slashes)
        let shortAddress = address.components(separatedBy: "://").last ?? address
        let candidate = label.trimmingCharacters(in: slashes)
        guard !candidate.isEmpty, candidate != address, candidate != shortAddress else { return nil }
        return label
    }
}

private struct ControlEndpointRow: View {
    @EnvironmentObject private var store: EndpointStore
    @EnvironmentObject private var clusterUpdater: ClusterUpdater
    let endpoint: EndpointConfig
    let noWorkers: Bool
    let edit: () -> Void
    let remove: () -> Void
    let cleanStorage: () -> Void

    var body: some View {
        let connected = store.isEndpointConnected(endpoint.id)
        let connecting = store.isEndpointConnecting(endpoint.id)
        let ready = connected && !connecting
        let info = store.systemInfo(for: endpoint.id)
        let status = clusterUpdater.controlStatuses[endpoint.id]
        let version = ClusterVersion(status: status, buildVersion: info?.buildVersion ?? "")
        let name = endpoint.controlRowName

        ClusterNodeRow {
            Image(systemName: "server.rack")
                .font(.title3)
                .foregroundStyle(noWorkers ? Color.yellow : connected ? Color.green : Color.gray)
                .accessibilityLabel(noWorkers ? "控制层在线，无工作节点" : connected ? "控制层在线" : "控制层离线")
            Text(name ?? endpoint.baseURL).fontWeight(.medium)
                .textSelection(.enabled)
                .lineLimit(1).truncationMode(.middle)
                .help(endpoint.baseURL)
            if ready {
                LatestVersionBadge(version: version, status: status)
            }
        } action: {
            if ready {
                Button("清理存储", systemImage: "internaldrive", action: cleanStorage).labelStyle(.iconOnly).help("清理控制层垃圾数据")
            }
            Button("编辑", systemImage: "pencil", action: edit).labelStyle(.iconOnly).help("编辑控制层")
            Button("移除", systemImage: "trash", role: .destructive, action: remove).labelStyle(.iconOnly).help("移除控制层")
            if ready {
                ClusterVersionAction(version: version, status: status) { target in
                    clusterUpdater.checkControlUpdate(store: store, endpointID: endpoint.id, updateTo: target)
                }
            } else {
                Text(connecting ? "连接中…" : "未连接").font(.callout).foregroundStyle(.secondary)
            }
        } details: {
            if name != nil || !connected {
                Text(endpoint.baseURL).font(.callout.monospaced()).foregroundStyle(.secondary)
            }
            if connected {
                HStack(spacing: 10) {
                    if let current = version.current { Text("v\(current)").fixedSize() }
                    if let info { Text("API \(info.apiVersion) · \(info.os)/\(info.arch)") }
                }
                .font(.caption).foregroundStyle(.secondary)
            }
            if let error = store.endpointError(endpoint.id), !error.isEmpty {
                Text(error).font(.caption).foregroundStyle(.red)
            }
            if ready, let status, status.phase.isActive || status.phase == .failed {
                UpdateStatusProgressView(status: status)
            }
        }
        .contentShape(Rectangle())
        .contextMenu {
            Button("刷新连接和版本", systemImage: "arrow.clockwise") {
                Task { await store.connectEndpoint(endpoint.id, focus: false) }
            }
            .disabled(connecting || status?.phase.isActive == true)
            Button("清理垃圾数据…", systemImage: "internaldrive", action: cleanStorage)
                .disabled(!ready)
            Button("移除控制层…", systemImage: "trash", role: .destructive, action: remove)
            Button("编辑控制层…", systemImage: "pencil", action: edit)
        }
        .task(id: ready) {
            guard ready else { return }
            clusterUpdater.checkControlUpdate(store: store, endpointID: endpoint.id)
            clusterUpdater.performWorkerAction(.check, store: store, endpointID: endpoint.id)
        }
    }
}
