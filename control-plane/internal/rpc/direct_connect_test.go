package rpc

import (
	"bytes"
	"context"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"testing"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func TestDirectInfoSignalingAndTokenRedaction(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()

	dir := t.TempDir()
	st, err := store.OpenSQLite(dir + "/test.db")
	if err != nil {
		t.Fatalf("open sqlite: %v", err)
	}
	defer st.Close()

	srv, err := BuildControlServer(ctx, ServerConfig{
		DataDir:   dir,
		PublicURL: "http://127.0.0.1:8080",
	}, st)
	if err != nil {
		t.Fatalf("build server: %v", err)
	}

	// 1. No workers online -> available=false.
	req := httptest.NewRequest(http.MethodPost, directInfoPath, bytes.NewBufferString(`{}`))
	req.Host = "localhost"
	rec := httptest.NewRecorder()
	srv.Handler.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d", rec.Code)
	}
	var emptyResp directInfoResponse
	if err := json.Unmarshal(rec.Body.Bytes(), &emptyResp); err != nil {
		t.Fatalf("decode: %v", err)
	}
	if emptyResp.Available {
		t.Fatalf("expected available=false when no worker online")
	}

	// 2. Register a worker advertising QUIC direct metadata.
	srv.Hub.Register(&v1.WorkerHello{
		WorkerId: "mac-worker-1",
		Hostname: "mac-mini.local",
		Os:       "macos",
		Arch:     "aarch64",
		Labels: map[string]string{
			"quic_addrs":       "192.168.1.10:4433, 127.0.0.1:4433",
			"quic_cert_sha256": "ABCDEF0123456789",
			"quic_token":       "super-secret-token",
			"quic_alpn":        "harness-quic/1",
		},
	})

	// Token must be stripped from public ListWorkers labels.
	workers := srv.Hub.ListWorkers()
	if len(workers) != 1 {
		t.Fatalf("expected 1 worker, got %d", len(workers))
	}
	if _, leaked := workers[0].Labels["quic_token"]; leaked {
		t.Fatalf("quic_token leaked into public WorkerNodeInfo.Labels")
	}
	if workers[0].Labels["quic_enabled"] != "true" {
		t.Fatalf("expected quic_enabled=true label")
	}

	// 3a. By default (when unset in app_meta), QUIC direct / NAT hole punching is enabled.
	sess, err := st.CreateSession(ctx, "default", "quic")
	if err != nil {
		t.Fatal(err)
	}
	raw, _ := json.Marshal(directInfoRequest{SessionID: sess.Summary.Id, WorkerID: "mac-worker-1", Capability: "browser"})
	reqDefault := httptest.NewRequest(http.MethodPost, directInfoPath, bytes.NewReader(raw))
	reqDefault.Host = "localhost"
	recDefault := httptest.NewRecorder()
	srv.Handler.ServeHTTP(recDefault, reqDefault)
	if recDefault.Code != http.StatusOK {
		t.Fatalf("expected 200 by default, got %d", recDefault.Code)
	}
	var defaultResp directInfoResponse
	if err := json.Unmarshal(recDefault.Body.Bytes(), &defaultResp); err != nil {
		t.Fatalf("decode default resp: %v", err)
	}
	if !defaultResp.Available || defaultResp.Direct == nil {
		t.Fatalf("expected available=true when quic_direct_enabled defaults to true, got %+v", defaultResp)
	}

	// 3b. Explicitly disabling QUIC direct online returns available=false.
	if err := st.SetMeta(ctx, transportQuicDirectMetaKey, "false"); err != nil {
		t.Fatalf("disable quic_direct_enabled: %v", err)
	}
	reqDisabled := httptest.NewRequest(http.MethodPost, directInfoPath, bytes.NewReader(raw))
	reqDisabled.Host = "localhost"
	recDisabled := httptest.NewRecorder()
	srv.Handler.ServeHTTP(recDisabled, reqDisabled)
	if recDisabled.Code != http.StatusOK {
		t.Fatalf("expected 200 when disabled, got %d", recDisabled.Code)
	}
	var disabledResp directInfoResponse
	if err := json.Unmarshal(recDisabled.Body.Bytes(), &disabledResp); err != nil {
		t.Fatalf("decode disabled resp: %v", err)
	}
	if disabledResp.Available {
		t.Fatalf("expected available=false when quic_direct_enabled is set to false")
	}

	// 3c. Re-enabling QUIC direct online returns direct info and workers list.
	if err := st.SetMeta(ctx, transportQuicDirectMetaKey, "true"); err != nil {
		t.Fatalf("enable quic_direct_enabled: %v", err)
	}
	req2 := httptest.NewRequest(http.MethodPost, directInfoPath, bytes.NewReader(raw))
	req2.Host = "localhost"
	rec2 := httptest.NewRecorder()
	srv.Handler.ServeHTTP(rec2, req2)
	if rec2.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d", rec2.Code)
	}
	var okResp directInfoResponse
	if err := json.Unmarshal(rec2.Body.Bytes(), &okResp); err != nil {
		t.Fatalf("decode: %v", err)
	}
	if !okResp.Available || okResp.Direct == nil {
		t.Fatalf("expected available=true with direct info, got %+v", okResp)
	}
	if okResp.Direct.Token == "" || bytes.Contains(rec2.Body.Bytes(), []byte("super-secret-token")) || len(okResp.Workers) != 1 || okResp.Workers[0].Token != "" || bytes.Count(rec2.Body.Bytes(), []byte("\"token\"")) != 1 {
		t.Fatalf("unexpected token: %q", okResp.Direct.Token)
	}
	if okResp.Direct.CertSHA256 != "abcdef0123456789" {
		t.Fatalf("expected lowercase cert sha256, got %q", okResp.Direct.CertSHA256)
	}
	if len(okResp.Direct.Addrs) != 2 || okResp.Direct.Addrs[0] != "192.168.1.10:4433" {
		t.Fatalf("unexpected addrs: %+v", okResp.Direct.Addrs)
	}
}

