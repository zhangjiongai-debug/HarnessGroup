import Foundation

enum VoiceDiag {
    private static let lock = NSLock()

    static var logURL: URL? {
        let env = ProcessInfo.processInfo.environment
        if env["HARNESS_VOICE_DIAGNOSTICS"] == "0" { return nil }
        if let override = env["HARNESS_VOICE_DIAGNOSTICS_PATH"], !override.isEmpty {
            return URL(fileURLWithPath: override)
        }
        return FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Logs/HarnessGroup", isDirectory: true)
            .appendingPathComponent("voice-diagnostics.jsonl")
    }

    static func sanitize(_ raw: String, maxLength: Int = 300) -> String {
        var text = raw
        if let re = try? NSRegularExpression(pattern: #"(?i)Bearer\s+[A-Za-z0-9._\-+/=]+"#) {
            text = re.stringByReplacingMatches(in: text, range: NSRange(text.startIndex..., in: text), withTemplate: "Bearer [REDACTED]")
        }
        if let re = try? NSRegularExpression(pattern: #"sk-[A-Za-z0-9_\-]{8,}"#) {
            text = re.stringByReplacingMatches(in: text, range: NSRange(text.startIndex..., in: text), withTemplate: "sk-[REDACTED]")
        }
        if let re = try? NSRegularExpression(pattern: #"data:audio/[^\"\'\s]+"#) {
            text = re.stringByReplacingMatches(in: text, range: NSRange(text.startIndex..., in: text), withTemplate: "data:audio/[REDACTED]")
        }
        if text.count > maxLength {
            text = String(text.prefix(maxLength))
        }
        return text
    }

    static func log(_ event: String, fields: [String: Any] = [:]) {
        guard let url = logURL else { return }
        let now = Date()
        let fmt = ISO8601DateFormatter()
        fmt.timeZone = TimeZone(secondsFromGMT: 8 * 3600) ?? .current
        fmt.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        var rec: [String: Any] = [
            "ts": fmt.string(from: now),
            "ts_unix_ms": Int64(now.timeIntervalSince1970 * 1000),
            "component": "macos-client",
            "pid": ProcessInfo.processInfo.processIdentifier,
            "event": event,
        ]
        for (k, v) in fields {
            rec[k] = v
        }
        guard JSONSerialization.isValidJSONObject(rec),
              var data = try? JSONSerialization.data(withJSONObject: rec, options: [.sortedKeys]) else {
            return
        }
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
            // Never disrupt voice input on logging failure.
        }
    }
}

enum VoiceInputSupport {
    static func profile(in profiles: [ModelProfileDTO], selectedID: String) -> ModelProfileDTO? {
        let eligible = profiles.filter { $0.billingVendor == .qwen && $0.hasApiKey }
        return eligible.first { $0.id == selectedID } ?? eligible.first
    }

