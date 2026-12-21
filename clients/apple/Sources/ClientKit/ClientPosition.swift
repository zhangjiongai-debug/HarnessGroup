import CryptoKit
import Foundation

struct ClientPosition: Codable, Equatable, Sendable {
    let projectId: String
    let sessionId: String
    let openedAtMs: Int64

    static func userKey(_ input: String) -> String? {
        let id = input.trimmingCharacters(in: .whitespacesAndNewlines).precomposedStringWithCanonicalMapping
        guard !id.isEmpty else { return nil }
        return SHA256.hash(data: Data(id.utf8)).map { String(format: "%02x", $0) }.joined()
    }

    private struct Request: Encodable {
        let userKey: String
        let position: ClientPosition?
    }
    private struct Response: Decodable {
        let position: ClientPosition?
    }

    // Control planes are independent. The responding URL identifies the endpoint;
    // never follow an endpoint supplied in a bookmark or send local credentials.
    static func read(baseURL: String, userKey: String) async throws -> ClientPosition? {
        let data = try await request(baseURL: baseURL, userKey: userKey, position: nil)
        return try JSONDecoder().decode(Response.self, from: data).position
    }

    func save(baseURL: String, userKey: String) async throws {
        _ = try await Self.request(baseURL: baseURL, userKey: userKey, position: self)
    }

    private static func request(baseURL: String, userKey: String, position: ClientPosition?) async throws -> Data {
        guard let base = URL(string: baseURL) else { throw URLError(.badURL) }
        var req = URLRequest(url: base.appendingPathComponent("api/v1/client-position"), timeoutInterval: 3)
        req.httpMethod = "POST"
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        req.httpBody = try JSONEncoder().encode(Request(userKey: userKey, position: position))
        let (data, response) = try await URLSession.shared.data(for: req)
        guard let http = response as? HTTPURLResponse, (200..<300).contains(http.statusCode) else {
            throw URLError(.badServerResponse)
        }
        return data
    }
}
