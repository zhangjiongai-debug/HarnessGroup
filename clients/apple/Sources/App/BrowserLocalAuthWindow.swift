import AppKit
import Network
import SwiftUI
import WebKit

// MARK: - ViewModel & WebKit Coordinator for Zero-Latency Local Verification

@MainActor
final class BrowserLocalAuthViewModel: NSObject, ObservableObject, WKNavigationDelegate, WKUIDelegate {
    enum ProxyStatus: Equatable {
        case preparing
        case workerDirect(workerID: String, natPunched: Bool)
        case localFallback
    }

    @Published var addressText: String
    @Published var pageTitle: String = "本地安全验证与登录"
    @Published var isLoading: Bool = true
    @Published var progress: Double = 0.05
    @Published var canGoBack: Bool = false
    @Published var canGoForward: Bool = false
    @Published var proxyStatus: ProxyStatus = .preparing
    @Published var syncing: Bool = false
    @Published var errorMessage: String?
    @Published fileprivate(set) var webView: WKWebView?

    let sessionID: String
    private let initialURLString: String
    private let bridge: QuicBrowserProxyBridge
    private let quicEnabled: Bool
    private let onSynced: (BrowserPageStateDTO?) -> Void
    private let onCancel: () -> Void
    private var observations: [NSKeyValueObservation] = []
    private var started = false

    init(
        sessionID: String,
        initialURL: String,
        bridge: QuicBrowserProxyBridge,
        quicEnabled: Bool,
        onSynced: @escaping (BrowserPageStateDTO?) -> Void,
        onCancel: @escaping () -> Void
    ) {
        let normalized = Self.normalizeInitialURL(initialURL)
        self.sessionID = sessionID
        self.initialURLString = normalized
        self.addressText = normalized
        self.bridge = bridge
        self.quicEnabled = quicEnabled
        self.onSynced = onSynced
        self.onCancel = onCancel
        super.init()
    }

    private static func normalizeInitialURL(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty || trimmed.lowercased() == "about:blank" {
            return "https://www.bing.com"
        }
        if trimmed.hasPrefix("http://") || trimmed.hasPrefix("https://") {
            return trimmed
        }
        return "https://" + trimmed
    }

    func startIfNeeded() {
        guard !started else { return }
        started = true
        Task { @MainActor in
            await prepareWebView()
        }
    }

    func tearDown() {
        observations.removeAll()
        webView?.navigationDelegate = nil
        webView?.uiDelegate = nil
        webView?.stopLoading()
        webView = nil
        bridge.stop()
    }

    private func prepareWebView() async {
        isLoading = true
        errorMessage = nil

        await bridge.start(quicEnabled: quicEnabled)
        let remoteSeed = await bridge.exportRemoteAuthState()

        let dataStore = WKWebsiteDataStore.nonPersistent()
        if bridge.isDirectProxyActive,
           let port = NWEndpoint.Port(rawValue: bridge.localPort) {
            let endpoint = NWEndpoint.hostPort(host: .ipv4(.loopback), port: port)
            let proxyConfig = ProxyConfiguration(socksv5Proxy: endpoint)
            dataStore.proxyConfigurations = [proxyConfig]
            proxyStatus = .workerDirect(workerID: bridge.workerID, natPunched: bridge.isNatPunched)
        } else {
            proxyStatus = .localFallback
        }

        // Pre-seed remote cookies (e.g. pre-login CSRF / captcha flow tickets) before navigation.
        let cookieStore = dataStore.httpCookieStore
        for param in remoteSeed.cookies {
            if let hc = param.toHTTPCookie() {
                await Self.setCookie(hc, in: cookieStore)
            }
        }

        let config = WKWebViewConfiguration()
        config.websiteDataStore = dataStore
        config.preferences.javaScriptCanOpenWindowsAutomatically = true
        config.defaultWebpagePreferences.allowsContentJavaScript = true

        // Keep native Mac Safari/WebKit identity intact (do NOT spoof Chrome User-Agent on WebKit,
        // as anti-bot scripts cross-check navigator.vendor / engine traits against UA).
        let wv = WKWebView(frame: .zero, configuration: config)
        wv.navigationDelegate = self
        wv.uiDelegate = self
        wv.allowsBackForwardNavigationGestures = true
        installObservers(on: wv)
        self.webView = wv

        let targetStr = (!remoteSeed.url.isEmpty && remoteSeed.url != "about:blank")
            ? Self.normalizeInitialURL(remoteSeed.url)
            : initialURLString
        addressText = targetStr
        if let url = URL(string: targetStr) {
            wv.load(URLRequest(url: url))
        } else {
            isLoading = false
        }
    }

