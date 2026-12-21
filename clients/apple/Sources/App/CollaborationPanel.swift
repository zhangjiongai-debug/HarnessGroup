import SwiftUI

struct CollaborationPanel: View {
    @EnvironmentObject private var store: EndpointStore
    let tab: InspectorTab
    @State private var board = ProjectBoard()
    @State private var subject = ""
    @State private var tree = ""
    @State private var name = ""
    @State private var role = ""
    @State private var prompt = ""
    @State private var requirePlan = true
    @State private var draft: [String: String] = [:]
    @State private var feedback: [String: String] = [:]
    @State private var failure = ""
    @State private var busy = false
    @State private var revision = 0
    @State private var deleting: ProjectBoard.Item?

    private var items: [ProjectBoard.Item] { board.tasks ?? [] }
    private var plans: [ProjectBoard.Plan] { board.plans ?? [] }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if !failure.isEmpty {
                Label(failure, systemImage: "exclamationmark.triangle").foregroundStyle(.orange)
                    .onTapGesture { failure = "" }
            }
            if tab == .workflows {
                WorkflowPanel(board: board, send: send)
            } else if tab == .schedules {
                SchedulePanel(board: board, send: send)
            } else if tab == .tasks { graph } else {
                if tab == .team { members }
                reviews
                if tab == .team { history }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .buttonStyle(.bordered).controlSize(.small).disabled(busy)
        .task {
            while !Task.isCancelled {
                if !busy { await request(tab == .workflows ? "list_workflows" : tab == .schedules ? "list_crons" : "snapshot", BoardInput()) }
                do { try await Task.sleep(for: .seconds(3)) } catch { break }
            }
        }
        .alert("删除任务？", isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }),
               presenting: deleting) { item in
            Button("删除", role: .destructive) { send("delete_task", BoardInput(task_id: item.id)) }
            Button("取消", role: .cancel) {}
        } message: { Text($0.subject) }
    }

    private func send(_ op: String, _ input: BoardInput, done: @escaping () -> Void = {}) {
        guard !busy else { return }
        busy = true
        Task {
            defer { busy = false }
            await request(op, input, done: done)
        }
    }

    @MainActor private func request(_ op: String, _ input: BoardInput, done: () -> Void = {}) async {
        guard let client = store.activeClient else { return }
        let project = store.selectedProjectID
        revision += 1
        let expected = revision
        do {
            let result = try await client.projectBoard(project, op, input)
            guard !Task.isCancelled, revision == expected, store.activeClient === client,
                  project == store.selectedProjectID else { return }
            if op == "run_workflow" {
                board.runId = result.runId
            } else if op == "get_workflow_run" {
                board.detail = result.detail
                board.arguments = result.arguments
            } else {
                var next = result
                next.detail = board.detail
                next.arguments = board.arguments
                next.runId = board.runId
                board = next
            }
            if op != "snapshot" && op != "list_crons" && op != "list_workflows" { failure = "" }
            done()
        } catch {
            if !Task.isCancelled && revision == expected { failure = error.localizedDescription }
        }
    }

    @ViewBuilder private var graph: some View {
        Label("项目任务图 · \(items.count)", systemImage: "point.3.connected.trianglepath.dotted").font(.headline)
        TextField("任务标题", text: $subject)
        HStack {
            TextField("绑定工作树（可选）", text: $tree)
            Button("新增") {
                send("create_task", BoardInput(subject: subject, worktree: tree)) { subject = ""; tree = "" }
            }.disabled(subject.isEmpty)
        }
        ForEach(Set(items.map(\.level)).sorted(), id: \.self) { level in
            Text("第 \(level + 1) 层").font(.caption).foregroundStyle(.secondary)
            ForEach(items.filter { $0.level == level }) { item in
                taskCard(item)
            }
        }
    }

    private func taskTitle(_ id: String) -> String {
        items.first { $0.id == id }?.subject ?? String(id.prefix(8))
    }

    private func taskCard(_ item: ProjectBoard.Item) -> some View {
        let names = ["ready": "可认领", "blocked": "等待依赖", "running": "执行中", "completed": "已完成"]
        return VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text(item.subject).bold()
                Spacer()
                Text(names[item.status] ?? item.status).foregroundStyle(.secondary)
            }
            if !item.description.isEmpty { Text(item.description) }
            if let deps = item.blockedBy, !deps.isEmpty {
                Text("依赖 · " + deps.map(taskTitle).joined(separator: "、"))
            }
            Text([String(item.id.prefix(8)), item.owner, item.worktree].filter { !$0.isEmpty }.joined(separator: " · "))
                .font(.caption).foregroundStyle(.secondary).textSelection(.enabled)
            HStack {
                Menu("加依赖") {
                    ForEach(items.filter { $0.id != item.id && !(item.blockedBy ?? []).contains($0.id) }) { other in
                        Button(other.subject) {
                            send("update_task", BoardInput(task_id: item.id, addBlockedBy: [other.id]))
                        }
                    }
                }.disabled(!item.owner.isEmpty || items.count < 2)
                Button("重置") { send("reset_task", BoardInput(task_id: item.id)) }
                Button("删除", role: .destructive) { deleting = item }
            }
        }.padding(10).background(.quaternary, in: RoundedRectangle(cornerRadius: 9))
    }

    @ViewBuilder private var members: some View {
        Label("项目团队", systemImage: "person.2").font(.headline)
        HStack {
            TextField("队友名称", text: $name)
            TextField("职责", text: $role)
        }
        TextField("独立工作树名称（默认同名）", text: $tree)
        TextField("初始指令（可选）", text: $prompt, axis: .vertical)
        Toggle("每项任务先审批计划", isOn: $requirePlan)
        Button("创建队友并自动认领") {
            send("spawn_teammate", BoardInput(worktree: tree, name: name, role: role, model: store.selectedModelProfileID,
                                              prompt: prompt, require_plan: requirePlan)) {
                name = ""; role = ""; tree = ""; prompt = ""
            }
        }.disabled(name.isEmpty || role.isEmpty)
        ForEach(board.team ?? []) { member in memberCard(member) }
        Divider()
    }

    private func memberCard(_ member: ProjectBoard.Member) -> some View {
        let pending = plans.contains { $0.id == member.plan && $0.status == "pending" }
        let status = member.stopped ? "已停止" : pending ? "待审批" : member.run.isEmpty ? "等待中" : "运行中"
        return VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text(member.name).bold()
                Text(member.role)
                Spacer()
                Text(status).foregroundStyle(.secondary)
            }
            Text("工作树 · \(member.worktree)" + (member.requirePlan ? " · 需审批" : "")).font(.caption)
            if !member.task.isEmpty { Text(taskTitle(member.task)) }
            if !member.error.isEmpty { Text(member.error).foregroundStyle(.orange) }
            if !member.stopped {
                TextField("消息或计划要求", text: Binding(get: { draft[member.id] ?? "" }, set: { draft[member.id] = $0 }), axis: .vertical)
                HStack {
                    Button("发送") {
                        send("send_message", BoardInput(to: member.id, content: draft[member.id])) { draft[member.id] = "" }
                    }.disabled((draft[member.id] ?? "").isEmpty)
                    Button("要求计划") {
                        send("request_plan", BoardInput(teammate: member.id, task: draft[member.id])) { draft[member.id] = "" }
                    }.disabled(!member.run.isEmpty)
                    Spacer()
                    Button("停止", role: .destructive) { send("request_shutdown", BoardInput(teammate: member.id)) }
                }
            }
        }.padding(10).background(.quaternary, in: RoundedRectangle(cornerRadius: 9))
    }

    @ViewBuilder private var reviews: some View {
        Label("团队计划审批", systemImage: "doc.text.magnifyingglass").font(.headline)
        if !plans.contains(where: { $0.status == "pending" }) { Text("暂无待审计划").foregroundStyle(.secondary) }
        ForEach(plans.filter { $0.status == "pending" }) { plan in
            Text("\(plan.name) · \(taskTitle(plan.task)) · v\(plan.version)").bold()
            Text(plan.body).textSelection(.enabled)
            TextField("审批意见", text: Binding(get: { feedback[plan.id] ?? "" }, set: { feedback[plan.id] = $0 }), axis: .vertical)
            HStack {
                Button("驳回修改") { review(plan, false) }
                Button("批准执行") { review(plan, true) }.buttonStyle(.borderedProminent)
            }
        }
    }

    private func review(_ plan: ProjectBoard.Plan, _ approved: Bool) {
        send("review_plan", BoardInput(request_id: plan.id, approve: approved, feedback: feedback[plan.id]))
    }

    @ViewBuilder private var history: some View {
        DisclosureGroup("历史计划") {
            ForEach(plans.reversed().filter { $0.status != "pending" }) { plan in
                Text("\(plan.name) · v\(plan.version) · \(plan.status)").bold()
                Text(plan.body + "\n" + plan.feedback).textSelection(.enabled)
            }
        }
        Divider()
        Label("消息记录", systemImage: "tray").font(.headline)
        ForEach(Array((board.messages ?? []).enumerated().reversed()), id: \.offset) { entry in
            let m = entry.element
            Text("\(m.from) → \(m.to) · \(Date(timeIntervalSince1970: Double(m.at)/1000).formatted())")
                .font(.caption).foregroundStyle(.secondary)
            Text(m.content).textSelection(.enabled)
        }
    }
}
