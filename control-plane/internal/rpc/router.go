package rpc

import (
	"connectrpc.com/connect"
	"context"
	"encoding/json"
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
	DataDir         string
	PublicURL       string
	ServerURL       string
	ServerURLPinned bool
	WorkerBinDir    string
	InstanceID      string
	RestartFn       func(exePath string) error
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
	ModelSync  *ServerModelSync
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

	artHandler, err := artifacts.NewHandler(cfg.DataDir, st, eb)
	if err != nil {
		return nil, err
	}
	artHandler.StartJanitor(ctx)

	mux := http.NewServeMux()

	var modelSync *ServerModelSync
	if strings.TrimSpace(cfg.ServerURL) != "" {
		modelSync = NewServerModelSync(st, vault, cfg.ServerURL, cfg.ServerURLPinned)
		modelSync.Bootstrap(ctx)
	} else if saved, err := st.GetMeta(ctx, serverURLMetaKey); err == nil && strings.TrimSpace(saved) != "" {
		modelSync = NewServerModelSync(st, vault, saved, false)
		modelSync.Bootstrap(ctx)
	} else {
		modelSync = NewServerModelSync(st, vault, "", false)
	}

	oauthMgr := NewChatGPTOAuthManager(st, vault)
	oauthMgr.modelSync = modelSync
	ghAppMgr := NewGitHubAppManager(st, vault)

	catalog := NewCatalogService(st, vault, hub, oauthMgr, ghAppMgr)
	catalog.modelSync = modelSync
	mux.HandleFunc("POST /api/v1/client-position", catalog.clientPosition)
	mux.HandleFunc("POST /api/v1/client-session-preferences", catalog.clientSessionPreferences)
	mux.HandleFunc(balancePath, catalog.providerBalance)
	mux.HandleFunc(billingPath, catalog.billingSettings)
	mux.HandleFunc(voicePath, catalog.transcribe)
	mux.HandleFunc("POST "+modelsReloadPath, catalog.reloadModels)
	mux.HandleFunc("POST "+modelsLegacyPreviewPath, catalog.legacyModelsPreview)
	mux.HandleFunc("POST "+modelsLegacyExportPath, catalog.legacyModelsExport)
	mux.HandleFunc(storageStatsPath, catalog.storageStats)
	mux.HandleFunc("POST "+storageCleanupPath, catalog.storageCleanup)
	catPath, catH := harnessv1connect.NewCatalogServiceHandler(catalog, connect.WithInterceptors(DiagInterceptor()))
	mux.Handle(catPath, catH)

	updMgr := updater.NewManager(updater.Config{
		DataDir:   cfg.DataDir,
		RestartFn: cfg.RestartFn,
	})
	clusPath, clusH := harnessv1connect.NewClusterAdminServiceHandler(NewClusterAdminService(st, vault, hub, cfg.WorkerBinDir, cfg.PublicURL, updMgr), connect.WithInterceptors(DiagInterceptor()))
	mux.Handle(clusPath, clusH)

	execSvc := NewExecutionService(st, vault, eb, hub, cfg.PublicURL, oauthMgr, ghAppMgr)
	execSvc.modelSync = modelSync
	mux.HandleFunc("/api/v1/collaboration", execSvc.collaboration)
	mux.HandleFunc(acpPath, execSvc.acpHandler)
	go execSvc.runTeam(ctx)
	go execSvc.runSchedules(ctx)
	execPath, execH := harnessv1connect.NewExecutionServiceHandler(execSvc, connect.WithInterceptors(DiagInterceptor()))
	mux.Handle(execPath, execH)

	tunnel := NewWorkerTunnelService(st, eb, hub)
	tunnel.oauth = oauthMgr
	tunnel.onRunComplete = func(runID, sessionID string) {
		plan, ok := execSvc.takeAutoTitle(runID)
		if !ok {
			return
		}
		go func() {
			if plan.autoTitle {
				_, _ = catalog.generateSessionTitleInternal(context.Background(), sessionID, runID, plan.auxiliaryID, plan.mainID, plan.peerAddr)
			}
			if !plan.chatOnly && plan.auxiliaryID != "" && plan.projectID != "" {
				_, _ = catalog.consolidateMemoriesInternal(context.Background(), plan.projectID, plan.auxiliaryID, false, time.Now())
			}
		}()
	}
	tunPath, tunH := harnessv1connect.NewWorkerTunnelServiceHandler(
		tunnel,
		connect.WithInterceptors(DiagInterceptor()),
		connect.WithReadMaxBytes(64*1024*1024),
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
		_, _ = w.Write([]byte(`<!doctype html><html><head><meta charset="utf-8"><title>HarnessGroup Control Plane</title>
<style>body{font-family:-apple-system,system-ui,sans-serif;max-width:720px;margin:48px auto;padding:0 24px;color:#1d1d1f;line-height:1.6}
code{background:#f5f5f7;padding:2px 6px;border-radius:4px}</style></head>
<body><h1>HarnessGroup Control Plane</h1>
<p>无状态控制层运行中（支持 ConnectRPC / gRPC / HTTP JSON 单端口多协议）。</p>
<ul><li>健康检查：<a href="/healthz"><code>/healthz</code></a></li>
<li>系统信息：<code>POST /harness.v1.CatalogService/GetSystemInfo</code></li>
<li>Worker 隧道：<code>/harness.v1.WorkerTunnelService/OpenTunnel</code></li></ul></body></html>`))
	})

	h2s := &http2.Server{}
	wrapped := withCORS(diagHTTPMiddleware(mux))
	return &ControlServer{
		InstanceID: cfg.InstanceID,
		Store:      st,
		Vault:      vault,
		Bus:        eb,
		Hub:        hub,
		Artifacts:  artHandler,
		Updater:    updMgr,
		OAuth:      oauthMgr,
		ModelSync:  modelSync,
		GitHubApp:  ghAppMgr,
		Handler:    h2c.NewHandler(wrapped, h2s),
	}, nil
}

func withCORS(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		origin := r.Header.Get("Origin")
		if origin != "" {
			if r.URL.Path == harnessv1connect.CatalogServiceListProviderModelsProcedure || r.URL.Path == balancePath || r.URL.Path == billingPath || r.URL.Path == voicePath || r.URL.Path == modelsReloadPath || r.URL.Path == modelsLegacyPreviewPath || r.URL.Path == modelsLegacyExportPath || r.URL.Path == storageStatsPath || r.URL.Path == storageCleanupPath {
				u, err := url.Parse(origin)
				if err != nil || !strings.EqualFold(u.Host, r.Host) {
					http.Error(w, "cross-origin provider lookup denied", http.StatusForbidden)
					return
				}
			}
			w.Header().Set("Access-Control-Allow-Origin", origin)
			w.Header().Set("Access-Control-Allow-Methods", "GET, POST, PUT, DELETE, OPTIONS")
			w.Header().Set("Access-Control-Allow-Headers", "Content-Type, Connect-Protocol-Version, Connect-Timeout-Ms, Grpc-Timeout, X-Grpc-Web, X-User-Agent, Authorization")
			w.Header().Set("Access-Control-Expose-Headers", "Grpc-Status, Grpc-Message, Grpc-Status-Details-Bin")
		}
		if r.Method == http.MethodOptions {
			w.WriteHeader(http.StatusNoContent)
			return
		}
		next.ServeHTTP(w, r)
	})
}
