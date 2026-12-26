package rpc

import (
	"encoding/json"
	"net/http"
	"strings"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/scheduler"
)

const directInfoPath = "/api/v1/direct/info"

type directInfoRequest struct {
	SessionID string `json:"session_id"`
	WorkerID  string `json:"worker_id"`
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
		_ = json.NewDecoder(http.MaxBytesReader(w, r.Body, 16*1024)).Decode(&req)
	}
	w.Header().Set("Content-Type", "application/json")
	if s.hub == nil {
		_ = json.NewEncoder(w).Encode(directInfoResponse{
			Available: false,
			Reason:    "调度中心未初始化",
		})
		return
	}
	direct := s.hub.ResolveQuicDirect(r.Context(), strings.TrimSpace(req.SessionID), strings.TrimSpace(req.WorkerID))
	workers := s.hub.ListQuicWorkers()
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
