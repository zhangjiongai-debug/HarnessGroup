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

func (s *CatalogService) storageCleanup(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodPost {
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
		return
	}
	var opts store.StorageCleanupOptions
	if r.Body != nil {
		defer r.Body.Close()
		dec := json.NewDecoder(io.LimitReader(r.Body, 1<<20))
		if err := dec.Decode(&opts); err != nil && !errors.Is(err, io.EOF) {
			writeJSONError(w, http.StatusBadRequest, "invalid_argument", "无效的清理参数: "+err.Error())
			return
		}
	}
	// If caller sent an empty JSON object {}, apply safe defaults.
	if !opts.CleanFinishedRunEvents && !opts.CleanOrphanBlobs && !opts.CleanExpiredArtifacts && !opts.CleanAllCheckpoints && !opts.Vacuum {
		opts = store.StorageCleanupOptions{
			CleanFinishedRunEvents: true,
			CleanOrphanBlobs:       true,
			CleanExpiredArtifacts:  true,
			Vacuum:                 true,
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
