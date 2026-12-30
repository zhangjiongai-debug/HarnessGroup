import CryptoKit
import Darwin
import Foundation
import Network
import Security

// MARK: - QUIC Direct Feature Flag (Enabled by Default with Automatic Relay Fallback)

/// NAT hole-punched QUIC direct P2P transport is enabled by default for AI browser streaming,
/// artifact downloads, interactive terminals, and port forwarding, falling back to Control relay.
enum QuicDirectConfig {
    static let enabled = true
}

// MARK: - Control Plane Signaling DTOs

struct QuicDirectInfoDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String { workerId }
    var workerId: String
    var hostname: String
    var os: String
    var arch: String
    var addrs: [String]
    var certSha256: String
    var token: String?
    var sessionID: String?
    var alpn: String

    enum CodingKeys: String, CodingKey {
        case workerId = "worker_id"
        case hostname
        case os
        case arch
        case addrs
        case certSha256 = "cert_sha256"
        case token
        case sessionID = "session_id"
        case alpn
    }
}

struct DirectInfoResponseDTO: Codable, Equatable, Sendable {
    var available: Bool
    var reason: String?
    var direct: QuicDirectInfoDTO?
    var workers: [QuicDirectInfoDTO]?
    var natPunched: Bool?

    enum CodingKeys: String, CodingKey {
        case available
        case reason
        case direct
        case workers
        case natPunched = "nat_punched"
    }
}

extension HarnessConnectClient {
    /// Queries Control Plane `POST /api/v1/direct/info` for QUIC direct-connect metadata.
    func fetchDirectInfo(sessionID: String = "", workerID: String = "", capability: String = "") async throws -> DirectInfoResponseDTO {
        guard let url = URL(string: baseURL + "/api/v1/direct/info") else {
            throw QuicDirectError.invalidURL
        }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.timeoutInterval = 4
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        let body: [String: String] = [
            "session_id": sessionID,
            "worker_id": workerID,
            "capability": capability,
        ]
        request.httpBody = try JSONSerialization.data(withJSONObject: body)
        let (data, response) = try await URLSession.shared.data(for: request)
        guard let http = response as? HTTPURLResponse, http.statusCode == 200 else {
            throw QuicDirectError.signalingUnavailable
        }
        let result = try JSONDecoder().decode(DirectInfoResponseDTO.self, from: data)
        if !capability.isEmpty {
            guard let direct = result.direct, direct.sessionID == sessionID,
                  direct.token?.isEmpty == false, workerID.isEmpty || direct.workerId == workerID else {
                throw QuicDirectError.signalingUnavailable
            }
        }
        return result
    }

    /// Coordinates UDP NAT hole punching via Control Plane `POST /api/v1/direct/punch`.
    /// Automatically falls back to `fetchDirectInfo` when talking to older control planes (HTTP 404/405).
    func fetchDirectPunch(
        sessionID: String = "",
        workerID: String = "",
        capability: String = "",
        clientAddrs: [String] = []
    ) async throws -> DirectInfoResponseDTO {
        guard let url = URL(string: baseURL + "/api/v1/direct/punch") else {
            throw QuicDirectError.invalidURL
        }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.timeoutInterval = 5
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        let body: [String: Any] = [
            "session_id": sessionID,
            "worker_id": workerID,
            "capability": capability,
            "client_addrs": clientAddrs,
        ]
        request.httpBody = try JSONSerialization.data(withJSONObject: body)
        let (data, response) = try await URLSession.shared.data(for: request)
        guard let http = response as? HTTPURLResponse else {
            throw QuicDirectError.signalingUnavailable
        }
        if http.statusCode == 404 || http.statusCode == 405 {
            return try await fetchDirectInfo(sessionID: sessionID, workerID: workerID, capability: capability)
        }
        guard http.statusCode == 200 else {
            throw QuicDirectError.signalingUnavailable
        }
        let result = try JSONDecoder().decode(DirectInfoResponseDTO.self, from: data)
        if !capability.isEmpty {
            guard let direct = result.direct, direct.sessionID == sessionID,
                  direct.token?.isEmpty == false, workerID.isEmpty || direct.workerId == workerID else {
                throw QuicDirectError.signalingUnavailable
            }
        }
        return result
    }
}

// MARK: - Errors & Wire Protocol

enum QuicDirectError: LocalizedError {
    case invalidURL
    case signalingUnavailable
    case noReachableAddress
    case handshakeTimeout
    case rejected(code: String, message: String)
    case artifactNotCached
    case protocolViolation(String)
    case closed

    var errorDescription: String? {
        switch self {
        case .invalidURL: return "直连地址无效"
        case .signalingUnavailable: return "控制层暂不支持 QUIC 直连信令"
        case .noReachableAddress: return "无法直连工作节点（可能处于 NAT 后或防火墙拦截）"
        case .handshakeTimeout: return "QUIC 直连握手超时"
        case .rejected(let code, let message): return "工作节点拒绝直连 (\(code)): \(message)"
        case .artifactNotCached: return "工作节点本地缓存未命中该产物"
        case .protocolViolation(let msg): return "QUIC 协议解析错误: \(msg)"
        case .closed: return "QUIC 直连已关闭"
        }
    }
}

fileprivate struct QuicStreamOpenHeader: Encodable, Sendable {
    let token: String
    let kind: String
    var session_id: String?
    var artifact_id: String?
    var offset: UInt64?
    var target_host: String?
    var target_port: UInt16?
    var cwd: String?
    var cols: UInt16?
    var rows: UInt16?
    var shell: String?
    var supports_delta: Bool?
    var supports_frame_streams: Bool?
}

fileprivate struct QuicStreamOpenAck: Decodable, Sendable {
    let ok: Bool
    let code: String?
    let error: String?
    let total_size: UInt64?
    let offset: UInt64?
    let shell: String?
    let cwd: String?
    let delta_enabled: Bool?
    let frame_streams_enabled: Bool?
}

// MARK: - Low-level QUIC Bidirectional Stream (Apple Network.framework)

/// Wraps a single bidirectional QUIC stream authenticated by pinned leaf SHA-256 + bearer token.
final class QuicDirectStream: @unchecked Sendable {
    fileprivate static let frameJsonOrData: UInt8 = 1
    fileprivate static let frameBrowserJpegOrPtyResize: UInt8 = 2
    fileprivate static let framePtyExit: UInt8 = 3
    fileprivate static let frameBrowserDeltaJpeg: UInt8 = 4

    private let connection: NWConnection
    private let group: NWConnectionGroup?
    private let incomingContinuation: AsyncStream<NWConnection>.Continuation?
    private let queue: DispatchQueue
    private var readBuffer = Data()
    private var reachedEOF = false
    private let stateLock = NSLock()
    private var closed = false

    private init(
        connection: NWConnection,
        queue: DispatchQueue,
        group: NWConnectionGroup? = nil,
        incomingContinuation: AsyncStream<NWConnection>.Continuation? = nil
    ) {
        self.connection = connection
        self.queue = queue
        self.group = group
        self.incomingContinuation = incomingContinuation
    }

