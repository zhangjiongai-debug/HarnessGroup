import Darwin
import Foundation

// MARK: - RFC 5389 STUN & UDP NAT Hole-Punching Codec

enum StunCodec {
    static let magicCookie: UInt32 = 0x2112_A442
    static let bindingRequestType: UInt16 = 0x0001
    static let bindingSuccessType: UInt16 = 0x0101
    static let attrMappedAddress: UInt16 = 0x0001
    static let attrXorMappedAddress: UInt16 = 0x0020
    static let punchMagic = Data("HGPUNCH1".utf8)

    static let defaultServers: [(String, UInt16)] = [
        ("stun.miwifi.com", 3478),
        ("stun.qq.com", 3478),
        ("stun.chat.bilibili.com", 3478),
        ("stun.cloudflare.com", 3478),
        ("stun.l.google.com", 19302),
    ]

    static func randomTransactionID() -> Data {
        var bytes = [UInt8](repeating: 0, count: 12)
        for i in 0..<12 {
            bytes[i] = UInt8.random(in: 0...255)
        }
        return Data(bytes)
    }

    static func buildBindingRequest(transactionID: Data) -> Data {
        var tx = transactionID
        if tx.count < 12 {
            tx.append(Data(repeating: 0, count: 12 - tx.count))
        } else if tx.count > 12 {
            tx = tx.prefix(12)
        }
        var data = Data(capacity: 20)
        appendUInt16BE(&data, bindingRequestType)
        appendUInt16BE(&data, 0)
        appendUInt32BE(&data, magicCookie)
        data.append(tx)
        return data
    }

    static func parseBindingResponse(_ data: Data) -> (transactionID: Data, host: String, port: UInt16)? {
        guard data.count >= 20 else { return nil }
        let msgType = readUInt16BE(data, offset: 0)
        guard msgType == bindingSuccessType else { return nil }
        let cookie = readUInt32BE(data, offset: 4)
        guard cookie == magicCookie else { return nil }
        let msgLen = Int(readUInt16BE(data, offset: 2))
        guard 20 + msgLen <= data.count else { return nil }

        let txID = data.subdata(in: 8..<20)
        var fallback: (String, UInt16)?
        var pos = 20
        let end = 20 + msgLen

        while pos + 4 <= end {
            let attrType = readUInt16BE(data, offset: pos)
            let attrLen = Int(readUInt16BE(data, offset: pos + 2))
            pos += 4
            guard pos + attrLen <= end else { break }
            let val = data.subdata(in: pos..<(pos + attrLen))
            if attrType == attrXorMappedAddress {
                if let parsed = parseXorMappedAddress(val, txID: txID) {
                    return (txID, parsed.0, parsed.1)
                }
            } else if attrType == attrMappedAddress && fallback == nil {
                fallback = parseMappedAddress(val)
            }
            let padded = (attrLen + 3) & ~3
            pos += padded
        }

        if let fallback {
            return (txID, fallback.0, fallback.1)
        }
        return nil
    }

    static func buildPunchPacket() -> Data {
        var data = Data(capacity: 16)
        data.append(punchMagic)
        for _ in 0..<8 {
            data.append(UInt8.random(in: 0...255))
        }
        return data
    }

    static func isPrivateOrLoopbackHost(_ host: String) -> Bool {
        let h = host.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if h == "localhost" || h == "::1" || h.hasPrefix("127.") || h.hasPrefix("10.") || h.hasPrefix("192.168.") || h.hasPrefix("169.254.") {
            return true
        }
        if h.hasPrefix("172.") {
            let parts = h.split(separator: ".")
            if parts.count == 4, let second = Int(parts[1]), (16...31).contains(second) {
                return true
            }
        }
        return false
    }

    private static func parseXorMappedAddress(_ val: Data, txID: Data) -> (String, UInt16)? {
        guard val.count >= 4 else { return nil }
        let family = val[val.startIndex + 1]
        let xport = readUInt16BE(val, offset: 2) ^ UInt16(magicCookie >> 16)
        let cookieBytes: [UInt8] = [
            UInt8((magicCookie >> 24) & 0xFF),
            UInt8((magicCookie >> 16) & 0xFF),
            UInt8((magicCookie >> 8) & 0xFF),
            UInt8(magicCookie & 0xFF),
        ]
        if family == 0x01, val.count >= 8 {
            let b0 = val[val.startIndex + 4] ^ cookieBytes[0]
            let b1 = val[val.startIndex + 5] ^ cookieBytes[1]
            let b2 = val[val.startIndex + 6] ^ cookieBytes[2]
            let b3 = val[val.startIndex + 7] ^ cookieBytes[3]
            return ("\(b0).\(b1).\(b2).\(b3)", xport)
        }
        if family == 0x02, val.count >= 20, txID.count == 12 {
            var octets = [UInt8](repeating: 0, count: 16)
            for i in 0..<4 {
                octets[i] = val[val.startIndex + 4 + i] ^ cookieBytes[i]
            }
            for i in 0..<12 {
                octets[4 + i] = val[val.startIndex + 8 + i] ^ txID[txID.startIndex + i]
            }
            var addr = in6_addr()
            withUnsafeMutableBytes(of: &addr) { dst in
                for i in 0..<16 { dst[i] = octets[i] }
            }
            var buf = [CChar](repeating: 0, count: Int(INET6_ADDRSTRLEN))
            if inet_ntop(AF_INET6, &addr, &buf, socklen_t(INET6_ADDRSTRLEN)) != nil {
                return (String(cString: buf), xport)
            }
        }
        return nil
    }

