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
    struct Rule: Decodable, Identifiable {
        let id, cron, prompt, timezone, mode, session, worker, selector, template, model: String
        let enabled, recurring, durable: Bool
        var target: String { [worker, selector, template].first { !$0.isEmpty } ?? "自动派发" }
    }
    struct ScheduledRun: Decodable, Identifiable {
        let id, rule, prompt, mode, session, status, summary, error: String
        let manual, done: Bool
        let at, input, output: Int64
    }
    struct Workflow: Decodable, Identifiable {
        let name, description, definition: String
        let params: [String: String]
        var id: String { name }
    }
    struct WorkflowRun: Decodable, Identifiable {
        struct Step: Decodable {
            let phase, label, status, result, error, prompt, key: String
            let input, output: Int64
        }
        let id, name, model, status, error: String
        let result: String?
        let calls, cached: Int
        let at, input, output: Int64
        let steps: [Step]?
    }
    var workflows: [Workflow]?
    var history: [WorkflowRun]?
    var detail: WorkflowRun?
    var arguments, runId: String?
    var rules: [Rule]?
    var runs: [ScheduledRun]?
    var tasks: [Item]?
    var team: [Member]?
    var messages: [Message]?
    var plans: [Plan]?
}

struct BoardInput: Encodable {
    var definition, args, resume_from_run_id: String?
    var subject, worktree, task_id: String?
    var addBlockedBy: [String]?
    var name, role, model, prompt: String?
    var require_plan: Bool?
    var teammate, task, to, content, request_id: String?
    var approve: Bool?
    var feedback: String?
    var id, cron, timezone, mode, session, worker: String?
    var recurring, durable, enabled: Bool?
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
