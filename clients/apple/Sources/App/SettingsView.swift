import SwiftUI

enum SettingsTab: String, CaseIterable {
    case models, github, general, endpoints, workers, permissions, mcp

    var label: (title: String, symbol: String) {
        switch self {
        case .models: ("模型", "cpu")
        case .github: ("GitHub", "arrow.triangle.branch")
        case .general: ("通用", "gearshape")
        case .endpoints: ("控制层", "server.rack")
        case .workers: ("工作节点", "square.stack.3d.up")
        case .permissions: ("权限与沙箱", "lock.shield")
        case .mcp: ("MCP", "puzzlepiece.extension")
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
                        .frame(width: 88, height: 52)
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
                // Retain unsaved model edits when visiting another tab on the same control plane.
                catalog { ModelSettingsView(endpointID: store.selectedEndpointID) }
                    .opacity(tab == .models ? 1 : 0)
                    .disabled(tab != .models)
                    .allowsHitTesting(tab == .models)
                    .accessibilityHidden(tab != .models)
                switch tab {
                case .models: EmptyView()
                case .github: catalog { GitHubAppSettingsView(endpointID: store.selectedEndpointID) }
                case .general: GeneralSettingsView()
                case .endpoints: EndpointSettingsView()
                case .workers: WorkerSettingsView()
                case .permissions: PermissionSettingsView()
                case .mcp: catalog { McpSettingsView(endpointID: store.selectedEndpointID) }
                }
            }
        }
    }

    @ViewBuilder private func catalog<Content: View>(@ViewBuilder content: () -> Content) -> some View {
        if store.isConnected {
            content().id(store.selectedEndpointID)
        } else {
            VStack(spacing: 12) {
                if store.isConnecting {
                    ProgressView("正在连接控制层…")
                } else {
                    Label("尚未连接控制层", systemImage: "network.slash").font(.headline)
                    Text(store.currentEndpoint.baseURL).foregroundStyle(.secondary)
                    Button("管理控制层") { tab = .endpoints }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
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
            Section("目标评估") {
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

    var body: some View {
        Form {
            Section {
                Picker("权限模式", selection: $store.permissionMode) {
                    ForEach(PermissionModeDTO.allCases) { Text($0.displayName).tag($0) }
                }
                if store.permissionMode == .autoApprove {
                    Label("已选择自动批准，请确认任务和工作区可信。", systemImage: "exclamationmark.triangle")
                        .foregroundStyle(.orange).font(.callout)
                }
            } header: {
                Text("任务执行")
            } footer: {
                Text("与输入框的权限设置同步，适用于之后提交的任务。重新启动应用时恢复默认值。轮数上限与运行保护请在「设置 → 通用 → 运行」中配置。")
            }
            Section("终端沙箱") {
                Toggle("启用沙箱", isOn: $store.sandboxEnabled)
                Toggle("允许沙箱内联网", isOn: $store.sandboxAllowNetwork).disabled(!store.sandboxEnabled)
                if !store.sandboxEnabled {
                    Label("已关闭沙箱，终端命令的访问范围可能扩大。", systemImage: "exclamationmark.shield")
                        .font(.callout).foregroundStyle(.orange)
                }
            }
            Button("继承项目权限和沙箱") { store.inheritPermissions() }
        }.formStyle(.grouped)
    }
}

private struct EndpointSettingsView: View {
    @EnvironmentObject private var store: EndpointStore
    @State private var adding = false
    @State private var removing: EndpointConfig?

    var body: some View {
        Form {
            Section("控制层地址") {
                ForEach(store.endpoints) { endpoint in
                    HStack(spacing: 12) {
                        Image(systemName: "server.rack").font(.title2).foregroundStyle(.secondary)
                        VStack(alignment: .leading, spacing: 3) {
                            Text(endpoint.name).fontWeight(.medium)
                            Text(endpoint.baseURL).font(.callout.monospaced()).foregroundStyle(.secondary)
                                .textSelection(.enabled)
                        }
                        .lineLimit(1).truncationMode(.middle)
                        Spacer()
                        if endpoint.id == store.selectedEndpointID {
                            Text(store.isConnecting ? "连接中" : store.isConnected ? "已连接" : "未连接").foregroundStyle(.secondary).font(.callout)
                            Button(store.isConnected ? "刷新" : "重试") {
                                Task { await store.connectToSelectedEndpoint() }
                            }.disabled(store.isConnecting)
                        } else {
                            Button("切换") { store.selectEndpoint(endpoint.id) }
                        }
                        Button(role: .destructive) {
                            removing = endpoint
                        } label: {
                            Image(systemName: "trash")
                        }
                        .buttonStyle(.borderless).help("移除地址")
                        .disabled(store.endpoints == [.defaultControlPlane])
                    }
                }
                Button {
                    adding = true
                } label: {
                    Label("添加控制层…", systemImage: "plus")
                }
            }
            ControlUpdateSettingsSection()
            if let info = store.systemInfo {
                Section("当前连接") {
                    LabeledContent("API 版本", value: info.apiVersion)
                    LabeledContent("系统", value: "\(info.os) / \(info.arch)")
                    LabeledContent("在线节点", value: "\(info.onlineWorkers)")
                }
            } else if let error = store.connectionError {
                Text(error).foregroundStyle(.red).textSelection(.enabled)
            }
        }
        .formStyle(.grouped)
        .sheet(isPresented: $adding) { AddRemoteEndpointSheet() }
        .alert(
            "移除控制层？", isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }),
            presenting: removing
        ) { ep in
            Button("移除", role: .destructive) { store.removeRemoteEndpoint(ep.id) }
            Button("取消", role: .cancel) {}
        } message: {
            Text("从本机列表移除 \($0.baseURL)，服务器上的数据会保留。")
        }
    }
}
