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

    private static let authCacheStoreID = UUID(uuidString: "9F4A6D2E-7C1B-4E8A-B3D5-2A1E8F90C4B7")!
    private static let safariAppNameForUserAgent = "Version/18.2 Safari/605.1.15"
    /// Cookie-less pure static asset CDNs (on separate registrable domains from auth/API origins)
    /// that serve multi-megabyte JS/CSS/font/image bundles. Allowing WebKit to fetch them directly
    /// avoids round-tripping static assets across high-RTT NAT UDP tunnels while keeping 100% of
    /// dynamic page, API, device-fingerprint, and captcha traffic on the Worker's exact egress IP.
    private static let staticAssetCDNExcludedDomains: [String] = [
        "alicdn.com",
        "tbcdn.cn",
        "mmcdn.cn",
        "360buyimg.com",
        "hdslb.com",
        "xhscdn.com",
    ]

    @Published var addressText: String
    @Published var pageTitle: String = "本地安全验证与登录"
    @Published var isLoading: Bool = true
    @Published var progress: Double = 0.05
    @Published var canGoBack: Bool = false
    @Published var canGoForward: Bool = false
    @Published var proxyStatus: ProxyStatus = .preparing
    @Published private(set) var syncing = false {
        didSet { onSyncingChanged(syncing) }
    }
    @Published var errorMessage: String?
    @Published var handoffReason: String
    @Published var remoteCaptchaURL: String?
    @Published var showCaptchaHelperBanner: Bool = false
    @Published var viewingStandaloneCaptcha: Bool = false
    @Published fileprivate(set) var webView: WKWebView?

    let sessionID: String
    private let initialURLString: String
    private var primaryTargetURLString: String
    private let bridge: QuicBrowserProxyBridge
    private let quicEnabled: Bool
    private let onSyncingChanged: (Bool) -> Void
    private let onSynced: (BrowserPageStateDTO?) -> Void
    private let onCancel: () -> Void
    private let onSwitchToRemote: (() -> Void)?
    private var observations: [NSKeyValueObservation] = []
    private var captchaDetectTask: Task<Void, Never>?
    private var started = false

    var canSwitchToRemote: Bool { onSwitchToRemote != nil }

    init(
        sessionID: String,
        initialURL: String,
        handoffReason: String = "",
        bridge: QuicBrowserProxyBridge,
        quicEnabled: Bool,
        onSyncingChanged: @escaping (Bool) -> Void,
        onSynced: @escaping (BrowserPageStateDTO?) -> Void,
        onCancel: @escaping () -> Void,
        onSwitchToRemote: (() -> Void)? = nil
    ) {
        let normalized = Self.normalizeInitialURL(initialURL)
        self.sessionID = sessionID
        self.initialURLString = normalized
        self.primaryTargetURLString = normalized
        self.addressText = normalized
        self.handoffReason = handoffReason.trimmingCharacters(in: .whitespacesAndNewlines)
        self.bridge = bridge
        self.quicEnabled = quicEnabled
        self.onSyncingChanged = onSyncingChanged
        self.onSynced = onSynced
        self.onCancel = onCancel
        self.onSwitchToRemote = onSwitchToRemote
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
        if syncing { syncing = false }
        captchaDetectTask?.cancel()
        captchaDetectTask = nil
        observations.removeAll()
        let storeToClean = webView?.configuration.websiteDataStore
        webView?.navigationDelegate = nil
        webView?.uiDelegate = nil
        webView?.stopLoading()
        webView = nil
        bridge.stop()
        if let store = storeToClean {
            Task { @MainActor in
                await Self.clearAuthStatePreservingHTTPDiskCache(in: store)
            }
        }
    }

    private func prepareWebView() async {
        isLoading = true
        errorMessage = nil

        await bridge.start(quicEnabled: quicEnabled)
        let remoteSeed = await bridge.exportRemoteAuthState()
        if let cap = remoteSeed.captchaUrl?.trimmingCharacters(in: .whitespacesAndNewlines),
           !cap.isEmpty, cap.hasPrefix("http://") || cap.hasPrefix("https://") {
            remoteCaptchaURL = cap
        }

        // Dedicated data store that preserves WebKit's HTTP disk/memory cache across popups
        // (so multi-MB SPA bundles load instantly from disk) while wiping prior cookies/storage.
        let dataStore = WKWebsiteDataStore(forIdentifier: Self.authCacheStoreID)
        await Self.clearAuthStatePreservingHTTPDiskCache(in: dataStore)

        if bridge.isDirectProxyActive,
           let port = NWEndpoint.Port(rawValue: bridge.localPort) {
            let endpoint = NWEndpoint.hostPort(host: .ipv4(.loopback), port: port)
            // Use `httpCONNECTProxy` instead of `socksv5Proxy`: Apple's `nw_proxy_config_create_http_connect`
            // explicitly advertises TCP-only relaying, preventing WebKit from attempting HTTP/3 QUIC
            // (`Alt-Svc: h3=":443"`) via SOCKS5 UDP ASSOCIATE on sites like Taobao / Alibaba CDN.
            var proxyConfig = ProxyConfiguration(httpCONNECTProxy: endpoint, tlsOptions: nil)
            proxyConfig.excludedDomains = Self.staticAssetCDNExcludedDomains
            dataStore.proxyConfigurations = [proxyConfig]
            proxyStatus = .workerDirect(workerID: bridge.workerID, natPunched: bridge.isNatPunched)
        } else {
            dataStore.proxyConfigurations = []
            proxyStatus = .localFallback
        }

        // Pre-seed remote cookies (e.g. pre-login CSRF / Baxia flow tickets) before navigation.
        let cookieStore = dataStore.httpCookieStore
        for param in remoteSeed.cookies {
            if let hc = param.toHTTPCookie() {
                await Self.setCookie(hc, in: cookieStore)
            }
        }

        let config = WKWebViewConfiguration()
        config.websiteDataStore = dataStore
        config.applicationNameForUserAgent = Self.safariAppNameForUserAgent
        config.preferences.javaScriptCanOpenWindowsAutomatically = true
        config.defaultWebpagePreferences.allowsContentJavaScript = true

        if let seedScript = Self.buildStorageSeedScript(
            origin: remoteSeed.origin,
            localStorage: remoteSeed.localStorage,
            sessionStorage: remoteSeed.sessionStorage
        ) {
            config.userContentController.addUserScript(
                WKUserScript(source: seedScript, injectionTime: .atDocumentStart, forMainFrameOnly: false)
            )
        }

        // Keep native Mac Safari/WebKit identity intact (`Version/18.2 Safari/605.1.15` matches
        // genuine JavaScriptCore + Apple Metal WebGL; upon sync, the remote Chromium tab adopts
        // this exact UA so UA-bound tokens like Taobao `x5sec` / Cloudflare `cf_clearance` stay valid).
        let wv = WKWebView(frame: .zero, configuration: config)
        wv.navigationDelegate = self
        wv.uiDelegate = self
        wv.allowsBackForwardNavigationGestures = true
        installObservers(on: wv)
        self.webView = wv

        let targetStr = (!remoteSeed.url.isEmpty && remoteSeed.url != "about:blank")
            ? Self.normalizeInitialURL(remoteSeed.url)
            : initialURLString
        primaryTargetURLString = targetStr
        addressText = targetStr
        if let url = Self.makeNavigableURL(targetStr) {
            var req = URLRequest(url: url)
            req.setValue("zh-CN,zh-Hans;q=0.9,en;q=0.8", forHTTPHeaderField: "Accept-Language")
            wv.load(req)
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
        viewingStandaloneCaptcha = (target == remoteCaptchaURL)
        if let url = Self.makeNavigableURL(target) {
            errorMessage = nil
            var req = URLRequest(url: url)
            req.setValue("zh-CN,zh-Hans;q=0.9,en;q=0.8", forHTTPHeaderField: "Accept-Language")
            wv.load(req)
        }
    }

    func openStandaloneCaptcha() {
        guard let wv = webView, let cap = remoteCaptchaURL, let url = Self.makeNavigableURL(cap) else { return }
        errorMessage = nil
        viewingStandaloneCaptcha = true
        showCaptchaHelperBanner = false
        addressText = cap
        var req = URLRequest(url: url)
        req.setValue("zh-CN,zh-Hans;q=0.9,en;q=0.8", forHTTPHeaderField: "Accept-Language")
        if let referer = Self.makeNavigableURL(primaryTargetURLString)?.absoluteString {
            req.setValue(referer, forHTTPHeaderField: "Referer")
        }
        wv.load(req)
    }

    func returnToPrimaryPage() {
        guard let wv = webView, let url = Self.makeNavigableURL(primaryTargetURLString) else { return }
        errorMessage = nil
        viewingStandaloneCaptcha = false
        addressText = primaryTargetURLString
        var req = URLRequest(url: url)
        req.setValue("zh-CN,zh-Hans;q=0.9,en;q=0.8", forHTTPHeaderField: "Accept-Language")
        wv.load(req)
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

    func switchToRemoteScreen() {
        onSwitchToRemote?()
    }

    func completeAndSync() {
        guard !syncing, let wv = webView else { return }
        syncing = true
        errorMessage = nil
        // Keep WebKit and its proxy alive until the import finishes or the session ends.
        let window = wv.window
        window?.orderOut(nil)

        Task { @MainActor in
            do {
                let bundle = await Self.captureAuthBundle(
                    from: wv,
                    fallbackURL: addressText,
                    primaryTargetURL: primaryTargetURLString,
                    knownCaptchaURL: remoteCaptchaURL,
                    viewingStandaloneCaptcha: viewingStandaloneCaptcha
                )
                guard webView === wv else { return }
                let updatedState = try await bridge.importRemoteAuthState(bundle)
                guard webView === wv else { return }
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
                guard webView === wv else { return }
                syncing = false
                errorMessage = "同步登录态失败：\(error.localizedDescription)"
                window?.makeKeyAndOrderFront(nil)
            }
        }
    }

    private static func makeNavigableURL(_ raw: String) -> URL? {
        if let direct = URL(string: raw) {
            return direct
        }
        if let encoded = raw.addingPercentEncoding(withAllowedCharacters: .urlFragmentAllowed) {
            return URL(string: encoded)
        }
        return nil
    }

    private static func clearAuthStatePreservingHTTPDiskCache(in store: WKWebsiteDataStore) async {
        let authTypes: Set<String> = [
            WKWebsiteDataTypeCookies,
            WKWebsiteDataTypeLocalStorage,
            WKWebsiteDataTypeSessionStorage,
            WKWebsiteDataTypeIndexedDBDatabases,
            WKWebsiteDataTypeWebSQLDatabases,
        ]
        await withCheckedContinuation { (cont: CheckedContinuation<Void, Never>) in
            store.removeData(ofTypes: authTypes, modifiedSince: .distantPast) {
                cont.resume()
            }
        }
    }

    private static func buildStorageSeedScript(
        origin: String,
        localStorage: [String: String],
        sessionStorage: [String: String]
    ) -> String? {
        let cleanOrigin = origin.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !cleanOrigin.isEmpty, (!localStorage.isEmpty || !sessionStorage.isEmpty) else {
            return nil
        }
        let enc = JSONEncoder()
        guard let origData = try? enc.encode(cleanOrigin),
              let origJSON = String(data: origData, encoding: .utf8),
              let lsData = try? enc.encode(localStorage),
              let lsJSON = String(data: lsData, encoding: .utf8),
              let ssData = try? enc.encode(sessionStorage),
              let ssJSON = String(data: ssData, encoding: .utf8) else {
            return nil
        }
        return """
        (() => {
          try {
            if (!window.location || window.location.origin !== \(origJSON)) return;
            const flag = "__hg_auth_seeded__";
            if (window.sessionStorage && window.sessionStorage.getItem(flag) === "1") return;
            const ls = \(lsJSON);
            for (const [k, v] of Object.entries(ls)) {
              try { if (window.localStorage.getItem(k) === null) window.localStorage.setItem(k, v); } catch (e) {}
            }
            const ss = \(ssJSON);
            for (const [k, v] of Object.entries(ss)) {
              try { if (window.sessionStorage.getItem(k) === null) window.sessionStorage.setItem(k, v); } catch (e) {}
            }
            try { window.sessionStorage.setItem(flag, "1"); } catch (e) {}
          } catch (e) {}
        })();
        """
    }

    private static func isStandaloneCaptchaEndpoint(_ urlStr: String, knownCaptchaURL: String?) -> Bool {
        let trimmed = urlStr.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty { return false }
        if let cap = knownCaptchaURL, !cap.isEmpty, trimmed == cap {
            return true
        }
        let lower = trimmed.lowercased()
        return lower.contains("_____tmd_____/punish")
            || lower.contains("/_____tmd_____/")
            || lower.contains("sec.taobao.com/query.htm")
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

    private static func captureAuthBundle(
        from wv: WKWebView,
        fallbackURL: String,
        primaryTargetURL: String,
        knownCaptchaURL: String?,
        viewingStandaloneCaptcha: Bool
    ) async -> BrowserAuthBundleDTO {
        let storageScript = #"""
        (() => {
          const read = (store) => {
            const out = {};
            try {
              if (!store) return out;
              for (let i = 0; i < store.length; i++) {
                const k = store.key(i);
                if (k !== null && k !== "__hg_auth_seeded__") out[k] = store.getItem(k) ?? "";
              }
            } catch (e) {}
            return out;
          };
          return JSON.stringify({
            href: (window.location && window.location.href) || "",
            origin: (window.location && window.location.origin) || "",
            userAgent: (navigator && navigator.userAgent) || "",
            localStorage: read(window.localStorage),
            sessionStorage: read(window.sessionStorage)
          });
        })()
        """#

        struct JsCapture: Decodable {
            var href: String?
            var origin: String?
            var userAgent: String?
            var localStorage: [String: String]?
            var sessionStorage: [String: String]?
        }

        var finalURL = wv.url?.absoluteString ?? fallbackURL
        var origin = ""
        var userAgent: String?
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
            if let ua = parsed.userAgent?.trimmingCharacters(in: .whitespacesAndNewlines), !ua.isEmpty {
                userAgent = ua
            }
            localStore = parsed.localStorage ?? [:]
            sessionStore = parsed.sessionStorage ?? [:]
        }

        // If the user solved a standalone slider verification page (`_____tmd_____/punish`),
        // restore `primaryTargetURL` so the remote Chromium tab reloads the actual target page
        // using the newly minted `x5sec` clearance cookie instead of navigating to `/punish`.
        if (viewingStandaloneCaptcha || isStandaloneCaptchaEndpoint(finalURL, knownCaptchaURL: knownCaptchaURL)),
           !primaryTargetURL.isEmpty {
            finalURL = primaryTargetURL
            origin = ""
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
            userAgent: userAgent,
            captchaUrl: nil,
            cookies: mappedCookies,
            localStorage: localStore,
            sessionStorage: sessionStore
        )
    }

    // MARK: - WKNavigationDelegate & WKUIDelegate

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        guard remoteCaptchaURL != nil, !viewingStandaloneCaptcha else {
            showCaptchaHelperBanner = false
            return
        }
        captchaDetectTask?.cancel()
        captchaDetectTask = Task { @MainActor [weak self, weak webView] in
            try? await Task.sleep(nanoseconds: 1_200_000_000)
            guard !Task.isCancelled, let self, let wv = webView,
                  self.remoteCaptchaURL != nil, !self.viewingStandaloneCaptcha else { return }
            let detectScript = #"""
            (() => {
              const vis = (el) => {
                if (!el) return false;
                const s = getComputedStyle(el);
                if (s.display === 'none' || s.visibility === 'hidden' || parseFloat(s.opacity) === 0) return false;
                const r = el.getBoundingClientRect();
                return r.width > 4 && r.height > 4;
              };
              const nodes = document.querySelectorAll('#nc_1_n1z, .nc-container, .nc_scale, .baxia-dialog, [id*="baxia"], [class*="baxia" i], [class*="captcha" i], [id*="captcha" i], [class*="geetest" i], iframe[src*="punish"], iframe[src*="baxia"], iframe[src*="captcha"], iframe[src*="verify"], input[type="password"]');
              for (const n of nodes) {
                if (vis(n)) return "visible";
              }
              return "none";
            })()
            """#
            let res = await Self.evaluateString(detectScript, in: wv)
            if !Task.isCancelled {
                self.showCaptchaHelperBanner = (res != "visible")
            }
        }
    }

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

            if !model.handoffReason.isEmpty {
                HStack(spacing: 8) {
                    Image(systemName: "hand.raised.fill")
                        .foregroundStyle(.orange)
                    Text(model.handoffReason)
                        .font(.caption)
                        .foregroundStyle(.primary)
                        .lineLimit(2)
                    Spacer()
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .background(Color.orange.opacity(0.10))
                Divider()
            }

            if model.viewingStandaloneCaptcha {
                HStack(spacing: 8) {
                    Image(systemName: "slider.horizontal.below.rectangle")
                        .foregroundStyle(.blue)
                    Text("当前正在独立滑块验证页，拖动滑块通过验证后可返回原网页查看，或直接点击右下角“已完成验证，同步并交还 AI”。")
                        .font(.caption)
                        .foregroundStyle(.primary)
                        .lineLimit(2)
                    Spacer()
                    Button("返回原网页") {
                        model.returnToPrimaryPage()
                    }
                    .controlSize(.small)
                    .buttonStyle(.bordered)
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .background(Color.blue.opacity(0.10))
                Divider()
            } else if model.showCaptchaHelperBanner, model.remoteCaptchaURL != nil {
                HStack(spacing: 8) {
                    Image(systemName: "shield.lefthalf.filled")
                        .foregroundStyle(.blue)
                    Text("远程浏览器中曾触发滑块验证。若当前页面已正常显示内容可直接点击右下角同步；若需手动完成该滑块验证可点击右侧打开。")
                        .font(.caption)
                        .foregroundStyle(.primary)
                        .lineLimit(2)
                    Spacer()
                    Button("打开滑块验证") {
                        model.openStandaloneCaptcha()
                    }
                    .controlSize(.small)
                    .buttonStyle(.borderedProminent)
                    Button("关闭") {
                        model.showCaptchaHelperBanner = false
                    }
                    .font(.caption)
                    .buttonStyle(.borderless)
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .background(Color.blue.opacity(0.10))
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

            if model.remoteCaptchaURL != nil {
                Button {
                    if model.viewingStandaloneCaptcha {
                        model.returnToPrimaryPage()
                    } else {
                        model.openStandaloneCaptcha()
                    }
                } label: {
                    Label(
                        model.viewingStandaloneCaptcha ? "返回原网页" : "滑块验证页",
                        systemImage: model.viewingStandaloneCaptcha ? "arrow.uturn.backward" : "slider.horizontal.below.rectangle"
                    )
                }
                .font(.caption2)
                .buttonStyle(.bordered)
                .controlSize(.small)
                .disabled(model.webView == nil)
                .help(model.viewingStandaloneCaptcha ? "返回验证前的原网页" : "直接打开远程浏览器中捕获的滑块验证挑战页")
            }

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

            if model.canSwitchToRemote {
                Button("切换远程画面") {
                    model.switchToRemoteScreen()
                }
                .buttonStyle(.bordered)
                .controlSize(.regular)
                .disabled(model.syncing)
                .help("切换到远程浏览器实时画面窗口（不刷新页面，适合纯内存弹窗或付款确认）")
            }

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
    private var onClosedCallback: (() -> Void)?

    var isVisible: Bool { window?.isVisible ?? false }

    func present(
        sessionID: String,
        initialURL: String,
        handoffReason: String = "",
        client: HarnessConnectClient,
        preferredWorkerID: String,
        quicEnabled: Bool,
        onSyncingChanged: @escaping (Bool) -> Void,
        onSynced: @escaping (BrowserPageStateDTO?) -> Void,
        onClosed: (() -> Void)? = nil,
        onSwitchToRemote: (() -> Void)? = nil
    ) {
        if let existing = window, existing.isVisible, activeModel?.sessionID == sessionID {
            let trimmedReason = handoffReason.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmedReason.isEmpty {
                activeModel?.handoffReason = trimmedReason
            }
            NSApp.activate(ignoringOtherApps: true)
            existing.makeKeyAndOrderFront(nil)
            return
        }
        closeQuietly()
        self.onClosedCallback = onClosed

        let bridge = QuicBrowserProxyBridge(
            client: client,
            sessionID: sessionID,
            preferredWorkerID: preferredWorkerID
        )
        let vm = BrowserLocalAuthViewModel(
            sessionID: sessionID,
            initialURL: initialURL,
            handoffReason: handoffReason,
            bridge: bridge,
            quicEnabled: quicEnabled,
            onSyncingChanged: onSyncingChanged,
            onSynced: { [weak self] updatedState in
                self?.closeQuietly()
                onSynced(updatedState)
            },
            onCancel: { [weak self] in
                self?.close()
            },
            onSwitchToRemote: onSwitchToRemote.map { handler in
                { [weak self] in
                    self?.closeQuietly()
                    handler()
                }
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

    /// Closes the window without invoking `onClosedCallback` (used when transitioning via sync or remote switch).
    func closeQuietly() {
        onClosedCallback = nil
        close()
    }

    func close() {
        let model = activeModel
        activeModel = nil
        let closedHandler = onClosedCallback
        onClosedCallback = nil
        let win = window
        window = nil
        win?.delegate = nil
        win?.orderOut(nil)
        win?.close()
        model?.tearDown()
        closedHandler?()
    }

    func windowWillClose(_ notification: Notification) {
        let model = activeModel
        activeModel = nil
        let closedHandler = onClosedCallback
        onClosedCallback = nil
        window = nil
        model?.tearDown()
        closedHandler?()
    }
}
