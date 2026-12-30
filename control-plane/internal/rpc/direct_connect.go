package rpc

import (
	"encoding/json"
	"net"
	"net/http"
	"strings"
	"time"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/scheduler"
)

const (
	directInfoPath  = "/api/v1/direct/info"
	directPunchPath = "/api/v1/direct/punch"
)

type directInfoRequest struct {
	Capability  string   `json:"capability"`
	SessionID   string   `json:"session_id"`
	WorkerID    string   `json:"worker_id"`
	ClientAddrs []string `json:"client_addrs,omitempty"`
}

type directInfoResponse struct {
	Available  bool                        `json:"available"`
	Reason     string                      `json:"reason,omitempty"`
	NatPunched bool                        `json:"nat_punched,omitempty"`
	Direct     *scheduler.QuicDirectInfo   `json:"direct,omitempty"`
	Workers    []*scheduler.QuicDirectInfo `json:"workers,omitempty"`
}

// directInfo returns QUIC direct-connect signaling details (UDP endpoints, pinned
// certificate SHA-256, and ephemeral session token) for an online Worker.
func (s *CatalogService) directInfo(w http.ResponseWriter, r *http.Request) {
	s.handleDirectSignaling(w, r, false)
}

// directPunch coordinates UDP NAT hole punching between the client and the target
// Worker via the Worker's reverse relay control channel, then returns fresh UDP
// endpoints (including STUN reflexive address) and an ephemeral QUIC ticket.
func (s *CatalogService) directPunch(w http.ResponseWriter, r *http.Request) {
	s.handleDirectSignaling(w, r, true)
}

func (s *CatalogService) handleDirectSignaling(w http.ResponseWriter, r *http.Request, preferPunch bool) {
	if r.Method != http.MethodPost {
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
		return
	}
	var req directInfoRequest
	if r.Body != nil {
		if err := json.NewDecoder(http.MaxBytesReader(w, r.Body, 16*1024)).Decode(&req); err != nil {
			http.Error(w, "invalid request", 400)
			return
		}
	}
	w.Header().Set("Cache-Control", "no-store")
	w.Header().Set("Content-Type", "application/json")
	if !isQuicDirectEnabled(r.Context(), s.store) {
		_ = json.NewEncoder(w).Encode(directInfoResponse{
			Available: false,
			Reason:    "QUIC 直连未开启（可在控制层设置中在线启用）",
		})
		return
	}
	if s.hub == nil {
		_ = json.NewEncoder(w).Encode(directInfoResponse{
			Available: false,
			Reason:    "调度中心未初始化",
		})
		return
	}
	req.SessionID = strings.TrimSpace(req.SessionID)
	if req.Capability != "" {
		sess, err := s.store.GetSession(r.Context(), req.SessionID)
		if err != nil || sess == nil || sess.GetSummary().GetChatOnly() {
			http.Error(w, "workspace session required", http.StatusForbidden)
			return
		}
	}
	direct := s.hub.ResolveQuicDirect(r.Context(), strings.TrimSpace(req.SessionID), strings.TrimSpace(req.WorkerID))
	workers := s.hub.ListQuicWorkers()
	if direct != nil && req.Capability != "" && !direct.IssueTicket(req.SessionID, req.Capability, time.Now()) {
		http.Error(w, "unsupported direct capability", http.StatusBadRequest)
		return
	}
	if direct == nil {
		reason := "当前没有支持 QUIC 直连的在线工作节点"
		if strings.TrimSpace(req.WorkerID) != "" {
			reason = "指定工作节点离线或未启用 QUIC 直连"
		}
		_ = json.NewEncoder(w).Encode(directInfoResponse{
			Available: false,
			Reason:    reason,
			Workers:   workers,
		})
		return
	}

	clientAddrs := augmentClientPublicAddr(r, sanitizeDirectAddrs(req.ClientAddrs))
	natPunched := false
	if preferPunch || len(clientAddrs) > 0 {
		if workerAddrs, err := s.hub.RequestNatPunch(r.Context(), direct.WorkerID, clientAddrs); err == nil {
			natPunched = true
			if merged := mergeDirectAddrs(workerAddrs, direct.Addrs); len(merged) > 0 {
				direct.Addrs = merged
			}
		}
	}

	_ = json.NewEncoder(w).Encode(directInfoResponse{
		Available:  true,
		NatPunched: natPunched,
		Direct:     direct,
		Workers:    workers,
	})
}

