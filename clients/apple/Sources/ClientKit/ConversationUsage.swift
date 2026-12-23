extension ChatMessageDTO {
    var isCompactSummary: Bool {
        guard synthetic && role == "user" else { return false }
        let text = plainText
        return text.hasPrefix("[Manual compact]\n")
            || text.hasPrefix("[Auto compact]\n")
            || text.hasPrefix("[Reactive compact]\n")
            || text.hasPrefix("[Context compacted]\n")
    }
}

/// Main and auxiliary usage for the current context + deduplicated cumulative history across all categories (S13).
struct ConversationUsage {
    struct CategoryTotal: Equatable, Identifiable {
        var id: String { category }
        var category: String
        var label: String
        var callCount: Int
        var inputTokens: Int64
        var outputTokens: Int64
        var cacheReadTokens: Int64
        var cacheWriteTokens: Int64
        var totalTokens: Int64 { inputTokens + outputTokens }
    }

    private static let categoryOrder = [
        "USAGE_CATEGORY_MAIN",
        "USAGE_CATEGORY_EVALUATOR",
        "USAGE_CATEGORY_TITLE",
        "USAGE_CATEGORY_COMPACTION",
        "USAGE_CATEGORY_MEMORY",
        "USAGE_CATEGORY_SUBAGENT",
        "USAGE_CATEGORY_WORKFLOW",
        "USAGE_CATEGORY_TEAMMATE",
    ]

    var input: Int64 = 0
    var output: Int64 = 0
    var cache: Int64 = 0
    var cacheWrite: Int64 = 0
    var lastModel: UsageRecordDTO?
    var estimated = false
    /// Auxiliary usage records in the current phase (after the last compaction boundary).
    var currentAuxiliary: [UsageRecordDTO] = []
    var currentAuxiliaryBreakdown: [CategoryTotal] = []
    /// Full deduplicated auxiliary usage history across all compactions.
    var auxiliary: [UsageRecordDTO] = []
    /// Full deduplicated usage history (never drops pre-compaction records).
    var allRecords: [UsageRecordDTO] = []
    var historyMainInput: Int64 = 0
    var historyMainOutput: Int64 = 0
    var categoryBreakdown: [CategoryTotal] = []

    var currentAuxiliaryInput: Int64 {
        currentAuxiliary.reduce(Int64(0)) { $0 + $1.usage.inputTokens }
    }

    var currentAuxiliaryOutput: Int64 {
        currentAuxiliary.reduce(Int64(0)) { $0 + $1.usage.outputTokens }
    }

    var currentAuxiliaryTotal: Int64 {
        currentAuxiliaryInput + currentAuxiliaryOutput
    }

    var auxiliaryBreakdown: [CategoryTotal] {
        categoryBreakdown.filter { $0.category != "USAGE_CATEGORY_MAIN" }
    }

    var historyAuxiliaryTotal: Int64 {
        auxiliaryBreakdown.reduce(Int64(0)) { $0 + $1.totalTokens }
    }

    var totalHistoryTokens: Int64 {
        categoryBreakdown.reduce(Int64(0)) { $0 + $1.totalTokens }
    }

    private static func breakdown(for records: [UsageRecordDTO]) -> [CategoryTotal] {
        var buckets: [String: CategoryTotal] = [:]
        for record in records {
            let key = record.isMain ? "USAGE_CATEGORY_MAIN" : record.category
            var cur = buckets[key] ?? CategoryTotal(
                category: key,
                label: UsageRecordDTO.displayName(for: key),
                callCount: 0,
                inputTokens: 0,
                outputTokens: 0,
                cacheReadTokens: 0,
                cacheWriteTokens: 0
            )
            cur.callCount += 1
            cur.inputTokens += record.usage.inputTokens
            cur.outputTokens += record.usage.outputTokens
            cur.cacheReadTokens += record.usage.cacheReadTokens
            cur.cacheWriteTokens += record.usage.cacheWriteTokens
            buckets[key] = cur
        }
        var sorted: [CategoryTotal] = []
        for k in categoryOrder {
            if let b = buckets.removeValue(forKey: k) { sorted.append(b) }
        }
        for (_, b) in buckets.sorted(by: { $0.key < $1.key }) {
            sorted.append(b)
        }
        return sorted
    }

    init(_ session: SessionDetailDTO?) {
        guard let session else { return }
        var seen = Set<String>()
        var records: [UsageRecordDTO] = []
        for r in session.usageRecords {
            if !r.id.isEmpty {
                if !seen.insert(r.id).inserted { continue }
            }
            records.append(r)
        }
        allRecords = records
        auxiliary = records.filter { !$0.isMain }

        // Full historical per-category breakdown (preserved across compactions, never loses or duplicates).
        for record in records where record.isMain {
            historyMainInput += record.usage.inputTokens
            historyMainOutput += record.usage.outputTokens
        }
        categoryBreakdown = Self.breakdown(for: records)

        // Current-phase context window accounting (after last compaction boundary).
        let boundary = records.lastIndex(where: \.isCompaction)
        let start = boundary.map { records.index(after: $0) } ?? records.startIndex
        let first = session.messages.first
        let compacted = first?.isCompactSummary == true
        // Older workers replaced the history without recording compaction usage.
        let legacy = compacted && session.messages.count == 1 && boundary == nil
        if !legacy {
            for record in records[start...] {
                if record.isMain {
                    lastModel = record
                    cacheWrite += record.usage.cacheWriteTokens
                    input += record.usage.inputTokens
                    output += record.usage.outputTokens
                    cache += record.usage.cacheReadTokens
                } else {
                    currentAuxiliary.append(record)
                }
            }
            currentAuxiliaryBreakdown = Self.breakdown(for: currentAuxiliary)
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