    fileprivate static func open(
        info: QuicDirectInfoDTO,
        header: QuicStreamOpenHeader,
        localPort: UInt16? = nil,
        connectTimeoutSeconds: Double = 4.5
    ) async throws -> (QuicDirectStream, QuicStreamOpenAck, String) {
        let candidates = prioritizedAddresses(info.addrs)
        guard !candidates.isEmpty else { throw QuicDirectError.noReachableAddress }
        let alpn = info.alpn.isEmpty ? "harness-quic/1" : info.alpn
        let certPin = info.certSha256

        // Bind the NAT-punched localPort exclusively on the primary public candidate so
        // concurrent LAN/loopback NWConnections never compete for the same local UDP port.
        var assignedLocalPortUsed = false
        let candidateSpecs: [(host: String, port: NWEndpoint.Port, pinnedPort: UInt16?)] = candidates.map { host, port in
            if let localPort, !assignedLocalPortUsed, !StunCodec.isPrivateOrLoopbackHost(host) {
                assignedLocalPortUsed = true
                return (host, port, localPort)
            }
            return (host, port, nil)
        }

        enum RaceOutcome: Sendable {
            case connected(QuicDirectStream, QuicStreamOpenAck, String)
            case fatal(Error)
            case failed(Error)
        }

        return try await withThrowingTaskGroup(of: RaceOutcome.self) { group in
            for spec in candidateSpecs {
                group.addTask {
                    let startedAt = Date()
                    do {
                        try Task.checkCancellation()
                        let stream: QuicDirectStream
                        do {
                            stream = try await dial(
                                host: spec.host,
                                port: spec.port,
                                alpn: alpn,
                                expectedCertSHA256: certPin,
                                localPort: spec.pinnedPort,
                                timeoutSeconds: connectTimeoutSeconds
                            )
                        } catch {
                            let elapsed = Date().timeIntervalSince(startedAt)
                            let remaining = connectTimeoutSeconds - elapsed
                            if spec.pinnedPort != nil, remaining > 0.8, !Task.isCancelled {
                                // Retry without pinned localPort if the OS held the port or server UDP is directly open.
                                stream = try await dial(
                                    host: spec.host,
                                    port: spec.port,
                                    alpn: alpn,
                                    expectedCertSHA256: certPin,
                                    localPort: nil,
                                    timeoutSeconds: remaining
                                )
                            } else {
                                throw error
                            }
                        }
                        do {
                            try Task.checkCancellation()
                            try await stream.writeJSONFrame(header)
                            let ack: QuicStreamOpenAck = try await stream.readJSONFrame(maxLength: 64 * 1024)
                            if !ack.ok {
                                stream.close()
                                let code = ack.code ?? "rejected"
                                if code == "not_found" {
                                    return .fatal(QuicDirectError.artifactNotCached)
                                }
                                return .fatal(QuicDirectError.rejected(code: code, message: ack.error ?? "stream rejected"))
                            }
                            return .connected(stream, ack, spec.host)
                        } catch {
                            stream.close()
                            return .failed(error)
                        }
                    } catch {
                        return .failed(error)
                    }
                }
            }

            var lastError: Error = QuicDirectError.noReachableAddress
            var winner: (QuicDirectStream, QuicStreamOpenAck, String)?
            while let outcome = try await group.next() {
                switch outcome {
                case .connected(let stream, let ack, let host):
                    if winner == nil {
                        winner = (stream, ack, host)
                        group.cancelAll()
                        return (stream, ack, host)
                    } else {
                        stream.close()
                    }
                case .fatal(let err):
                    group.cancelAll()
                    throw err
                case .failed(let err):
                    lastError = err
                }
            }
            throw lastError
        }
    }

    private static func prioritizedAddresses(_ rawAddrs: [String]) -> [(String, NWEndpoint.Port)] {
        var parsed: [(String, NWEndpoint.Port)] = []
        for addr in rawAddrs {
            guard let (host, portNum) = splitHostPort(addr),
                  let port = NWEndpoint.Port(rawValue: portNum) else { continue }
            parsed.append((host, port))
        }
        // Prefer loopback first when client & worker are on the same Mac, then public STUN
        // reflexive endpoints (so localPort always binds to the NAT-punched public candidate),
        // then private LAN IPs (which still race concurrently in the task group).
        return parsed.sorted { lhs, rhs in
            let lLoop = lhs.0 == "127.0.0.1" || lhs.0 == "::1" || lhs.0 == "localhost"
            let rLoop = rhs.0 == "127.0.0.1" || rhs.0 == "::1" || rhs.0 == "localhost"
            if lLoop != rLoop { return lLoop }
            let lPublic = !StunCodec.isPrivateOrLoopbackHost(lhs.0)
            let rPublic = !StunCodec.isPrivateOrLoopbackHost(rhs.0)
            if lPublic != rPublic { return lPublic }
            return false
        }
    }

    private static func splitHostPort(_ addr: String) -> (String, UInt16)? {
        let trimmed = addr.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        if trimmed.hasPrefix("["), let closeIdx = trimmed.firstIndex(of: "]") {
            let host = String(trimmed[trimmed.index(after: trimmed.startIndex)..<closeIdx])
            let after = trimmed.index(after: closeIdx)
            guard after < trimmed.endIndex, trimmed[after] == ":" else { return nil }
            let portStr = String(trimmed[trimmed.index(after: after)...])
            guard let port = UInt16(portStr), port > 0 else { return nil }
            return (host, port)
        }
        guard let colon = trimmed.lastIndex(of: ":") else { return nil }
        let host = String(trimmed[..<colon])
        let portStr = String(trimmed[trimmed.index(after: colon)...])
        guard !host.isEmpty, let port = UInt16(portStr), port > 0 else { return nil }
        return (host, port)
    }

