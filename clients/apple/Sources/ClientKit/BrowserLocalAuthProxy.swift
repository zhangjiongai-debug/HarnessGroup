import Darwin
import Foundation
import Network

// MARK: - Browser Authentication State Transfer DTOs

enum BrowserAuthSyncConstants {
    static let importEditCommand = "import_auth_state"
}

struct BrowserCookieParamDTO: Codable, Equatable, Sendable {
    var name: String
    var value: String
    var domain: String
    var path: String
    var secure: Bool
    var httpOnly: Bool
    var sameSite: String?
    var expires: Double?
    var hostOnly: Bool

    init(
        name: String,
        value: String,
        domain: String,
        path: String = "/",
        secure: Bool = false,
        httpOnly: Bool = false,
        sameSite: String? = nil,
        expires: Double? = nil,
        hostOnly: Bool? = nil
    ) {
        self.name = name
        self.value = value
        self.domain = domain
        self.path = path.isEmpty ? "/" : path
        self.secure = secure
        self.httpOnly = httpOnly
        self.sameSite = sameSite
        self.expires = expires
        self.hostOnly = hostOnly ?? !domain.hasPrefix(".")
    }

    init?(httpCookie: HTTPCookie) {
        let trimmedName = httpCookie.name.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedDomain = httpCookie.domain.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedName.isEmpty, !trimmedDomain.isEmpty else { return nil }
        self.name = trimmedName
        self.value = httpCookie.value
        self.domain = trimmedDomain
        self.path = httpCookie.path.isEmpty ? "/" : httpCookie.path
        self.secure = httpCookie.isSecure
        self.httpOnly = httpCookie.isHTTPOnly
        self.hostOnly = !trimmedDomain.hasPrefix(".")
        if !httpCookie.isSessionOnly, let date = httpCookie.expiresDate {
            let ts = date.timeIntervalSince1970
            self.expires = (ts.isFinite && ts > 0) ? ts : nil
        } else {
            self.expires = nil
        }
        if let policy = httpCookie.sameSitePolicy {
            if policy == .sameSiteLax {
                self.sameSite = "Lax"
            } else if policy == .sameSiteStrict {
                self.sameSite = "Strict"
            } else if policy.rawValue.lowercased() == "none" {
                self.sameSite = "None"
            } else {
                self.sameSite = nil
            }
        } else {
            self.sameSite = nil
        }
    }

    func toHTTPCookie() -> HTTPCookie? {
        let trimmedName = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let trimmedDomain = domain.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedName.isEmpty, !trimmedDomain.isEmpty else { return nil }
        var props: [HTTPCookiePropertyKey: Any] = [
            .name: trimmedName,
            .value: value,
            .domain: trimmedDomain,
            .path: path.isEmpty ? "/" : path,
        ]
        if secure {
            props[.secure] = "TRUE"
        }
        if httpOnly {
            props[HTTPCookiePropertyKey("HttpOnly")] = "TRUE"
        }
        if let exp = expires, exp.isFinite, exp > 0 {
            props[.expires] = Date(timeIntervalSince1970: exp)
        }
        if let ss = sameSite?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
            switch ss {
            case "lax":
                props[.sameSitePolicy] = HTTPCookieStringPolicy.sameSiteLax
            case "strict":
                props[.sameSitePolicy] = HTTPCookieStringPolicy.sameSiteStrict
            case "none" where secure:
                props[.sameSitePolicy] = HTTPCookieStringPolicy(rawValue: "none")
            default:
                break
            }
        }
        return HTTPCookie(properties: props)
    }
}

struct BrowserAuthBundleDTO: Codable, Equatable, Sendable {
    var url: String = ""
    var origin: String = ""
    var userAgent: String? = nil
    var captchaUrl: String? = nil
    var cookies: [BrowserCookieParamDTO] = []
    var localStorage: [String: String] = [:]
    var sessionStorage: [String: String] = [:]
}

// MARK: - Local Loopback SOCKS5 & HTTP CONNECT Codec

enum BrowserLocalProxyCodec {
    struct Target: Equatable, Sendable {
        let host: String
        let port: UInt16
    }

    enum Socks5RequestResult: Equatable, Sendable {
        case needMoreData
        case connect(Target, consumed: Int)
        case unsupportedCommand
        case malformed
    }

