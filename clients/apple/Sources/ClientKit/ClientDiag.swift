import Foundation
#if canImport(CryptoKit)
import CryptoKit
#endif

/// Behavior-neutral client diagnostics. Appends JSON lines to
/// ~/Library/Logs/HarnessGroup/client-diagnostics.jsonl (override with
/// HARNESS_CLIENT_DIAGNOSTICS_PATH, disable with HARNESS_CLIENT_DIAGNOSTICS=0).
/// Never records request/response bodies, headers, API keys, tokens, passwords or cookies;
/// free text is passed through sanitize() and truncated.
enum ClientDiag {
    private static let lock = NSLock()

    static var logURL: URL? {
        let env = ProcessInfo.processInfo.environment
        if env["HARNESS_CLIENT_DIAGNOSTICS"] == "0" { return nil }
        if let override = env["HARNESS_CLIENT_DIAGNOSTICS_PATH"], !override.isEmpty {
            return URL(fileURLWithPath: override)
        }
        // Keep unit test runs out of the real log.
        if env["XCTestConfigurationFilePath"] != nil || ProcessInfo.processInfo.processName.contains("xctest")
            || ProcessInfo.processInfo.arguments.contains(where: { $0.contains(".xctest") }) {
            return nil
        }
        return FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Logs/HarnessGroup", isDirectory: true)
            .appendingPathComponent("client-diagnostics.jsonl")
    }