    private func installObservers(on wv: WKWebView) {
        observations = [
            wv.observe(\.url, options: [.new]) { [weak self] view, _ in
                let latest = view.url?.absoluteString ?? ""
                Task { @MainActor [weak self] in
                    guard let self, !latest.isEmpty else { return }
                    self.addressText = latest
                }
            },
            wv.observe(\.title, options: [.new]) { [weak self] view, _ in
                let latest = view.title ?? ""
                Task { @MainActor [weak self] in
                    guard let self, !latest.isEmpty else { return }
                    self.pageTitle = latest
                }
            },
            wv.observe(\.estimatedProgress, options: [.new]) { [weak self] view, _ in
                let p = view.estimatedProgress
                Task { @MainActor [weak self] in
                    self?.progress = max(0.05, min(1.0, p))
                }
            },
            wv.observe(\.isLoading, options: [.new]) { [weak self] view, _ in
                let loading = view.isLoading
                Task { @MainActor [weak self] in
                    self?.isLoading = loading
                }
            },
            wv.observe(\.canGoBack, options: [.new]) { [weak self] view, _ in
                let v = view.canGoBack
                Task { @MainActor [weak self] in
                    self?.canGoBack = v
                }
            },
            wv.observe(\.canGoForward, options: [.new]) { [weak self] view, _ in
                let v = view.canGoForward
                Task { @MainActor [weak self] in
                    self?.canGoForward = v
                }
            },
        ]
    }

    func navigateToAddressBar() {
        guard let wv = webView else { return }
        let target = Self.normalizeInitialURL(addressText)
        addressText = target
        if let url = URL(string: target) {
            errorMessage = nil
            wv.load(URLRequest(url: url))
        }
    }

    func goBack() { webView?.goBack() }
    func goForward() { webView?.goForward() }
    func reloadOrStop() {
        guard let wv = webView else { return }
        if wv.isLoading {
            wv.stopLoading()
        } else {
            errorMessage = nil
            wv.reload()
        }
    }

    func cancel() {
        onCancel()
    }

    func completeAndSync() {
        guard !syncing, let wv = webView else { return }
        syncing = true
        errorMessage = nil

        Task { @MainActor in
            do {
                let bundle = await Self.captureAuthBundle(from: wv, fallbackURL: addressText)
                let updatedState = try await bridge.importRemoteAuthState(bundle)
                ClientDiag.log("browser_local_auth_synced", fields: [
                    "session_id": sessionID,
                    "proxied": bridge.isDirectProxyActive,
                    "cookie_count": bundle.cookies.count,
                    "local_storage_keys": bundle.localStorage.count,
                    "session_storage_keys": bundle.sessionStorage.count,
                ])
                syncing = false
                onSynced(updatedState)
            } catch {
                syncing = false
                errorMessage = "同步登录态失败：\(error.localizedDescription)"
            }
        }
    }

    private static func setCookie(_ cookie: HTTPCookie, in store: WKHTTPCookieStore) async {
        await withCheckedContinuation { (cont: CheckedContinuation<Void, Never>) in
            store.setCookie(cookie) {
                cont.resume()
            }
        }
    }

    private static func allCookies(from store: WKHTTPCookieStore) async -> [HTTPCookie] {
        await withCheckedContinuation { (cont: CheckedContinuation<[HTTPCookie], Never>) in
            store.getAllCookies { cookies in
                cont.resume(returning: cookies)
            }
        }
    }

    private static func evaluateString(_ script: String, in wv: WKWebView) async -> String? {
        await withCheckedContinuation { (cont: CheckedContinuation<String?, Never>) in
            wv.evaluateJavaScript(script) { result, _ in
                cont.resume(returning: result as? String)
            }
        }
    }

