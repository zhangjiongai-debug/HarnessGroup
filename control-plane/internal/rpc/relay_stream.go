package rpc

import (
	"context"
	"crypto/subtle"
	"encoding/binary"
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"strconv"
	"strings"
	"time"

	"github.com/google/uuid"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/scheduler"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
)

const (
	relayWorkersPath           = "/api/v1/relay/workers"
	relayStreamOpenPath        = "/api/v1/relay/stream/open"
	relayStreamSendPath        = "/api/v1/relay/stream/send"
	relayWorkerStreamPath      = "/api/v1/relay/worker/stream"
	relayWorkerSendPath        = "/api/v1/relay/worker/send"
	transportConfigPath        = "/api/v1/transport/config"
	transportQuicDirectMetaKey = "transport.quic_direct_enabled"

	maxRelaySendBytes = 4 * 1024 * 1024
)

func isQuicDirectEnabled(ctx context.Context, st store.Store) bool {
	enabled, _ := loadQuicDirectConfig(ctx, st)
	return enabled
}

// loadQuicDirectConfig returns (enabled, configured). NAT hole-punched QUIC direct
// is enabled by default when no explicit setting has been persisted in app_meta.
func loadQuicDirectConfig(ctx context.Context, st store.Store) (bool, bool) {
	if st == nil {
		return true, false
	}
	val, err := st.GetMeta(ctx, transportQuicDirectMetaKey)
	if err != nil {
		if errors.Is(err, store.ErrNotFound) {
			return true, false
		}
		return true, false
	}
	trimmed := strings.TrimSpace(val)
	if trimmed == "" {
		return true, false
	}
	return !strings.EqualFold(trimmed, "false"), true
}

type RelayService struct {
	store           store.Store
	hub             *scheduler.Hub
	workerAuthToken string
}

func NewRelayService(st store.Store, hub *scheduler.Hub, workerAuthToken string) *RelayService {
	return &RelayService{
		store:           st,
		hub:             hub,
		workerAuthToken: strings.TrimSpace(workerAuthToken),
	}
}

func (s *RelayService) checkWorkerAuth(w http.ResponseWriter, r *http.Request) bool {
	if s.workerAuthToken == "" {
		return true
	}
	auth := strings.TrimSpace(r.Header.Get("Authorization"))
	const prefix = "Bearer "
	if len(auth) > len(prefix) && strings.EqualFold(auth[:len(prefix)], prefix) {
		got := strings.TrimSpace(auth[len(prefix):])
		if subtle.ConstantTimeCompare([]byte(got), []byte(s.workerAuthToken)) == 1 {
			return true
		}
	}
	http.Error(w, "invalid worker auth_token", http.StatusUnauthorized)
	return false
}

type relayWorkersRequest struct {
	SessionID string `json:"session_id"`
	WorkerID  string `json:"worker_id"`
}

type relayWorkersResponse struct {
	Available       bool                        `json:"available"`
	Reason          string                      `json:"reason,omitempty"`
	DefaultWorkerID string                      `json:"default_worker_id,omitempty"`
	Workers         []scheduler.RelayWorkerInfo `json:"workers"`
}

func (s *RelayService) relayWorkers(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodPost {
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
		return
	}
	var req relayWorkersRequest
	if r.Body != nil {
		_ = json.NewDecoder(http.MaxBytesReader(w, r.Body, 16*1024)).Decode(&req)
	}
	w.Header().Set("Cache-Control", "no-store")
	w.Header().Set("Content-Type", "application/json")
	if s.hub == nil {
		_ = json.NewEncoder(w).Encode(relayWorkersResponse{Available: false, Reason: "调度中心未初始化"})
		return
	}
	workers := s.hub.ListRelayWorkers()
	resolved := s.hub.ResolveRelayWorker(r.Context(), req.SessionID, req.WorkerID)
	if resolved == "" {
		reason := "当前没有已建立控制层中继通道的在线工作节点"
		if len(workers) > 0 {
			reason = "在线工作节点尚未升级或未建立控制层中继通道"
		}
		_ = json.NewEncoder(w).Encode(relayWorkersResponse{
			Available: false,
			Reason:    reason,
			Workers:   workers,
		})
		return
	}
	_ = json.NewEncoder(w).Encode(relayWorkersResponse{
		Available:       true,
		DefaultWorkerID: resolved,
		Workers:         workers,
	})
}

