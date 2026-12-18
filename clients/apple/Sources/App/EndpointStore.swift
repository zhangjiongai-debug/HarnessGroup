import AppKit
import Foundation
import SwiftUI

struct EndpointConfig: Codable, Identifiable, Equatable {
    static let localID = "local-machine"

    var id: String
    var name: String
    var isLocal: Bool
    var baseURL: String

    static let builtInLocal = EndpointConfig(
        id: localID,
        name: "本机工作层 (macOS 直连)",
        isLocal: true,
        baseURL: "unix://~/.harness/run/local.sock"
    )
}

struct StreamingToolDraft: Equatable, Identifiable {
    var id: String
    var name: String
    var args: String
}

struct LiveStreamingDraft: Equatable {
    var messageID: String = ""
    var thinking: String = ""
    var text: String = ""
    var activeTools: [StreamingToolDraft] = []
}

@MainActor
final class EndpointStore: ObservableObject {
    @Published var endpoints: [EndpointConfig] = [.builtInLocal]
    @Published var selectedEndpointID: String = EndpointConfig.localID

    @Published var isConnecting: Bool = false
    @Published var connectionError: String?
    @Published var systemInfo: SystemInfoDTO?

    @Published var projects: [ProjectDTO] = []
    @Published var selectedProjectID: String = "default"

    @Published var sessions: [SessionSummaryDTO] = []
    @Published var selectedSessionID: String = ""
    @Published var activeSessionDetail: SessionDetailDTO?

    @Published var modelProfiles: [ModelProfileDTO] = []
    @Published var selectedModelProfileID: String = ""

    @Published var memories: [MemoryItemDTO] = []
    @Published var skills: [SkillBundleDTO] = []
    @Published var mcpServers: [McpServerSpecDTO] = []
    @Published var workers: [WorkerNodeInfoDTO] = []

    // Composer & execution state
    @Published var composerText: String = ""
    @Published var permissionMode: PermissionModeDTO = .ask
    @Published var sandboxEnabled: Bool = true
    @Published var sandboxAllowNetwork: Bool = false
    @Published var targetWorkerID: String = "" // "" = auto pool scheduling

    @Published var activeRunID: String = ""
    @Published var runStatus: RunStatusDTO = .unspecified
    @Published var runStatusDetail: String = ""
    @Published var liveDraft: LiveStreamingDraft?
    @Published var pendingInterrupts: [InterruptRequestDTO] = []

    // UI state
    @Published var showInspector: Bool = true
    @Published var showSettingsSheet: Bool = false
    @Published var showAddEndpointSheet: Bool = false
    @Published var showProjectEditorSheet: Bool = false

    private var activeClient: HarnessConnectClient?
    private var streamTask: Task<Void, Never>?
    private var lastSeenSeqByRun: [String: UInt64] = [:]

    var currentEndpoint: EndpointConfig {
        endpoints.first(where: { $0.id == selectedEndpointID }) ?? .builtInLocal
    }

    var currentProject: ProjectDTO? {
        projects.first(where: { $0.id == selectedProjectID }) ?? projects.first
    }

    var isConnected: Bool {
        activeClient != nil
    }

    var isRunningTurn: Bool {
        !activeRunID.isEmpty && !runStatus.isTerminal
    }

    init() {
        loadSavedEndpoints()
    }

    func bootstrap() {
        Task {
            await connectToSelectedEndpoint()
        }
    }

    // MARK: - Persistence of Remote Control Plane URLs