    static func sensitive(_ text: String) -> Bool {
        let normalized = text.lowercased().filter { !" _-".contains($0) }
        return ["securetext", "password", "passcode", "passwd", "secret", "apikey", "token",
                "onetimecode", "creditcard", "密码", "口令", "验证码", "密钥", "银行卡", "信用卡"]
            .contains { normalized.contains($0) } ||
            text.range(of: #"(?i)\b(sk-|xai-|ghp_|bearer\s+)[a-z0-9_-]{6,}"#, options: .regularExpression) != nil
    }

    static func hints(workspace: String, title: String, draft: String, window: [String]) -> [String] {
        let terms = "HarnessGroup、会话、工作区、控制层、工作节点、检查器、计划模式、模型、MCP、Git、检查点"
        var result = [String]()
        for raw in [terms, workspace, title, draft] + window {
            let piece = raw.prefix(1600).split(whereSeparator: { $0.isWhitespace }).joined(separator: " ")
            let text = String(piece.unicodeScalars.prefix(400))
            guard !text.isEmpty, !sensitive(piece),
                  !result.contains(where: { $0.localizedCaseInsensitiveContains(text) }) else { continue }
            result.append(text)
            if result.count == 5 { break }
        }
        return result.reversed()
    }

    // Diagnostic helper: compute peak PCM16 sample amplitude without changing isSilent behavior.
    static func wavPeak(_ wav: Data) -> Int {
        let bytes = [UInt8](wav)
        guard bytes.count >= 12, bytes[0..<4].elementsEqual("RIFF".utf8),
              bytes[8..<12].elementsEqual("WAVE".utf8) else { return -1 }
        var i = 12
        while i + 8 <= bytes.count {
            let size = bytes[(i+4)..<(i+8)].reversed().reduce(0) { ($0 << 8) | Int($1) }
            let start = i + 8
            if bytes[i..<(i+4)].elementsEqual("data".utf8) {
                var peak = 0
                var j = start
                let end = min(bytes.count, start + size)
                while j + 1 < end {
                    let sample = Int16(bitPattern: UInt16(bytes[j]) | UInt16(bytes[j+1]) << 8)
                    let amp = abs(Int(sample))
                    if amp > peak { peak = amp }
                    j += 2
                }
                return peak
            }
            let next = start + size + (size & 1)
            if next <= i { break }
            i = next
        }
        return -1
    }

    // AVAudioRecorder emits little-endian mono PCM16. Skip metadata and odd chunk padding.
    static func isSilent(_ wav: Data) -> Bool {
        let bytes = [UInt8](wav)
        guard bytes.count >= 12, bytes[0..<4].elementsEqual("RIFF".utf8),
              bytes[8..<12].elementsEqual("WAVE".utf8) else { return true }
        var i = 12
        while i + 8 <= bytes.count {
            let size = bytes[(i+4)..<(i+8)].reversed().reduce(0) { ($0 << 8) | Int($1) }
            let start = i + 8
            if bytes[i..<(i+4)].elementsEqual("data".utf8) {
                var j = start
                let end = min(bytes.count, start + size)
                while j + 1 < end {
                    let sample = Int16(bitPattern: UInt16(bytes[j]) | UInt16(bytes[j+1]) << 8)
                    if abs(Int(sample)) >= 32 { return false }
                    j += 2
                }
                return true
            }
            i = start + size + (size & 1)
        }
        return true
    }

    static func userFacingError(_ error: Error) -> String {
        if let ce = error as? ConnectClientError {
            switch ce {
            case let .serverError(code, message, status):
                if code == "no_words" {
                    return "没有识别到文字，请重新录音。"
                }
                let trimmed = VoiceDiag.sanitize(
                    message.trimmingCharacters(in: .whitespacesAndNewlines),
                    maxLength: 300
                )
                if !trimmed.isEmpty && trimmed != "请求失败" {
                    return trimmed
                }
                return "控制端返回错误（HTTP \(status)），请检查控制端日志或千问配置后重试。"
            case .invalidURL:
                return "控制端地址无效，请检查控制端配置。"
            default:
                let desc = VoiceDiag.sanitize(String(describing: ce), maxLength: 300)
                return desc.isEmpty ? "控制端请求失败，请重试。" : "控制端请求失败：\(desc)"
            }
        }
        if error is DecodingError {
            return "无法解析控制端返回的语音识别结果，请稍后重试。"
        }
        let ns = error as NSError
        if ns.domain == NSURLErrorDomain {
            let detail = VoiceDiag.sanitize(ns.localizedDescription, maxLength: 200)
            return "无法连接控制端（\(detail)），请检查控制端连接后重试。"
        }
        let desc = VoiceDiag.sanitize(
            error.localizedDescription.trimmingCharacters(in: .whitespacesAndNewlines),
            maxLength: 300
        )
        return desc.isEmpty ? "语音转写失败，请重试。" : "语音转写失败：\(desc)"
    }
}

extension HarnessConnectClient {
    func transcribe(profileID: String, audio: Data, context: [String], voiceSessionID: String = "") async throws -> String {
        struct Input: Encodable { var profileId: String; var audio: Data; var context: [String] }
        struct Result: Decodable { var text: String }
        let startedAt = Date()
        var httpStatus: Int?
        var responseBytes: Int?
        let baseFields: [String: Any] = [
            "voice_session_id": voiceSessionID,
            "profile_id": profileID,
            "audio_bytes": audio.count,
            "context_count": context.count,
            "context_lengths": context.map { $0.count },
        ]
        do {
            let result: Result = try await callUnary(
                procedure: "/api/v1/voice-transcription",
                request: Input(profileId: profileID, audio: audio, context: context),
                onHTTPResponse: { status, bytes in
                    httpStatus = status
                    responseBytes = bytes
                }
            )
            var fields = baseFields
            fields["outcome"] = "success"
            if let httpStatus { fields["http_status"] = httpStatus }
            if let responseBytes { fields["response_bytes"] = responseBytes }
            fields["text_len"] = result.text.count
            fields["latency_ms"] = Int64(Date().timeIntervalSince(startedAt) * 1000)
            VoiceDiag.log("voice_transcribe_http", fields: fields)
            return result.text
        } catch {
            var fields = baseFields
            if let httpStatus { fields["http_status"] = httpStatus }
            if let responseBytes { fields["response_bytes"] = responseBytes }
            fields["latency_ms"] = Int64(Date().timeIntervalSince(startedAt) * 1000)
            if let ce = error as? ConnectClientError {
                switch ce {
                case let .serverError(code, message, status):
                    fields["outcome"] = "http_error"
                    fields["http_status"] = status
                    fields["error_code"] = VoiceDiag.sanitize(code, maxLength: 80)
                    fields["error_message"] = VoiceDiag.sanitize(message, maxLength: 300)
                case let .invalidURL(u):
                    fields["outcome"] = "invalid_url"
                    fields["error_message"] = VoiceDiag.sanitize(u, maxLength: 200)
                default:
                    fields["outcome"] = "client_error"
                    fields["error_message"] = VoiceDiag.sanitize(String(describing: ce), maxLength: 300)
                }
            } else if error is DecodingError {
                fields["outcome"] = "decode_error"
                fields["error_message"] = VoiceDiag.sanitize(String(describing: error), maxLength: 300)
            } else if (error as NSError).domain == NSURLErrorDomain {
                let ns = error as NSError
                fields["outcome"] = ns.code == NSURLErrorCancelled ? "cancelled" : "transport_error"
                fields["error_domain"] = ns.domain
                fields["error_code"] = ns.code
                fields["error_message"] = VoiceDiag.sanitize(ns.localizedDescription, maxLength: 300)
            } else {
                let ns = error as NSError
                fields["outcome"] = "other_error"
                fields["error_domain"] = ns.domain
                fields["error_code"] = ns.code
                fields["error_message"] = VoiceDiag.sanitize(ns.localizedDescription, maxLength: 300)
            }
            VoiceDiag.log("voice_transcribe_http", fields: fields)
            throw error
        }
    }
}
