import Foundation

extension ExecutionPolicyDTO {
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
        if goalCondition == "" { fields.append("goal_condition") }
        if customContextLimit == false { fields.append("custom_context_limit") }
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
