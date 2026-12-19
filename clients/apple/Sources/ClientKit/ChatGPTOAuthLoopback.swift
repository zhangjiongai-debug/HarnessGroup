import Foundation
import Network

/// Client-side loopback helper for "Sign in with ChatGPT" (SIWC).
/// IMPORTANT: Tokens NEVER touch the macOS client. This loopback listener ONLY captures
/// the OAuth redirect code/state/client_id from the local browser and forwards them
/// directly to the Control Plane for token exchange and encrypted storage.
enum ChatGPTOAuthClient {
    static let callbackPath = "/auth/callback"
    static let preferredPort: UInt16 = 1455
    static let defaultAPIBase = "https://api.openai.com/v1"
    static let usageSettingsURL = URL(string: "https://chatgpt.com/#settings")!

    struct CallbackResult: Equatable, Sendable {
        var code: String?
        var state: String?
        var clientID: String?
        var scope: String?
        var error: String?
        var errorDescription: String?
    }

    static func parseCallback(_ url: URL) -> CallbackResult {
        let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems ?? []
        func value(_ name: String) -> String? {
            items.first { $0.name == name }?.value.flatMap { $0.isEmpty ? nil : $0 }
        }
        return CallbackResult(
            code: value("code"),
            state: value("state"),
            clientID: value("client_id"),
            scope: value("scope"),
            error: value("error"),
            errorDescription: value("error_description")
        )
    }

    static func callbackHTML(ok: Bool) -> String {
        let title = ok ? "已完成授权" : "授权未完成"
        let msg = ok
            ? "可以关闭这个页面，回到 HarnessGroup。"
            : "请回到 HarnessGroup 查看原因后重试。"
        return "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><title>HarnessGroup · \(title)</title></head><body style=\"font-family:-apple-system,sans-serif;text-align:center;padding-top:80px\"><h2>\(title)</h2><p>\(msg)</p></body></html>"
    }
}

enum ChatGPTOAuthClientError: Error, LocalizedError, Equatable {
    case cancelled
    case timedOut
    case denied
    case stateMismatch
    case listener(String)
    case oauth(String)

    var errorDescription: String? {
        switch self {
        case .cancelled: return "已取消登录"
        case .timedOut: return "等待浏览器授权超时，请重试"
        case .denied: return "你在浏览器中拒绝了授权"
        case .stateMismatch: return "授权回调校验失败（state 不符），请重试"
        case .listener(let s): return "无法启动本地回调监听：\(s)"
        case .oauth(let s): return "授权失败：\(s)"
        }
    }
}

/// Minimal HTTP listener on 127.0.0.1 that captures the OpenAI OAuth redirect.
final class ChatGPTLoopbackServer: @unchecked Sendable {
    private let queue = DispatchQueue(label: "com.harnessgroup.chatgpt.loopback")
    private let lock = NSLock()
    private var listener: NWListener?
    private var waiter: CheckedContinuation<URL, Error>?
    private var result: Result<URL, Error>?
    private(set) var port: UInt16 = 0

    var redirectURI: String { "http://127.0.0.1:\(port)\(ChatGPTOAuthClient.callbackPath)" }

    func start(ports: [UInt16] = [ChatGPTOAuthClient.preferredPort, 0]) async throws {
        var lastError = "未知错误"
        for p in ports {
            do {
                port = try await startListener(port: p)
                return
            } catch {
                lastError = error.localizedDescription
            }
        }
        throw ChatGPTOAuthClientError.listener(lastError)
    }

    private func startListener(port p: UInt16) async throws -> UInt16 {
        let params = NWParameters.tcp
        params.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: NWEndpoint.Port(rawValue: p) ?? .any)
        let l = try NWListener(using: params)
        l.newConnectionHandler = { [weak self] c in self?.handle(c) }
        final class OnceBox: @unchecked Sendable {
            private let lock = NSLock()
            private var done = false
            func take() -> Bool {
                lock.lock(); defer { lock.unlock() }
                if done { return false }
                done = true
                return true
            }
        }
        let once = OnceBox()
        return try await withCheckedThrowingContinuation { (cont: CheckedContinuation<UInt16, Error>) in
            l.stateUpdateHandler = { [weak self] state in
                switch state {
                case .ready:
                    if once.take() {
                        self?.lock.lock(); self?.listener = l; self?.lock.unlock()
                        cont.resume(returning: l.port?.rawValue ?? p)
                    }
                case .failed(let e), .waiting(let e):
                    l.cancel()
                    if once.take() { cont.resume(throwing: e) }
                case .cancelled:
                    if once.take() { cont.resume(throwing: ChatGPTOAuthClientError.cancelled) }
                default:
                    break
                }
            }
            l.start(queue: queue)
        }
    }

    func waitForCallback(timeout: TimeInterval = 300) async throws -> URL {
        let timer = Task { [weak self] in
            try? await Task.sleep(nanoseconds: UInt64(timeout * 1_000_000_000))
            if !Task.isCancelled { self?.finish(.failure(ChatGPTOAuthClientError.timedOut)) }
        }
        defer { timer.cancel() }
        return try await withTaskCancellationHandler {
            try await withCheckedThrowingContinuation { (cont: CheckedContinuation<URL, Error>) in
                lock.lock()
                if let r = result { lock.unlock(); cont.resume(with: r); return }
                waiter = cont
                lock.unlock()
            }
        } onCancel: { [weak self] in
            self?.finish(.failure(ChatGPTOAuthClientError.cancelled))
        }
    }

    func cancel() { finish(.failure(ChatGPTOAuthClientError.cancelled)) }

    func stop() {
        lock.lock(); let l = listener; listener = nil; lock.unlock()
        l?.cancel()
    }

    private func finish(_ r: Result<URL, Error>) {
        lock.lock()
        guard result == nil else { lock.unlock(); return }
        result = r
        let w = waiter; waiter = nil
        lock.unlock()
        w?.resume(with: r)
    }

    private func handle(_ c: NWConnection) {
        c.start(queue: queue)
        receive(c, buffer: Data())
    }

    private func receive(_ c: NWConnection, buffer: Data) {
        c.receive(minimumIncompleteLength: 1, maximumLength: 16_384) { [weak self] data, _, isComplete, error in
            guard let self else { c.cancel(); return }
            var buf = buffer
            if let data { buf.append(data) }
            if buf.range(of: Data("\r\n\r\n".utf8)) == nil && !isComplete && error == nil && buf.count < 65_536 {
                self.receive(c, buffer: buf); return
            }
            let firstLine = String(decoding: buf.prefix(8192), as: UTF8.self).components(separatedBy: "\r\n").first ?? ""
            let parts = firstLine.split(separator: " ")
            let target = parts.count >= 2 ? String(parts[1]) : ""
            let url = URL(string: "http://127.0.0.1:\(self.port)\(target)")
            if let url, url.path == ChatGPTOAuthClient.callbackPath {
                let cb = ChatGPTOAuthClient.parseCallback(url)
                let ok = cb.error == nil && cb.code != nil
                self.respond(c, status: "200 OK", html: ChatGPTOAuthClient.callbackHTML(ok: ok))
                self.finish(.success(url))
            } else {
                self.respond(c, status: "404 Not Found", html: "<html><body>Not found</body></html>")
            }
        }
    }

    private func respond(_ c: NWConnection, status: String, html: String) {
        let body = Data(html.utf8)
        let head = "HTTP/1.1 \(status)\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: \(body.count)\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n"
        c.send(content: Data(head.utf8) + body, completion: .contentProcessed { _ in c.cancel() })
    }
}
