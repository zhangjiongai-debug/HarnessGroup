import Foundation
import Network

// MARK: - Control Plane Relay DTOs

struct RelayWorkerInfoDTO: Codable, Equatable, Identifiable, Sendable {
    var id: String { workerId }
    var workerId: String
    var hostname: String
    var os: String
    var arch: String
    var online: Bool
    var relayReady: Bool

    enum CodingKeys: String, CodingKey {
        case workerId = "worker_id"
        case hostname
        case os
        case arch
        case online
        case relayReady = "relay_ready"
    }
}

struct RelayWorkersResponseDTO: Codable, Equatable, Sendable {
    var available: Bool
    var reason: String?
    var defaultWorkerId: String?
    var workers: [RelayWorkerInfoDTO]?

    enum CodingKeys: String, CodingKey {
        case available
        case reason
        case defaultWorkerId = "default_worker_id"
        case workers
    }
}

enum RelayStreamError: LocalizedError {
    case invalidURL
    case unavailable(String)
    case rejected(String)
    case protocolViolation(String)
    case closed

    var errorDescription: String? {
        switch self {
        case .invalidURL: return "控制层中继地址无效"
        case .unavailable(let msg): return msg.isEmpty ? "控制层中继不可用" : msg
        case .rejected(let msg): return "工作节点拒绝中继连接：\(msg)"
        case .protocolViolation(let msg): return "中继协议解析错误：\(msg)"
        case .closed: return "控制层中继连接已关闭"
        }
    }
}

struct TransportConfigDTO: Codable, Equatable, Sendable {
    var quicDirectEnabled: Bool
    var configured: Bool? = nil

    enum CodingKeys: String, CodingKey {
        case quicDirectEnabled = "quic_direct_enabled"
        case configured
    }
}