    private static func captureAuthBundle(from wv: WKWebView, fallbackURL: String) async -> BrowserAuthBundleDTO {
        let storageScript = #"""
        (() => {
          const read = (store) => {
            const out = {};
            try {
              if (!store) return out;
              for (let i = 0; i < store.length; i++) {
                const k = store.key(i);
                if (k !== null) out[k] = store.getItem(k) ?? "";
              }
            } catch (e) {}
            return out;
          };
          return JSON.stringify({
            href: (window.location && window.location.href) || "",
            origin: (window.location && window.location.origin) || "",
            localStorage: read(window.localStorage),
            sessionStorage: read(window.sessionStorage)
          });
        })()
        """#

        struct JsCapture: Decodable {
            var href: String?
            var origin: String?
            var localStorage: [String: String]?
            var sessionStorage: [String: String]?
        }

        var finalURL = wv.url?.absoluteString ?? fallbackURL
        var origin = ""
        var localStore: [String: String] = [:]
        var sessionStore: [String: String] = [:]

        if let rawJSON = await evaluateString(storageScript, in: wv),
           let data = rawJSON.data(using: .utf8),
           let parsed = try? JSONDecoder().decode(JsCapture.self, from: data) {
            if let href = parsed.href, !href.isEmpty, href != "about:blank" {
                finalURL = href
            }
            if let orig = parsed.origin, orig != "null", !orig.isEmpty {
                origin = orig
            }
            localStore = parsed.localStorage ?? [:]
            sessionStore = parsed.sessionStorage ?? [:]
        }

        if origin.isEmpty,
           let comps = URLComponents(string: finalURL),
           let scheme = comps.scheme,
           let host = comps.host {
            if let port = comps.port {
                origin = "\(scheme)://\(host):\(port)"
            } else {
                origin = "\(scheme)://\(host)"
            }
        }

        let rawCookies = await allCookies(from: wv.configuration.websiteDataStore.httpCookieStore)
        let mappedCookies = rawCookies.compactMap(BrowserCookieParamDTO.init(httpCookie:))

        return BrowserAuthBundleDTO(
            url: finalURL,
            origin: origin,
            cookies: mappedCookies,
            localStorage: localStore,
            sessionStorage: sessionStore
        )
    }

    // MARK: - WKNavigationDelegate & WKUIDelegate

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        let nsErr = error as NSError
        if nsErr.domain == NSURLErrorDomain && nsErr.code == NSURLErrorCancelled { return }
        errorMessage = "页面加载失败：\(error.localizedDescription)"
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: Error) {
        let nsErr = error as NSError
        if nsErr.domain == NSURLErrorDomain && nsErr.code == NSURLErrorCancelled { return }
        errorMessage = "页面加载失败：\(error.localizedDescription)"
    }

    func webView(
        _ webView: WKWebView,
        createWebViewWith configuration: WKWebViewConfiguration,
        for navigationAction: WKNavigationAction,
        windowFeatures: WKWindowFeatures
    ) -> WKWebView? {
        // Redirect OAuth / SSO popup links (`window.open` / `target="_blank"`) into the active WebView
        // so third-party login flows complete seamlessly inside the same proxy & cookie store.
        if navigationAction.targetFrame == nil || navigationAction.targetFrame?.isMainFrame == false {
            webView.load(navigationAction.request)
        }
        return nil
    }

    func webView(
        _ webView: WKWebView,
        runJavaScriptAlertPanelWithMessage message: String,
        initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping () -> Void
    ) {
        let alert = NSAlert()
        alert.messageText = message
        alert.addButton(withTitle: "确定")
        if let win = webView.window {
            alert.beginSheetModal(for: win) { _ in completionHandler() }
        } else {
            alert.runModal()
            completionHandler()
        }
    }

    func webView(
        _ webView: WKWebView,
        runJavaScriptConfirmPanelWithMessage message: String,
        initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping (Bool) -> Void
    ) {
        let alert = NSAlert()
        alert.messageText = message
        alert.addButton(withTitle: "确定")
        alert.addButton(withTitle: "取消")
        if let win = webView.window {
            alert.beginSheetModal(for: win) { resp in
                completionHandler(resp == .alertFirstButtonReturn)
            }
        } else {
            let resp = alert.runModal()
            completionHandler(resp == .alertFirstButtonReturn)
        }
    }
}

// MARK: - SwiftUI Hosting Views

private struct HostedAuthWebView: NSViewRepresentable {
    let webView: WKWebView

    func makeNSView(context: Context) -> NSView {
        let container = NSView()
        webView.translatesAutoresizingMaskIntoConstraints = false
        container.addSubview(webView)
        NSLayoutConstraint.activate([
            webView.leadingAnchor.constraint(equalTo: container.leadingAnchor),
            webView.trailingAnchor.constraint(equalTo: container.trailingAnchor),
            webView.topAnchor.constraint(equalTo: container.topAnchor),
            webView.bottomAnchor.constraint(equalTo: container.bottomAnchor),
        ])
        return container
    }

    func updateNSView(_ nsView: NSView, context: Context) {}
}

struct BrowserLocalAuthContentView: View {
    @ObservedObject var model: BrowserLocalAuthViewModel

    var body: some View {
        VStack(spacing: 0) {
            topToolbar
            if model.isLoading {
                ProgressView(value: model.progress)
                    .progressViewStyle(.linear)
                    .frame(height: 2)
            } else {
                Divider()
            }

            ZStack {
                if let wv = model.webView {
                    HostedAuthWebView(webView: wv)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    VStack(spacing: 10) {
                        ProgressView()
                        Text("正在建立工作节点代理通道并同步初始会话…")
                            .font(.callout)
                            .foregroundStyle(.secondary)
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }

            if let err = model.errorMessage, !err.isEmpty {
                HStack(spacing: 6) {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .foregroundStyle(.orange)
                    Text(err)
                        .font(.caption)
                        .foregroundStyle(.primary)
                        .lineLimit(2)
                    Spacer()
                    Button("关闭提示") { model.errorMessage = nil }
                        .font(.caption)
                        .buttonStyle(.borderless)
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .background(Color.orange.opacity(0.10))
            }

            Divider()
            bottomActionBar
        }
        .frame(minWidth: 780, minHeight: 560)
        .onAppear { model.startIfNeeded() }
    }

    private var topToolbar: some View {
        HStack(spacing: 8) {
            Button(action: model.goBack) {
                Image(systemName: "chevron.left")
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
            .disabled(!model.canGoBack || model.webView == nil)
            .help("后退")

            Button(action: model.goForward) {
                Image(systemName: "chevron.right")
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
            .disabled(!model.canGoForward || model.webView == nil)
            .help("前进")

            Button(action: model.reloadOrStop) {
                Image(systemName: model.isLoading ? "xmark" : "arrow.clockwise")
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
            .disabled(model.webView == nil)
            .help(model.isLoading ? "停止加载" : "刷新页面")

            TextField("输入网址…", text: $model.addressText)
                .textFieldStyle(.roundedBorder)
                .font(.system(.caption, design: .monospaced))
                .onSubmit { model.navigateToAddressBar() }

            proxyBadge
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(.regularMaterial)
    }

    @ViewBuilder
    private var proxyBadge: some View {
        switch model.proxyStatus {
        case .preparing:
            HStack(spacing: 4) {
                ProgressView().controlSize(.mini)
                Text("连接节点代理中…")
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 3)
            .background(Color.secondary.opacity(0.12))
            .clipShape(Capsule())
            .fixedSize()

        case .workerDirect(_, let natPunched):
            HStack(spacing: 4) {
                Circle().fill(Color.green).frame(width: 6, height: 6)
                Text(natPunched ? "节点代理已连接 (NAT直连 · IP一致)" : "节点代理已连接 (出口IP一致)")
                    .font(.caption2.weight(.medium))
                    .foregroundStyle(.green)
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 3)
            .background(Color.green.opacity(0.12))
            .clipShape(Capsule())
            .fixedSize()
            .help("当前窗口所有网页请求均由远程工作节点转发，本地零渲染延迟，且出口 IP 与远程浏览器完全一致")

        case .localFallback:
            HStack(spacing: 4) {
                Circle().fill(Color.orange).frame(width: 6, height: 6)
                Text("本机网络直连 (仅同步 Cookie)")
                    .font(.caption2.weight(.medium))
                    .foregroundStyle(.orange)
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 3)
            .background(Color.orange.opacity(0.12))
            .clipShape(Capsule())
            .fixedSize()
            .help("当前无法通过 QUIC 直连工作节点，页面使用本机网络打开；完成后仍会将登录 Cookie 同步至远程浏览器")
        }
    }

    private var bottomActionBar: some View {
        HStack(spacing: 12) {
            Image(systemName: "checkmark.shield.fill")
                .foregroundStyle(.green)
            Text("在此本地窗口（零画面延迟）完成滑块验证或登录后，点击右侧按钮将完整登录态同步给远程 AI 浏览器。")
                .font(.caption)
                .foregroundStyle(.secondary)
                .lineLimit(2)

            Spacer(minLength: 8)

            Button("取消") {
                model.cancel()
            }
            .controlSize(.regular)
            .disabled(model.syncing)

            Button {
                model.completeAndSync()
            } label: {
                HStack(spacing: 6) {
                    if model.syncing {
                        ProgressView().controlSize(.small)
                    }
                    Text(model.syncing ? "正在同步会话…" : "已完成验证，同步并交还 AI")
                }
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.regular)
            .disabled(model.webView == nil || model.syncing)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .background(.regularMaterial)
    }
}

// MARK: - Standalone Standard macOS Window Controller

@MainActor
final class BrowserLocalAuthWindowController: NSObject, NSWindowDelegate {
    private var window: NSWindow?
    private var activeModel: BrowserLocalAuthViewModel?

    var isVisible: Bool { window?.isVisible ?? false }

    func present(
        sessionID: String,
        initialURL: String,
        client: HarnessConnectClient,
        preferredWorkerID: String,
        quicEnabled: Bool,
        onSynced: @escaping (BrowserPageStateDTO?) -> Void
    ) {
        if let existing = window, existing.isVisible, activeModel?.sessionID == sessionID {
            NSApp.activate(ignoringOtherApps: true)
            existing.makeKeyAndOrderFront(nil)
            return
        }
        close()

        let bridge = QuicBrowserProxyBridge(
            client: client,
            sessionID: sessionID,
            preferredWorkerID: preferredWorkerID
        )
        let vm = BrowserLocalAuthViewModel(
            sessionID: sessionID,
            initialURL: initialURL,
            bridge: bridge,
            quicEnabled: quicEnabled,
            onSynced: { [weak self] updatedState in
                onSynced(updatedState)
                self?.close()
            },
            onCancel: { [weak self] in
                self?.close()
            }
        )
        self.activeModel = vm

        let defaultSize = NSSize(width: 1060, height: 740)
        let win = NSWindow(
            contentRect: NSRect(origin: .zero, size: defaultSize),
            styleMask: [.titled, .closable, .resizable, .miniaturizable],
            backing: .buffered,
            defer: false
        )
        win.title = "本地安全验证与登录（通过工作节点代理）"
        win.minSize = NSSize(width: 780, height: 560)
        win.isReleasedWhenClosed = false
        win.delegate = self
        win.contentView = NSHostingView(rootView: BrowserLocalAuthContentView(model: vm))

        if let mainFrame = BrowserWindowController.mainWindowFrame() {
            let screen = NSScreen.screens.first { $0.frame.intersects(mainFrame) } ?? NSScreen.main
            let visible = screen?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1440, height: 900)
            let centered = BrowserPiP.centeredFrame(size: defaultSize, around: mainFrame, visible: visible)
            win.setFrame(centered, display: true)
        } else {
            win.center()
        }

        self.window = win
        NSApp.activate(ignoringOtherApps: true)
        win.makeKeyAndOrderFront(nil)
    }

    func close() {
        let model = activeModel
        activeModel = nil
        let win = window
        window = nil
        win?.delegate = nil
        win?.orderOut(nil)
        win?.close()
        model?.tearDown()
    }

    func windowWillClose(_ notification: Notification) {
        let model = activeModel
        activeModel = nil
        window = nil
        model?.tearDown()
    }
}
