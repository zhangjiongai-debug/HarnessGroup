import SwiftUI

struct AddRemoteEndpointSheet: View {
    @EnvironmentObject private var store: EndpointStore
    @Environment(\.dismiss) private var dismiss

    @State private var name = ""
    @State private var url = ""

    private var validURL: Bool {
        let input = url.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let parts = URLComponents(string: input),
            ["https", "http"].contains(parts.scheme), parts.host?.isEmpty == false,
            parts.password == nil, parts.user == nil, parts.query == nil, parts.fragment == nil
        else { return false }
        return true
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("添加控制层")
                .font(.headline)
            TextField("显示名称（选填）", text: $name)
                .textFieldStyle(.roundedBorder)
            TextField("https://harness.example.com", text: $url)
                .textFieldStyle(.roundedBorder)
            HStack {
                Spacer()
                Button("取消") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("连接并添加") {
                    store.addRemoteControlPlane(name: name, url: url)
                    dismiss()
                }
                .buttonStyle(.borderedProminent)
                .keyboardShortcut(.defaultAction)
                .disabled(!validURL)
            }
        }
        .padding(20)
        .frame(width: 460)
    }
}

struct ProjectEditorSheet: View {
    @EnvironmentObject private var store: EndpointStore
    @Environment(\.dismiss) private var dismiss

    @State private var error: String?
    @State private var saving = false
    @State private var name: String = ""
    @State private var repoURL: String = ""
    @State private var branch: String = "main"
    @State private var gitUsername: String = ""
    @State private var gitSecret: String = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Label(store.newProject ? "新建工作区" : "编辑工作区", systemImage: "folder")
                .font(.headline)
            Form {
                Section {
                    TextField("工作区名称", text: $name)
                    TextField("Git 仓库", text: $repoURL, prompt: Text("留空使用临时工作区"))
                    TextField("默认分支", text: $branch)
                }
                Section("仓库凭据（可选）") {
                    TextField("用户名", text: $gitUsername)
                    SecureField("Token 或 SSH 私钥", text: $gitSecret, prompt: Text("留空保留原凭据"))
                }
            }.formStyle(.grouped)
            if let error { Text(error).foregroundStyle(.red).textSelection(.enabled) }
            HStack {
                Spacer()
                Button("取消") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("保存") {
                    saving = true
                    var project = store.newProject ? ProjectDTO() : store.currentProject ?? ProjectDTO()
                    project.name = name
                    project.defaultRepoUrl = repoURL
                    project.defaultBranch = branch
                    project.gitUsername = gitUsername
                    Task {
                        defer { saving = false }
                        do {
                            try await store.saveProject(project, gitSecret: gitSecret)
                            dismiss()
                        } catch {
                            self.error = error.localizedDescription
                        }
                    }
                }
                .keyboardShortcut(.defaultAction)
                .disabled(saving || !store.isConnected || name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
        .padding(20)
        .frame(width: 540, height: 420)
        .onAppear {
            if !store.newProject, let cur = store.currentProject {
                populate(from: cur)
            }
        }
    }

    private func populate(from p: ProjectDTO) {
        name = p.name
        repoURL = p.defaultRepoUrl
        branch = p.defaultBranch.isEmpty ? "main" : p.defaultBranch
        gitUsername = p.gitUsername
    }
}
