import AppKit
import SwiftUI

struct ChatGPTQuotaBadge: View {
    struct Account: Hashable {
        let endpointID: String
        let profileID: String
        let email: String
        let connected: Bool
        let planUsageEnabled: Bool
        let reauthRequired: Bool
        let expiresAtUnixMs: Int64
        let statusHint: String?

        var isReady: Bool {
            connected && planUsageEnabled && !reauthRequired
        }

        var statusLabel: String {
            if let statusHint, !statusHint.isEmpty { return statusHint }
            return isReady ? "已就绪" : "未登录"
        }

        var statusColor: Color {
            if isReady { return .green }
            if reauthRequired || (connected && !planUsageEnabled) { return .orange }
            return .secondary
        }

        var statusSymbol: String {
            if isReady { return "checkmark.circle.fill" }
            if reauthRequired || (connected && !planUsageEnabled) { return "exclamationmark.circle.fill" }
            return "person.crop.circle.badge.questionmark"
        }

        var expiresAt: Date? {
            guard connected, expiresAtUnixMs > 0 else { return nil }
            return Date(timeIntervalSince1970: Double(expiresAtUnixMs) / 1000)
        }
    }

    let account: Account
    @State private var showing = false
    @State private var hovered = false

    private var summary: String {
        if account.isReady {
            let who = account.email.isEmpty ? "已登录" : account.email
            return "ChatGPT OAuth 已就绪（\(who)）\n凭据由控制面托管"
        }
        return "ChatGPT OAuth：\(account.statusLabel)"
    }

    var body: some View {
        Button { showing.toggle() } label: {
            Image(systemName: account.statusSymbol)
                .font(.system(size: 14, weight: .medium))
                .foregroundStyle(account.statusColor)
                .frame(width: 32, height: 32)
                .background(Color.primary.opacity(hovered ? 0.08 : 0), in: Circle())
                .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .onHover { hovered = $0 }
        .help(summary)
        .accessibilityLabel("ChatGPT OAuth 状态")
        .accessibilityValue(summary)
        .popover(isPresented: $showing, arrowEdge: .top) {
            details
        }
    }

    private var details: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                Circle().fill(account.statusColor).frame(width: 8, height: 8)
                Text("ChatGPT OAuth 状态").fontWeight(.medium)
                Spacer()
                Text(account.statusLabel)
                    .font(.caption.weight(.medium))
                    .foregroundStyle(account.statusColor)
            }

            VStack(alignment: .leading, spacing: 6) {
                if !account.email.isEmpty {
                    infoRow("账号", account.email)
                }
                infoRow("连接状态", account.connected ? (account.reauthRequired ? "需重新登录" : "已连接（控制面托管）") : "未登录")
                if account.connected {
                    infoRow("套餐授权", account.planUsageEnabled ? "已授权" : "未授权")
                }
                if let expiresAt = account.expiresAt {
                    infoRow("令牌有效期", expiresAt.formatted(.dateTime.month().day().hour().minute()))
                }
            }
            .font(.caption)

            Divider()

            if let hint = account.statusHint {
                Text("请在模型设置中检查 ChatGPT 登录和套餐授权（\(hint)）。")
                    .font(.caption)
                    .foregroundStyle(.orange)
                    .fixedSize(horizontal: false, vertical: true)
            } else {
                Text("OpenAI 尚未开放 Sign in with ChatGPT 官方额度查询接口，暂不展示 5 小时/每周剩余额度。")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }

            HStack {
                Spacer()
                Button {
                    NSWorkspace.shared.open(ChatGPTOAuthClient.usageSettingsURL)
                } label: {
                    Label("管理用量", systemImage: "arrow.up.right.square")
                        .font(.caption)
                }
                .buttonStyle(.link)
            }
        }
        .font(.callout)
        .padding(16)
        .frame(width: 310)
    }

    private func infoRow(_ label: String, _ value: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text(label).foregroundStyle(.secondary)
            Spacer()
            Text(value).lineLimit(1).truncationMode(.middle)
        }
    }
}
