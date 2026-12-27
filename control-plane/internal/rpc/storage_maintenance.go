package rpc

import (
	"encoding/json"
	"errors"
	"io"
	"net/http"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
)

const (
	storageStatsPath   = "/api/v1/storage/stats"
	storageCleanupPath = "/api/v1/storage/cleanup"
)

func (s *CatalogService) storageStats(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodGet && r.Method != http.MethodPost {
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
		return
	}
	stats, err := s.store.StorageStats(r.Context())
	if err != nil {
		writeJSONError(w, http.StatusInternalServerError, "internal", err.Error())
		return
	}
	w.Header().Set("Content-Type", "application/json")
	w.Header().Set("Cache-Control", "no-store")
	_ = json.NewEncoder(w).Encode(stats)
}

type storageCleanupRequest struct {
	CleanFinishedRunEvents *bool `json:"clean_finished_run_events"`
	CleanOrphanBlobs       *bool `json:"clean_orphan_blobs"`
	CleanExpiredArtifacts  *bool `json:"clean_expired_artifacts"`
	CleanAllCheckpoints    *bool `json:"clean_all_checkpoints"`
	Vacuum                 *bool `json:"vacuum"`
	GraceSeconds           int64 `json:"grace_seconds,omitempty"`
}

func (s *CatalogService) storageCleanup(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodPost {
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
		return
	}
	var req storageCleanupRequest
	if r.Body != nil {
		defer r.Body.Close()
		dec := json.NewDecoder(io.LimitReader(r.Body, 1<<20))
		if err := dec.Decode(&req); err != nil && !errors.Is(err, io.EOF) {
			writeJSONError(w, http.StatusBadRequest, "invalid_argument", "无效的清理参数: "+err.Error())
			return
		}
	}
	var opts store.StorageCleanupOptions
	opts.GraceSeconds = req.GraceSeconds
	// Item 20: distinguish omitted fields / {} (apply safe defaults) from explicit all-false (no-op).
	if req.CleanFinishedRunEvents == nil &&
		req.CleanOrphanBlobs == nil &&
		req.CleanExpiredArtifacts == nil &&
		req.CleanAllCheckpoints == nil &&
		req.Vacuum == nil {
		opts = store.StorageCleanupOptions{
			CleanFinishedRunEvents: true,
			CleanOrphanBlobs:       true,
			CleanExpiredArtifacts:  true,
			Vacuum:                 true,
			GraceSeconds:           req.GraceSeconds,
		}
	} else {
		if req.CleanFinishedRunEvents != nil {
			opts.CleanFinishedRunEvents = *req.CleanFinishedRunEvents
		}
		if req.CleanOrphanBlobs != nil {
			opts.CleanOrphanBlobs = *req.CleanOrphanBlobs
		}
		if req.CleanExpiredArtifacts != nil {
			opts.CleanExpiredArtifacts = *req.CleanExpiredArtifacts
		}
		if req.CleanAllCheckpoints != nil {
			opts.CleanAllCheckpoints = *req.CleanAllCheckpoints
		}
		if req.Vacuum != nil {
			opts.Vacuum = *req.Vacuum
		}
	}

	result, err := s.store.CleanupStorage(r.Context(), opts)
	if err != nil {
		writeJSONError(w, http.StatusInternalServerError, "internal", err.Error())
		return
	}
	w.Header().Set("Content-Type", "application/json")
	w.Header().Set("Cache-Control", "no-store")
	_ = json.NewEncoder(w).Encode(result)
}

func writeJSONError(w http.ResponseWriter, status int, code, message string) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(map[string]string{
		"code":    code,
		"message": message,
	})
}
