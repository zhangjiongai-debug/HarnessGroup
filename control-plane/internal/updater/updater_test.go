package updater

import (
	"archive/tar"
	"bytes"
	"compress/gzip"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"sync/atomic"
	"testing"
	"time"

	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func makeTarGz(t *testing.T, name string, payload []byte) ([]byte, string) {
	t.Helper()
	var buf bytes.Buffer
	gz := gzip.NewWriter(&buf)
	tw := tar.NewWriter(gz)
	hdr := &tar.Header{
		Name: name,
		Mode: 0o755,
		Size: int64(len(payload)),
	}
	if err := tw.WriteHeader(hdr); err != nil {
		t.Fatalf("write tar header: %v", err)
	}
	if _, err := tw.Write(payload); err != nil {
		t.Fatalf("write tar body: %v", err)
	}
	if err := tw.Close(); err != nil {
		t.Fatalf("close tar: %v", err)
	}
	if err := gz.Close(); err != nil {
		t.Fatalf("close gz: %v", err)
	}
	sum := sha256.Sum256(buf.Bytes())
	return buf.Bytes(), hex.EncodeToString(sum[:])
}

func TestVersionComparison(t *testing.T) {
	if !IsNewerVersion("0.1.9", "0.1.8") {
		t.Fatal("expected 0.1.9 > 0.1.8")
	}
	if !IsNewerVersion("0.1.10", "0.1.9") {
		t.Fatal("expected 0.1.10 > 0.1.9")
	}
	if !IsNewerVersion("0.1.0", "0.1.0-dev") {
		t.Fatal("expected release 0.1.0 > 0.1.0-dev")
	}
	if IsNewerVersion("0.1.8", "0.1.8") {
		t.Fatal("expected equal versions not newer")
	}
	if NormalizePlatform("macos", "aarch64") != "darwin-arm64" {
		t.Fatalf("unexpected platform: %s", NormalizePlatform("macos", "aarch64"))
	}
}

func TestControlUpdateSuccessAndPostRestartState(t *testing.T) {
	newBin := []byte("#!/bin/sh\necho new-control-0.1.9\n")
	archiveBytes, archiveSHA := makeTarGz(t, "harness-control", newBin)

	var srvURL string
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/repos/test/repo/releases":
			_ = json.NewEncoder(w).Encode([]ghRelease{
				{
					TagName: "macos-v0.1.99",
					Assets: []ghReleaseAsset{
						{Name: "HarnessGroup-macos.zip", BrowserDownloadURL: srvURL + "/ignored"},
					},
				},
				{
					TagName: "control-v0.1.9",
					Assets: []ghReleaseAsset{
						{Name: "HarnessGroup-control-manifest.json", BrowserDownloadURL: srvURL + "/manifest.json"},
						{Name: "HarnessGroup-control-darwin-arm64.tar.gz", Size: int64(len(archiveBytes)), BrowserDownloadURL: srvURL + "/control.tar.gz"},
					},
				},
			})
		case "/manifest.json":
			_ = json.NewEncoder(w).Encode(ReleaseManifest{
				Component: "control",
				Version:   "0.1.9",
				Build:     9,
				Commit:    "abc1234",
				Assets: map[string]PlatformAsset{
					"darwin-arm64": {
						AssetName: "HarnessGroup-control-darwin-arm64.tar.gz",
						SHA256:    archiveSHA,
						Size:      int64(len(archiveBytes)),
					},
				},
			})
		case "/control.tar.gz":
			w.Header().Set("Content-Type", "application/gzip")
			_, _ = w.Write(archiveBytes)
		default:
			http.NotFound(w, r)
		}
	}))
	defer srv.Close()
	srvURL = srv.URL

	tmpDir := t.TempDir()
	exePath := filepath.Join(tmpDir, "harness-control")
	if err := os.WriteFile(exePath, []byte("old-binary"), 0o755); err != nil {
		t.Fatalf("write old binary: %v", err)
	}

	var restarted atomic.Bool
	mgr := NewManager(Config{
		DataDir:        tmpDir,
		Repo:           "test/repo",
		APIBase:        srv.URL,
		CurrentVersion: "0.1.8",
		Commit:         "old000",
		Platform:       "darwin-arm64",
		ExecutablePath: exePath,
		HTTPClient:     srv.Client(),
		RestartDelay:   10 * time.Millisecond,
		RestartFn: func(p string) error {
			restarted.Store(true)
			return nil
		},
	})

	st, err := mgr.CheckControlUpdate(context.Background(), true)
	if err != nil {
		t.Fatalf("CheckControlUpdate: %v", err)
	}
	if st.Phase != v1.UpdatePhase_UPDATE_PHASE_AVAILABLE || st.LatestVersion != "0.1.9" {
		t.Fatalf("unexpected check status: %+v", st)
	}

	trig, err := mgr.TriggerControlUpdate(context.Background(), "")
	if err != nil {
		t.Fatalf("TriggerControlUpdate: %v", err)
	}
	if trig.Phase != v1.UpdatePhase_UPDATE_PHASE_DOWNLOADING {
		t.Fatalf("expected DOWNLOADING, got %v", trig.Phase)
	}

	deadline := time.Now().Add(3 * time.Second)
	for time.Now().Before(deadline) {
		if restarted.Load() {
			break
		}
		time.Sleep(20 * time.Millisecond)
	}
	if !restarted.Load() {
		t.Fatalf("expected restartFn to be called, status=%+v", mgr.StatusSnapshot())
	}

	gotBytes, err := os.ReadFile(exePath)
	if err != nil {
		t.Fatalf("read replaced exe: %v", err)
	}
	if !bytes.Equal(gotBytes, newBin) {
		t.Fatalf("binary was not atomically replaced")
	}

	// Simulate newly restarted process loading control-update-state.json.
	newMgr := NewManager(Config{
		DataDir:        tmpDir,
		Repo:           "test/repo",
		APIBase:        srv.URL,
		CurrentVersion: "0.1.9",
		Commit:         "abc1234",
		Platform:       "darwin-arm64",
		ExecutablePath: exePath,
	})
	post := newMgr.StatusSnapshot()
	if post.Phase != v1.UpdatePhase_UPDATE_PHASE_COMPLETED {
		t.Fatalf("expected post-restart COMPLETED, got %+v", post)
	}
}

