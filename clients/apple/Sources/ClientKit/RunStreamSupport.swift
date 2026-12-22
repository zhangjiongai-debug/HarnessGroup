import Foundation

/// Helpers for the SubscribeRunEvents stream: keepalive detection, cursor tracking and reconnect policy.
enum RunStreamSupport {
    // Older servers accept concurrent submissions but overwrite the previous turn.
    static func supportsSessionQueue(apiVersion: String) -> Bool {
        let parts = apiVersion.drop(while: { $0 == "v" }).split(separator: ".")
        guard parts.count >= 2, let major = Int(parts[0]), let minor = Int(parts[1]) else { return false }
        return major == 1 && minor >= 1
    }

    /// True when the control plane supports no-input `continue_run` resumption (`v1.2+`).
    static func supportsContinueRun(apiVersion: String) -> Bool {
        let parts = apiVersion.drop(while: { $0 == "v" }).split(separator: ".")
        guard parts.count >= 2, let major = Int(parts[0]), let minor = Int(parts[1]) else { return false }
        return major > 1 || (major == 1 && minor >= 2)
    }

    static func supportsProjectPolicy(apiVersion: String) -> Bool {
        let parts = apiVersion.drop(while: { $0 == "v" }).split(separator: ".")
        guard parts.count >= 2, let major = Int(parts[0]), let minor = Int(parts[1]) else { return false }
        return major > 1 || (major == 1 && minor >= 3)
    }

    static func supportsSessionState(apiVersion: String) -> Bool {
        let parts = apiVersion.drop(while: { $0 == "v" }).split(separator: ".")
        guard parts.count >= 2, let major = Int(parts[0]), let minor = Int(parts[1]) else { return false }
        return major > 1 || (major == 1 && minor >= 5)
    }

    /// Control-plane keepalive frames carry seq == 0 and no payload. They only keep the connection alive.
    static func isKeepalive(_ ev: RunEventDTO) -> Bool {
        guard ev.seq == 0 else { return false }
        return ev.statusChanged == nil && ev.streamDelta == nil && ev.messageAppended == nil
            && ev.todosUpdated == nil && ev.interruptRaised == nil && ev.interruptResolved == nil
            && ev.fileChanged == nil && ev.usageRecorded == nil && ev.imageBuildLog == nil
            && ev.runCompleted == nil && ev.runFailed == nil && ev.runPaused == nil && ev.mcpDiscovery == nil
            && ev.sandboxStatus == nil && ev.checkpointCreated == nil && ev.browserState == nil
            && ev.activityLogged == nil
    }

    /// Advances the per-run cursor; keepalive frames (seq 0) never change it.
    static func advanceSeq(_ current: UInt64, with ev: RunEventDTO) -> UInt64 {
        if isKeepalive(ev) { return current }
        return ev.seq > current ? ev.seq : current
    }

    /// True when the event signals the end of the run.
    static func isTerminalEvent(_ ev: RunEventDTO) -> Bool {
        if ev.runCompleted != nil || ev.runFailed != nil || ev.runPaused != nil { return true }
        if let sc = ev.statusChanged, sc.status.isTerminal { return true }
        return false
    }

    static func isCancellation(_ error: Error) -> Bool {
        if error is CancellationError { return true }
        let ns = error as NSError
        if ns.domain == NSURLErrorDomain && ns.code == NSURLErrorCancelled { return true }
        if let urlError = error as? URLError, urlError.code == .cancelled { return true }
        return false
    }

    /// Backoff before resubscribing after the Nth consecutive unexpected disconnect (0-based).
    static let reconnectDelays: [TimeInterval] = [0.5, 1, 2, 4, 5]
    static let fastRetries = 5

    static func reconnectDelay(consecutiveFailures: Int) -> TimeInterval {
        if consecutiveFailures < 0 { return reconnectDelays[0] }
        if consecutiveFailures < reconnectDelays.count { return reconnectDelays[consecutiveFailures] }
        return reconnectDelays[reconnectDelays.count - 1]
    }

    /// What the client knows about a run after its event stream ended without a terminal event.
    enum RunOutcome: Equatable {
        case finished(RunStatusDTO)
        case stillActive
        case unknown
    }

    /// Decides whether runID has finished based on the session summary held by the control plane.
    static func outcome(runID: String, summary: SessionSummaryDTO?) -> RunOutcome {
        guard let summary else { return .unknown }
        if summary.activeRunId == runID { return .stillActive }
        // A different owner may be the predecessor of a queued run. Consult GetRun.
        if summary.activeRunId.isEmpty {
            return .finished(summary.lastRunStatus.isTerminal ? summary.lastRunStatus : .completed)
        }
        return .unknown
    }
}

/// Minimal projection of harness.v1.RunRecord.
struct RunRecordDTO: Codable, Equatable, Sendable {
    var runId: String = ""
    var sessionId: String = ""
    var status: RunStatusDTO = .unspecified
    var startedAtUnixMs: Int64 = 0
    var finishedAtUnixMs: Int64 = 0
    var pauseReason: PauseReasonDTO = .unspecified
    var pauseDetail: String = ""
    var goalUnverifiedReason: String = ""

    enum CodingKeys: String, CodingKey {
        case runId, sessionId, status, startedAtUnixMs, finishedAtUnixMs, pauseReason, pauseDetail, goalUnverifiedReason
    }

    init() {}

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        runId = (try? c.decodeIfPresent(String.self, forKey: .runId)) ?? ""
        sessionId = (try? c.decodeIfPresent(String.self, forKey: .sessionId)) ?? ""
        startedAtUnixMs = ProtoNum.decodeInt64(c, forKey: .startedAtUnixMs)
        finishedAtUnixMs = ProtoNum.decodeInt64(c, forKey: .finishedAtUnixMs)
        if let raw = try? c.decodeIfPresent(String.self, forKey: .status) {
            status = RunStatusDTO(rawValue: raw) ?? .unspecified
        } else if let num = try? c.decodeIfPresent(Int.self, forKey: .status) {
            status = RunRecordDTO.statusFromNumber(num)
        }
        pauseReason = (try? c.decodeIfPresent(PauseReasonDTO.self, forKey: .pauseReason)) ?? .unspecified
        pauseDetail = (try? c.decodeIfPresent(String.self, forKey: .pauseDetail)) ?? ""
        goalUnverifiedReason = (try? c.decodeIfPresent(String.self, forKey: .goalUnverifiedReason)) ?? ""
    }

    static func statusFromNumber(_ n: Int) -> RunStatusDTO {
        switch n {
        case 1: return .queued
        case 2: return .buildingImage
        case 3: return .startingPod
        case 4: return .materializing
        case 5: return .running
        case 6: return .waitingApproval
        case 7: return .finalizing
        case 8: return .completed
        case 9: return .failed
        case 10: return .cancelled
        case 11: return .failedWorkerLost
        case 12: return .paused
        default: return .unspecified
        }
    }
}

/// Keep images with their text on session switches and failed submissions.
struct ComposerDraft {
    var text = ""
    var attachments: [ComposerAttachment] = []

    var isEmpty: Bool { text.isEmpty && attachments.isEmpty }

    func restoring(_ earlier: ComposerDraft) -> ComposerDraft {
        let merged = [earlier.text, text].filter { !$0.isEmpty }.joined(separator: "\n")
        let ids = Set(earlier.attachments.map(\.id))
        return ComposerDraft(text: merged, attachments: earlier.attachments + attachments.filter { !ids.contains($0.id) })
    }
}
