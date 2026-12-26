import Foundation

struct StorageStatsDTO: Codable, Equatable, Sendable {
    var dbBytes: Int64
    var walBytes: Int64
    var totalDBBytes: Int64
    var finishedRunEventsCount: Int64
    var finishedRunEventsBytes: Int64
    var activeRunEventsCount: Int64
    var orphanCheckpointBlobsCount: Int64
    var orphanCheckpointBlobsBytes: Int64
    var checkpointsCount: Int64
    var checkpointBlobsCount: Int64
    var checkpointBlobsBytes: Int64
    var expiredArtifactsCount: Int64
    var expiredArtifactsBytes: Int64
    var sessionsCount: Int64
    var sessionsBytes: Int64

    enum CodingKeys: String, CodingKey {
        case dbBytes = "db_bytes"
        case walBytes = "wal_bytes"
        case totalDBBytes = "total_db_bytes"
        case finishedRunEventsCount = "finished_run_events_count"
        case finishedRunEventsBytes = "finished_run_events_bytes"
        case activeRunEventsCount = "active_run_events_count"
        case orphanCheckpointBlobsCount = "orphan_checkpoint_blobs_count"
        case orphanCheckpointBlobsBytes = "orphan_checkpoint_blobs_bytes"
        case checkpointsCount = "checkpoints_count"
        case checkpointBlobsCount = "checkpoint_blobs_count"
        case checkpointBlobsBytes = "checkpoint_blobs_bytes"
        case expiredArtifactsCount = "expired_artifacts_count"
        case expiredArtifactsBytes = "expired_artifacts_bytes"
        case sessionsCount = "sessions_count"
        case sessionsBytes = "sessions_bytes"
    }
}

struct StorageCleanupOptionsDTO: Encodable, Sendable {
    var cleanFinishedRunEvents: Bool = true
    var cleanOrphanBlobs: Bool = true
    var cleanExpiredArtifacts: Bool = true
    var cleanAllCheckpoints: Bool = false
    var vacuum: Bool = true

    enum CodingKeys: String, CodingKey {
        case cleanFinishedRunEvents = "clean_finished_run_events"
        case cleanOrphanBlobs = "clean_orphan_blobs"
        case cleanExpiredArtifacts = "clean_expired_artifacts"
        case cleanAllCheckpoints = "clean_all_checkpoints"
        case vacuum = "vacuum"
    }
}

struct StorageCleanupResultDTO: Decodable, Equatable, Sendable {
    var deletedRunEvents: Int64
    var deletedCheckpoints: Int64
    var deletedCheckpointBlobs: Int64
    var deletedArtifacts: Int64
    var removedArtifactFiles: Int64
    var before: StorageStatsDTO
    var after: StorageStatsDTO
    var freedBytes: Int64
    var vacuumError: String?

    enum CodingKeys: String, CodingKey {
        case deletedRunEvents = "deleted_run_events"
        case deletedCheckpoints = "deleted_checkpoints"
        case deletedCheckpointBlobs = "deleted_checkpoint_blobs"
        case deletedArtifacts = "deleted_artifacts"
        case removedArtifactFiles = "removed_artifact_files"
        case before
        case after
        case freedBytes = "freed_bytes"
        case vacuumError = "vacuum_error"
    }
}

extension HarnessConnectClient {
    func fetchStorageStats() async throws -> StorageStatsDTO {
        struct Empty: Encodable {}
        return try await callUnary(procedure: "/api/v1/storage/stats", request: Empty())
    }

    func cleanupStorage(_ options: StorageCleanupOptionsDTO) async throws -> StorageCleanupResultDTO {
        try await callUnary(procedure: "/api/v1/storage/cleanup", request: options)
    }
}
