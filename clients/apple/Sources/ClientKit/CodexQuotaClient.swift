import Foundation

struct ChatGPTQuota: Equatable, Sendable {
    let used: Double
    let reset: Date?
    let received: Date

    func valid(at date: Date) -> Bool { date < (reset ?? received.addingTimeInterval(300)) }
}

/// One short-lived stdio session. Only Codex itself accesses its login.
enum CodexQuotaClient {
    enum Failure: LocalizedError {
        case missing, login, mismatch, unavailable, noWindows

        var errorDescription: String? {
            switch self {
            case .missing: return "未找到 Codex，请安装 ChatGPT 或 Codex CLI。"
            case .login: return "请在 Codex 中使用 ChatGPT 账号登录。"
            case .mismatch: return "无法确认账号一致，请检查 Codex 和当前 ChatGPT 配置的登录邮箱。"
            case .unavailable: return "无法读取 Codex 额度，请检查网络和 Codex 版本后重试。"
            case .noWindows: return "Codex 未返回有效的 5 小时或每周额度。"
            }
        }
    }

    typealias Object = [String: Any]

    static func matches(_ account: Object?, email: String) -> Bool {
        guard account?["type"] as? String == "chatgpt", let actual = account?["email"] as? String,
              !email.isEmpty else { return false }
        return email.caseInsensitiveCompare(actual) == .orderedSame
    }

    static func windows(_ result: Object, now: Date = Date()) -> [Int: ChatGPTQuota] {
        let buckets = result["rateLimitsByLimitId"] as? Object
        guard let bucket = (buckets?["codex"] ?? result["rateLimits"]) as? Object,
              bucket["limitId"] == nil || bucket["limitId"] as? String == "codex" else { return [:] }
        func number(_ value: Any?) -> Double? {
            guard let value = value as? NSNumber, CFGetTypeID(value) != CFBooleanGetTypeID() else { return nil }
            return value.doubleValue
        }
        var values: [Int: ChatGPTQuota] = [:]
        for key in ["primary", "secondary"] {
            guard let window = bucket[key] as? Object, let duration = number(window["windowDurationMins"]),
                  duration == 300 || duration == 10080, let used = number(window["usedPercent"]),
                  (0...100).contains(used) else { continue }
            let timestamp = number(window["resetsAt"])
            if let timestamp, !(now.timeIntervalSince1970..<253402300800).contains(timestamp) { continue }
            let quota = ChatGPTQuota(used: used, reset: timestamp.map(Date.init(timeIntervalSince1970:)), received: now)
            if quota.valid(at: now) { values[Int(duration)] = quota }
        }
        return values
    }

    static func read(email: String) async throws -> [Int: ChatGPTQuota] {
        let home = FileManager.default.homeDirectoryForCurrentUser
        let paths = ["/Applications/ChatGPT.app/Contents/Resources/codex-cli/CodexCLI.app/Contents/MacOS/codex",
                     "/Applications/Codex.app/Contents/Resources/codex",
                     "/opt/homebrew/bin/codex", "/usr/local/bin/codex", home.path + "/.local/bin/codex"]
        guard let path = paths.first(where: FileManager.default.isExecutableFile(atPath:)) else { throw Failure.missing }
        let process = Process(), input = Pipe(), output = Pipe()
        process.executableURL = URL(fileURLWithPath: path)
        process.currentDirectoryURL = home
        process.arguments = ["app-server"]
        var environment = ProcessInfo.processInfo.environment
        environment["PATH"] = "/opt/homebrew/bin:/usr/local/bin:" + (environment["PATH"] ?? "/usr/bin:/bin")
        process.environment = environment
        process.standardInput = input
        process.standardOutput = output
        process.standardError = FileHandle.nullDevice
        try process.run()
        let writer = input.fileHandleForWriting
        _ = fcntl(writer.fileDescriptor, F_SETNOSIGPIPE, 1)
        let timeout = Task {
            try await Task.sleep(for: .seconds(20))
            if process.isRunning { process.terminate() }
        }
        defer {
            timeout.cancel()
            try? writer.close()
            if process.isRunning { process.terminate() }
        }
        func send(_ message: Object) throws {
            try writer.write(contentsOf: JSONSerialization.data(withJSONObject: message) + Data([10]))
        }
        return try await withTaskCancellationHandler {
            try Task.checkCancellation()
            try send(["id": 1, "method": "initialize", "params": ["clientInfo": ["name": "HarnessGroup", "version": "1"]]])
            var expected = 1
            for try await line in output.fileHandleForReading.bytes.lines {
                try Task.checkCancellation()
                guard let reply = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? Object,
                      reply["id"] as? Int == expected, reply["method"] == nil else { continue }
                guard let result = reply["result"] as? Object else { throw Failure.unavailable }
                switch expected {
                case 1:
                    try send(["method": "initialized"])
                    try send(["id": 2, "method": "account/read", "params": ["refreshToken": false]])
                case 2:
                    guard let account = result["account"] as? Object, account["type"] as? String == "chatgpt" else { throw Failure.login }
                    guard matches(account, email: email) else { throw Failure.mismatch }
                    try send(["id": 3, "method": "account/rateLimits/read", "params": [:]])
                default:
                    let values = windows(result)
                    guard !values.isEmpty else { throw Failure.noWindows }
                    return values
                }
                expected += 1
            }
            throw Failure.unavailable
        } onCancel: {
            if process.isRunning { process.terminate() }
        }
    }
}
