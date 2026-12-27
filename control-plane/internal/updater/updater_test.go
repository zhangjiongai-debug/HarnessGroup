package updater

import (
	"archive/tar"
	"bytes"
	"compress/gzip"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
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

func releaseWithManifest(tag, component string, base string) ghRelease {
	return ghRelease{
		TagName: tag,
		Assets: []ghReleaseAsset{
			{Name: "HarnessGroup-" + component + "-manifest.json", BrowserDownloadURL: base + "/" + tag + "/manifest.json"},
		},
	}
}

func newReleaseListServer(t *testing.T, releases func(base string) []ghRelease, gotQuery *string) *httptest.Server {
	t.Helper()
	var base string
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/repos/test/repo/releases" {
			if gotQuery != nil {
				*gotQuery = r.URL.RawQuery
			}
			_ = json.NewEncoder(w).Encode(releases(base))
			return
		}
		// /<tag>/manifest.json
		parts := strings.Split(strings.Trim(r.URL.Path, "/"), "/")
		if len(parts) == 2 && parts[1] == "manifest.json" {
			_ = json.NewEncoder(w).Encode(ReleaseManifest{Version: NormalizeVersion(parts[0]), Commit: "c-" + parts[0]})
			return
		}
		http.NotFound(w, r)
	}))
	base = srv.URL
	t.Cleanup(srv.Close)
	return srv
}

func TestFetchLatestReleaseIgnoresGitHubListOrder(t *testing.T) {
	for _, component := range []string{"control", "worker"} {
		component := component
		t.Run(component, func(t *testing.T) {
			var query string
			srv := newReleaseListServer(t, func(base string) []ghRelease {
				mk := func(tag, comp string) ghRelease { return releaseWithManifest(tag, comp, base) }
				draft := mk(component+"-v0.1.50", component)
				draft.Draft = true
				pre := mk(component+"-v0.1.60", component)
				pre.Prerelease = true
				noManifest := ghRelease{TagName: component + "-v0.1.70"}
				other := "control"
				if component == "control" {
					other = "worker"
				}
				// Deliberately out of order: older 0.1.9 listed before 0.1.16.
				return []ghRelease{
					mk(component+"-v0.1.9", component),
					mk("macos-v0.1.99", "macos"),
					mk(component+"-v0.1.10", component),
					draft,
					mk(component+"-v0.1.16", component),
					pre,
					noManifest,
					mk(other+"-v0.2.0", other),
					mk("macos-v0.3.0", "macos"),
				}
			}, &query)

			mgr := NewManager(Config{Repo: "test/repo", APIBase: srv.URL, HTTPClient: srv.Client()})
			rel, err := mgr.FetchRelease(context.Background(), component, "")
			if err != nil {
				t.Fatalf("FetchRelease: %v", err)
			}
			if rel == nil {
				t.Fatal("expected a release, got nil")
			}
			if rel.TagName != component+"-v0.1.16" || rel.Version != "0.1.16" {
				t.Fatalf("expected %s-v0.1.16, got tag=%s version=%s", component, rel.TagName, rel.Version)
			}
			if !strings.Contains(query, "per_page=100") {
				t.Fatalf("expected per_page=100, got query %q", query)
			}
		})
	}
}

func TestFetchLatestReleaseTieBreaksByPublishedAt(t *testing.T) {
	srv := newReleaseListServer(t, func(base string) []ghRelease {
		a := releaseWithManifest("control-v0.1.16", "control", base)
		a.PublishedAt = "2026-12-19T01:00:00Z"
		b := releaseWithManifest("control-v0.1.16", "control", base)
		b.PublishedAt = "2026-12-19T05:00:00Z"
		b.Assets[0].BrowserDownloadURL = base + "/control-v0.1.16-newer/manifest.json"
		return []ghRelease{b, a}
	}, nil)
	mgr := NewManager(Config{Repo: "test/repo", APIBase: srv.URL, HTTPClient: srv.Client()})
	rel, err := mgr.FetchRelease(context.Background(), "control", "")
	if err != nil || rel == nil {
		t.Fatalf("FetchRelease: rel=%+v err=%v", rel, err)
	}
	if rel.Commit != "c-control-v0.1.16-newer" {
		t.Fatalf("expected tie to pick newer PublishedAt, got commit %s", rel.Commit)
	}
}

