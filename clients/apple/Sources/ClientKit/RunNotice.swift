import Foundation

struct RunNotice: Hashable, Codable, Sendable {
    let endpoint: String
    let session: String
    let run: String

    init(endpoint: String, session: String, run: String) {
        self.endpoint = endpoint
        self.session = session
        self.run = run
    }

    var payload: [String: String] { ["endpoint": endpoint, "session": session, "run": run] }

    init?(payload: [AnyHashable: Any]) {
        guard let endpoint = payload["endpoint"] as? String, !endpoint.isEmpty,
              let session = payload["session"] as? String, !session.isEmpty,
              let run = payload["run"] as? String, !run.isEmpty else { return nil }
        self.init(endpoint: endpoint, session: session, run: run)
    }

    func target(in sessions: [SessionSummaryDTO], endpointID: String) -> SessionSummaryDTO? {
        guard endpointID == endpoint else { return nil }
        return sessions.first { $0.id == session }
    }
}

struct RunNoticeHistory {
    private(set) var recent: [RunNotice] = []

    // Consume foreground and disabled terminal events too. A replay after the
    // app loses focus or the user enables notifications must remain silent.
    mutating func consume(_ notice: RunNotice, status: RunStatusDTO, enabled: Bool, active: Bool) -> String? {
        guard status.isTerminal, !recent.contains(notice) else { return nil }
        recent.append(notice)
        if recent.count > 512 { recent.removeFirst(recent.count - 512) }
        guard enabled, !active else { return nil }
        switch status {
        case .completed: return "任务已完成"
        case .failed, .failedWorkerLost: return "任务执行失败"
        default: return nil
        }
    }
}
