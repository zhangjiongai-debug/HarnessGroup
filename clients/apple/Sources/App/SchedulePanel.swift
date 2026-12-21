import SwiftUI

struct SchedulePanel: View {
    @EnvironmentObject private var store: EndpointStore
    let board: ProjectBoard
    let send: (String, BoardInput, @escaping () -> Void) -> Void
    @State private var expression = "0 9 * * 1-5"
    @State private var zone = TimeZone.current.identifier
    @State private var prompt = ""
    @State private var session = false
    @State private var recurring = true
    @State private var durable = true
    @State private var deleting: ProjectBoard.Rule?

    var body: some View {
        Label("项目定时任务", systemImage: "clock").font(.headline)
        TextField("Cron 表达式", text: $expression)
        Text("分 时 日 月 星期（周日 0 或 7）\n例如 0 9 * * 1-5 表示周一至周五 09:00。")
            .font(.caption).foregroundStyle(.secondary)
        TextField("IANA 时区，例如 Asia/Shanghai", text: $zone)
        TextField("到时发送的提示词", text: $prompt, axis: .vertical).lineLimit(2...6)
        Picker("上下文", selection: $session) {
            Text("全新会话").tag(false)
            Text("当前会话").tag(true)
        }.pickerStyle(.segmented)
        HStack {
            Toggle("重复", isOn: $recurring)
            Toggle("重启后保留", isOn: $durable)
        }
        Text("目标 · " + (store.targetWorkerID.isEmpty ? "自动派发" : store.targetWorkerID))
            .font(.caption).foregroundStyle(.secondary)
        Button("添加规则") {
            let input = BoardInput(model: store.selectedModelProfileID, prompt: prompt,
                                   cron: expression, timezone: zone, mode: session ? "session" : "isolated",
                                   session: session ? store.selectedSessionID : nil, worker: store.targetWorkerID,
                                   recurring: recurring, durable: durable)
            send("schedule_cron", input) { prompt = "" }
        }.disabled(prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ||
                   zone.isEmpty || (session && store.selectedSessionID.isEmpty))
        Divider()
        Text("规则 · \(board.rules?.count ?? 0)").font(.headline)
        ForEach(board.rules ?? []) { rule in ruleCard(rule) }
        Divider()
        Text("运行历史 · \(board.runs?.count ?? 0)").font(.headline)
        ForEach(board.runs ?? []) { run in runCard(run) }
    }

    private func ruleCard(_ rule: ProjectBoard.Rule) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(rule.prompt).lineLimit(4).textSelection(.enabled)
            Text("\(rule.cron) · \(rule.timezone == "Local" ? "控制端本地时区" : rule.timezone)").monospaced()
            Text([String(rule.id.prefix(8)), rule.enabled ? "已启用" : "已停用",
                  rule.recurring ? "重复" : "单次", rule.durable ? "持久" : "临时",
                  rule.mode == "session" ? "会话 " + String(rule.session.prefix(8)) : "全新会话",
                  rule.target].joined(separator: " · ")).foregroundStyle(.secondary)
            HStack {
                Button(rule.enabled ? "停用" : "启用") {
                    send("enable_cron", BoardInput(id: rule.id, enabled: !rule.enabled)) {}
                }
                Button("立即运行") { send("run_cron", BoardInput(id: rule.id)) {} }
                Button("删除", role: .destructive) { deleting = rule }
            }
        }
        .font(.caption).padding(8).background(.quaternary, in: RoundedRectangle(cornerRadius: 8))
        .alert("删除定时规则？", isPresented: Binding(get: { deleting?.id == rule.id },
               set: { if !$0 { deleting = nil } })) {
            Button("删除", role: .destructive) { send("cancel_cron", BoardInput(id: rule.id)) {} }
            Button("取消", role: .cancel) {}
        } message: { Text("已提交的运行将继续，历史记录将保留。") }
    }

    private func runCard(_ run: ProjectBoard.ScheduledRun) -> some View {
        let date = Date(timeIntervalSince1970: Double(run.at) / 1000)
        let states = ["QUEUED": "排队中", "RUNNING": "执行中", "COMPLETED": "已完成",
                      "FAILED": "失败", "FAILED_WORKER_LOST": "工作端失联", "CANCELLED": "已取消",
                      "MATERIALIZING": "准备工作区", "BUILDING_IMAGE": "构建镜像",
                      "STARTING_POD": "启动容器", "FINALIZING": "正在收尾", "PAUSED": "已暂停", "WAITING_APPROVAL": "等待审批"]
        return VStack(alignment: .leading, spacing: 5) {
            HStack {
                Text(states[run.status] ?? run.status).bold()
                Text(run.manual ? "手动" : "定时")
                Spacer()
                if !run.done {
                    Button("停止运行") { send("stop_cron_run", BoardInput(id: run.id)) {} }
                }
            }
            Text("\(date.formatted()) · 规则 \(run.rule.prefix(8)) · \(run.mode)")
            Text(run.prompt).lineLimit(2)
            if !run.summary.isEmpty { Text(run.summary).textSelection(.enabled) }
            if !run.error.isEmpty { Text(run.error).foregroundStyle(.orange).textSelection(.enabled) }
            Text("Token 输入 \(run.input) · 输出 \(run.output)").foregroundStyle(.secondary)
        }.font(.caption).padding(8).background(.quaternary, in: RoundedRectangle(cornerRadius: 8))
    }
}
