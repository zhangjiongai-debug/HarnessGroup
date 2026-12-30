import CryptoKit
import Darwin
import Foundation

struct ArtifactDTO: Decodable, Identifiable, Sendable {
    let id: String
    let filename: String
    let runId: String
    let sha256: String
    let sizeBytes: Int64
    let expiresAtUnixMs: Int64
    var reference: String { "artifact://" + id }
    var expiry: Date { Date(timeIntervalSince1970: Double(expiresAtUnixMs) / 1000) }

    private enum CodingKeys: String, CodingKey {
        case id, filename, sha256
        case runId = "run_id"
        case sizeBytes = "size_bytes"
        case expiresAtUnixMs = "expires_at_unix_ms"
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        filename = try c.decode(String.self, forKey: .filename)
        sha256 = try c.decode(String.self, forKey: .sha256)
        runId = try c.decode(String.self, forKey: .runId)
        sizeBytes = try c.decodeIfPresent(Int64.self, forKey: .sizeBytes) ?? 0
        expiresAtUnixMs = try c.decode(Int64.self, forKey: .expiresAtUnixMs)
        guard UUID(uuidString: id) != nil, sizeBytes >= 0, sha256.count == 64,
              sha256.allSatisfy({ $0.isHexDigit }) else { throw ArtifactError.invalid }
    }

    func partialURL(for destination: URL) -> URL {
        destination.deletingLastPathComponent().appendingPathComponent(".harness-\(id)-\(sha256).part")
    }
}

enum ArtifactError: LocalizedError {
    case invalid, unavailable, expired, checksum, partial

    var errorDescription: String? {
        switch self {
        case .invalid: "产物信息或下载区间无效"
        case .unavailable: "无法获取产物，请检查控制端版本及连接。"
        case .expired: "产物已过期或不存在，请刷新列表。"
        case .checksum: "SHA-256 校验失败，已清除损坏的下载片段。"
        case .partial: "无法写入下载片段，请检查目录权限或是否正在下载同一文件。"
        }
    }
}

extension HarnessConnectClient {
    func listArtifacts(sessionID: String) async throws -> [ArtifactDTO] {
        guard !sessionID.isEmpty, var parts = URLComponents(string: baseURL + "/api/v1/artifacts")
        else { throw ArtifactError.invalid }
        parts.queryItems = [URLQueryItem(name: "session_id", value: sessionID)]
        guard let url = parts.url else { throw ArtifactError.invalid }
        let (data, response) = try await URLSession.shared.data(from: url)
        guard (response as? HTTPURLResponse)?.statusCode == 200 else { throw ArtifactError.unavailable }
        return try JSONDecoder().decode([ArtifactDTO].self, from: data)
    }

    func extendArtifact(_ item: ArtifactDTO) async throws -> ArtifactDTO {
        guard var parts = URLComponents(string: baseURL + "/api/v1/artifacts/" + item.id)
        else { throw ArtifactError.invalid }
        parts.queryItems = [
            URLQueryItem(name: "run_id", value: item.runId),
            URLQueryItem(name: "expires_at_unix_ms", value: String(item.expiresAtUnixMs))
        ]
        guard let url = parts.url else { throw ArtifactError.invalid }
        var request = URLRequest(url: url)
        request.httpMethod = "PATCH"
        let (data, response) = try await URLSession.shared.data(for: request)
        guard let http = response as? HTTPURLResponse else { throw ArtifactError.invalid }
        if [404, 410].contains(http.statusCode) { throw ArtifactError.expired }
        guard http.statusCode == 200 else { throw ArtifactError.unavailable }
        let updated = try JSONDecoder().decode(ArtifactDTO.self, from: data)
        guard updated.id == item.id, updated.runId == item.runId, updated.sha256 == item.sha256,
              updated.expiresAtUnixMs > item.expiresAtUnixMs else { throw ArtifactError.invalid }
        return updated
    }