    fileprivate static func openMultiplexed(
        info: QuicDirectInfoDTO,
        header: QuicStreamOpenHeader,
        localPort: UInt16? = nil,
        connectTimeoutSeconds: Double = 4.5
    ) async throws -> (QuicDirectStream, QuicStreamOpenAck, String, AsyncStream<NWConnection>) {
        let candidates = prioritizedAddresses(info.addrs)
        guard !candidates.isEmpty else { throw QuicDirectError.noReachableAddress }
        let alpn = info.alpn.isEmpty ? "harness-quic/1" : info.alpn
        let certPin = info.certSha256

        var assignedLocalPortUsed = false
        let candidateSpecs: [(host: String, port: NWEndpoint.Port, pinnedPort: UInt16?)] = candidates.map { host, port in
            if let localPort, !assignedLocalPortUsed, !StunCodec.isPrivateOrLoopbackHost(host) {
                assignedLocalPortUsed = true
                return (host, port, localPort)
            }
            return (host, port, nil)
        }

        enum RaceOutcome: Sendable {
            case connected(QuicDirectStream, QuicStreamOpenAck, String, AsyncStream<NWConnection>)
            case fatal(Error)
            case failed(Error)
        }

        return try await withThrowingTaskGroup(of: RaceOutcome.self) { group in
            for spec in candidateSpecs {
                group.addTask {
                    let startedAt = Date()
                    do {
                        try Task.checkCancellation()
                        let stream: QuicDirectStream
                        let incoming: AsyncStream<NWConnection>
                        do {
                            (stream, incoming) = try await dialMultiplexed(
                                host: spec.host,
                                port: spec.port,
                                alpn: alpn,
                                expectedCertSHA256: certPin,
                                localPort: spec.pinnedPort,
                                timeoutSeconds: connectTimeoutSeconds
                            )
                        } catch {
                            let elapsed = Date().timeIntervalSince(startedAt)
                            let remaining = connectTimeoutSeconds - elapsed
                            if spec.pinnedPort != nil, remaining > 0.8, !Task.isCancelled {
                                (stream, incoming) = try await dialMultiplexed(
                                    host: spec.host,
                                    port: spec.port,
                                    alpn: alpn,
                                    expectedCertSHA256: certPin,
                                    localPort: nil,
                                    timeoutSeconds: remaining
                                )
                            } else {
                                throw error
                            }
                        }
                        do {
                            try Task.checkCancellation()
                            try await stream.writeJSONFrame(header)
                            let ack: QuicStreamOpenAck = try await stream.readJSONFrame(maxLength: 64 * 1024)
                            if !ack.ok {
                                stream.close()
                                let code = ack.code ?? "rejected"
                                if code == "not_found" {
                                    return .fatal(QuicDirectError.artifactNotCached)
                                }
                                return .fatal(QuicDirectError.rejected(code: code, message: ack.error ?? "stream rejected"))
                            }
                            return .connected(stream, ack, spec.host, incoming)
                        } catch {
                            stream.close()
                            return .failed(error)
                        }
                    } catch {
                        return .failed(error)
                    }
                }
            }

            var lastError: Error = QuicDirectError.noReachableAddress
            var winner: (QuicDirectStream, QuicStreamOpenAck, String, AsyncStream<NWConnection>)?
            while let outcome = try await group.next() {
                switch outcome {
                case .connected(let stream, let ack, let host, let incoming):
                    if winner == nil {
                        winner = (stream, ack, host, incoming)
                        group.cancelAll()
                        return (stream, ack, host, incoming)
                    } else {
                        stream.close()
                    }
                case .fatal(let err):
                    group.cancelAll()
                    throw err
                case .failed(let err):
                    lastError = err
                }
            }
            throw lastError
        }
    }

    private static func makeParameters(
        host: String,
        alpn: String,
        expectedCertSHA256: String,
        localPort: UInt16?,
        queue: DispatchQueue,
        multiplex: Bool
    ) -> NWParameters {
        let quicOptions = NWProtocolQUIC.Options(alpn: [alpn])
        quicOptions.direction = .bidirectional
        quicOptions.idleTimeout = 60_000
        quicOptions.initialMaxStreamDataBidirectionalLocal = 4 * 1024 * 1024
        quicOptions.initialMaxStreamDataBidirectionalRemote = 4 * 1024 * 1024
        quicOptions.initialMaxData = 16 * 1024 * 1024
        if multiplex {
            quicOptions.initialMaxStreamsBidirectional = 16
            quicOptions.initialMaxStreamsUnidirectional = 128
            quicOptions.initialMaxStreamDataUnidirectional = 4 * 1024 * 1024
        }

        let expectedPin = expectedCertSHA256.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let secOptions = quicOptions.securityProtocolOptions
        sec_protocol_options_set_verify_block(secOptions, { _, trust, complete in
            let secTrust = sec_trust_copy_ref(trust).takeRetainedValue()
            guard let chain = SecTrustCopyCertificateChain(secTrust) as? [SecCertificate],
                  let leaf = chain.first else {
                complete(false)
                return
            }
            let der = SecCertificateCopyData(leaf) as Data
            let digest = SHA256.hash(data: der).map { String(format: "%02x", $0) }.joined()
            complete(!expectedPin.isEmpty && digest == expectedPin)
        }, queue)

        let params = NWParameters(quic: quicOptions)
        if let localPort,
           let nwLocalPort = NWEndpoint.Port(rawValue: localPort),
           !(host == "127.0.0.1" || host == "::1" || host == "localhost")
        {
            params.allowLocalEndpointReuse = true
            params.requiredLocalEndpoint = NWEndpoint.hostPort(
                host: host.contains(":") ? .ipv6(.any) : .ipv4(.any),
                port: nwLocalPort
            )
        }
        return params
    }