extension HarnessConnectClient {
    /// Queries Control Plane `GET /api/v1/transport/config` for online transport configuration.
    func fetchTransportConfig() async throws -> TransportConfigDTO {
        guard let url = URL(string: baseURL + "/api/v1/transport/config") else {
            throw RelayStreamError.invalidURL
        }
        var request = URLRequest(url: url)
        request.httpMethod = "GET"
        request.timeoutInterval = 8
        let (data, response) = try await URLSession.shared.data(for: request)
        guard let http = response as? HTTPURLResponse else {
            throw RelayStreamError.unavailable("无法连接到控制层")
        }
        guard http.statusCode == 200 else {
            let text = String(data: data, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            throw RelayStreamError.unavailable(text.isEmpty ? "控制层暂不支持在线传输配置 (HTTP \(http.statusCode))" : text)
        }
        return try JSONDecoder().decode(TransportConfigDTO.self, from: data)
    }

    /// Updates Control Plane `POST /api/v1/transport/config` (persisted in SQLite and broadcast live to Workers).
    func updateTransportConfig(quicDirectEnabled: Bool) async throws -> TransportConfigDTO {
        guard let url = URL(string: baseURL + "/api/v1/transport/config") else {
            throw RelayStreamError.invalidURL
        }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.timeoutInterval = 8
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        request.httpBody = try JSONEncoder().encode(TransportConfigDTO(quicDirectEnabled: quicDirectEnabled))
        let (data, response) = try await URLSession.shared.data(for: request)
        guard let http = response as? HTTPURLResponse else {
            throw RelayStreamError.unavailable("无法连接到控制层")
        }
        guard http.statusCode == 200 else {
            let text = String(data: data, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            throw RelayStreamError.unavailable(text.isEmpty ? "保存传输配置失败 (HTTP \(http.statusCode))" : text)
        }
        return try JSONDecoder().decode(TransportConfigDTO.self, from: data)
    }

    /// Queries Control Plane `POST /api/v1/relay/workers` for workers connected to the relay channel.
    func fetchRelayWorkers(sessionID: String = "", workerID: String = "") async throws -> RelayWorkersResponseDTO {
        guard let url = URL(string: baseURL + "/api/v1/relay/workers") else {
            throw RelayStreamError.invalidURL
        }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.timeoutInterval = 8
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        let body: [String: String] = [
            "session_id": sessionID,
            "worker_id": workerID,
        ]
        request.httpBody = try JSONSerialization.data(withJSONObject: body)
        let (data, response) = try await URLSession.shared.data(for: request)
        guard let http = response as? HTTPURLResponse else {
            throw RelayStreamError.unavailable("无法连接到控制层")
        }
        guard http.statusCode == 200 else {
            let text = String(data: data, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            throw RelayStreamError.unavailable(text.isEmpty ? "控制层暂不支持中继接口 (HTTP \(http.statusCode))" : text)
        }
        return try JSONDecoder().decode(RelayWorkersResponseDTO.self, from: data)
    }
}

// MARK: - Binary Wire Frame Parser

/// Incremental decoder for `application/x-harness-relay` frames: `[type: 1B][len: 4B BE][payload]`.
struct RelayFrameParser {
    static let wireKeepalive: UInt8 = 0
    static let wireControlJSON: UInt8 = 1
    static let wireData: UInt8 = 2
    static let maxFrameBytes = 16 * 1024 * 1024

    private var buffer = Data()

    mutating func append(_ chunk: Data) {
        buffer.append(chunk)
    }

    mutating func appendByte(_ byte: UInt8) {
        buffer.append(byte)
    }

    mutating func nextFrame() throws -> (type: UInt8, payload: Data)? {
        guard buffer.count >= 5 else { return nil }
        let start = buffer.startIndex
        let frameType = buffer[start]
        let b1 = UInt32(buffer[start + 1]) << 24
        let b2 = UInt32(buffer[start + 2]) << 16
        let b3 = UInt32(buffer[start + 3]) << 8
        let b4 = UInt32(buffer[start + 4])
        let len = Int(b1 | b2 | b3 | b4)
        guard len <= Self.maxFrameBytes else {
            throw RelayStreamError.protocolViolation("frame length exceeds limit (\(len))")
        }
        guard buffer.count >= 5 + len else { return nil }
        let payload = len > 0 ? buffer.subdata(in: (start + 5)..<(start + 5 + len)) : Data()
        buffer.removeSubrange(start..<(start + 5 + len))
        if buffer.isEmpty {
            buffer = Data()
        } else if buffer.startIndex > 64 * 1024 {
            buffer = Data(buffer)
        }
        return (frameType, payload)
    }
}

fileprivate struct RelayControlMsgDTO: Codable, Sendable {
    var op: String?
    var stream_id: String?
    var worker_id: String?
    var kind: String?
    var session_id: String?
    var target_host: String?
    var target_port: UInt16?
    var cwd: String?
    var cols: UInt16?
    var rows: UInt16?
    var shell: String?
    var ok: Bool?
    var error: String?
    var exit_code: Int32?
}

fileprivate struct RelayStreamOpenRequestDTO: Encodable, Sendable {
    var session_id: String
    var worker_id: String
    var kind: String
    var target_host: String?
    var target_port: UInt16?
    var cwd: String?
    var cols: UInt16?
    var rows: UInt16?
    var shell: String?
}

enum RelayDownlinkEvent: Sendable {
    case data(Data)
    case halfClose
    case exited(Int32)
    case closed
}

// MARK: - Control-Plane Relayed Bidirectional Stream

/// Wraps a single bidirectional stream proxied through `harness-control` (`/api/v1/relay/stream/*`).
final class RelayStreamConnection: @unchecked Sendable {
    private static let streamSession: URLSession = URLSession(
        configuration: HarnessConnectClient.makeStreamingConfiguration()
    )
    private static let sendSession: URLSession = URLSession(
        configuration: HarnessConnectClient.makeUnaryConfiguration()
    )

    let baseURL: String
    let streamID: String
    let workerID: String
    let shell: String
    let cwd: String

    private let lock = NSLock()
    private var closed = false
    private var lastWriteTask: Task<Void, Never>?
    private var readerTask: Task<Void, Never>?
    private let eventsStream: AsyncThrowingStream<RelayDownlinkEvent, Error>

    private init(
        baseURL: String,
        streamID: String,
        workerID: String,
        shell: String,
        cwd: String,
        eventsStream: AsyncThrowingStream<RelayDownlinkEvent, Error>
    ) {
        self.baseURL = baseURL
        self.streamID = streamID
        self.workerID = workerID
        self.shell = shell
        self.cwd = cwd
        self.eventsStream = eventsStream
    }

    fileprivate static func open(
        baseURL: String,
        request payload: RelayStreamOpenRequestDTO
    ) async throws -> RelayStreamConnection {
        guard let url = URL(string: baseURL + "/api/v1/relay/stream/open") else {
            throw RelayStreamError.invalidURL
        }
        var req = URLRequest(url: url)
        req.httpMethod = "POST"
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        req.httpBody = try JSONEncoder().encode(payload)

        let (bytes, response) = try await Self.streamSession.bytes(for: req)
        guard let http = response as? HTTPURLResponse else {
            throw RelayStreamError.unavailable("无效的控制层响应")
        }
        guard http.statusCode == 200 else {
            var errData = Data()
            for try await b in bytes {
                errData.append(b)
                if errData.count >= 4096 { break }
            }
            let msg = String(data: errData, encoding: .utf8)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            throw RelayStreamError.rejected(msg.isEmpty ? "HTTP \(http.statusCode)" : msg)
        }

        let headerStreamID = http.value(forHTTPHeaderField: "X-Harness-Relay-Stream-Id") ?? ""
        let headerWorkerID = http.value(forHTTPHeaderField: "X-Harness-Relay-Worker-Id") ?? payload.worker_id

        var iterator = bytes.makeAsyncIterator()
        var parser = RelayFrameParser()
        var openAck: RelayControlMsgDTO?

        while openAck == nil {
            guard let byte = try await iterator.next() else {
                throw RelayStreamError.closed
            }
            parser.appendByte(byte)
            while let frame = try parser.nextFrame() {
                if frame.type == RelayFrameParser.wireKeepalive {
                    continue
                }
                if frame.type == RelayFrameParser.wireControlJSON {
                    openAck = try JSONDecoder().decode(RelayControlMsgDTO.self, from: frame.payload)
                    break
                }
            }
        }

        guard let ack = openAck else {
            throw RelayStreamError.closed
        }
        guard ack.ok == true else {
            throw RelayStreamError.rejected(ack.error ?? "工作节点拒绝连接")
        }

        let resolvedStreamID = !(headerStreamID.isEmpty) ? headerStreamID : (ack.stream_id ?? "")
        guard !resolvedStreamID.isEmpty else {
            throw RelayStreamError.protocolViolation("missing stream_id")
        }
        let resolvedWorkerID = !(headerWorkerID.isEmpty) ? headerWorkerID : (ack.worker_id ?? payload.worker_id)

        var continuationBox: AsyncThrowingStream<RelayDownlinkEvent, Error>.Continuation?
        let stream = AsyncThrowingStream<RelayDownlinkEvent, Error> { cont in
            continuationBox = cont
        }
        let conn = RelayStreamConnection(
            baseURL: baseURL,
            streamID: resolvedStreamID,
            workerID: resolvedWorkerID,
            shell: ack.shell ?? "/bin/sh",
            cwd: ack.cwd ?? "~",
            eventsStream: stream
        )

        let cont = continuationBox
        let initialParser = parser
        let initialIterator = iterator
        let task = Task { [weak conn] in
            var localParser = initialParser
            var localIter = initialIterator
            let decoder = JSONDecoder()
            do {
                // Drain any frames already buffered after open_ack.
                while let frame = try localParser.nextFrame() {
                    if Self.emitFrame(frame, decoder: decoder, continuation: cont) {
                        cont?.finish()
                        return
                    }
                }
                while !Task.isCancelled {
                    guard let byte = try await localIter.next() else { break }
                    localParser.appendByte(byte)
                    while let frame = try localParser.nextFrame() {
                        if Self.emitFrame(frame, decoder: decoder, continuation: cont) {
                            cont?.finish()
                            return
                        }
                    }
                }
                cont?.finish()
            } catch {
                if Task.isCancelled {
                    cont?.finish()
                } else {
                    cont?.finish(throwing: error)
                }
            }
            conn?.markClosedWithoutPost()
        }
        conn.setReaderTask(task)
        cont?.onTermination = { [weak conn] _ in
            conn?.close()
        }
        return conn
    }

    /// Returns `true` when the stream has reached a terminal control frame.
    private static func emitFrame(
        _ frame: (type: UInt8, payload: Data),
        decoder: JSONDecoder,
        continuation: AsyncThrowingStream<RelayDownlinkEvent, Error>.Continuation?
    ) -> Bool {
        switch frame.type {
        case RelayFrameParser.wireKeepalive:
            return false
        case RelayFrameParser.wireData:
            continuation?.yield(.data(frame.payload))
            return false
        case RelayFrameParser.wireControlJSON:
            guard let msg = try? decoder.decode(RelayControlMsgDTO.self, from: frame.payload) else {
                return false
            }
            switch msg.op {
            case "half_close":
                continuation?.yield(.halfClose)
                return false
            case "exit":
                continuation?.yield(.exited(msg.exit_code ?? 0))
                return true
            case "close":
                continuation?.yield(.closed)
                return true
            default:
                return false
            }
        default:
            return false
        }
    }

    private func setReaderTask(_ task: Task<Void, Never>) {
        lock.withLock {
            readerTask = task
        }
    }

    private func markClosedWithoutPost() {
        lock.withLock {
            closed = true
        }
    }

    func events() -> AsyncThrowingStream<RelayDownlinkEvent, Error> {
        eventsStream
    }

    private func enqueuePost(op: String, body: Data = Data(), extraHeaders: [String: String] = [:]) async throws {
        let isClosed = lock.withLock { closed }
        if isClosed && op != "close" {
            throw RelayStreamError.closed
        }
        let prev = lock.withLock { lastWriteTask }
        let baseURL = self.baseURL
        let streamID = self.streamID
        let task = Task<Void, Error> {
            _ = await prev?.value
            guard let url = URL(string: baseURL + "/api/v1/relay/stream/send") else {
                throw RelayStreamError.invalidURL
            }
            var req = URLRequest(url: url)
            req.httpMethod = "POST"
            req.setValue(streamID, forHTTPHeaderField: "X-Harness-Relay-Stream-Id")
            req.setValue(op, forHTTPHeaderField: "X-Harness-Relay-Op")
            for (k, v) in extraHeaders {
                req.setValue(v, forHTTPHeaderField: k)
            }
            req.httpBody = body
            let (_, resp) = try await Self.sendSession.data(for: req)
            let status = (resp as? HTTPURLResponse)?.statusCode ?? 500
            guard (200..<300).contains(status) else {
                if status == 410 {
                    throw RelayStreamError.closed
                }
                throw RelayStreamError.unavailable("中继发送失败 (HTTP \(status))")
            }
        }
        lock.withLock {
            lastWriteTask = Task { _ = try? await task.value }
        }
        try await task.value
    }

    func sendData(_ data: Data) async throws {
        guard !data.isEmpty else { return }
        try await enqueuePost(op: "data", body: data)
    }

    func sendResize(cols: UInt16, rows: UInt16) async throws {
        try await enqueuePost(
            op: "resize",
            extraHeaders: [
                "X-Harness-Relay-Cols": String(cols),
                "X-Harness-Relay-Rows": String(rows),
            ]
        )
    }

    func sendHalfClose() async {
        try? await enqueuePost(op: "half_close")
    }

    func close() {
        let shouldClose: Bool = lock.withLock {
            if closed { return false }
            closed = true
            return true
        }
        guard shouldClose else { return }
        let task = lock.withLock { readerTask }
        task?.cancel()
        Task {
            try? await self.enqueuePost(op: "close")
        }
    }
}

// MARK: - Scenario 3A (Relay): Local TCP Port Forwarder -> harness-control -> Worker Loopback

final class RelayPortForwarder: @unchecked Sendable {
    let localPort: UInt16
    let remoteHost: String
    let remotePort: UInt16
    private let baseURL: String
    private let sessionID: String
    private let workerID: String
    private let queue: DispatchQueue
    private let listener: NWListener
    private let lock = NSLock()
    private var activeConnections = 0
    private var onStatsChanged: (@Sendable (Int) -> Void)?

    init(
        baseURL: String,
        sessionID: String,
        workerID: String,
        localPort: UInt16,
        remoteHost: String = "127.0.0.1",
        remotePort: UInt16,
        onStatsChanged: (@Sendable (Int) -> Void)? = nil
    ) throws {
        guard let nwPort = NWEndpoint.Port(rawValue: localPort) else {
            throw RelayStreamError.invalidURL
        }
        self.baseURL = baseURL
        self.sessionID = sessionID
        self.workerID = workerID
        self.localPort = localPort
        self.remoteHost = remoteHost
        self.remotePort = remotePort
        self.onStatsChanged = onStatsChanged
        self.queue = DispatchQueue(label: "com.harnessgroup.relay.portfwd.\(localPort)")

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
        let baseURL = self.baseURL
        let sessionID = self.sessionID
        let workerID = self.workerID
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
                let req = RelayStreamOpenRequestDTO(
                    session_id: sessionID,
                    worker_id: workerID,
                    kind: "port_forward",
                    target_host: remoteHost,
                    target_port: remotePort
                )
                let relay = try await RelayStreamConnection.open(baseURL: baseURL, request: req)
                defer { relay.close() }

                await withTaskGroup(of: Void.self) { group in
                    // Local TCP -> Control Plane Relay -> Worker
                    group.addTask {
                        while !Task.isCancelled {
                            guard let chunk = await Self.receiveTCP(tcp) else { break }
                            if chunk.isEmpty { continue }
                            if (try? await relay.sendData(chunk)) == nil { break }
                        }
                        await relay.sendHalfClose()
                    }
                    // Worker -> Control Plane Relay -> Local TCP
                    group.addTask {
                        do {
                            for try await ev in relay.events() {
                                if Task.isCancelled { break }
                                switch ev {
                                case .data(let chunk):
                                    if !chunk.isEmpty {
                                        if await !Self.sendTCP(tcp, data: chunk) { return }
                                    }
                                case .halfClose, .closed, .exited:
                                    tcp.send(
                                        content: nil,
                                        contentContext: .finalMessage,
                                        isComplete: true,
                                        completion: .idempotent
                                    )
                                    return
                                }
                            }
                        } catch {
                            // Stream closed
                        }
                        tcp.send(
                            content: nil,
                            contentContext: .finalMessage,
                            isComplete: true,
                            completion: .idempotent
                        )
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

// MARK: - Scenario 3B (Relay): Interactive PTY Terminal over harness-control

final class RelayPtySession: @unchecked Sendable {
    let shell: String
    let cwd: String
    private let connection: RelayStreamConnection

    private init(connection: RelayStreamConnection) {
        self.shell = connection.shell
        self.cwd = connection.cwd
        self.connection = connection
    }

    static func open(
        client: HarnessConnectClient,
        sessionID: String,
        workerID: String,
        cwd: String = "",
        cols: UInt16 = 100,
        rows: UInt16 = 28,
        shell: String = ""
    ) async throws -> RelayPtySession {
        let req = RelayStreamOpenRequestDTO(
            session_id: sessionID,
            worker_id: workerID,
            kind: "pty",
            cwd: cwd.isEmpty ? nil : cwd,
            cols: cols,
            rows: rows,
            shell: shell.isEmpty ? nil : shell
        )
        let conn = try await RelayStreamConnection.open(baseURL: client.baseURL, request: req)
        return RelayPtySession(connection: conn)
    }

    func outputStream() -> AsyncThrowingStream<QuicPtyOutput, Error> {
        let conn = self.connection
        return AsyncThrowingStream { continuation in
            let task = Task {
                do {
                    for try await ev in conn.events() {
                        if Task.isCancelled { break }
                        switch ev {
                        case .data(let chunk):
                            continuation.yield(.data(chunk))
                        case .exited(let code):
                            continuation.yield(.exited(code))
                            continuation.finish()
                            return
                        case .closed:
                            continuation.finish()
                            return
                        case .halfClose:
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
                conn.close()
            }
        }
    }

    func sendInput(_ data: Data) async throws {
        try await connection.sendData(data)
    }

    func sendText(_ text: String) async throws {
        guard let data = text.data(using: .utf8) else { return }
        try await sendInput(data)
    }

    func resize(cols: UInt16, rows: UInt16) async throws {
        try await connection.sendResize(cols: cols, rows: rows)
    }

    func close() {
        connection.close()
    }
}