func TestFetchReleaseExplicitTargetVersion(t *testing.T) {
	srv := newReleaseListServer(t, func(base string) []ghRelease {
		mk := func(tag string) ghRelease { return releaseWithManifest(tag, "control", base) }
		return []ghRelease{mk("control-v0.1.9"), mk("macos-v0.1.10"), mk("control-v0.1.16"), mk("control-v0.1.10")}
	}, nil)
	mgr := NewManager(Config{Repo: "test/repo", APIBase: srv.URL, HTTPClient: srv.Client()})

	rel, err := mgr.FetchRelease(context.Background(), "control", "0.1.10")
	if err != nil || rel == nil {
		t.Fatalf("FetchRelease: rel=%+v err=%v", rel, err)
	}
	if rel.TagName != "control-v0.1.10" {
		t.Fatalf("expected control-v0.1.10, got %s", rel.TagName)
	}

	rel, err = mgr.FetchRelease(context.Background(), "control", "control-v0.1.9")
	if err != nil || rel == nil || rel.TagName != "control-v0.1.9" {
		t.Fatalf("expected control-v0.1.9, got %+v err=%v", rel, err)
	}

	rel, err = mgr.FetchRelease(context.Background(), "control", "0.1.99")
	if err != nil {
		t.Fatalf("FetchRelease: %v", err)
	}
	if rel != nil {
		t.Fatalf("expected nil for missing target, got %+v", rel)
	}
}

func TestCheckWorkerLatestPicksHighestVersion(t *testing.T) {
	srv := newReleaseListServer(t, func(base string) []ghRelease {
		mk := func(tag, comp string) ghRelease { return releaseWithManifest(tag, comp, base) }
		return []ghRelease{mk("worker-v0.1.9", "worker"), mk("macos-v0.1.16", "macos"), mk("worker-v0.1.16", "worker")}
	}, nil)
	mgr := NewManager(Config{Repo: "test/repo", APIBase: srv.URL, HTTPClient: srv.Client()})
	v, c, err := mgr.CheckWorkerLatest(context.Background(), true)
	if err != nil {
		t.Fatalf("CheckWorkerLatest: %v", err)
	}
	if v != "0.1.16" || c != "c-worker-v0.1.16" {
		t.Fatalf("expected worker 0.1.16, got version=%s commit=%s", v, c)
	}
}

func TestCompareVersionsEdgeCases(t *testing.T) {
	cases := []struct {
		a, b string
		want int
	}{
		{"0.1.9", "0.1.10", -1},
		{"0.1.16", "0.1.9", 1},
		{"control-v0.1.16", "0.1.9", 1},
		{"worker-v0.1.9", "macos-v0.1.10", -1},
		{"v0.2.0", "0.10.0", -1},
		{"0.1", "0.1.0", 0},
		{"0.1.0", "0.1", 0},
		{"1.0.0", "1", 0},
		{"0.1.01", "0.1.1", 0},
		{"0.1.9+abc123", "0.1.9", 0},
		{"0.1.9+abc", "0.1.10", -1},
		{"0.1.9-rc.1", "0.1.9", -1},
		{"0.1.9", "0.1.9-rc.1", 1},
		{"0.1.9-rc.1", "0.1.9-rc.2", -1},
		{"0.1.9-rc.2", "0.1.9-rc.10", -1},
		{"0.1.9-alpha", "0.1.9-beta", -1},
		{"0.1.9-rc.1", "0.1.9-rc.1.1", -1},
		{"0.1.0-dev", "0.1.0", -1},
		{"0.1.10-dev", "0.1.9", 1},
		{"dev", "0.1.0", -1},
		{"", "0.0.1", -1},
		{"dev", "", 0},
		{"0.1.0", "dev", 1},
		{"0.1.x", "0.1.0", -1},
	}
	for _, c := range cases {
		got := CompareVersions(c.a, c.b)
		if (got < 0) != (c.want < 0) || (got > 0) != (c.want > 0) {
			t.Errorf("CompareVersions(%q, %q) = %d, want sign %d", c.a, c.b, got, c.want)
		}
		rev := CompareVersions(c.b, c.a)
		if (rev < 0) != (got > 0) || (rev > 0) != (got < 0) {
			t.Errorf("CompareVersions not antisymmetric for %q, %q: %d vs %d", c.a, c.b, got, rev)
		}
	}
	for _, bad := range []string{"", "dev", "0.1.x", "0..1", "abc"} {
		if IsValidVersion(bad) {
			t.Errorf("IsValidVersion(%q) = true, want false", bad)
		}
		if IsNewerVersion(bad, "") || IsNewerVersion(bad, "dev") {
			t.Errorf("invalid candidate %q must never be newer", bad)
		}
	}
	if !IsNewerVersion("0.1.1", "dev") {
		t.Error("a dev build should see a released version as newer")
	}
}

