package rpc

import (
	"encoding/hex"
	"encoding/json"
	"errors"
	"net/http"
	"strings"
	"time"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

// Keys are SHA-256 digests of user-entered IDs, not authentication credentials.
// Omitting position reads the current bookmark without touching its timestamp.
func (c *CatalogService) clientPosition(w http.ResponseWriter, r *http.Request) {
	var req struct {
		UserKey  string                `json:"userKey"`
		Position *store.ClientPosition `json:"position"`
	}
	user, ok := decodeClientRequest(w, r, &req, &req.UserKey)
	if !ok {
		return
	}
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

func decodeClientRequest(w http.ResponseWriter, r *http.Request, req any, userKey *string) (string, bool) {
	if err := json.NewDecoder(http.MaxBytesReader(w, r.Body, 4096)).Decode(req); err != nil {
		http.Error(w, "invalid request", http.StatusBadRequest)
		return "", false
	}
	key, err := hex.DecodeString(*userKey)
	if err != nil || len(key) != 32 {
		http.Error(w, "invalid user key", http.StatusBadRequest)
		return "", false
	}
	user := hex.EncodeToString(key)
	w.Header().Set("Cache-Control", "no-store")
	return user, true
}

// Reading a session's preferences never changes which conversation opens at startup.
func (c *CatalogService) clientSessionPreferences(w http.ResponseWriter, r *http.Request) {
	var req struct {
		UserKey     string                          `json:"userKey"`
		SessionID   string                          `json:"sessionId"`
		Preferences *store.ClientSessionPreferences `json:"preferences"`
	}
	user, ok := decodeClientRequest(w, r, &req, &req.UserKey)
	if !ok {
		return
	}
	if req.SessionID == "" {
		http.Error(w, "missing session", http.StatusBadRequest)
		return
	}
	if p := req.Preferences; p != nil {
		_, validEffort := v1.ReasoningEffort_value[p.ReasoningEffort]
		if effort, ok := strings.CutPrefix(p.ReasoningEffort, "provider:"); ok {
			validEffort = len(effort) <= 128 && strings.TrimSpace(effort) != ""
		}
		mode := v1.PermissionMode_value[p.PermissionMode]
		if p.UpdatedAtMS <= 0 || p.UpdatedAtMS > time.Now().Add(time.Minute).UnixMilli() ||
			!validEffort || (p.PermissionMode != "" && mode == 0) {
			http.Error(w, "invalid preferences", http.StatusBadRequest)
			return
		}
		err := c.store.SaveClientSessionPreferences(r.Context(), user, req.SessionID, *p)
		if errors.Is(err, store.ErrNotFound) {
			http.Error(w, "stale preferences", http.StatusConflict)
			return
		}
		if err != nil {
			http.Error(w, "cannot save preferences", http.StatusInternalServerError)
			return
		}
		w.WriteHeader(http.StatusNoContent)
		return
	}
	p, err := c.store.ClientSessionPreferences(r.Context(), user, req.SessionID)
	if err != nil {
		http.Error(w, "cannot read preferences", http.StatusInternalServerError)
		return
	}
	w.Header().Set("Content-Type", "application/json")
	json.NewEncoder(w).Encode(map[string]any{"preferences": p})
}