type relayStreamOpenRequest struct {
	SessionID  string `json:"session_id"`
	WorkerID   string `json:"worker_id"`
	Kind       string `json:"kind"`
	TargetHost string `json:"target_host"`
	TargetPort uint16 `json:"target_port"`
	Cwd        string `json:"cwd"`
	Cols       uint16 `json:"cols"`
	Rows       uint16 `json:"rows"`
	Shell      string `json:"shell"`
}

func (s *RelayService) relayStreamOpen(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodPost {
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
		return
	}
	var req relayStreamOpenRequest
	if err := json.NewDecoder(http.MaxBytesReader(w, r.Body, 32*1024)).Decode(&req); err != nil {
		http.Error(w, "invalid request", http.StatusBadRequest)
		return
	}
	req.SessionID = strings.TrimSpace(req.SessionID)
	req.WorkerID = strings.TrimSpace(req.WorkerID)
	req.Kind = strings.TrimSpace(req.Kind)

	if req.Kind != "pty" && req.Kind != "port_forward" {
		http.Error(w, "unsupported relay kind", http.StatusBadRequest)
		return
	}
	if req.SessionID == "" {
		http.Error(w, "workspace session required", http.StatusForbidden)
		return
	}
	sess, err := s.store.GetSession(r.Context(), req.SessionID)
	if err != nil || sess == nil || sess.GetSummary().GetChatOnly() {
		http.Error(w, "workspace session required", http.StatusForbidden)
		return
	}
	if req.Kind == "port_forward" {
		if req.TargetPort == 0 {
			http.Error(w, "target_port must be > 0", http.StatusBadRequest)
			return
		}
		host := strings.TrimSpace(req.TargetHost)
		if host == "" {
			host = "127.0.0.1"
		}
		if host != "127.0.0.1" && host != "localhost" && host != "::1" {
			http.Error(w, "only loopback hosts are allowed for port forwarding", http.StatusForbidden)
			return
		}
		req.TargetHost = host
	}

	workerID := s.hub.ResolveRelayWorker(r.Context(), req.SessionID, req.WorkerID)
	if workerID == "" {
		http.Error(w, scheduler.ErrRelayWorkerOffline.Error(), http.StatusServiceUnavailable)
		return
	}

	streamID := uuid.NewString()
	openMsg := scheduler.RelayControlMsg{
		Op:         "open",
		StreamID:   streamID,
		Kind:       req.Kind,
		SessionID:  req.SessionID,
		TargetHost: req.TargetHost,
		TargetPort: req.TargetPort,
		Cwd:        req.Cwd,
		Cols:       req.Cols,
		Rows:       req.Rows,
		Shell:      req.Shell,
	}

	st, ack, err := s.hub.OpenRelayStream(r.Context(), workerID, openMsg)
	if err != nil {
		status := http.StatusBadGateway
		if errors.Is(err, scheduler.ErrRelayWorkerOffline) {
			status = http.StatusServiceUnavailable
		} else if errors.Is(err, scheduler.ErrRelayOpenTimeout) {
			status = http.StatusGatewayTimeout
		}
		http.Error(w, err.Error(), status)
		return
	}
	if !ack.Ok {
		msg := ack.Error
		if msg == "" {
			msg = "worker rejected relay stream"
		}
		http.Error(w, msg, http.StatusBadGateway)
		return
	}
	defer s.hub.CloseRelayStream(streamID, true)

	flusher, _ := w.(http.Flusher)
	w.Header().Set("Content-Type", "application/x-harness-relay")
	w.Header().Set("Cache-Control", "no-store")
	w.Header().Set("X-Accel-Buffering", "no")
	w.Header().Set("X-Harness-Relay-Stream-Id", streamID)
	w.Header().Set("X-Harness-Relay-Worker-Id", workerID)
	w.WriteHeader(http.StatusOK)

	ackBytes, _ := json.Marshal(ack)
	if err := writeRelayFrame(w, flusher, scheduler.RelayWireControlJSON, ackBytes); err != nil {
		return
	}

	keepalive := time.NewTicker(20 * time.Second)
	defer keepalive.Stop()

	for {
		select {
		case <-r.Context().Done():
			return
		case <-st.Done():
			// Drain any already-queued final control/data frames before returning.
			for {
				select {
				case f := <-st.DownCh:
					_ = writeRelayFrame(w, flusher, f.Type, f.Payload)
				default:
					return
				}
			}
		case f := <-st.DownCh:
			if err := writeRelayFrame(w, flusher, f.Type, f.Payload); err != nil {
				return
			}
		case <-keepalive.C:
			if err := writeRelayFrame(w, flusher, scheduler.RelayWireKeepalive, nil); err != nil {
				return
			}
		}
	}
}