    enum HttpConnectResult: Equatable, Sendable {
        case needMoreData
        case connect(Target, trailingBytes: Data)
        case plainHttp(Target, rewrittenRequest: Data)
        case malformed
    }

    static let socks5AuthNoAuthReply = Data([0x05, 0x00])
    static let socks5AuthNoAcceptableReply = Data([0x05, 0xFF])
    static let socks5ConnectSucceededReply = Data([0x05, 0x00, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
    static let httpConnectSucceededReply = Data("HTTP/1.1 200 Connection Established\r\n\r\n".utf8)

    static func socks5ErrorReply(code: UInt8) -> Data {
        Data([0x05, code, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
    }

    static func httpErrorReply(forbidden: Bool) -> Data {
        let status = forbidden ? "403 Forbidden" : "502 Bad Gateway"
        return Data("HTTP/1.1 \(status)\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".utf8)
    }

    /// Parses initial SOCKS5 greeting `[0x05, nmethods, methods...]`.
    /// Returns `(supportsNoAuth, bytesConsumed)` or `nil` if more bytes are needed.
    static func parseSocks5Greeting(_ buffer: Data) -> (supportsNoAuth: Bool, consumed: Int)? {
        guard buffer.count >= 2 else { return nil }
        let base = buffer.startIndex
        guard buffer[base] == 0x05 else { return (false, 1) }
        let nMethods = Int(buffer[base + 1])
        let total = 2 + nMethods
        guard buffer.count >= total else { return nil }
        if nMethods == 0 {
            return (true, total)
        }
        let methods = buffer[(base + 2)..<(base + total)]
        return (methods.contains(0x00), total)
    }

    /// Parses SOCKS5 request `[0x05, cmd, 0x00, atyp, addr..., port_hi, port_lo]`.
    static func parseSocks5Request(_ buffer: Data) -> Socks5RequestResult {
        guard buffer.count >= 4 else { return .needMoreData }
        let base = buffer.startIndex
        guard buffer[base] == 0x05 else { return .malformed }
        let cmd = buffer[base + 1]
        guard cmd == 0x01 else { return .unsupportedCommand } // Only CONNECT (0x01)
        let atyp = buffer[base + 3]

        switch atyp {
        case 0x01: // IPv4 (4 bytes + 2 port)
            let total = 4 + 4 + 2
            guard buffer.count >= total else { return .needMoreData }
            let host = "\(buffer[base + 4]).\(buffer[base + 5]).\(buffer[base + 6]).\(buffer[base + 7])"
            let port = (UInt16(buffer[base + 8]) << 8) | UInt16(buffer[base + 9])
            guard port > 0 else { return .malformed }
            return .connect(Target(host: host, port: port), consumed: total)

        case 0x03: // Domain name (1 len + N bytes + 2 port)
            guard buffer.count >= 5 else { return .needMoreData }
            let nameLen = Int(buffer[base + 4])
            guard nameLen > 0 else { return .malformed }
            let total = 5 + nameLen + 2
            guard buffer.count >= total else { return .needMoreData }
            let nameData = buffer[(base + 5)..<(base + 5 + nameLen)]
            guard let host = String(data: nameData, encoding: .utf8)?
                .trimmingCharacters(in: .whitespacesAndNewlines),
                  !host.isEmpty else {
                return .malformed
            }
            let portOffset = base + 5 + nameLen
            let port = (UInt16(buffer[portOffset]) << 8) | UInt16(buffer[portOffset + 1])
            guard port > 0 else { return .malformed }
            return .connect(Target(host: host, port: port), consumed: total)

        case 0x04: // IPv6 (16 bytes + 2 port)
            let total = 4 + 16 + 2
            guard buffer.count >= total else { return .needMoreData }
            var addr = in6_addr()
            withUnsafeMutableBytes(of: &addr) { dst in
                for i in 0..<16 {
                    dst[i] = buffer[base + 4 + i]
                }
            }
            var cBuf = [CChar](repeating: 0, count: Int(INET6_ADDRSTRLEN))
            guard inet_ntop(AF_INET6, &addr, &cBuf, socklen_t(INET6_ADDRSTRLEN)) != nil else {
                return .malformed
            }
            let host = String(cString: cBuf)
            let port = (UInt16(buffer[base + 20]) << 8) | UInt16(buffer[base + 21])
            guard port > 0 else { return .malformed }
            return .connect(Target(host: host, port: port), consumed: total)

        default:
            return .malformed
        }
    }

    /// Parses an HTTP `CONNECT host:port HTTP/1.1\r\n...\r\n\r\n` tunnel header OR a standard
    /// cleartext HTTP proxy request (`GET http://host[:port]/path HTTP/1.1\r\n...\r\n\r\n`).
    static func parseHttpConnectRequest(_ buffer: Data, maxHeaderBytes: Int = 32 * 1024) -> HttpConnectResult {
        let delimiter = Data("\r\n\r\n".utf8)
        guard let range = buffer.range(of: delimiter) else {
            return buffer.count > maxHeaderBytes ? .malformed : .needMoreData
        }
        let headerData = buffer[buffer.startIndex..<range.lowerBound]
        let trailing = Data(buffer[range.upperBound..<buffer.endIndex])
        guard let headerText = String(data: headerData, encoding: .utf8) else {
            return .malformed
        }
        let lines = headerText.components(separatedBy: "\r\n")
        guard let firstLine = lines.first else {
            return .malformed
        }
        let parts = firstLine.split(whereSeparator: { $0 == " " || $0 == "\t" })
        guard parts.count >= 2 else {
            return .malformed
        }
        let method = parts[0].uppercased()
        if method == "CONNECT" {
            guard let target = parseHostPortAuthority(String(parts[1]), defaultPort: 443) else {
                return .malformed
            }
            return .connect(target, trailingBytes: trailing)
        }

        let rawURI = String(parts[1])
        let httpVersion = parts.count >= 3 ? String(parts[2]) : "HTTP/1.1"
        guard rawURI.lowercased().hasPrefix("http://"),
              let comps = URLComponents(string: rawURI),
              let rawHost = comps.host, !rawHost.isEmpty else {
            return .malformed
        }
        let portNum: UInt16
        if let explicitPort = comps.port {
            guard explicitPort > 0, explicitPort <= 65535 else { return .malformed }
            portNum = UInt16(explicitPort)
        } else {
            portNum = 80
        }
        let originPath = (comps.percentEncodedPath.isEmpty ? "/" : comps.percentEncodedPath)
            + (comps.percentEncodedQuery.map { "?\($0)" } ?? "")
        var outLines: [String] = ["\(parts[0]) \(originPath) \(httpVersion)"]
        var hasHostHeader = false
        for line in lines.dropFirst() where !line.isEmpty {
            let lower = line.lowercased()
            if lower.hasPrefix("proxy-connection:") || lower.hasPrefix("proxy-authorization:") {
                continue
            }
            if lower.hasPrefix("host:") {
                hasHostHeader = true
            }
            outLines.append(line)
        }
        if !hasHostHeader {
            let hostHeader = portNum == 80 ? rawHost : "\(rawHost):\(portNum)"
            outLines.append("Host: \(hostHeader)")
        }
        var payload = Data((outLines.joined(separator: "\r\n") + "\r\n\r\n").utf8)
        payload.append(trailing)
        return .plainHttp(Target(host: rawHost, port: portNum), rewrittenRequest: payload)
    }

    static func parseHostPortAuthority(_ raw: String, defaultPort: UInt16 = 443) -> Target? {
        let s = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !s.isEmpty else { return nil }
        if s.hasPrefix("[") {
            guard let close = s.firstIndex(of: "]") else { return nil }
            let host = String(s[s.index(after: s.startIndex)..<close])
            guard !host.isEmpty else { return nil }
            let rest = s[s.index(after: close)...]
            if rest.isEmpty {
                return Target(host: host, port: defaultPort)
            }
            guard rest.first == ":",
                  let p = UInt16(rest.dropFirst()), p > 0 else {
                return nil
            }
            return Target(host: host, port: p)
        }
        if let colon = s.lastIndex(of: ":") {
            let host = String(s[..<colon])
            let portStr = String(s[s.index(after: colon)...])
            if !host.contains(":"), let p = UInt16(portStr), p > 0, !host.isEmpty {
                return Target(host: host, port: p)
            }
        }
        return Target(host: s, port: defaultPort)
    }
}

// MARK: - Single-Flight Multiplexed QUIC Proxy Bridge for Local Authentication WebView

private final class QuicMuxGroupHandle: @unchecked Sendable {
    let group: NWConnectionGroup
    let queue: DispatchQueue
    let host: String
    private let lock = NSLock()
    private var terminalFailed = false

    init(group: NWConnectionGroup, queue: DispatchQueue, host: String) {
        self.group = group
        self.queue = queue
        self.host = host
        group.stateUpdateHandler = { [weak self] state in
            switch state {
            case .failed, .cancelled:
                self?.markFailed()
            default:
                break
            }
        }
    }

    var isDead: Bool {
        lock.lock()
        let dead = terminalFailed
        lock.unlock()
        if dead { return true }
        switch group.state {
        case .failed, .cancelled:
            return true
        default:
            return false
        }
    }

    func markFailed() {
        lock.lock()
        terminalFailed = true
        lock.unlock()
    }

    func cancel() {
        markFailed()
        group.cancel()
    }
}

private actor QuicBrowserMuxActor {
    private let client: HarnessConnectClient
    private let sessionID: String
    private let preferredWorkerID: String

    private var cachedInfo: QuicDirectInfoDTO?
    private var ticketFetchedUptime: TimeInterval = 0
    private var inFlightTicketTask: Task<PreparedDirectConnection, Error>?
    private var activeMux: QuicMuxGroupHandle?
    private var inFlightMuxTask: Task<QuicMuxGroupHandle, Error>?
    private var muxDisabled = false
    private(set) var connectedWorkerID: String = ""
    private(set) var isNatPunched: Bool = false
    private var closed = false

    init(client: HarnessConnectClient, sessionID: String, preferredWorkerID: String) {
        self.client = client
        self.sessionID = sessionID
        self.preferredWorkerID = preferredWorkerID
    }

    /// Probes Worker QUIC reachability upfront and warms the shared multiplexed connection.
    func warmUp() async throws -> (workerID: String, natPunched: Bool) {
        guard !closed else { throw QuicDirectError.closed }
        let prepared = try await ensureFreshTicket(forcePunch: cachedInfo == nil)
        if !muxDisabled {
            do {
                _ = try await ensureActiveMux(prepared: prepared)
            } catch {
                // Fallback to per-stream QUIC connections if NWConnectionGroup fails on this network.
                muxDisabled = true
            }
        }
        return (connectedWorkerID, isNatPunched)
    }

    func openStream(
        subkind: String,
        targetHost: String? = nil,
        targetPort: UInt16? = nil
    ) async throws -> QuicDirectStream {
        guard !closed else { throw QuicDirectError.closed }
        let prepared = try await ensureFreshTicket(forcePunch: cachedInfo == nil)
        let header = QuicStreamOpenHeader(
            token: prepared.info.token ?? "",
            kind: "browser",
            subkind: subkind,
            session_id: sessionID,
            target_host: targetHost,
            target_port: targetPort
        )

        if !muxDisabled {
            let currentMux: QuicMuxGroupHandle?
            do {
                currentMux = try await ensureActiveMux(prepared: prepared)
            } catch {
                muxDisabled = true
                currentMux = nil
            }

            if let current = currentMux {
                do {
                    let (stream, _) = try await QuicDirectStream.openSubstream(
                        from: current.group,
                        queue: current.queue,
                        header: header
                    )
                    return stream
                } catch let QuicDirectError.rejected(code, message) {
                    if code == "unauthorized" {
                        let refreshed = try await ensureFreshTicket(forcePunch: false, forceRefresh: true)
                        let retryHeader = QuicStreamOpenHeader(
                            token: refreshed.info.token ?? "",
                            kind: "browser",
                            subkind: subkind,
                            session_id: sessionID,
                            target_host: targetHost,
                            target_port: targetPort
                        )
                        let (stream, _) = try await QuicDirectStream.openSubstream(
                            from: current.group,
                            queue: current.queue,
                            header: retryHeader
                        )
                        return stream
                    }
                    throw QuicDirectError.rejected(code: code, message: message)
                } catch is CancellationError {
                    throw CancellationError()
                } catch {
                    if Task.isCancelled {
                        throw error
                    }
                    // Only tear down the shared `NWConnectionGroup` if the group itself failed;
                    // never abort dozens of active WebView downloads over one slow substream!
                    if current.isDead {
                        if activeMux === current {
                            activeMux = nil
                        }
                        current.cancel()
                        let refreshed = try await ensureFreshTicket(forcePunch: true, forceRefresh: true)
                        let retryHeader = QuicStreamOpenHeader(
                            token: refreshed.info.token ?? "",
                            kind: "browser",
                            subkind: subkind,
                            session_id: sessionID,
                            target_host: targetHost,
                            target_port: targetPort
                        )
                        if let recovered = try? await ensureActiveMux(prepared: refreshed),
                           let (stream, _) = try? await QuicDirectStream.openSubstream(
                               from: recovered.group,
                               queue: recovered.queue,
                               header: retryHeader
                           ) {
                            return stream
                        }
                    }
                    throw error
                }
            }
        }

        // Per-stream fallback when multiplex group is unavailable.
        let (stream, _, _) = try await QuicDirectStream.open(
            info: prepared.info,
            header: header,
            localPort: nil
        )
        return stream
    }

    func shutdown() {
        closed = true
        inFlightTicketTask?.cancel()
        inFlightTicketTask = nil
        inFlightMuxTask?.cancel()
        inFlightMuxTask = nil
        activeMux?.cancel()
        activeMux = nil
        cachedInfo = nil
    }

    private func ensureActiveMux(prepared: PreparedDirectConnection) async throws -> QuicMuxGroupHandle {
        if let existing = activeMux, !existing.isDead {
            return existing
        }
        if let dead = activeMux {
            dead.cancel()
            activeMux = nil
        }
        if let inflight = inFlightMuxTask {
            return try await inflight.value
        }
        let task = Task<QuicMuxGroupHandle, Error> {
            let (mux, q, host) = try await QuicDirectStream.openMultiplexGroup(
                info: prepared.info,
                localPort: prepared.localPort
            )
            return QuicMuxGroupHandle(group: mux, queue: q, host: host)
        }
        inFlightMuxTask = task
        do {
            let handle = try await task.value
            inFlightMuxTask = nil
            if closed {
                handle.cancel()
                throw QuicDirectError.closed
            }
            activeMux = handle
            isNatPunched = prepared.natPunched && !StunCodec.isPrivateOrLoopbackHost(handle.host)
            return handle
        } catch {
            inFlightMuxTask = nil
            throw error
        }
    }

    private func ensureFreshTicket(forcePunch: Bool, forceRefresh: Bool = false) async throws -> PreparedDirectConnection {
        let now = ProcessInfo.processInfo.systemUptime
        if !forcePunch, !forceRefresh,
           let info = cachedInfo, info.token?.isEmpty == false,
           (now - ticketFetchedUptime) < 35.0 {
            return PreparedDirectConnection(info: info, localPort: nil, natPunched: isNatPunched)
        }
        if let inflight = inFlightTicketTask {
            return try await inflight.value
        }

        let client = self.client
        let sessionID = self.sessionID
        let workerTarget = connectedWorkerID.isEmpty ? preferredWorkerID : connectedWorkerID
        let priorInfo = cachedInfo
        let priorNatPunched = isNatPunched

        let task = Task<PreparedDirectConnection, Error> {
            if !forcePunch, let prior = priorInfo {
                if let resp = try? await client.fetchDirectInfo(
                    sessionID: sessionID,
                    workerID: workerTarget,
                    capability: "browser"
                ), resp.available, var fresh = resp.direct, fresh.token?.isEmpty == false {
                    if !prior.addrs.isEmpty {
                        var merged = prior.addrs
                        for a in fresh.addrs where !merged.contains(a) { merged.append(a) }
                        fresh.addrs = merged
                    }
                    return PreparedDirectConnection(info: fresh, localPort: nil, natPunched: priorNatPunched)
                }
            }
            return try await NatPunchCoordinator.prepare(
                client: client,
                sessionID: sessionID,
                workerID: workerTarget,
                capability: "browser"
            )
        }
        inFlightTicketTask = task
        do {
            let prepared = try await task.value
            inFlightTicketTask = nil
            cachedInfo = prepared.info
            connectedWorkerID = prepared.info.workerId
            isNatPunched = prepared.natPunched
            ticketFetchedUptime = ProcessInfo.processInfo.systemUptime
            return prepared
        } catch {
            inFlightTicketTask = nil
            throw error
        }
    }
}

/// Runs a loopback-only (`127.0.0.1:<ephemeral>`) SOCKS5 + HTTP CONNECT proxy backed by the target
/// Worker's QUIC egress, plus cookie/storage export & import helpers for local browser verification.
final class QuicBrowserProxyBridge: @unchecked Sendable {
    private let client: HarnessConnectClient
    let sessionID: String
    private let pool: QuicBrowserMuxActor
    private let queue = DispatchQueue(label: "com.harnessgroup.browser.localproxy")
    private var listener: NWListener?
    private(set) var localPort: UInt16 = 0
    private(set) var workerID: String = ""
    private(set) var isDirectProxyActive = false
    private(set) var isNatPunched = false

    init(client: HarnessConnectClient, sessionID: String, preferredWorkerID: String) {
        self.client = client
        self.sessionID = sessionID
        self.pool = QuicBrowserMuxActor(
            client: client,
            sessionID: sessionID,
            preferredWorkerID: preferredWorkerID
        )
    }

    /// Starts the local loopback proxy if Worker QUIC direct is reachable.
    /// If QUIC is blocked by strict symmetric NAT/UDP firewall, returns cleanly with `isDirectProxyActive == false`
    /// so the UI can still allow local direct login + Relay cookie sync.
    func start(quicEnabled: Bool) async {
        guard quicEnabled else { return }
        do {
            let warm = try await pool.warmUp()
            let port = try await startLoopbackListener()
            self.localPort = port
            self.workerID = warm.workerID
            self.isNatPunched = warm.natPunched
            self.isDirectProxyActive = port > 0
            ClientDiag.log("browser_local_auth_proxy_started", fields: [
                "session_id": sessionID,
                "worker_id": warm.workerID,
                "nat_punched": warm.natPunched,
                "local_port": Int(port),
            ])
        } catch {
            self.isDirectProxyActive = false
            var fields = ClientDiag.errorFields(error)
            fields["session_id"] = sessionID
            ClientDiag.log("browser_local_auth_proxy_unavailable", fields: fields)
        }
    }

    func stop() {
        listener?.cancel()
        listener = nil
        localPort = 0
        isDirectProxyActive = false
        let p = pool
        Task { await p.shutdown() }
    }

    /// Exports existing cookies from the remote Worker's Chromium instance so CSRF / pre-login flow cookies
    /// are preserved before loading the target URL locally.
    func exportRemoteAuthState() async -> BrowserAuthBundleDTO {
        guard isDirectProxyActive else { return BrowserAuthBundleDTO() }
        do {
            let stream = try await pool.openStream(subkind: "auth_export")
            defer { stream.close() }
            return try await stream.readJSONFrame(maxLength: 4 * 1024 * 1024)
        } catch {
            return BrowserAuthBundleDTO()
        }
    }

    /// Pushes locally authenticated cookies + Web Storage back to the Worker and hands control back to AI.
    /// Uses QUIC direct when available, falling back seamlessly to Control Plane Relay `sendBrowserInput`.
    func importRemoteAuthState(_ bundle: BrowserAuthBundleDTO) async throws -> BrowserPageStateDTO? {
        if isDirectProxyActive {
            do {
                let stream = try await pool.openStream(subkind: "auth_import")
                defer { stream.close() }
                try await stream.writeJSONFrame(bundle)
                await stream.finishWrite()
                let updated: BrowserPageStateDTO = try await stream.readJSONFrame(maxLength: 256 * 1024)
                return updated
            } catch {
                // Fall through to Control Plane relay fallback below.
            }
        }

        let encoded = try JSONEncoder().encode(bundle)
        guard let jsonString = String(data: encoded, encoding: .utf8) else {
            throw QuicDirectError.protocolViolation("failed to encode auth bundle")
        }
        try await client.sendBrowserInput(
            sessionID: sessionID,
            input: BrowserInputEventDTO(
                kind: .editCommand,
                text: jsonString,
                command: BrowserAuthSyncConstants.importEditCommand
            )
        )
        return try? await client.setBrowserController(sessionID: sessionID, controller: .ai)
    }

    // MARK: - Loopback Proxy Listener (SOCKS5 + HTTP CONNECT)

    private func startLoopbackListener() async throws -> UInt16 {
        let params = NWParameters.tcp
        params.requiredLocalEndpoint = NWEndpoint.hostPort(host: .ipv4(.loopback), port: .any)
        let nwListener = try NWListener(using: params)
        self.listener = nwListener

        return try await withCheckedThrowingContinuation { (cont: CheckedContinuation<UInt16, Error>) in
            final class ListenerOnceGate: @unchecked Sendable {
                private let lock = NSLock()
                private var settled = false
                func claim() -> Bool {
                    lock.lock()
                    defer { lock.unlock() }
                    guard !settled else { return false }
                    settled = true
                    return true
                }
            }
            let gate = ListenerOnceGate()

            nwListener.stateUpdateHandler = { [weak nwListener] state in
                switch state {
                case .ready:
                    let assignedPort = nwListener?.port?.rawValue ?? 0
                    if gate.claim() {
                        if assignedPort > 0 {
                            cont.resume(returning: assignedPort)
                        } else {
                            cont.resume(throwing: QuicDirectError.invalidURL)
                        }
                    }
                case .failed(let err):
                    if gate.claim() { cont.resume(throwing: err) }
                case .cancelled:
                    if gate.claim() { cont.resume(throwing: QuicDirectError.closed) }
                default:
                    break
                }
            }

            nwListener.newConnectionHandler = { [weak self] conn in
                self?.handleProxyClient(conn)
            }
            nwListener.start(queue: queue)
        }
    }

    private func handleProxyClient(_ tcp: NWConnection) {
        let pool = self.pool
        tcp.start(queue: queue)

        Task {
            defer { tcp.cancel() }
            guard let initial = await Self.receiveTCP(tcp), !initial.isEmpty else { return }
            let firstByte = initial[initial.startIndex]

            if firstByte == 0x05 {
                await Self.handleSocks5Client(tcp: tcp, initial: initial, pool: pool)
            } else {
                await Self.handleHttpConnectClient(tcp: tcp, initial: initial, pool: pool)
            }
        }
    }

    private static func handleSocks5Client(
        tcp: NWConnection,
        initial: Data,
        pool: QuicBrowserMuxActor
    ) async {
        var buf = initial
        while true {
            if let greeting = BrowserLocalProxyCodec.parseSocks5Greeting(buf) {
                buf.removeFirst(greeting.consumed)
                if !greeting.supportsNoAuth {
                    _ = await sendTCP(tcp, data: BrowserLocalProxyCodec.socks5AuthNoAcceptableReply)
                    return
                }
                guard await sendTCP(tcp, data: BrowserLocalProxyCodec.socks5AuthNoAuthReply) else {
                    return
                }
                break
            }
            guard buf.count < 512, let more = await receiveTCP(tcp), !more.isEmpty else { return }
            buf.append(more)
        }

        var parsedTarget: BrowserLocalProxyCodec.Target?
        while parsedTarget == nil {
            switch BrowserLocalProxyCodec.parseSocks5Request(buf) {
            case .needMoreData:
                guard buf.count < 1024, let more = await receiveTCP(tcp), !more.isEmpty else { return }
                buf.append(more)
            case .unsupportedCommand:
                _ = await sendTCP(tcp, data: BrowserLocalProxyCodec.socks5ErrorReply(code: 0x07))
                return
            case .malformed:
                _ = await sendTCP(tcp, data: BrowserLocalProxyCodec.socks5ErrorReply(code: 0x01))
                return
            case .connect(let parsed, let consumed):
                buf.removeFirst(consumed)
                parsedTarget = parsed
            }
        }
        guard let target = parsedTarget else { return }

        let quicStream: QuicDirectStream
        do {
            quicStream = try await pool.openStream(
                subkind: "proxy",
                targetHost: target.host,
                targetPort: target.port
            )
        } catch let QuicDirectError.rejected(code, _) {
            let replyCode: UInt8 = (code == "forbidden_host") ? 0x02 : 0x05
            _ = await sendTCP(tcp, data: BrowserLocalProxyCodec.socks5ErrorReply(code: replyCode))
            return
        } catch {
            _ = await sendTCP(tcp, data: BrowserLocalProxyCodec.socks5ErrorReply(code: 0x05))
            return
        }
        defer { quicStream.close() }

        guard await sendTCP(tcp, data: BrowserLocalProxyCodec.socks5ConnectSucceededReply) else {
            return
        }
        if !buf.isEmpty {
            try? await quicStream.writeAll(buf)
        }
        await relayBidirectional(tcp: tcp, quicStream: quicStream)
    }

    private static func handleHttpConnectClient(
        tcp: NWConnection,
        initial: Data,
        pool: QuicBrowserMuxActor
    ) async {
        var buf = initial
        var resolved: (target: BrowserLocalProxyCodec.Target, initialPayload: Data, isConnectTunnel: Bool)?
        while resolved == nil {
            switch BrowserLocalProxyCodec.parseHttpConnectRequest(buf) {
            case .needMoreData:
                guard let more = await receiveTCP(tcp), !more.isEmpty else { return }
                buf.append(more)
            case .malformed:
                _ = await sendTCP(tcp, data: BrowserLocalProxyCodec.httpErrorReply(forbidden: false))
                return
            case .connect(let target, let trailing):
                resolved = (target, trailing, true)
            case .plainHttp(let target, let rewritten):
                resolved = (target, rewritten, false)
            }
        }
        guard let req = resolved else { return }

        let quicStream: QuicDirectStream
        do {
            quicStream = try await pool.openStream(
                subkind: "proxy",
                targetHost: req.target.host,
                targetPort: req.target.port
            )
        } catch let QuicDirectError.rejected(code, _) {
            _ = await sendTCP(tcp, data: BrowserLocalProxyCodec.httpErrorReply(forbidden: code == "forbidden_host"))
            return
        } catch {
            _ = await sendTCP(tcp, data: BrowserLocalProxyCodec.httpErrorReply(forbidden: false))
            return
        }
        defer { quicStream.close() }

        if req.isConnectTunnel {
            guard await sendTCP(tcp, data: BrowserLocalProxyCodec.httpConnectSucceededReply) else {
                return
            }
        }
        if !req.initialPayload.isEmpty {
            try? await quicStream.writeAll(req.initialPayload)
        }
        await relayBidirectional(tcp: tcp, quicStream: quicStream)
    }

    private static func relayBidirectional(tcp: NWConnection, quicStream: QuicDirectStream) async {
        final class HalfCloseTracker: @unchecked Sendable {
            private let lock = NSLock()
            private var lastActivity = ProcessInfo.processInfo.systemUptime
            private var finishedSides = 0

            func touch() {
                lock.lock()
                lastActivity = ProcessInfo.processInfo.systemUptime
                lock.unlock()
            }

            func markSideFinished() -> Int {
                lock.lock()
                finishedSides += 1
                lastActivity = ProcessInfo.processInfo.systemUptime
                let count = finishedSides
                lock.unlock()
                return count
            }

            func shouldReapIdleHalfClose(idleLimit: TimeInterval) -> (allDone: Bool, timedOut: Bool) {
                lock.lock()
                let done = finishedSides >= 2
                let half = finishedSides == 1
                let idle = ProcessInfo.processInfo.systemUptime - lastActivity
                lock.unlock()
                return (done, half && idle >= idleLimit)
            }
        }

        let tracker = HalfCloseTracker()
        let watchdog = Task {
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: 2_000_000_000)
                if Task.isCancelled { break }
                let status = tracker.shouldReapIdleHalfClose(idleLimit: 12.0)
                if status.allDone { break }
                if status.timedOut {
                    quicStream.close()
                    tcp.cancel()
                    break
                }
            }
        }
        defer { watchdog.cancel() }

        await withTaskGroup(of: Void.self) { group in
            group.addTask {
                while !Task.isCancelled {
                    guard let chunk = await receiveTCP(tcp) else { break }
                    if chunk.isEmpty { continue }
                    tracker.touch()
                    if (try? await quicStream.writeAll(chunk)) == nil { break }
                    tracker.touch()
                }
                await quicStream.finishWrite()
                if tracker.markSideFinished() >= 2 {
                    watchdog.cancel()
                }
            }
            group.addTask {
                while !Task.isCancelled {
                    guard let chunk = try? await quicStream.readChunk(maxLength: 64 * 1024) else { break }
                    if chunk.isEmpty { continue }
                    tracker.touch()
                    if await !sendTCP(tcp, data: chunk) { break }
                    tracker.touch()
                }
                tcp.send(content: nil, contentContext: .finalMessage, isComplete: true, completion: .idempotent)
                if tracker.markSideFinished() >= 2 {
                    watchdog.cancel()
                }
            }
            await group.waitForAll()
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
