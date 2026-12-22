/// A worker ID is unique only within its control endpoint.
struct EndpointWorkerUpdates {
    struct Row: Identifiable {
        let id: String
        var worker: WorkerNodeInfoDTO?
        var entry: WorkerUpdateEntryDTO?

        var online: Bool { worker?.online ?? entry?.online ?? false }
        var status: UpdateStatusDTO? { entry?.status ?? worker?.updateStatus }
    }

    enum Action: Equatable {
        case check
        case update(workerID: String, target: String)
    }

    private(set) var latestVersion = ""
    private(set) var entries: [WorkerUpdateEntryDTO] = []
    var pendingAction: Action?
    var failure: (action: Action, message: String)?

    var checkError: String? { failure?.action == .check ? failure?.message : nil }

    // A failed trigger belongs only to that worker; the endpoint's version check is still valid.
    func displayStatus(for row: Row) -> UpdateStatusDTO? {
        if let failure, case .update(let id, let target) = failure.action, id == row.id {
            return UpdateStatusDTO(phase: .failed, targetVersion: target, error: failure.message)
        }
        return row.status
    }

    var hasActiveUpdates: Bool { entries.contains { $0.status?.phase.isActive == true } }

    mutating func apply(_ response: CheckWorkerUpdatesResponseDTO) {
        // Local progress polls may omit the release version from the remote check.
        if !response.latestVersion.isEmpty { latestVersion = response.latestVersion }
        entries = response.workers
    }

    mutating func merge(_ updated: [WorkerUpdateEntryDTO]) {
        // A trigger returns only the workers it affected.
        var byID: [String: WorkerUpdateEntryDTO] = [:]
        for entry in entries { byID[entry.workerId] = entry }
        for entry in updated { byID[entry.workerId] = entry }
        entries = Array(byID.values)
    }

    func rows(for workers: [WorkerNodeInfoDTO], targetWorkerID: String = "") -> [Row] {
        var byID: [String: Row] = [:]
        for worker in workers { byID[worker.id] = Row(id: worker.id, worker: worker) }
        for entry in entries { byID[entry.id, default: Row(id: entry.id)].entry = entry }
        if !targetWorkerID.isEmpty, byID[targetWorkerID] == nil {
            byID[targetWorkerID] = Row(id: targetWorkerID)
        }
        return byID.values.sorted { $0.id < $1.id }
    }
}