func (s *RelayService) relayStreamSend(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodPost {
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
		return
	}
	streamID := strings.TrimSpace(r.Header.Get("X-Harness-Relay-Stream-Id"))
	op := strings.TrimSpace(r.Header.Get("X-Harness-Relay-Op"))
	if streamID == "" || op == "" {
		http.Error(w, "missing stream_id or op", http.StatusBadRequest)
		return
	}

	switch op {
	case "data":
		body, err := io.ReadAll(http.MaxBytesReader(w, r.Body, maxRelaySendBytes))
		if err != nil {
			http.Error(w, "invalid body", http.StatusBadRequest)
			return
		}
		if err := s.hub.SendRelayDataToWorker(streamID, body); err != nil {
			writeRelaySendErr(w, err)
			return
		}
	case "resize":
		cols, _ := strconv.Atoi(strings.TrimSpace(r.Header.Get("X-Harness-Relay-Cols")))
		rows, _ := strconv.Atoi(strings.TrimSpace(r.Header.Get("X-Harness-Relay-Rows")))
		if cols <= 0 {
			cols = 100
		}
		if rows <= 0 {
			rows = 28
		}
		if err := s.hub.SendRelayControlToWorker(streamID, scheduler.RelayControlMsg{
			Op:   "resize",
			Cols: uint16(cols),
			Rows: uint16(rows),
		}); err != nil {
			writeRelaySendErr(w, err)
			return
		}
	case "half_close":
		if err := s.hub.SendRelayControlToWorker(streamID, scheduler.RelayControlMsg{Op: "half_close"}); err != nil {
			writeRelaySendErr(w, err)
			return
		}
	case "close":
		s.hub.CloseRelayStream(streamID, true)
	default:
		http.Error(w, "unsupported relay op", http.StatusBadRequest)
		return
	}
	w.WriteHeader(http.StatusOK)
}

func (s *RelayService) relayWorkerStream(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodPost {
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
		return
	}
	if !s.checkWorkerAuth(w, r) {
		return
	}
	workerID := strings.TrimSpace(r.Header.Get("X-Harness-Worker-Id"))
	if workerID == "" {
		http.Error(w, "missing worker_id", http.StatusBadRequest)
		return
	}

	conn := s.hub.RegisterRelayWorker(workerID)
	defer s.hub.UnregisterRelayWorker(conn)

	flusher, _ := w.(http.Flusher)
	w.Header().Set("Content-Type", "application/x-harness-relay")
	w.Header().Set("Cache-Control", "no-store")
	w.Header().Set("X-Accel-Buffering", "no")
	w.WriteHeader(http.StatusOK)
	if err := writeRelayFrame(w, flusher, scheduler.RelayWireKeepalive, nil); err != nil {
		return
	}
	quicEnabled := isQuicDirectEnabled(r.Context(), s.store)
	if cfgBytes, err := json.Marshal(scheduler.RelayControlMsg{
		Op:                "quic_config",
		QuicDirectEnabled: &quicEnabled,
	}); err == nil {
		if err := writeRelayFrame(w, flusher, scheduler.RelayWireControlJSON, cfgBytes); err != nil {
			return
		}
	}

	keepalive := time.NewTicker(20 * time.Second)
	defer keepalive.Stop()

	for {
		select {
		case <-r.Context().Done():
			return
		case <-conn.Done():
			return
		case f := <-conn.SendCh:
			if err := writeRelayFrame(w, flusher, f.Type, f.Payload); err != nil {
				return
			}
		case <-keepalive.C:
			if err := writeRelayFrame(w, flusher, scheduler.RelayWireKeepalive, nil); err != nil {
				return
			}
		}
	}
}