    private static let patterns: [(NSRegularExpression, String)] = {
        let specs: [(String, String)] = [
            (#"(?i)Bearer\s+[A-Za-z0-9._\-+/=]+"#, "Bearer [REDACTED]"),
            (#"(?i)(api[_-]?key|access[_-]?token|refresh[_-]?token|id[_-]?token|token|password|passwd|secret|authorization|cookie|credential)(["']?\s*[:=]\s*["']?)([^\s"',;&}]+)"#, "$1$2[REDACTED]"),
            (#"\b(sk|ghp|gho|ghu|ghs|github_pat)-[A-Za-z0-9_\-]{6,}"#, "[REDACTED]"),
            (#"\beyJ[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{4,}"#, "[REDACTED_JWT]"),
            (#"data:[a-z]+/[^\"'\s]+;base64,[A-Za-z0-9+/=]+"#, "data:[REDACTED]"),
        ]
        return specs.compactMap { p, t in (try? NSRegularExpression(pattern: p)).map { ($0, t) } }
    }()

    static func sanitize(_ raw: String, maxLength: Int = 500) -> String {
        var text = raw
        for (re, template) in patterns {
            text = re.stringByReplacingMatches(in: text, range: NSRange(text.startIndex..., in: text), withTemplate: template)
        }
        if text.count > maxLength { text = String(text.prefix(maxLength)) + "…" }
        return text
    }

    static func sha256Prefix(_ text: String) -> String {
        #if canImport(CryptoKit)
        return SHA256.hash(data: Data(text.utf8)).map { String(format: "%02x", $0) }.joined().prefix(16).description
        #else
        return ""
        #endif
    }

    static func errorFields(_ error: Error) -> [String: Any] {
        let ns = error as NSError
        var f: [String: Any] = [
            "error_domain": ns.domain,
            "error_code": ns.code,
            "error": sanitize(error.localizedDescription, maxLength: 600),
        ]
        if let urlError = error as? URLError { f["url_error_code"] = urlError.code.rawValue }
        return f
    }

    static func log(_ event: String, fields: [String: Any] = [:]) {
        guard let url = logURL else { return }
        let now = Date()
        let fmt = ISO8601DateFormatter()
        fmt.timeZone = TimeZone(secondsFromGMT: 8 * 3600) ?? .current
        fmt.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        let info = Bundle.main.infoDictionary ?? [:]
        var rec: [String: Any] = [
            "ts": fmt.string(from: now),
            "ts_unix_ms": Int64(now.timeIntervalSince1970 * 1000),
            "component": "macos-client",
            "pid": ProcessInfo.processInfo.processIdentifier,
            "app_version": (info["CFBundleShortVersionString"] as? String) ?? "",
            "app_build": (info["CFBundleVersion"] as? String) ?? "",
            "app_commit": (info["HGBuildCommit"] as? String) ?? "",
            "event": event,
        ]
        for (k, v) in fields { rec[k] = v }
        guard JSONSerialization.isValidJSONObject(rec),
              var data = try? JSONSerialization.data(withJSONObject: rec, options: [.sortedKeys]) else { return }
        data.append(0x0A)
        lock.lock()
        defer { lock.unlock() }
        do {
            try FileManager.default.createDirectory(at: url.deletingLastPathComponent(), withIntermediateDirectories: true)
            if !FileManager.default.fileExists(atPath: url.path) {
                FileManager.default.createFile(atPath: url.path, contents: nil, attributes: [.posixPermissions: 0o600])
            }
            let handle = try FileHandle(forWritingTo: url)
            defer { try? handle.close() }
            try handle.seekToEnd()
            try handle.write(contentsOf: data)
        } catch {
            // Logging must never affect the client.
        }
    }

    /// Records launch information once per process.
    static func logLaunch() {
        log("client_startup", fields: [
            "os_version": ProcessInfo.processInfo.operatingSystemVersionString,
            "bundle_path": Bundle.main.bundlePath,
            "log_path": logURL?.path ?? "",
        ])
    }

    // MARK: - Displayed run events

    /// Records what the client received and applied to the conversation UI for a run.
    static func logRunEvent(_ ev: RunEventDTO) {
        var f: [String: Any] = [
            "run_id": ev.runId,
            "session_id": ev.sessionId,
            "seq": ev.seq,
            "event_ts_unix_ms": ev.timestampUnixMs,
        ]
        var kind = ""
        if let s = ev.statusChanged {
            kind = "status_changed"
            f["status"] = s.status.rawValue
            f["detail"] = sanitize(s.detail ?? "", maxLength: 500)
            f["worker_id"] = s.workerId ?? ""
            if let r = s.round { f["round"] = r }
        } else if let m = ev.messageAppended {
            kind = "message_appended"
            f["role"] = m.role
            f["message_id"] = m.id
            f["synthetic"] = m.synthetic
            let text = m.blocks.compactMap { $0.text }.joined(separator: "\n")
            f["text_chars"] = text.count
            f["text_sha256_16"] = sha256Prefix(text)
            f["text_preview"] = sanitize(text, maxLength: 200)
            f["block_kinds"] = m.blocks.map { b -> String in
                if b.text != nil { return "text" }
                if b.thinking != nil { return "thinking" }
                if b.toolUse != nil { return "tool_use" }
                if b.toolResult != nil { return "tool_result" }
                if b.image != nil { return "image" }
                return "other"
            }
            let tools = m.blocks.compactMap { $0.toolUse?.name } + m.blocks.compactMap { $0.toolResult != nil ? "tool_result" : nil }
            if !tools.isEmpty { f["tools"] = tools }
        } else if let u = ev.usageRecorded {
            kind = "usage_recorded"
            f["category"] = u.category
            f["provider_name"] = u.providerName
            f["model"] = u.model
            f["input_tokens"] = u.usage.inputTokens
            f["output_tokens"] = u.usage.outputTokens
            f["cache_read_tokens"] = u.usage.cacheReadTokens
            f["cache_write_tokens"] = u.usage.cacheWriteTokens
        } else if let c = ev.runCompleted {
            kind = "run_completed"
            _ = c
        } else if let x = ev.runFailed {
            kind = "run_failed"
            f["code"] = x.code ?? ""
            f["message"] = sanitize(x.message ?? "", maxLength: 1000)
            f["retryable"] = x.retryable ?? false
        } else if let p = ev.runPaused {
            kind = "run_paused"
            f["reason"] = p.reason?.rawValue ?? ""
            f["detail"] = sanitize(p.detail ?? "", maxLength: 500)
        } else if let a = ev.activityLogged {
            kind = "activity"
            f["category"] = a.category.rawValue
            f["source"] = a.source
            f["summary"] = sanitize(a.summary, maxLength: 300)
            f["detail"] = sanitize(a.detail, maxLength: 800)
        } else if let i = ev.interruptRaised {
            kind = "interrupt_raised"
            f["interrupt_id"] = i.interruptId
            f["kind"] = i.kind
            f["tool_name"] = i.toolName
            f["reason"] = sanitize(i.reason, maxLength: 300)
        } else if ev.interruptResolved != nil {
            kind = "interrupt_resolved"
        } else if let d = ev.streamDelta {
            // Streaming text is high volume: only record tool starts.
            guard let t = d.toolStart else { return }
            kind = "tool_start"
            f["tool_name"] = t.toolName
            f["tool_use_id"] = t.toolUseId
        } else if ev.todosUpdated != nil {
            kind = "todos_updated"
        } else {
            return
        }
        f["kind"] = kind
        log("displayed_run_event", fields: f)
    }
}