    private static func dialMultiplexed(
        host: String,
        port: NWEndpoint.Port,
        alpn: String,
        expectedCertSHA256: String,
        localPort: UInt16? = nil,
        timeoutSeconds: Double
    ) async throws -> (QuicDirectStream, AsyncStream<NWConnection>) {
        let queue = DispatchQueue(label: "com.harnessgroup.quic.mux.\(UUID().uuidString)")
        let params = makeParameters(
            host: host,
            alpn: alpn,
            expectedCertSHA256: expectedCertSHA256,
            localPort: localPort,
            queue: queue,
            multiplex: true
        )
        let descriptor = NWMultiplexGroup(to: .hostPort(host: NWEndpoint.Host(host), port: port))
        let group = NWConnectionGroup(with: descriptor, using: params)
        let (incomingStream, incomingCont) = AsyncStream<NWConnection>.makeStream()
        group.newConnectionHandler = { incomingConn in
            incomingCont.yield(incomingConn)
        }

        let startedAt = Date()
        do {
            try await withTaskCancellationHandler {
                try await withCheckedThrowingContinuation { (cont: CheckedContinuation<Void, Error>) in
                    let lock = NSLock()
                    var finished = false

                    let timer = DispatchSource.makeTimerSource(queue: queue)
                    timer.schedule(deadline: .now() + timeoutSeconds)
                    timer.setEventHandler {
                        lock.lock()
                        let shouldResume = !finished
                        finished = true
                        lock.unlock()
                        if shouldResume {
                            group.stateUpdateHandler = nil
                            group.cancel()
                            incomingCont.finish()
                            cont.resume(throwing: QuicDirectError.handshakeTimeout)
                        }
                    }
                    timer.resume()

                    group.stateUpdateHandler = { state in
                        switch state {
                        case .ready:
                            lock.lock()
                            let shouldResume = !finished
                            finished = true
                            lock.unlock()
                            if shouldResume {
                                timer.cancel()
                                group.stateUpdateHandler = { laterState in
                                    switch laterState {
                                    case .failed, .cancelled:
                                        incomingCont.finish()
                                    default:
                                        break
                                    }
                                }
                                cont.resume()
                            }
                        case .failed(let err):
                            lock.lock()
                            let shouldResume = !finished
                            finished = true
                            lock.unlock()
                            if shouldResume {
                                timer.cancel()
                                group.stateUpdateHandler = nil
                                group.cancel()
                                incomingCont.finish()
                                cont.resume(throwing: err)
                            }
                        case .cancelled:
                            lock.lock()
                            let shouldResume = !finished
                            finished = true
                            lock.unlock()
                            if shouldResume {
                                timer.cancel()
                                group.stateUpdateHandler = nil
                                incomingCont.finish()
                                cont.resume(throwing: QuicDirectError.closed)
                            }
                        default:
                            break
                        }
                    }
                    group.start(queue: queue)
                }
            } onCancel: {
                group.cancel()
                incomingCont.finish()
            }
        } catch {
            group.cancel()
            incomingCont.finish()
            throw error
        }

        guard let connection = NWConnection(from: group) else {
            group.cancel()
            incomingCont.finish()
            throw QuicDirectError.closed
        }

        let remaining = max(0.5, timeoutSeconds - Date().timeIntervalSince(startedAt))
        do {
            try await withTaskCancellationHandler {
                try await withCheckedThrowingContinuation { (cont: CheckedContinuation<Void, Error>) in
                    let lock = NSLock()
                    var finished = false

                    let timer = DispatchSource.makeTimerSource(queue: queue)
                    timer.schedule(deadline: .now() + remaining)
                    timer.setEventHandler {
                        lock.lock()
                        let shouldResume = !finished
                        finished = true
                        lock.unlock()
                        if shouldResume {
                            connection.stateUpdateHandler = nil
                            connection.cancel()
                            cont.resume(throwing: QuicDirectError.handshakeTimeout)
                        }
                    }
                    timer.resume()

                    connection.stateUpdateHandler = { state in
                        switch state {
                        case .ready:
                            lock.lock()
                            let shouldResume = !finished
                            finished = true
                            lock.unlock()
                            if shouldResume {
                                timer.cancel()
                                connection.stateUpdateHandler = nil
                                cont.resume()
                            }
                        case .failed(let err):
                            lock.lock()
                            let shouldResume = !finished
                            finished = true
                            lock.unlock()
                            if shouldResume {
                                timer.cancel()
                                connection.stateUpdateHandler = nil
                                connection.cancel()
                                cont.resume(throwing: err)
                            }
                        case .cancelled:
                            lock.lock()
                            let shouldResume = !finished
                            finished = true
                            lock.unlock()
                            if shouldResume {
                                timer.cancel()
                                connection.stateUpdateHandler = nil
                                cont.resume(throwing: QuicDirectError.closed)
                            }
                        default:
                            break
                        }
                    }
                    connection.start(queue: queue)
                }
            } onCancel: {
                connection.cancel()
                group.cancel()
                incomingCont.finish()
            }
        } catch {
            connection.cancel()
            group.cancel()
            incomingCont.finish()
            throw error
        }

        let stream = QuicDirectStream(
            connection: connection,
            queue: queue,
            group: group,
            incomingContinuation: incomingCont
        )
        return (stream, incomingStream)
    }

    private static func dial(
        host: String,
        port: NWEndpoint.Port,
        alpn: String,
        expectedCertSHA256: String,
        localPort: UInt16? = nil,
        timeoutSeconds: Double
    ) async throws -> QuicDirectStream {
        let queue = DispatchQueue(label: "com.harnessgroup.quic.\(UUID().uuidString)")
        let params = makeParameters(
            host: host,
            alpn: alpn,
            expectedCertSHA256: expectedCertSHA256,
            localPort: localPort,
            queue: queue,
            multiplex: false
        )
        let connection = NWConnection(host: NWEndpoint.Host(host), port: port, using: params)

        try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { (cont: CheckedContinuation<Void, Error>) in
                let lock = NSLock()
                var finished = false

                let timer = DispatchSource.makeTimerSource(queue: queue)
                timer.schedule(deadline: .now() + timeoutSeconds)
                timer.setEventHandler {
                    lock.lock()
                    let shouldResume = !finished
                    finished = true
                    lock.unlock()
                    if shouldResume {
                        connection.stateUpdateHandler = nil
                        connection.cancel()
                        cont.resume(throwing: QuicDirectError.handshakeTimeout)
                    }
                }
                timer.resume()

                connection.stateUpdateHandler = { state in
                    switch state {
                    case .ready:
                        lock.lock()
                        let shouldResume = !finished
                        finished = true
                        lock.unlock()
                        if shouldResume {
                            timer.cancel()
                            connection.stateUpdateHandler = nil
                            cont.resume()
                        }
                    case .failed(let err):
                        lock.lock()
                        let shouldResume = !finished
                        finished = true
                        lock.unlock()
                        if shouldResume {
                            timer.cancel()
                            connection.stateUpdateHandler = nil
                            connection.cancel()
                            cont.resume(throwing: err)
                        }
                    case .cancelled:
                        lock.lock()
                        let shouldResume = !finished
                        finished = true
                        lock.unlock()
                        if shouldResume {
                            timer.cancel()
                            connection.stateUpdateHandler = nil
                            cont.resume(throwing: QuicDirectError.closed)
                        }
                    default:
                        break
                    }
                }
                connection.start(queue: queue)
            }
        } onCancel: {
            connection.cancel()
        }