    // Keep complete ranges beside the destination so resuming works after relaunch.
    // Never write into, or trust, a previously saved user file.
    // Prefers QUIC direct pull from the Worker's local artifact cache, falling back
    // seamlessly to Control Plane HTTP Range on cache miss or unreachable NAT.
    func downloadArtifact(_ item: ArtifactDTO, to destination: URL,
                          sessionID: String = "",
                          preferredWorkerID: String = "",
                          quicDirectEnabled: Bool = QuicDirectConfig.enabled,
                          onTransport: (@Sendable (String) async -> Void)? = nil,
                          progress: @Sendable (Int64) async -> Void) async throws {
        guard let url = URL(string: baseURL + "/api/v1/artifacts/" + item.id) else { throw ArtifactError.invalid }
        guard item.expiry > Date() else { throw ArtifactError.expired }

        if quicDirectEnabled,
           let prepared = try? await NatPunchCoordinator.prepare(
               client: self,
               sessionID: sessionID,
               workerID: preferredWorkerID,
               capability: "artifact"
           ) {
            do {
                let usedNatPunch = try await QuicArtifactDownloader.download(
                    info: prepared.info,
                    item: item,
                    to: destination,
                    localPort: prepared.localPort,
                    natPunched: prepared.natPunched,
                    onConnected: { punched in
                        await onTransport?(punched ? "nat_punch" : "quic")
                    },
                    progress: progress
                )
                await onTransport?(usedNatPunch ? "nat_punch" : "quic")
                return
            } catch {
                if Task.isCancelled { throw error }
                // Cache miss, NAT unreachable, or transient QUIC drop -> fall back to HTTP Range seamlessly.
            }
        }

        await onTransport?("relay")
        let part = item.partialURL(for: destination)
        guard part != destination else { throw ArtifactError.invalid }
        let fd = open(part.path, O_CREAT | O_RDWR | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK, 0o600)
        guard fd >= 0 else { throw ArtifactError.partial }
        let file = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
        defer { try? file.close() }
        var info = stat()
        guard fstat(fd, &info) == 0, info.st_mode & S_IFMT == S_IFREG, info.st_nlink == 1,
              flock(fd, LOCK_EX | LOCK_NB) == 0 else { throw ArtifactError.partial }
        if info.st_size > item.sizeBytes { try file.truncate(atOffset: 0) }
        var offset = Int64(try file.seekToEnd())
        await progress(offset)
        while offset < item.sizeBytes {
            try Task.checkCancellation()
            let last = min(item.sizeBytes - 1, offset + 2 * 1024 * 1024 - 1)
            var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData)
            request.setValue("bytes=\(offset)-\(last)", forHTTPHeaderField: "Range")
            request.setValue("\"\(item.sha256)\"", forHTTPHeaderField: "If-Match")
            let (chunk, response) = try await URLSession.shared.download(for: request)
            defer { try? FileManager.default.removeItem(at: chunk) }
            guard let http = response as? HTTPURLResponse else { throw ArtifactError.invalid }
            if [404, 410].contains(http.statusCode) { throw ArtifactError.expired }
            guard http.statusCode == 206,
                  http.value(forHTTPHeaderField: "Content-Range") == "bytes \(offset)-\(last)/\(item.sizeBytes)"
            else { throw ArtifactError.invalid }
            let data = try Data(contentsOf: chunk, options: .mappedIfSafe)
            guard data.count == last - offset + 1 else { throw ArtifactError.invalid }
            try file.write(contentsOf: data)
            offset = last + 1
            await progress(offset)
        }

        try file.seek(toOffset: 0)
        var hash = SHA256()
        while let block = try file.read(upToCount: 1024 * 1024), !block.isEmpty {
            try Task.checkCancellation()
            hash.update(data: block)
        }
        guard hash.finalize().map({ String(format: "%02x", $0) }).joined() == item.sha256 else {
            try file.truncate(atOffset: 0)
            throw ArtifactError.checksum
        }
        try Task.checkCancellation()
        try file.synchronize()
        guard rename(part.path, destination.path) == 0 else { throw ArtifactError.partial }
    }
}