func TestNextPageURL(t *testing.T) {
	link := `<https://api.github.com/repositories/1/releases?per_page=100&page=2>; rel="next", <https://api.github.com/repositories/1/releases?per_page=100&page=5>; rel="last"`
	if got := nextPageURL(link); got != "https://api.github.com/repositories/1/releases?per_page=100&page=2" {
		t.Fatalf("next = %q", got)
	}
	last := `<https://api.github.com/repositories/1/releases?per_page=100&page=1>; rel="prev", <https://api.github.com/repositories/1/releases?per_page=100&page=1>; rel="first"`
	if got := nextPageURL(last); got != "" {
		t.Fatalf("expected no next, got %q", got)
	}
	if got := nextPageURL(""); got != "" {
		t.Fatalf("expected empty, got %q", got)
	}
}

func TestFetchLatestReleaseFollowsPagination(t *testing.T) {
	for _, component := range []string{"control", "worker"} {
		component := component
		t.Run(component, func(t *testing.T) {
			var base string
			var pages []string
			srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				if r.URL.Path == "/repos/test/repo/releases" {
					page := r.URL.Query().Get("page")
					pages = append(pages, page)
					mk := func(tag, comp string) ghRelease { return releaseWithManifest(tag, comp, base) }
					var list []ghRelease
					switch page {
					case "", "1":
						// Page 1 only has the old 0.1.9 of this track plus other tracks.
						list = []ghRelease{mk(component+"-v0.1.9", component), mk("macos-v0.1.9", "macos")}
						w.Header().Set("Link", fmt.Sprintf(`<%s/repos/test/repo/releases?per_page=100&page=2>; rel="next", <%s/repos/test/repo/releases?per_page=100&page=3>; rel="last"`, base, base))
					case "2":
						list = []ghRelease{mk("macos-v0.1.30", "macos"), mk(component+"-v0.1.16", component)}
						w.Header().Set("Link", fmt.Sprintf(`<%s/repos/test/repo/releases?per_page=100&page=3>; rel="next"`, base))
					case "3":
						// Newest of the track is on the last page; invalid/prerelease tags ignored.
						list = []ghRelease{mk(component+"-v0.1.17", component), mk(component+"-vdev", component), mk(component+"-v0.1.99-rc.1", component)}
					}
					_ = json.NewEncoder(w).Encode(list)
					return
				}
				parts := strings.Split(strings.Trim(r.URL.Path, "/"), "/")
				if len(parts) == 2 && parts[1] == "manifest.json" {
					_ = json.NewEncoder(w).Encode(ReleaseManifest{Version: NormalizeVersion(parts[0]), Commit: "c-" + parts[0]})
					return
				}
				http.NotFound(w, r)
			}))
			base = srv.URL
			defer srv.Close()
			mgr := NewManager(Config{Repo: "test/repo", APIBase: srv.URL, HTTPClient: srv.Client()})
			rel, err := mgr.FetchRelease(context.Background(), component, "")
			if err != nil || rel == nil {
				t.Fatalf("FetchRelease: rel=%+v err=%v", rel, err)
			}
			if rel.TagName != component+"-v0.1.17" || rel.Version != "0.1.17" {
				t.Fatalf("expected %s-v0.1.17 across pages, got tag=%s version=%s", component, rel.TagName, rel.Version)
			}
			if len(pages) != 3 {
				t.Fatalf("expected 3 pages fetched, got %v", pages)
			}
		})
	}
}

