package scheduler

import (
	"context"
	"crypto/hmac"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"sort"
	"strings"
	"time"
)

const DefaultQuicALPN = "harness-quic/1"

// QuicDirectInfo holds the direct-connect metadata advertised by an online Worker
// so native clients (macOS, etc.) can establish a certificate-pinned QUIC connection.
type QuicDirectInfo struct {
	WorkerID        string   `json:"worker_id"`
	Hostname        string   `json:"hostname"`
	OS              string   `json:"os"`
	Arch            string   `json:"arch"`
	Addrs           []string `json:"addrs"`
	CertSHA256      string   `json:"cert_sha256"`
	registrationKey string
	Token           string `json:"token,omitempty"`
	SessionID       string `json:"session_id,omitempty"`
	ExpiresAt       int64  `json:"expires_at,omitempty"`
	ALPN            string `json:"alpn"`
}

func (q *QuicDirectInfo) clone() *QuicDirectInfo {
	if q == nil {
		return nil
	}
	addrs := make([]string, len(q.Addrs))
	copy(addrs, q.Addrs)
	return &QuicDirectInfo{
		WorkerID:        q.WorkerID,
		Hostname:        q.Hostname,
		OS:              q.OS,
		Arch:            q.Arch,
		Addrs:           addrs,
		CertSHA256:      q.CertSHA256,
		registrationKey: q.registrationKey,
		ALPN:            q.ALPN,
	}
}

func parseQuicDirectInfo(workerID, hostname, osName, arch string, labels map[string]string) *QuicDirectInfo {
	rawAddrs := strings.TrimSpace(labels["quic_addrs"])
	certSHA := strings.TrimSpace(labels["quic_cert_sha256"])
	token := strings.TrimSpace(labels["quic_token"])
	if rawAddrs == "" || certSHA == "" || token == "" {
		return nil
	}
	var addrs []string
	seen := make(map[string]struct{})
	for _, part := range strings.Split(rawAddrs, ",") {
		addr := strings.TrimSpace(part)
		if addr == "" {
			continue
		}
		if _, dup := seen[addr]; dup {
			continue
		}
		seen[addr] = struct{}{}
		addrs = append(addrs, addr)
	}
	if len(addrs) == 0 {
		return nil
	}
	alpn := strings.TrimSpace(labels["quic_alpn"])
	if alpn == "" {
		alpn = DefaultQuicALPN
	}
	return &QuicDirectInfo{
		WorkerID:        workerID,
		Hostname:        hostname,
		OS:              osName,
		Arch:            arch,
		Addrs:           addrs,
		CertSHA256:      strings.ToLower(certSHA),
		registrationKey: token,
		ALPN:            alpn,
	}
}

// ResolveQuicDirect resolves the best online QUIC-capable worker for the requested
// workerID or sessionID, falling back to any online QUIC-capable worker.
func (h *Hub) ResolveQuicDirect(ctx context.Context, sessionID, workerID string) *QuicDirectInfo {
	workerID = strings.TrimSpace(workerID)
	sessionID = strings.TrimSpace(sessionID)

	if workerID != "" {
		if info := h.quicInfoForWorker(workerID); info != nil {
			return info
		}
		return nil
	}

	if sessionID != "" {
		if resolved := h.resolveBrowserWorker(ctx, sessionID); resolved != "" {
			if info := h.quicInfoForWorker(resolved); info != nil {
				return info
			}
		}
	}

	// Fallback: pick the least-loaded online non-oneshot worker advertising QUIC.
	h.mu.Lock()
	defer h.mu.Unlock()
	var best *WorkerConn
	bestRatio := 2.0
	for _, w := range h.workers {
		if w.Quic == nil || w.OneshotRunID != "" || !h.workerOnline(w) {
			continue
		}
		w.mu.Lock()
		ratio := float64(len(w.activeRuns)) / float64(max(w.MaxConc, 1))
		w.mu.Unlock()
		if best == nil || ratio < bestRatio || (ratio == bestRatio && w.WorkerID < best.WorkerID) {
			best = w
			bestRatio = ratio
		}
	}
	if best == nil {
		return nil
	}
	return best.Quic.clone()
}

// ListQuicWorkers returns all online workers advertising QUIC direct-connect support.
func (h *Hub) ListQuicWorkers() []*QuicDirectInfo {
	h.mu.Lock()
	defer h.mu.Unlock()
	out := make([]*QuicDirectInfo, 0, len(h.workers))
	for _, w := range h.workers {
		if w.Quic == nil || !h.workerOnline(w) {
			continue
		}
		info := w.Quic.clone()
		info.registrationKey = ""
		out = append(out, info)
	}
	sort.Slice(out, func(i, j int) bool {
		return out[i].WorkerID < out[j].WorkerID
	})
	return out
}

func (h *Hub) quicInfoForWorker(workerID string) *QuicDirectInfo {
	h.mu.Lock()
	w := h.workers[workerID]
	h.mu.Unlock()
	if w == nil || w.Quic == nil || !h.workerOnline(w) {
		return nil
	}
	return w.Quic.clone()
}

// Sign the exact serialized bytes. The registration secret never crosses the client boundary.
func (q *QuicDirectInfo) IssueTicket(sessionID, capability string, now time.Time) bool {
	switch capability {
	case "browser", "artifact", "pty", "port_forward":
	default:
		return false
	}
	if sessionID == "" || q.registrationKey == "" {
		return false
	}
	q.SessionID = sessionID
	q.ExpiresAt = now.Unix() + 60
	claims, _ := json.Marshal(struct {
		WorkerID   string `json:"worker_id"`
		SessionID  string `json:"session_id"`
		Capability string `json:"capability"`
		ExpiresAt  int64  `json:"expires_at"`
	}{q.WorkerID, sessionID, capability, q.ExpiresAt})
	mac := hmac.New(sha256.New, []byte(q.registrationKey))
	mac.Write(claims)
	q.Token = hex.EncodeToString(claims) + "." + hex.EncodeToString(mac.Sum(nil))
	q.registrationKey = ""
	return true
}
