import SwiftUI
import UniformTypeIdentifiers

struct WorkflowPanel: View {
    @EnvironmentObject private var store: EndpointStore
    let board: ProjectBoard
    let send: (String, BoardInput, @escaping () -> Void) -> Void
    @State private var source = ""
    @State private var name = ""
    @State private var args = "{}"
    @State private var importing = false
    @State private var deleting = false
    @State private var importError = ""
    @State private var showDetail = false

    private var workflows: [ProjectBoard.Workflow] { board.workflows ?? [] }
    private var selected: ProjectBoard.Workflow? { workflows.first { $0.name == name } }

    var body: some View {
        Label("项目工作流", systemImage: "flowchart").font(.headline)
        HStack {
            Button("新建模板") {
                var candidate = "new-workflow"
                var n = 2
                while workflows.contains(where: { $0.name == candidate }) {
                    candidate = "new-workflow-\(n)"
                    n += 1
                }
                name = ""
                source = """
                {
                  "name": "\(candidate)",
                  "description": "处理输入文本",
                  "phases": [{
                    "name": "Run",
                    "steps": [{"label": "step1", "prompt": "请处理以下内容：{{args.input}}"}]
                  }],
                  "output": "{{steps.step1}}"
                }
                """
            }
            Button("导入 JSON") { importing = true }
                .fileImporter(isPresented: $importing, allowedContentTypes: [.json]) { result in
                    do {
                        let url = try result.get()
                        let scoped = url.startAccessingSecurityScopedResource()
                        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
                        guard try url.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0 <= 524288 else {
                            importError = "定义超过 512 KiB"
                            return
                        }
                        source = try String(contentsOf: url, encoding: .utf8)
                        name = ""
                        importError = ""
                    } catch { importError = error.localizedDescription }
                }
        }
        if !importError.isEmpty { Text(importError).foregroundStyle(.orange) }
        Picker("已保存", selection: $name) {
            Text("请选择").tag("")
            ForEach(workflows) { Text($0.name).tag($0.name) }
        }.onChange(of: name) { _, _ in
            if let selected {
                source = pretty(selected.definition)
                let defaults = selected.params.mapValues { $0 == "array" ? [] as [String] as Any : "" as Any }
                if let data = try? JSONSerialization.data(withJSONObject: defaults, options: [.prettyPrinted, .sortedKeys]) {
                    args = String(decoding: data, as: UTF8.self)
                }
            }
        }
        if !source.isEmpty || selected != nil {
            editor($source, height: 185)
            HStack {
                Button("按名称保存") {
                    let key = (try? JSONSerialization.jsonObject(with: Data(source.utf8)) as? [String: Any])?["name"] as? String
                    send("save_workflow", BoardInput(definition: source)) { name = key ?? "" }
                }
                Button("删除", role: .destructive) { deleting = true }.disabled(selected == nil)
                    .alert("删除工作流「\(name)」？", isPresented: $deleting) {
                        Button("删除", role: .destructive) {
                            send("delete_workflow", BoardInput(name: name)) { source = ""; name = "" }
                        }
                        Button("取消", role: .cancel) {}
                    } message: { Text("保留运行历史。续跑需要同名定义。") }
            }
        }
        if let selected {
            Text(selected.description)
            Text("参数 JSON · 步骤无法读取文件，请直接传入内容。").font(.caption)
            editor($args, height: 85)
            Button("运行已保存的工作流") {
                send("run_workflow", BoardInput(args: args, name: name, model: store.selectedModelProfileID)) {}
            }
        }
        if let id = board.runId { Text("已提交 \(id)").font(.caption).textSelection(.enabled) }
        Divider()
        Text("最近运行").font(.headline)
        ForEach(board.history ?? []) { run in
            history(run)
            Divider()
        }
        .sheet(isPresented: $showDetail) {
            if let run = board.detail { detail(run) }
        }
    }

    private func pretty(_ text: String) -> String {
        guard let value = try? JSONSerialization.jsonObject(with: Data(text.utf8)),
              let data = try? JSONSerialization.data(withJSONObject: value, options: [.prettyPrinted, .sortedKeys]) else { return text }
        return String(decoding: data, as: UTF8.self)
    }

    private func editor(_ value: Binding<String>, height: CGFloat) -> some View {
        TextEditor(text: value).font(.system(.caption, design: .monospaced))
            .frame(height: height).border(.secondary.opacity(0.4))
    }

    private func history(_ run: ProjectBoard.WorkflowRun) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            Text("\(run.name) · \(run.status)").bold()
            Text(Date(timeIntervalSince1970: Double(run.at) / 1000).formatted())
            Text("调用 \(run.calls) · 复用 \(run.cached) · Token ↑\(run.input) ↓\(run.output)")
            if !run.error.isEmpty { Text(run.error).foregroundStyle(.orange) }
            HStack {
                Button("查看步骤与结果") {
                    send("get_workflow_run", BoardInput(id: run.id)) { showDetail = true }
                }
                if run.status == "running" {
                    Button("停止", role: .destructive) {
                        send("stop_workflow_run", BoardInput(id: run.id)) {}
                    }
                } else {
                    Button("原参数续跑") { send("run_workflow", BoardInput(resume_from_run_id: run.id)) {} }
                    if run.name == name {
                        Button("用当前参数续跑") {
                            send("run_workflow", BoardInput(args: args, resume_from_run_id: run.id)) {}
                        }
                    }
                }
            }
        }.font(.caption)
    }

    private func detail(_ run: ProjectBoard.WorkflowRun) -> some View {
        VStack(alignment: .leading) {
            HStack {
                Text("\(run.name) · \(run.model)").font(.headline)
                Spacer()
                Button("关闭") { showDetail = false }.keyboardShortcut(.cancelAction)
            }
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    Text(run.id)
                    Text(pretty(board.arguments ?? "{}"))
                    ForEach(run.steps ?? [], id: \.key) { step in
                        Divider()
                        Text("\(step.phase) / \(step.label) · \(step.status) · ↑\(step.input) ↓\(step.output)").bold()
                        Text(step.prompt).foregroundStyle(.secondary)
                        Text(step.error.isEmpty ? step.result : step.error)
                    }
                    Divider()
                    Text("最终结果").bold()
                    Text(run.error.isEmpty ? run.result ?? "" : run.error)
                }.frame(maxWidth: .infinity, alignment: .leading).textSelection(.enabled)
            }
        }.padding().frame(width: 610, height: 560)
    }
}
