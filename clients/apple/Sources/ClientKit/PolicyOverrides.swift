import Foundation

extension ExecutionPolicyDTO {
    /// Send the client default explicitly: an omitted browser flag is off on the worker.
    func toolOverrides(inheriting project: ExecutionPolicyDTO?) -> ToolFeaturePolicyDTO {
        var features = toolFeatures ?? ToolFeaturePolicyDTO()
        features.browserEnabled = features.browserEnabled ?? project?.toolFeatures?.browserEnabled ?? true
        return features
    }

    /// Proto3 drops zero values for these non-optional fields in a queued request.
    var explicitZeroFields: [String]? {
        var fields: [String] = []
        if sandbox?.enabled == false { fields.append("sandbox.enabled") }
        if sandbox?.allowNetwork == false { fields.append("sandbox.allow_network") }
        if sandbox?.extraWritablePaths == [] { fields.append("sandbox.extra_writable_paths") }
        if sandbox?.protectedWritePaths == [] { fields.append("sandbox.protected_write_paths") }
        if allowedCommandPrefixes == [] { fields.append("allowed_command_prefixes") }
        if deniedCommandPrefixes == [] { fields.append("denied_command_prefixes") }
        if hooks == [] { fields.append("hooks") }
        if checkpointsEnabled == false { fields.append("checkpoints_enabled") }
        if customSystemPrompt == "" { fields.append("custom_system_prompt") }
        if maxRounds == 0 { fields.append("max_rounds") }
        if maxArtifactBytes == "0" { fields.append("max_artifact_bytes") }
        if interruptTimeoutSec == 0 { fields.append("interrupt_timeout_sec") }
        if backgroundMaxTurns == 0 { fields.append("background_max_turns") }
        if subagentMaxTurns == 0 { fields.append("subagent_max_turns") }
        if subagentTimeoutSeconds == 0 { fields.append("subagent_timeout_seconds") }
        if contextCharLimit == 0 { fields.append("context_char_limit") }
        if headlessBackground == false { fields.append("headless_background") }
        if planMode == false { fields.append("plan_mode") }
        if goalPaused == false { fields.append("goal_paused") }
        if goalCondition == "" { fields.append("goal_condition") }
        if customContextLimit == false { fields.append("custom_context_limit") }
        if toolFeatures?.browserEnabled == false { fields.append("tool_features.browser_enabled") }
        if toolFeatures?.teamToolsEnabled == false { fields.append("tool_features.team_tools_enabled") }
        if toolFeatures?.taskGraphToolsEnabled == false { fields.append("tool_features.task_graph_tools_enabled") }
        if toolFeatures?.scheduleToolsEnabled == false { fields.append("tool_features.schedule_tools_enabled") }
        if toolFeatures?.workflowToolsEnabled == false { fields.append("tool_features.workflow_tools_enabled") }
        return fields.isEmpty ? nil : fields
    }
}

extension RuntimeSettings {
    func applying(_ policy: ExecutionPolicyDTO?) -> Self {
        guard let p = policy else { return self }
        var r = self
        if let value = p.maxRounds, value > 0 {
            r.maxTurns = Int(value)
            if p.limitTurns == nil { r.limitTurns = true }
        }
        if let value = p.limitTurns { r.limitTurns = value }
        if let value = p.doomLoopProtection { r.doomLoopProtection = value }
        if let value = p.backgroundMaxTurns { r.backgroundMaxTurns = Int(value) }
        if let value = p.subagentMaxTurns { r.subagentMaxTurns = Int(value) }
        if let value = p.subagentTimeoutSeconds { r.subagentTimeoutSeconds = Int(value) }
        if let value = p.customContextLimit { r.customContextLimit = value }
        if let value = p.contextCharLimit { r.contextCharLimit = Int(value) }
        if let value = p.contextSoftCapTokens { r.contextSoftCapTokens = Int(value) }
        if let value = p.autoWake { r.autoWake = value }
        return r
    }

    func changes(from base: Self) -> ExecutionPolicyDTO {
        ExecutionPolicyDTO(
            maxRounds: maxTurns == base.maxTurns ? nil : Int32(maxTurns),
            limitTurns: limitTurns == base.limitTurns && maxTurns == base.maxTurns ? nil : limitTurns,
            doomLoopProtection: doomLoopProtection == base.doomLoopProtection ? nil : doomLoopProtection,
            backgroundMaxTurns: backgroundMaxTurns == base.backgroundMaxTurns ? nil : Int32(backgroundMaxTurns),
            subagentMaxTurns: subagentMaxTurns == base.subagentMaxTurns ? nil : Int32(subagentMaxTurns),
            subagentTimeoutSeconds: subagentTimeoutSeconds == base.subagentTimeoutSeconds ? nil : Int32(subagentTimeoutSeconds),
            customContextLimit: customContextLimit == base.customContextLimit ? nil : customContextLimit,
            contextCharLimit: contextCharLimit == base.contextCharLimit ? nil : Int32(contextCharLimit),
            contextSoftCapTokens: contextSoftCapTokens == base.contextSoftCapTokens ? nil : Int32(contextSoftCapTokens),
            autoWake: autoWake == base.autoWake ? nil : autoWake
        )
    }
}

