package rpc

import (
	"bytes"
	"crypto/rand"
	"crypto/rsa"
	"crypto/x509"
	"encoding/json"
	"encoding/pem"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"sync/atomic"
	"testing"
	"time"

	"connectrpc.com/connect"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/crypto"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func TestBatch6DeleteSessionCascadeAndEventBusEviction(t *testing.T) {
	ctx := t.Context()
	dir := t.TempDir()
	st, err := store.OpenSQLite(filepath.Join(dir, "control.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer st.Close()

	srv, err := BuildControlServer(ctx, ServerConfig{DataDir: dir}, st)
	if err != nil {
		t.Fatal(err)
	}
	sess, err := st.CreateSession(ctx, "default", "to-delete")
	if err != nil {
		t.Fatal(err)
	}
	runID := "run-del-1"
	_, err = st.EnqueueTurn(ctx, &v1.RunRecord{
		RunId:           runID,
		SessionId:       sess.Summary.Id,
		ProjectId:       "default",
		Status:          v1.RunStatus_RUN_STATUS_RUNNING,
		StartedAtUnixMs: time.Now().UnixMilli(),
	}, &v1.SubmitTurnRequest{SessionId: sess.Summary.Id, ProjectId: "default", UserInput: &v1.ChatMessage{Id: "m1"}}, "")
	if err != nil {
		t.Fatal(err)
	}
	if err := st.AppendRunEvents(ctx, []*v1.RunEvent{{RunId: runID, Seq: 1, SessionId: sess.Summary.Id}}); err != nil {
		t.Fatal(err)
	}
	srv.Bus.Publish(&v1.RunEvent{RunId: runID, Seq: 1, SessionId: sess.Summary.Id})
	if err := st.AppendAcpAudit(ctx, &store.AcpAuditRecord{
		ID: "aud-1", ProjectID: "default", SessionID: sess.Summary.Id, RunID: runID, Agent: "codex",
	}); err != nil {
		t.Fatal(err)
	}
	if _, err := st.UpdateRunStatus(ctx, runID, v1.RunStatus_RUN_STATUS_COMPLETED, "w1", "", time.Now().UnixMilli()); err != nil {
		t.Fatal(err)
	}

	cat := NewCatalogService(st, srv.Vault, srv.Hub, srv.OAuth, srv.GitHubApp)
	execSvc := NewExecutionService(st, srv.Vault, srv.Bus, srv.Hub, "", srv.OAuth, srv.GitHubApp)
	cat.SetExecutionService(execSvc)

	if _, err := cat.DeleteSession(ctx, connect.NewRequest(&v1.DeleteSessionRequest{SessionId: sess.Summary.Id})); err != nil {
		t.Fatalf("DeleteSession: %v", err)
	}
	if _, err := st.GetRun(ctx, runID); err == nil {
		t.Fatalf("expected run to be cascade-deleted with session")
	}
	evts, err := st.ListRunEventsAfter(ctx, runID, 0)
	if err != nil {
		t.Fatal(err)
	}
	if len(evts) != 0 {
		t.Fatalf("expected 0 run_events after DeleteSession, got %d", len(evts))
	}
	audits, err := st.ListAcpAudit(ctx, "default", sess.Summary.Id, 10)
	if err != nil {
		t.Fatal(err)
	}
	if len(audits) != 0 {
		t.Fatalf("expected 0 acp_audit rows after DeleteSession, got %d", len(audits))
	}
	got, _, cancelSub := srv.Bus.Subscribe(runID, 0)
	cancelSub()
	if len(got) != 0 {
		t.Fatalf("expected EventBus evicted for deleted session run, got %d", len(got))
	}
}

func TestBatch6StorageCleanupExplicitAllFalseIsNoOp(t *testing.T) {
	ctx := t.Context()
	dir := t.TempDir()
	st, err := store.OpenSQLite(filepath.Join(dir, "control.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer st.Close()

	srv, err := BuildControlServer(ctx, ServerConfig{DataDir: dir}, st)
	if err != nil {
		t.Fatal(err)
	}
	sess, err := st.CreateSession(ctx, "default", "s1")
	if err != nil {
		t.Fatal(err)
	}
	runID := "run-clean-1"
	now := time.Now().Add(-2 * time.Minute).UnixMilli()
	_, err = st.EnqueueTurn(ctx, &v1.RunRecord{
		RunId: runID, SessionId: sess.Summary.Id, ProjectId: "default",
		Status: v1.RunStatus_RUN_STATUS_RUNNING, StartedAtUnixMs: now,
	}, &v1.SubmitTurnRequest{SessionId: sess.Summary.Id, ProjectId: "default", UserInput: &v1.ChatMessage{Id: "m1"}}, "")
	if err != nil {
		t.Fatal(err)
	}
	if err := st.AppendRunEvents(ctx, []*v1.RunEvent{{RunId: runID, Seq: 1, SessionId: sess.Summary.Id}}); err != nil {
		t.Fatal(err)
	}
	if _, err := st.UpdateRunStatus(ctx, runID, v1.RunStatus_RUN_STATUS_COMPLETED, "w1", "", now); err != nil {
		t.Fatal(err)
	}

	// Explicit all-false must NOT delete finished run events.
	body := `{"clean_finished_run_events":false,"clean_orphan_blobs":false,"clean_expired_artifacts":false,"clean_all_checkpoints":false,"vacuum":false}`
	req := httptest.NewRequest(http.MethodPost, storageCleanupPath, bytes.NewBufferString(body))
	req.Host = "127.0.0.1:8080"
	rec := httptest.NewRecorder()
	srv.Handler.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d: %s", rec.Code, rec.Body.String())
	}
	var res store.StorageCleanupResult
	if err := json.Unmarshal(rec.Body.Bytes(), &res); err != nil {
		t.Fatal(err)
	}
	if res.DeletedRunEvents != 0 {
		t.Fatalf("expected 0 deleted run events for explicit all-false, got %d", res.DeletedRunEvents)
	}

	// Empty {} applies safe defaults and deletes the finished run event.
	req2 := httptest.NewRequest(http.MethodPost, storageCleanupPath, bytes.NewBufferString(`{}`))
	req2.Host = "127.0.0.1:8080"
	rec2 := httptest.NewRecorder()
	srv.Handler.ServeHTTP(rec2, req2)
	if rec2.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d", rec2.Code)
	}
	var res2 store.StorageCleanupResult
	if err := json.Unmarshal(rec2.Body.Bytes(), &res2); err != nil {
		t.Fatal(err)
	}
	if res2.DeletedRunEvents != 1 {
		t.Fatalf("expected 1 deleted run event for empty {}, got %d", res2.DeletedRunEvents)
	}
}

func TestBatch6AuthMiddlewareG4(t *testing.T) {
	ctx := t.Context()
	dir := t.TempDir()
	st, err := store.OpenSQLite(filepath.Join(dir, "control.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer st.Close()

	srv, err := BuildControlServer(ctx, ServerConfig{
		DataDir:         dir,
		AuthToken:       "secret-admin-token",
		WorkerAuthToken: "secret-worker-token",
	}, st)
	if err != nil {
		t.Fatal(err)
	}

	// /healthz remains accessible without bearer token.
	rHealth := httptest.NewRequest(http.MethodGet, "/healthz", nil)
	rHealth.Host = "127.0.0.1:8080"
	wHealth := httptest.NewRecorder()
	srv.Handler.ServeHTTP(wHealth, rHealth)
	if wHealth.Code != http.StatusOK {
		t.Fatalf("/healthz expected 200, got %d", wHealth.Code)
	}

	// /api/v1/storage/stats rejected without token.
	rNoAuth := httptest.NewRequest(http.MethodGet, storageStatsPath, nil)
	rNoAuth.Host = "127.0.0.1:8080"
	wNoAuth := httptest.NewRecorder()
	srv.Handler.ServeHTTP(wNoAuth, rNoAuth)
	if wNoAuth.Code != http.StatusUnauthorized {
		t.Fatalf("expected 401 without token, got %d", wNoAuth.Code)
	}

	// /api/v1/storage/stats accepted with valid bearer token.
	rAuth := httptest.NewRequest(http.MethodGet, storageStatsPath, nil)
	rAuth.Host = "127.0.0.1:8080"
	rAuth.Header.Set("Authorization", "Bearer secret-admin-token")
	wAuth := httptest.NewRecorder()
	srv.Handler.ServeHTTP(wAuth, rAuth)
	if wAuth.Code != http.StatusOK {
		t.Fatalf("expected 200 with valid bearer token, got %d", wAuth.Code)
	}
}

func TestBatch6GitHubAppProjectIsolationG5(t *testing.T) {
	ctx := t.Context()
	dir := t.TempDir()
	st, err := store.OpenSQLite(filepath.Join(dir, "control.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer st.Close()
	vault, err := crypto.LoadOrInitVault(dir)
	if err != nil {
		t.Fatal(err)
	}
	priv, err := rsa.GenerateKey(rand.Reader, 2048)
	if err != nil {
		t.Fatal(err)
	}
	pemBytes := pem.EncodeToMemory(&pem.Block{Type: "RSA PRIVATE KEY", Bytes: x509.MarshalPKCS1PrivateKey(priv)})
	encKey, err := vault.Encrypt(string(pemBytes))
	if err != nil {
		t.Fatal(err)
	}
	if err := st.SaveGitHubAppConfig(ctx, &store.StoredGitHubAppConfig{
		AppID:               "123",
		AppSlug:             "bot-app",
		InstallationID:      "456",
		EncryptedPrivateKey: encKey,
	}); err != nil {
		t.Fatal(err)
	}

	ghMgr := NewGitHubAppManager(st, vault)
	ghMgr.cachedToken = "ghs_secret_tok"
	ghMgr.cachedExpiresAt = time.Now().Add(time.Hour)
	ghMgr.cachedInstallID = "456"

	// 1. Non-GitHub repo project does NOT receive GitHub App token.
	nonGH := &v1.TaskDispatchBundle{
		ProjectId: "p-gitlab",
		Workspace: &v1.WorkspaceSource{Kind: &v1.WorkspaceSource_Git{Git: &v1.GitWorkspace{RepoUrl: "https://gitlab.com/acme/repo.git"}}},
	}
	ghMgr.InjectIntoBundle(ctx, nonGH)
	if nonGH.GithubAccessToken != "" {
		t.Fatalf("expected non-GitHub project not to receive GitHub App token")
	}

	// 2. Explicitly disabled project does NOT receive GitHub App token even for GitHub HTTPS repo.
	disabled := false
	if err := ghMgr.SetProjectPolicy(ctx, &ProjectGitHubAppPolicy{ProjectID: "p-off", Enabled: &disabled}); err != nil {
		t.Fatal(err)
	}
	offBundle := &v1.TaskDispatchBundle{
		ProjectId: "p-off",
		Workspace: &v1.WorkspaceSource{Kind: &v1.WorkspaceSource_Git{Git: &v1.GitWorkspace{RepoUrl: "https://github.com/acme/repo.git"}}},
	}
	ghMgr.InjectIntoBundle(ctx, offBundle)
	if offBundle.GithubAccessToken != "" {
		t.Fatalf("expected disabled project not to receive GitHub App token")
	}

	// 3. Repo-allowlisted project only receives token for allowed repo.
	if err := ghMgr.SetProjectPolicy(ctx, &ProjectGitHubAppPolicy{ProjectID: "p-scoped", AllowedRepos: []string{"acme/allowed"}}); err != nil {
		t.Fatal(err)
	}
	deniedBundle := &v1.TaskDispatchBundle{
		ProjectId: "p-scoped",
		Workspace: &v1.WorkspaceSource{Kind: &v1.WorkspaceSource_Git{Git: &v1.GitWorkspace{RepoUrl: "https://github.com/acme/other.git"}}},
	}
	ghMgr.InjectIntoBundle(ctx, deniedBundle)
	if deniedBundle.GithubAccessToken != "" {
		t.Fatalf("expected non-allowlisted repo not to receive GitHub App token")
	}
	allowedBundle := &v1.TaskDispatchBundle{
		ProjectId: "p-scoped",
		Workspace: &v1.WorkspaceSource{Kind: &v1.WorkspaceSource_Git{Git: &v1.GitWorkspace{RepoUrl: "https://github.com/acme/allowed.git"}}},
	}
	ghMgr.InjectIntoBundle(ctx, allowedBundle)
	if allowedBundle.GithubAccessToken != "ghs_secret_tok" {
		t.Fatalf("expected allowlisted repo to receive GitHub App token")
	}
}

func TestBatch6WebhookDeliveryG7(t *testing.T) {
	ctx := t.Context()
	dir := t.TempDir()
	st, err := store.OpenSQLite(filepath.Join(dir, "control.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer st.Close()
	srv, err := BuildControlServer(ctx, ServerConfig{DataDir: dir}, st)
	if err != nil {
		t.Fatal(err)
	}

	var calls atomic.Int32
	doneCh := make(chan webhookTerminalPayload, 2)
	whSrv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		calls.Add(1)
		var p webhookTerminalPayload
		_ = json.NewDecoder(r.Body).Decode(&p)
		doneCh <- p
		w.WriteHeader(http.StatusOK)
	}))
	defer whSrv.Close()

	execSvc := NewExecutionService(st, srv.Vault, srv.Bus, srv.Hub, "", srv.OAuth, srv.GitHubApp)
	execSvc.webhookClient = whSrv.Client()

	sess, err := st.CreateSession(ctx, "default", "wh")
	if err != nil {
		t.Fatal(err)
	}
	runID := "run-wh-1"
	_, err = st.EnqueueTurn(ctx, &v1.RunRecord{
		RunId:           runID,
		SessionId:       sess.Summary.Id,
		ProjectId:       "default",
		Status:          v1.RunStatus_RUN_STATUS_RUNNING,
		StartedAtUnixMs: time.Now().UnixMilli(),
	}, &v1.SubmitTurnRequest{SessionId: sess.Summary.Id, ProjectId: "default", WebhookUrl: whSrv.URL, UserInput: &v1.ChatMessage{Id: "m1"}}, "")
	if err != nil {
		t.Fatal(err)
	}
	if _, err := st.UpdateRunStatus(ctx, runID, v1.RunStatus_RUN_STATUS_COMPLETED, "w1", "", time.Now().UnixMilli()); err != nil {
		t.Fatal(err)
	}

	// Trigger CleanupTerminalRun twice — webhook must be delivered at most once.
	execSvc.CleanupTerminalRun(runID, sess.Summary.Id)
	execSvc.CleanupTerminalRun(runID, sess.Summary.Id)

	select {
	case p := <-doneCh:
		if p.RunID != runID || p.DeliveryID != runID || p.Status != v1.RunStatus_RUN_STATUS_COMPLETED.String() {
			t.Fatalf("unexpected webhook payload: %+v", p)
		}
	case <-time.After(3 * time.Second):
		t.Fatal("timed out waiting for webhook delivery")
	}
	time.Sleep(100 * time.Millisecond)
	if calls.Load() != 1 {
		t.Fatalf("expected exactly 1 deduplicated webhook call, got %d", calls.Load())
	}
}
