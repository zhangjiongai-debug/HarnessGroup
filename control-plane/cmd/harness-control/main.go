package main

import (
	"context"
	"errors"
	"flag"
	"fmt"
	"log"
	"net/http"
	"os"
	"os/signal"
	"path/filepath"
	"syscall"
	"time"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/rpc"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
)

func main() {
	var (
		listenAddr   = flag.String("listen", ":8080", "HTTP/2 (h2c) listen address for ConnectRPC, gRPC, artifacts & Web UI")
		dataDir      = flag.String("data-dir", "./data", "Data directory for embedded SQLite, master key, and artifacts")
		publicURL    = flag.String("public-url", "http://127.0.0.1:8080", "Externally reachable base URL advertised to workers")
		workerBinDir = flag.String("worker-bin-dir", "./bin", "Directory containing prebuilt harnessd worker binaries for SSH deployment")
		instanceID   = flag.String("instance-id", "", "Optional stateless control-plane replica identifier")
	)
	flag.Parse()

	ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
	defer stop()

	dbPath := filepath.Join(*dataDir, "control.db")
	st, err := store.OpenSQLite(dbPath)
	if err != nil {
		log.Fatalf("open sqlite store (%s): %v", dbPath, err)
	}
	defer st.Close()

	srv, err := rpc.BuildControlServer(ctx, rpc.ServerConfig{
		DataDir:      *dataDir,
		PublicURL:    *publicURL,
		WorkerBinDir: *workerBinDir,
		InstanceID:   *instanceID,
	}, st)
	if err != nil {
		log.Fatalf("init control plane: %v", err)
	}

	httpServer := &http.Server{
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

	fmt.Printf("HarnessGroup Control Plane (%s) listening on %s (data=%s)\n", srv.InstanceID, *listenAddr, *dataDir)
	if err := httpServer.ListenAndServe(); err != nil && !errors.Is(err, http.ErrServerClosed) {
		log.Fatalf("listen: %v", err)
	}
}