        return QuicDirectStream(connection: connection, queue: queue)
    }

    func close() {
        stateLock.lock()
        let already = closed
        closed = true
        stateLock.unlock()
        if !already {
            incomingContinuation?.finish()
            connection.cancel()
            group?.cancel()
        }
    }

    func writeAll(_ data: Data) async throws {
        guard !data.isEmpty else { return }
        try await withCheckedThrowingContinuation { (cont: CheckedContinuation<Void, Error>) in
            connection.send(content: data, completion: .contentProcessed { error in
                if let error {
                    cont.resume(throwing: error)
                } else {
                    cont.resume()
                }
            })
        }
    }

    func finishWrite() async {
        await withCheckedContinuation { (cont: CheckedContinuation<Void, Never>) in
            connection.send(
                content: nil,
                contentContext: .finalMessage,
                isComplete: true,
                completion: .contentProcessed { _ in cont.resume() }
            )
        }
    }

    /// Compacts `readBuffer` under `stateLock` so repeated `removeFirst` calls
    /// do not retain arbitrarily large underlying Data slices (item 68).
    private func compactReadBufferLocked() {
        if readBuffer.isEmpty {
            readBuffer = Data()
        } else if readBuffer.startIndex > 64 * 1024 {
            readBuffer = Data(readBuffer)
        }
    }

    /// Reads the next raw chunk from the QUIC stream, or returns `nil` on clean EOF.
    func readChunk(maxLength: Int = 256 * 1024) async throws -> Data? {
        let buffered: Data? = stateLock.withLock {
            guard !readBuffer.isEmpty else { return nil }
            let take = min(readBuffer.count, maxLength)
            let chunk = Data(readBuffer.prefix(take))
            readBuffer.removeFirst(take)
            compactReadBufferLocked()
            return chunk
        }
        if let buffered {
            return buffered
        }
        let isEOF = stateLock.withLock { reachedEOF }
        if isEOF { return nil }
        let (chunk, isComplete) = try await receiveRaw(maxLength: maxLength)
        if isComplete {
            stateLock.withLock { reachedEOF = true }
        }
        if chunk.isEmpty && isComplete { return nil }
        return chunk
    }

    func readExact(_ count: Int) async throws -> Data {
        guard count > 0 else { return Data() }
        while true {
            let (ready, isEOF, needed) = stateLock.withLock { () -> (Data?, Bool, Int) in
                if readBuffer.count >= count {
                    let out = Data(readBuffer.prefix(count))
                    readBuffer.removeFirst(count)
                    compactReadBufferLocked()
                    return (out, false, 0)
                }
                return (nil, reachedEOF, count - readBuffer.count)
            }
            if let ready { return ready }
            if isEOF { throw QuicDirectError.closed }
            let (chunk, isComplete) = try await receiveRaw(maxLength: max(needed, 64 * 1024))
            stateLock.withLock {
                if !chunk.isEmpty {
                    readBuffer.append(chunk)
                }
                if isComplete {
                    reachedEOF = true
                }
            }
            if chunk.isEmpty && isComplete {
                break
            }
        }
        let out: Data? = stateLock.withLock {
            guard readBuffer.count >= count else { return nil }
            let res = Data(readBuffer.prefix(count))
            readBuffer.removeFirst(count)
            compactReadBufferLocked()
            return res
        }
        guard let out else { throw QuicDirectError.closed }
        return out
    }

    private func receiveRaw(maxLength: Int) async throws -> (Data, Bool) {
        try await withCheckedThrowingContinuation { (cont: CheckedContinuation<(Data, Bool), Error>) in
            connection.receive(minimumIncompleteLength: 1, maximumLength: maxLength) { data, _, isComplete, error in
                if let error {
                    cont.resume(throwing: error)
                    return
                }
                cont.resume(returning: (data ?? Data(), isComplete))
            }
        }
    }

    func writeJSONFrame<T: Encodable>(_ value: T) async throws {
        let json = try JSONEncoder().encode(value)
        var lenBE = UInt32(json.count).bigEndian
        var frame = Data(bytes: &lenBE, count: 4)
        frame.append(json)
        try await writeAll(frame)
    }

    func readJSONFrame<T: Decodable>(maxLength: Int) async throws -> T {
        let lenBytes = try await readExact(4)
        let len = Int(readUInt32BE(lenBytes, offset: 0))
        guard len > 0, len <= maxLength else {
            throw QuicDirectError.protocolViolation("invalid JSON frame length \(len)")
        }
        let body = try await readExact(len)
        return try JSONDecoder().decode(T.self, from: body)
    }

    func writeTypedFrame(type: UInt8, payload: Data) async throws {
        var lenBE = UInt32(payload.count).bigEndian
        var frame = Data(capacity: 5 + payload.count)
        frame.append(type)
        withUnsafeBytes(of: &lenBE) { frame.append(contentsOf: $0) }
        if !payload.isEmpty {
            frame.append(payload)
        }
        try await writeAll(frame)
    }

    func readTypedFrame(maxLength: Int) async throws -> (UInt8, Data) {
        let header = try await readExact(5)
        let frameType = header[0]
        let len = Int(readUInt32BE(header, offset: 1))
        guard len <= maxLength else {
            throw QuicDirectError.protocolViolation("typed frame exceeds limit (\(len))")
        }
        let payload = len > 0 ? try await readExact(len) : Data()
        return (frameType, payload)
    }
}

private func readUInt32BE(_ data: Data, offset: Int) -> UInt32 {
    let b0 = UInt32(data[data.startIndex + offset])
    let b1 = UInt32(data[data.startIndex + offset + 1])
    let b2 = UInt32(data[data.startIndex + offset + 2])
    let b3 = UInt32(data[data.startIndex + offset + 3])
    return (b0 << 24) | (b1 << 16) | (b2 << 8) | b3
}

private func readUInt64BE(_ data: Data, offset: Int) -> UInt64 {
    let hi = UInt64(readUInt32BE(data, offset: offset))
    let lo = UInt64(readUInt32BE(data, offset: offset + 4))
    return (hi << 32) | lo
}

// MARK: - Scenario 1: Live AI Browser Screencast & Takeover over QUIC

final class QuicBrowserSession: @unchecked Sendable {
    let workerId: String
    let isNatPunched: Bool
    let deltaEnabled: Bool
    let frameStreamsEnabled: Bool
    private let stream: QuicDirectStream
    private let incomingUniStreams: AsyncStream<NWConnection>?

    private init(
        workerId: String,
        isNatPunched: Bool,
        deltaEnabled: Bool,
        frameStreamsEnabled: Bool,
        stream: QuicDirectStream,
        incomingUniStreams: AsyncStream<NWConnection>?
    ) {
        self.workerId = workerId
        self.isNatPunched = isNatPunched
        self.deltaEnabled = deltaEnabled
        self.frameStreamsEnabled = frameStreamsEnabled
        self.stream = stream
        self.incomingUniStreams = incomingUniStreams
    }

    static func open(
        info: QuicDirectInfoDTO,
        sessionID: String,
        localPort: UInt16? = nil,
        natPunched: Bool = false
    ) async throws -> QuicBrowserSession {
        let header = QuicStreamOpenHeader(
            token: info.token ?? "",
            kind: "browser",
            session_id: sessionID,
            supports_delta: true,
            supports_frame_streams: true
        )
        let (stream, ack, connectedHost, incoming) = try await QuicDirectStream.openMultiplexed(
            info: info,
            header: header,
            localPort: localPort
        )
        return QuicBrowserSession(
            workerId: info.workerId,
            isNatPunched: natPunched && !StunCodec.isPrivateOrLoopbackHost(connectedHost),
            deltaEnabled: ack.delta_enabled ?? false,
            frameStreamsEnabled: ack.frame_streams_enabled ?? false,
            stream: stream,
            incomingUniStreams: incoming
        )
    }

    private enum IncomingUniStreamResult: Sendable {
        case frame(UInt8, Data)
        case reset(partialBytes: Int)
    }

    private final class FrameDeliveryState: @unchecked Sendable {
        private let lock = NSLock()
        private var stats = BrowserFrameStatsTracker()
        private var highestDeliveredSeq: UInt64 = 0
        private let sessionID: String
        private let workerID: String
        private let deltaEnabled: Bool
        private let frameStreamsEnabled: Bool

        init(sessionID: String, workerID: String, deltaEnabled: Bool, frameStreamsEnabled: Bool) {
            self.sessionID = sessionID
            self.workerID = workerID
            self.deltaEnabled = deltaEnabled
            self.frameStreamsEnabled = frameStreamsEnabled
        }

        func resetSequence() {
            lock.withLock {
                highestDeliveredSeq = 0
            }
        }

        func recordStreamReset(partialBytes: Int) {
            let fields: [String: Any]? = lock.withLock {
                stats.recordStreamReset(partialBytes: partialBytes)
                if stats.shouldReport(nowUptime: ProcessInfo.processInfo.systemUptime) {
                    return stats.diagFields(
                        sessionID: sessionID,
                        workerID: workerID,
                        deltaEnabled: deltaEnabled,
                        frameStreamsEnabled: frameStreamsEnabled
                    )
                }
                return nil
            }
            if let fields {
                ClientDiag.log("browser_quic_client_stats", fields: fields)
            }
        }

