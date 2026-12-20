import Foundation

/// Launched by scripts/e2e_recovery.py against an isolated control plane and worker.
@main
struct RunRecoveryE2E {
    static func main() async throws {
        let args = CommandLine.arguments
        let client = HarnessConnectClient(baseURL: args[1])
        let info = try await client.getSystemInfo()
        precondition(RunStreamSupport.supportsContinueRun(apiVersion: info.apiVersion))
        let run = try await client.getRun(runID: args[2])
        let detail = try await client.getSession(sessionID: run.sessionId)
        precondition(detail.summary?.lastRunStatus == run.status)
        var terminal: [RunEventDTO] = []
        for try await event in client.subscribeRunEvents(runID: run.runId) {
            if RunStreamSupport.isTerminalEvent(event) { terminal.append(event) }
        }
        precondition(terminal.count == 1)
        if args[3] == "extend" {
            let items = try await client.listArtifacts(sessionID: run.sessionId)
            precondition(items.count == 1)
            let extended = try await client.extendArtifact(items[0])
            let retried = try await client.extendArtifact(items[0])
            let refreshed = try await client.listArtifacts(sessionID: run.sessionId)
            precondition(extended.expiresAtUnixMs == items[0].expiresAtUnixMs + 604800000)
            precondition(retried.expiresAtUnixMs == extended.expiresAtUnixMs)
            precondition(refreshed.count == 1 && refreshed[0].expiresAtUnixMs == extended.expiresAtUnixMs)
            return
        }
        if args[3] == "mcp" {
            let projects = try await client.listProjects()
            let project = projects.first { $0.id == "one" }
            precondition(project?.defaultPolicy?.customSystemPrompt == "R11_POLICY_MARKER")
            precondition(project?.mcpSelection == ["alpha", "broken"])
            var edit = ProjectDTO(id: "one", name: "renamed")
            edit.mcpSelection = []
            let saved = try await client.upsertProject(edit, updateFields: ["name", "default_mcp_ids", "use_default_mcp_ids"])
            precondition(saved.mcpSelection == [] && saved.defaultPolicy == project?.defaultPolicy)
            edit.mcpSelection = nil
            let inherited = try await client.upsertProject(edit, updateFields: ["default_mcp_ids", "use_default_mcp_ids"])
            precondition(inherited.mcpSelection == nil)
            edit.mcpSelection = project?.mcpSelection
            let restored = try await client.upsertProject(edit, updateFields: ["default_mcp_ids", "use_default_mcp_ids"])
            precondition(restored.mcpSelection == project?.mcpSelection)
            let servers = detail.mcpDiscovery?.servers ?? []
            precondition(servers.count == 2 && servers.first?.tools?.count == 2 && servers.last?.error != nil)
            return
        }
        if args[3] == "goal" {
            precondition(run.goalUnverifiedReason.contains("401"))
            precondition(detail.summary?.lastGoalUnverifiedReason == run.goalUnverifiedReason)
            precondition(terminal[0].runCompleted?.goalUnverifiedReason == run.goalUnverifiedReason)
            return
        }
        precondition(run.status == .paused && run.pauseReason == .turnLimit)
        precondition(terminal[0].runPaused?.reason == run.pauseReason)
        precondition(detail.summary?.lastPauseReason == run.pauseReason)
        let response = try await client.submitTurn(SubmitTurnRequestDTO(
            projectId: "default", sessionId: run.sessionId, userInput: nil, continueRun: true
        ))
        precondition(response.sessionId == run.sessionId)
        var completed = false
        for try await event in client.subscribeRunEvents(runID: response.runId) {
            if RunStreamSupport.isTerminalEvent(event) {
                precondition(!completed && event.runCompleted != nil)
                completed = true
            }
        }
        let resumed = try await client.getSession(sessionID: run.sessionId)
        precondition(completed && resumed.summary?.lastRunStatus == .completed)
        precondition(resumed.summary?.lastPauseReason == PauseReasonDTO.unspecified)
        precondition(resumed.fileChanges.count == 1)
        print(response.runId)
    }
}
