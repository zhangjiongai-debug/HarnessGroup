import Foundation

/// Sidebar list rules shared with the UI (kept in ClientKit so they can be unit-tested).
enum SidebarCatalog {
    static let defaultProjectID = "default"

    /// The built-in default project is hidden from the「项目」list, like HarnessStudio hides its
    /// `default` workspace. Its sessions still appear under「最近会话」.
    static func isDefaultProject(id: String, name: String = "") -> Bool {
        let trimmedID = id.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if trimmedID == defaultProjectID { return true }
        let trimmedName = name.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return trimmedID.isEmpty && trimmedName == defaultProjectID
    }

    /// Use the restored session, not the fallback project selected while connecting.
    /// Ignore title and activity changes so refreshes don't reopen a manually closed folder.
    struct SessionLocation: Equatable {
        let sessionID: String
        let scopedProjectID: String

        init?(endpointID: String, sessionID: String, sessions: [SessionSummaryDTO]) {
            guard !sessionID.isEmpty, let session = sessions.first(where: { $0.id == sessionID }),
                  !session.projectId.isEmpty, !SidebarCatalog.isDefaultProject(id: session.projectId) else { return nil }
            self.sessionID = sessionID
            scopedProjectID = "\(endpointID)/\(session.projectId)"
        }
    }

    /// Projects shown in the sidebar「项目」section and in the composer project picker.
    static func visibleProjects(_ projects: [ProjectDTO]) -> [ProjectDTO] {
        projects.filter { !isDefaultProject(id: $0.id, name: $0.name) }
    }

    /// 「最近会话」: sessions that already have messages, newest first (HarnessStudio sorts by recency).
    static func recentSessions(_ sessions: [SessionSummaryDTO], query: String = "") -> [SessionSummaryDTO] {
        let q = query.trimmingCharacters(in: .whitespacesAndNewlines)
        return sessions
            .filter { $0.messageCount > 0 }
            .filter { q.isEmpty || $0.title.localizedCaseInsensitiveContains(q) }
            .enumerated()
            .sorted { lhs, rhs in
                if lhs.element.updatedAtUnixMs != rhs.element.updatedAtUnixMs {
                    return lhs.element.updatedAtUnixMs > rhs.element.updatedAtUnixMs
                }
                return lhs.offset < rhs.offset
            }
            .map(\.element)
    }

    /// HarnessStudio token format: one decimal in thousands, e.g. `12.3k`.
    static func tokenText(_ count: Int64) -> String {
        String(format: "%.1fk", (Double(max(0, count)) / 100).rounded() / 10)
    }
}
