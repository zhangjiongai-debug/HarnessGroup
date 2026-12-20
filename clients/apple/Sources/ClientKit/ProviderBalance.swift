import Foundation

enum BillingVendor: String, Sendable {
    case qwen, xai
}

extension ModelProfileDTO {
    private var providerHost: String? {
        guard kind != .chatGPT,
              let url = URL(string: baseUrl.trimmingCharacters(in: .whitespacesAndNewlines)),
              url.scheme?.lowercased() == "https", url.user == nil else { return nil }
        return url.host?.lowercased()
    }

    var billingVendor: BillingVendor? {
        guard let host = providerHost else { return nil }
        if ["dashscope.aliyuncs.com", "dashscope-intl.aliyuncs.com", "dashscope-us.aliyuncs.com"].contains(host)
            || host.hasSuffix(".maas.aliyuncs.com") { return .qwen }
        if host == "x.ai" || host.hasSuffix(".x.ai") { return .xai }
        return nil
    }

    var supportsModelBalance: Bool {
        guard let host = providerHost else { return false }
        return billingVendor != nil || ["deepseek.com", "minimax.cn", "minimaxi.com", "bigmodel.cn"].contains {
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
        do {
            let amounts: [ProviderBalanceAmount] = try await callUnary(
                procedure: "/api/v1/provider-balance", request: ["profileId": profileID])
            return amounts.isEmpty ? "不可用" : amounts.map(\.display).joined(separator: " / ")
        } catch ConnectClientError.serverError(_, _, 428) {
            return "未配置"
        }
    }

    func billingSettings(_ profile: ModelProfileDTO, action: String, account: String = "", secret: String = "") async throws -> Bool {
        struct Request: Encodable {
            var profileId, baseUrl, action: String
            var keys: [String: String]
        }
        struct Response: Decodable { var configured: Bool }
        let req = Request(profileId: profile.id, baseUrl: profile.baseUrl, action: action,
                          keys: ["vendor": profile.billingVendor?.rawValue ?? "", "account": account, "secret": secret])
        let response: Response = try await callUnary(procedure: "/api/v1/provider-billing", request: req)
        return response.configured
    }
}