    private var endpointsConfigURL: URL {
        let appSup = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? FileManager.default.homeDirectoryForCurrentUser
        let dir = appSup.appendingPathComponent("HarnessGroup", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir.appendingPathComponent("endpoints.json")
    }

    private func loadSavedEndpoints() {
        guard let data = try? Data(contentsOf: endpointsConfigURL),
              let saved = try? JSONDecoder().decode([EndpointConfig].self, from: data) else {
            endpoints = [.builtInLocal]
            return
        }
        let remotes = saved.filter { !$0.isLocal && $0.id != EndpointConfig.localID }
        endpoints = [.builtInLocal] + remotes
    }

    private func saveEndpoints() {
        let remotes = endpoints.filter { !$0.isLocal }
        if let data = try? JSONEncoder().encode(remotes) {
            try? data.write(to: endpointsConfigURL, options: .atomic)
        }
    }

    func addRemoteControlPlane(name: String, url: String) {
        let cleanURL = url.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cleanURL.isEmpty else { return }
        let display = name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? cleanURL : name
        let ep = EndpointConfig(id: UUID().uuidString, name: display, isLocal: false, baseURL: cleanURL)
        endpoints.append(ep)
        saveEndpoints()
        selectEndpoint(ep.id)
    }

    func removeRemoteEndpoint(_ id: String) {
        guard id != EndpointConfig.localID else { return }
        endpoints.removeAll { $0.id == id }
        saveEndpoints()
        if selectedEndpointID == id {
            selectEndpoint(EndpointConfig.localID)
        }
    }

    func selectEndpoint(_ id: String) {
        guard selectedEndpointID != id || activeClient == nil else { return }
        streamTask?.cancel()
        selectedEndpointID = id
        activeRunID = ""
        liveDraft = nil
        pendingInterrupts = []
        activeSessionDetail = nil
        sessions = []
        workers = []
        Task {
            await connectToSelectedEndpoint()
        }
    }

    // MARK: - Endpoint Connection & Refresh

    func connectToSelectedEndpoint() async {
        isConnecting = true
        connectionError = nil
        systemInfo = nil

        do {
            let ep = currentEndpoint
            let client: HarnessConnectClient
            if ep.isLocal {
                client = try await LocalDaemonSupervisor.shared.ensureRunningAndConnect()
            } else {
                client = HarnessConnectClient(baseURL: ep.baseURL)
            }
            let info = try await client.getSystemInfo()
            self.activeClient = client
            self.systemInfo = info
            await reloadCatalogData()
        } catch {
            self.activeClient = nil
            self.connectionError = error.localizedDescription
        }
        isConnecting = false
    }

    func reloadCatalogData() async {
        guard let client = activeClient else { return }
        do {
            async let projsTask = client.listProjects()
            async let profsTask = client.listModelProfiles()
            async let mcpsTask = client.listMcpServers()

            let (projs, profs, mcps) = try await (projsTask, profsTask, mcpsTask)
            self.projects = projs
            if !projs.contains(where: { $0.id == selectedProjectID }) {
                selectedProjectID = projs.first?.id ?? "default"
            }

            self.modelProfiles = profs
            if !profs.contains(where: { $0.id == selectedModelProfileID }) {
                selectedModelProfileID = profs.first(where: \.isDefault)?.id ?? profs.first?.id ?? ""
            }
            self.mcpServers = mcps

            if !currentEndpoint.isLocal {
                self.workers = (try? await client.listWorkers()) ?? []
                if let sys = try? await client.getSystemInfo() {
                    self.systemInfo = sys
                }
            } else {
                self.workers = []
            }

            await reloadProjectScopedData()
        } catch {
            self.connectionError = error.localizedDescription
        }
    }

    func reloadProjectScopedData() async {
        guard let client = activeClient else { return }
        let pid = selectedProjectID
        do {
            async let sessTask = client.listSessions(projectID: pid)
            async let memsTask = client.listMemories(projectID: pid)
            async let sksTask = client.listSkills(projectID: pid)
            let (sessList, memList, skList) = try await (sessTask, memsTask, sksTask)
            self.sessions = sessList
            self.memories = memList
            self.skills = skList

            if sessList.isEmpty {
                let created = try await client.createSession(projectID: pid, title: "新会话")
                self.sessions = try await client.listSessions(projectID: pid)
                if let newID = created.summary?.id {
                    await selectSession(newID)
                }
            } else if !sessList.contains(where: { $0.id == selectedSessionID }) {
                if let firstID = sessList.first?.id {
                    await selectSession(firstID)
                }
            } else {
                await selectSession(selectedSessionID)
            }
        } catch {
            self.connectionError = error.localizedDescription
        }
    }

    func selectProject(_ projectID: String) {
        selectedProjectID = projectID
        Task { await reloadProjectScopedData() }
    }

    func createNewSession() {
        guard let client = activeClient else { return }
        Task {
            do {
                let created = try await client.createSession(projectID: selectedProjectID, title: "新会话")
                self.sessions = try await client.listSessions(projectID: selectedProjectID)
                if let id = created.summary?.id {
                    await selectSession(id)
                }
            } catch {
                self.connectionError = error.localizedDescription
            }
        }
    }

    func deleteSession(_ id: String) {
        guard let client = activeClient else { return }
        Task {
            try? await client.deleteSession(sessionID: id)
            await reloadProjectScopedData()
        }
    }

    func selectSession(_ sessionID: String) async {
        guard let client = activeClient, !sessionID.isEmpty else { return }
        selectedSessionID = sessionID
        do {
            let detail = try await client.getSession(sessionID: sessionID)
            self.activeSessionDetail = detail
            self.pendingInterrupts = detail.pendingInterrupts
            if let activeRun = detail.summary?.activeRunId, !activeRun.isEmpty {
                self.activeRunID = activeRun
                self.runStatus = detail.summary?.lastRunStatus ?? .running
                startStreamingRun(runID: activeRun)
            } else {
                self.activeRunID = ""
                self.runStatus = detail.summary?.lastRunStatus ?? .unspecified
                self.liveDraft = nil
            }
        } catch {
            self.connectionError = error.localizedDescription
        }
    }

    // MARK: - Turn Execution & after_seq Real-Time Event Streaming

    func sendTurn() {
        let prompt = composerText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !prompt.isEmpty, let client = activeClient, !isRunningTurn else { return }
        composerText = ""
        connectionError = nil

        let userMsg = ChatMessageDTO(role: "user", blocks: [.textBlock(prompt)])
        if activeSessionDetail != nil {
            activeSessionDetail?.messages.append(userMsg)
        }

        var target: ComputeTargetDTO?
        if !currentEndpoint.isLocal {
            if !targetWorkerID.isEmpty {
                target = ComputeTargetDTO(workerId: targetWorkerID)
            }
        }

        let policy = ExecutionPolicyDTO(
            permissionMode: permissionMode,
            sandbox: SandboxPolicyDTO(
                enabled: sandboxEnabled,
                allowNetwork: sandboxAllowNetwork
            ),
            maxRounds: 40,
            checkpointsEnabled: true
        )

        let req = SubmitTurnRequestDTO(
            projectId: selectedProjectID,
            sessionId: selectedSessionID,
            userInput: userMsg,
            target: target,
            workspaceOverride: nil,
            mainModelProfileId: selectedModelProfileID.isEmpty ? nil : selectedModelProfileID,
            policyOverride: policy
        )

        Task {
            do {
                let res = try await client.submitTurn(req)
                if selectedSessionID.isEmpty || selectedSessionID != res.sessionId {
                    selectedSessionID = res.sessionId
                }
                self.activeRunID = res.runId
                self.runStatus = res.status ?? .queued
                self.runStatusDetail = "任务已提交…"
                self.lastSeenSeqByRun[res.runId] = 0
                startStreamingRun(runID: res.runId)
            } catch {
                self.connectionError = error.localizedDescription
            }
        }
    }

    private func startStreamingRun(runID: String) {
        guard let client = activeClient else { return }
        streamTask?.cancel()
        let resumeSeq = lastSeenSeqByRun[runID] ?? 0

        streamTask = Task {
            do {
                for try await ev in client.subscribeRunEvents(runID: runID, afterSeq: resumeSeq) {
                    if Task.isCancelled { break }
                    applyRunEvent(ev)
                }
                // Refresh authoritative persisted session state when stream finishes.
                if !selectedSessionID.isEmpty {
                    if let refreshed = try? await client.getSession(sessionID: selectedSessionID) {
                        self.activeSessionDetail = refreshed
                        self.pendingInterrupts = refreshed.pendingInterrupts
                    }
                    self.sessions = (try? await client.listSessions(projectID: selectedProjectID)) ?? self.sessions
                    self.memories = (try? await client.listMemories(projectID: selectedProjectID)) ?? self.memories
                }
                self.liveDraft = nil
                if !runStatus.isTerminal {
                    self.runStatus = .completed
                }
                self.activeRunID = ""
            } catch {
                if !Task.isCancelled {
                    self.connectionError = error.localizedDescription
                    self.activeRunID = ""
                    self.liveDraft = nil
                }
            }
        }
    }

    private func applyRunEvent(_ ev: RunEventDTO) {
        if ev.seq > (lastSeenSeqByRun[ev.runId] ?? 0) {
            lastSeenSeqByRun[ev.runId] = ev.seq
        }

        if let sc = ev.statusChanged {
            runStatus = sc.status
            runStatusDetail = sc.detail ?? sc.status.badgeText
            if sc.status.isTerminal {
                liveDraft = nil
            }
        }

        if let delta = ev.streamDelta {
            var draft = liveDraft ?? LiveStreamingDraft(messageID: delta.messageId)
            if draft.messageID != delta.messageId {
                draft = LiveStreamingDraft(messageID: delta.messageId)
            }
            if let t = delta.text {
                draft.text += t
            }
            if let th = delta.thinking {
                draft.thinking += th
            }
            if let ts = delta.toolStart {
                draft.activeTools.append(StreamingToolDraft(id: ts.toolUseId, name: ts.toolName, args: ""))
            }
            if let ti = delta.toolInput {
                if let idx = draft.activeTools.firstIndex(where: { $0.id == ti.toolUseId }) {
                    draft.activeTools[idx].args += ti.partialJson
                }
            }
            liveDraft = draft
        }

        if let appended = ev.messageAppended {
            if liveDraft?.messageID == appended.id {
                liveDraft = nil
            }
            if activeSessionDetail != nil {
                if let idx = activeSessionDetail?.messages.firstIndex(where: { $0.id == appended.id }) {
                    activeSessionDetail?.messages[idx] = appended
                } else {
                    activeSessionDetail?.messages.append(appended)
                }
            }
        }

        if let tu = ev.todosUpdated {
            activeSessionDetail?.todos = tu.todos ?? []
        }

        if let diff = ev.fileChanged {
            activeSessionDetail?.fileChanges.append(diff)
        }

        if let usage = ev.usageRecorded {
            activeSessionDetail?.usageRecords.append(usage)
        }

        if let raised = ev.interruptRaised {
            if !pendingInterrupts.contains(where: { $0.interruptId == raised.interruptId }) {
                pendingInterrupts.append(raised)
            }
            runStatus = .waitingApproval
        }

        if let resolved = ev.interruptResolved {
            pendingInterrupts.removeAll { $0.interruptId == resolved.interruptId }
        }

        if let failed = ev.runFailed {
            runStatus = .failed
            runStatusDetail = failed.message ?? "执行失败"
            connectionError = failed.message
            liveDraft = nil
        }

        if ev.runCompleted != nil {
            runStatus = .completed
            runStatusDetail = "已完成"
            liveDraft = nil
        }
    }

    func resolveInterrupt(
        _ req: InterruptRequestDTO,
        decision: InterruptDecisionDTO,
        prefix: String? = nil
    ) {
        guard let client = activeClient else { return }
        let res = InterruptResolutionDTO(
            interruptId: req.interruptId,
            runId: req.runId,
            decision: decision,
            allowedPrefix: prefix,
            feedback: nil
        )
        pendingInterrupts.removeAll { $0.interruptId == req.interruptId }
        Task {
            do {
                try await client.resolveInterrupt(res)
            } catch {
                self.connectionError = error.localizedDescription
            }
        }
    }

    func stopActiveRun() {
        guard let client = activeClient, !activeRunID.isEmpty else { return }
        let rid = activeRunID
        Task {
            try? await client.cancelRun(runID: rid)
        }
    }

    // MARK: - Catalog Mutations

    func saveModelProfile(_ profile: ModelProfileDTO, apiKey: String?) async throws {
        guard let client = activeClient else { return }
        let trimmedKey = apiKey?.trimmingCharacters(in: .whitespacesAndNewlines)
        _ = try await client.upsertModelProfile(
            profile,
            apiKey: (trimmedKey?.isEmpty == false) ? trimmedKey : nil
        )
        await reloadCatalogData()
    }

    func saveProject(_ project: ProjectDTO, gitSecret: String?) async throws {
        guard let client = activeClient else { return }
        let trimmedSec = gitSecret?.trimmingCharacters(in: .whitespacesAndNewlines)
        let saved = try await client.upsertProject(
            project,
            gitSecret: (trimmedSec?.isEmpty == false) ? trimmedSec : nil
        )
        selectedProjectID = saved.id
        await reloadCatalogData()
    }

    func addMemory(slug: String, name: String, type: String, body: String) {
        guard let client = activeClient else { return }
        Task {
            _ = try? await client.upsertMemory(
                projectID: selectedProjectID,
                memory: MemoryItemDTO(slug: slug, name: name, memoryType: type, body: body)
            )
            self.memories = (try? await client.listMemories(projectID: selectedProjectID)) ?? self.memories
        }
    }

    func deleteMemory(slug: String) {
        guard let client = activeClient else { return }
        Task {
            try? await client.deleteMemory(projectID: selectedProjectID, slug: slug)
            self.memories = (try? await client.listMemories(projectID: selectedProjectID)) ?? self.memories
        }
    }

    func addSkill(name: String, description: String, skillMd: String) {
        guard let client = activeClient else { return }
        Task {
            _ = try? await client.upsertSkill(
                projectID: selectedProjectID,
                skill: SkillBundleDTO(scope: "project", name: name, description: description, skillMd: skillMd)
            )
            self.skills = (try? await client.listSkills(projectID: selectedProjectID)) ?? self.skills
        }
    }

    func chooseLocalDirectoryForCurrentProject() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.canCreateDirectories = true
        panel.prompt = "选择作为工作区"
        if panel.runModal() == .OK, let url = panel.url {
            var proj = currentProject ?? ProjectDTO(id: "default", name: url.lastPathComponent)
            proj.localDirPath = url.path
            Task {
                try? await saveProject(proj, gitSecret: nil)
            }
        }
    }
}
