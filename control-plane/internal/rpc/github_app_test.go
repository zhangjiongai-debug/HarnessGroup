package rpc

import (
	"context"
	"crypto"
	"crypto/rand"
	"crypto/rsa"
	"crypto/sha256"
	"crypto/x509"
	"encoding/base64"
	"encoding/json"
	"encoding/pem"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"connectrpc.com/connect"
	hcrypto "github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/crypto"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/scheduler"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/bus"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func generateTestRSAKeys(t *testing.T) (*rsa.PrivateKey, string, string) {
	t.Helper()
	key, err := rsa.GenerateKey(rand.Reader, 2048)
	if err != nil {
		t.Fatalf("generate rsa key: %v", err)
	}
	pkcs1 := pem.EncodeToMemory(&pem.Block{
		Type:  "RSA PRIVATE KEY",
		Bytes: x509.MarshalPKCS1PrivateKey(key),
	})
	pkcs8Bytes, err := x509.MarshalPKCS8PrivateKey(key)
	if err != nil {
		t.Fatalf("marshal pkcs8: %v", err)
	}
	pkcs8 := pem.EncodeToMemory(&pem.Block{
		Type:  "PRIVATE KEY",
		Bytes: pkcs8Bytes,
	})
	return key, string(pkcs1), string(pkcs8)
}

func TestParseRSAPrivateKeyAndSignJWT(t *testing.T) {
	origKey, pkcs1PEM, pkcs8PEM := generateTestRSAKeys(t)

	k1, err := parseRSAPrivateKey(pkcs1PEM)
	if err != nil {
		t.Fatalf("parse PKCS#1 failed: %v", err)
	}
	k8, err := parseRSAPrivateKey(pkcs8PEM)
	if err != nil {
		t.Fatalf("parse PKCS#8 failed: %v", err)
	}
	if k1.N.Cmp(origKey.N) != 0 || k8.N.Cmp(origKey.N) != 0 {
		t.Fatalf("parsed keys do not match original")
	}

	now := time.Date(2026, 12, 19, 10, 0, 0, 0, time.UTC)
	jwtStr, err := signAppJWT("123456", k1, now)
	if err != nil {
		t.Fatalf("signAppJWT: %v", err)
	}
	parts := strings.Split(jwtStr, ".")
	if len(parts) != 3 {
		t.Fatalf("expected 3 JWT segments, got %d", len(parts))
	}
	sig, err := base64.RawURLEncoding.DecodeString(parts[2])
	if err != nil {
		t.Fatalf("decode signature: %v", err)
	}
	digest := sha256.Sum256([]byte(parts[0] + "." + parts[1]))
	if err := rsa.VerifyPKCS1v15(&origKey.PublicKey, crypto.SHA256, digest[:], sig); err != nil {
		t.Fatalf("RS256 signature verification failed: %v", err)
	}

	payloadRaw, err := base64.RawURLEncoding.DecodeString(parts[1])
	if err != nil {
		t.Fatalf("decode payload: %v", err)
	}
	var claims map[string]any
	if err := json.Unmarshal(payloadRaw, &claims); err != nil {
		t.Fatalf("unmarshal claims: %v", err)
	}
	if claims["iss"] != "123456" {
		t.Fatalf("unexpected iss: %v", claims["iss"])
	}
}

func TestGitHubAppLifecycleAndAutoRefresh(t *testing.T) {
	ctx := context.Background()
	dir := t.TempDir()
	st, err := store.OpenSQLite(filepath.Join(dir, "test.db"))
	if err != nil {
		t.Fatalf("open sqlite: %v", err)
	}
	defer st.Close()
	vault, err := hcrypto.LoadOrInitVault(dir)
	if err != nil {
		t.Fatalf("vault: %v", err)
	}

	_, pkcs1PEM, _ := generateTestRSAKeys(t)

	var mintCalls atomic.Int32
	fakeNow := time.Date(2026, 12, 19, 10, 0, 0, 0, time.UTC)

	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		auth := r.Header.Get("Authorization")
		if !strings.HasPrefix(auth, "Bearer ") || strings.Count(auth, ".") != 2 {
			http.Error(w, "missing app jwt", http.StatusUnauthorized)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		switch {
		case r.Method == http.MethodGet && r.URL.Path == "/app":
			_ = json.NewEncoder(w).Encode(map[string]any{
				"id": 98765, "slug": "harness-bot-app", "name": "Harness Bot",
			})
		case r.Method == http.MethodGet && r.URL.Path == "/app/installations":
			_ = json.NewEncoder(w).Encode([]map[string]any{
				{
					"id":                   5551234,
					"repository_selection": "selected",
					"account":              map[string]any{"login": "zhangjiongai-debug"},
				},
			})
		case r.Method == http.MethodPost && r.URL.Path == "/app/installations/5551234/access_tokens":
			n := mintCalls.Add(1)
			exp := fakeNow.Add(1 * time.Hour).Format(time.RFC3339)
			_ = json.NewEncoder(w).Encode(map[string]any{
				"token":                "ghs_test_token_" + string(rune('0'+n)),
				"expires_at":           exp,
				"repository_selection": "selected",
				"repositories":         []map[string]any{{"full_name": "zhangjiongai-debug/HarnessGroup"}},
			})
		default:
			http.NotFound(w, r)
		}
	}))
	defer srv.Close()

	eb := bus.NewEventBus()
	hub := scheduler.NewHub("cp-test", st, eb)
	ghMgr := NewGitHubAppManager(st, vault)
	ghMgr.apiBaseURL = srv.URL
	ghMgr.webBaseURL = "https://github.com"
	ghMgr.nowFn = func() time.Time { return fakeNow }
	cat := NewCatalogService(st, vault, hub, nil, ghMgr)

	// 1. Configure GitHub App -> verifies PEM, encrypts in SQLite, discovers slug & installation, mints token.
	pemCopy := pkcs1PEM
	cfgResp, err := cat.ConfigureGitHubApp(ctx, connect.NewRequest(&v1.ConfigureGitHubAppRequest{
		AppId:         "98765",
		PrivateKeyPem: &pemCopy,
	}))
	if err != nil {
		t.Fatalf("ConfigureGitHubApp: %v", err)
	}
	stProto := cfgResp.Msg.Status
	if !stProto.Configured || stProto.AppSlug != "harness-bot-app" || stProto.InstallationId != "5551234" || !stProto.TokenValid {
		t.Fatalf("unexpected status after configure: %+v", stProto)
	}
	if stProto.AccountLogin != "zhangjiongai-debug" || len(stProto.Repositories) != 1 {
		t.Fatalf("unexpected account/repos: %+v", stProto)
	}
	if mintCalls.Load() != 1 {
		t.Fatalf("expected 1 mint call, got %d", mintCalls.Load())
	}

	// Verify private key is encrypted in SQLite (not stored in plaintext).
	stored, err := st.GetGitHubAppConfig(ctx)
	if err != nil {
		t.Fatalf("GetGitHubAppConfig: %v", err)
	}
	if strings.Contains(stored.EncryptedPrivateKey, "BEGIN RSA PRIVATE KEY") {
		t.Fatalf("private key must be encrypted in SQLite")
	}

	// 2. InjectIntoBundle uses cached token (no extra GitHub API call!).
	bundle := &v1.TaskDispatchBundle{
		RunId: "r1",
		Workspace: &v1.WorkspaceSource{
			Kind: &v1.WorkspaceSource_Git{
				Git: &v1.GitWorkspace{RepoUrl: "https://github.com/zhangjiongai-debug/HarnessGroup.git"},
			},
		},
	}
	ghMgr.InjectIntoBundle(ctx, bundle)
	if bundle.GithubAccessToken != "ghs_test_token_1" || bundle.GithubBotName != "harness-bot-app[bot]" {
		t.Fatalf("unexpected injected token/bot: %q / %q", bundle.GithubAccessToken, bundle.GithubBotName)
	}
	if bundle.Workspace.GetGit().GitSecret != "ghs_test_token_1" || bundle.Workspace.GetGit().GitUsername != "x-access-token" {
		t.Fatalf("expected git workspace credentials populated from GitHub App token")
	}
	if mintCalls.Load() != 1 {
		t.Fatalf("expected cached token reuse (1 mint call), got %d", mintCalls.Load())
	}

	// 3. Advance clock to within 4 minutes of expiry -> silent background refresh!
	fakeNow = fakeNow.Add(56 * time.Minute)
	bundle2 := &v1.TaskDispatchBundle{RunId: "r2"}
	ghMgr.InjectIntoBundle(ctx, bundle2)
	if bundle2.GithubAccessToken != "ghs_test_token_2" {
		t.Fatalf("expected silently refreshed token, got %q", bundle2.GithubAccessToken)
	}
	if mintCalls.Load() != 2 {
		t.Fatalf("expected 2 mint calls after refresh, got %d", mintCalls.Load())
	}

	// 4. Start & Complete install flow.
	startResp, err := cat.StartGitHubAppInstall(ctx, connect.NewRequest(&v1.StartGitHubAppInstallRequest{}))
	if err != nil {
		t.Fatalf("StartGitHubAppInstall: %v", err)
	}
	if !strings.Contains(startResp.Msg.InstallUrl, "/apps/harness-bot-app/installations/new?state=") {
		t.Fatalf("unexpected install url: %s", startResp.Msg.InstallUrl)
	}
	compResp, err := cat.CompleteGitHubAppInstall(ctx, connect.NewRequest(&v1.CompleteGitHubAppInstallRequest{
		State:          startResp.Msg.State,
		InstallationId: "5551234",
	}))
	if err != nil {
		t.Fatalf("CompleteGitHubAppInstall: %v", err)
	}
	if !compResp.Msg.Status.TokenValid {
		t.Fatalf("expected valid token after CompleteGitHubAppInstall")
	}

	// 5. Disconnect wipes storage and cache.
	if _, err := cat.DisconnectGitHubApp(ctx, connect.NewRequest(&v1.DisconnectGitHubAppRequest{})); err != nil {
		t.Fatalf("DisconnectGitHubApp: %v", err)
	}
	afterStatus, err := cat.GetGitHubAppStatus(ctx, connect.NewRequest(&v1.GetGitHubAppStatusRequest{}))
	if err != nil || afterStatus.Msg.Status.Configured {
		t.Fatalf("expected unconfigured after disconnect: err=%v status=%+v", err, afterStatus.Msg.Status)
	}
}
