package rpc

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/diag"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/scheduler"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func TestDiagnosticsExportLatestSessionAndRelayWorker(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()

	dir := t.TempDir()
	diagPath := filepath.Join(dir, "control-diagnostics.jsonl")
	t.Setenv("HARNESS_CONTROL_DIAGNOSTICS_PATH", diagPath)
	t.Setenv("HARNESS_CONTROL_DIAGNOSTICS", "")
	diag.Init(dir)
	t.Cleanup(func() {
		t.Setenv("HARNESS_CONTROL_DIAGNOSTICS_PATH", "")
		diag.Init(dir)
	})

	st, err := store.OpenSQLite(filepath.Join(dir, "test.db"))
	if err != nil {
		t.Fatalf("open sqlite: %v", err)
	}
	defer st.Close()

	srv, err := BuildControlServer(ctx, ServerConfig{
		DataDir:         dir,
		AuthToken:       "client-secret",
		WorkerAuthToken: "worker-secret",
	}, st)
	if err != nil {
		t.Fatalf("BuildControlServer: %v", err)
	}
	ts := httptest.NewServer(srv.Handler)
	defer ts.Close()

	// Create two sessions so the second one is the most recent.
	oldSess, err := st.CreateSession(ctx, "default", "Older Session", false)
	if err != nil {
		t.Fatalf("create older session: %v", err)
	}
	time.Sleep(15 * time.Millisecond)
	latestSess, err := st.CreateSession(ctx, "default", "Browser Task Session", false)
	if err != nil {
		t.Fatalf("create latest session: %v", err)
	}
	oldSessID := oldSess.GetSummary().GetId()
	latestSessID := latestSess.GetSummary().GetId()

	nowMs := time.Now().UnixMilli()
	runID := "run-diag-latest-1"
	if _, err := st.EnqueueTurn(ctx, &v1.RunRecord{
		RunId:           runID,
		SessionId:       latestSessID,
		ProjectId:       "default",
		WorkerId:        "worker-diag-1",
		Status:          v1.RunStatus_RUN_STATUS_RUNNING,
		StartedAtUnixMs: nowMs - 30_000,
	}, &v1.SubmitTurnRequest{SessionId: latestSessID, ProjectId: "default"}, ""); err != nil {
		t.Fatalf("enqueue run: %v", err)
	}
	if _, err := st.UpdateRunStatus(ctx, runID, v1.RunStatus_RUN_STATUS_FAILED, "worker-diag-1", "browser unavailable", nowMs-5_000); err != nil {
		t.Fatalf("update run status: %v", err)
	}

	// Write sample control-plane JSONL lines: matching session, matching run, contextual system event, and unrelated session.
	lines := []string{
		`{"ts":"2026-12-29T10:00:00.000+08:00","ts_unix_ms":` + jsonInt64(nowMs-25_000) + `,"component":"control-plane","event":"run_dispatched","session_id":"` + latestSessID + `","run_id":"` + runID + `"}`,
		`{"ts":"2026-12-29T10:00:05.000+08:00","ts_unix_ms":` + jsonInt64(nowMs-20_000) + `,"component":"control-plane","event":"worker_event","run_id":"` + runID + `","detail":"browser_error"}`,
		`{"ts":"2026-12-29T10:00:10.000+08:00","ts_unix_ms":` + jsonInt64(nowMs-10_000) + `,"component":"control-plane","event":"worker_tunnel_heartbeat","worker_id":"worker-diag-1"}`,
		`{"ts":"2026-12-29T10:00:12.000+08:00","ts_unix_ms":` + jsonInt64(nowMs-8_000) + `,"component":"control-plane","event":"unrelated_session_event","session_id":"` + oldSessID + `"}`,
	}
	if err := os.WriteFile(diagPath, []byte(strings.Join(lines, "\n")+"\n"), 0o600); err != nil {
		t.Fatalf("write control diag file: %v", err)
	}

	// Register worker & connect relay downlink.
	srv.Hub.Register(&v1.WorkerHello{
		WorkerId: "worker-diag-1",
		Hostname: "mac-worker",
		Os:       "darwin",
		Arch:     "arm64",
	})
	workerCtx, workerCancel := context.WithCancel(ctx)
	defer workerCancel()
	workerReq, _ := http.NewRequestWithContext(workerCtx, http.MethodPost, ts.URL+relayWorkerStreamPath, nil)
	workerReq.Header.Set("X-Harness-Worker-Id", "worker-diag-1")
	workerReq.Header.Set("Authorization", "Bearer worker-secret")
	workerResp, err := http.DefaultClient.Do(workerReq)
	if err != nil {
		t.Fatalf("open worker relay stream: %v", err)
	}
	defer workerResp.Body.Close()
	workerReader := bufio.NewReader(workerResp.Body)

	// Drain initial keepalive & quic_config frames and respond to diagnostics open request.
	workerHandled := make(chan error, 1)
	go func() {
		postWorker := func(streamID, op string, body []byte) error {
			req, _ := http.NewRequest(http.MethodPost, ts.URL+relayWorkerSendPath, bytes.NewReader(body))
			req.Header.Set("Authorization", "Bearer worker-secret")
			req.Header.Set("X-Harness-Worker-Id", "worker-diag-1")
			req.Header.Set("X-Harness-Relay-Stream-Id", streamID)
			req.Header.Set("X-Harness-Relay-Op", op)
			resp, err := http.DefaultClient.Do(req)
			if err != nil {
				return err
			}
			resp.Body.Close()
			return nil
		}
		for {
			ft, payload, err := readTestRelayFrame(workerReader)
			if err != nil {
				workerHandled <- err
				return
			}
			if ft != scheduler.RelayWireControlJSON {
				continue
			}
			var msg scheduler.RelayControlMsg
			if err := json.Unmarshal(payload, &msg); err != nil {
				workerHandled <- err
				return
			}
			if msg.Op != "open" || msg.Kind != "diagnostics" {
				continue
			}
			ack, _ := json.Marshal(scheduler.RelayControlMsg{
				Op:       "open_ack",
				StreamID: msg.StreamID,
				WorkerID: "worker-diag-1",
				Ok:       true,
			})
			if err := postWorker(msg.StreamID, "open_ack", ack); err != nil {
				workerHandled <- err
				return
			}
			diagPayload, _ := json.Marshal(workerRelayDiagnosticsPayload{
				WorkerID:             "worker-diag-1",
				DiagnosticsLogPath:   "/Users/test/Library/Logs/HarnessGroup/token-diagnostics.jsonl",
				DiagnosticsLineCount: 1,
				DiagnosticsJsonl:     `{"event":"llm_call","session_id":"` + msg.SessionID + `","run_id":"` + runID + `"}` + "\n",
				RuntimeLogLineCount:  2,
				RuntimeLog:           "2026-12-29T02:00:00Z INFO launching chromium\n2026-12-29T02:00:01Z WARN chrome_stderr: failed to launch\n",
			})
			if err := postWorker(msg.StreamID, "data", diagPayload); err != nil {
				workerHandled <- err
				return
			}
			closeMsg, _ := json.Marshal(scheduler.RelayControlMsg{Op: "close", StreamID: msg.StreamID})
			if err := postWorker(msg.StreamID, "close", closeMsg); err != nil {
				workerHandled <- err
				return
			}
			workerHandled <- nil
			return
		}
	}()

	// 1. Auth required.
	unauthReq, _ := http.NewRequest(http.MethodPost, ts.URL+diagnosticsExportPath, strings.NewReader(`{}`))
	unauthResp, err := http.DefaultClient.Do(unauthReq)
	if err != nil {
		t.Fatalf("unauth request: %v", err)
	}
	unauthResp.Body.Close()
	if unauthResp.StatusCode != http.StatusUnauthorized {
		t.Fatalf("expected 401 without token, got %d", unauthResp.StatusCode)
	}

	// 2. Empty session_id resolves to the most recently updated session and pulls worker logs.
	req, _ := http.NewRequest(http.MethodPost, ts.URL+diagnosticsExportPath, strings.NewReader(`{}`))
	req.Header.Set("Authorization", "Bearer client-secret")
	req.Header.Set("Content-Type", "application/json")
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		t.Fatalf("export request: %v", err)
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		t.Fatalf("expected 200, got %d", resp.StatusCode)
	}
	var out diagnosticsExportResponse
	if err := json.NewDecoder(resp.Body).Decode(&out); err != nil {
		t.Fatalf("decode export response: %v", err)
	}

	if out.Session == nil || out.Session.SessionID != latestSessID {
		t.Fatalf("expected latest session %q, got %+v", latestSessID, out.Session)
	}
	if len(out.Session.Runs) != 1 || out.Session.Runs[0].RunID != runID {
		t.Fatalf("expected run %q in session snapshot, got %+v", runID, out.Session.Runs)
	}
	if out.ControlPlane.LineCount < 3 {
		t.Fatalf("expected at least 3 filtered control-plane lines, got %d: %s", out.ControlPlane.LineCount, out.ControlPlane.Jsonl)
	}
	for _, want := range []string{"run_dispatched", "worker_event", "worker_tunnel_heartbeat"} {
		if !strings.Contains(out.ControlPlane.Jsonl, want) {
			t.Fatalf("expected control-plane log to contain %q, got: %s", want, out.ControlPlane.Jsonl)
		}
	}
	if strings.Contains(out.ControlPlane.Jsonl, "unrelated_session_event") {
		t.Fatalf("unrelated session event should be filtered out")
	}
	if len(out.Workers) != 1 || out.Workers[0].Status != "ok" {
		t.Fatalf("expected 1 ok worker bundle, got %+v", out.Workers)
	}
	if !strings.Contains(out.Workers[0].RuntimeLog, "chrome_stderr") {
		t.Fatalf("expected worker runtime log to contain chrome_stderr, got %q", out.Workers[0].RuntimeLog)
	}

	select {
	case err := <-workerHandled:
		if err != nil {
			t.Fatalf("worker relay error: %v", err)
		}
	case <-time.After(2 * time.Second):
		t.Fatalf("worker handler timed out")
	}
}

