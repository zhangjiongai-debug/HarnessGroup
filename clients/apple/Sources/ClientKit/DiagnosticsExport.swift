import Foundation

struct DiagnosticsExportRequestDTO: Encodable, Sendable {
    var sessionId: String?
    var includeWorkerLogs: Bool = true
    var maxBytesPerSource: Int?

    enum CodingKeys: String, CodingKey {
        case sessionId = "session_id"
        case includeWorkerLogs = "include_worker_logs"
        case maxBytesPerSource = "max_bytes_per_source"
    }
}

struct DiagnosticsRunSnapshotDTO: Codable, Equatable, Sendable {
    var runId: String
    var workerId: String?
    var status: String
    var errorMessage: String?
    var startedAtUnixMs: Int64?
    var finishedAtUnixMs: Int64?
    var latestSeq: UInt64?
    var pauseReason: String?
    var pauseDetail: String?

    enum CodingKeys: String, CodingKey {
        case runId = "run_id"
        case workerId = "worker_id"
        case status
        case errorMessage = "error_message"
        case startedAtUnixMs = "started_at_unix_ms"
        case finishedAtUnixMs = "finished_at_unix_ms"
        case latestSeq = "latest_seq"
        case pauseReason = "pause_reason"
        case pauseDetail = "pause_detail"
    }
}

struct DiagnosticsActivitySnapshotDTO: Codable, Equatable, Sendable {
    var id: String?
    var runId: String?
    var category: String?
    var title: String?
    var detail: String?
    var status: String?
    var createdAtUnixMs: Int64?

    enum CodingKeys: String, CodingKey {
        case id
        case runId = "run_id"
        case category
        case title
        case detail
        case status
        case createdAtUnixMs = "created_at_unix_ms"
    }
}

struct DiagnosticsSessionSnapshotDTO: Codable, Equatable, Sendable {
    var sessionId: String
    var projectId: String?
    var title: String?
    var createdAtUnixMs: Int64?
    var updatedAtUnixMs: Int64?
    var activeRunId: String?
    var lastRunStatus: String?
    var runs: [DiagnosticsRunSnapshotDTO]?
    var activityLogs: [DiagnosticsActivitySnapshotDTO]?

    enum CodingKeys: String, CodingKey {
        case sessionId = "session_id"
        case projectId = "project_id"
        case title
        case createdAtUnixMs = "created_at_unix_ms"
        case updatedAtUnixMs = "updated_at_unix_ms"
        case activeRunId = "active_run_id"
        case lastRunStatus = "last_run_status"
        case runs
        case activityLogs = "activity_logs"
    }
}

struct DiagnosticsControlLogBundleDTO: Codable, Equatable, Sendable {
    var logPath: String?
    var lineCount: Int
    var truncated: Bool?
    var jsonl: String
    var readError: String?

    enum CodingKeys: String, CodingKey {
        case logPath = "log_path"
        case lineCount = "line_count"
        case truncated
        case jsonl
        case readError = "read_error"
    }
}

struct DiagnosticsWorkerLogBundleDTO: Codable, Equatable, Sendable {
    var workerId: String
    var hostname: String?
    var os: String?
    var arch: String?
    var status: String
    var error: String?
    var diagnosticsLogPath: String?
    var diagnosticsLineCount: Int
    var diagnosticsTruncated: Bool?
    var diagnosticsJsonl: String?
    var runtimeLogLineCount: Int
    var runtimeLogTruncated: Bool?
    var runtimeLog: String?

    enum CodingKeys: String, CodingKey {
        case workerId = "worker_id"
        case hostname
        case os
        case arch
        case status
        case error
        case diagnosticsLogPath = "diagnostics_log_path"
        case diagnosticsLineCount = "diagnostics_line_count"
        case diagnosticsTruncated = "diagnostics_truncated"
        case diagnosticsJsonl = "diagnostics_jsonl"
        case runtimeLogLineCount = "runtime_log_line_count"
        case runtimeLogTruncated = "runtime_log_truncated"
        case runtimeLog = "runtime_log"
    }
}

struct DiagnosticsExportResponseDTO: Codable, Equatable, Sendable {
    var exportedAtUnixMs: Int64
    var instanceId: String
    var controlVersion: String
    var session: DiagnosticsSessionSnapshotDTO?
    var windowSinceUnixMs: Int64
    var windowUntilUnixMs: Int64
    var controlPlane: DiagnosticsControlLogBundleDTO
    var workers: [DiagnosticsWorkerLogBundleDTO]
    var warnings: [String]?

