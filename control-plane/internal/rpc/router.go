package rpc

import (
	"connectrpc.com/connect"
	"context"
	"crypto/subtle"
	"encoding/json"
	"net"
	"net/http"
	"net/url"
	"strings"
	"time"

	"github.com/google/uuid"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/artifacts"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/bus"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/crypto"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/scheduler"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/updater"
	"github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1/harnessv1connect"
	"golang.org/x/net/http2"
	"golang.org/x/net/http2/h2c"
)

type ServerConfig struct {
	DataDir            string
	PublicURL          string
	CORSAllowedOrigins string
	WorkerBinDir       string
	InstanceID         string
	AuthToken          string
	WorkerAuthToken    string
	RestartFn          func(exePath string) error
}

type ControlServer struct {
	InstanceID string
	Store      store.Store
	Vault      *crypto.Vault
	Bus        *bus.EventBus
	Hub        *scheduler.Hub
	Artifacts  *artifacts.Handler
	Updater    *updater.Manager
	OAuth      *ChatGPTOAuthManager
	GitHubApp  *GitHubAppManager
	Handler    http.Handler
}

func BuildControlServer(ctx context.Context, cfg ServerConfig, st store.Store) (*ControlServer, error) {
	if cfg.InstanceID == "" {
		cfg.InstanceID = "cp-" + uuid.NewString()[:8]
	}
	vault, err := crypto.LoadOrInitVault(cfg.DataDir)
	if err != nil {
		return nil, err
	}
	eb := bus.NewEventBus()
	hub := scheduler.NewHub(cfg.InstanceID, st, eb)
	hub.StartReaper(ctx, 0)

	artHandler, err := artifacts.NewHandler(cfg.DataDir, st)
	if err != nil {
		return nil, err
	}
	artHandler.StartJanitor(ctx)

	mux := http.NewServeMux()

	oauthMgr := NewChatGPTOAuthManager(st, vault)
	ghAppMgr := NewGitHubAppManager(st, vault)

	catalog := NewCatalogService(st, vault, hub, oauthMgr, ghAppMgr)
	mux.HandleFunc("POST /api/v1/client-position", catalog.clientPosition)
	mux.HandleFunc("POST /api/v1/client-session-preferences", catalog.clientSessionPreferences)
	mux.HandleFunc(balancePath, catalog.providerBalance)
	mux.HandleFunc(billingPath, catalog.billingSettings)
	mux.HandleFunc(voicePath, catalog.transcribe)
	mux.HandleFunc(storageStatsPath, catalog.storageStats)
	mux.HandleFunc("POST "+storageCleanupPath, catalog.storageCleanup)
	mux.HandleFunc("POST "+diagnosticsExportPath, catalog.diagnosticsExport)
	mux.HandleFunc("POST "+directInfoPath, catalog.directInfo)
	mux.HandleFunc("POST "+directPunchPath, catalog.directPunch)
	mux.HandleFunc(projectGitHubAppPolicyPath, catalog.projectGitHubAppPolicy)
	relaySvc := NewRelayService(st, hub, cfg.WorkerAuthToken)
	mux.HandleFunc("POST "+relayWorkersPath, relaySvc.relayWorkers)
	mux.HandleFunc("POST "+relayStreamOpenPath, relaySvc.relayStreamOpen)
	mux.HandleFunc("POST "+relayStreamSendPath, relaySvc.relayStreamSend)
	mux.HandleFunc("POST "+relayWorkerStreamPath, relaySvc.relayWorkerStream)
	mux.HandleFunc("POST "+relayWorkerSendPath, relaySvc.relayWorkerSend)
	mux.HandleFunc(transportConfigPath, relaySvc.transportConfig)
	catPath, catH := harnessv1connect.NewCatalogServiceHandler(catalog, connect.WithInterceptors(DiagInterceptor()))
	mux.Handle(catPath, catH)

	updMgr := updater.NewManager(updater.Config{
		DataDir:   cfg.DataDir,
		RestartFn: cfg.RestartFn,
	})
	clusPath, clusH := harnessv1connect.NewClusterAdminServiceHandler(NewClusterAdminService(st, vault, hub, cfg.WorkerBinDir, cfg.PublicURL, updMgr), connect.WithInterceptors(DiagInterceptor()))
	mux.Handle(clusPath, clusH)

	execSvc := NewExecutionService(st, vault, eb, hub, cfg.PublicURL, oauthMgr, ghAppMgr)
	execSvc.SetArtifactHandler(artHandler)
	catalog.SetExecutionService(execSvc)
	hub.SetOnRunTerminal(execSvc.CleanupTerminalRun)
	execSvc.RecoverInflightRuns(ctx)
	mux.HandleFunc("/api/v1/collaboration", execSvc.collaboration)
	mux.HandleFunc(acpPath, execSvc.acpHandler)
	go execSvc.runTeam(ctx)
	go execSvc.runSchedules(ctx)
	execPath, execH := harnessv1connect.NewExecutionServiceHandler(execSvc, connect.WithInterceptors(DiagInterceptor()))
	mux.Handle(execPath, execH)

	tunnel := NewWorkerTunnelService(st, eb, hub)
	tunnel.oauth = oauthMgr
	tunnel.workerAuthToken = strings.TrimSpace(cfg.WorkerAuthToken)
	tunnel.onRunTerminal = execSvc.CleanupTerminalRun
	tunnel.onRunComplete = func(runID, sessionID string) {
		plan, ok := execSvc.takeAutoTitle(runID)
		if !ok {
			return
		}
		go func() {
			bgCtx := context.Background()
			resolvedProjectID := plan.projectID
			resolvedChatOnly := plan.chatOnly
			if sess, err := st.GetSession(bgCtx, sessionID); err == nil && sess != nil && sess.Summary != nil {
				resolvedProjectID = sess.Summary.ProjectId
				if sess.Summary.GetChatOnly() {
					resolvedChatOnly = true
				}
			}
			if plan.autoTitle {
				_, _ = catalog.generateSessionTitleInternal(bgCtx, sessionID, runID, plan.auxiliaryID, plan.mainID, plan.peerAddr, false)
			}
			if !resolvedChatOnly && plan.auxiliaryID != "" && resolvedProjectID != "" {
				_, _ = catalog.consolidateMemoriesInternal(bgCtx, resolvedProjectID, plan.auxiliaryID, sessionID, runID, plan.peerAddr, false, time.Now())
			}
		}()
	}
	tunPath, tunH := harnessv1connect.NewWorkerTunnelServiceHandler(
		tunnel,
		connect.WithInterceptors(DiagInterceptor()),
		connect.WithReadMaxBytes(128*1024*1024),
	)
	mux.Handle(tunPath, tunH)

	mux.Handle("/api/v1/artifacts", artHandler)
	mux.Handle("/api/v1/artifacts/", artHandler)

	mux.HandleFunc("/healthz", func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(map[string]any{
			"status":         "ok",
			"api_version":    APIVersion,
			"instance_id":    cfg.InstanceID,
			"online_workers": hub.OnlineCount(),
		})
	})

	mux.HandleFunc("/", func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/" {
			http.NotFound(w, r)
			return
		}
		w.Header().Set("Content-Type", "text/html; charset=utf-8")
		_, _ = w.Write([]byte(`<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>HarnessGroup Control Plane</title>
<style>body{font-family:-apple-system,system-ui,sans-serif;max-width:780px;margin:40px auto;padding:0 24px;color:#1d1d1f;line-height:1.6}
.card{border:1px solid #e5e5ea;border-radius:12px;padding:16px 20px;margin:16px 0;background:#fafafa}
.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(160px,1fr));gap:12px}
.metric{background:#fff;border:1px solid #ececef;border-radius:8px;padding:12px}
.label{font-size:12px;color:#6e6e73}.value{font-size:18px;font-weight:600;margin-top:4px}
code{background:#f0f0f3;padding:2px 6px;border-radius:4px;font-size:13px}</style></head>
<body><h1>HarnessGroup Control Plane</h1>
<p>单实例控制层运行中（支持 ConnectRPC / gRPC / HTTP JSON 单端口多协议）。</p>
<div class="card"><div class="grid">
<div class="metric"><div class="label">状态</div><div class="value" id="st">加载中…</div></div>
<div class="metric"><div class="label">实例 ID</div><div class="value" id="inst">-</div></div>
<div class="metric"><div class="label">API 版本</div><div class="value" id="ver">-</div></div>
<div class="metric"><div class="label">在线 Worker</div><div class="value" id="wk">-</div></div>
</div></div>
<div class="card"><strong>核心端点</strong><ul>
<li>健康检查：<a href="/healthz"><code>GET /healthz</code></a></li>
<li>系统信息：<code>POST /harness.v1.CatalogService/GetSystemInfo</code></li>
<li>Worker 隧道：<code>/harness.v1.WorkerTunnelService/OpenTunnel</code></li>
<li>存储统计：<code>GET /api/v1/storage/stats</code></li>
<li>项目 GitHub App 隔离策略：<code>GET/POST /api/v1/projects/github-app-policy</code></li>
</ul></div>
<script>
fetch('/healthz').then(r=>r.json()).then(d=>{
  document.getElementById('st').textContent=d.status||'ok';
  document.getElementById('inst').textContent=d.instance_id||'-';
  document.getElementById('ver').textContent=d.api_version||'-';
  document.getElementById('wk').textContent=String(d.online_workers??0);
}).catch(()=>{document.getElementById('st').textContent='offline';});
</script></body></html>`))
	})

	h2s := &http2.Server{}
	wrapped := withCORS(withAuth(diagHTTPMiddleware(mux), cfg, artHandler), cfg)
	return &ControlServer{
		InstanceID: cfg.InstanceID,
		Store:      st,
		Vault:      vault,
		Bus:        eb,
		Hub:        hub,
		Artifacts:  artHandler,
		Updater:    updMgr,
		OAuth:      oauthMgr,
		GitHubApp:  ghAppMgr,
		Handler:    h2c.NewHandler(wrapped, h2s),
	}, nil
}

