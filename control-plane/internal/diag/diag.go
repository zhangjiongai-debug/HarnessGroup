package diag

// Behavior-neutral diagnostic logging for the Control Plane.
//
// Appends JSON lines to <data-dir>/diagnostics/control-diagnostics.jsonl. On Fly.io the
// data dir is /data, which is the mounted persistent volume, so the file survives
// restarts and redeploys. Override with HARNESS_CONTROL_DIAGNOSTICS_PATH; disable with
// HARNESS_CONTROL_DIAGNOSTICS=0. All failures are ignored so logging never affects
// requests. Tokens and other secrets are never written.

import (
	"encoding/json"
	"os"
	"path/filepath"
	"sync"
	"testing"
	"time"
)

var (
	mu   sync.Mutex
	path string
)

// Init selects the log file. Call once at startup with the control plane data dir.
func Init(dataDir string) {
	mu.Lock()
	defer mu.Unlock()
	if os.Getenv("HARNESS_CONTROL_DIAGNOSTICS") == "0" {
		path = ""
		return
	}
	if p := os.Getenv("HARNESS_CONTROL_DIAGNOSTICS_PATH"); p != "" {
		path = p
		return
	}
	if testing.Testing() {
		// Keep go test runs out of the real data directory.
		path = ""
		return
	}
	path = filepath.Join(dataDir, "diagnostics", "control-diagnostics.jsonl")
}

// Path returns the configured log path (empty when disabled).
func Path() string {
	mu.Lock()
	defer mu.Unlock()
	return path
}

// Log appends one event. Never panics.
func Log(event string, fields map[string]any) {
	defer func() { _ = recover() }()
	mu.Lock()
	defer mu.Unlock()
	if path == "" {
		return
	}
	now := time.Now()
	rec := map[string]any{
		"ts":         now.In(time.FixedZone("CST", 8*3600)).Format("2006-01-02T15:04:05.000-07:00"),
		"ts_unix_ms": now.UnixMilli(),
		"component":  "control-plane",
		"pid":        os.Getpid(),
		"event":      event,
	}
	for k, v := range fields {
		rec[k] = v
	}
	b, err := json.Marshal(rec)
	if err != nil {
		return
	}
	_ = os.MkdirAll(filepath.Dir(path), 0o755)
	f, err := os.OpenFile(path, os.O_CREATE|os.O_WRONLY|os.O_APPEND, 0o600)
	if err != nil {
		return
	}
	defer f.Close()
	_, _ = f.Write(append(b, '\n'))
}

// RemainingMs converts an expiry (Unix ms) into milliseconds remaining; nil when unknown.
func RemainingMs(expiresAtMs int64) any {
	if expiresAtMs <= 0 {
		return nil
	}
	return expiresAtMs - time.Now().UnixMilli()
}
