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

/// Main and auxiliary usage for the current context + deduplicated cumulative history across all categories (S13 / G3).
struct ConversationUsage {
    struct CategoryTotal: Equatable, Identifiable {
        var id: String { category }
        var category: String
        var label: String
        var callCount: Int
        var physicalAttempts: Int
        var retriedCalls: Int
        var inputTokens: Int64
        var outputTokens: Int64
        var cacheReadTokens: Int64
        var cacheWriteTokens: Int64
        var cacheReportedInputTokens: Int64
        var cacheUnreportedInputTokens: Int64
        var uncachedInputTokens: Int64 { max(0, cacheReportedInputTokens - cacheReadTokens) }
        var totalTokens: Int64 { inputTokens + outputTokens }
    }

    struct RunReconciliation: Equatable, Identifiable {
        var id: String { runId }
        var runId: String
        var logicalRounds: Int
        var physicalAttempts: Int
        var recordCount: Int
        var inputTokens: Int64
        var outputTokens: Int64
        var cacheReadTokens: Int64
        var cacheWriteTokens: Int64
        var cacheReportedInputTokens: Int64
        var cacheUnreportedInputTokens: Int64
        var uncachedInputTokens: Int64 { max(0, cacheReportedInputTokens - cacheReadTokens) }
        var categories: [String]
        var retryReasons: [String]
        var lastRecordedAtUnixMs: Int64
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
    /// Per-run physical request & cache reconciliation breakdown (G3).
    var runReconciliations: [RunReconciliation] = []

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

    var totalPhysicalAttempts: Int {
        categoryBreakdown.reduce(0) { $0 + $1.physicalAttempts }
    }

    var totalCacheReadTokens: Int64 {
        categoryBreakdown.reduce(Int64(0)) { $0 + $1.cacheReadTokens }
    }

    var totalUncachedInputTokens: Int64 {
        categoryBreakdown.reduce(Int64(0)) { $0 + $1.uncachedInputTokens }
    }

    var totalCacheUnreportedInputTokens: Int64 {
        categoryBreakdown.reduce(Int64(0)) { $0 + $1.cacheUnreportedInputTokens }
    }

    private static func breakdown(for records: [UsageRecordDTO]) -> [CategoryTotal] {
        var buckets: [String: CategoryTotal] = [:]
        for record in records {
            let key = record.isMain ? "USAGE_CATEGORY_MAIN" : record.category
            var cur = buckets[key] ?? CategoryTotal(
                category: key,
                label: UsageRecordDTO.displayName(for: key),
                callCount: 0,
                physicalAttempts: 0,
                retriedCalls: 0,
                inputTokens: 0,
                outputTokens: 0,
                cacheReadTokens: 0,
                cacheWriteTokens: 0,
                cacheReportedInputTokens: 0,
                cacheUnreportedInputTokens: 0
            )
            cur.callCount += 1
            cur.physicalAttempts += record.effectiveAttemptCount
            if record.effectiveAttemptCount > 1 || !record.retryReason.isEmpty {
                cur.retriedCalls += 1
            }
            cur.inputTokens += record.usage.inputTokens
            cur.outputTokens += record.usage.outputTokens
            cur.cacheReadTokens += record.usage.cacheReadTokens
            cur.cacheWriteTokens += record.usage.cacheWriteTokens
            if record.isCacheReported {
                cur.cacheReportedInputTokens += record.usage.inputTokens
            } else {
                cur.cacheUnreportedInputTokens += record.usage.inputTokens
            }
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

    private static func buildRunReconciliations(for records: [UsageRecordDTO]) -> [RunReconciliation] {
        var grouped: [String: [UsageRecordDTO]] = [:]
        var order: [String] = []
        for record in records {
            let key = record.runId.isEmpty ? "(未关联 Run)" : record.runId
            if grouped[key] == nil {
                order.append(key)
            }
            grouped[key, default: []].append(record)
        }
        var result: [RunReconciliation] = []
        for runId in order {
            guard let items = grouped[runId], !items.isEmpty else { continue }
            var distinctRounds = Set<UInt32>()
            var mainCalls = 0
            var physicalAttempts = 0
            var inputTokens: Int64 = 0
            var outputTokens: Int64 = 0
            var cacheReadTokens: Int64 = 0
            var cacheWriteTokens: Int64 = 0
            var cacheReportedInput: Int64 = 0
            var cacheUnreportedInput: Int64 = 0
            var categories: [String] = []
            var seenCategories = Set<String>()
            var retryReasons: [String] = []
            var seenReasons = Set<String>()
            var lastTs: Int64 = 0

            for rec in items {
                if rec.logicalRound > 0 {
                    distinctRounds.insert(rec.logicalRound)
                }
                if rec.isMain {
                    mainCalls += 1
                }
                physicalAttempts += rec.effectiveAttemptCount
                inputTokens += rec.usage.inputTokens
                outputTokens += rec.usage.outputTokens
                cacheReadTokens += rec.usage.cacheReadTokens
                cacheWriteTokens += rec.usage.cacheWriteTokens
                if rec.isCacheReported {
                    cacheReportedInput += rec.usage.inputTokens
                } else {
                    cacheUnreportedInput += rec.usage.inputTokens
                }
                let catLabel = rec.categoryDisplayName
                if seenCategories.insert(catLabel).inserted {
                    categories.append(catLabel)
                }
                let reason = rec.retryReason.trimmingCharacters(in: .whitespacesAndNewlines)
                if !reason.isEmpty && seenReasons.insert(reason).inserted {
                    retryReasons.append(reason)
                }
                if rec.recordedAtUnixMs > lastTs {
                    lastTs = rec.recordedAtUnixMs
                }
            }

            let logicalRounds = !distinctRounds.isEmpty ? distinctRounds.count : max(1, mainCalls)
            result.append(RunReconciliation(
                runId: runId,
                logicalRounds: logicalRounds,
                physicalAttempts: physicalAttempts,
                recordCount: items.count,
                inputTokens: inputTokens,
                outputTokens: outputTokens,
                cacheReadTokens: cacheReadTokens,
                cacheWriteTokens: cacheWriteTokens,
                cacheReportedInputTokens: cacheReportedInput,
                cacheUnreportedInputTokens: cacheUnreportedInput,
                categories: categories,
                retryReasons: retryReasons,
                lastRecordedAtUnixMs: lastTs
            ))
        }
        return result.reversed()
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
        runReconciliations = Self.buildRunReconciliations(for: records)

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