    private static func parseMappedAddress(_ val: Data) -> (String, UInt16)? {
        guard val.count >= 8 else { return nil }
        let family = val[val.startIndex + 1]
        guard family == 0x01 else { return nil }
        let port = readUInt16BE(val, offset: 2)
        let b0 = val[val.startIndex + 4]
        let b1 = val[val.startIndex + 5]
        let b2 = val[val.startIndex + 6]
        let b3 = val[val.startIndex + 7]
        return ("\(b0).\(b1).\(b2).\(b3)", port)
    }

    private static func appendUInt16BE(_ data: inout Data, _ val: UInt16) {
        var be = val.bigEndian
        withUnsafeBytes(of: &be) { data.append(contentsOf: $0) }
    }

    private static func appendUInt32BE(_ data: inout Data, _ val: UInt32) {
        var be = val.bigEndian
        withUnsafeBytes(of: &be) { data.append(contentsOf: $0) }
    }

    private static func readUInt16BE(_ data: Data, offset: Int) -> UInt16 {
        let hi = UInt16(data[data.startIndex + offset])
        let lo = UInt16(data[data.startIndex + offset + 1])
        return (hi << 8) | lo
    }

    private static func readUInt32BE(_ data: Data, offset: Int) -> UInt32 {
        let b0 = UInt32(data[data.startIndex + offset])
        let b1 = UInt32(data[data.startIndex + offset + 1])
        let b2 = UInt32(data[data.startIndex + offset + 2])
        let b3 = UInt32(data[data.startIndex + offset + 3])
        return (b0 << 24) | (b1 << 16) | (b2 << 8) | b3
    }
}

// MARK: - Client-Side UDP NAT Hole-Punching Coordinator

struct PreparedDirectConnection: Sendable {
    let info: QuicDirectInfoDTO
    let localPort: UInt16?
    let natPunched: Bool
}

/// Manages a short-lived BSD UDP socket (`SO_REUSEADDR` + `SO_REUSEPORT`) that:
/// 1. Discovers the client's external NAT reflexive `ip:port` via STUN;
/// 2. Signals `harness-control` (`POST /api/v1/direct/punch`) so the Worker punches back;
/// 3. Sends `HGPUNCH1` UDP packets toward the Worker's candidate addresses from the same port;
/// 4. Releases the BSD socket immediately so `NWConnection` can bind `localPort` and complete QUIC.
final class NatPunchCoordinator: @unchecked Sendable {
    static func prepare(
        client: HarnessConnectClient,
        sessionID: String,
        workerID: String,
        capability: String
    ) async throws -> PreparedDirectConnection {
        let probe = await Task.detached(priority: .userInitiated) {
            Self.openSocketAndDiscoverStun()
        }.value

        let fd = probe.fd
        defer {
            if fd >= 0 {
                Darwin.close(fd)
            }
        }

        let resp = try await client.fetchDirectPunch(
            sessionID: sessionID,
            workerID: workerID,
            capability: capability,
            clientAddrs: probe.clientAddrs
        )
        guard resp.available, let direct = resp.direct else {
            throw QuicDirectError.signalingUnavailable
        }

        if fd >= 0, !direct.addrs.isEmpty {
            let targets = direct.addrs
            await Task.detached(priority: .userInitiated) {
                Self.sendPunchBurst(fd: fd, targetAddrs: targets)
            }.value
        }

        let usedPunch = (resp.natPunched == true)
        return PreparedDirectConnection(
            info: direct,
            localPort: probe.localPort,
            natPunched: usedPunch
        )
    }

    private struct ProbeResult: Sendable {
        let fd: Int32
        let localPort: UInt16?
        let reflexiveAddr: String
        let clientAddrs: [String]
    }