func TestFetchReleaseMislabeledManifestFallsBackToTag(t *testing.T) {
	var base string
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/repos/test/repo/releases" {
			_ = json.NewEncoder(w).Encode([]ghRelease{releaseWithManifest("control-v0.1.17", "control", base)})
			return
		}
		_ = json.NewEncoder(w).Encode(ReleaseManifest{Version: "0.1.9", Commit: "x"})
	}))
	base = srv.URL
	defer srv.Close()
	mgr := NewManager(Config{Repo: "test/repo", APIBase: srv.URL, HTTPClient: srv.Client()})
	rel, err := mgr.FetchRelease(context.Background(), "control", "")
	if err != nil || rel == nil {
		t.Fatalf("FetchRelease: rel=%+v err=%v", rel, err)
	}
	if rel.Version != "0.1.17" {
		t.Fatalf("expected tag version 0.1.17, got %s", rel.Version)
	}
}

func TestFetchReleaseFromStaticChannelAvoidsGitHubAPI(t *testing.T) {
	newBin := []byte("#!/bin/sh\necho control-0.1.44\n")
	archiveBytes, archiveSHA := makeTarGz(t, "harness-control", newBin)

	var apiHits atomic.Int32
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if strings.HasPrefix(r.URL.Path, "/repos/") {
			apiHits.Add(1)
			http.Error(w, "API rate limit exceeded", http.StatusForbidden)
			return
		}
		switch r.URL.Path {
		case "/test/repo/releases/download/latest-channels/HarnessGroup-control-latest.json":
			_ = json.NewEncoder(w).Encode(ReleaseManifest{
				Component:   "control",
				TagName:     "control-v0.1.44",
				Version:     "0.1.44",
				Commit:      "c0144",
				PublishedAt: "2026-12-21T07:00:00Z",
				Assets: map[string]PlatformAsset{
					"darwin-arm64": {
						AssetName: "HarnessGroup-control-darwin-arm64.tar.gz",
						SHA256:    archiveSHA,
						Size:      int64(len(archiveBytes)),
					},
				},
			})
		case "/test/repo/releases/download/control-v0.1.44/HarnessGroup-control-manifest.json":
			_ = json.NewEncoder(w).Encode(ReleaseManifest{
				Component: "control",
				TagName:   "control-v0.1.44",
				Version:   "0.1.44",
				Commit:    "c0144",
				Assets: map[string]PlatformAsset{
					"darwin-arm64": {
						AssetName: "HarnessGroup-control-darwin-arm64.tar.gz",
						SHA256:    archiveSHA,
						Size:      int64(len(archiveBytes)),
					},
				},
			})
		case "/test/repo/releases/download/control-v0.1.44/HarnessGroup-control-darwin-arm64.tar.gz":
			_, _ = w.Write(archiveBytes)
		default:
			http.NotFound(w, r)
		}
	}))
	defer srv.Close()

	tmpDir := t.TempDir()
	exePath := filepath.Join(tmpDir, "harness-control")
	if err := os.WriteFile(exePath, []byte("old-control"), 0o755); err != nil {
		t.Fatalf("write old binary: %v", err)
	}

	var restarted atomic.Bool
	mgr := NewManager(Config{
		DataDir:        tmpDir,
		Repo:           "test/repo",
		APIBase:        srv.URL,
		DownloadBase:   srv.URL,
		CurrentVersion: "0.1.42",
		Platform:       "darwin-arm64",
		ExecutablePath: exePath,
		HTTPClient:     srv.Client(),
		RestartDelay:   10 * time.Millisecond,
		RestartFn: func(string) error {
			restarted.Store(true)
			return nil
		},
	})

	// 1) CheckControlUpdate uses latest-channels static manifest with 0 API calls.
	st, err := mgr.CheckControlUpdate(context.Background(), true)
	if err != nil {
		t.Fatalf("CheckControlUpdate: %v", err)
	}
	if st.Phase != v1.UpdatePhase_UPDATE_PHASE_AVAILABLE || st.LatestVersion != "0.1.44" {
		t.Fatalf("unexpected status: %+v", st)
	}

	// 2) TriggerControlUpdate with explicit version downloads directly from releases/download/<tag>/.
	if _, err := mgr.TriggerControlUpdate(context.Background(), "0.1.44"); err != nil {
		t.Fatalf("TriggerControlUpdate: %v", err)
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
	if apiHits.Load() != 0 {
		t.Fatalf("expected 0 GitHub REST API calls, got %d", apiHits.Load())
	}
	got, err := os.ReadFile(exePath)
	if err != nil || !bytes.Equal(got, newBin) {
		t.Fatalf("expected replaced binary, err=%v", err)
	}
}

