import Foundation

struct EndpointConfig: Codable, Identifiable, Equatable {
    var id: String
    var name: String
    var baseURL: String
}

struct DirectoryError: LocalizedError {
    let message: String
    var errorDescription: String? { message }
}

// Do not follow redirects to a different directory, especially on writes.
private final class DirectoryRedirectPolicy: NSObject, URLSessionTaskDelegate {
    func urlSession(_ session: URLSession, task: URLSessionTask, willPerformHTTPRedirection response: HTTPURLResponse,
                    newRequest request: URLRequest, completionHandler: @escaping (URLRequest?) -> Void) {
        completionHandler(nil)
    }
}

struct ControlDirectory: Codable, Equatable {
    var address: String = "http://127.0.0.1:8090"
    var token: String = ""

    enum Operation {
        case list
        case save(id: String?, name: String, url: String)
        case remove(id: String)
    }

    static func normalized(_ raw: String) -> String? {
        var value = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !value.contains(where: { $0.isWhitespace || $0 == "\\" }),
              let parts = URLComponents(string: value, encodingInvalidCharacters: false),
              ["http", "https"].contains(parts.scheme?.lowercased()), parts.host?.isEmpty == false,
              parts.user == nil, parts.password == nil, parts.query == nil, parts.fragment == nil,
              (1...65535).contains(parts.port ?? 80), parts.url != nil else { return nil }
        while value.last == "/" { value.removeLast() }
        return value
    }

    func request(_ operation: Operation) async throws -> [EndpointConfig] {
        guard let root = Self.normalized(address), let url = URL(string: root + "/api/v1/controls") else {
            throw DirectoryError(message: "请填写有效的 harness-server HTTP(S) 地址。")
        }
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 10)
        if !token.isEmpty { request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        switch operation {
        case .list: break
        case let .save(id, name, address):
            guard let baseURL = Self.normalized(address) else { throw DirectoryError(message: "控制层地址无效。") }
            if let id { request.url = url.appendingPathComponent(id) }
            request.httpMethod = id == nil ? "POST" : "PUT"
            request.setValue("application/json", forHTTPHeaderField: "Content-Type")
            request.httpBody = try JSONEncoder().encode(["name": name, "baseURL": baseURL])
        case let .remove(id):
            request.url = url.appendingPathComponent(id)
            request.httpMethod = "DELETE"
        }
        let session = URLSession(configuration: .ephemeral, delegate: DirectoryRedirectPolicy(), delegateQueue: nil)
        defer { session.finishTasksAndInvalidate() }
        let (data, response) = try await session.data(for: request)
        switch (response as? HTTPURLResponse)?.statusCode {
        case 200, 201: break
        case 401, 403: throw DirectoryError(message: "无权访问 harness-server，请检查访问令牌。")
        case 404: throw DirectoryError(message: "找不到目录或控制层，请核对地址并刷新。")
        case 409: throw DirectoryError(message: "该控制层地址已存在。")
        case let code: throw DirectoryError(message: "harness-server 请求失败（HTTP \(code ?? 0)）。")
        }
        return try Self.decode(data)
    }

    static func decode(_ data: Data) throws -> [EndpointConfig] {
        var ids = Set<String>()
        guard let list = try? JSONDecoder().decode([EndpointConfig].self, from: data),
              list.allSatisfy({ UUID(uuidString: $0.id) != nil && ids.insert($0.id).inserted && normalized($0.baseURL) == $0.baseURL }) else {
            throw DirectoryError(message: "harness-server 返回的控制层列表无效。")
        }
        return list
    }
}
