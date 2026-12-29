package rpc

import (
	"encoding/json"
	"net/http"
	"strings"
	"time"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/scheduler"
)

const directInfoPath = "/api/v1/direct/info"

type directInfoRequest struct {
	Capability string `json:"capability"`
	SessionID  string `json:"session_id"`
	WorkerID   string `json:"worker_id"`
}

type directInfoResponse struct {
	Available bool                        `json:"available"`
	Reason    string                      `json:"reason,omitempty"`
	Direct    *scheduler.QuicDirectInfo   `json:"direct,omitempty"`
	Workers   []*scheduler.QuicDirectInfo `json:"workers,omitempty"`
}

// directInfo returns QUIC direct-connect signaling details (UDP endpoints, pinned
// certificate SHA-256, and ephemeral session token) for an online Worker.
func (s *CatalogService) directInfo(w http.ResponseWriter, r *http.Request) {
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
	_ = json.NewEncoder(w).Encode(directInfoResponse{
		Available: true,
		Direct:    direct,
		Workers:   workers,
	})
}
