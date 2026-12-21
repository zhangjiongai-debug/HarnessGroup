import Foundation

struct ProjectBoard: Decodable {
    struct Item: Decodable, Identifiable {
        let id, subject, description, owner, status, worktree: String
        let blockedBy: [String]?
        let level: Int
    }
    struct Member: Decodable, Identifiable {
        let name, role, task, session, run, worktree, error, plan: String
        let requirePlan, stopped: Bool
        var id: String { name }
    }
    struct Message: Decodable {
        let from, to, content: String
        let at: Int64
    }
    struct Plan: Decodable, Identifiable {
        let id, name, task, body, status, feedback: String
        let version: Int
    }
    var tasks: [Item]?
    var team: [Member]?
    var messages: [Message]?
    var plans: [Plan]?
}

struct BoardInput: Encodable {
    var subject, worktree, task_id: String?
    var addBlockedBy: [String]?
    var name, role, model, prompt: String?
    var require_plan: Bool?
    var teammate, task, to, content, request_id: String?
    var approve: Bool?
    var feedback: String?
}

extension HarnessConnectClient {
    func projectBoard(_ project: String, _ operation: String, _ input: BoardInput) async throws -> ProjectBoard {
        struct Request: Encodable {
            let project, operation: String
            let input: BoardInput
        }
        return try await callUnary(procedure: "/api/v1/collaboration",
                                   request: Request(project: project, operation: operation, input: input))
    }
}
