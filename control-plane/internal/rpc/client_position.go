package rpc

import (
	"encoding/hex"
	"encoding/json"
	"errors"
	"net/http"
	"time"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
)

// Keys are SHA-256 digests of user-entered IDs, not authentication credentials.
// Omitting position reads the current bookmark without touching its timestamp.
func (c *CatalogService) clientPosition(w http.ResponseWriter, r *http.Request) {
	var req struct {
		UserKey  string                `json:"userKey"`
		Position *store.ClientPosition `json:"position"`
	}
	if err := json.NewDecoder(http.MaxBytesReader(w, r.Body, 4096)).Decode(&req); err != nil {
		http.Error(w, "invalid request", http.StatusBadRequest)
		return
	}
	key, err := hex.DecodeString(req.UserKey)
	if err != nil || len(key) != 32 {
		http.Error(w, "invalid user key", http.StatusBadRequest)
		return
	}
	user := hex.EncodeToString(key)
	w.Header().Set("Cache-Control", "no-store")
	if p := req.Position; p != nil {
		if p.SessionID == "" || p.ProjectID == "" || p.OpenedAtMS <= 0 || p.OpenedAtMS > time.Now().Add(time.Minute).UnixMilli() {
			http.Error(w, "invalid position", http.StatusBadRequest)
			return
		}
		err := c.store.SaveClientPosition(r.Context(), user, *p)
		if errors.Is(err, store.ErrNotFound) {
			http.Error(w, "stale position", http.StatusConflict)
			return
		}
		if err != nil {
			http.Error(w, "cannot save position", http.StatusInternalServerError)
			return
		}
		w.WriteHeader(http.StatusNoContent)
		return
	}
	p, err := c.store.ClientPosition(r.Context(), user)
	if err != nil {
		http.Error(w, "cannot read position", http.StatusInternalServerError)
		return
	}
	w.Header().Set("Content-Type", "application/json")
	json.NewEncoder(w).Encode(map[string]any{"position": p})
}
