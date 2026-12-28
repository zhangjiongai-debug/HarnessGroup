import SwiftUI

struct BackgroundTaskCard: View {
    @EnvironmentObject private var store: EndpointStore
    let task: BackgroundTaskDTO
    @State private var prompt = ""
    private var running: Bool { task.status == "running" }
    private var isAcp: Bool { task.isAcp }
    private var canResumeAcp: Bool {
        guard isAcp,
              task.acpAgentName != nil,
              let raw = task.requestJson?.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: raw) as? [String: Any],
              let sid = (obj["acp_session_id"] as? String) ?? (obj["session_id"] as? String), !sid.isEmpty
        else { return false }
        return true
    }
    private var status: String {
        ["running": "运行中", "completed": "已完成", "cancelled": "已取消",
         "failed": "失败", "paused": "待继续", "interrupted": "已中断"][task.status] ?? task.status
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Label(
                    isAcp ? task.acpDisplayTitle : "后台命令",
                    systemImage: isAcp ? "person.badge.shield.checkmark" : "terminal"
                )
                Text(status).foregroundStyle(task.status == "failed" ? Color.red : Color.secondary)
                Spacer()
                TimelineView(.periodic(from: .now, by: running ? 1 : 3600)) { time in
                    let end = running ? Int64(time.date.timeIntervalSince1970 * 1000) : task.finishedAtMs
                    Text("\(max(0, end - task.startedAtMs) / 1000) 秒").monospacedDigit()
                }
                if running {
                    Button("取消") { Task { await store.cancelTask(task) } }
                } else if !isAcp { Text("退出码 \(task.exitCode ?? 0)") }
            }
            if !isAcp {
                Text(task.id).font(.caption.monospaced()).foregroundStyle(.secondary)
                if let step = task.steps?.last { Text(step) }
                if let output = task.output { Text(output).lineLimit(3) }
            }
            DisclosureGroup("会话详情") {
                VStack(alignment: .leading, spacing: 6) {
                    if isAcp {
                        Text(task.id).font(.caption.monospaced()).foregroundStyle(.secondary)
                    }
                    if let req = task.requestJson, !req.isEmpty { Text(req) }
                    if let steps = task.steps, !steps.isEmpty { Text(steps.joined(separator: " → ")) }
                    ForEach(task.messages ?? []) { message in
                        Text(message.role).bold()
                        Text(message.plainText)
                        ForEach(Array(message.blocks.enumerated()), id: \.offset) { _, block in
                            if let tool = block.toolUse { Text(tool.name + " " + tool.inputJson) }
                            if let result = block.toolResult { Text(result.content) }
                        }
                    }
                    if let output = task.output, !output.isEmpty { Text(output) }
                    if let patch = task.patch, !patch.isEmpty {
                        Text("工作树 " + (task.worktree ?? "")).bold()
                        Text(patch).font(.caption.monospaced())
                        Button("复制补丁") {
                            NSPasteboard.general.clearContents()
                            NSPasteboard.general.setString(patch, forType: .string)
                        }
                    }
                    if canResumeAcp && !running {
                        TextField("追加要求", text: $prompt, axis: .vertical)
                        Button("请主模型继续外部智能体会话") {
                            store.resumeTask(task, prompt: prompt)
                            prompt = ""
                        }.disabled(prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || store.submitting)
                    }
                }.frame(maxWidth: .infinity, alignment: .leading)
            }
        }.font(.callout).textSelection(.enabled).padding(10)
            .background(.quaternary.opacity(0.5), in: RoundedRectangle(cornerRadius: 10))
    }
}