        func acceptAndRecordFrame(
            seq: UInt64,
            isDelta: Bool,
            byteCount: Int,
            timestampUnixMs: Int64
        ) -> Bool {
            let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
            let (accepted, fields): (Bool, [String: Any]?) = lock.withLock {
                if seq > 0 && seq <= highestDeliveredSeq {
                    stats.recordOutOfOrderDropped()
                    let report = stats.shouldReport(nowUptime: ProcessInfo.processInfo.systemUptime)
                        ? stats.diagFields(
                            sessionID: sessionID,
                            workerID: workerID,
                            deltaEnabled: deltaEnabled,
                            frameStreamsEnabled: frameStreamsEnabled
                        )
                        : nil
                    return (false, report)
                }
                if seq > highestDeliveredSeq {
                    highestDeliveredSeq = seq
                }
                stats.recordFrame(
                    isDelta: isDelta,
                    byteCount: byteCount,
                    timestampUnixMs: timestampUnixMs,
                    nowUnixMs: nowMs
                )
                let report = stats.shouldReport(nowUptime: ProcessInfo.processInfo.systemUptime)
                    ? stats.diagFields(
                        sessionID: sessionID,
                        workerID: workerID,
                        deltaEnabled: deltaEnabled,
                        frameStreamsEnabled: frameStreamsEnabled
                    )
                    : nil
                return (true, report)
            }
            if let fields {
                ClientDiag.log("browser_quic_client_stats", fields: fields)
            }
            return accepted
        }

        func logFinalIfNeeded() {
            let fields: [String: Any]? = lock.withLock {
                guard stats.totalFrames > 0 || stats.staleDropped > 0 || stats.streamResetCount > 0 || stats.outOfOrderDropped > 0 else {
                    return nil
                }
                return stats.diagFields(
                    sessionID: sessionID,
                    workerID: workerID,
                    deltaEnabled: deltaEnabled,
                    frameStreamsEnabled: frameStreamsEnabled
                )
            }
            if let fields {
                ClientDiag.log("browser_quic_client_stats", fields: fields)
            }
        }
    }

    private static func readIncomingFrameStream(
        _ conn: NWConnection,
        queue: DispatchQueue,
        maxLength: Int = 16 * 1024 * 1024
    ) async -> IncomingUniStreamResult {
        conn.start(queue: queue)
        defer { conn.cancel() }

        var buffer = Data()
        while !Task.isCancelled {
            do {
                let (chunk, isComplete) = try await withTaskCancellationHandler {
                    try await withCheckedThrowingContinuation { (cont: CheckedContinuation<(Data, Bool), Error>) in
                        conn.receive(minimumIncompleteLength: 1, maximumLength: 256 * 1024) { content, _, isComplete, error in
                            if let error {
                                cont.resume(throwing: error)
                            } else {
                                cont.resume(returning: (content ?? Data(), isComplete))
                            }
                        }
                    }
                } onCancel: {
                    conn.cancel()
                }
                if !chunk.isEmpty {
                    buffer.append(chunk)
                    if buffer.count > maxLength + 5 {
                        return .reset(partialBytes: buffer.count)
                    }
                }
                if isComplete {
                    break
                }
            } catch {
                return .reset(partialBytes: buffer.count)
            }
        }

        guard buffer.count >= 5 else {
            return .reset(partialBytes: buffer.count)
        }
        let frameType = buffer[0]
        let payloadLen = Int(readUInt32BE(buffer, offset: 1))
        guard payloadLen > 0, payloadLen <= maxLength, buffer.count >= 5 + payloadLen else {
            return .reset(partialBytes: buffer.count)
        }
        return .frame(frameType, buffer.subdata(in: 5..<(5 + payloadLen)))
    }

    private static func decodeAndYieldFrame(
        frameType: UInt8,
        payload: Data,
        sessionID: String,
        deliveryState: FrameDeliveryState,
        continuation: AsyncThrowingStream<BrowserStreamEventDTO, Error>.Continuation
    ) {
        if frameType == QuicDirectStream.frameBrowserDeltaJpeg,
           let ev = BrowserDeltaFrameCodec.decode(payload, sessionID: sessionID) {
            let isDelta = !(ev.framePatch?.isKeyframe ?? true)
            if deliveryState.acceptAndRecordFrame(
                seq: ev.frameSeq,
                isDelta: isDelta,
                byteCount: ev.jpegFrame?.count ?? 0,
                timestampUnixMs: ev.timestampUnixMs
            ) {
                continuation.yield(ev)
            }
        } else if frameType == QuicDirectStream.frameBrowserJpegOrPtyResize, payload.count > 16 {
            let seq = readUInt64BE(payload, offset: 0)
            let width = Double(readUInt32BE(payload, offset: 8))
            let height = Double(readUInt32BE(payload, offset: 12))
            let jpeg = payload.subdata(in: 16..<payload.count)
            if deliveryState.acceptAndRecordFrame(
                seq: seq,
                isDelta: false,
                byteCount: jpeg.count,
                timestampUnixMs: 0
            ) {
                var ev = BrowserStreamEventDTO()
                ev.sessionId = sessionID
                ev.jpegFrame = jpeg
                ev.frameWidth = width
                ev.frameHeight = height
                ev.frameSeq = seq
                continuation.yield(ev)
            }
        }
    }

    func events(sessionID: String) -> AsyncThrowingStream<BrowserStreamEventDTO, Error> {
        let stream = self.stream
        let workerId = self.workerId
        let deltaEnabled = self.deltaEnabled
        let frameStreamsEnabled = self.frameStreamsEnabled
        let incomingUniStreams = self.incomingUniStreams
        return AsyncThrowingStream { continuation in
            let deliveryState = FrameDeliveryState(
                sessionID: sessionID,
                workerID: workerId,
                deltaEnabled: deltaEnabled,
                frameStreamsEnabled: frameStreamsEnabled
            )
            let uniTask: Task<Void, Never>? = frameStreamsEnabled ? incomingUniStreams.map { incoming in
                let uniQueue = DispatchQueue(
                    label: "com.harnessgroup.quic.browser.uni.\(UUID().uuidString)",
                    attributes: .concurrent
                )
                return Task {
                    await withTaskGroup(of: Void.self) { group in
                        for await uniConn in incoming {
                            if Task.isCancelled {
                                uniConn.cancel()
                                break
                            }
                            group.addTask {
                                let result = await Self.readIncomingFrameStream(uniConn, queue: uniQueue)
                                switch result {
                                case .frame(let frameType, let payload):
                                    Self.decodeAndYieldFrame(
                                        frameType: frameType,
                                        payload: payload,
                                        sessionID: sessionID,
                                        deliveryState: deliveryState,
                                        continuation: continuation
                                    )
                                case .reset(let partialBytes):
                                    deliveryState.recordStreamReset(partialBytes: partialBytes)
                                }
                            }
                        }
                        group.cancelAll()
                    }
                }
            } : nil

            let task = Task {
                let decoder = JSONDecoder()
                defer {
                    uniTask?.cancel()
                    deliveryState.logFinalIfNeeded()
                }
                do {
                    while !Task.isCancelled {
                        let (frameType, payload) = try await stream.readTypedFrame(maxLength: 16 * 1024 * 1024)
                        if frameType == QuicDirectStream.frameJsonOrData {
                            if let state = try? decoder.decode(BrowserPageStateDTO.self, from: payload) {
                                if !state.active {
                                    deliveryState.resetSequence()
                                }
                                var ev = BrowserStreamEventDTO()
                                ev.sessionId = state.sessionId.isEmpty ? sessionID : state.sessionId
                                ev.state = state
                                continuation.yield(ev)
                            }
                        } else {
                            Self.decodeAndYieldFrame(
                                frameType: frameType,
                                payload: payload,
                                sessionID: sessionID,
                                deliveryState: deliveryState,
                                continuation: continuation
                            )
                        }
                    }
                    continuation.finish()
                } catch {
                    if Task.isCancelled {
                        continuation.finish()
                    } else {
                        continuation.finish(throwing: error)
                    }
                }
            }
            continuation.onTermination = { _ in
                uniTask?.cancel()
                task.cancel()
                stream.close()
            }
        }
    }

