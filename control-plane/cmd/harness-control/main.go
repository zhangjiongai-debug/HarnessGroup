package main

import (
	"context"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"log"
	"net/http"
	"os"
	"os/signal"
	"path/filepath"
	"strings"
	"syscall"
	"time"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/diag"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/rpc"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/updater"
)

func resolveDefaultServerURL() (url string, pinned bool) {
	if env := strings.TrimSpace(os.Getenv("HARNESS_SERVER_URL")); env != "" {
		return env, true
	}
	if cfgDir, err := os.UserConfigDir(); err == nil && cfgDir != "" {
		if raw, err := os.ReadFile(filepath.Join(cfgDir, "HarnessGroup", "server.json")); err == nil {
			var cfg struct {
				Address string `json:"address"`
			}
			if json.Unmarshal(raw, &cfg) == nil && strings.TrimSpace(cfg.Address) != "" {
				return strings.TrimSpace(cfg.Address), false
			}
		}
	}
	return "http://127.0.0.1:8090", false
}

func main() {
	defServerURL, envPinned := resolveDefaultServerURL()
	var (
		listenAddr   = flag.String("listen", ":8080", "HTTP/2 (h2c) listen address for ConnectRPC, gRPC, artifacts & Web UI")
		dataDir      = flag.String("data-dir", "./data", "Data directory for embedded SQLite, master key, and artifacts")
		publicURL    = flag.String("public-url", "http://127.0.0.1:8080", "Externally reachable base URL advertised to workers")
		serverURL    = flag.String("server-url", defServerURL, "harness-server base URL for loading model configurations into memory on startup")
		workerBinDir = flag.String("worker-bin-dir", "./bin", "Directory containing prebuilt harnessd worker binaries for SSH deployment")
		instanceID   = flag.String("instance-id", "", "Optional stateless control-plane replica identifier")
	)
	flag.Parse()
	flagPinned := envPinned
	flag.Visit(func(f *flag.Flag) {
		if f.Name == "server-url" {
			flagPinned = true
		}
	})

	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()

	diag.Init(*dataDir)
	dbPath := filepath.Join(*dataDir, "control.db")
	st, err := store.OpenSQLite(dbPath)
	if err != nil {
		log.Fatalf("open sqlite store (%s): %v", dbPath, err)
	}
	defer st.Close()

	var httpServer *http.Server
	var restartExe string

	srv, err := rpc.BuildControlServer(ctx, rpc.ServerConfig{
		DataDir:         *dataDir,
		PublicURL:       *publicURL,
		ServerURL:       *serverURL,
		ServerURLPinned: flagPinned,
		WorkerBinDir:    *workerBinDir,
		InstanceID:      *instanceID,
		RestartFn: func(exePath string) error {
			restartExe = exePath
			if httpServer != nil {
				shutCtx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
				defer cancel()
				_ = httpServer.Shutdown(shutCtx)
			}
			return nil
		},
	}, st)
	if err != nil {
		log.Fatalf("init control plane: %v", err)
	}

	httpServer = &http.Server{
		Addr:              *listenAddr,
		Handler:           srv.Handler,
		ReadHeaderTimeout: 15 * time.Second,
	}

	go func() {
		<-ctx.Done()
		shutCtx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		defer cancel()
		_ = httpServer.Shutdown(shutCtx)
	}()

	host, _ := os.Hostname()
	diag.Log("control_startup", map[string]any{
		"version":              updater.Version,
		"build":                updater.Build,
		"commit":               updater.Commit,
		"instance_id":          srv.InstanceID,
		"hostname":             host,
		"data_dir":             *dataDir,
		"listen":               *listenAddr,
		"fly_app":              os.Getenv("FLY_APP_NAME"),
		"fly_machine_id":       os.Getenv("FLY_MACHINE_ID"),
		"fly_region":           os.Getenv("FLY_REGION"),
		"diagnostics_log_path": diag.Path(),
	})
	fmt.Printf("HarnessGroup Control Plane (%s, %s) listening on %s (data=%s)\n", srv.InstanceID, srv.Updater.CurrentVersion(), *listenAddr, *dataDir)
	if err := httpServer.ListenAndServe(); err != nil && !errors.Is(err, http.ErrServerClosed) {
		log.Fatalf("listen: %v", err)
	}

	if restartExe != "" {
		_ = st.Close()
		if os.Getenv("HARNESS_MANAGED_RESTART") == "1" {
			log.Printf("Control plane binary updated (%s); exiting for process manager restart.", restartExe)
			return
		}
		log.Printf("Re-executing updated control plane binary: %s", restartExe)
		if err := execSelf(restartExe); err != nil {
			log.Fatalf("re-exec control plane: %v", err)
		}
	}
}