    enum CodingKeys: String, CodingKey {
        case exportedAtUnixMs = "exported_at_unix_ms"
        case instanceId = "instance_id"
        case controlVersion = "control_version"
        case session
        case windowSinceUnixMs = "window_since_unix_ms"
        case windowUntilUnixMs = "window_until_unix_ms"
        case controlPlane = "control_plane"
        case workers
        case warnings
    }
}

extension HarnessConnectClient {
    /// Exports control-plane and worker diagnostic logs for the given session,
    /// or automatically resolves the most recently updated session when `sessionID` is nil/empty.
    func exportDiagnostics(
        sessionID: String? = nil,
        includeWorkerLogs: Bool = true,
        maxBytesPerSource: Int? = nil
    ) async throws -> DiagnosticsExportResponseDTO {
        let trimmed = sessionID?.trimmingCharacters(in: .whitespacesAndNewlines)
        let req = DiagnosticsExportRequestDTO(
            sessionId: (trimmed?.isEmpty == false) ? trimmed : nil,
            includeWorkerLogs: includeWorkerLogs,
            maxBytesPerSource: maxBytesPerSource
        )
        return try await callUnary(procedure: "/api/v1/diagnostics/export", request: req)
    }
}

struct DiagnosticsBundleResult: Equatable, Sendable {
    var zipURL: URL
    var sessionID: String
    var sessionTitle: String
    var controlLineCount: Int
    var workerCount: Int
    var okWorkerCount: Int
    var clientLineCount: Int
    var warnings: [String]
}

enum DiagnosticsBundleBuilder {
    static let defaultClientMaxBytes = 1_048_576

    /// Suggests a clean default zip filename for NSSavePanel.
    static func suggestedFilename(sessionID: String?, now: Date = Date()) -> String {
        let fmt = DateFormatter()
        fmt.locale = Locale(identifier: "en_US_POSIX")
        fmt.dateFormat = "yyyyMMdd-HHmmss"
        let stamp = fmt.string(from: now)
        let shortID: String
        if let sid = sessionID?.trimmingCharacters(in: .whitespacesAndNewlines), !sid.isEmpty {
            shortID = sanitizePathComponent(String(sid.prefix(12)))
        } else {
            shortID = "latest"
        }
        return "harness-diagnostics-\(shortID)-\(stamp).zip"
    }

    /// Reads and filters local `client-diagnostics.jsonl` for the exported session/window.
    static func readFilteredClientLog(
        from logURL: URL? = ClientDiag.logURL,
        sessionID: String,
        runIDs: Set<String>,
        sinceMs: Int64,
        untilMs: Int64,
        maxBytes: Int = defaultClientMaxBytes
    ) -> (jsonl: String, lineCount: Int, truncated: Bool) {
        guard let url = logURL,
              let data = try? Data(contentsOf: url),
              let text = String(data: data, encoding: .utf8) else {
            return ("", 0, false)
        }
        var matched: [String] = []
        var totalBytes = 0
        var truncated = false
        for rawLine in text.split(whereSeparator: \.isNewline) {
            let line = String(rawLine)
            if line.isEmpty { continue }
            if matchesClientDiagLine(line, sessionID: sessionID, runIDs: runIDs, sinceMs: sinceMs, untilMs: untilMs) {
                matched.append(line)
                totalBytes += line.utf8.count + 1
                while totalBytes > maxBytes && matched.count > 1 {
                    let removed = matched.removeFirst()
                    totalBytes -= removed.utf8.count + 1
                    truncated = true
                }
            }
        }
        if matched.isEmpty { return ("", 0, truncated) }
        return (matched.joined(separator: "\n") + "\n", matched.count, truncated)
    }

    private struct ClientLineProbe: Decodable {
        var sessionId: String?
        var runId: String?
        var tsUnixMs: Int64?

        enum CodingKeys: String, CodingKey {
            case sessionId = "session_id"
            case runId = "run_id"
            case tsUnixMs = "ts_unix_ms"
        }
    }

    static func matchesClientDiagLine(
        _ line: String,
        sessionID: String,
        runIDs: Set<String>,
        sinceMs: Int64,
        untilMs: Int64
    ) -> Bool {
        guard let data = line.data(using: .utf8),
              let probe = try? JSONDecoder().decode(ClientLineProbe.self, from: data) else {
            return false
        }
        let sid = probe.sessionId ?? ""
        let rid = probe.runId ?? ""
        if !sessionID.isEmpty && sid == sessionID { return true }
        if !rid.isEmpty && runIDs.contains(rid) { return true }
        if sid.isEmpty && rid.isEmpty, let ts = probe.tsUnixMs, ts > 0 {
            if (sinceMs <= 0 || ts >= sinceMs) && (untilMs <= 0 || ts <= untilMs) {
                return true
            }
        }
        return false
    }