    private let writeLock = NSLock()
    private var lastWriteTask: Task<Void, Never>?

    private func enqueueWrite(_ payload: Data) async throws {
        let prev = writeLock.withLock { lastWriteTask }
        let task = Task<Void, Error> {
            _ = await prev?.value
            try await stream.writeTypedFrame(type: QuicDirectStream.frameJsonOrData, payload: payload)
        }
        writeLock.withLock {
            lastWriteTask = Task { _ = try? await task.value }
        }
        try await task.value
    }

    func sendController(_ controller: BrowserControllerDTO) async throws {
        struct Payload: Encodable {
            let action = "set_controller"
            let controller: String
        }
        let body = try JSONEncoder().encode(Payload(controller: controller.rawValue))
        try await enqueueWrite(body)
    }

    func sendInput(_ input: BrowserInputEventDTO) async throws {
        struct Payload: Encodable {
            let action = "input"
            let input: BrowserInputEventDTO
        }
        let body = try JSONEncoder().encode(Payload(input: input))
        try await enqueueWrite(body)
    }

    func close() {
        stream.close()
    }
}

// MARK: - Scenario 2: Direct Artifact Pull over QUIC (Offset Resume + SHA-256)

enum QuicArtifactDownloader {
    @discardableResult
    static func download(
        info: QuicDirectInfoDTO,
        item: ArtifactDTO,
        to destination: URL,
        localPort: UInt16? = nil,
        natPunched: Bool = false,
        onConnected: (@Sendable (Bool) async -> Void)? = nil,
        progress: @Sendable (Int64) async -> Void
    ) async throws -> Bool {
        guard item.expiry > Date() else { throw ArtifactError.expired }
        let part = item.partialURL(for: destination)
        guard part != destination else { throw ArtifactError.invalid }

        let fd = open(part.path, O_CREAT | O_RDWR | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK, 0o600)
        guard fd >= 0 else { throw ArtifactError.partial }
        let file = FileHandle(fileDescriptor: fd, closeOnDealloc: true)
        defer { try? file.close() }

        var statInfo = stat()
        guard fstat(fd, &statInfo) == 0,
              statInfo.st_mode & S_IFMT == S_IFREG,
              statInfo.st_nlink == 1,
              flock(fd, LOCK_EX | LOCK_NB) == 0 else {
            throw ArtifactError.partial
        }

        if statInfo.st_size > item.sizeBytes {
            try file.truncate(atOffset: 0)
        }
        var offset = Int64(try file.seekToEnd())
        await progress(offset)
        var usedNatPunch = false

        if offset < item.sizeBytes {
            let header = QuicStreamOpenHeader(
                token: info.token ?? "",
                kind: "artifact",
                session_id: info.sessionID,
                artifact_id: item.id,
                offset: UInt64(max(0, offset))
            )
            let (stream, ack, connectedHost) = try await QuicDirectStream.open(info: info, header: header, localPort: localPort)
            defer { stream.close() }
            usedNatPunch = natPunched && !StunCodec.isPrivateOrLoopbackHost(connectedHost)
            await onConnected?(usedNatPunch)

            if let total = ack.total_size, Int64(total) != item.sizeBytes {
                throw QuicDirectError.protocolViolation("artifact size mismatch (\(total) vs \(item.sizeBytes))")
            }

            while offset < item.sizeBytes {
                try Task.checkCancellation()
                guard let chunk = try await stream.readChunk(maxLength: 256 * 1024) else {
                    break
                }
                if chunk.isEmpty { continue }
                try file.write(contentsOf: chunk)
                offset += Int64(chunk.count)
                await progress(offset)
            }
        }

        guard offset == item.sizeBytes else {
            throw QuicDirectError.closed
        }

        try file.seek(toOffset: 0)
        var hash = SHA256()
        while let block = try file.read(upToCount: 1024 * 1024), !block.isEmpty {
            try Task.checkCancellation()
            hash.update(data: block)
        }
        let actualSHA = hash.finalize().map { String(format: "%02x", $0) }.joined()
        guard actualSHA == item.sha256 else {
            try file.truncate(atOffset: 0)
            throw ArtifactError.checksum
        }
        try Task.checkCancellation()
        try file.synchronize()
        guard rename(part.path, destination.path) == 0 else {
            throw ArtifactError.partial
        }
        return usedNatPunch
    }
}

// MARK: - Scenario 3A: Local TCP Port Forwarder -> Worker Loopback over QUIC

final class QuicPortForwarder: @unchecked Sendable {
    let localPort: UInt16
    let remoteHost: String
    let remotePort: UInt16
    private let fetchPrepared: @Sendable () async throws -> PreparedDirectConnection
    private let queue: DispatchQueue
    private let listener: NWListener
    private let lock = NSLock()
    private var activeConnections = 0
    private var onStatsChanged: (@Sendable (Int) -> Void)?

    init(
        fetchPrepared: @escaping @Sendable () async throws -> PreparedDirectConnection,
        localPort: UInt16,
        remoteHost: String = "127.0.0.1",
        remotePort: UInt16,
        onStatsChanged: (@Sendable (Int) -> Void)? = nil
    ) throws {
        guard let nwPort = NWEndpoint.Port(rawValue: localPort) else {
            throw QuicDirectError.invalidURL
        }
        self.fetchPrepared = fetchPrepared
        self.localPort = localPort
        self.remoteHost = remoteHost
        self.remotePort = remotePort
        self.onStatsChanged = onStatsChanged
        self.queue = DispatchQueue(label: "com.harnessgroup.quic.portfwd.\(localPort)")

        let params = NWParameters.tcp
        params.allowLocalEndpointReuse = true
        params.requiredLocalEndpoint = NWEndpoint.hostPort(host: .ipv4(.loopback), port: nwPort)
        self.listener = try NWListener(using: params)
    }

