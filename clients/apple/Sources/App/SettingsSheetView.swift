import SwiftUI

struct SettingsSheetView: View {
    @EnvironmentObject private var store: EndpointStore
    @Environment(\.dismiss) private var dismiss

    @State private var selectedProfileID: String = ""
    @State private var name: String = "DeepSeek Chat"
    @State private var kind: ProviderKindDTO = .openAICompatible
    @State private var baseURL: String = "https://api.deepseek.com/v1"
    @State private var model: String = "deepseek-chat"
    @State private var apiKey: String = ""
    @State private var isDefault: Bool = true
    @State private var saveNotice: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text("模型与密钥配置 — \(store.currentEndpoint.name)")
                        .font(.headline)
                    Text(store.currentEndpoint.isLocal
                         ? "密钥保存在本机 0600 权限的 ~/.harness/local.db，由本机 harnessd 直连大模型厂商。"
                         : "密钥通过 AES-256-GCM 加密保存在控制层，仅在派发任务时内存态随隧道下发给无状态 Worker 直连厂商（控制层不做 LLM 代理）。")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                Spacer()
                Button("关闭") { dismiss() }
            }

            Divider()

            HStack(alignment: .top, spacing: 16) {
                // Existing Profiles List
                VStack(alignment: .leading, spacing: 8) {
                    HStack {
                        Text("已保存模型").font(.caption.weight(.semibold))
                        Spacer()
                        Button("+ 新建") {
                            selectedProfileID = ""
                            name = "新模型"
                            kind = .openAICompatible
                            baseURL = "https://api.deepseek.com/v1"
                            model = "deepseek-chat"
                            apiKey = ""
                            isDefault = false
                        }
                        .controlSize(.small)
                    }

                    List(store.modelProfiles, selection: $selectedProfileID) { p in
                        VStack(alignment: .leading, spacing: 2) {
                            HStack {
                                Text(p.name).font(.subheadline.weight(.medium))
                                if p.isDefault {
                                    Text("默认").font(.caption2).foregroundStyle(.blue)
                                }
                            }
                            Text("\(p.model) · \(p.hasApiKey ? p.maskedApiKey : "未设密钥")")
                                .font(.caption2)
                                .foregroundStyle(p.hasApiKey ? Color.secondary : Color.orange)
                        }
                        .tag(p.id)
                    }
                    .frame(width: 230)
                    .onChange(of: selectedProfileID) { _, newID in
                        if let found = store.modelProfiles.first(where: { $0.id == newID }) {
                            loadForm(from: found)
                        }
                    }
                }

                // Profile Form
                Form {
                    TextField("配置名称", text: $name)
                    Picker("接口协议", selection: $kind) {
                        ForEach(ProviderKindDTO.allCases) { k in
                            Text(k.displayName).tag(k)
                        }
                    }
                    TextField("Base URL", text: $baseURL)
                    TextField("模型 ID (如 deepseek-chat / gpt-4.1 / claude-sonnet-4-5)", text: $model)
                    SecureField("API Key (留空则保持已存密钥不变)", text: $apiKey)
                    Toggle("设为默认主模型", isOn: $isDefault)

                    HStack {
                        Button("保存模型配置") {
                            let prof = ModelProfileDTO(
                                id: selectedProfileID,
                                name: name,
                                kind: kind,
                                baseUrl: baseURL,
                                model: model,
                                stream: true,
                                isDefault: isDefault
                            )
                            Task {
                                do {
                                    try await store.saveModelProfile(prof, apiKey: apiKey)
                                    apiKey = ""
                                    saveNotice = "已保存成功"
                                } catch {
                                    saveNotice = "保存失败: \(error.localizedDescription)"
                                }
                            }
                        }
                        .buttonStyle(.borderedProminent)

                        if let notice = saveNotice {
                            Text(notice)
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    }
                }
            }
        }
        .padding(20)
        .frame(width: 720, height: 440)
        .onAppear {
            if let first = store.modelProfiles.first(where: { $0.id == store.selectedModelProfileID }) ?? store.modelProfiles.first {
                selectedProfileID = first.id
                loadForm(from: first)
            }
        }
    }

    private func loadForm(from p: ModelProfileDTO) {
        name = p.name
        kind = p.kind
        baseURL = p.baseUrl
        model = p.model
        apiKey = ""
        isDefault = p.isDefault
        saveNotice = nil
    }
}