func TestDirectPunchCoordinatesWorkerNatPunch(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()

	dir := t.TempDir()
	st, err := store.OpenSQLite(dir + "/test.db")
	if err != nil {
		t.Fatalf("open sqlite: %v", err)
	}
	defer st.Close()

	srv, err := BuildControlServer(ctx, ServerConfig{
		DataDir:   dir,
		PublicURL: "http://127.0.0.1:8080",
	}, st)
	if err != nil {
		t.Fatalf("build server: %v", err)
	}
	if err := st.SetMeta(ctx, transportQuicDirectMetaKey, "true"); err != nil {
		t.Fatalf("enable quic direct: %v", err)
	}
	sess, err := st.CreateSession(ctx, "default", "nat-punch")
	if err != nil {
		t.Fatal(err)
	}

	srv.Hub.Register(&v1.WorkerHello{
		WorkerId: "worker-nat-1",
		Hostname: "nat-box",
		Os:       "linux",
		Arch:     "amd64",
		Labels: map[string]string{
			"quic_addrs":       "10.0.0.5:4433",
			"quic_cert_sha256": "0123456789abcdef",
			"quic_token":       "punch-secret-token",
			"quic_alpn":        "harness-quic/1",
		},
	})

	// Simulate worker reverse relay control stream responding to nat_punch.
	wconn := srv.Hub.RegisterRelayWorker("worker-nat-1")
	defer srv.Hub.UnregisterRelayWorker(wconn)

	gotClientAddrs := make(chan []string, 1)
	go func() {
		select {
		case frame := <-wconn.SendCh:
			var msg struct {
				Op          string   `json:"op"`
				StreamID    string   `json:"stream_id"`
				ClientAddrs []string `json:"client_addrs"`
			}
			if err := json.Unmarshal(frame.Payload, &msg); err != nil || msg.Op != "nat_punch" {
				return
			}
			gotClientAddrs <- msg.ClientAddrs
			ackBody, _ := json.Marshal(map[string]any{
				"op":           "nat_punch_ack",
				"stream_id":    msg.StreamID,
				"ok":           true,
				"worker_addrs": []string{"203.0.113.8:51820", "10.0.0.5:4433"},
			})
			_ = srv.Hub.DeliverRelayFromWorker("worker-nat-1", msg.StreamID, "nat_punch_ack", ackBody)
		case <-ctx.Done():
		}
	}()

	raw, _ := json.Marshal(directInfoRequest{
		SessionID:   sess.Summary.Id,
		WorkerID:    "worker-nat-1",
		Capability:  "browser",
		ClientAddrs: []string{"198.51.100.22:60123", "192.168.1.9:60123"},
	})
	req := httptest.NewRequest(http.MethodPost, directPunchPath, bytes.NewReader(raw))
	req.Host = "localhost"
	rec := httptest.NewRecorder()
	srv.Handler.ServeHTTP(rec, req)
	if rec.Code != http.StatusOK {
		t.Fatalf("expected 200, got %d: %s", rec.Code, rec.Body.String())
	}
	var resp directInfoResponse
	if err := json.Unmarshal(rec.Body.Bytes(), &resp); err != nil {
		t.Fatalf("decode: %v", err)
	}
	if !resp.Available || !resp.NatPunched || resp.Direct == nil {
		t.Fatalf("expected available=true and nat_punched=true, got %+v", resp)
	}
	if len(resp.Direct.Addrs) != 2 || resp.Direct.Addrs[0] != "203.0.113.8:51820" {
		t.Fatalf("expected STUN reflexive addr first, got %+v", resp.Direct.Addrs)
	}
	select {
	case addrs := <-gotClientAddrs:
		if len(addrs) != 2 || addrs[0] != "198.51.100.22:60123" {
			t.Fatalf("unexpected client_addrs forwarded to worker: %+v", addrs)
		}
	default:
		t.Fatalf("worker did not receive nat_punch control message")
	}

	// Verify observed public IP fallback when client STUN fails (only private LAN addr reported).
	augmented := augmentClientPublicAddr(func() *http.Request {
		r := httptest.NewRequest(http.MethodPost, directPunchPath, nil)
		r.Header.Set("Fly-Client-IP", "198.51.100.77")
		return r
	}(), []string{"192.168.1.9:60123"})
	if len(augmented) != 2 || augmented[0] != "198.51.100.77:60123" || augmented[1] != "192.168.1.9:60123" {
		t.Fatalf("expected observed public IP candidate first, got %+v", augmented)
	}
}