func TestControlUpdateSHA256Mismatch(t *testing.T) {
	archiveBytes, _ := makeTarGz(t, "harness-control", []byte("tampered"))

	var srvURL string
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/repos/test/repo/releases":
			_ = json.NewEncoder(w).Encode([]ghRelease{
				{
					TagName: "control-v0.1.9",
					Assets: []ghReleaseAsset{
						{Name: "HarnessGroup-control-manifest.json", BrowserDownloadURL: srvURL + "/manifest.json"},
						{Name: "HarnessGroup-control-linux-amd64.tar.gz", Size: int64(len(archiveBytes)), BrowserDownloadURL: srvURL + "/control.tar.gz"},
					},
				},
			})
		case "/manifest.json":
			_ = json.NewEncoder(w).Encode(ReleaseManifest{
				Component: "control",
				Version:   "0.1.9",
				Assets: map[string]PlatformAsset{
					"linux-amd64": {
						AssetName: "HarnessGroup-control-linux-amd64.tar.gz",
						SHA256:    "0000000000000000000000000000000000000000000000000000000000000000",
						Size:      int64(len(archiveBytes)),
					},
				},
			})
		case "/control.tar.gz":
			_, _ = w.Write(archiveBytes)
		}
	}))
	defer srv.Close()
	srvURL = srv.URL

	tmpDir := t.TempDir()
	exePath := filepath.Join(tmpDir, "harness-control")
	_ = os.WriteFile(exePath, []byte("original-safe-binary"), 0o755)

	mgr := NewManager(Config{
		DataDir:        tmpDir,
		Repo:           "test/repo",
		APIBase:        srv.URL,
		CurrentVersion: "0.1.8",
		Platform:       "linux-amd64",
		ExecutablePath: exePath,
		HTTPClient:     srv.Client(),
		RestartDelay:   10 * time.Millisecond,
	})

	_, err := mgr.TriggerControlUpdate(context.Background(), "")
	if err != nil {
		t.Fatalf("TriggerControlUpdate: %v", err)
	}

	deadline := time.Now().Add(3 * time.Second)
	for time.Now().Before(deadline) {
		if mgr.StatusSnapshot().Phase == v1.UpdatePhase_UPDATE_PHASE_FAILED {
			break
		}
		time.Sleep(20 * time.Millisecond)
	}
	st := mgr.StatusSnapshot()
	if st.Phase != v1.UpdatePhase_UPDATE_PHASE_FAILED {
		t.Fatalf("expected FAILED on sha256 mismatch, got %+v", st)
	}
	got, _ := os.ReadFile(exePath)
	if string(got) != "original-safe-binary" {
		t.Fatal("original binary should remain untouched on sha256 mismatch")
	}
}