func withCORS(next http.Handler, cfg ServerConfig) http.Handler {
	publicHost := ""
	if u, err := url.Parse(cfg.PublicURL); err == nil {
		publicHost = u.Hostname()
	}
	allowed := map[string]bool{}
	for _, raw := range strings.Split(cfg.CORSAllowedOrigins, ",") {
		origin := strings.TrimSpace(raw)
		u, err := url.Parse(origin)
		if err == nil && (u.Scheme == "https" || u.Scheme == "http") && u.Hostname() != "" && origin == u.Scheme+"://"+u.Host {
			allowed[origin] = true
		}
	}
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		host := r.Host
		if h, _, err := net.SplitHostPort(host); err == nil {
			host = h
		} else if strings.HasPrefix(host, "[") && strings.HasSuffix(host, "]") {
			host = host[1 : len(host)-1]
		}
		if host == "" || !(strings.EqualFold(host, "localhost") || net.ParseIP(host).IsLoopback() || strings.EqualFold(host, publicHost)) {
			http.Error(w, "untrusted host", http.StatusForbidden)
			return
		}
		w.Header().Add("Vary", "Origin")
		origin := r.Header.Get("Origin")
		if len(r.Header.Values("Origin")) > 1 || (origin != "" && !allowed[origin]) {
			http.Error(w, "untrusted origin", http.StatusForbidden)
			return
		}
		if origin != "" {
			w.Header().Set("Access-Control-Allow-Origin", origin)
			w.Header().Set("Access-Control-Allow-Methods", "GET, POST, PUT, DELETE, OPTIONS")
			w.Header().Set("Access-Control-Allow-Headers", "Content-Type, Connect-Protocol-Version, Connect-Timeout-Ms, Grpc-Timeout, X-Grpc-Web, X-User-Agent, Authorization, X-Harness-Relay-Stream-Id, X-Harness-Relay-Op, X-Harness-Relay-Cols, X-Harness-Relay-Rows")
			w.Header().Set("Access-Control-Expose-Headers", "Grpc-Status, Grpc-Message, Grpc-Status-Details-Bin, X-Harness-Relay-Stream-Id, X-Harness-Relay-Worker-Id")
		}
		if r.Method == http.MethodOptions {
			w.WriteHeader(http.StatusNoContent)
			return
		}
		next.ServeHTTP(w, r)
	})
}