func sanitizeDirectAddrs(addrs []string) []string {
	if len(addrs) == 0 {
		return nil
	}
	seen := make(map[string]struct{}, len(addrs))
	out := make([]string, 0, min(len(addrs), 8))
	for _, raw := range addrs {
		a := strings.TrimSpace(raw)
		if a == "" || len(a) > 96 {
			continue
		}
		if _, dup := seen[a]; dup {
			continue
		}
		seen[a] = struct{}{}
		out = append(out, a)
		if len(out) >= 8 {
			break
		}
	}
	return out
}

func mergeDirectAddrs(primary, fallback []string) []string {
	seen := make(map[string]struct{}, len(primary)+len(fallback))
	out := make([]string, 0, len(primary)+len(fallback))
	for _, group := range [][]string{primary, fallback} {
		for _, raw := range group {
			a := strings.TrimSpace(raw)
			if a == "" {
				continue
			}
			if _, dup := seen[a]; dup {
				continue
			}
			seen[a] = struct{}{}
			out = append(out, a)
		}
	}
	return out
}

// augmentClientPublicAddr adds `<observedClientPublicIP>:<reportedLocalPort>` as a
// fallback punch candidate when STUN UDP discovery failed on the client network
// (leaving only private LAN candidates), rescuing port-preserving NATs.
func augmentClientPublicAddr(r *http.Request, clientAddrs []string) []string {
	if len(clientAddrs) == 0 {
		return clientAddrs
	}
	var fallbackPort string
	for _, addr := range clientAddrs {
		host, port, err := net.SplitHostPort(addr)
		if err != nil || port == "" || port == "0" {
			continue
		}
		if ip := net.ParseIP(host); ip != nil && !ip.IsLoopback() && !ip.IsPrivate() && !ip.IsLinkLocalUnicast() {
			// Client already discovered a public STUN reflexive endpoint.
			return clientAddrs
		}
		if fallbackPort == "" {
			fallbackPort = port
		}
	}
	if fallbackPort == "" {
		return clientAddrs
	}
	observedIP := extractObservedClientIPv4(r)
	if observedIP == "" {
		return clientAddrs
	}
	candidate := net.JoinHostPort(observedIP, fallbackPort)
	return mergeDirectAddrs([]string{candidate}, clientAddrs)
}

func extractObservedClientIPv4(r *http.Request) string {
	candidates := []string{
		strings.TrimSpace(r.Header.Get("Fly-Client-IP")),
	}
	if xff := r.Header.Get("X-Forwarded-For"); xff != "" {
		for _, part := range strings.Split(xff, ",") {
			candidates = append(candidates, strings.TrimSpace(part))
		}
	}
	if host, _, err := net.SplitHostPort(strings.TrimSpace(r.RemoteAddr)); err == nil {
		candidates = append(candidates, host)
	} else {
		candidates = append(candidates, strings.TrimSpace(r.RemoteAddr))
	}
	for _, raw := range candidates {
		if raw == "" {
			continue
		}
		ip := net.ParseIP(raw)
		if ip == nil {
			continue
		}
		v4 := ip.To4()
		if v4 == nil || v4.IsLoopback() || v4.IsPrivate() || v4.IsLinkLocalUnicast() || v4.IsUnspecified() {
			continue
		}
		return v4.String()
	}
	return ""
}