struct AddRemoteEndpointSheet: View {
    @EnvironmentObject private var store: EndpointStore
    @Environment(\.dismiss) private var dismiss

    @State private var name: String = "本地集群控制层"
    @State private var url: String = "http://127.0.0.1:8080"

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("添加远程 Go 控制层 (harness-control)")
                .font(.headline)
            TextField("显示名称", text: $name)
                .textFieldStyle(.roundedBorder)
            TextField("控制层 URL (如 http://127.0.0.1:8080 或 https://harness.example.com)", text: $url)
                .textFieldStyle(.roundedBorder)
            HStack {
                Spacer()
                Button("取消") { dismiss() }
                Button("连接并添加") {
                    store.addRemoteControlPlane(name: name, url: url)
                    dismiss()
                }
                .buttonStyle(.borderedProminent)
                .disabled(url.trimmingCharacters(in: .whitespaces).isEmpty)
            }
        }
        .padding(20)
        .frame(width: 460)
    }
}

struct ProjectEditorSheet: View {
    @EnvironmentObject private var store: EndpointStore
    @Environment(\.dismiss) private var dismiss

    @State private var isNewProject: Bool = false
    @State private var name: String = ""
    @State private var localDirPath: String = ""
    @State private var repoURL: String = ""
    @State private var branch: String = "main"
    @State private var gitUsername: String = ""
    @State private var gitSecret: String = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                Text(isNewProject ? "新建项目工作区" : "编辑当前项目工作区")
                    .font(.headline)
                Spacer()
                Toggle("新建项目", isOn: $isNewProject)
                    .onChange(of: isNewProject) { _, isNew in
                        if isNew {
                            name = "新项目"
                            localDirPath = ""
                            repoURL = ""
                            branch = "main"
                            gitSecret = ""
                        } else if let cur = store.currentProject {
                            populate(from: cur)
                        }
                    }
            }

            Form {
                TextField("项目名称", text: $name)
                if store.currentEndpoint.isLocal {
                    HStack {
                        TextField("本机工作目录路径", text: $localDirPath)
                        Button("浏览…") {
                            let panel = NSOpenPanel()
                            panel.canChooseDirectories = true
                            panel.canChooseFiles = false
                            panel.canCreateDirectories = true
                            if panel.runModal() == .OK, let u = panel.url {
                                localDirPath = u.path
                            }
                        }
                    }
                }
                TextField("Git 仓库 URL (远程无状态 Worker 自动拉取)", text: $repoURL)
                TextField("默认分支 / Ref", text: $branch)
                TextField("Git 用户名 (可选)", text: $gitUsername)
                SecureField("Git Token 或 SSH 私钥 (加密存储，留空不变)", text: $gitSecret)
            }

            HStack {
                Spacer()
                Button("取消") { dismiss() }
                Button("保存项目") {
                    var proj = ProjectDTO(
                        id: isNewProject ? "" : (store.currentProject?.id ?? "default"),
                        name: name.isEmpty ? "项目" : name,
                        localDirPath: localDirPath,
                        defaultRepoUrl: repoURL,
                        defaultBranch: branch
                    )
                    proj.gitUsername = gitUsername
                    Task {
                        try? await store.saveProject(proj, gitSecret: gitSecret)
                        dismiss()
                    }
                }
                .buttonStyle(.borderedProminent)
            }
        }
        .padding(20)
        .frame(width: 540)
        .onAppear {
            if let cur = store.currentProject {
                populate(from: cur)
            }
        }
    }

    private func populate(from p: ProjectDTO) {
        name = p.name
        localDirPath = p.localDirPath
        repoURL = p.defaultRepoUrl
        branch = p.defaultBranch.isEmpty ? "main" : p.defaultBranch
        gitUsername = p.gitUsername
    }
}