// withAuth enforces optional bearer authentication on client/admin endpoints (G4).
// When cfg.AuthToken is empty (default local loopback mode), requests pass through.
func withAuth(next http.Handler, cfg ServerConfig, art *artifacts.Handler) http.Handler {
	token := strings.TrimSpace(cfg.AuthToken)
	if token == "" {
		return next
	}
	want := []byte(token)
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		p := r.URL.Path
		if r.Method == http.MethodOptions || p == "/" || p == "/healthz" ||
			p == "/harness.v1.WorkerTunnelService/OpenTunnel" ||
			p == relayWorkerStreamPath || p == relayWorkerSendPath {
			next.ServeHTTP(w, r)
			return
		}
		auth := strings.TrimSpace(r.Header.Get("Authorization"))
		const prefix = "Bearer "
		if len(auth) > len(prefix) && strings.EqualFold(auth[:len(prefix)], prefix) {
			got := strings.TrimSpace(auth[len(prefix):])
			if subtle.ConstantTimeCompare([]byte(got), want) == 1 {
				next.ServeHTTP(w, r)
				return
			}
			// Allow scoped per-run artifact tokens on /api/v1/artifacts.
			if (p == "/api/v1/artifacts" || strings.HasPrefix(p, "/api/v1/artifacts/")) && art != nil {
				if _, _, ok := art.VerifyToken(got); ok {
					next.ServeHTTP(w, r)
					return
				}
			}
			// Allow scoped per-run collaboration tickets on /api/v1/collaboration (verified by handler).
			if p == "/api/v1/collaboration" && strings.HasPrefix(got, "team-v1:") {
				next.ServeHTTP(w, r)
				return
			}
		}
		w.Header().Set("WWW-Authenticate", `Bearer realm="HarnessGroup"`)
		writeJSONError(w, http.StatusUnauthorized, "unauthenticated", "missing or invalid bearer token")
	})
}