    private static func openSocketAndDiscoverStun() -> ProbeResult {
        let fd = Darwin.socket(AF_INET, SOCK_DGRAM, IPPROTO_UDP)
        guard fd >= 0 else {
            return ProbeResult(fd: -1, localPort: nil, reflexiveAddr: "", clientAddrs: [])
        }
        var yes: Int32 = 1
        _ = setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &yes, socklen_t(MemoryLayout<Int32>.size))
        _ = setsockopt(fd, SOL_SOCKET, SO_REUSEPORT, &yes, socklen_t(MemoryLayout<Int32>.size))

        var bindAddr = sockaddr_in()
        bindAddr.sin_len = UInt8(MemoryLayout<sockaddr_in>.size)
        bindAddr.sin_family = sa_family_t(AF_INET)
        bindAddr.sin_port = 0
        bindAddr.sin_addr = in_addr(s_addr: INADDR_ANY.bigEndian)

        let bindRes = withUnsafePointer(to: &bindAddr) { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sa in
                Darwin.bind(fd, sa, socklen_t(MemoryLayout<sockaddr_in>.size))
            }
        }
        guard bindRes == 0 else {
            Darwin.close(fd)
            return ProbeResult(fd: -1, localPort: nil, reflexiveAddr: "", clientAddrs: [])
        }

        var assigned = sockaddr_in()
        var assignedLen = socklen_t(MemoryLayout<sockaddr_in>.size)
        _ = withUnsafeMutablePointer(to: &assigned) { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sa in
                Darwin.getsockname(fd, sa, &assignedLen)
            }
        }
        let localPort = UInt16(bigEndian: assigned.sin_port)

        // Discover external NAT mapping via STUN (up to 1.0s total budget).
        let reflexive = discoverStunReflexive(fd: fd, timeoutMs: 1000) ?? ""
        var clientAddrs: [String] = []
        if !reflexive.isEmpty {
            clientAddrs.append(reflexive)
        }
        if let lanIP = probeLocalLANIPv4(), localPort > 0 {
            let lanAddr = "\(lanIP):\(localPort)"
            if !clientAddrs.contains(lanAddr) {
                clientAddrs.append(lanAddr)
            }
        }
        return ProbeResult(
            fd: fd,
            localPort: localPort > 0 ? localPort : nil,
            reflexiveAddr: reflexive,
            clientAddrs: clientAddrs
        )
    }

    private static func resolveAllServersConcurrently(
        servers: [(String, UInt16)],
        timeoutSeconds: Double = 0.45
    ) -> [sockaddr_in] {
        let lock = NSLock()
        var resolved: [sockaddr_in] = []
        var seenIPs: Set<UInt32> = []
        let group = DispatchGroup()
        for (host, port) in servers {
            group.enter()
            DispatchQueue.global(qos: .userInitiated).async {
                defer { group.leave() }
                guard let addr = resolveIPv4(host: host, port: port) else { return }
                lock.lock()
                if seenIPs.insert(addr.sin_addr.s_addr).inserted {
                    resolved.append(addr)
                }
                lock.unlock()
            }
        }
        _ = group.wait(timeout: .now() + timeoutSeconds)
        lock.lock()
        let snapshot = resolved
        lock.unlock()
        return snapshot
    }

    private static func discoverStunReflexive(fd: Int32, timeoutMs: Int32) -> String? {
        let destinations = resolveAllServersConcurrently(servers: StunCodec.defaultServers)
        guard !destinations.isEmpty else { return nil }

        var pendingTx: Set<Data> = []
        var sentPackets: [(sockaddr_in, Data)] = []
        for dest in destinations {
            let txID = StunCodec.randomTransactionID()
            let req = StunCodec.buildBindingRequest(transactionID: txID)
            if sendUDP(fd: fd, data: req, to: dest) {
                pendingTx.insert(txID)
                sentPackets.append((dest, req))
            }
        }
        guard !pendingTx.isEmpty else { return nil }

        let start = Date()
        let deadline = start.addingTimeInterval(Double(timeoutMs) / 1000.0)
        var retransmitted = false
        var recvBuf = [UInt8](repeating: 0, count: 1500)
        while Date() < deadline {
            if !retransmitted, Date().timeIntervalSince(start) >= 0.25 {
                retransmitted = true
                for (dest, req) in sentPackets {
                    _ = sendUDP(fd: fd, data: req, to: dest)
                }
            }
            let remainingToDeadlineMs = Int32(deadline.timeIntervalSinceNow * 1000)
            let waitMs = retransmitted ? max(1, remainingToDeadlineMs) : min(max(1, remainingToDeadlineMs), 250)
            var pfd = pollfd(fd: fd, events: Int16(POLLIN), revents: 0)
            let ready = Darwin.poll(&pfd, 1, waitMs)
            if ready < 0 { break }
            if ready == 0 { continue }
            if (pfd.revents & Int16(POLLIN)) != 0 {
                let n = Darwin.recv(fd, &recvBuf, recvBuf.count, 0)
                if n >= 20 {
                    let packet = Data(recvBuf[0..<n])
                    if let parsed = StunCodec.parseBindingResponse(packet),
                       pendingTx.contains(parsed.transactionID) {
                        return "\(parsed.host):\(parsed.port)"
                    }
                }
            }
        }
        return nil
    }

    private static func sendPunchBurst(fd: Int32, targetAddrs: [String]) {
        var publicTargets: [(String, UInt16)] = []
        var privateTargets: [(String, UInt16)] = []
        for raw in targetAddrs {
            guard let (host, port) = splitIPv4HostPort(raw) else { continue }
            let h = host.lowercased()
            if h == "localhost" || h == "::1" || h.hasPrefix("127.") {
                continue
            }
            if StunCodec.isPrivateOrLoopbackHost(host) {
                privateTargets.append((host, port))
            } else {
                publicTargets.append((host, port))
            }
        }
        let chosen = publicTargets.isEmpty ? privateTargets : publicTargets
        guard !chosen.isEmpty else { return }

        var resolved: [sockaddr_in] = []
        for (host, port) in chosen {
            if let dest = resolveIPv4(host: host, port: port) {
                resolved.append(dest)
            }
        }
        guard !resolved.isEmpty else { return }
        let pkt = StunCodec.buildPunchPacket()
        for round in 0..<4 {
            for dest in resolved {
                _ = sendUDP(fd: fd, data: pkt, to: dest)
            }
            if round < 3 {
                usleep(20_000) // 20ms spacing between punch datagrams
            }
        }
    }

    private static func resolveIPv4(host: String, port: UInt16) -> sockaddr_in? {
        var hints = addrinfo()
        hints.ai_family = AF_INET
        hints.ai_socktype = SOCK_DGRAM
        var res: UnsafeMutablePointer<addrinfo>?
        guard getaddrinfo(host, String(port), &hints, &res) == 0, let first = res else {
            return nil
        }
        defer { freeaddrinfo(res) }
        guard let aiAddr = first.pointee.ai_addr else { return nil }
        return aiAddr.withMemoryRebound(to: sockaddr_in.self, capacity: 1) { $0.pointee }
    }

    private static func sendUDP(fd: Int32, data: Data, to dest: sockaddr_in) -> Bool {
        var addr = dest
        return data.withUnsafeBytes { rawBuf in
            guard let base = rawBuf.baseAddress else { return false }
            let sent = withUnsafePointer(to: &addr) { ptr in
                ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sa in
                    Darwin.sendto(fd, base, data.count, 0, sa, socklen_t(MemoryLayout<sockaddr_in>.size))
                }
            }
            return sent == data.count
        }
    }

    private static func splitIPv4HostPort(_ raw: String) -> (String, UInt16)? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, !trimmed.hasPrefix("[") else { return nil }
        guard let colon = trimmed.lastIndex(of: ":") else { return nil }
        let host = String(trimmed[..<colon])
        let portStr = String(trimmed[trimmed.index(after: colon)...])
        guard !host.isEmpty, let port = UInt16(portStr), port > 0 else { return nil }
        return (host, port)
    }

    private static func probeLocalLANIPv4() -> String? {
        let fd = Darwin.socket(AF_INET, SOCK_DGRAM, IPPROTO_UDP)
        guard fd >= 0 else { return nil }
        defer { Darwin.close(fd) }
        guard var dest = resolveIPv4(host: "1.1.1.1", port: 80) else { return nil }
        let rc = withUnsafePointer(to: &dest) { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sa in
                Darwin.connect(fd, sa, socklen_t(MemoryLayout<sockaddr_in>.size))
            }
        }
        guard rc == 0 else { return nil }
        var local = sockaddr_in()
        var len = socklen_t(MemoryLayout<sockaddr_in>.size)
        guard withUnsafeMutablePointer(to: &local, { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { sa in
                Darwin.getsockname(fd, sa, &len)
            }
        }) == 0 else { return nil }
        var buf = [CChar](repeating: 0, count: Int(INET_ADDRSTRLEN))
        var addr = local.sin_addr
        guard inet_ntop(AF_INET, &addr, &buf, socklen_t(INET_ADDRSTRLEN)) != nil else { return nil }
        let ip = String(cString: buf)
        return ip.hasPrefix("127.") || ip == "0.0.0.0" ? nil : ip
    }
}