func TestFetchReleaseFallsBackToAPIWithTokenWhenChannelMissing(t *testing.T) {
	var gotAuth string
	var base string
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path == "/repos/test/repo/releases" {
			gotAuth = r.Header.Get("Authorization")
			_ = json.NewEncoder(w).Encode([]ghRelease{
				releaseWithManifest("worker-v0.1.44", "worker", base),
			})
			return
		}
		if r.URL.Path == "/worker-v0.1.44/manifest.json" {
			_ = json.NewEncoder(w).Encode(ReleaseManifest{Version: "0.1.44", Commit: "w0144"})
			return
		}
		http.NotFound(w, r)
	}))
	base = srv.URL
	defer srv.Close()

	mgr := NewManager(Config{
		Repo:         "test/repo",
		APIBase:      srv.URL,
		DownloadBase: srv.URL,
		GitHubToken:  "ghp_test_token",
		HTTPClient:   srv.Client(),
	})

	rel, err := mgr.FetchRelease(context.Background(), "worker", "")
	if err != nil || rel == nil {
		t.Fatalf("FetchRelease fallback: rel=%+v err=%v", rel, err)
	}
	if rel.Version != "0.1.44" || rel.TagName != "worker-v0.1.44" {
		t.Fatalf("unexpected release: %+v", rel)
	}
	if gotAuth != "Bearer ghp_test_token" {
		t.Fatalf("expected Bearer token on API fallback, got %q", gotAuth)
	}
}

func TestInvalidTargetsNeverReachNetwork(t *testing.T) {
	var calls atomic.Int32
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { calls.Add(1); w.WriteHeader(404) }))
	defer srv.Close()
	m := NewManager(Config{DataDir: t.TempDir(), APIBase: srv.URL, DownloadBase: srv.URL})
	for _, bad := range []string{" ", "v", "1.0", "1.2.3/abc", "1.2.3-x\\a", "1.2.3+../x", "worker-v1.0.0-rc?x", "1.0.0#x", "1.0.0+abc..xyz", "1.0.0-01", "01.2.3", "1.2.3+%2f"} {
		if _, err := m.TriggerControlUpdate(t.Context(), bad); err == nil {
			t.Fatal(bad)
		}
		if _, err := m.FetchRelease(t.Context(), "worker", bad); err == nil {
			t.Fatal(bad)
		}
	}
	if calls.Load() != 0 {
		t.Fatal("unexpected requests")
	}
	for _, bad := range []string{"..", "../x", "x\\y", "file?query", "%2fx", "/abs"} {
		if validateAssets(ReleaseManifest{Assets: map[string]PlatformAsset{"a": {AssetName: bad}}}) == nil {
			t.Fatal(bad)
		}
	}
}

func TestOversizedDownloadAndTarKeepOriginal(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Length", fmt.Sprint(maxUpdateBytes+1))
		w.WriteHeader(200)
	}))
	defer srv.Close()
	dir := t.TempDir()
	m := NewManager(Config{DataDir: dir})
	path := filepath.Join(dir, "archive")
	if err := m.downloadWithProgress(t.Context(), srv.URL, path, 0, "1.2.3"); err == nil {
		t.Fatal("oversized download")
	}
	var buf bytes.Buffer
	gz := gzip.NewWriter(&buf)
	tw := tar.NewWriter(gz)
	if err := tw.WriteHeader(&tar.Header{Name: "control", Typeflag: tar.TypeReg, Size: maxUpdateBytes + 1}); err != nil {
		t.Fatal(err)
	}
	if err := gz.Close(); err != nil {
		t.Fatal(err)
	}
	target := filepath.Join(dir, "control")
	if err := os.WriteFile(path, buf.Bytes(), 0600); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(target, []byte("old"), 0700); err != nil {
		t.Fatal(err)
	}
	if err := extractAndReplaceBinary(path, "control", target); err == nil || !strings.Contains(err.Error(), "256 MiB") {
		t.Fatal(err)
	}
	if old, err := os.ReadFile(target); err != nil || string(old) != "old" {
		t.Fatal("replaced")
	}
}