    /// Writes the exported diagnostics payload and filtered local client log into a `.zip` archive.
    static func writeZipArchive(
        response: DiagnosticsExportResponseDTO,
        to destinationZipURL: URL,
        clientLogURL: URL? = ClientDiag.logURL
    ) throws -> DiagnosticsBundleResult {
        let fm = FileManager.default
        let tempRoot = fm.temporaryDirectory.appendingPathComponent("harness-diag-\(UUID().uuidString)", isDirectory: true)
        let folderName = destinationZipURL.deletingPathExtension().lastPathComponent
        let stageDir = tempRoot.appendingPathComponent(folderName.isEmpty ? "harness-diagnostics" : folderName, isDirectory: true)
        try fm.createDirectory(at: stageDir, withIntermediateDirectories: true)
        defer { try? fm.removeItem(at: tempRoot) }

        let sessionID = response.session?.sessionId ?? ""
        let sessionTitle = response.session?.title ?? ""
        let runIDs = Set((response.session?.runs ?? []).map(\.runId).filter { !$0.isEmpty })

        let clientLog = readFilteredClientLog(
            from: clientLogURL,
            sessionID: sessionID,
            runIDs: runIDs,
            sinceMs: response.windowSinceUnixMs,
            untilMs: response.windowUntilUnixMs
        )

        // 1. Control-plane JSONL
        if !response.controlPlane.jsonl.isEmpty {
            try response.controlPlane.jsonl.write(
                to: stageDir.appendingPathComponent("control-diagnostics.jsonl"),
                atomically: true,
                encoding: .utf8
            )
        }

        // 2. Per-worker diagnostic JSONL & runtime tracing logs
        var okWorkers = 0
        for worker in response.workers {
            if worker.status == "ok" { okWorkers += 1 }
            let safeID = sanitizePathComponent(worker.workerId.isEmpty ? "unknown" : worker.workerId)
            if let diagJsonl = worker.diagnosticsJsonl, !diagJsonl.isEmpty {
                try diagJsonl.write(
                    to: stageDir.appendingPathComponent("worker-\(safeID)-diagnostics.jsonl"),
                    atomically: true,
                    encoding: .utf8
                )
            }
            if let runtimeLog = worker.runtimeLog, !runtimeLog.isEmpty {
                try runtimeLog.write(
                    to: stageDir.appendingPathComponent("worker-\(safeID)-runtime.log"),
                    atomically: true,
                    encoding: .utf8
                )
            }
        }

        // 3. Client-side JSONL
        if !clientLog.jsonl.isEmpty {
            try clientLog.jsonl.write(
                to: stageDir.appendingPathComponent("client-diagnostics.jsonl"),
                atomically: true,
                encoding: .utf8
            )
        }

        // 4. Compact summary.json (metadata without inline log blobs)
        struct SummaryWorker: Encodable {
            var workerId: String
            var hostname: String?
            var os: String?
            var arch: String?
            var status: String
            var error: String?
            var diagnosticsLineCount: Int
            var diagnosticsTruncated: Bool
            var runtimeLogLineCount: Int
            var runtimeLogTruncated: Bool
        }
        struct SummaryDoc: Encodable {
            var exportedAtUnixMs: Int64
            var instanceId: String
            var controlVersion: String
            var windowSinceUnixMs: Int64
            var windowUntilUnixMs: Int64
            var session: DiagnosticsSessionSnapshotDTO?
            var controlPlaneLineCount: Int
            var controlPlaneTruncated: Bool
            var controlPlaneReadError: String?
            var clientLineCount: Int
            var clientTruncated: Bool
            var workers: [SummaryWorker]
            var warnings: [String]
        }

        let summaryDoc = SummaryDoc(
            exportedAtUnixMs: response.exportedAtUnixMs,
            instanceId: response.instanceId,
            controlVersion: response.controlVersion,
            windowSinceUnixMs: response.windowSinceUnixMs,
            windowUntilUnixMs: response.windowUntilUnixMs,
            session: response.session,
            controlPlaneLineCount: response.controlPlane.lineCount,
            controlPlaneTruncated: response.controlPlane.truncated ?? false,
            controlPlaneReadError: response.controlPlane.readError,
            clientLineCount: clientLog.lineCount,
            clientTruncated: clientLog.truncated,
            workers: response.workers.map {
                SummaryWorker(
                    workerId: $0.workerId,
                    hostname: $0.hostname,
                    os: $0.os,
                    arch: $0.arch,
                    status: $0.status,
                    error: $0.error,
                    diagnosticsLineCount: $0.diagnosticsLineCount,
                    diagnosticsTruncated: $0.diagnosticsTruncated ?? false,
                    runtimeLogLineCount: $0.runtimeLogLineCount,
                    runtimeLogTruncated: $0.runtimeLogTruncated ?? false
                )
            },
            warnings: response.warnings ?? []
        )
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        let summaryData = try encoder.encode(summaryDoc)
        try summaryData.write(to: stageDir.appendingPathComponent("summary.json"), options: .atomic)

        // 5. Human-readable README.txt
        var readmeLines: [String] = [
            "HarnessGroup 诊断日志包",
            "========================",
            "导出时间: \(formatUnixMs(response.exportedAtUnixMs))",
            "控制端实例: \(response.instanceId) (版本 \(response.controlVersion))",
            "会话 ID: \(sessionID.isEmpty ? "无" : sessionID)",
            "会话标题: \(sessionTitle.isEmpty ? "无" : sessionTitle)",
            "时间窗口: \(formatUnixMs(response.windowSinceUnixMs)) ~ \(formatUnixMs(response.windowUntilUnixMs))",
            "",
            "包含文件：",
            "- summary.json: 会话元数据、Run 执行状态、活动日志与各节点状态汇总",
            "- control-diagnostics.jsonl: 控制端诊断日志（\(response.controlPlane.lineCount) 行）",
            "- client-diagnostics.jsonl: macOS 客户端本地日志（\(clientLog.lineCount) 行）",
        ]
        for worker in response.workers {
            let safeID = sanitizePathComponent(worker.workerId.isEmpty ? "unknown" : worker.workerId)
            readmeLines.append(
                "- worker-\(safeID): 状态=\(worker.status), 诊断日志=\(worker.diagnosticsLineCount) 行, 运行日志=\(worker.runtimeLogLineCount) 行"
                + ((worker.error?.isEmpty == false) ? "（\(worker.error!)）" : "")
            )
        }
        if let warnings = response.warnings, !warnings.isEmpty {
            readmeLines.append("")
            readmeLines.append("注意事项：")
            for w in warnings {
                readmeLines.append("- \(w)")
            }
        }
        try (readmeLines.joined(separator: "\n") + "\n").write(
            to: stageDir.appendingPathComponent("README.txt"),
            atomically: true,
            encoding: .utf8
        )

        // 6. Zip via /usr/bin/ditto
        if fm.fileExists(atPath: destinationZipURL.path) {
            try fm.removeItem(at: destinationZipURL)
        }
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: "/usr/bin/ditto")
        proc.arguments = ["-c", "-k", "--keepParent", stageDir.path, destinationZipURL.path]
        let errPipe = Pipe()
        proc.standardError = errPipe
        try proc.run()
        proc.waitUntilExit()
        guard proc.terminationStatus == 0 else {
            let msg = String(data: errPipe.fileHandleForReading.readDataToEndOfFile(), encoding: .utf8) ?? "ditto failed"
            throw NSError(domain: "DiagnosticsBundleBuilder", code: Int(proc.terminationStatus), userInfo: [
                NSLocalizedDescriptionKey: "打包诊断日志失败：\(msg.trimmingCharacters(in: .whitespacesAndNewlines))"
            ])
        }

        return DiagnosticsBundleResult(
            zipURL: destinationZipURL,
            sessionID: sessionID,
            sessionTitle: sessionTitle,
            controlLineCount: response.controlPlane.lineCount,
            workerCount: response.workers.count,
            okWorkerCount: okWorkers,
            clientLineCount: clientLog.lineCount,
            warnings: response.warnings ?? []
        )
    }

    static func sanitizePathComponent(_ raw: String) -> String {
        let allowed = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "-_."))
        let cleaned = raw.unicodeScalars.map { allowed.contains($0) ? Character($0) : "_" }
        let s = String(cleaned).trimmingCharacters(in: CharacterSet(charactersIn: "."))
        return s.isEmpty ? "item" : s
    }

    private static func formatUnixMs(_ ms: Int64) -> String {
        guard ms > 0 else { return "-" }
        let fmt = ISO8601DateFormatter()
        fmt.timeZone = TimeZone(secondsFromGMT: 8 * 3600) ?? .current
        fmt.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return fmt.string(from: Date(timeIntervalSince1970: Double(ms) / 1000.0))
    }
}
