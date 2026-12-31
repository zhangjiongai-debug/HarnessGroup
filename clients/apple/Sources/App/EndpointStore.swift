import AppKit
import Foundation
import SwiftUI
import UniformTypeIdentifiers

struct EndpointConfig: Codable, Identifiable, Equatable {
    static let defaultID = "default-control-plane"

    var id: String
    var name: String
    var baseURL: String

    static let defaultControlPlane = EndpointConfig(
        id: defaultID,
        name: "默认控制层 (127.0.0.1:8080)",
        baseURL: "http://127.0.0.1:8080"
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

struct EndpointConnectionState {
    var client: HarnessConnectClient?
    var isConnecting: Bool = false
    var connectionError: String?
    var systemInfo: SystemInfoDTO?
    var projects: [ProjectDTO] = []
    var sessions: [SessionSummaryDTO] = []
    var workers: [WorkerNodeInfoDTO] = []
    var modelProfiles: [ModelProfileDTO] = []
    var mcpServers: [McpServerSpecDTO] = []
    var quicDirectEnabled: Bool = true

    var isConnected: Bool { client != nil }
}

struct ScopedProject: Identifiable {
    let endpointID: String
    let endpointName: String
    let project: ProjectDTO

    var id: String { "\(endpointID)/\(project.id)" }
}

struct ScopedSession: Identifiable {
    let endpointID: String
    let endpointName: String
    let session: SessionSummaryDTO

    var id: String { "\(endpointID)/\(session.id)" }
}

@MainActor
final class EndpointStore: ObservableObject {
    @Published var endpoints: [EndpointConfig] = [.defaultControlPlane]
    @Published var selectedEndpointID: String = EndpointConfig.defaultID
    @Published var endpointStates: [String: EndpointConnectionState] = [:]

    @Published var isConnecting: Bool = false
    @Published var connectionError: String? {
        didSet {
            if let msg = connectionError, !msg.isEmpty, msg != oldValue {
                ClientDiag.log("ui_error_shown", fields: [
                    "message": ClientDiag.sanitize(msg, maxLength: 600),
                    "endpoint_id": selectedEndpointID,
                    "session_id": selectedSessionID,
                    "run_id": activeRunID,
                    "run_status": runStatus.rawValue,
                ])
            }
        }
    }
    @Published var systemInfo: SystemInfoDTO?

    @Published var projects: [ProjectDTO] = []
    @Published var selectedProjectID: String = "default"

    @Published var sessions: [SessionSummaryDTO] = []
    @Published var selectedSessionID: String = ""
    @Published var activeSessionDetail: SessionDetailDTO?

    @Published var modelProfiles: [ModelProfileDTO] = []
    @Published private(set) var selectedModelProfileID: String = "" {
        didSet {
            if oldValue != selectedModelProfileID { sessionPriority = false }
        }
    }
    @Published private var sessionPriority = false
    @Published private var sessionEffort: ReasoningLevel?
    @Published private var sessionPermission: PermissionModeDTO?
    private var lastPreferenceTime: Int64 = 0
    private var preferenceWrites: [DraftKey: Task<Void, Never>] = [:]
    @Published var evaluatorModelProfileID: String = ""

    @Published var memories: [MemoryItemDTO] = []
    @Published var memoryConsolidationState = MemoryConsolidationStateDTO()
    @Published var memoryActionBusy = false
    @Published var memoryActionNotice: String?
    @Published var exportingDiagnostics = false
    @Published var diagnosticsExportNotice: String?
    @Published var skills: [SkillBundleDTO] = []
    /// Per-session explicit skill ID selection override for the next turn (F10).
    /// `nil` inherits project defaults / all available skills; empty set disables all control-plane skills for this turn.
    @Published var turnSkillOverrides: [String: Set<String>] = [:]
    @Published var mcpServers: [McpServerSpecDTO] = []
    @Published var workers: [WorkerNodeInfoDTO] = []

    // Composer & execution state
    @Published var composerText: String = ""
    /// Images attached to the next turn (添加图片…, paste, drag & drop).
    @Published var composerAttachments: [ComposerAttachment] = []
    /// Plan mode (read-only planning) of the selected session.
    @Published private(set) var planMode = false
    /// Server-tracked pending plan approval flag (S11).
    @Published private(set) var planPendingApproval = false
    /// Goal condition of the selected session, persisted on the Control Plane (S11).
    @Published private(set) var goalCondition: String?
    /// Server-tracked goal evaluation status (S11).
    @Published private(set) var goalStatus: GoalStatusDTO = .unspecified
    /// Short status line shown above the composer (plan/goal/compaction notices).
    @Published var composerNotice: String?
    /// When the running compaction started, nil when no compaction is running.
    @Published private(set) var compactStartedAt: Date?
    @Published private(set) var compactResult: String?
    @Published private(set) var turnTimeline = TurnTimeline()
    private var compactRunID = ""
    private var planModes: [String: Bool] =
        (UserDefaults.standard.dictionary(forKey: "composer.planModes") as? [String: Bool]) ?? [:]
    private var goals: [String: String] =
        (UserDefaults.standard.dictionary(forKey: "composer.goals") as? [String: String]) ?? [:]
    @Published private var auxiliaryIDs = UserDefaults.standard.dictionary(forKey: "settings.auxiliaryIDs") as? [String: String] ?? [:]
    @Published private var pausedGoals = UserDefaults.standard.dictionary(forKey: "composer.pausedGoals") as? [String: Bool] ?? [:]
    @Published private var compressionIDs = UserDefaults.standard.dictionary(forKey: "settings.compressionIDs") as? [String: String] ?? [:]
    var compressionID: String {
        get { compressionIDs[selectedEndpointID] ?? "" }
        set {
            compressionIDs[selectedEndpointID] = newValue
            UserDefaults.standard.set(compressionIDs, forKey: "settings.compressionIDs")
        }
    }
    var auxiliaryID: String {
        get { auxiliaryIDs[selectedEndpointID] ?? "" }
        set {
            auxiliaryIDs[selectedEndpointID] = newValue
            UserDefaults.standard.set(auxiliaryIDs, forKey: "settings.auxiliaryIDs")
        }
    }
    var goalBlockLimit: Int {
        get { Int(permissionOverrides.goalBlockLimit ?? currentProject?.defaultPolicy?.goalBlockLimit ?? 8) }
        set { permissionOverrides.goalBlockLimit = Int32(newValue) }
    }
    var goalPaused: Bool {
        get {
            if supportsSessionState, let summary = activeSessionDetail?.summary {
                return summary.goalPaused || summary.goalStatus == .paused
            }
            return pausedGoals[sessionStateKey] ?? currentProject?.defaultPolicy?.goalPaused ?? false
        }
        set {
            pausedGoals[sessionStateKey] = newValue
            UserDefaults.standard.set(pausedGoals, forKey: "composer.pausedGoals")
            if supportsSessionState, let client = activeClient, !selectedSessionID.isEmpty, !isChatOnly {
                let sid = selectedSessionID
                activeSessionDetail?.summary?.goalPaused = newValue
                if newValue {
                    if goalStatus != .met { goalStatus = .paused }
                } else if goalStatus == .paused || goalStatus == .unverified {
                    goalStatus = .active
                }
                Task {
                    if let updated = try? await client.updateSession(
                        UpdateSessionRequestDTO(sessionId: sid, goalPaused: newValue)
                    ), client === activeClient {
                        applyUpdatedSessionSummary(updated)
                    }
                }
            }
        }
    }

    private var evaluatorModels: [String: String] =
        (UserDefaults.standard.dictionary(forKey: "settings.evaluatorModelProfileIDs") as? [String: String]) ?? [:]

    private func persistComposerModes() {
        UserDefaults.standard.set(planModes, forKey: "composer.planModes")
        UserDefaults.standard.set(goals, forKey: "composer.goals")
    }

    func setEvaluatorModelProfileID(_ id: String) {
        evaluatorModelProfileID = id
        evaluatorModels[selectedEndpointID] = id.isEmpty ? nil : id
        UserDefaults.standard.set(evaluatorModels, forKey: "settings.evaluatorModelProfileIDs")
    }
    private var projectKey: String { "\(selectedEndpointID)/\(selectedProjectID)" }
    @Published private var permissions: [String: ExecutionPolicyDTO] = {
        guard let data = UserDefaults.standard.data(forKey: "permissions.projectOverrides") else { return [:] }
        return (try? JSONDecoder().decode([String: ExecutionPolicyDTO].self, from: data)) ?? [:]
    }()
    private func persistPermissions() {
        UserDefaults.standard.set(try? JSONEncoder().encode(permissions), forKey: "permissions.projectOverrides")
    }
    private var permissionOverrides: ExecutionPolicyDTO {
        get {
            // Older clients stored approval on this Mac, shared by every user of the project.
            var overrides = permissions[projectKey] ?? ExecutionPolicyDTO()
            overrides.permissionMode = nil
            return overrides
        }
        set {
            permissions[projectKey] = newValue
            persistPermissions()
        }
    }
    var permissionMode: PermissionModeDTO {
        get { sessionPermission ?? currentProject?.defaultPolicy?.permissionMode ?? .ask }
        set {
            guard !loadingSession, activeSessionDetail?.summary?.id == selectedSessionID else { return }
            sessionPermission = newValue
            saveSessionPreferences()
        }
    }
    var sandboxEnabled: Bool {
        get {
            if let value = permissionOverrides.sandbox?.enabled { return value }
            guard let sandbox = currentProject?.defaultPolicy?.sandbox else { return true }
            return sandbox.enabled ?? false
        }
        set {
            var sandbox = permissionOverrides.sandbox ?? SandboxPolicyDTO()
            sandbox.enabled = newValue
            permissionOverrides.sandbox = sandbox
        }
    }
    var sandboxAllowNetwork: Bool {
        get {
            if let value = permissionOverrides.sandbox?.allowNetwork { return value }
            guard let sandbox = currentProject?.defaultPolicy?.sandbox else { return true }
            return sandbox.allowNetwork ?? false
        }
        set {
            var sandbox = permissionOverrides.sandbox ?? SandboxPolicyDTO()
            sandbox.allowNetwork = newValue
            permissionOverrides.sandbox = sandbox
        }
    }
    var extraWritablePaths: [String] {
        get { permissionOverrides.sandbox?.extraWritablePaths ?? currentProject?.defaultPolicy?.sandbox?.extraWritablePaths ?? [] }
        set {
            var sandbox = permissionOverrides.sandbox ?? SandboxPolicyDTO()
            sandbox.extraWritablePaths = newValue
            permissionOverrides.sandbox = sandbox
        }
    }
    var protectedWritePaths: [String] {
        get { permissionOverrides.sandbox?.protectedWritePaths ?? currentProject?.defaultPolicy?.sandbox?.protectedWritePaths ?? [] }
        set {
            var sandbox = permissionOverrides.sandbox ?? SandboxPolicyDTO()
            sandbox.protectedWritePaths = newValue
            permissionOverrides.sandbox = sandbox
        }
    }
    var allowedCommandPrefixes: [String] {
        get { permissionOverrides.allowedCommandPrefixes ?? currentProject?.defaultPolicy?.allowedCommandPrefixes ?? [] }
        set { permissionOverrides.allowedCommandPrefixes = newValue }
    }
    var deniedCommandPrefixes: [String] {
        get { permissionOverrides.deniedCommandPrefixes ?? currentProject?.defaultPolicy?.deniedCommandPrefixes ?? [] }
        set { permissionOverrides.deniedCommandPrefixes = newValue }
    }
    var checkpointsEnabled: Bool {
        get { permissionOverrides.checkpointsEnabled ?? currentProject?.defaultPolicy?.checkpointsEnabled ?? true }
        set { permissionOverrides.checkpointsEnabled = newValue }
    }
    func toolSwitch(_ key: WritableKeyPath<ToolFeaturePolicyDTO, Bool?>, default fallback: Bool = false) -> Binding<Bool> {
        Binding(get: {
            self.permissionOverrides.toolFeatures?[keyPath: key] ?? self.currentProject?.defaultPolicy?.toolFeatures?[keyPath: key] ?? fallback
        }, set: { value in
            var features = self.permissionOverrides.toolFeatures ?? ToolFeaturePolicyDTO()
            features[keyPath: key] = value
            self.permissionOverrides.toolFeatures = features
        })
    }

    private var currentToolOverrides: ToolFeaturePolicyDTO {
        permissionOverrides.toolOverrides(inheriting: currentProject?.defaultPolicy)
    }
    var browserEnabled: Bool {
        get { currentToolOverrides.browserEnabled == true }
        set {
            var tf = permissionOverrides.toolFeatures ?? ToolFeaturePolicyDTO()
            tf.browserEnabled = newValue
            permissionOverrides.toolFeatures = tf
        }
    }
    @Published var browserFloatWidth: Double = {
        if !UserDefaults.standard.bool(forKey: "browser.floatScale70V1") {
            let legacyW = UserDefaults.standard.double(forKey: "browser.floatWidth")
            let legacyH = UserDefaults.standard.double(forKey: "browser.floatHeight")
            if legacyW == 1120 || legacyW == 0 {
                UserDefaults.standard.removeObject(forKey: "browser.floatWidth")
            }
            if legacyH == 780 || legacyH == 0 {
                UserDefaults.standard.removeObject(forKey: "browser.floatHeight")
            }
            UserDefaults.standard.set(true, forKey: "browser.floatScale70V1")
        }
        let saved = UserDefaults.standard.double(forKey: "browser.floatWidth")
        return saved >= Double(BrowserPiP.minSize.width) ? saved : Double(BrowserPiP.defaultFloatSize.width)
    }() {
        didSet {
            UserDefaults.standard.set(browserFloatWidth, forKey: "browser.floatWidth")
            browserWindow.applyConfiguredSizeIfVisible()
        }
    }
    @Published var browserFloatHeight: Double = {
        let saved = UserDefaults.standard.double(forKey: "browser.floatHeight")
        return saved >= Double(BrowserPiP.minSize.height) ? saved : Double(BrowserPiP.defaultFloatSize.height)
    }() {
        didSet {
            UserDefaults.standard.set(browserFloatHeight, forKey: "browser.floatHeight")
            browserWindow.applyConfiguredSizeIfVisible()
        }
    }
    var hasLocalPermissionOverrides: Bool {
        sessionPermission != nil || permissionOverrides != ExecutionPolicyDTO()
    }
    func inheritPermissions() {
        guard !loadingSession else { return }
        sessionPermission = nil
        saveSessionPreferences()
        permissions[projectKey] = nil
        persistPermissions()
    }
    func savePermissionsToProjectDefault() async throws {
        guard let client = activeClient, var project = currentProject else {
            throw URLError(.notConnectedToInternet)
        }
        var merged = project.defaultPolicy ?? ExecutionPolicyDTO()
        merged.permissionMode = permissionMode
        var sb = merged.sandbox ?? SandboxPolicyDTO()
        sb.enabled = sandboxEnabled
        sb.allowNetwork = sandboxAllowNetwork
        sb.extraWritablePaths = extraWritablePaths
        sb.protectedWritePaths = protectedWritePaths
        merged.sandbox = sb
        merged.allowedCommandPrefixes = allowedCommandPrefixes
        merged.deniedCommandPrefixes = deniedCommandPrefixes
        var tf = merged.toolFeatures ?? ToolFeaturePolicyDTO()
        tf.browserEnabled = browserEnabled
        tf.mcpEnabled = toolSwitch(\.mcpEnabled, default: true).wrappedValue
        tf.subagentEnabled = toolSwitch(\.subagentEnabled, default: true).wrappedValue
        tf.teamToolsEnabled = toolSwitch(\.teamToolsEnabled).wrappedValue
        tf.taskGraphToolsEnabled = toolSwitch(\.taskGraphToolsEnabled).wrappedValue
        tf.scheduleToolsEnabled = toolSwitch(\.scheduleToolsEnabled).wrappedValue
        tf.workflowToolsEnabled = toolSwitch(\.workflowToolsEnabled).wrappedValue
        merged.goalBlockLimit = Int32(goalBlockLimit)
        merged.toolFeatures = tf
        project.defaultPolicy = merged
        let saved = try await client.upsertProject(
            project,
            gitSecret: nil,
            updateFields: supportsProjectPolicy ? ["default_policy"] : nil
        )
        guard client === activeClient else { throw CancellationError() }
        if let idx = projects.firstIndex(where: { $0.id == saved.id }) {
            projects[idx] = saved
        }
        inheritPermissions()
    }
    var supportsProjectPolicy: Bool {
        RunStreamSupport.supportsProjectPolicy(apiVersion: systemInfo?.apiVersion ?? "")
    }
    var supportsSessionState: Bool {
        RunStreamSupport.supportsSessionState(apiVersion: systemInfo?.apiVersion ?? "")
    }
    var isChatOnly: Bool {
        activeSessionDetail?.summary?.chatOnly ?? false
    }
    @Published private var projectTargetWorkers: [String: String] =
        UserDefaults.standard.dictionary(forKey: "project.targetWorkers") as? [String: String] ?? [:]

    /// 当前选中项目的目标工作节点（"" 表示自动调度）。
    var targetWorkerID: String {
        get { targetWorkerID(endpointID: selectedEndpointID, projectID: selectedProjectID) }
        set { setTargetWorkerID(newValue, endpointID: selectedEndpointID, projectID: selectedProjectID) }
    }

    func targetWorkerID(endpointID: String, projectID: String) -> String {
        projectTargetWorkers["\(endpointID)/\(projectID)"] ?? ""
    }

    func setTargetWorkerID(_ workerID: String, endpointID: String, projectID: String) {
        let key = "\(endpointID)/\(projectID)"
        let trimmed = workerID.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty {
            projectTargetWorkers.removeValue(forKey: key)
        } else {
            projectTargetWorkers[key] = trimmed
        }
        UserDefaults.standard.set(projectTargetWorkers, forKey: "project.targetWorkers")
    }

    @Published var activeRunID: String = ""
    @Published var runStatus: RunStatusDTO = .unspecified
    @Published var runStatusDetail: String = ""
    @Published var pauseReason: PauseReasonDTO = .unspecified
    @Published var pauseDetail: String = ""
    @Published var goalUnverifiedReason: String = ""
    @Published var runRound: Int32 = 0
    @Published var runMaxRounds: Int32 = 0
    @Published var runStartedAt: Date?
    @Published var runEndedAt: Date?
    @Published var liveDraft: LiveStreamingDraft?
    @Published var pendingInterrupts: [InterruptRequestDTO] = []
    @Published var allPendingInterrupts: [InterruptRequestDTO] = []
    var otherSessionPendingInterrupts: [InterruptRequestDTO] {
        allPendingInterrupts.filter { $0.sessionId != selectedSessionID }
    }

    // UI state
    @Published var showInspector = UserDefaults.standard.object(forKey: "showInspector") as? Bool ?? true {
        didSet {
            UserDefaults.standard.set(showInspector, forKey: "showInspector")
            syncBrowserStreaming()
        }
    }
    @Published var selectedInspectorTab: InspectorTab = .overview {
        didSet { syncBrowserStreaming() }
    }
    private enum BrowserHost { case none, docked, floating }
    @Published var browserState: BrowserPageStateDTO?
    @Published private(set) var browserAuthSyncing = false
    @Published var browserFloating = false
    @Published var browserFloatDismissed = false
    @Published var browserHostActive = false
    @Published var browserOpenedManually = false
    @Published var browserTransportMode: String = ""
    @Published var activeArtifactTransportMode: String = ""

    var sessionExecutionTransportBadge: (label: String, isDirect: Bool, help: String) {
        if browserTransportMode.contains("直连") {
            return (
                browserTransportMode,
                true,
                "AI 浏览器实时画面与操控正通过 \(browserTransportMode) 传输；对话控制信令走 Control 中转"
            )
        }
        if activeArtifactTransportMode == "nat_punch" {
            return ("NAT 打洞直连", true, "当前产物下载正通过 NAT 打洞直连传输")
        }
        if activeArtifactTransportMode == "quic" {
            return ("QUIC 直连", true, "当前产物下载正通过 QUIC 直连传输")
        }
        if let pty = directToolsManagers[selectedEndpointID]?.ptySession,
           pty.transportLabel.contains("直连")
        {
            return (pty.transportLabel, true, "当前交互终端正通过 \(pty.transportLabel) 传输")
        }
        if isQuicDirectEnabled(for: selectedEndpointID) {
            return (
                "Control 中转",
                false,
                "当前对话流经 Control 中转；已开启 NAT 打洞 / QUIC 直连（浏览器、产物、终端连接时自动启用）"
            )
        }
        return (
            "Control 中转",
            false,
            "当前连接经 harness-control 中转（可在 设置 → 集群管理 中开启 NAT 打洞 / QUIC 直连）"
        )
    }
    let browserFrames = RemoteBrowserFrameModel()
    let browserWindow = BrowserWindowController()
    let browserLocalAuthWindow = BrowserLocalAuthWindowController()
    private var browserHost: BrowserHost = .none
    private var browserPrevInspector: (show: Bool, tab: InspectorTab)?
    private var browserStreamTask: Task<Void, Never>?
    private var activeQuicBrowser: QuicBrowserSession?
    private var pendingPromotedQuicBrowser: QuicBrowserSession?
    @Published private(set) var browserInputError: String?
    private var browserInputQueue = BrowserInputQueue()
    private var browserInputDrainTask: Task<Void, Never>?
    private var browserStreamSessionID: String = ""
    private var browserUsedInActiveRun = false
    private var browserHideWhenReturned = false
    private var browserForceRemoteFloat = false

    var hasPendingBrowserTakeover: Bool {
        pendingInterrupts.contains { $0.isBrowserTakeover }
    }

    var hasPendingBrowserPayment: Bool {
        pendingInterrupts.contains { $0.isBrowserPayment } || browserState?.paymentPromptPending == true
    }

    var browserPrefersLocalAuth: Bool {
        BrowserPiP.prefersLocalAuth(
            takeoverPending: hasPendingBrowserTakeover,
            handoffPending: !(browserState?.handoffReason.isEmpty ?? true),
            loginPage: browserState?.loginPage == true,
            paymentPrompt: hasPendingBrowserPayment
        )
    }

    var activeBrowserHandoffReason: String {
        if let r = browserState?.handoffReason, !r.isEmpty { return r }
        if let req = pendingInterrupts.first(where: { $0.isBrowserTakeover }), !req.reason.isEmpty {
            return req.reason
        }
        return ""
    }

    var browserInputMode: BrowserInputMode {
        BrowserInputMode.resolve(
            page: browserState, floating: browserFloating, takeoverPending: hasPendingBrowserTakeover,
            paymentPending: pendingInterrupts.contains { $0.isBrowserPayment }
        )
    }

    var browserNeedsIntervention: Bool {
        if pendingInterrupts.contains(where: { $0.isBrowserTakeover || $0.isBrowserPayment }) {
            return true
        }
        guard let st = browserState, st.active else { return false }
        return BrowserPiP.state(
            userControls: st.controller == .user,
            handoffPending: !st.handoffReason.isEmpty,
            loginPage: st.loginPage,
            paymentPrompt: st.paymentPromptPending
        ) == .intervention
    }
    @Published var newProject = false
    @Published private(set) var submitting = false
    @Published private(set) var loadingSession = false
    private var selectionRevision = 0
    private var connectionRevision = 0
    private struct DraftKey: Hashable {
        let endpoint: String
        let session: String
    }
    private var drafts: [DraftKey: ComposerDraft] = [:]
    private var timelines: [DraftKey: TurnTimeline] = [:]
    private var draftKey: DraftKey { DraftKey(endpoint: selectedEndpointID, session: selectedSessionID) }
    private var currentDraft: ComposerDraft {
        get { ComposerDraft(text: composerText, attachments: composerAttachments) }
        set { composerText = newValue.text; composerAttachments = newValue.attachments }
    }

    @Published private(set) var waitingCount = 0
    @Published var checkpoints: [CheckpointRecordDTO] = []
    @Published var sessionChanges: [SessionFileChangeSummaryDTO] = []
    @Published var checkpointMaxFileBytes: Int64 = 2_097_152
    @Published var checkpointMaxScanFiles: Int32 = 2500
    @Published var checkpointExcludedDirs: [String] = []
    @Published var gitStatus: GitWorkspaceStatusDTO?
    @Published private(set) var changesSessionKey: String = ""
    @Published private(set) var changesLoadError: String? = nil
    @Published private(set) var gitStatusSessionKey: String = ""
    @Published private(set) var gitStatusLoadError: String? = nil
    private var queueRevision = 0
    private var pendingSessionStateTasks: [DraftKey: (token: UUID, task: Task<Void, Error>)] = [:]
    private var directToolsManagers: [String: DirectToolsManager] = [:]

    var currentChangesSessionKey: String { "\(selectedEndpointID)/\(selectedSessionID)" }
    var isChangesSyncedForCurrentSession: Bool {
        !selectedSessionID.isEmpty && changesSessionKey == currentChangesSessionKey && changesLoadError == nil
    }
    var isGitStatusSyncedForCurrentSession: Bool {
        !selectedSessionID.isEmpty && gitStatusSessionKey == currentChangesSessionKey && gitStatusLoadError == nil
    }

    func directToolsManager(for endpointID: String) -> DirectToolsManager {
        if let existing = directToolsManagers[endpointID] { return existing }
        let created = DirectToolsManager()
        directToolsManagers[endpointID] = created
        return created
    }

    func refreshCheckpoints() async {
        guard let client = activeClient, !selectedSessionID.isEmpty else {
            checkpoints = []
            sessionChanges = []
            changesSessionKey = ""
            changesLoadError = nil
            return
        }
        let epID = selectedEndpointID
        let sid = selectedSessionID
        let rev = selectionRevision
        let key = "\(epID)/\(sid)"
        do {
            let res = try await client.listCheckpoints(sessionID: sid)
            guard client === activeClient, selectedEndpointID == epID, selectedSessionID == sid, selectionRevision == rev else { return }
            checkpoints = res.checkpoints
            sessionChanges = res.sessionChanges
            changesSessionKey = key
            changesLoadError = nil
            checkpointMaxFileBytes = res.maxTrackedFileBytes > 0 ? res.maxTrackedFileBytes : 2_097_152
            checkpointMaxScanFiles = res.maxWorkspaceScanFiles > 0 ? res.maxWorkspaceScanFiles : 2500
            checkpointExcludedDirs = res.excludedDirectories
        } catch {
            guard client === activeClient, selectedEndpointID == epID, selectedSessionID == sid, selectionRevision == rev else { return }
            if changesSessionKey != key {
                checkpoints = []
                sessionChanges = []
            }
            changesLoadError = error.localizedDescription
        }
    }

    func createManualCheckpoint(title: String) async throws -> CheckpointRecordDTO {
        guard let client = activeClient, !selectedSessionID.isEmpty else {
            throw NSError(domain: "HarnessGroup", code: 1, userInfo: [NSLocalizedDescriptionKey: "未连接到控制层或未选择会话"])
        }
        let epID = selectedEndpointID
        let sid = selectedSessionID
        let rev = selectionRevision
        let target = targetWorkerID.isEmpty ? nil : ComputeTargetDTO(workerId: targetWorkerID)
        let cp = try await client.createManualCheckpoint(sessionID: sid, title: title, target: target)
        guard client === activeClient, selectedEndpointID == epID, selectedSessionID == sid, selectionRevision == rev else { return cp }
        await refreshCheckpoints()
        if let detail = try? await client.getSession(sessionID: sid),
           client === activeClient, selectedEndpointID == epID, selectedSessionID == sid, selectionRevision == rev {
            activeSessionDetail = detail
        }
        return cp
    }

    func loadCheckpointDiff(
        checkpointID: String = "",
        compareToCheckpointID: String = "",
        relativePath: String = ""
    ) async throws -> [FileUnifiedDiffDTO] {
        guard let client = activeClient, !selectedSessionID.isEmpty else { return [] }
        return try await client.getCheckpointDiff(
            sessionID: selectedSessionID,
            checkpointID: checkpointID,
            compareToCheckpointID: compareToCheckpointID,
            relativePath: relativePath
        )
    }

    func restoreCheckpoint(id: String, rewindMessages: Bool) async throws -> RestoreCheckpointResponseDTO {
        guard let client = activeClient, !selectedSessionID.isEmpty else {
            throw NSError(domain: "HarnessGroup", code: 1, userInfo: [NSLocalizedDescriptionKey: "未连接到控制层或未选择会话"])
        }
        let epID = selectedEndpointID
        let sid = selectedSessionID
        let rev = selectionRevision
        let target = targetWorkerID.isEmpty ? nil : ComputeTargetDTO(workerId: targetWorkerID)
        let res = try await client.restoreCheckpoint(
            sessionID: sid,
            checkpointID: id,
            rewindMessages: rewindMessages,
            target: target
        )
        guard client === activeClient, selectedEndpointID == epID, selectedSessionID == sid, selectionRevision == rev else { return res }
        await refreshCheckpoints()
        if let detail = try? await client.getSession(sessionID: sid),
           client === activeClient, selectedEndpointID == epID, selectedSessionID == sid, selectionRevision == rev {
            activeSessionDetail = detail
        }
        return res
    }

    func revertSessionFiles(paths: [String] = [], revertAll: Bool = false) async throws -> RevertSessionFilesResponseDTO {
        guard let client = activeClient, !selectedSessionID.isEmpty else {
            throw NSError(domain: "HarnessGroup", code: 1, userInfo: [NSLocalizedDescriptionKey: "未连接到控制层或未选择会话"])
        }
        let epID = selectedEndpointID
        let sid = selectedSessionID
        let rev = selectionRevision
        let target = targetWorkerID.isEmpty ? nil : ComputeTargetDTO(workerId: targetWorkerID)
        let res = try await client.revertSessionFiles(
            sessionID: sid,
            relativePaths: paths,
            revertAll: revertAll,
            target: target
        )
        guard client === activeClient, selectedEndpointID == epID, selectedSessionID == sid, selectionRevision == rev else { return res }
        await refreshCheckpoints()
        if let detail = try? await client.getSession(sessionID: sid),
           client === activeClient, selectedEndpointID == epID, selectedSessionID == sid, selectionRevision == rev {
            activeSessionDetail = detail
        }
        return res
    }

    func refreshGitStatus() async throws -> GitWorkspaceStatusDTO {
        let epID = selectedEndpointID
        let sid = selectedSessionID
        let rev = selectionRevision
        let key = "\(epID)/\(sid)"
        do {
            let res = try await runGitAction(.status)
            if let st = res.status {
                if selectedEndpointID == epID && selectedSessionID == sid && selectionRevision == rev {
                    gitStatus = st
                    gitStatusSessionKey = key
                    gitStatusLoadError = nil
                }
                return st
            }
            let empty = GitWorkspaceStatusDTO()
            if selectedEndpointID == epID && selectedSessionID == sid && selectionRevision == rev {
                gitStatus = empty
                gitStatusSessionKey = key
                gitStatusLoadError = nil
            }
            return empty
        } catch {
            if selectedEndpointID == epID && selectedSessionID == sid && selectionRevision == rev {
                if gitStatusSessionKey != key { gitStatus = nil }
                gitStatusLoadError = error.localizedDescription
            }
            throw error
        }
    }

    func runGitAction(
        _ action: GitActionKindDTO,
        paths: [String] = [],
        all: Bool = false,
        commitMessage: String = "",
        stageAllIfEmpty: Bool = false,
        staged: Bool = false,
        commitHash: String = "",
        targetBranch: String = ""
    ) async throws -> RunGitActionResponseDTO {
        guard let client = activeClient, !selectedSessionID.isEmpty else {
            throw NSError(domain: "HarnessGroup", code: 1, userInfo: [NSLocalizedDescriptionKey: "未连接到控制层或未选择会话"])
        }
        let epID = selectedEndpointID
        let sid = selectedSessionID
        let rev = selectionRevision
        let key = "\(epID)/\(sid)"
        let target = targetWorkerID.isEmpty ? nil : ComputeTargetDTO(workerId: targetWorkerID)
        let res = try await client.runGitAction(
            sessionID: sid,
            action: action,
            paths: paths,
            all: all,
            commitMessage: commitMessage,
            stageAllIfEmpty: stageAllIfEmpty,
            staged: staged,
            commitHash: commitHash,
            targetBranch: targetBranch,
            target: target
        )
        guard client === activeClient, selectedEndpointID == epID, selectedSessionID == sid, selectionRevision == rev else { return res }
        if let st = res.status {
            gitStatus = st
            gitStatusSessionKey = key
            gitStatusLoadError = nil
        }
        if action != .status && action != .diff && action != .commitDiff {
            if let detail = try? await client.getSession(sessionID: sid),
               client === activeClient, selectedEndpointID == epID, selectedSessionID == sid, selectionRevision == rev {
                activeSessionDetail = detail
            }
            if action == .discard {
                await refreshCheckpoints()
            }
        }
        return res
    }

    var supportsSessionQueue: Bool {
        RunStreamSupport.supportsSessionQueue(apiVersion: systemInfo?.apiVersion ?? "")
    }

    var supportsContinueRun: Bool {
        RunStreamSupport.supportsContinueRun(apiVersion: systemInfo?.apiVersion ?? "")
    }

    var canContinueRun: Bool {
        guard isConnected, !isConnecting, !loadingSession, !submitting,
              !isRunningTurn, compactStartedAt == nil, supportsContinueRun,
              let detail = activeSessionDetail, !detail.messages.isEmpty
        else { return false }
        if runStatus == .paused { return true }
        if runStatus == .cancelled && pauseReason == .userStopped { return true }
        return false
    }

    var resumablePauseText: String? {
        guard canContinueRun else { return nil }
        if !pauseDetail.isEmpty { return pauseDetail }
        let fallback = pauseReason.defaultDisplayText
        return fallback.isEmpty ? "任务已暂停，可点击继续执行" : fallback
    }

    private func refreshQueue() {
        queueRevision += 1
        guard let client = activeClient, supportsSessionQueue, !activeRunID.isEmpty else {
            waitingCount = 0
            return
        }
        let generation = queueRevision
        let session = selectedSessionID
        Task {
            guard let runs = try? await client.listRuns(sessionID: session), generation == queueRevision else { return }
            waitingCount = runs.filter { $0.status == .queued && $0.runId != activeRunID }.count
        }
    }

    var canSend: Bool {
        isConnected && !isConnecting && !loadingSession && !submitting
            && (activeRunID.isEmpty || supportsSessionQueue) && activeSessionDetail != nil
            && (!composerText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || !composerAttachments.isEmpty)
    }

    private var sessionStateKey: String { "\(selectedEndpointID)/\(selectedSessionID)" }

    /// HarnessStudio: enabled while idle and the session has messages.
    var canCompactContext: Bool {
        isConnected && !submitting && !isRunningTurn && compactStartedAt == nil
            && !(activeSessionDetail?.messages.isEmpty ?? true)
    }

    /// HarnessStudio: plan mode is on, idle, and the last message is a finished assistant reply.
    var canApprovePlan: Bool {
        guard !isChatOnly, !isRunningTurn, !submitting else { return false }
        if supportsSessionState && planPendingApproval { return true }
        guard planMode, let last = activeSessionDetail?.messages.last else { return false }
        return last.role == "assistant" && !last.blocks.contains { $0.toolUse != nil }
            && !last.plainText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    private func applyServerSessionState(_ summary: SessionSummaryDTO?) {
        if supportsSessionState, let summary {
            planMode = summary.chatOnly ? false : summary.planMode
            planPendingApproval = summary.chatOnly ? false : summary.planPendingApproval
            goalCondition = (summary.chatOnly || summary.goalCondition.isEmpty) ? nil : summary.goalCondition
            goalStatus = summary.chatOnly ? .unspecified : summary.goalStatus
            pausedGoals[sessionStateKey] = summary.goalPaused
            goalUnverifiedReason = summary.lastGoalUnverifiedReason
        } else {
            planMode = planModes[sessionStateKey] ?? currentProject?.defaultPolicy?.planMode ?? false
            planPendingApproval = false
            goalCondition = (goals[sessionStateKey] ?? currentProject?.defaultPolicy?.goalCondition).flatMap { $0.isEmpty ? nil : $0 }
            goalStatus = goalCondition != nil ? .active : .unspecified
            goalUnverifiedReason = summary?.lastGoalUnverifiedReason ?? ""
        }
    }

    private func applyUpdatedSessionSummary(_ summary: SessionSummaryDTO, endpointID: String? = nil) {
        let epID = endpointID ?? selectedEndpointID
        if var state = endpointStates[epID] {
            if let idx = state.sessions.firstIndex(where: { $0.id == summary.id }) {
                state.sessions[idx] = summary
            }
            endpointStates[epID] = state
        }
        if epID == selectedEndpointID {
            if let idx = sessions.firstIndex(where: { $0.id == summary.id }) {
                sessions[idx] = summary
            }
            if activeSessionDetail?.summary?.id == summary.id {
                activeSessionDetail?.summary = summary
                applyServerSessionState(summary)
            }
        }
    }

    // MARK: - Composer attachments

    func addAttachments(_ items: [(data: Data, filename: String)]) {
        for item in items {
            do {
                let ref = try ComposerImageStore.ingest(item.data, filename: item.filename)
                if !composerAttachments.contains(ref) { composerAttachments.append(ref) }
            } catch {
                composerNotice = "无法添加图片：\(error.localizedDescription)"
            }
        }
    }

    func removeAttachment(_ ref: ComposerAttachment) {
        composerAttachments.removeAll { $0 == ref }
    }

    // MARK: - Plan mode / goal / compaction (S11 server-synced)

    func setPlanMode(_ enabled: Bool, announce: Bool = true) {
        guard !isChatOnly else { return }
        let prevPlanMode = planMode
        let prevPending = planPendingApproval
        planMode = enabled
        if !enabled { planPendingApproval = false }
        planModes[sessionStateKey] = enabled
        persistComposerModes()
        if announce {
            composerNotice = enabled
                ? "🗺 已进入计划模式（只读）：模型将先输出方案，待你批准后再修改文件或执行命令"
                : "已退出计划模式，恢复正常执行"
        }
        if supportsSessionState, let client = activeClient, !selectedSessionID.isEmpty {
            let epID = selectedEndpointID
            let sid = selectedSessionID
            let rev = selectionRevision
            let key = draftKey
            let stateKey = sessionStateKey
            activeSessionDetail?.summary?.planMode = enabled
            if !enabled { activeSessionDetail?.summary?.planPendingApproval = false }
            let prior = pendingSessionStateTasks[key]?.task
            let token = UUID()
            let task = Task<Void, Error> { @MainActor in
                defer {
                    if self.pendingSessionStateTasks[key]?.token == token {
                        self.pendingSessionStateTasks.removeValue(forKey: key)
                    }
                }
                _ = try? await prior?.value
                do {
                    let updated = try await client.updateSession(
                        UpdateSessionRequestDTO(sessionId: sid, planMode: enabled)
                    )
                    if self.client(for: epID) === client {
                        self.applyUpdatedSessionSummary(updated, endpointID: epID)
                    }
                } catch {
                    if self.client(for: epID) === client, self.selectedEndpointID == epID, self.selectedSessionID == sid, self.selectionRevision == rev {
                        self.planMode = prevPlanMode
                        self.planPendingApproval = prevPending
                        self.planModes[stateKey] = prevPlanMode
                        self.activeSessionDetail?.summary?.planMode = prevPlanMode
                        self.activeSessionDetail?.summary?.planPendingApproval = prevPending
                        self.connectionError = "更新计划模式失败：\(error.localizedDescription)"
                    }
                    throw error
                }
            }
            pendingSessionStateTasks[key] = (token, task)
        }
    }

    func approvePlan() {
        guard !isChatOnly else { return }
        setPlanMode(false, announce: false)
        composerNotice = "已批准计划，退出只读模式并开始执行"
        submitTurn(text: "已批准上述计划，请直接按计划开始执行。", attachments: [])
    }

    /// Sets a goal and starts working toward it (HarnessStudio "设定并开始").
    func startGoal(_ text: String) {
        guard !isChatOnly else { return }
        let arg = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !arg.isEmpty else { return }
        let prevGoal = goalCondition
        let prevStatus = goalStatus
        let prevUnverified = goalUnverifiedReason
        let prevPaused = pausedGoals[sessionStateKey]
        let epID = selectedEndpointID
        let sid = selectedSessionID
        let rev = selectionRevision
        let stateKey = sessionStateKey
        goalCondition = arg
        goalStatus = .active
        goalUnverifiedReason = ""
        pausedGoals[stateKey] = false
        goals[stateKey] = arg
        persistComposerModes()
        composerNotice = "🎯 已设定目标：\(arg)"
        if supportsSessionState, let client = activeClient, !sid.isEmpty {
            activeSessionDetail?.summary?.goalCondition = arg
            activeSessionDetail?.summary?.goalStatus = .active
            activeSessionDetail?.summary?.goalPaused = false
            Task {
                do {
                    let updated = try await client.updateSession(
                        UpdateSessionRequestDTO(sessionId: sid, goalCondition: arg, goalPaused: false, goalStatus: .active)
                    )
                    if self.client(for: epID) === client {
                        applyUpdatedSessionSummary(updated, endpointID: epID)
                    }
                    guard client === activeClient, selectedEndpointID == epID, selectedSessionID == sid, selectionRevision == rev else { return }
                    if !isRunningTurn && !submitting {
                        submitTurn(text: "Work toward this goal: \(arg)", attachments: [])
                    }
                } catch {
                    if client === activeClient, selectedEndpointID == epID, selectedSessionID == sid, selectionRevision == rev {
                        goalCondition = prevGoal
                        goalStatus = prevStatus
                        goalUnverifiedReason = prevUnverified
                        pausedGoals[stateKey] = prevPaused
                        goals[stateKey] = prevGoal
                        persistComposerModes()
                        activeSessionDetail?.summary?.goalCondition = prevGoal ?? ""
                        activeSessionDetail?.summary?.goalStatus = prevStatus
                        activeSessionDetail?.summary?.goalPaused = prevPaused ?? false
                        connectionError = "设定目标失败：\(error.localizedDescription)"
                    }
                }
            }
        } else if !isRunningTurn {
            submitTurn(text: "Work toward this goal: \(arg)", attachments: [])
        }
    }

    func reactivateGoal() {
        guard !isChatOnly, let arg = goalCondition, !arg.isEmpty else { return }
        goalStatus = .active
        goalUnverifiedReason = ""
        pausedGoals[sessionStateKey] = false
        composerNotice = "🎯 已重新启用目标评估：\(arg)"
        if supportsSessionState, let client = activeClient, !selectedSessionID.isEmpty {
            let sid = selectedSessionID
            activeSessionDetail?.summary?.goalStatus = .active
            activeSessionDetail?.summary?.goalPaused = false
            Task {
                if let updated = try? await client.updateSession(
                    UpdateSessionRequestDTO(sessionId: sid, goalPaused: false, goalStatus: .active)
                ), client === activeClient {
                    applyUpdatedSessionSummary(updated)
                }
            }
        }
    }

    func clearGoal() {
        goalUnverifiedReason = ""
        goalCondition = nil
        goalStatus = .unspecified
        pausedGoals[sessionStateKey] = false
        goals[sessionStateKey] = ""
        persistComposerModes()
        if supportsSessionState, let client = activeClient, !selectedSessionID.isEmpty {
            let sid = selectedSessionID
            activeSessionDetail?.summary?.goalCondition = ""
            activeSessionDetail?.summary?.goalStatus = .unspecified
            activeSessionDetail?.summary?.goalPaused = false
            Task {
                if let updated = try? await client.updateSession(
                    UpdateSessionRequestDTO(sessionId: sid, goalCondition: "", goalPaused: false, goalStatus: .unspecified)
                ), client === activeClient {
                    applyUpdatedSessionSummary(updated)
                }
            }
        }
    }

    /// Manually compresses the conversation context on the worker.
    func compactContext() {
        guard canCompactContext, let client = activeClient else { return }
        submitting = true
        let revision = selectionRevision
        compactResult = nil
        compactStartedAt = Date()
        runEndedAt = nil
        composerNotice = nil
        var req = SubmitTurnRequestDTO(
            projectId: selectedProjectID,
            sessionId: selectedSessionID,
            userInput: ChatMessageDTO(role: "user", blocks: []),
            target: targetWorkerID.isEmpty ? nil : ComputeTargetDTO(workerId: targetWorkerID),
            workspaceOverride: nil,
            mainModelProfileId: selectedModelProfileID.isEmpty ? nil : selectedModelProfileID,
            mainReasoningEffort: validatedSessionEffort?.enumValue,
            mainReasoningLevel: validatedSessionEffort?.providerValue,
            policyOverride: currentPolicy(),
            policyOverrideFields: currentPolicyFields
        )
        req.auxiliaryModelProfileId = auxiliaryID.isEmpty ? nil : auxiliaryID
        req.lightweightModelProfileId = compressionID.isEmpty ? nil : compressionID
        req.compactContext = true
        req.clientRequestId = UUID().uuidString
        let key = draftKey
        Task {
            do {
                let res = try await client.submitTurn(req)
                trackResult(RunNotice(endpoint: key.endpoint, session: key.session, run: res.runId), client: client)
                guard selectionRevision == revision else { return }
                submitting = false
                compactRunID = res.runId
                activeRunID = res.runId
                runStatus = res.status ?? .queued
                runStatusDetail = runStatus == .queued ? runStatus.badgeText : "正在压缩上下文…"
                lastSeenSeqByRun[res.runId] = 0
                startStreamingRun(runID: res.runId)
            } catch {
                guard selectionRevision == revision else { return }
                submitting = false
                compactStartedAt = nil
                compactResult = "压缩上下文失败：\(error.localizedDescription)"
            }
        }
    }

    private var currentPolicyFields: [String]? {
        supportsProjectPolicy ? currentPolicy()?.explicitZeroFields : nil
    }

    private func currentPolicy() -> ExecutionPolicyDTO? {
        if supportsProjectPolicy {
            var policy = runtimePatch
            policy.permissionMode = sessionPermission
            policy.sandbox = permissionOverrides.sandbox
            policy.allowedCommandPrefixes = permissionOverrides.allowedCommandPrefixes
            policy.deniedCommandPrefixes = permissionOverrides.deniedCommandPrefixes
            policy.checkpointsEnabled = permissionOverrides.checkpointsEnabled
            policy.toolFeatures = currentToolOverrides
            if !supportsSessionState {
                policy.planMode = planModes[sessionStateKey]
                policy.goalCondition = goals[sessionStateKey]
                policy.goalPaused = pausedGoals[sessionStateKey]
            } else if pendingSessionStateTasks[draftKey] != nil {
                policy.planMode = planMode
            }
            policy.goalBlockLimit = permissionOverrides.goalBlockLimit
            return policy == ExecutionPolicyDTO() ? nil : policy
        }
        // Legacy controllers replace the entire message.
        return ExecutionPolicyDTO(
            permissionMode: permissionMode,
            sandbox: SandboxPolicyDTO(
                enabled: sandboxEnabled,
                allowNetwork: sandboxAllowNetwork,
                extraWritablePaths: extraWritablePaths,
                protectedWritePaths: protectedWritePaths
            ),
            allowedCommandPrefixes: allowedCommandPrefixes,
            deniedCommandPrefixes: deniedCommandPrefixes,
            maxRounds: Int32(runtimeSettings.effectiveInteractiveMaxTurns),
            goalCondition: goalCondition,
            checkpointsEnabled: checkpointsEnabled,
            planMode: planMode ? true : nil,
            limitTurns: runtimeSettings.limitTurns,
            doomLoopProtection: runtimeSettings.doomLoopProtection,
            backgroundMaxTurns: Int32(runtimeSettings.backgroundMaxTurns),
            subagentMaxTurns: Int32(runtimeSettings.subagentMaxTurns),
            subagentTimeoutSeconds: Int32(runtimeSettings.subagentTimeoutSeconds),
            customContextLimit: runtimeSettings.customContextLimit,
            contextCharLimit: Int32(runtimeSettings.contextCharLimit),
            contextSoftCapTokens: Int32(runtimeSettings.contextSoftCapTokens),
            autoWake: runtimeSettings.autoWake,
            toolFeatures: ToolFeaturePolicyDTO(browserEnabled: browserEnabled)
        )
    }

    func editProject(new: Bool) {
        newProject = new
        showProjectEditorSheet = true
    }

    @Published private var runtimePatches: [String: ExecutionPolicyDTO] = {
        guard let data = UserDefaults.standard.data(forKey: "runtime.projectPatches") else { return [:] }
        return (try? JSONDecoder().decode([String: ExecutionPolicyDTO].self, from: data)) ?? [:]
    }()
    private let previousSettings = RuntimeSettings.load()
    private var runtimePatch: ExecutionPolicyDTO {
        runtimePatches[projectKey] ?? previousSettings.changes(from: RuntimeSettings())
    }
    private var inheritedRuntime: RuntimeSettings {
        RuntimeSettings().applying(currentProject?.defaultPolicy)
    }
    var runtimeSettings: RuntimeSettings {
        get { inheritedRuntime.applying(runtimePatch) }
        set {
            runtimePatches[projectKey] = newValue.changes(from: inheritedRuntime)
            UserDefaults.standard.set(try? JSONEncoder().encode(runtimePatches), forKey: "runtime.projectPatches")
        }
    }
    func inheritRuntimeSettings() { runtimeSettings = inheritedRuntime }
    var selectedModelProfile: ModelProfileDTO? {
        modelProfiles.first(where: { $0.id == selectedModelProfileID }) ?? modelProfiles.first
    }
    @Published var showAddEndpointSheet: Bool = false
    @Published var showProjectEditorSheet: Bool = false

    private(set) var activeClient: HarnessConnectClient?
    private let notifications = DesktopNotifications()
    private var streamTask: Task<Void, Never>?
    private var lastSeenSeqByRun: [String: UInt64] = [:]

    var currentEndpoint: EndpointConfig {
        endpoints.first(where: { $0.id == selectedEndpointID }) ?? endpoints.first ?? .defaultControlPlane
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

    // MARK: - Multi-Control-Plane Accessors

    func endpoint(for id: String) -> EndpointConfig? {
        endpoints.first(where: { $0.id == id })
    }

    func endpointName(for id: String) -> String {
        endpoint(for: id)?.name ?? id
    }

    func client(for endpointID: String) -> HarnessConnectClient? {
        if let c = endpointStates[endpointID]?.client { return c }
        return endpointID == selectedEndpointID ? activeClient : nil
    }

    func isEndpointConnected(_ endpointID: String) -> Bool {
        client(for: endpointID) != nil
    }

    func isEndpointConnecting(_ endpointID: String) -> Bool {
        endpointStates[endpointID]?.isConnecting ?? (endpointID == selectedEndpointID ? isConnecting : false)
    }

    func endpointError(_ endpointID: String) -> String? {
        endpointStates[endpointID]?.connectionError
    }

    func systemInfo(for endpointID: String) -> SystemInfoDTO? {
        endpointStates[endpointID]?.systemInfo ?? (endpointID == selectedEndpointID ? systemInfo : nil)
    }

    func supportsProjectPolicy(for endpointID: String) -> Bool {
        RunStreamSupport.supportsProjectPolicy(apiVersion: systemInfo(for: endpointID)?.apiVersion ?? "")
    }

    func supportsSessionState(for endpointID: String) -> Bool {
        RunStreamSupport.supportsSessionState(apiVersion: systemInfo(for: endpointID)?.apiVersion ?? "")
    }

    func projects(for endpointID: String) -> [ProjectDTO] {
        endpointStates[endpointID]?.projects ?? (endpointID == selectedEndpointID ? projects : [])
    }

    func sessions(for endpointID: String) -> [SessionSummaryDTO] {
        endpointStates[endpointID]?.sessions ?? (endpointID == selectedEndpointID ? sessions : [])
    }

    func workers(for endpointID: String) -> [WorkerNodeInfoDTO] {
        endpointStates[endpointID]?.workers ?? (endpointID == selectedEndpointID ? workers : [])
    }

    func modelProfiles(for endpointID: String) -> [ModelProfileDTO] {
        endpointStates[endpointID]?.modelProfiles ?? (endpointID == selectedEndpointID ? modelProfiles : [])
    }

    func mcpServers(for endpointID: String) -> [McpServerSpecDTO] {
        endpointStates[endpointID]?.mcpServers ?? (endpointID == selectedEndpointID ? mcpServers : [])
    }

    func isQuicDirectEnabled(for endpointID: String) -> Bool {
        endpointStates[endpointID]?.quicDirectEnabled ?? true
    }

    func refreshTransportConfig(for endpointID: String) async {
        guard let client = client(for: endpointID) else { return }
        let migrationKey = "transport.quicDirectDefaultV2.\(endpointID)"
        do {
            var cfg = try await client.fetchTransportConfig()
            // One-time online migration for legacy v0.1.87 control planes where `configured`
            // is nil and `quic_direct_enabled` was only false due to the old unset default.
            if cfg.configured == nil,
               !cfg.quicDirectEnabled,
               !UserDefaults.standard.bool(forKey: migrationKey)
            {
                UserDefaults.standard.set(true, forKey: migrationKey)
                if let migrated = try? await client.updateTransportConfig(quicDirectEnabled: true) {
                    cfg = migrated
                }
            } else {
                UserDefaults.standard.set(true, forKey: migrationKey)
            }
            guard self.client(for: endpointID) === client else { return }
            updateEndpointState(endpointID) { $0.quicDirectEnabled = cfg.quicDirectEnabled }
            if cfg.quicDirectEnabled,
               endpointID == selectedEndpointID,
               browserStreamTask != nil,
               activeQuicBrowser == nil,
               !selectedSessionID.isEmpty
            {
                startBrowserStream(sessionID: selectedSessionID)
            }
        } catch {
            // Older control planes without /api/v1/transport/config still support /api/v1/direct/info fallback.
        }
    }

    func setQuicDirectEnabled(_ enabled: Bool, for endpointID: String) async throws {
        guard let client = client(for: endpointID) else { throw URLError(.notConnectedToInternet) }
        UserDefaults.standard.set(true, forKey: "transport.quicDirectDefaultV2.\(endpointID)")
        let previous = isQuicDirectEnabled(for: endpointID)
        updateEndpointState(endpointID) { $0.quicDirectEnabled = enabled }
        do {
            let updated = try await client.updateTransportConfig(quicDirectEnabled: enabled)
            guard self.client(for: endpointID) === client else { return }
            updateEndpointState(endpointID) { $0.quicDirectEnabled = updated.quicDirectEnabled }
            if endpointID == selectedEndpointID, browserStreamTask != nil, !selectedSessionID.isEmpty {
                startBrowserStream(sessionID: selectedSessionID)
            }
        } catch {
            if self.client(for: endpointID) === client {
                updateEndpointState(endpointID) { $0.quicDirectEnabled = previous }
                if endpointID == selectedEndpointID {
                    connectionError = "更新直连配置失败：\(error.localizedDescription)"
                }
            }
            throw error
        }
    }

    var hasAnyConnectedEndpoint: Bool {
        endpoints.contains { isEndpointConnected($0.id) }
    }

    var isAnyEndpointConnecting: Bool {
        endpoints.contains { isEndpointConnecting($0.id) }
    }

    var allVisibleProjects: [ScopedProject] {
        endpoints.flatMap { ep in
            SidebarCatalog.visibleProjects(projects(for: ep.id)).map {
                ScopedProject(endpointID: ep.id, endpointName: ep.name, project: $0)
            }
        }
    }

    var allSessions: [ScopedSession] {
        endpoints.flatMap { ep in
            sessions(for: ep.id).map {
                ScopedSession(endpointID: ep.id, endpointName: ep.name, session: $0)
            }
        }
    }

    func allRecentSessions(query: String) -> [ScopedSession] {
        let q = query.trimmingCharacters(in: .whitespacesAndNewlines)
        let filtered = allSessions.filter { item in
            if q.isEmpty { return true }
            return item.session.title.localizedCaseInsensitiveContains(q)
        }
        return filtered.sorted { lhs, rhs in
            if lhs.session.updatedAtUnixMs != rhs.session.updatedAtUnixMs {
                return lhs.session.updatedAtUnixMs > rhs.session.updatedAtUnixMs
            }
            return lhs.session.id > rhs.session.id
        }
    }

    private func updateEndpointState(_ endpointID: String, _ mutate: (inout EndpointConnectionState) -> Void) {
        var state = endpointStates[endpointID] ?? EndpointConnectionState()
        mutate(&state)
        endpointStates[endpointID] = state
        if endpointID == selectedEndpointID {
            mirrorStateToActive(state)
        }
    }

    private func mirrorStateToActive(_ state: EndpointConnectionState) {
        activeClient = state.client
        isConnecting = state.isConnecting
        connectionError = state.connectionError
        systemInfo = state.systemInfo
        projects = state.projects
        sessions = state.sessions
        workers = state.workers
        modelProfiles = state.modelProfiles
        mcpServers = state.mcpServers
        if !modelProfiles.contains(where: { $0.id == selectedModelProfileID }) {
            selectedModelProfileID = modelProfiles.first(where: \.isDefault)?.id ?? modelProfiles.first?.id ?? ""
        }
    }

    init(endpoints initial: [EndpointConfig]? = nil) {
        if let initial, let first = initial.first {
            endpoints = initial
            selectedEndpointID = first.id
        } else {
            loadSavedEndpoints()
        }
        evaluatorModelProfileID = evaluatorModels[selectedEndpointID] ?? ""
    }

    @Published private(set) var hasUserID = false
    private var userKey: String?
    private var lastOpenedAtMs: Int64 = 0

    func start(userID: String) {
        guard !hasUserID, let key = ClientPosition.userKey(userID) else { return }
        userKey = key
        hasUserID = true
        bootstrap()
    }

    func bootstrap() {
        guard let userKey, !isAnyEndpointConnecting else { return }
        let revision = connectionRevision
        let available = endpoints
        for ep in available {
            updateEndpointState(ep.id) {
                $0.isConnecting = true
                $0.connectionError = nil
            }
        }
        Task {
            // Connect to all configured control planes simultaneously while discovering
            // the most recently opened position.
            async let positionResult: ((Int, ClientPosition?)?, Bool) = withTaskGroup(of: (Int, ClientPosition?)?.self) { group in
                for (index, ep) in available.enumerated() {
                    group.addTask {
                        do { return (index, try await ClientPosition.read(baseURL: ep.baseURL, userKey: userKey)) }
                        catch { return nil }
                    }
                }
                var best: (Int, ClientPosition?)?
                var responses = 0
                for await case let candidate? in group {
                    responses += 1
                    let time = candidate.1?.openedAtMs ?? 0
                    let previous = best?.1?.openedAtMs ?? 0
                    if time > previous || (time == previous && candidate.0 < (best?.0 ?? Int.max)) {
                        best = candidate
                    }
                }
                return (best, responses == available.count)
            }

            await withTaskGroup(of: Void.self) { group in
                for ep in available {
                    group.addTask { @MainActor in
                        await self.connectEndpoint(ep.id, focus: false)
                    }
                }
            }

            let (latest, complete) = await positionResult
            guard revision == connectionRevision else { return }
            let targetEndpointID: String
            if let (index, position) = latest, isEndpointConnected(available[index].id) {
                targetEndpointID = available[index].id
                lastOpenedAtMs = position?.openedAtMs ?? 0
            } else if let firstConnected = available.first(where: { isEndpointConnected($0.id) }) {
                targetEndpointID = firstConnected.id
            } else {
                targetEndpointID = available.first?.id ?? selectedEndpointID
            }
            selectedEndpointID = targetEndpointID
            evaluatorModelProfileID = evaluatorModels[targetEndpointID] ?? ""
            if let state = endpointStates[targetEndpointID] {
                mirrorStateToActive(state)
                if let pos = latest?.1, available[latest!.0].id == targetEndpointID,
                   state.projects.contains(where: { $0.id == pos.projectId }) {
                    selectedProjectID = pos.projectId
                } else if !state.projects.contains(where: { $0.id == selectedProjectID }) {
                    selectedProjectID = state.projects.first?.id ?? "default"
                }
                if state.isConnected {
                    Task { await self.refreshPendingInterrupts() }
                    let preferred = (latest != nil && available[latest!.0].id == targetEndpointID) ? latest?.1?.sessionId : nil
                    await reloadProjectScopedData(preferredSession: preferred, knownSessions: state.sessions, recordSelection: complete)
                }
            }
        }
    }

    private func remember(_ session: SessionSummaryDTO, on client: HarnessConnectClient) {
        guard let userKey, client === activeClient, session.id == selectedSessionID else { return }
        lastOpenedAtMs = max(lastOpenedAtMs + 1, Int64(Date().timeIntervalSince1970 * 1000))
        let position = ClientPosition(projectId: session.projectId, sessionId: session.id, openedAtMs: lastOpenedAtMs)
        Task {
            do { try await position.save(baseURL: client.baseURL, userKey: userKey) }
            catch {
                if client === activeClient, lastOpenedAtMs == position.openedAtMs {
                    composerNotice = "未能保存会话位置，请检查连接或更新控制端。"
                }
            }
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
            endpoints = [.defaultControlPlane]
            selectedEndpointID = EndpointConfig.defaultID
            return
        }
        let validControlPlanes = saved.filter {
            $0.id != "local-machine" && ($0.baseURL.hasPrefix("http://") || $0.baseURL.hasPrefix("https://"))
        }
        if validControlPlanes.isEmpty {
            endpoints = [.defaultControlPlane]
            selectedEndpointID = EndpointConfig.defaultID
        } else {
            endpoints = validControlPlanes
            selectedEndpointID = validControlPlanes.first?.id ?? EndpointConfig.defaultID
        }
    }

    private func saveEndpoints() {
        if let data = try? JSONEncoder().encode(endpoints) {
            try? data.write(to: endpointsConfigURL, options: .atomic)
        }
    }

    func addRemoteControlPlane(name: String, url: String) {
        let cleanURL = url.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cleanURL.isEmpty else { return }
        let display = name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? cleanURL : name
        let ep = EndpointConfig(id: UUID().uuidString, name: display, baseURL: cleanURL)
        endpoints.append(ep)
        saveEndpoints()
        let shouldFocus = !isConnected
        Task {
            await connectEndpoint(ep.id, focus: shouldFocus)
        }
    }

    func removeRemoteEndpoint(_ id: String) {
        directToolsManagers.removeValue(forKey: id)?.disconnectAll()
        notifications.removeEndpoint(id)
        endpoints.removeAll { $0.id == id }
        endpointStates.removeValue(forKey: id)
        timelines = timelines.filter { $0.key.endpoint != id }
        if endpoints.isEmpty {
            endpoints = [.defaultControlPlane]
        }
        saveEndpoints()
        if selectedEndpointID == id {
            let next = endpoints.first(where: { isEndpointConnected($0.id) }) ?? endpoints.first
            if let next {
                selectEndpoint(next.id)
            }
        }
    }

    private func switchSession(to id: String) {
        selectionRevision += 1
        streamTask?.cancel()
        if !selectedSessionID.isEmpty {
            drafts[draftKey] = currentDraft.isEmpty ? nil : currentDraft
            if !turnTimeline.isEmpty, endpoints.contains(where: { $0.id == selectedEndpointID }) {
                timelines[draftKey] = turnTimeline
            }
        }
        backgroundTasks = []
        selectedSessionID = id
        sessionPermission = nil
        sessionEffort = nil
        sessionPriority = false
        selectedModelProfileID = modelProfiles.first(where: \.isDefault)?.id ?? modelProfiles.first?.id ?? ""
        currentDraft = drafts.removeValue(forKey: draftKey) ?? ComposerDraft()
        queueRevision += 1
        waitingCount = 0
        activeRunID = ""
        runStatus = .unspecified
        runStatusDetail = ""
        pauseReason = .unspecified
        pauseDetail = ""
        goalUnverifiedReason = ""
        runRound = 0
        runMaxRounds = 0
        runStartedAt = nil
        runEndedAt = nil
        liveDraft = nil
        pendingInterrupts = []
        activeSessionDetail = nil
        checkpoints = []
        sessionChanges = []
        gitStatus = nil
        changesSessionKey = ""
        changesLoadError = nil
        gitStatusSessionKey = ""
        gitStatusLoadError = nil
        submitting = false
        loadingSession = false
        compactStartedAt = nil
        compactResult = nil
        turnTimeline = timelines.removeValue(forKey: draftKey) ?? TurnTimeline()
        compactRunID = ""
        composerNotice = nil
        planMode = planModes[sessionStateKey] ?? currentProject?.defaultPolicy?.planMode ?? false
        planPendingApproval = false
        goalCondition = (goals[sessionStateKey] ?? currentProject?.defaultPolicy?.goalCondition).flatMap { $0.isEmpty ? nil : $0 }
        goalStatus = .unspecified
        stopBrowserStream()
        browserLocalAuthWindow.closeQuietly()
        browserWindow.hide()
        browserHost = .none
        browserPrevInspector = nil
        browserFloating = false
        browserFloatDismissed = false
        browserForceRemoteFloat = false
        browserHostActive = false
        browserOpenedManually = false
        browserUsedInActiveRun = false
        browserHideWhenReturned = false
        browserState = nil
        browserFrames.reset()
    }

    func openNotification(_ notice: RunNotice) {
        guard endpoints.contains(where: { $0.id == notice.endpoint }) else {
            connectionError = "通知对应的控制层已移除。"
            return
        }
        if selectedEndpointID == notice.endpoint, let client = activeClient, !isConnecting {
            if selectedSessionID == notice.session && activeSessionDetail != nil { return }
            let revision = selectionRevision
            Task {
                guard revision == selectionRevision, client === activeClient else { return }
                await loadNotificationSession(notice, client: client)
            }
        } else {
            selectEndpoint(notice.endpoint, notification: notice)
        }
    }

    private func loadNotificationSession(_ notice: RunNotice, client: HarnessConnectClient) async {
        let revision = selectionRevision
        do {
            let list = try await client.listSessions()
            guard client === activeClient, revision == selectionRevision else { return }
            guard let target = notice.target(in: list, endpointID: selectedEndpointID),
                  projects.contains(where: { $0.id == target.projectId }) else {
                connectionError = "通知对应的会话或工作区已移除。"
                return
            }
            switchSession(to: "")
            selectedProjectID = target.projectId
            memories = []
            skills = []
            await reloadProjectScopedData(preferredSession: target.id, knownSessions: list)
        } catch {
            if client === activeClient, revision == selectionRevision { connectionError = error.localizedDescription }
        }
    }

    func selectEndpoint(_ id: String, notification: RunNotice? = nil) {
        guard selectedEndpointID != id || activeClient == nil || notification != nil else { return }
        connectionRevision += 1
        switchSession(to: "")
        lastSeenSeqByRun.removeAll()
        selectedEndpointID = id
        selectedProjectID = "default"
        selectedModelProfileID = ""
        evaluatorModelProfileID = evaluatorModels[id] ?? ""
        memories = []
        skills = []
        let revision = connectionRevision
        if let state = endpointStates[id], state.isConnected {
            mirrorStateToActive(state)
            if !state.projects.contains(where: { $0.id == selectedProjectID }) {
                selectedProjectID = state.projects.first?.id ?? "default"
            }
            Task {
                guard revision == connectionRevision else { return }
                if let notification, let client = state.client {
                    await loadNotificationSession(notification, client: client)
                } else {
                    await reloadProjectScopedData(knownSessions: state.sessions)
                }
            }
            return
        }
        activeClient = nil
        systemInfo = nil
        projects = []
        modelProfiles = []
        mcpServers = []
        sessions = []
        workers = []
        isConnecting = true
        Task {
            guard revision == connectionRevision else { return }
            await connectEndpoint(id, focus: true, notification: notification)
        }
    }

    /// 无感聚焦到任意已连接控制层上的某个项目（不断开其他控制层）。
    func focusProject(endpointID: String, projectID: String, session: String? = nil, create: Bool = false) {
        if endpointID == selectedEndpointID {
            selectProject(projectID, session: session, create: create)
            return
        }
        guard endpoints.contains(where: { $0.id == endpointID }) else { return }
        connectionRevision += 1
        switchSession(to: "")
        lastSeenSeqByRun.removeAll()
        selectedEndpointID = endpointID
        selectedProjectID = projectID
        selectedModelProfileID = ""
        evaluatorModelProfileID = evaluatorModels[endpointID] ?? ""
        memories = []
        skills = []
        let revision = selectionRevision
        if let state = endpointStates[endpointID], state.isConnected {
            mirrorStateToActive(state)
            Task {
                guard revision == selectionRevision else { return }
                await reloadProjectScopedData(preferredSession: session, create: create, knownSessions: state.sessions)
            }
        } else {
            activeClient = nil
            systemInfo = nil
            projects = []
            modelProfiles = []
            mcpServers = []
            sessions = []
            workers = []
            isConnecting = true
            let connRev = connectionRevision
            Task {
                guard connRev == connectionRevision else { return }
                await connectEndpoint(endpointID, focus: true)
                if connRev == connectionRevision && isConnected && selectedEndpointID == endpointID {
                    selectedProjectID = projectID
                    await reloadProjectScopedData(preferredSession: session, create: create)
                }
            }
        }
    }

    /// 无感聚焦到任意已连接控制层上的某个会话。
    func focusSession(endpointID: String, projectID: String, sessionID: String) {
        if endpointID == selectedEndpointID {
            if projectID != selectedProjectID || selectedSessionID.isEmpty {
                selectProject(projectID, session: sessionID)
            } else if sessionID != selectedSessionID {
                Task { await selectSession(sessionID) }
            }
        } else {
            focusProject(endpointID: endpointID, projectID: projectID, session: sessionID)
        }
    }

    /// 跳转到指定会话并同步解析其所属项目（用于跨项目待审批跳转等场景）。
    func focusSessionResolvingProject(_ sessionID: String) {
        guard !sessionID.isEmpty else { return }
        if let found = sessions.first(where: { $0.id == sessionID }), !found.projectId.isEmpty {
            focusSession(endpointID: selectedEndpointID, projectID: found.projectId, sessionID: sessionID)
        } else {
            Task { await selectSession(sessionID) }
        }
    }

    // MARK: - Endpoint Connection & Refresh

    func connectAllEndpoints() async {
        let list = endpoints
        await withTaskGroup(of: Void.self) { group in
            for ep in list {
                group.addTask { @MainActor in
                    await self.connectEndpoint(ep.id, focus: ep.id == self.selectedEndpointID && self.activeSessionDetail == nil)
                }
            }
        }
    }

    func connectEndpoint(
        _ id: String,
        focus: Bool = false,
        notification: RunNotice? = nil,
        restoring position: ClientPosition? = nil,
        recordSelection: Bool = true
    ) async {
        guard let ep = endpoint(for: id) else { return }
        let startConnRev = connectionRevision
        updateEndpointState(id) {
            $0.isConnecting = true
            $0.connectionError = nil
        }
        do {
            let client = endpointStates[id]?.client ?? HarnessConnectClient(baseURL: ep.baseURL)
            let info = try await client.getSystemInfo()
            async let projsTask = client.listProjects()
            async let profsTask = client.listModelProfiles()
            async let mcpsTask = client.listMcpServers()
            async let workersTask = client.listWorkers()
            async let sessTask = client.listSessions()

            let (projs, profs, mcps, nodes, sessList) = try await (projsTask, profsTask, mcpsTask, workersTask, sessTask)
            guard endpoints.contains(where: { $0.id == id }) else { return }
            updateEndpointState(id) {
                $0.client = client
                $0.systemInfo = info
                $0.projects = projs
                $0.modelProfiles = profs
                $0.mcpServers = mcps
                $0.workers = nodes
                $0.sessions = sessList
                $0.connectionError = nil
                $0.isConnecting = false
            }
            Task { await self.refreshReasoningCatalogs(endpointID: id) }
            Task { await self.refreshTransportConfig(for: id) }
            // Item 23: never let a slow endpoint connect returning late steal focus
            // after the user switched to another endpoint.
            if focus && startConnRev == connectionRevision && (selectedEndpointID == id || selectedEndpointID.isEmpty) {
                selectedEndpointID = id
                evaluatorModelProfileID = evaluatorModels[id] ?? ""
                if let state = endpointStates[id] {
                    mirrorStateToActive(state)
                }
                if let position {
                    selectedProjectID = position.projectId
                } else if !projs.contains(where: { $0.id == selectedProjectID }) {
                    selectedProjectID = projs.first?.id ?? "default"
                }
                Task { await self.refreshPendingInterrupts() }
                if let notification {
                    await loadNotificationSession(notification, client: client)
                } else {
                    await reloadProjectScopedData(preferredSession: position?.sessionId, knownSessions: sessList, recordSelection: recordSelection)
                }
            }
        } catch {
            guard endpoints.contains(where: { $0.id == id }) else { return }
            updateEndpointState(id) {
                $0.client = nil
                $0.systemInfo = nil
                $0.connectionError = error.localizedDescription
                $0.isConnecting = false
            }
        }
    }

    func connectToSelectedEndpoint(notification: RunNotice? = nil, restoring position: ClientPosition? = nil, recordSelection: Bool = true) async {
        await connectEndpoint(selectedEndpointID, focus: true, notification: notification, restoring: position, recordSelection: recordSelection)
    }

    func reloadCatalogData(notification: RunNotice? = nil, preferredSession: String? = nil, recordSelection: Bool = true) async {
        guard let client = activeClient else { return }
        let epID = selectedEndpointID
        do {
            async let projsTask = client.listProjects()
            async let profsTask = client.listModelProfiles()
            async let mcpsTask = client.listMcpServers()

            let (projs, profs, mcps) = try await (projsTask, profsTask, mcpsTask)
            guard client === activeClient else { return }
            updateEndpointState(epID) {
                $0.projects = projs
                $0.modelProfiles = profs
                $0.mcpServers = mcps
            }
            Task { await self.refreshReasoningCatalogs(endpointID: epID) }
            if !projs.contains(where: { $0.id == selectedProjectID }) {
                selectedProjectID = projs.first?.id ?? "default"
            }
            Task { await self.refreshPendingInterrupts() }
            await refreshWorkers(endpointID: epID)
            guard client === activeClient else { return }
            if let notification {
                await loadNotificationSession(notification, client: client)
            } else {
                await reloadProjectScopedData(preferredSession: preferredSession, recordSelection: recordSelection)
            }
        } catch {
            if client === activeClient { connectionError = error.localizedDescription }
        }
    }

    func refreshWorkers(endpointID: String? = nil) async {
        let epID = endpointID ?? selectedEndpointID
        guard let client = client(for: epID) else { return }
        do {
            async let info = client.getSystemInfo()
            let nodes = try await client.listWorkers()
            let system = try await info
            guard self.client(for: epID) === client else { return }
            updateEndpointState(epID) {
                $0.workers = nodes
                $0.systemInfo = system
            }
        } catch {
            if epID == selectedEndpointID && client === activeClient { connectionError = error.localizedDescription }
        }
    }

    private func loadSessions(_ client: HarnessConnectClient, known: [SessionSummaryDTO]?) async throws -> [SessionSummaryDTO] {
        if let known { return known }
        return try await client.listSessions()
    }

    // One catalog request supplies every workspace group in the sidebar.
    func reloadProjectScopedData(preferredSession: String? = nil, create: Bool = false, knownSessions: [SessionSummaryDTO]? = nil, recordSelection: Bool = true) async {
        guard let client = activeClient else { return }
        let pid = selectedProjectID
        let revision = selectionRevision
        func current() -> Bool {
            client === activeClient && pid == selectedProjectID && revision == selectionRevision
        }
        do {
            async let sessTask = loadSessions(client, known: knownSessions)
            async let memsTask = client.listMemories(projectID: pid)
            async let sksTask = client.listSkills(projectID: pid)
            var (list, memList, skList) = try await (sessTask, memsTask, sksTask)
            guard current() else { return }
            let first = list.first { $0.projectId == pid }
            var id = preferredSession ?? selectedSessionID
            if create || first == nil {
                let defaultChatOnly = supportsSessionState && SidebarCatalog.isDefaultProject(id: pid)
                let created = try await client.createSession(projectID: pid, title: "新会话", chatOnly: defaultChatOnly)
                guard current(), let summary = created.summary else { return }
                list.insert(summary, at: 0)
                id = summary.id
            } else if !list.contains(where: { $0.id == id && $0.projectId == pid }) {
                id = first?.id ?? ""
            }
            sessions = list
            updateEndpointState(selectedEndpointID) { $0.sessions = list }
            memories = memList
            skills = skList
            if id == selectedSessionID && (isRunningTurn || submitting) { return }
            await selectSession(id, recordSelection: recordSelection)
        } catch {
            if current() { connectionError = error.localizedDescription }
        }
    }

    func selectProject(_ projectID: String, session: String? = nil, create: Bool = false) {
        guard isConnected else { return }
        if selectedProjectID != projectID {
            switchSession(to: "")
            selectedProjectID = projectID
            memories = []
            skills = []
        }
        if selectedSessionID.isEmpty { selectionRevision += 1 }
        let revision = selectionRevision
        Task {
            guard revision == selectionRevision else { return }
            await reloadProjectScopedData(preferredSession: session, create: create)
        }
    }

    func createNewSession() {
        selectProject(selectedProjectID, create: true)
    }

    func createChatOnlySession() {
        guard let client = activeClient, isConnected else { return }
        let epID = selectedEndpointID
        let revision = selectionRevision
        Task {
            do {
                let created = try await client.createSession(
                    projectID: SidebarCatalog.defaultProjectID,
                    title: "新会话",
                    chatOnly: true
                )
                guard client === activeClient, selectedEndpointID == epID, revision == selectionRevision, let summary = created.summary else { return }
                // Item 24: update endpointStates[epID].sessions as the single source of truth.
                updateEndpointState(epID) { state in
                    state.sessions.removeAll { $0.id == summary.id }
                    state.sessions.insert(summary, at: 0)
                }
                selectedProjectID = summary.projectId
                sessions = endpointStates[epID]?.sessions ?? [summary]
                await selectSession(summary.id)
            } catch {
                if client === activeClient { connectionError = error.localizedDescription }
            }
        }
    }

    /// S10: Bind an idle chat-only session to a project, switch projects, or switch back to chat-only,
    /// preserving conversation history.
    func bindCurrentSession(toProjectID projectID: String?, chatOnly: Bool) {
        guard let client = activeClient, !selectedSessionID.isEmpty else { return }
        guard !isRunningTurn && !submitting else {
            connectionError = "任务运行中，请在当前任务结束后再绑定或切换项目。"
            return
        }
        let epID = selectedEndpointID
        let sid = selectedSessionID
        let rev = selectionRevision
        let targetPID = chatOnly ? SidebarCatalog.defaultProjectID : (projectID ?? SidebarCatalog.defaultProjectID)
        Task {
            do {
                let summary = try await client.updateSession(
                    UpdateSessionRequestDTO(
                        sessionId: sid,
                        projectId: targetPID,
                        chatOnly: chatOnly
                    )
                )
                if self.client(for: epID) === client {
                    applyUpdatedSessionSummary(summary, endpointID: epID)
                }
                guard client === activeClient, selectedEndpointID == epID, selectedSessionID == sid, selectionRevision == rev else { return }
                selectedProjectID = summary.projectId
                let refreshed = try await client.getSession(sessionID: sid)
                let list = try? await client.listSessions()
                let mems = chatOnly ? [] : ((try? await client.listMemories(projectID: summary.projectId)) ?? [])
                let sks = chatOnly ? [] : ((try? await client.listSkills(projectID: summary.projectId)) ?? [])
                guard client === activeClient, selectedEndpointID == epID, selectedSessionID == sid, selectionRevision == rev else { return }
                activeSessionDetail = refreshed
                applyServerSessionState(refreshed.summary)
                if let list {
                    updateEndpointState(epID) { $0.sessions = list }
                    sessions = list
                }
                memories = mems
                skills = sks
                if chatOnly {
                    composerNotice = "已切换为纯聊天模式（保留对话历史，不载入工具、仓库与项目资源）"
                } else {
                    let pname = projects.first(where: { $0.id == summary.projectId })?.name ?? summary.projectId
                    composerNotice = "当前会话已绑定项目「\(pname)」（已保留对话历史）"
                }
            } catch {
                if client === activeClient, selectedEndpointID == epID, selectedSessionID == sid, selectionRevision == rev {
                    connectionError = error.localizedDescription
                }
            }
        }
    }

    /// S12: Rename a session manually (locks manual_title so auto-title never overwrites it).
    func renameSession(_ id: String, title: String, endpointID: String? = nil) {
        let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
        let epID = endpointID ?? selectedEndpointID
        guard !trimmed.isEmpty, let client = client(for: epID) else { return }
        Task {
            do {
                let summary = try await client.updateSession(
                    UpdateSessionRequestDTO(sessionId: id, title: trimmed, manualTitle: true)
                )
                guard self.client(for: epID) === client else { return }
                applyUpdatedSessionSummary(summary, endpointID: epID)
            } catch {
                if epID == selectedEndpointID && client === activeClient { connectionError = error.localizedDescription }
            }
        }
    }

    /// S12: Duplicate a session into an independent copy (preserving history & usable refs, excluding active runs & grants).
    func duplicateSession(_ id: String, endpointID: String? = nil) {
        let epID = endpointID ?? selectedEndpointID
        guard let client = client(for: epID) else { return }
        Task {
            do {
                let duplicated = try await client.duplicateSession(sessionID: id)
                guard self.client(for: epID) === client, let summary = duplicated.summary else { return }
                updateEndpointState(epID) {
                    $0.sessions.removeAll { $0.id == summary.id }
                    $0.sessions.insert(summary, at: 0)
                }
                if epID == selectedEndpointID {
                    if selectedProjectID != summary.projectId {
                        selectedProjectID = summary.projectId
                        memories = summary.chatOnly ? [] : ((try? await client.listMemories(projectID: summary.projectId)) ?? [])
                        skills = summary.chatOnly ? [] : ((try? await client.listSkills(projectID: summary.projectId)) ?? [])
                    }
                    await selectSession(summary.id)
                    composerNotice = "已复制会话「\(summary.title)」（已排除活跃任务与临时授权）"
                } else {
                    focusProject(endpointID: epID, projectID: summary.projectId, session: summary.id)
                }
            } catch {
                if epID == selectedEndpointID && client === activeClient { connectionError = error.localizedDescription }
            }
        }
    }

    func deleteSession(_ id: String, endpointID: String? = nil) {
        let epID = endpointID ?? selectedEndpointID
        guard let client = client(for: epID) else { return }
        Task {
            do {
                try await client.deleteSession(sessionID: id)
                guard self.client(for: epID) === client else { return }
                let key = DraftKey(endpoint: epID, session: id)
                drafts[key] = nil
                timelines[key] = nil
                if key == draftKey { turnTimeline = TurnTimeline() }
                if epID == selectedEndpointID {
                    await reloadProjectScopedData()
                } else if let list = try? await client.listSessions() {
                    updateEndpointState(epID) { $0.sessions = list }
                }
            } catch {
                if epID == selectedEndpointID && client === activeClient { connectionError = error.localizedDescription }
            }
        }
    }

    func selectSession(_ sessionID: String, recordSelection: Bool = true) async {
        guard let client = activeClient, !sessionID.isEmpty else { return }
        switchSession(to: sessionID)
        loadingSession = true
        let revision = selectionRevision
        defer { if selectionRevision == revision { loadingSession = false } }
        do {
            let detail = try await client.getSession(sessionID: sessionID)
            guard revision == selectionRevision else { return }
            if let summary = detail.summary, !summary.projectId.isEmpty, summary.projectId != selectedProjectID {
                selectedProjectID = summary.projectId
                let mems = summary.chatOnly ? [] : ((try? await client.listMemories(projectID: summary.projectId)) ?? [])
                let sks = summary.chatOnly ? [] : ((try? await client.listSkills(projectID: summary.projectId)) ?? [])
                guard client === activeClient, revision == selectionRevision else { return }
                memories = mems
                skills = sks
            }
            await restoreSessionPreferences(client, sessionID: sessionID, revision: revision)
            guard client === activeClient, selectionRevision == revision else { return }
            activeSessionDetail = detail
            if recordSelection, let summary = detail.summary { remember(summary, on: client) }
            pendingInterrupts = detail.pendingInterrupts
            applyServerSessionState(detail.summary)
            runStatus = detail.summary?.lastRunStatus ?? .unspecified
            pauseReason = detail.summary?.lastPauseReason ?? .unspecified
            pauseDetail = detail.summary?.lastPauseDetail ?? ""
            if let activeRun = detail.summary?.activeRunId, !activeRun.isEmpty {
                followRun(activeRun, status: runStatus)
            }
            if let st = try? await client.getBrowserState(sessionID: sessionID),
               revision == selectionRevision, sessionID == selectedSessionID {
                applyBrowserState(st, activateIfActive: st.active)
            }
        } catch {
            if revision == selectionRevision { connectionError = error.localizedDescription }
        }
    }

    // MARK: - Turn Execution & after_seq Real-Time Event Streaming

    @Published private(set) var backgroundTasks: [BackgroundTaskDTO] = []
    func loadBackgroundTasks() async {
        guard let client = activeClient, !isChatOnly, !selectedSessionID.isEmpty else { return }
        let sid = selectedSessionID
        let previous = backgroundTasks
        guard let tasks = try? await client.backgroundTasks(sessionID: sid),
              client === activeClient, sid == selectedSessionID else { return }
        let changed = backgroundTasks.filter { !previous.contains($0) }
        backgroundTasks = changed + tasks.filter { task in !changed.contains { $0.id == task.id } }
    }

    func cancelTask(_ task: BackgroundTaskDTO) async {
        guard task.sessionId == selectedSessionID else { return }
        do { try await activeClient?.cancelTask(task) }
        catch { connectionError = error.localizedDescription }
    }

    func resumeTask(_ task: BackgroundTaskDTO, prompt: String) {
        guard task.sessionId == selectedSessionID, !isChatOnly else { return }
        if task.kind == "acp",
           let raw = task.requestJson?.data(using: .utf8),
           let obj = try? JSONSerialization.jsonObject(with: raw) as? [String: Any],
           let agent = obj["agent"] as? String, !agent.isEmpty,
           let acpSid = (obj["acp_session_id"] as? String) ?? (obj["session_id"] as? String), !acpSid.isEmpty
        {
            submitTurn(
                text: "请调用 delegate_agent 继续外部智能体会话（agent=\"\(agent)\", session_id=\"\(acpSid)\"），追加要求为\n\(prompt)",
                attachments: []
            )
            return
        }
        submitTurn(text: "请调用 subagent 继续子任务 agent_id=\(task.id)，追加要求为\n\(prompt)", attachments: [])
    }

    func sendTurn() {
        guard canSend else { return }
        let draft = currentDraft
        submitTurn(text: draft.text.trimmingCharacters(in: .whitespacesAndNewlines), attachments: draft.attachments, draft: draft)
    }

    /// Resumes a paused or user-stopped session without appending a new user message.
    func continueRun() {
        guard canContinueRun, let client = activeClient else { return }
        submitting = true
        let revision = selectionRevision
        compactResult = nil
        connectionError = nil
        composerNotice = nil

        var target: ComputeTargetDTO?
        if !targetWorkerID.isEmpty {
            target = ComputeTargetDTO(workerId: targetWorkerID)
        }

        var req = SubmitTurnRequestDTO(
            projectId: selectedProjectID,
            sessionId: selectedSessionID,
            userInput: nil,
            target: target,
            workspaceOverride: nil,
            mainModelProfileId: selectedModelProfileID.isEmpty ? nil : selectedModelProfileID,
            mainReasoningEffort: validatedSessionEffort?.enumValue,
            mainReasoningLevel: validatedSessionEffort?.providerValue,
            evaluatorModelProfileId: evaluatorModelProfileID.isEmpty ? nil : evaluatorModelProfileID,
            auxiliaryModelProfileId: auxiliaryID.isEmpty ? nil : auxiliaryID,
            lightweightModelProfileId: compressionID.isEmpty ? nil : compressionID,
            policyOverride: currentPolicy(),
            policyOverrideFields: currentPolicyFields
        )
        req.continueRun = true
        req.mainPriority = priorityOverride
        req.clientRequestId = UUID().uuidString
        applyTurnSkillSelection(to: &req)
        let key = draftKey

        Task {
            do {
                let res = try await client.submitTurn(req)
                trackResult(RunNotice(endpoint: key.endpoint, session: key.session, run: res.runId), client: client)
                guard selectionRevision == revision else { return }
                submitting = false
                followRun(res.runId, status: res.status ?? .queued)
                if let idx = sessions.firstIndex(where: { $0.id == res.sessionId }) {
                    sessions[idx].activeRunId = activeRunID
                }
            } catch {
                guard selectionRevision == revision else { return }
                submitting = false
                connectionError = error.localizedDescription
            }
        }
    }

    private func followRun(_ id: String, status: RunStatusDTO) {
        guard !id.isEmpty, id != activeRunID else { return }
        if !compactRunID.isEmpty && id != compactRunID {
            compactRunID = ""
            compactStartedAt = nil
        }
        activeRunID = id
        runStatus = status
        runStatusDetail = status == .running ? TurnPhase.thinking.label(round: 0, maxRounds: 0) : status.badgeText
        pauseReason = .unspecified
        pauseDetail = ""
        goalUnverifiedReason = ""
        runRound = 0
        runMaxRounds = 0
        runStartedAt = Date()
        runEndedAt = nil
        liveDraft = nil
        compactResult = nil
        lastSeenSeqByRun[id] = 0
        startStreamingRun(runID: id)
        refreshQueue()
    }

    private func submitTurn(text prompt: String, attachments images: [ComposerAttachment], draft: ComposerDraft? = nil) {
        guard let client = activeClient, !submitting, activeSessionDetail != nil else { return }
        if !images.isEmpty, let profile = selectedModelProfile, !profile.acceptsImages {
            connectionError = "当前模型 \(profile.model) 不支持图片输入：请切换到支持图片的模型后再发送"
            return
        }
        if let summary = activeSessionDetail?.summary { remember(summary, on: client) }
        saveSessionPreferences()
        let key = draftKey
        let previousRun = activeRunID
        compactResult = nil
        submitting = true
        let revision = selectionRevision
        if draft != nil { currentDraft = ComposerDraft() }
        connectionError = nil

        var blocks: [ContentBlockDTO] = []
        if !prompt.isEmpty || images.isEmpty { blocks.append(.textBlock(prompt)) }
        for image in images {
            blocks.append(.imageBlock(ImageRefDTO(
                mimeType: image.mimeType, inlineBytes: image.data,
                width: Int32(image.width), height: Int32(image.height), filename: image.filename
            )))
        }
        let userMsg = ChatMessageDTO(role: "user", blocks: blocks)
        if previousRun.isEmpty { activeSessionDetail?.messages.append(userMsg) }

        var target: ComputeTargetDTO?
        if !targetWorkerID.isEmpty {
            target = ComputeTargetDTO(workerId: targetWorkerID)
        }

        let policy = currentPolicy()

        var req = SubmitTurnRequestDTO(
            projectId: selectedProjectID,
            sessionId: selectedSessionID,
            userInput: userMsg,
            target: target,
            workspaceOverride: nil,
            mainModelProfileId: selectedModelProfileID.isEmpty ? nil : selectedModelProfileID,
            mainReasoningEffort: validatedSessionEffort?.enumValue,
            mainReasoningLevel: validatedSessionEffort?.providerValue,
            evaluatorModelProfileId: evaluatorModelProfileID.isEmpty ? nil : evaluatorModelProfileID,
            auxiliaryModelProfileId: auxiliaryID.isEmpty ? nil : auxiliaryID,
            lightweightModelProfileId: compressionID.isEmpty ? nil : compressionID,
            policyOverride: policy,
            policyOverrideFields: currentPolicyFields
        )
        req.mainPriority = priorityOverride
        req.clientRequestId = UUID().uuidString
        applyTurnSkillSelection(to: &req)

        let pendingState = pendingSessionStateTasks[key]?.task
        Task {
            do {
                if let pendingState {
                    try await pendingState.value
                    guard revision == selectionRevision else { return }
                }
                let res = try await client.submitTurn(req)
                trackResult(RunNotice(endpoint: key.endpoint, session: key.session, run: res.runId), client: client)
                // A queued response may be waiting for another turn or simply for
                // a worker. Follow the owner so its stream and approvals stay live.
                let sync = supportsSessionQueue && (res.status == .queued || !previousRun.isEmpty)
                let ownerBeforeRefresh = activeRunID
                let detail = sync ? try? await client.getSession(sessionID: res.sessionId) : nil
                guard revision == selectionRevision else { return }
                submitting = false
                // A newer stream may have taken over while GetSession was in flight.
                if ownerBeforeRefresh != activeRunID && !activeRunID.isEmpty {
                    refreshQueue()
                    return
                }
                if let detail {
                    let owner = detail.summary?.activeRunId ?? ""
                    if owner == activeRunID && !owner.isEmpty {
                        refreshQueue()
                        return
                    }
                    activeSessionDetail = detail
                    pendingInterrupts = detail.pendingInterrupts
                    if owner.isEmpty {
                        streamTask?.cancel()
                        compactRunID = ""
                        compactStartedAt = nil
                        activeRunID = ""
                        liveDraft = nil
                        runStatus = detail.summary?.lastRunStatus ?? .completed
                        pauseReason = detail.summary?.lastPauseReason ?? .unspecified
                        pauseDetail = detail.summary?.lastPauseDetail ?? ""
                        goalUnverifiedReason = detail.summary?.lastGoalUnverifiedReason ?? ""
                        refreshQueue()
                    } else {
                        followRun(owner, status: detail.summary?.lastRunStatus ?? .queued)
                    }
                } else if !previousRun.isEmpty && activeRunID == previousRun {
                    refreshQueue()
                } else {
                    activeSessionDetail?.todos = []
                    followRun(res.runId, status: res.status ?? .queued)
                }
                if let idx = sessions.firstIndex(where: { $0.id == res.sessionId }) {
                    sessions[idx].activeRunId = activeRunID
                }
            } catch {
                if let draft {
                    if key == draftKey {
                        currentDraft = currentDraft.restoring(draft)
                    } else {
                        drafts[key] = (drafts[key] ?? ComposerDraft()).restoring(draft)
                    }
                }
                guard selectionRevision == revision else { return }
                submitting = false
                activeSessionDetail?.messages.removeAll { $0.id == userMsg.id }
                connectionError = error.localizedDescription
            }
        }
    }

    private func trackResult(_ notice: RunNotice, client: HarnessConnectClient) {
        guard endpoints.contains(where: { $0.id == notice.endpoint }) else { return }
        notifications.track(notice, client: client) { [weak self] in
            guard let self else { return false }
            return selectedEndpointID == notice.endpoint && selectedSessionID == notice.session &&
                activeRunID == notice.run && !runStatus.isTerminal && streamTask?.isCancelled == false
        }
    }

    private func startStreamingRun(runID: String) {
        guard let client = activeClient else { return }
        streamTask?.cancel()
        let revision = selectionRevision
        let sessionID = selectedSessionID
        let notice = RunNotice(endpoint: selectedEndpointID, session: sessionID, run: runID)
        trackResult(notice, client: client)

        streamTask = Task {
            var consecutiveFailures = 0
            var receivedRealEvent = false
            while true {
                if Task.isCancelled || selectionRevision != revision || activeRunID != runID { return }
                let resumeSeq = lastSeenSeqByRun[runID] ?? 0
                var sawTerminal = false
                var streamError: Error?
                do {
                    for try await ev in client.subscribeRunEvents(runID: runID, afterSeq: resumeSeq) {
                        if Task.isCancelled { return }
                        if RunStreamSupport.isKeepalive(ev) { continue }
                        receivedRealEvent = true
                        applyRunEvent(ev)
                        if RunStreamSupport.isTerminalEvent(ev) {
                            sawTerminal = true
                            notifications.finish(notice, status: runStatus)
                        }
                    }
                } catch {
                    streamError = error
                }
                if let streamError {
                    var f = ClientDiag.errorFields(streamError)
                    f["run_id"] = runID
                    f["session_id"] = sessionID
                    f["resume_seq"] = resumeSeq
                    f["consecutive_failures"] = consecutiveFailures
                    ClientDiag.log("run_stream_interrupted", fields: f)
                }
                if Task.isCancelled || selectionRevision != revision || activeRunID != runID { return }
                if let streamError, RunStreamSupport.isCancellation(streamError) { return }

                if sawTerminal {
                    await finishStreamingRun(runID: runID, client: client, revision: revision, sessionID: sessionID)
                    return
                }

                // The stream ended (cleanly or with a timeout / transient network error) before a terminal
                // event arrived. Ask the control plane whether the run is actually over.
                if receivedRealEvent {
                    consecutiveFailures = 0
                    receivedRealEvent = false
                }
                let outcome = await checkRunOutcome(notice: notice, client: client)
                if Task.isCancelled || selectionRevision != revision || activeRunID != runID { return }
                if case .finished(let status) = outcome {
                    if !runStatus.isTerminal { runStatus = status }
                    await finishStreamingRun(runID: runID, client: client, revision: revision, sessionID: sessionID, recovering: true)
                    return
                }

                // Still running (e.g. long silent context compaction): resubscribe from lastSeenSeq with backoff.
                let delay = RunStreamSupport.reconnectDelay(consecutiveFailures: consecutiveFailures)
                ClientDiag.log("run_stream_resubscribe", fields: [
                    "run_id": runID, "session_id": sessionID, "resume_seq": lastSeenSeqByRun[runID] ?? 0,
                    "consecutive_failures": consecutiveFailures, "delay_ms": Int(delay),
                    "run_status": runStatus.rawValue,
                ])
                consecutiveFailures += 1
                try? await Task.sleep(nanoseconds: UInt64(delay * 1_000_000_000))
            }
        }
    }

    /// Reloads the session summary and decides whether runID is still active on the control plane.
    private func checkRunOutcome(notice: RunNotice, client: HarnessConnectClient) async -> RunStreamSupport.RunOutcome {
        let runID = notice.run
        let sessionID = notice.session
        var outcome: RunStreamSupport.RunOutcome = .unknown
        if !sessionID.isEmpty, let detail = try? await client.getSession(sessionID: sessionID) {
            if !Task.isCancelled, client === activeClient, sessionID == selectedSessionID,
               runID == activeRunID, detail.summary?.activeRunId == runID {
                pendingInterrupts = detail.pendingInterrupts
            }
            outcome = RunStreamSupport.outcome(runID: runID, summary: detail.summary)
        }
        // A later queued turn can own the session summary. Only the specific run
        // record can confirm a notification when we missed the terminal frame.
        if let rec = try? await client.getRun(runID: runID), rec.status.isTerminal {
            if !Task.isCancelled, rec.runId == runID, rec.sessionId == sessionID {
                if activeRunID == runID, client === activeClient, sessionID == selectedSessionID,
                   rec.startedAtUnixMs > 0, rec.finishedAtUnixMs >= rec.startedAtUnixMs {
                    if compactRunID != runID { runStartedAt = Date(timeIntervalSince1970: Double(rec.startedAtUnixMs) / 1000) }
                    runEndedAt = Date(timeIntervalSince1970: Double(rec.finishedAtUnixMs) / 1000)
                }
                notifications.finish(notice, status: rec.status)
            }
            return .finished(rec.status)
        }
        return outcome
    }

    /// Stream reached the end of the run: reload session state and report compaction result.
    private func finishStreamingRun(
        runID: String, client: HarnessConnectClient, revision: Int, sessionID: String, recovering: Bool = false
    ) async {
        let ended = runEndedAt ?? Date()
        let wasCompactRun = compactRunID == runID
        if runEndedAt == nil { runEndedAt = ended }
        let refreshed = try? await client.getSession(sessionID: sessionID)
        guard !Task.isCancelled, selectionRevision == revision, activeRunID == runID else { return }
        // After a disconnect the stream may have missed the final message as well
        // as the terminal event. Never attribute its time to the next queued turn.
        if recovering, !wasCompactRun, let start = runStartedAt {
            let owner = refreshed?.summary?.activeRunId ?? ""
            let messages = owner.isEmpty || owner == runID ? refreshed?.messages : nil
            if let lastID = TurnTimeline.latestReplyID(in: messages ?? activeSessionDetail?.messages ?? []) {
                turnTimeline.finish(messageID: lastID, from: start, to: ended)
            }
        }
        let list = try? await client.listSessions()
        let mems = try? await client.listMemories(projectID: selectedProjectID)
        guard !Task.isCancelled, selectionRevision == revision, activeRunID == runID else { return }
        let beforeCompact = wasCompactRun ? activeSessionDetail?.messages ?? [] : []
        if let refreshed {
            activeSessionDetail = refreshed
            pendingInterrupts = refreshed.pendingInterrupts
            applyServerSessionState(refreshed.summary)
            if let last = refreshed.summary?.lastRunStatus, last.isTerminal,
               !runStatus.isTerminal || (runStatus == .completed && last != .completed) {
                runStatus = last
            }
            if let summary = refreshed.summary {
                pauseReason = summary.lastPauseReason
                pauseDetail = summary.lastPauseDetail
            }
        }
        if let list { sessions = list }
        if let mems { memories = mems }
        self.liveDraft = nil
        if !runStatus.isTerminal {
            self.runStatus = .completed
        }
        if compactRunID == runID, let started = compactStartedAt {
            compactRunID = ""
            compactStartedAt = nil
            if runStatus == .failed || runStatus == .cancelled || runStatus == .failedWorkerLost {
                compactResult = runStatus == .cancelled ? "压缩上下文已中止" : "压缩上下文失败"
            } else {
                let receipt = "上下文压缩完成（\(Self.durationText(since: started, to: ended))）"
                if !turnTimeline.compact(before: beforeCompact, after: refreshed?.messages ?? [], receipt: receipt) {
                    compactResult = receipt
                }
            }
        }
        self.activeRunID = ""
        handleBrowserOnRunEnded()
        // S12 / 39: Asynchronous model-summarized auto-title only once per session (never re-trigger on turns 2..N or stale runs).
        if runStatus == .completed && !wasCompactRun && supportsSessionState,
           let summary = refreshed?.summary, !summary.manualTitle, !summary.autoTitled,
           (summary.activeRunId.isEmpty || summary.activeRunId == runID),
           !(refreshed?.messages.isEmpty ?? true) {
            let auxID = auxiliaryID
            let mainID = selectedModelProfileID
            Task {
                guard let resp = try? await client.generateSessionTitle(
                    sessionID: sessionID,
                    runID: runID,
                    auxiliaryModelProfileID: auxID,
                    mainModelProfileID: mainID,
                    force: false
                ), client === activeClient else { return }
                if let updatedSummary = resp.summary {
                    applyUpdatedSessionSummary(updatedSummary)
                }
                if let usageRec = resp.usageRecord, activeSessionDetail?.summary?.id == sessionID {
                    if !(activeSessionDetail?.usageRecords.contains(where: { $0.id == usageRec.id }) ?? false) {
                        activeSessionDetail?.usageRecords.append(usageRec)
                    }
                }
                if activeSessionDetail?.summary?.id == sessionID,
                   let latest = try? await client.getSession(sessionID: sessionID),
                   client === activeClient, selectedSessionID == sessionID {
                    activeSessionDetail?.activityLogs = latest.activityLogs
                    activeSessionDetail?.usageRecords = latest.usageRecords
                }
            }
        }
        if let summary = refreshed?.summary, !summary.activeRunId.isEmpty, summary.activeRunId != runID {
            followRun(summary.activeRunId, status: summary.lastRunStatus)
        } else {
            refreshQueue()
        }
    }

    private func applyRunEvent(_ ev: RunEventDTO) {
        // Keepalive frames (seq == 0, no payload) are ignored: never move the cursor or touch UI state.
        if RunStreamSupport.isKeepalive(ev) { return }
        let cursorKey = ev.runId.isEmpty ? activeRunID : ev.runId
        let cursor = lastSeenSeqByRun[cursorKey] ?? 0
        if ev.seq > 0, ev.seq <= cursor { return }
        lastSeenSeqByRun[cursorKey] = RunStreamSupport.advanceSeq(cursor, with: ev)
        ClientDiag.logRunEvent(ev)

        // Reopening a running session replays the stream from its first event.
        let terminal = RunStreamSupport.isTerminalEvent(ev)
        if cursor == 0, compactStartedAt == nil, ev.timestampUnixMs > 0, !terminal {
            runStartedAt = Date(timeIntervalSince1970: Double(ev.timestampUnixMs) / 1000)
        }
        // Stop the clock at the first terminal frame, not when the server closes
        // the stream or the session and sidebar refreshes finish.
        if terminal, runEndedAt == nil {
            let ended = ev.timestampUnixMs > 0 ? Date(timeIntervalSince1970: Double(ev.timestampUnixMs) / 1000) : Date()
            runEndedAt = ended
            if compactStartedAt == nil, let start = runStartedAt,
               let lastID = TurnTimeline.latestReplyID(in: activeSessionDetail?.messages ?? []) {
                turnTimeline.finish(messageID: lastID, from: start, to: ended)
            }
        }

        if let discovery = ev.mcpDiscovery { activeSessionDetail?.mcpDiscovery = discovery }
        if let sb = ev.sandboxStatus { activeSessionDetail?.sandboxStatus = sb }
        if let sc = ev.statusChanged {
            runStatus = sc.status
            if sc.status == .cancelled {
                pauseReason = .userStopped
                pauseDetail = sc.detail ?? "已由用户停止，可继续执行"
            }
            if sc.status == .running, sc.detail == "正在压缩上下文…", runRound == 0, compactStartedAt == nil {
                // A session opened mid-compaction follows the existing run via replay.
                compactRunID = activeRunID
                compactStartedAt = runStartedAt ?? Date()
            }
            if let r = sc.round, r > 0 { runRound = r }
            if let mr = sc.maxRounds { runMaxRounds = max(0, mr) }
            if runStartedAt == nil && !sc.status.isTerminal && compactStartedAt == nil { runStartedAt = Date() }
            if sc.status.isTerminal { liveDraft = nil }
        }
        if runStatus == .running, let phase = TurnPhase.change(for: ev) {
            let label = phase.label(round: runRound, maxRounds: runMaxRounds)
            if runStatusDetail != label { runStatusDetail = label }
        } else if let sc = ev.statusChanged {
            runStatusDetail = sc.detail ?? sc.status.badgeText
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

        if let cp = ev.checkpointCreated {
            activeSessionDetail?.checkpointCount += 1
            if !checkpoints.contains(where: { $0.id == cp.id }) {
                checkpoints.insert(cp, at: 0)
            }
        }

        if let bs = ev.browserState {
            browserUsedInActiveRun = true
            applyBrowserState(bs, activateIfActive: true)
        }

        if let usage = ev.usageRecorded {
            if !(activeSessionDetail?.usageRecords.contains(where: { !usage.id.isEmpty && $0.id == usage.id }) ?? false) {
                activeSessionDetail?.usageRecords.append(usage)
            }
        }

        if let task = ev.taskUpdated, task.sessionId == selectedSessionID {
            backgroundTasks.removeAll { $0.id == task.id }
            backgroundTasks.insert(task, at: 0)
        }
        if let activity = ev.activityLogged {
            if !(activeSessionDetail?.activityLogs.contains(where: { !activity.id.isEmpty && $0.id == activity.id }) ?? false) {
                activeSessionDetail?.activityLogs.append(activity)
            }
        }

        if let raised = ev.interruptRaised {
            if !pendingInterrupts.contains(where: { $0.interruptId == raised.interruptId }) {
                pendingInterrupts.append(raised)
            }
            if !allPendingInterrupts.contains(where: { $0.interruptId == raised.interruptId }) {
                allPendingInterrupts.append(raised)
            }
            runStatus = .waitingApproval
            runStatusDetail = runStatus.badgeText
            if raised.isBrowserTakeover || raised.isBrowserPayment {
                browserUsedInActiveRun = true
                browserHostActive = true
                browserFloatDismissed = false
                if raised.isBrowserTakeover {
                    browserForceRemoteFloat = false
                }
                refreshBrowserHost(animated: true)
                if browserState == nil || (raised.isBrowserTakeover && browserState?.controller != .user),
                   let client = activeClient, !selectedSessionID.isEmpty {
                    let sid = selectedSessionID
                    Task {
                        if let st = try? await client.getBrowserState(sessionID: sid),
                           client === activeClient, sid == selectedSessionID {
                            applyBrowserState(st, activateIfActive: st.active)
                        }
                    }
                }
            }
        }

        if let resolved = ev.interruptResolved {
            let wasBrowserInterrupt = pendingInterrupts.contains {
                $0.interruptId == resolved.interruptId && ($0.isBrowserTakeover || $0.isBrowserPayment)
            }
            pendingInterrupts.removeAll { $0.interruptId == resolved.interruptId }
            allPendingInterrupts.removeAll { $0.interruptId == resolved.interruptId }
            if wasBrowserInterrupt && !browserNeedsIntervention {
                browserFloatDismissed = false
                browserForceRemoteFloat = false
            }
            if [.allowForSession, .allowPrefixSession, .allowPrefixRule].contains(resolved.decision) {
                Task { await refreshActiveSessionGrantsAndProject() }
            }
        }

        if let failed = ev.runFailed {
            runStatus = .failed
            runStatusDetail = failed.message ?? "执行失败"
            if compactStartedAt == nil { connectionError = failed.message }
            liveDraft = nil
        }

        if let paused = ev.runPaused {
            runStatus = .paused
            pauseReason = paused.reason ?? .unspecified
            let detail = paused.detail ?? pauseReason.defaultDisplayText
            pauseDetail = detail
            runStatusDetail = detail.isEmpty ? "已暂停" : detail
            if let gu = paused.goalUnverifiedReason, !gu.isEmpty {
                goalUnverifiedReason = gu
            }
            if let gs = paused.goalStatus, gs != .unspecified {
                goalStatus = gs
            }
            liveDraft = nil
        }

        if let completed = ev.runCompleted {
            runStatus = .completed
            pauseReason = .unspecified
            pauseDetail = ""
            if let gs = completed.goalStatus, gs != .unspecified {
                goalStatus = gs
                if gs == .met { goalUnverifiedReason = "" }
            }
            if let gu = completed.goalUnverifiedReason, !gu.isEmpty {
                goalUnverifiedReason = gu
                runStatusDetail = gu
            } else {
                runStatusDetail = "已完成"
            }
            liveDraft = nil
        }
    }

    func refreshPendingInterrupts() async {
        guard let client = activeClient else { return }
        if let list = try? await client.listPendingInterrupts() {
            guard client === activeClient else { return }
            self.allPendingInterrupts = list
        }
    }

    private func refreshActiveSessionGrantsAndProject() async {
        guard let client = activeClient else { return }
        let sid = selectedSessionID
        if !sid.isEmpty, let detail = try? await client.getSession(sessionID: sid), client === activeClient, sid == selectedSessionID {
            activeSessionDetail?.sessionGrants = detail.sessionGrants
            if let sb = detail.sandboxStatus { activeSessionDetail?.sandboxStatus = sb }
        }
        if let projs = try? await client.listProjects(), client === activeClient {
            projects = projs
        }
        await refreshPendingInterrupts()
    }

    func resolveInterrupt(
        _ req: InterruptRequestDTO,
        decision: InterruptDecisionDTO,
        prefix: String? = nil,
        feedback: String? = nil
    ) {
        guard let client = activeClient else { return }
        let trimmedFeedback = feedback?.trimmingCharacters(in: .whitespacesAndNewlines)
        let res = InterruptResolutionDTO(
            interruptId: req.interruptId,
            runId: req.runId,
            decision: decision,
            allowedPrefix: prefix,
            feedback: (trimmedFeedback?.isEmpty == false) ? trimmedFeedback : nil
        )
        // Keep the card until the worker confirms via interruptResolved.
        Task {
            do {
                try await client.resolveInterrupt(res)
                if [.allowForSession, .allowPrefixSession, .allowPrefixRule].contains(decision) {
                    await refreshActiveSessionGrantsAndProject()
                } else {
                    await refreshPendingInterrupts()
                }
            } catch {
                if client === activeClient && req.runId == activeRunID { connectionError = error.localizedDescription }
            }
        }
    }

    func revokeSessionGrant(_ grantID: String? = nil, revokeAll: Bool = false) {
        guard let client = activeClient, !selectedSessionID.isEmpty else { return }
        let sid = selectedSessionID
        Task {
            do {
                let remaining = try await client.revokeSessionGrant(
                    sessionID: sid,
                    grantID: grantID ?? "",
                    revokeAll: revokeAll
                )
                guard client === activeClient, sid == selectedSessionID else { return }
                activeSessionDetail?.sessionGrants = remaining
            } catch {
                if client === activeClient { connectionError = error.localizedDescription }
            }
        }
    }

    func retryMcpServer(_ serverID: String) {
        guard let client = activeClient, !activeRunID.isEmpty else { return }
        let rid = activeRunID
        Task {
            do {
                try await client.retryMcpServer(runID: rid, serverID: serverID)
            } catch {
                if client === activeClient && rid == activeRunID { connectionError = error.localizedDescription }
            }
        }
    }

    func stopActiveRun() {
        guard let client = activeClient, !activeRunID.isEmpty else { return }
        let rid = activeRunID
        Task {
            do {
                try await client.cancelRun(runID: rid)
            } catch {
                if client === activeClient && rid == activeRunID { connectionError = error.localizedDescription }
            }
        }
    }

    // MARK: - Catalog Mutations

    // A separate Settings window can configure any simultaneously connected control plane.
    private func settingsClient(for endpointID: String) throws -> HarnessConnectClient {
        guard let client = client(for: endpointID) else {
            throw URLError(.notConnectedToInternet)
        }
        return client
    }

    func testModel(_ id: String, endpointID: String) async throws {
        let client = try settingsClient(for: endpointID)
        try await client.testModel(id)
        guard self.client(for: endpointID) === client else { throw CancellationError() }
    }

    func listProviderModels(_ source: ModelCatalog.Source, endpointID: String) async throws -> [CatalogModel] {
        let client = try settingsClient(for: endpointID)
        let models = try await client.listProviderModels(source)
        guard self.client(for: endpointID) === client else { throw CancellationError() }
        return models
    }

    func reasoningOptions(for profile: ModelProfileDTO) -> ReasoningOptions {
        ReasoningOptions(profile: profile, catalog: ModelCatalog.cached(endpointID: selectedEndpointID, profile: profile))
    }

    func reasoningLevel(for profile: ModelProfileDTO) -> ReasoningLevel {
        let level = profile.id == selectedModelProfileID ? sessionEffort ?? profile.reasoningLevel : profile.reasoningLevel
        return reasoningOptions(for: profile).validated(level)
    }

    var priorityOverride: Bool? {
        guard sessionPriority, let profile = selectedModelProfile, profile.kind == .chatGPT,
              profile.id == selectedModelProfileID else { return nil }
        return reasoningOptions(for: profile).supportsPriority == false ? nil : true
    }

    func setPriority(_ enabled: Bool) {
        guard !loadingSession, activeSessionDetail?.summary?.id == selectedSessionID,
              let profile = selectedModelProfile, profile.kind == .chatGPT,
              !enabled || reasoningOptions(for: profile).supportsPriority != false else { return }
        sessionPriority = enabled
        saveSessionPreferences()
    }

    private var validatedSessionEffort: ReasoningLevel? {
        guard sessionEffort != nil, let profile = selectedModelProfile else { return nil }
        return reasoningLevel(for: profile)
    }

    func refreshReasoningCatalogs(endpointID: String? = nil) async {
        let epID = endpointID ?? selectedEndpointID
        for profile in modelProfiles(for: epID) where profile.kind == .chatGPT && profile.isCredentialReady {
            guard !Task.isCancelled, isEndpointConnected(epID) else { return }
            if let models = try? await listProviderModels(.saved(id: profile.id), endpointID: epID), !models.isEmpty {
                ModelCatalog.cache(models, endpointID: epID, profile: profile)
                if epID == selectedEndpointID { objectWillChange.send() }
            }
        }
    }

    func selectModel(_ id: String, level: ReasoningLevel? = nil) {
        guard !loadingSession, activeSessionDetail?.summary?.id == selectedSessionID,
              let profile = modelProfiles.first(where: { $0.id == id }) else { return }
        sessionEffort = level ?? reasoningLevel(for: profile)
        selectedModelProfileID = id
        saveSessionPreferences()
    }

    private func restoreSessionPreferences(_ client: HarnessConnectClient, sessionID: String, revision: Int) async {
        guard let userKey else { return }
        // Switching away and immediately back must not race the previous write.
        await preferenceWrites[draftKey]?.value
        do {
            let saved = try await ClientSessionPreferences.read(baseURL: client.baseURL, userKey: userKey, sessionId: sessionID)
            guard client === activeClient, revision == selectionRevision, let saved else { return }
            lastPreferenceTime = max(lastPreferenceTime, saved.updatedAtMs)
            sessionPermission = saved.permissionMode
            if modelProfiles.contains(where: { $0.id == saved.modelProfileId }) {
                selectedModelProfileID = saved.modelProfileId
                sessionEffort = saved.reasoningEffort
                sessionPriority = saved.priority == true
            } else if !saved.modelProfileId.isEmpty {
                composerNotice = "上次选择的模型已不可用，已切换到默认模型。"
            }
        } catch {
            guard client === activeClient, revision == selectionRevision else { return }
            sessionPermission = .ask
            composerNotice = "未能读取会话设置，危险操作需审批。请检查连接或更新控制端。"
        }
    }

    private func saveSessionPreferences() {
        guard let client = activeClient, let userKey, activeSessionDetail?.summary?.id == selectedSessionID else { return }
        let key = draftKey
        let sessionID = selectedSessionID
        lastPreferenceTime = max(lastPreferenceTime + 1, Int64(Date().timeIntervalSince1970 * 1000))
        let saved = ClientSessionPreferences(modelProfileId: selectedModelProfileID,
            reasoningEffort: selectedModelProfile.map { reasoningLevel(for: $0) } ?? .automatic,
            priority: priorityOverride, permissionMode: sessionPermission, updatedAtMs: lastPreferenceTime)
        let previous = preferenceWrites[key]
        preferenceWrites[key] = Task {
            await previous?.value
            do {
                try await saved.save(baseURL: client.baseURL, userKey: userKey, sessionId: sessionID)
            } catch {
                if client === activeClient, key == draftKey, lastPreferenceTime == saved.updatedAtMs {
                    composerNotice = "未能保存会话设置，请检查连接或更新控制端。"
                }
            }
        }
    }

    func refreshModelProfiles(endpointID: String) async throws -> [ModelProfileDTO] {
        let client = try settingsClient(for: endpointID)
        let profiles = try await client.listModelProfiles()
        guard self.client(for: endpointID) === client else { throw CancellationError() }
        updateEndpointState(endpointID) { $0.modelProfiles = profiles }
        return profiles
    }

    func saveModelProfile(_ profile: ModelProfileDTO, apiKey: String, endpointID: String) async throws -> ModelProfileDTO {
        let client = try settingsClient(for: endpointID)
        let key = apiKey.trimmingCharacters(in: .whitespacesAndNewlines)
        let saved = try await client.upsertModelProfile(profile, apiKey: key.isEmpty ? nil : key)
        guard self.client(for: endpointID) === client else { throw CancellationError() }
        updateEndpointState(endpointID) { state in
            if saved.isDefault {
                for index in state.modelProfiles.indices { state.modelProfiles[index].isDefault = false }
            }
            if let index = state.modelProfiles.firstIndex(where: { $0.id == saved.id }) {
                state.modelProfiles[index] = saved
            } else {
                state.modelProfiles.append(saved)
            }
        }
        if endpointID == selectedEndpointID && selectedModelProfileID.isEmpty { selectedModelProfileID = saved.id }
        return saved
    }

    func startChatGptOAuth(
        profileID: String,
        redirectURI: String,
        forceConsent: Bool,
        endpointID: String
    ) async throws -> (authorizeURL: URL, state: String) {
        let client = try settingsClient(for: endpointID)
        let res = try await client.startChatGptOAuth(profileID: profileID, redirectURI: redirectURI, forceConsent: forceConsent)
        guard self.client(for: endpointID) === client else { throw CancellationError() }
        return res
    }

    func completeChatGptOAuth(
        profileID: String,
        state: String,
        code: String,
        clientID: String?,
        scope: String?,
        endpointID: String
    ) async throws -> ModelProfileDTO {
        let client = try settingsClient(for: endpointID)
        let updated = try await client.completeChatGptOAuth(
            profileID: profileID,
            state: state,
            code: code,
            clientID: clientID,
            scope: scope
        )
        guard self.client(for: endpointID) === client else { throw CancellationError() }
        updateEndpointState(endpointID) { st in
            if let index = st.modelProfiles.firstIndex(where: { $0.id == updated.id }) {
                st.modelProfiles[index] = updated
            } else {
                st.modelProfiles.append(updated)
            }
        }
        return updated
    }

    func signOutChatGptOAuth(
        profileID: String,
        endpointID: String
    ) async throws -> (profile: ModelProfileDTO, remoteRevoked: Bool) {
        let client = try settingsClient(for: endpointID)
        let res = try await client.signOutChatGptOAuth(profileID: profileID)
        guard self.client(for: endpointID) === client else { throw CancellationError() }
        updateEndpointState(endpointID) { st in
            if let index = st.modelProfiles.firstIndex(where: { $0.id == res.profile.id }) {
                st.modelProfiles[index] = res.profile
            }
        }
        return res
    }

    func deleteModelProfile(_ id: String, endpointID: String) async throws {
        let client = try settingsClient(for: endpointID)
        try await client.deleteModelProfile(id)
        guard self.client(for: endpointID) === client else { throw CancellationError() }
        if let item = modelProfiles(for: endpointID).first(where: { $0.id == id }) {
            ModelCatalog.cache([], endpointID: endpointID, profile: item)
        }
        updateEndpointState(endpointID) { st in
            st.modelProfiles.removeAll { $0.id == id }
        }
        if endpointID == selectedEndpointID && selectedModelProfileID == id {
            sessionEffort = nil
            selectedModelProfileID = modelProfiles.first(where: \.isDefault)?.id ?? modelProfiles.first?.id ?? ""
        }
    }

    func saveMcpServer(_ server: McpServerSpecDTO, preserveSecretKeys: [String] = [], endpointID: String) async throws {
        let client = try settingsClient(for: endpointID)
        let saved = try await client.upsertMcpServer(server, preserveSecretKeys: preserveSecretKeys)
        guard self.client(for: endpointID) === client else { throw CancellationError() }
        updateEndpointState(endpointID) { st in
            st.mcpServers.removeAll { $0.id == saved.id }
            st.mcpServers.append(saved)
        }
    }

    func deleteMcpServer(_ id: String, endpointID: String) async throws {
        let client = try settingsClient(for: endpointID)
        try await client.deleteMcpServer(id)
        guard self.client(for: endpointID) === client else { throw CancellationError() }
        updateEndpointState(endpointID) { st in
            st.mcpServers.removeAll { $0.id == id }
        }
    }

    // MARK: - External ACP Agents (X01–X02)

    func listAcpAgents(endpointID: String) async throws -> [AcpAgentConfigDTO] {
        let client = try settingsClient(for: endpointID)
        let list = try await client.listAcpAgents()
        guard self.client(for: endpointID) === client else { throw CancellationError() }
        return list
    }

    func upsertAcpAgent(_ agent: AcpAgentConfigDTO, endpointID: String) async throws -> AcpAgentConfigDTO {
        let client = try settingsClient(for: endpointID)
        let saved = try await client.upsertAcpAgent(agent)
        guard self.client(for: endpointID) === client else { throw CancellationError() }
        return saved
    }

    func deleteAcpAgent(id: String, endpointID: String) async throws {
        let client = try settingsClient(for: endpointID)
        try await client.deleteAcpAgent(id: id)
        guard self.client(for: endpointID) === client else { throw CancellationError() }
    }

    func detectAcpAgents(workerID: String?, save: Bool = true, endpointID: String) async throws -> AcpDetectResponseDTO {
        let client = try settingsClient(for: endpointID)
        let res = try await client.detectAcpAgents(workerID: workerID, save: save)
        guard self.client(for: endpointID) === client else { throw CancellationError() }
        return res
    }

    func testAcpAgent(_ agent: AcpAgentConfigDTO, workerID: String?, endpointID: String) async throws -> AcpTestResponseDTO {
        let client = try settingsClient(for: endpointID)
        let res = try await client.testAcpAgent(agent, workerID: workerID)
        guard self.client(for: endpointID) === client else { throw CancellationError() }
        return res
    }

    @discardableResult
    func saveProject(
        _ project: ProjectDTO,
        endpointID: String? = nil,
        gitSecret: String?,
        mcpChanged: Bool,
        targetWorkerID: String? = nil,
        focusAfterSave: Bool = true
    ) async throws -> ProjectDTO {
        let epID = endpointID ?? selectedEndpointID
        guard let client = client(for: epID) else { throw URLError(.notConnectedToInternet) }
        let trimmedSec = gitSecret?.trimmingCharacters(in: .whitespacesAndNewlines)
        var fields = ["name", "default_repo_url", "default_branch", "git_username"]
        if mcpChanged { fields += ["default_mcp_ids", "use_default_mcp_ids"] }
        let saved = try await client.upsertProject(
            project,
            gitSecret: (trimmedSec?.isEmpty == false) ? trimmedSec : nil,
            updateFields: supportsProjectPolicy(for: epID) ? fields : nil
        )
        guard self.client(for: epID) === client else { throw CancellationError() }
        if let targetWorkerID {
            setTargetWorkerID(targetWorkerID, endpointID: epID, projectID: saved.id)
        }
        updateEndpointState(epID) { st in
            if let idx = st.projects.firstIndex(where: { $0.id == saved.id }) {
                st.projects[idx] = saved
            } else {
                st.projects.append(saved)
            }
        }
        if focusAfterSave {
            if epID == selectedEndpointID {
                if selectedProjectID != saved.id {
                    switchSession(to: "")
                    memories = []
                    skills = []
                }
                selectedProjectID = saved.id
                await reloadCatalogData()
            } else {
                await connectEndpoint(epID, focus: false)
                focusProject(endpointID: epID, projectID: saved.id)
            }
        } else {
            if let projs = try? await client.listProjects() {
                updateEndpointState(epID) { $0.projects = projs }
            }
        }
        return saved
    }

    /// 将项目配置同步/迁移到目标控制层，并保存对应的工作节点绑定（原控制层上的历史会话保留不变）。
    @discardableResult
    func migrateProject(
        _ project: ProjectDTO,
        fromEndpointID: String,
        toEndpointID: String,
        gitSecret: String?,
        mcpChanged: Bool,
        targetWorkerID: String
    ) async throws -> ProjectDTO {
        if fromEndpointID == toEndpointID {
            return try await saveProject(
                project,
                endpointID: toEndpointID,
                gitSecret: gitSecret,
                mcpChanged: mcpChanged,
                targetWorkerID: targetWorkerID,
                focusAfterSave: false
            )
        }
        var copy = project
        copy.id = ""
        let saved = try await saveProject(
            copy,
            endpointID: toEndpointID,
            gitSecret: gitSecret,
            mcpChanged: mcpChanged,
            targetWorkerID: targetWorkerID,
            focusAfterSave: false
        )
        return saved
    }

    func deleteProject(endpointID: String, projectID: String) async throws {
        guard let client = client(for: endpointID) else { throw URLError(.notConnectedToInternet) }
        try await client.deleteProject(projectID)
        guard self.client(for: endpointID) === client else { throw CancellationError() }
        setTargetWorkerID("", endpointID: endpointID, projectID: projectID)
        updateEndpointState(endpointID) { st in
            st.projects.removeAll { $0.id == projectID }
            st.sessions.removeAll { $0.projectId == projectID }
        }
        if endpointID == selectedEndpointID && selectedProjectID == projectID {
            selectedProjectID = projects.first?.id ?? "default"
            await reloadCatalogData()
        }
    }

    func saveMemory(_ memory: MemoryItemDTO, projectID: String) async throws {
        guard let client = activeClient, selectedProjectID == projectID else { throw URLError(.notConnectedToInternet) }
        let saved = try await client.upsertMemory(projectID: projectID, memory: memory)
        guard client === activeClient, selectedProjectID == projectID else { return }
        memories.removeAll { $0.slug == saved.slug }
        memories.insert(saved, at: 0)
        await refreshMemories()
    }

    func refreshMemories() async {
        guard let client = activeClient else { return }
        let pid = selectedProjectID
        do {
            let res = try await client.listMemoriesWithState(projectID: pid)
            guard client === activeClient, pid == selectedProjectID else { return }
            memories = res.memories
            memoryConsolidationState = res.state
        } catch {
            // Keep existing memories on transient refresh errors.
        }
    }

    func extractMemoriesFromCurrentSession() async throws -> String {
        guard let client = activeClient else { throw URLError(.notConnectedToInternet) }
        let pid = selectedProjectID
        let sid = selectedSessionID
        guard !sid.isEmpty else {
            throw NSError(domain: "Memory", code: 1, userInfo: [NSLocalizedDescriptionKey: "请先选择一个会话"])
        }
        memoryActionBusy = true
        defer { memoryActionBusy = false }
        let res = try await client.extractMemoriesFromSession(
            projectID: pid,
            sessionID: sid,
            modelProfileID: auxiliaryID
        )
        guard client === activeClient, pid == selectedProjectID else { return "" }
        if let state = res.consolidationState {
            memoryConsolidationState = state
        }
        await refreshMemories()
        let note = res.note ?? "记忆提取完成"
        memoryActionNotice = note
        return note
    }

    func consolidateMemories(force: Bool = true) async throws -> String {
        guard let client = activeClient else { throw URLError(.notConnectedToInternet) }
        let pid = selectedProjectID
        memoryActionBusy = true
        defer { memoryActionBusy = false }
        let res = try await client.consolidateMemories(
            projectID: pid,
            modelProfileID: auxiliaryID,
            force: force
        )
        guard client === activeClient, pid == selectedProjectID else { return "" }
        if let updated = res.memories {
            memories = updated
        }
        if let state = res.consolidationState {
            memoryConsolidationState = state
        }
        let note = res.note ?? "记忆整合完成"
        memoryActionNotice = note
        return note
    }

    func rollbackMemoryConsolidation() async throws -> String {
        guard let client = activeClient else { throw URLError(.notConnectedToInternet) }
        let pid = selectedProjectID
        memoryActionBusy = true
        defer { memoryActionBusy = false }
        let res = try await client.rollbackMemoryConsolidation(projectID: pid)
        guard client === activeClient, pid == selectedProjectID else { return "" }
        if let restored = res.memories {
            memories = restored
        }
        if let state = res.consolidationState {
            memoryConsolidationState = state
        }
        let note = res.note ?? "已回退上次整合"
        memoryActionNotice = note
        return note
    }

    func saveProjectPolicy(_ policy: ExecutionPolicyDTO) async throws {
        guard let client = activeClient else { throw URLError(.notConnectedToInternet) }
        guard var proj = currentProject else {
            throw NSError(domain: "Project", code: 1, userInfo: [NSLocalizedDescriptionKey: "请先选择工作区"])
        }
        proj.defaultPolicy = policy
        let saved = try await client.upsertProject(
            proj,
            gitSecret: nil,
            updateFields: supportsProjectPolicy ? ["default_policy"] : nil
        )
        guard client === activeClient else { return }
        if let idx = projects.firstIndex(where: { $0.id == saved.id }) {
            projects[idx] = saved
        }
    }

    func deleteMemory(slug: String) {
        guard let client = activeClient else { return }
        let pid = selectedProjectID
        Task {
            do {
                try await client.deleteMemory(projectID: pid, slug: slug)
                guard client === activeClient, pid == selectedProjectID else { return }
                memories.removeAll { $0.slug == slug }
            } catch {
                if client === activeClient { connectionError = error.localizedDescription }
            }
        }
    }

    // MARK: - Skills management & per-turn selection (F10)

    var hasCustomTurnSkillSelection: Bool {
        turnSkillOverrides[sessionStateKey] != nil
    }

    var effectiveSelectedSkillIDs: Set<String> {
        let validIDs = Set(skills.map(\.id))
        if let custom = turnSkillOverrides[sessionStateKey] {
            return custom.intersection(validIDs)
        }
        if let defaults = currentProject?.defaultSkillIds, !defaults.isEmpty {
            return Set(defaults).intersection(validIDs)
        }
        return validIDs
    }

    func isTurnSkillSelected(_ skillID: String) -> Bool {
        effectiveSelectedSkillIDs.contains(skillID)
    }

    func toggleTurnSkill(_ skillID: String) {
        var current = effectiveSelectedSkillIDs
        if current.contains(skillID) {
            current.remove(skillID)
        } else {
            current.insert(skillID)
        }
        turnSkillOverrides[sessionStateKey] = current
    }

    func selectAllTurnSkills() {
        turnSkillOverrides[sessionStateKey] = Set(skills.map(\.id))
    }

    func clearTurnSkills() {
        turnSkillOverrides[sessionStateKey] = []
    }

    func resetTurnSkillSelection() {
        turnSkillOverrides.removeValue(forKey: sessionStateKey)
    }

    private func applyTurnSkillSelection(to req: inout SubmitTurnRequestDTO) {
        guard !isChatOnly else { return }
        if let custom = turnSkillOverrides[sessionStateKey] {
            let valid = Set(skills.map(\.id))
            req.useSkillIdsOverride = true
            req.skillIdsOverride = custom.intersection(valid).sorted()
        }
    }

    func refreshSkills() async {
        guard let client = activeClient else { return }
        let pid = selectedProjectID
        do {
            let list = try await client.listSkills(projectID: pid)
            guard client === activeClient, selectedProjectID == pid else { return }
            skills = list
        } catch {
            if client === activeClient { connectionError = error.localizedDescription }
        }
    }

    func saveSkill(_ skill: SkillBundleDTO, projectID: String, replaceBundledFiles: Bool = true) async throws {
        guard let client = activeClient else { throw URLError(.notConnectedToInternet) }
        let effectiveProjectID = skill.scope == "global" ? "" : projectID
        let saved = try await client.upsertSkill(
            projectID: effectiveProjectID,
            skill: skill,
            replaceBundledFiles: replaceBundledFiles
        )
        guard client === activeClient, selectedProjectID == projectID || skill.scope == "global" else { return }
        skills.removeAll { $0.id == saved.id }
        skills.insert(saved, at: 0)
    }

    func deleteSkill(skillID: String) async throws {
        guard let client = activeClient else { throw URLError(.notConnectedToInternet) }
        try await client.deleteSkill(skillID: skillID)
        guard client === activeClient else { return }
        skills.removeAll { $0.id == skillID }
        for key in turnSkillOverrides.keys {
            turnSkillOverrides[key]?.remove(skillID)
        }
    }
}

private final class ManagedFlag: @unchecked Sendable {
    private let lock = NSLock()
    private var flag = false

    var isSet: Bool {
        lock.lock()
        defer { lock.unlock() }
        return flag
    }

    func set() {
        lock.lock()
        flag = true
        lock.unlock()
    }
}

extension EndpointStore {
    // MARK: - Remote Browser Lifecycle, Live Stream & Floating Intervention (X03 / X04)

    private func isBrowserStateMateriallyEqual(_ lhs: BrowserPageStateDTO?, _ rhs: BrowserPageStateDTO) -> Bool {
        guard let lhs else { return false }
        return lhs.sessionId == rhs.sessionId
            && lhs.workerId == rhs.workerId
            && lhs.active == rhs.active
            && lhs.url == rhs.url
            && lhs.title == rhs.title
            && lhs.controller == rhs.controller
            && lhs.handoffReason == rhs.handoffReason
            && lhs.loginPage == rhs.loginPage
            && lhs.paymentPromptPending == rhs.paymentPromptPending
            && lhs.canGoBack == rhs.canGoBack
            && lhs.canGoForward == rhs.canGoForward
            && lhs.viewportWidth == rhs.viewportWidth
            && lhs.viewportHeight == rhs.viewportHeight
            && lhs.errorMessage == rhs.errorMessage
    }

    func applyBrowserState(_ st: BrowserPageStateDTO, activateIfActive: Bool) {
        if !st.sessionId.isEmpty && st.sessionId != selectedSessionID { return }
        if st.active {
            browserFrames.applyRemotePointer(from: st)
        }
        if isBrowserStateMateriallyEqual(browserState, st) {
            if activateIfActive && st.active && !browserHostActive {
                browserHostActive = true
                refreshBrowserHost(animated: true)
            }
            return
        }
        let prevHandoff = browserState?.handoffReason ?? ""
        if prevHandoff.isEmpty && !st.handoffReason.isEmpty {
            browserFloatDismissed = false
            browserForceRemoteFloat = false
        }
        let wasFloatingForUser = browserFloating && (
            browserState?.controller == .user || !(browserState?.handoffReason.isEmpty ?? true)
        )
        browserState = st
        if !st.active {
            browserFrames.reset()
            if wasFloatingForUser && !st.errorMessage.isEmpty {
                // Keep the floating window visible so the user sees the unexpected-close error
                // instead of the window silently vanishing mid-login.
                syncBrowserStreaming()
                return
            }
            endBrowserSession()
            return
        }
        if activateIfActive {
            browserHostActive = true
        }
        refreshBrowserHost(animated: true)
        hideBrowserIfReturned()
    }

    func refreshBrowserHost(animated: Bool = true) {
        guard browserHostActive else {
            syncBrowserStreaming()
            return
        }
        let needsIntervention = browserNeedsIntervention
        if !needsIntervention {
            browserFloatDismissed = false
            browserForceRemoteFloat = false
        }
        if needsIntervention && !browserFloatDismissed && !browserAuthSyncing {
            if browserPrefersLocalAuth && !browserForceRemoteFloat {
                let shouldPromoteController = hasPendingBrowserTakeover
                    || !(browserState?.handoffReason.isEmpty ?? true)
                    || !isRunningTurn
                if presentLocalBrowserAuth(promoteControllerToUser: shouldPromoteController) {
                    if browserFloating { browserFloating = false }
                    browserWindow.hide()
                    syncBrowserStreaming()
                    return
                }
            }
            browserHost = .floating
            if !browserFloating { browserFloating = true }
            browserWindow.showFloating(store: self, animated: animated)
            browserWindow.syncInput(mode: browserInputMode)
        } else {
            if browserFloating { browserFloating = false }
            browserWindow.hide()
            if !browserLocalAuthWindow.isVisible, browserHost != .docked {
                browserHost = .docked
                if browserPrevInspector == nil && !(showInspector && selectedInspectorTab == .browser) {
                    browserPrevInspector = (showInspector, selectedInspectorTab)
                }
                selectedInspectorTab = .browser
                showInspector = true
            }
        }
        syncBrowserStreaming()
    }

    func showBrowserManually() {
        browserHostActive = true
        browserOpenedManually = true
        browserFloatDismissed = false
        refreshBrowserHost(animated: false)
    }

    func dismissBrowserFloat() {
        browserFloatDismissed = true
        refreshBrowserHost(animated: false)
    }

    func reopenBrowserFloat() {
        switchToRemoteBrowserFloat()
    }

    /// Explicitly switches from the local verification window to the live remote Chromium JPEG float
    /// (for in-memory modals or payment confirmations that should not reload the page).
    func switchToRemoteBrowserFloat() {
        guard !browserAuthSyncing else { return }
        browserLocalAuthWindow.closeQuietly()
        browserForceRemoteFloat = true
        browserHostActive = true
        browserOpenedManually = true
        browserFloatDismissed = false
        refreshBrowserHost(animated: true)
    }

    /// Opens a native local `WKWebView` window routed through the Worker's QUIC forward proxy
    /// so slider CAPTCHAs and logins run locally at 0ms display latency with the Worker's egress IP.
    func openLocalBrowserAuth() {
        guard !browserAuthSyncing else { return }
        browserForceRemoteFloat = false
        browserFloatDismissed = false
        browserHostActive = true
        if browserFloating {
            browserFloating = false
            browserWindow.hide()
        }
        _ = presentLocalBrowserAuth(promoteControllerToUser: true)
        syncBrowserStreaming()
    }

    @discardableResult
    private func presentLocalBrowserAuth(promoteControllerToUser: Bool) -> Bool {
        guard let client = activeClient, isConnected, !selectedSessionID.isEmpty else { return false }
        let sid = selectedSessionID
        let initialURL = browserState?.url ?? ""
        let handoffReason = activeBrowserHandoffReason
        let preferredWorker = resolvePreferredBrowserWorkerID()
        let quicAllowed = isQuicDirectEnabled(for: selectedEndpointID)

        if promoteControllerToUser && browserState?.controller != .user {
            setBrowserController(.user)
        }

        browserLocalAuthWindow.present(
            sessionID: sid,
            initialURL: initialURL,
            handoffReason: handoffReason,
            client: client,
            preferredWorkerID: preferredWorker,
            quicEnabled: quicAllowed,
            onSyncingChanged: { [weak self] syncing in
                self?.browserAuthSyncing = syncing
            },
            onSynced: { [weak self] updatedState in
                guard let self, self.selectedSessionID == sid else { return }
                self.browserFloatDismissed = true
                self.browserForceRemoteFloat = false
                if let st = updatedState {
                    self.applyBrowserState(st, activateIfActive: st.active)
                } else {
                    self.setBrowserController(.ai)
                }
                self.syncBrowserStreaming()
            },
            onClosed: { [weak self] in
                guard let self, self.selectedSessionID == sid else { return }
                self.browserFloatDismissed = true
                self.syncBrowserStreaming()
            },
            onSwitchToRemote: { [weak self] in
                self?.switchToRemoteBrowserFloat()
            }
        )
        return browserLocalAuthWindow.isVisible
    }

    func endBrowserSession() {
        browserLocalAuthWindow.closeQuietly()
        browserWindow.hide()
        browserHostActive = false
        browserHost = .none
        browserFloating = false
        browserFloatDismissed = false
        browserForceRemoteFloat = false
        browserOpenedManually = false
        stopBrowserStream()
        if let prev = browserPrevInspector {
            browserPrevInspector = nil
            if selectedInspectorTab == .browser {
                selectedInspectorTab = prev.tab
                showInspector = prev.show
            }
        }
    }

    func handleBrowserOnRunEnded() {
        guard browserUsedInActiveRun, browserHostActive else {
            browserUsedInActiveRun = false
            return
        }
        browserUsedInActiveRun = false
        let userControls = browserState?.controller == .user
        let handoff = !(browserState?.handoffReason.isEmpty ?? true)
        if BrowserPiP.shouldHideOnRunEnd(
            otherRunActive: false,
            userControls: userControls,
            handoffPending: handoff,
            openedManually: browserOpenedManually
        ) {
            endBrowserSession()
            browserHideWhenReturned = false
        } else if !browserOpenedManually && (userControls || handoff) {
            browserHideWhenReturned = true
        }
    }

    private func hideBrowserIfReturned() {
        guard browserHideWhenReturned else { return }
        let userControls = browserState?.controller == .user
        let handoff = !(browserState?.handoffReason.isEmpty ?? true)
        if userControls || handoff { return }
        browserHideWhenReturned = false
        if !isRunningTurn {
            endBrowserSession()
        }
    }

    func syncBrowserStreaming() {
        let hasActiveBrowser = browserState?.active == true || hasPendingBrowserTakeover
        let visibleInInspector = showInspector && selectedInspectorTab == .browser
        let shouldStream = isConnected
            && !selectedSessionID.isEmpty
            && hasActiveBrowser
            && !browserAuthSyncing
            && !browserLocalAuthWindow.isVisible
            && (browserFloating || visibleInInspector)
        if shouldStream {
            if browserStreamSessionID != selectedSessionID || browserStreamTask == nil {
                startBrowserStream(sessionID: selectedSessionID)
            }
        } else {
            stopBrowserStream()
        }
    }

    private func resolvePreferredBrowserWorkerID() -> String {
        if let wid = browserState?.workerId, !wid.isEmpty {
            return wid
        }
        return targetWorkerID
    }

    private static func dialDirectBrowserSession(
        client: HarnessConnectClient,
        sessionID: String,
        preferredWorker: String
    ) async throws -> QuicBrowserSession {
        let startedAt = Date()
        let prepared = try await NatPunchCoordinator.prepare(
            client: client,
            sessionID: sessionID,
            workerID: preferredWorker,
            capability: "browser"
        )
        let quicSession = try await QuicBrowserSession.open(
            info: prepared.info,
            sessionID: sessionID,
            localPort: prepared.localPort,
            natPunched: prepared.natPunched
        )
        let elapsedMs = Int(Date().timeIntervalSince(startedAt) * 1000)
        ClientDiag.log("browser_direct_connected", fields: [
            "session_id": sessionID,
            "worker_id": quicSession.workerId,
            "nat_punched": quicSession.isNatPunched,
            "delta_enabled": quicSession.deltaEnabled,
            "regions_enabled": quicSession.regionSubscription != nil,
            "candidate_count": prepared.info.addrs.count,
            "duration_ms": elapsedMs,
        ])
        return quicSession
    }

    private func startBrowserStream(sessionID: String) {
        stopBrowserStream()
        guard let client = activeClient, !sessionID.isEmpty else { return }
        browserStreamSessionID = sessionID
        let revision = selectionRevision
        browserStreamTask = Task {
            var failures = 0
            var preferRelayUntil: TimeInterval = 0
            while !Task.isCancelled {
                guard selectionRevision == revision, selectedSessionID == sessionID, client === activeClient else { return }

                // Scenario 1: Prefer NAT hole-punched / QUIC direct P2P stream (or consume an already-promoted background session).
                var directSession: QuicBrowserSession?
                if let promoted = pendingPromotedQuicBrowser {
                    pendingPromotedQuicBrowser = nil
                    directSession = promoted
                } else if isQuicDirectEnabled(for: selectedEndpointID),
                          ProcessInfo.processInfo.systemUptime >= preferRelayUntil {
                    let preferredWorker = resolvePreferredBrowserWorkerID()
                    do {
                        directSession = try await Self.dialDirectBrowserSession(
                            client: client,
                            sessionID: sessionID,
                            preferredWorker: preferredWorker
                        )
                    } catch {
                        if Task.isCancelled { return }
                        var diagFields = ClientDiag.errorFields(error)
                        diagFields["session_id"] = sessionID
                        diagFields["preferred_worker_id"] = preferredWorker
                        ClientDiag.log("browser_direct_fallback", fields: diagFields)
                    }
                }

                if let quicSession = directSession {
                    guard !Task.isCancelled, selectionRevision == revision, selectedSessionID == sessionID else {
                        quicSession.close()
                        return
                    }
                    var quality = BrowserPathQuality()
                    var trial: Task<Void, Never>?
                    defer { trial?.cancel() }
                    activeQuicBrowser = quicSession
                    browserTransportMode = quicSession.isNatPunched ? "NAT 打洞直连" : "QUIC 直连"
                    do {
                        for try await ev in quicSession.events(sessionID: sessionID) {
                            if Task.isCancelled {
                                quicSession.close()
                                return
                            }
                            if activeQuicBrowser !== quicSession { break }
                            failures = 0
                            if let st = ev.state {
                                applyBrowserState(st, activateIfActive: false)
                            }
                            if let jpeg = ev.jpegFrame, !jpeg.isEmpty {
                                let age = Int64(Date().timeIntervalSince1970 * 1000) - ev.timestampUnixMs
                                if quality.direct(seq: ev.frameSeq, age: age,
                                                  uptime: ProcessInfo.processInfo.systemUptime,
                                                  busy: browserFrames.pointerDown || browserInputDrainTask != nil) {
                                    trial?.cancel()
                                    trial = Task { @MainActor in
                                        let samples = Task { @MainActor in
                                            do {
                                                for try await sample in client.subscribeBrowser(sessionID: sessionID) {
                                                    guard !Task.isCancelled, activeQuicBrowser === quicSession,
                                                          selectionRevision == revision, selectedSessionID == sessionID,
                                                          client === activeClient else { return }
                                                    guard let data = sample.jpegFrame, !data.isEmpty else { continue }
                                                    let age = Int64(Date().timeIntervalSince1970 * 1000) - sample.timestampUnixMs
                                                    guard quality.betterRelay(seq: sample.frameSeq, age: age,
                                                        busy: browserFrames.pointerDown || browserInputDrainTask != nil)
                                                    else { continue }
                                                    // No unacknowledged UI gesture crosses a voluntary switch.
                                                    preferRelayUntil = ProcessInfo.processInfo.systemUptime + 60
                                                    activeQuicBrowser = nil
                                                    browserFrames.update(jpegData: data, width: sample.frameWidth,
                                                        height: sample.frameHeight, seq: sample.frameSeq,
                                                        timestampUnixMs: sample.timestampUnixMs)
                                                    ClientDiag.log("browser_path_switched", fields: [
                                                        "session_id": sessionID, "reason": "fresher_relay", "relay_age_ms": age
                                                    ])
                                                    quicSession.close()
                                                    return
                                                }
                                            } catch { /* Probe failure leaves the active path intact. */ }
                                        }
                                        try? await Task.sleep(nanoseconds: 4_000_000_000)
                                        samples.cancel()
                                    }
                                }
                                let w = ev.frameWidth > 0 ? ev.frameWidth : (browserState?.viewportWidth ?? 1280)
                                let h = ev.frameHeight > 0 ? ev.frameHeight : (browserState?.viewportHeight ?? 860)
                                browserFrames.update(
                                    jpegData: jpeg,
                                    width: w,
                                    height: h,
                                    seq: ev.frameSeq,
                                    timestampUnixMs: ev.timestampUnixMs,
                                    patch: ev.framePatch
                                )
                            }
                        }
                    } catch {
                        if Task.isCancelled || (activeQuicBrowser === quicSession && RunStreamSupport.isCancellation(error)) {
                            quicSession.close()
                            return
                        }
                    }
                    quicSession.close()
                    if activeQuicBrowser === quicSession {
                        activeQuicBrowser = nil
                    }
                    if Task.isCancelled || selectionRevision != revision || selectedSessionID != sessionID { return }
                }

                // Automatic fallback: Control Plane relay SubscribeBrowser, with non-blocking
                // background NAT hole-punch retries so transient startup races auto-upgrade to P2P.
                browserTransportMode = "Control 中转"
                let relayAbortFlag = ManagedFlag()
                let relayTask = Task<Error?, Never> { @MainActor in
                    do {
                        for try await ev in client.subscribeBrowser(sessionID: sessionID) {
                            if Task.isCancelled { return nil }
                            failures = 0
                            if let st = ev.state {
                                self.applyBrowserState(st, activateIfActive: false)
                            }
                            if let jpeg = ev.jpegFrame, !jpeg.isEmpty {
                                let w = ev.frameWidth > 0 ? ev.frameWidth : (self.browserState?.viewportWidth ?? 1280)
                                let h = ev.frameHeight > 0 ? ev.frameHeight : (self.browserState?.viewportHeight ?? 860)
                                self.browserFrames.update(
                                    jpegData: jpeg,
                                    width: w,
                                    height: h,
                                    seq: ev.frameSeq,
                                    timestampUnixMs: ev.timestampUnixMs,
                                    patch: ev.framePatch
                                )
                            }
                        }
                        return nil
                    } catch {
                        return error
                    }
                }

                var upgradeTask: Task<Void, Never>?
                if isQuicDirectEnabled(for: selectedEndpointID) {
                    let endpointID = selectedEndpointID
                    upgradeTask = Task { @MainActor in
                        let cooldown = preferRelayUntil - ProcessInfo.processInfo.systemUptime
                        if cooldown > 0 { try? await Task.sleep(nanoseconds: UInt64(cooldown * 1_000_000_000)) }
                        let delays: [UInt64] = [1_500_000_000, 3_500_000_000, 7_000_000_000, 15_000_000_000]
                        for delayNs in delays {
                            try? await Task.sleep(nanoseconds: delayNs)
                            if Task.isCancelled || relayAbortFlag.isSet { return }
                            guard self.selectionRevision == revision,
                                  self.selectedSessionID == sessionID,
                                  self.activeClient === client,
                                  self.isQuicDirectEnabled(for: endpointID)
                            else { return }
                            if self.browserFrames.pointerDown || self.browserInputDrainTask != nil { continue }
                            let workerHint = self.resolvePreferredBrowserWorkerID()
                            if let promoted = try? await Self.dialDirectBrowserSession(
                                client: client,
                                sessionID: sessionID,
                                preferredWorker: workerHint
                            ) {
                                if Task.isCancelled || relayAbortFlag.isSet {
                                    promoted.close()
                                    return
                                }
                                if self.browserFrames.pointerDown || self.browserInputDrainTask != nil {
                                    promoted.close()
                                    continue
                                }
                                self.pendingPromotedQuicBrowser = promoted
                                relayAbortFlag.set()
                                relayTask.cancel()
                                return
                            }
                        }
                    }
                }

                let relayErr = await relayTask.value
                relayAbortFlag.set()
                upgradeTask?.cancel()

                if Task.isCancelled {
                    pendingPromotedQuicBrowser?.close()
                    pendingPromotedQuicBrowser = nil
                    return
                }
                if pendingPromotedQuicBrowser != nil {
                    // Seamlessly loop around and switch immediately onto the promoted P2P QUIC session.
                    continue
                }
                if let relayErr {
                    if RunStreamSupport.isCancellation(relayErr) { return }
                    failures += 1
                }
                let delay = RunStreamSupport.reconnectDelay(consecutiveFailures: failures)
                try? await Task.sleep(nanoseconds: UInt64(delay * 1_000_000_000))
            }
        }
    }

    private func stopBrowserStream() {
        browserStreamTask?.cancel()
        browserStreamTask = nil
        pendingPromotedQuicBrowser?.close()
        pendingPromotedQuicBrowser = nil
        activeQuicBrowser?.close()
        activeQuicBrowser = nil
        browserInputQueue = BrowserInputQueue()
        browserFrames.endTracking()
        if browserInputError != nil { browserInputError = nil }
        browserInputDrainTask?.cancel()
        browserInputDrainTask = nil
        browserStreamSessionID = ""
        browserTransportMode = ""
    }

    func setBrowserController(_ controller: BrowserControllerDTO) {
        guard activeClient != nil, !selectedSessionID.isEmpty else { return }
        if controller == .user { browserFloatDismissed = false }
        if controller == .ai { browserFrames.endTracking() }
        browserInputQueue.setController(controller)
        drainBrowserInput()
    }

    func sendBrowserInput(_ input: BrowserInputEventDTO) {
        guard activeClient != nil, !selectedSessionID.isEmpty else { return }
        browserFrames.track(input, sessionID: selectedSessionID)
        browserInputQueue.enqueue(input, mode: browserInputMode, direct: activeQuicBrowser != nil)
        drainBrowserInput()
    }

    private func drainBrowserInput() {
        guard browserInputDrainTask == nil, let client = activeClient else { return }
        let sid = selectedSessionID
        browserInputDrainTask = Task { @MainActor [weak self] in
            // A cancelled stream must not clear the drain task for a newer session.
            defer { if !Task.isCancelled { self?.browserInputDrainTask = nil } }
            var direct = self?.activeQuicBrowser
            while let self, !Task.isCancelled, self.activeClient === client, self.selectedSessionID == sid,
                  let command = self.browserInputQueue.popFirst() {
                if let quic = direct {
                    do {
                        switch command {
                        case .controller(let controller): try await quic.sendController(controller)
                        case .input(let input): try await quic.sendInput(input)
                        }
                    } catch {
                        guard !Task.isCancelled else { return }
                        direct = nil
                        ClientDiag.log("browser_input_fallback", fields: ["session_id": sid])
                    }
                }
                if direct == nil {
                    guard !Task.isCancelled, self.activeClient === client, self.selectedSessionID == sid else { return }
                    do {
                        switch command {
                        case .controller(let controller):
                            let state = try await client.setBrowserController(sessionID: sid, controller: controller)
                            guard !Task.isCancelled, self.activeClient === client, self.selectedSessionID == sid else { return }
                            self.applyBrowserState(state, activateIfActive: state.active)
                        case .input(let input):
                            try await client.sendBrowserInput(sessionID: sid, input: input)
                        }
                    } catch {
                        guard !Task.isCancelled, self.activeClient === client, self.selectedSessionID == sid else { return }
                        self.browserInputQueue = BrowserInputQueue()
                        self.browserInputError = "浏览器操作发送失败，请检查连接后重试。"
                        ClientDiag.log("browser_input_failed", fields: [
                            "session_id": sid, "error_code": (error as NSError).code,
                        ])
                        return
                    }
                }
                guard !Task.isCancelled else { return }
                // Never log coordinates, page contents or key/text payloads.
                let action: String
                switch command {
                case .controller(let controller): action = controller.rawValue
                case .input(let input) where input.kind == .mousePressed || input.kind == .mouseReleased:
                    action = input.kind.rawValue
                default: continue
                }
                if self.browserInputError != nil { self.browserInputError = nil }
                ClientDiag.log("browser_input_sent", fields: [
                    "session_id": sid, "action": action, "transport": direct == nil ? "relay" : "quic",
                    "frame_seq": self.browserFrames.displayedSequence,
                ])
            }
        }
    }

    // MARK: - Diagnostics Log Export

    /// Exports control-plane, worker, and local client diagnostic logs as a `.zip` bundle.
    /// When `sessionID` is nil/empty, uses the currently selected session if any, otherwise lets the
    /// control plane automatically resolve the most recently updated session.
    func exportDiagnosticsBundle(sessionID: String? = nil) {
        guard let client = activeClient, isConnected else {
            diagnosticsExportNotice = "请先连接到控制端后再导出诊断日志"
            return
        }
        guard !exportingDiagnostics else { return }

        let explicit = sessionID?.trimmingCharacters(in: .whitespacesAndNewlines)
        let effectiveSessionID: String?
        if let explicit, !explicit.isEmpty {
            effectiveSessionID = explicit
        } else if !selectedSessionID.isEmpty {
            effectiveSessionID = selectedSessionID
        } else {
            effectiveSessionID = nil
        }

        let panel = NSSavePanel()
        panel.allowedContentTypes = [.zip]
        panel.canCreateDirectories = true
        panel.isExtensionHidden = false
        panel.title = "导出诊断日志"
        panel.message = "将打包控制端、工作端及客户端日志为 ZIP 压缩包，便于排查问题。"
        panel.nameFieldStringValue = DiagnosticsBundleBuilder.suggestedFilename(sessionID: effectiveSessionID)
        guard panel.runModal() == .OK, let destinationURL = panel.url else { return }

        exportingDiagnostics = true
        diagnosticsExportNotice = "正在拉取控制端与工作端日志…"

        Task {
            defer { exportingDiagnostics = false }
            do {
                let response = try await client.exportDiagnostics(sessionID: effectiveSessionID)
                let result = try await Task.detached(priority: .userInitiated) {
                    try DiagnosticsBundleBuilder.writeZipArchive(response: response, to: destinationURL)
                }.value
                var summary = "已导出：\(result.zipURL.lastPathComponent)（控制端 \(result.controlLineCount) 行，工作端 \(result.okWorkerCount)/\(result.workerCount) 个节点，客户端 \(result.clientLineCount) 行）"
                if !result.warnings.isEmpty {
                    summary += " · 含 \(result.warnings.count) 条提示"
                }
                diagnosticsExportNotice = summary
                composerNotice = summary
                NSWorkspace.shared.activateFileViewerSelecting([result.zipURL])
            } catch {
                let msg = "导出诊断日志失败：\(error.localizedDescription)"
                diagnosticsExportNotice = msg
                connectionError = msg
            }
        }
    }

    /// 压缩耗时的人类可读文本（同 HarnessStudio）。
    static func durationText(since start: Date, to end: Date = Date()) -> String {
        let seconds = max(0, Int(end.timeIntervalSince(start)))
        if seconds < 60 { return "用时 \(seconds) 秒" }
        return String(format: "用时 %d 分 %02d 秒", seconds / 60, seconds % 60)
    }
}