func TestDiagnosticsExportOfflineWorkerGracefulFallback(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()

	dir := t.TempDir()
	st, err := store.OpenSQLite(filepath.Join(dir, "test.db"))
	if err != nil {
		t.Fatalf("open sqlite: %v", err)
	}
	defer st.Close()

	srv, err := BuildControlServer(ctx, ServerConfig{
		DataDir:   dir,
		AuthToken: "client-secret",
	}, st)
	if err != nil {
		t.Fatalf("BuildControlServer: %v", err)
	}
	ts := httptest.NewServer(srv.Handler)
	defer ts.Close()

	sess, err := st.CreateSession(ctx, "default", "Offline Worker Session", false)
	if err != nil {
		t.Fatalf("create session: %v", err)
	}
	sessID := sess.GetSummary().GetId()
	if _, err := st.EnqueueTurn(ctx, &v1.RunRecord{
		RunId:           "run-offline-1",
		SessionId:       sessID,
		ProjectId:       "default",
		WorkerId:        "worker-offline-99",
		Status:          v1.RunStatus_RUN_STATUS_FAILED,
		StartedAtUnixMs: time.Now().UnixMilli() - 10_000,
	}, &v1.SubmitTurnRequest{SessionId: sessID, ProjectId: "default"}, ""); err != nil {
		t.Fatalf("enqueue run: %v", err)
	}

	req, _ := http.NewRequest(http.MethodPost, ts.URL+diagnosticsExportPath, strings.NewReader(`{"session_id":"`+sessID+`"}`))
	req.Header.Set("Authorization", "Bearer client-secret")
	req.Header.Set("Content-Type", "application/json")
	resp, err := http.DefaultClient.Do(req)
	if err != nil {
		t.Fatalf("export request: %v", err)
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		t.Fatalf("expected 200 even with offline worker, got %d", resp.StatusCode)
	}
	var out diagnosticsExportResponse
	if err := json.NewDecoder(resp.Body).Decode(&out); err != nil {
		t.Fatalf("decode response: %v", err)
	}
	if len(out.Workers) != 1 || out.Workers[0].Status != "offline" {
		t.Fatalf("expected offline worker status, got %+v", out.Workers)
	}
	if len(out.Warnings) == 0 {
		t.Fatalf("expected warning for offline worker")
	}
}

func jsonInt64(v int64) string {
	b, _ := json.Marshal(v)
	return string(b)
}
