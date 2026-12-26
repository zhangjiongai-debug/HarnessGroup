package rpc

import (
	"bytes"
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"testing"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
)

func TestStorageMaintenanceEndpoints(t *testing.T) {
	ctx := context.Background()
	dir := t.TempDir()
	st, err := store.OpenSQLite(filepath.Join(dir, "control.db"))
	if err != nil {
		t.Fatalf("open sqlite: %v", err)
	}
	defer st.Close()

	srv, err := BuildControlServer(ctx, ServerConfig{DataDir: dir}, st)
	if err != nil {
		t.Fatalf("build server: %v", err)
	}
	ts := httptest.NewServer(srv.Handler)
	defer ts.Close()

	// POST /api/v1/storage/stats
	resp, err := http.Post(ts.URL+storageStatsPath, "application/json", bytes.NewReader([]byte(`{}`)))
	if err != nil {
		t.Fatalf("post stats: %v", err)
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		t.Fatalf("expected 200 for stats, got %d", resp.StatusCode)
	}
	var stats store.StorageStats
	if err := json.NewDecoder(resp.Body).Decode(&stats); err != nil {
		t.Fatalf("decode stats: %v", err)
	}
	if stats.TotalDBBytes <= 0 {
		t.Fatalf("expected positive db size, got %d", stats.TotalDBBytes)
	}

	// POST /api/v1/storage/cleanup with empty {} applies safe defaults
	resp2, err := http.Post(ts.URL+storageCleanupPath, "application/json", bytes.NewReader([]byte(`{}`)))
	if err != nil {
		t.Fatalf("post cleanup: %v", err)
	}
	defer resp2.Body.Close()
	if resp2.StatusCode != http.StatusOK {
		t.Fatalf("expected 200 for cleanup, got %d", resp2.StatusCode)
	}
	var result store.StorageCleanupResult
	if err := json.NewDecoder(resp2.Body).Decode(&result); err != nil {
		t.Fatalf("decode cleanup: %v", err)
	}
	if result.After.TotalDBBytes <= 0 {
		t.Fatalf("expected positive after db size, got %d", result.After.TotalDBBytes)
	}
}
