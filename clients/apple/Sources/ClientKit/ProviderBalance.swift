import Foundation

extension ModelProfileDTO {
    var supportsModelBalance: Bool {
        guard kind != .chatGPT,
              let url = URL(string: baseUrl.trimmingCharacters(in: .whitespacesAndNewlines)),
              url.scheme?.lowercased() == "https", url.user == nil,
              let host = url.host?.lowercased() else { return false }
        return ["deepseek.com", "minimax.cn", "minimaxi.com", "bigmodel.cn"].contains {
            host == $0 || host.hasSuffix("." + $0)
        }
    }
}

struct ProviderBalanceAmount: Decodable, Sendable {
    let currency: String
    let value: String

    var display: String {
        let symbol = ["CNY": "¥", "USD": "$", "JPY": "JP¥"][currency] ?? currency + " "
        return value.hasPrefix("-") ? "-" + symbol + value.dropFirst() : symbol + value
    }
}

extension HarnessConnectClient {
    func providerBalance(profileID: String) async throws -> String {
        let amounts: [ProviderBalanceAmount] = try await callUnary(
            procedure: "/api/v1/provider-balance", request: ["profileId": profileID])
        return amounts.map(\.display).joined(separator: " / ")
    }
}