func (s *RelayService) relayWorkerSend(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodPost {
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
		return
	}
	if !s.checkWorkerAuth(w, r) {
		return
	}
	workerID := strings.TrimSpace(r.Header.Get("X-Harness-Worker-Id"))
	streamID := strings.TrimSpace(r.Header.Get("X-Harness-Relay-Stream-Id"))
	op := strings.TrimSpace(r.Header.Get("X-Harness-Relay-Op"))
	if workerID == "" || streamID == "" || op == "" {
		http.Error(w, "missing relay headers", http.StatusBadRequest)
		return
	}
	body, err := io.ReadAll(http.MaxBytesReader(w, r.Body, maxRelaySendBytes))
	if err != nil {
		http.Error(w, "invalid body", http.StatusBadRequest)
		return
	}
	if err := s.hub.DeliverRelayFromWorker(workerID, streamID, op, body); err != nil {
		writeRelaySendErr(w, err)
		return
	}
	w.WriteHeader(http.StatusOK)
}

type transportConfigPayload struct {
	QuicDirectEnabled bool `json:"quic_direct_enabled"`
	Configured        bool `json:"configured"`
}

func (s *RelayService) transportConfig(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Cache-Control", "no-store")
	w.Header().Set("Content-Type", "application/json")
	switch r.Method {
	case http.MethodGet:
		enabled, configured := loadQuicDirectConfig(r.Context(), s.store)
		_ = json.NewEncoder(w).Encode(transportConfigPayload{
			QuicDirectEnabled: enabled,
			Configured:        configured,
		})
	case http.MethodPost, http.MethodPut:
		var req transportConfigPayload
		if err := json.NewDecoder(http.MaxBytesReader(w, r.Body, 8*1024)).Decode(&req); err != nil {
			http.Error(w, "invalid request", http.StatusBadRequest)
			return
		}
		val := "false"
		if req.QuicDirectEnabled {
			val = "true"
		}
		if err := s.store.SetMeta(r.Context(), transportQuicDirectMetaKey, val); err != nil {
			http.Error(w, "failed to persist transport config", http.StatusInternalServerError)
			return
		}
		enabled := req.QuicDirectEnabled
		if s.hub != nil {
			s.hub.BroadcastRelayControl(scheduler.RelayControlMsg{
				Op:                "quic_config",
				QuicDirectEnabled: &enabled,
			})
		}
		_ = json.NewEncoder(w).Encode(transportConfigPayload{
			QuicDirectEnabled: enabled,
			Configured:        true,
		})
	default:
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
	}
}

func writeRelaySendErr(w http.ResponseWriter, err error) {
	switch {
	case errors.Is(err, scheduler.ErrRelayStreamNotFound), errors.Is(err, scheduler.ErrRelayStreamClosed):
		http.Error(w, err.Error(), http.StatusGone)
	case errors.Is(err, scheduler.ErrRelayWorkerOffline):
		http.Error(w, err.Error(), http.StatusServiceUnavailable)
	default:
		http.Error(w, err.Error(), http.StatusBadGateway)
	}
}

func writeRelayFrame(w io.Writer, flusher http.Flusher, frameType byte, payload []byte) error {
	var hdr [5]byte
	hdr[0] = frameType
	binary.BigEndian.PutUint32(hdr[1:5], uint32(len(payload)))
	if _, err := w.Write(hdr[:]); err != nil {
		return err
	}
	if len(payload) > 0 {
		if _, err := w.Write(payload); err != nil {
			return err
		}
	}
	if flusher != nil {
		flusher.Flush()
	}
	return nil
}
