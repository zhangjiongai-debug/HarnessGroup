/// A worker ID is unique only within its control endpoint.
struct EndpointWorkerUpdates {
    struct Row: Identifiable {
        let id: String
        var worker: WorkerNodeInfoDTO?
        var entry: WorkerUpdateEntryDTO?

        var online: Bool { worker?.online ?? entry?.online ?? false }
    }

    private(set) var latestVersion = ""
    private(set) var entries: [WorkerUpdateEntryDTO] = []
    var isBusy = false
    var error: String?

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
