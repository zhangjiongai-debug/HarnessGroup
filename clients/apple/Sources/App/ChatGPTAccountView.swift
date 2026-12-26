import AppKit
import SwiftUI

/// "Sign in with ChatGPT" account section shown in Model Settings for ChatGPT-login profiles.
/// Aligned with HarnessStudio's ChatGPTAccountSection; tokens are stored exclusively on the Control Plane.
struct ChatGPTAccountSection: View {
    let endpointID: String
    @Binding var profile: ModelProfileDTO
    var ensureSavedProfile: () async throws -> ModelProfileDTO
    var onProfileUpdated: (ModelProfileDTO) -> Void
    var onSignedIn: () -> Void

    @EnvironmentObject private var store: EndpointStore
    @State private var busy = false
    @State private var message = ""
    @State private var activeServer: ChatGPTLoopbackServer?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("ChatGPT 账号").font(.caption.weight(.semibold))
            if profile.oauthConnected {
                HStack(spacing: 6) {
                    Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
                    Text(profile.oauthEmail.isEmpty ? "已登录" : profile.oauthEmail).textSelection(.enabled)
                    Spacer()
                    Text("已连接").font(.caption).foregroundStyle(.secondary)
                }
                Text(
                    profile.oauthPlanUsageEnabled
                        ? "正在使用 ChatGPT 套餐额度调用模型，不需要 API 密钥。凭证统一加密保存在 harness-server，控制端与工作节点仅在内存中临时使用。"
                        : "已登录，但没有授权使用 ChatGPT 套餐额度，暂时不能调用模型。请点「重新授权」并在浏览器中允许使用套餐。"
                )
                .font(.caption)
                .foregroundStyle(profile.oauthPlanUsageEnabled ? Color.secondary : Color.orange)
                HStack {
                    Button("管理用量") { NSWorkspace.shared.open(ChatGPTOAuthClient.usageSettingsURL) }
                        .help("在浏览器中打开 ChatGPT 设置，查看和调整此应用的用量")
                    Button(profile.oauthPlanUsageEnabled ? "重新登录" : "重新授权") {
                        signIn(forceConsent: !profile.oauthPlanUsageEnabled)
                    }
                    .disabled(busy)
                    Button("退出登录") { signOut() }
                        .disabled(busy)
                    Spacer()
                }
            } else {
                HStack {
                    Button {
                        signIn(forceConsent: false)
                    } label: {
                        Label(
                            profile.oauthReauthRequired ? "重新登录 ChatGPT" : "使用 ChatGPT 登录",
                            systemImage: "person.crop.circle.badge.checkmark"
                        )
                    }
                    .disabled(busy)
                    Spacer()
                }
                if profile.oauthReauthRequired {
                    Text("之前的 ChatGPT 登录已失效，请重新登录。").font(.caption).foregroundStyle(.orange)
                }
                Text("点击后会在浏览器中打开 ChatGPT 授权页面。登录、选择工作区并允许使用 ChatGPT 套餐后回到这里即可。需要 ChatGPT Plus 或 Pro；令牌仅保存在 harness-server，控制端、客户端和工作节点均不持久化。")
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }

            if busy {
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text("等待在浏览器中完成授权…").font(.caption).foregroundStyle(.secondary)
                    Button("取消") { activeServer?.cancel() }.controlSize(.small)
                }
            }

            if !message.isEmpty {
                Text(message)
                    .font(.caption)
                    .textSelection(.enabled)
                    .foregroundStyle(message.hasPrefix("✓") ? .green : .red)
            }
        }
        .onDisappear {
            activeServer?.cancel()
            activeServer?.stop()
            activeServer = nil
        }
    }

    private func signIn(forceConsent: Bool) {
        busy = true
        message = ""
        Task {
            let server = ChatGPTLoopbackServer()
            activeServer = server
            defer {
                server.stop()
                if activeServer === server { activeServer = nil }
                busy = false
            }
            do {
                let savedProfile = try await ensureSavedProfile()
                try await server.start()
                let started = try await store.startChatGptOAuth(
                    profileID: savedProfile.id,
                    redirectURI: server.redirectURI,
                    forceConsent: forceConsent,
                    endpointID: endpointID
                )
                NSWorkspace.shared.open(started.authorizeURL)

                let callbackURL = try await server.waitForCallback()
                let cb = ChatGPTOAuthClient.parseCallback(callbackURL)
                guard cb.state == started.state else { throw ChatGPTOAuthClientError.stateMismatch }
                if let err = cb.error {
                    if err == "access_denied" { throw ChatGPTOAuthClientError.denied }
                    throw ChatGPTOAuthClientError.oauth(cb.errorDescription.map { "\(err)：\($0)" } ?? err)
                }
                guard let code = cb.code else { throw ChatGPTOAuthClientError.oauth("回调中没有授权码") }

                let updated = try await store.completeChatGptOAuth(
                    profileID: savedProfile.id,
                    state: started.state,
                    code: code,
                    clientID: cb.clientID,
                    scope: cb.scope,
                    endpointID: endpointID
                )
                onProfileUpdated(updated)
                message = updated.oauthPlanUsageEnabled
                    ? "✓ 已登录 \(updated.oauthEmail.isEmpty ? "ChatGPT" : updated.oauthEmail)"
                    : "✗ 没有获得使用 ChatGPT 套餐的授权"
                if updated.oauthPlanUsageEnabled {
                    onSignedIn()
                }
            } catch let e as ChatGPTOAuthClientError where e == .cancelled {
                message = ""
            } catch {
                message = "✗ " + error.localizedDescription
            }
        }
    }

    private func signOut() {
        guard !profile.id.isEmpty else { return }
        busy = true
        message = ""
        Task {
            defer { busy = false }
            do {
                let res = try await store.signOutChatGptOAuth(profileID: profile.id, endpointID: endpointID)
                onProfileUpdated(res.profile)
                message = res.remoteRevoked
                    ? "✓ 已退出登录"
                    : "✗ 已在控制层退出，但未能确认远端撤销。可在 ChatGPT 设置中断开此应用。"
            } catch {
                message = "✗ " + error.localizedDescription
            }
        }
    }
}
