import Foundation

extension RunStatusDTO {
    func queueNotice(detail: String) -> String? {
        guard self == .queued else { return nil }
        if detail.isEmpty || detail == badgeText {
            return "已排队，工作节点可用后将自动执行"
        }
        return detail
    }
}

/// The worker's round status covers both inference and tool execution. Use the
/// streamed events to split them, including non-streaming tool calls in a final message.
enum TurnPhase: String {
    case thinking = "正在思考"
    case executing = "正在执行"

    static func change(for event: RunEventDTO) -> TurnPhase? {
        if let status = event.statusChanged, status.status == .running {
            let detail = status.detail ?? ""
            if detail == "审批已结束" || detail == "浏览器确认已结束" { return .executing }
            if detail.isEmpty || detail == status.status.badgeText || detail.hasPrefix("正在思考与执行") {
                return .thinking
            }
        }
        if let delta = event.streamDelta {
            if delta.toolStart != nil || delta.toolInput != nil { return .executing }
            if delta.thinking != nil || delta.text != nil { return .thinking }
        }
        if let message = event.messageAppended {
            if message.hasToolUse { return .executing }
            if message.isToolResultMessage { return .thinking }
        }
        return nil
    }

    func label(round: Int32, maxRounds: Int32) -> String {
        guard round > 0 else { return rawValue + "…" }
        let number = maxRounds > 0 ? "\(round)/\(maxRounds)" : "\(round)"
        return "\(rawValue) (第 \(number) 轮)…"
    }
}

/// Display-only history. The session's actual messages must stay compacted for
/// usage accounting and for the next turn sent to the worker.
struct TurnTimeline {
    struct Row: Identifiable, Equatable {
        var id: String { message.id }
        let message: ChatMessageDTO
        let isReply: Bool
        var totalSeconds: Int?
        var receipts: [String] = []
    }

    private var totals: [String: Int] = [:]
    private var summaryID: String?
    private var prefix: [Row] = []
    private var retainedIDs: Set<String> = []

    var isEmpty: Bool { totals.isEmpty && prefix.isEmpty }

    static func elapsed(_ seconds: Int) -> String {
        let s = max(0, seconds)
        return String(format: "%02d:%02d:%02d", s / 3600, s / 60 % 60, s % 60)
    }

    mutating func finish(messageID: String, from start: Date, to end: Date) {
        totals[messageID] = max(0, Int(end.timeIntervalSince(start)))
    }

    /// Returns the final assistant reply message ID in the latest turn, ignoring trailing synthetic messages.
    static func latestReplyID(in messages: [ChatMessageDTO]) -> String? {
        let start = messages.lastIndex(where: \.isTaskAnchor).map { $0 + 1 } ?? messages.startIndex
        return messages[start...].last {
            $0.role == "assistant" && !$0.hasToolUse && !$0.plainText.isEmpty
        }?.id
    }

    /// The worker replaces the old conversation with a synthetic first message.
    /// Keep the visible turns, not tool payloads, and put the receipt *after* them.
    mutating func compact(before: [ChatMessageDTO], after: [ChatMessageDTO], receipt: String) -> Bool {
        guard let summary = after.first, summary.isCompactSummary, summary.id != before.first?.id else { return false }
        var previous = rows(for: before, running: false, details: false).filter {
            $0.isReply || $0.message.isTaskAnchor || !$0.receipts.isEmpty
        }
        guard !previous.isEmpty else { return false }
        previous[previous.count - 1].receipts.append(receipt)
        // Pending messages can survive the rewrite. Render them only once, on
        // the original side of the receipt, even when more turns follow.
        retainedIDs = Set(after.dropFirst().map(\.id)).intersection(previous.map(\.id))
        prefix = previous
        summaryID = summary.id
        totals.removeAll()
        return true
    }

    func rows(for messages: [ChatMessageDTO], running: Bool, details: Bool) -> [Row] {
        let restored = summaryID != nil && messages.first?.id == summaryID
        var result = restored ? prefix : []
        var requestTime: Int64?
        for i in messages.indices.dropFirst(restored ? 1 : 0) {
            let message = messages[i]
            if restored && retainedIDs.contains(message.id) { continue }
            let anchor = message.isTaskAnchor
            if anchor { requestTime = message.synthetic ? nil : message.createdAtUnixMs }
            let nextAnchor = messages[(i + 1)...].firstIndex(where: \.isTaskAnchor)
            let turnEnd = nextAnchor ?? messages.endIndex
            let turnClosed = nextAnchor != nil || !running
            let hasLaterAssistant = messages[(i + 1)..<turnEnd].contains { $0.role == "assistant" }
            let endOfTurn = turnClosed && !hasLaterAssistant
            var seconds = totals[message.id]
            let reply = (endOfTurn || seconds != nil) && message.role == "assistant" && !message.hasToolUse && !message.plainText.isEmpty
            // On a freshly opened session only message timestamps are available.
            if seconds == nil, reply, let start = requestTime, start > 0, message.createdAtUnixMs >= start {
                seconds = Int((message.createdAtUnixMs - start) / 1000)
            }
            let receipt = message.isCompactSummary
            guard details || anchor || reply || seconds != nil || receipt else { continue }
            var row = Row(message: message, isReply: reply, totalSeconds: seconds)
            if receipt { row.receipts.append("上下文压缩完成") }
            result.append(row)
        }
        return result
    }
}