    func start() async throws {
        try await withCheckedThrowingContinuation { (cont: CheckedContinuation<Void, Error>) in
            let readyLock = NSLock()
            var settled = false

            listener.stateUpdateHandler = { state in
                switch state {
                case .ready:
                    readyLock.lock()
                    let shouldResume = !settled
                    settled = true
                    readyLock.unlock()
                    if shouldResume { cont.resume() }
                case .failed(let err):
                    readyLock.lock()
                    let shouldResume = !settled
                    settled = true
                    readyLock.unlock()
                    if shouldResume { cont.resume(throwing: err) }
                default:
                    break
                }
            }

            listener.newConnectionHandler = { [weak self] tcpConn in
                self?.handleIncomingTCP(tcpConn)
            }
            listener.start(queue: queue)
        }
    }

    func stop() {
        listener.cancel()
    }

    private func adjustActive(_ delta: Int) {
        lock.lock()
        activeConnections = max(0, activeConnections + delta)
        let snapshot = activeConnections
        lock.unlock()
        onStatsChanged?(snapshot)
    }

    private func handleIncomingTCP(_ tcp: NWConnection) {
        let fetchPrepared = self.fetchPrepared
        let remoteHost = self.remoteHost
        let remotePort = self.remotePort
        tcp.start(queue: queue)
        adjustActive(1)

        Task {
            defer {
                tcp.cancel()
                self.adjustActive(-1)
            }
            do {
                let prepared = try await fetchPrepared()
                let info = prepared.info
                let header = QuicStreamOpenHeader(
                    token: info.token ?? "",
                    kind: "port_forward",
                    session_id: info.sessionID,
                    target_host: remoteHost,
                    target_port: remotePort
                )
                let (quicStream, _, _) = try await QuicDirectStream.open(info: info, header: header, localPort: prepared.localPort)
                defer { quicStream.close() }

                await withTaskGroup(of: Void.self) { group in
                    // TCP -> QUIC
                    group.addTask {
                        while !Task.isCancelled {
                            guard let chunk = await Self.receiveTCP(tcp) else { break }
                            if chunk.isEmpty { continue }
                            if (try? await quicStream.writeAll(chunk)) == nil { break }
                        }
                        await quicStream.finishWrite()
                    }
                    // QUIC -> TCP
                    group.addTask {
                        while !Task.isCancelled {
                            guard let chunk = try? await quicStream.readChunk(maxLength: 64 * 1024) else { break }
                            if chunk.isEmpty { continue }
                            if await !Self.sendTCP(tcp, data: chunk) { break }
                        }
                        tcp.send(content: nil, contentContext: .finalMessage, isComplete: true, completion: .idempotent)
                    }
                    await group.waitForAll()
                }
            } catch {
                // Connection closed or target port not listening on Worker
            }
        }
    }

    private static func receiveTCP(_ conn: NWConnection) async -> Data? {
        await withCheckedContinuation { cont in
            conn.receive(minimumIncompleteLength: 1, maximumLength: 64 * 1024) { data, _, isComplete, error in
                if error != nil {
                    cont.resume(returning: nil)
                    return
                }
                if let data, !data.isEmpty {
                    cont.resume(returning: data)
                } else if isComplete {
                    cont.resume(returning: nil)
                } else {
                    cont.resume(returning: Data())
                }
            }
        }
    }

    private static func sendTCP(_ conn: NWConnection, data: Data) async -> Bool {
        await withCheckedContinuation { cont in
            conn.send(content: data, completion: .contentProcessed { error in
                cont.resume(returning: error == nil)
            })
        }
    }
}

// MARK: - Scenario 3B: Interactive PTY Terminal over QUIC

enum QuicPtyOutput: Sendable {
    case data(Data)
    case exited(Int32)
}

final class QuicPtySession: @unchecked Sendable {
    let shell: String
    let cwd: String
    let isNatPunched: Bool
    private let stream: QuicDirectStream

    private init(shell: String, cwd: String, isNatPunched: Bool, stream: QuicDirectStream) {
        self.shell = shell
        self.cwd = cwd
        self.isNatPunched = isNatPunched
        self.stream = stream
    }

    static func open(
        info: QuicDirectInfoDTO,
        cwd: String = "",
        cols: UInt16 = 100,
        rows: UInt16 = 28,
        shell: String = "",
        localPort: UInt16? = nil,
        natPunched: Bool = false
    ) async throws -> QuicPtySession {
        let header = QuicStreamOpenHeader(
            token: info.token ?? "",
            kind: "pty",
            session_id: info.sessionID,
            cwd: cwd.isEmpty ? nil : cwd,
            cols: cols,
            rows: rows,
            shell: shell.isEmpty ? nil : shell
        )
        let (stream, ack, connectedHost) = try await QuicDirectStream.open(info: info, header: header, localPort: localPort)
        return QuicPtySession(
            shell: ack.shell ?? "/bin/sh",
            cwd: ack.cwd ?? "~",
            isNatPunched: natPunched && !StunCodec.isPrivateOrLoopbackHost(connectedHost),
            stream: stream
        )
    }

    func outputStream() -> AsyncThrowingStream<QuicPtyOutput, Error> {
        let stream = self.stream
        return AsyncThrowingStream { continuation in
            let task = Task {
                struct ExitPayload: Decodable { let exit_code: Int32 }
                do {
                    while !Task.isCancelled {
                        let (frameType, payload) = try await stream.readTypedFrame(maxLength: 2 * 1024 * 1024)
                        if frameType == QuicDirectStream.frameJsonOrData {
                            continuation.yield(.data(payload))
                        } else if frameType == QuicDirectStream.framePtyExit {
                            let code = (try? JSONDecoder().decode(ExitPayload.self, from: payload))?.exit_code ?? 0
                            continuation.yield(.exited(code))
                            break
                        }
                    }
                    continuation.finish()
                } catch {
                    if Task.isCancelled {
                        continuation.finish()
                    } else {
                        continuation.finish(throwing: error)
                    }
                }
            }
            continuation.onTermination = { _ in
                task.cancel()
                stream.close()
            }
        }
    }

    func sendInput(_ data: Data) async throws {
        try await stream.writeTypedFrame(type: QuicDirectStream.frameJsonOrData, payload: data)
    }

    func sendText(_ text: String) async throws {
        guard let data = text.data(using: .utf8) else { return }
        try await sendInput(data)
    }

    func resize(cols: UInt16, rows: UInt16) async throws {
        var cBE = cols.bigEndian
        var rBE = rows.bigEndian
        var payload = Data(capacity: 4)
        withUnsafeBytes(of: &cBE) { payload.append(contentsOf: $0) }
        withUnsafeBytes(of: &rBE) { payload.append(contentsOf: $0) }
        try await stream.writeTypedFrame(type: QuicDirectStream.frameBrowserJpegOrPtyResize, payload: payload)
    }

    func close() {
        stream.close()
    }
}
