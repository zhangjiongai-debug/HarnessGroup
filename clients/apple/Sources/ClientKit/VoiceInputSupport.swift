import Foundation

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
}

extension HarnessConnectClient {
    func transcribe(profileID: String, audio: Data, context: [String]) async throws -> String {
        struct Input: Encodable { var profileId: String; var audio: Data; var context: [String] }
        struct Result: Decodable { var text: String }
        let result: Result = try await callUnary(procedure: "/api/v1/voice-transcription",
            request: Input(profileId: profileID, audio: audio, context: context))
        return result.text
    }
}