enum PolicyValidationError: LocalizedError, Equatable {
    case empty(String)
    case shellMetacharacters(String)
    case rootPathDisallowed

    var errorDescription: String? {
        switch self {
        case .empty(let field): return "\(field)不能为空"
        case .shellMetacharacters(let value): return "允许的命令前缀「\(value)」不能包含管道、重定向或命令替换符号"
        case .rootPathDisallowed: return "额外可写目录不能设置为根目录 /"
        }
    }
}

enum PermissionRuleValidator {
    static let builtinForbiddenCommands: [String] = [
        "sudo …",
        "shutdown / reboot",
        "mkfs* / dd if=",
        "rm -rf / 或 ~ 或 $HOME",
        "> /dev/sda / /dev/nvme*",
        ":(){ :|:& };:",
    ]

    static let builtinProtectedPaths: [String] = [
        "~/.ssh", "~/.gnupg", "~/.aws", "~/.kube", "~/.config/gh",
        "~/Library/Keychains", "~/.netrc", "~/.npmrc", "~/.pypirc", "<workspace>/.git/hooks",
    ]

    static func normalizePrefix(_ raw: String) -> String {
        raw.trimmingCharacters(in: .whitespacesAndNewlines)
            .split(whereSeparator: \.isWhitespace)
            .joined(separator: " ")
    }

    static func validateAllowedPrefix(_ raw: String) -> Result<String, PolicyValidationError> {
        let norm = normalizePrefix(raw)
        if norm.isEmpty { return .failure(.empty("允许的命令前缀")) }
        let forbidden = CharacterSet(charactersIn: ";|&`><\r\n")
        if norm.rangeOfCharacter(from: forbidden) != nil || norm.contains("$(") {
            return .failure(.shellMetacharacters(norm))
        }
        return .success(norm)
    }

    static func validateDeniedPrefix(_ raw: String) -> Result<String, PolicyValidationError> {
        let norm = normalizePrefix(raw)
        if norm.isEmpty { return .failure(.empty("禁止的命令前缀")) }
        return .success(norm)
    }

    static func validateExtraWritablePath(_ raw: String) -> Result<String, PolicyValidationError> {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty { return .failure(.empty("额外可写目录")) }
        if trimmed == "/" { return .failure(.rootPathDisallowed) }
        return .success(trimmed)
    }

    static func validateProtectedWritePath(_ raw: String) -> Result<String, PolicyValidationError> {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty { return .failure(.empty("受保护路径")) }
        return .success(trimmed)
    }
}

enum McpValidation {
    static func normalizePrefix(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        return String(trimmed.map { ch in
            let isAsciiAlphaNum = ch.isASCII && (ch.isLetter || ch.isNumber)
            return (isAsciiAlphaNum || ch == "_" || ch == "-") ? ch : "_"
        })
    }

    static func isSensitiveKey(_ key: String) -> Bool {
        let lower = key.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if lower.isEmpty { return false }
        let markers = ["token", "secret", "key", "password", "passwd", "pwd", "auth", "cookie", "credential", "private", "bearer", "session", "signature", "cert"]
        return markers.contains { lower.contains($0) }
    }

    static func collisionError(name: String, editingID: String, existing: [McpServerSpecDTO]) -> String? {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        let prefix = normalizePrefix(trimmed)
        if prefix.isEmpty || prefix.allSatisfy({ $0 == "_" }) {
            return "服务名称规范化后不含有效工具前缀字符"
        }
        let canonical = prefix.lowercased()
        for other in existing where other.id != editingID {
            let otherTrimmed = other.name.trimmingCharacters(in: .whitespacesAndNewlines)
            let otherPrefix = normalizePrefix(otherTrimmed)
            if otherTrimmed.lowercased() == trimmed.lowercased() {
                return "服务名称与现有服务「\(otherTrimmed)」重名，请更换名称"
            }
            if otherPrefix.lowercased() == canonical {
                return "规范化前缀 mcp__\(prefix)__ 与现有服务「\(otherTrimmed)」（mcp__\(otherPrefix)__）冲突"
            }
        }
        return nil
    }
}
