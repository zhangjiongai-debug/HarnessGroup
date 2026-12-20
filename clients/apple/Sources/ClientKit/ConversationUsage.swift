extension ChatMessageDTO {
    var isCompactSummary: Bool {
        guard synthetic && role == "user" else { return false }
        let text = plainText
        return text.hasPrefix("[Manual compact]\n")
            || text.hasPrefix("[Auto compact]\n")
            || text.hasPrefix("[Reactive compact]\n")
    }
}

/// Main usage for the current context. Billing history stays in usageRecords.
struct ConversationUsage {
    var input: Int64 = 0
    var output: Int64 = 0
    var cache: Int64 = 0
    var cacheWrite: Int64 = 0
    var lastModel: UsageRecordDTO?
    var estimated = false
    var auxiliary: [UsageRecordDTO] = []

    init(_ session: SessionDetailDTO?) {
        guard let session else { return }
        let records = session.usageRecords
        auxiliary = records.filter { !$0.isMain }
        let boundary = records.lastIndex(where: \.isCompaction)
        let start = boundary.map { records.index(after: $0) } ?? records.startIndex
        let first = session.messages.first
        let compacted = first?.isCompactSummary == true
        // Older workers replaced the history without recording compaction usage.
        let legacy = compacted && session.messages.count == 1 && boundary == nil
        if !legacy {
            for record in records[start...] where record.isMain {
                lastModel = record
                cacheWrite += record.usage.cacheWriteTokens
                input += record.usage.inputTokens
                output += record.usage.outputTokens
                cache += record.usage.cacheReadTokens
            }
        }
        guard input == 0, output == 0, boundary != nil || legacy else { return }
        // The retained request + quoted summary is input, not an assistant reply.
        // No provider tokenizer is available locally; exclude images and system prompts.
        if compacted, let text = first?.plainText {
            let quarters = text.unicodeScalars.reduce(Int64(0)) { $0 + ($1.isASCII ? 1 : 4) }
            input = (quarters + 3) / 4
        } else if let boundary {
            // Live event before the committed message arrives.
            input = records[boundary].usage.outputTokens
        }
        estimated = true
    }
}
