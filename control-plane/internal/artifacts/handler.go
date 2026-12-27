package artifacts

import (
	"context"
	"crypto/hmac"
	"crypto/rand"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"mime"
	"net"
	"net/http"
	"os"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
	"time"

	"github.com/google/uuid"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/bus"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

const artifactTokenTTL = 24 * time.Hour

type Handler struct {
	dir          string
	maxSizeBytes int64
	ttl          time.Duration
	store        store.Store
	bus          *bus.EventBus
	tokenKey     []byte
}

func loadOrCreateTokenKey(dataDir string) ([]byte, error) {
	keyPath := filepath.Join(dataDir, "artifacts_token.key")
	if raw, err := os.ReadFile(keyPath); err == nil && len(raw) == 32 {
		return raw, nil
	}
	key := make([]byte, 32)
	if _, err := rand.Read(key); err != nil {
		return nil, fmt.Errorf("generate artifact token key: %w", err)
	}
	_ = os.WriteFile(keyPath, key, 0o600)
	return key, nil
}

func NewHandler(dataDir string, st store.Store, eb *bus.EventBus) (*Handler, error) {
	dir := filepath.Join(dataDir, "artifacts")
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return nil, fmt.Errorf("create artifacts dir: %w", err)
	}
	key, err := loadOrCreateTokenKey(dataDir)
	if err != nil {
		return nil, err
	}
	return &Handler{
		dir:          dir,
		maxSizeBytes: store.HardArtifactLimit,
		ttl:          store.ArtifactTTL,
		store:        st,
		bus:          eb,
		tokenKey:     key,
	}, nil
}

// MintToken returns an HMAC-SHA256 signed bearer token scoped to (sessionID, runID).
func (h *Handler) MintToken(sessionID, runID string) string {
	exp := time.Now().Add(artifactTokenTTL).Unix()
	payload := fmt.Sprintf("art-v1|%s|%s|%d", sessionID, runID, exp)
	mac := hmac.New(sha256.New, h.tokenKey)
	_, _ = mac.Write([]byte(payload))
	return payload + "|" + hex.EncodeToString(mac.Sum(nil))
}

// VerifyToken validates an HMAC-SHA256 signed artifact bearer token and returns its (sessionID, runID).
func (h *Handler) VerifyToken(token string) (sessionID, runID string, ok bool) {
	parts := strings.Split(token, "|")
	if len(parts) != 5 || parts[0] != "art-v1" {
		return "", "", false
	}
	exp, err := strconv.ParseInt(parts[3], 10, 64)
	if err != nil || exp <= time.Now().Unix() {
		return "", "", false
	}
	provided, err := hex.DecodeString(parts[4])
	if err != nil {
		return "", "", false
	}
	payload := strings.Join(parts[:4], "|")
	mac := hmac.New(sha256.New, h.tokenKey)
	_, _ = mac.Write([]byte(payload))
	if !hmac.Equal(mac.Sum(nil), provided) {
		return "", "", false
	}
	return parts[1], parts[2], true
}

func extractBearerToken(r *http.Request) (string, bool) {
	auth := strings.TrimSpace(r.Header.Get("Authorization"))
	if auth == "" {
		return "", false
	}
	const prefix = "Bearer "
	if len(auth) <= len(prefix) || !strings.EqualFold(auth[:len(prefix)], prefix) {
		return "", true
	}
	return strings.TrimSpace(auth[len(prefix):]), true
}

func isLoopbackRemote(remoteAddr string) bool {
	host, _, err := net.SplitHostPort(remoteAddr)
	if err != nil {
		host = strings.Trim(remoteAddr, "[]")
	}
	ip := net.ParseIP(host)
	return ip != nil && ip.IsLoopback()
}

func (h *Handler) StartJanitor(ctx context.Context) {
	ticker := time.NewTicker(10 * time.Minute)
	go func() {
		defer ticker.Stop()
		for {
			select {
			case <-ctx.Done():
				return
			case <-ticker.C:
				paths, err := h.store.DeleteExpiredArtifacts(ctx, time.Now().UnixMilli())
				if err == nil {
					for _, p := range paths {
						_ = os.Remove(p)
					}
				}
			}
		}
	}()
}

// ServeHTTP handles PUT/POST /api/v1/artifacts/{id} and GET /api/v1/artifacts/{id}.
func (h *Handler) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	id := strings.TrimPrefix(r.URL.Path, "/api/v1/artifacts")
	id = strings.Trim(id, "/")

	tokStr, hasAuth := extractBearerToken(r)
	var tokSession, tokRun string
	var tokValid bool
	if hasAuth {
		tokSession, tokRun, tokValid = h.VerifyToken(tokStr)
		if !tokValid {
			http.Error(w, "unauthorized", http.StatusUnauthorized)
			return
		}
	}

	switch r.Method {
	case http.MethodPut, http.MethodPost:
		if !tokValid {
			http.Error(w, "unauthorized", http.StatusUnauthorized)
			return
		}
		h.handleUpload(w, r, id, tokRun)
	case http.MethodPatch:
		if !tokValid && !isLoopbackRemote(r.RemoteAddr) {
			http.Error(w, "unauthorized", http.StatusUnauthorized)
			return
		}
		expected, err := strconv.ParseInt(r.URL.Query().Get("expires_at_unix_ms"), 10, 64)
		run := r.URL.Query().Get("run_id")
		if err != nil || expected <= 0 || !safeID.MatchString(id) || run == "" {
			http.Error(w, "invalid retention request", 400)
			return
		}
		if tokValid && tokRun != "" && run != tokRun {
			http.Error(w, "forbidden: run_id mismatch", http.StatusForbidden)
			return
		}
		meta, err := h.store.ExtendArtifact(r.Context(), id, run, expected)
		if errors.Is(err, store.ErrNotFound) {
			http.Error(w, "artifact expired or unavailable", 410)
			return
		}
		if errors.Is(err, store.ErrRetentionConflict) {
			http.Error(w, err.Error(), 409)
			return
		}
		if err != nil {
			http.Error(w, "cannot extend retention", 500)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(meta)
	case http.MethodGet, http.MethodHead:
		if !tokValid && !isLoopbackRemote(r.RemoteAddr) {
			http.Error(w, "unauthorized", http.StatusUnauthorized)
			return
		}
		if id == "" {
			q := r.URL.Query()
			session, run := q.Get("session_id"), q.Get("run_id")
			if session == "" && run == "" {
				http.Error(w, "session_id or run_id required", 400)
				return
			}
			if tokValid {
				sessionMatch := session != "" && tokSession != "" && session == tokSession
				runMatch := run != "" && tokRun != "" && run == tokRun
				if !sessionMatch && !runMatch {
					http.Error(w, "forbidden: scope mismatch", http.StatusForbidden)
					return
				}
			}
			list, err := h.store.ListArtifacts(r.Context(), session, run)
			if err != nil {
				http.Error(w, err.Error(), 500)
				return
			}
			w.Header().Set("Content-Type", "application/json")
			w.Header().Set("Cache-Control", "no-store")
			_ = json.NewEncoder(w).Encode(list)
			return
		}
		h.handleDownload(w, r, id, tokValid, tokSession, tokRun)
	default:
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
	}
}

var safeID = regexp.MustCompile(`^[A-Za-z0-9_-][A-Za-z0-9._-]{0,127}$`)

func (h *Handler) handleUpload(w http.ResponseWriter, r *http.Request, id, tokRun string) {
	if id == "" {
		id = uuid.NewString()
	}
	if !safeID.MatchString(id) {
		http.Error(w, "invalid artifact id", 400)
		return
	}
	runID := r.URL.Query().Get("run_id")
	if runID == "" {
		runID = tokRun
	}
	if tokRun != "" && runID != tokRun {
		http.Error(w, "forbidden: run_id mismatch", http.StatusForbidden)
		return
	}
	limit, err := h.store.ArtifactLimit(r.Context(), runID)
	if err != nil {
		http.Error(w, "cannot determine artifact limit", 500)
		return
	}
	limit = min(limit, h.maxSizeBytes)
	tooLarge := func() {
		http.Error(w, fmt.Sprintf("产物超过上限 %d 字节", limit), http.StatusRequestEntityTooLarge)
	}
	if r.ContentLength > limit {
		tooLarge()
		return
	}
	filename := r.URL.Query().Get("filename")
	if filename == "" {
		filename = id
	}
	if !fs.ValidPath(filename) || filename == "." || len(filename) > 4096 || strings.ContainsAny(filename, "\\\r\n\x00") {
		http.Error(w, "invalid artifact filename", 400)
		return
	}
	mimeType := r.URL.Query().Get("mime_type")
	if mimeType == "" {
		mimeType = r.Header.Get("Content-Type")
	}
	if mimeType == "" {
		mimeType = "application/octet-stream"
	}

	// Unique storage names keep concurrent uploads and expiry cleanup
	// independent of the client-visible immutable artifact ID.
	f, err := os.CreateTemp(h.dir, "blob-")
	if err != nil {
		http.Error(w, fmt.Sprintf("open artifact file: %v", err), http.StatusInternalServerError)
		return
	}

	dstPath := f.Name()
	hasher := sha256.New()
	limited := http.MaxBytesReader(w, r.Body, limit)
	written, copyErr := io.Copy(io.MultiWriter(f, hasher), limited)
	closeErr := f.Close()
	if copyErr != nil {
		_ = os.Remove(dstPath)
		var maxError *http.MaxBytesError
		if errors.As(copyErr, &maxError) {
			tooLarge()
		} else {
			http.Error(w, "artifact upload interrupted", http.StatusInternalServerError)
		}
		return
	}
	if closeErr != nil || (r.ContentLength >= 0 && written != r.ContentLength) {
		_ = os.Remove(dstPath)
		http.Error(w, "cannot finalize artifact", http.StatusInternalServerError)
		return
	}
	now := time.Now()
	meta := &v1.ArtifactMeta{
		Id:              id,
		RunId:           runID,
		Filename:        filename,
		MimeType:        mimeType,
		SizeBytes:       written,
		Sha256:          hex.EncodeToString(hasher.Sum(nil)),
		DownloadUrl:     "/api/v1/artifacts/" + id,
		ExpiresAtUnixMs: now.Add(h.ttl).UnixMilli(),
	}
	if err := h.store.SaveArtifact(r.Context(), meta, dstPath); err != nil {
		_ = os.Remove(dstPath)
		if !errors.Is(err, store.ErrArtifactExists) {
			http.Error(w, "cannot save artifact metadata", http.StatusInternalServerError)
			return
		}
		// A lost HTTP response may cause an identical retry. Never replace
		// bytes or renew the original expiry on retry.
		old, err := h.store.GetArtifact(r.Context(), id)
		if err != nil || r.Method != http.MethodPut || old.Meta.RunId != runID || old.Meta.Filename != filename ||
			old.Meta.MimeType != mimeType || old.Meta.SizeBytes != written || old.Meta.Sha256 != meta.Sha256 || old.Meta.ExpiresAtUnixMs <= now.UnixMilli() {
			http.Error(w, store.ErrArtifactExists.Error(), http.StatusConflict)
			return
		}
		meta = old.Meta
	}

	w.Header().Set("Content-Type", "application/json")
	w.Header().Set("X-Harness-Artifact-Commit", "v1")
	_ = json.NewEncoder(w).Encode(meta)
}

func (h *Handler) handleDownload(w http.ResponseWriter, r *http.Request, id string, tokValid bool, tokSession, tokRun string) {
	if !safeID.MatchString(id) {
		http.Error(w, "invalid artifact id", http.StatusBadRequest)
		return
	}
	art, err := h.store.GetArtifact(r.Context(), filepath.Base(id))
	if errors.Is(err, store.ErrNotFound) {
		http.NotFound(w, r)
		return
	}
	if err != nil {
		http.Error(w, err.Error(), http.StatusInternalServerError)
		return
	}
	if tokValid {
		authorized := tokRun != "" && art.Meta.RunId == tokRun
		if !authorized && tokSession != "" {
			if list, lerr := h.store.ListArtifacts(r.Context(), tokSession, ""); lerr == nil {
				for _, item := range list {
					if item.Id == art.Meta.Id {
						authorized = true
						break
					}
				}
			}
		}
		if !authorized {
			http.Error(w, "forbidden: artifact out of scope", http.StatusForbidden)
			return
		}
	}
	if art.Meta.ExpiresAtUnixMs > 0 && art.Meta.ExpiresAtUnixMs <= time.Now().UnixMilli() {
		http.Error(w, "artifact expired", http.StatusGone)
		return
	}
	f, err := os.Open(art.StoragePath)
	if err != nil {
		http.NotFound(w, r)
		return
	}
	defer f.Close()
	stat, err := f.Stat()
	if err != nil {
		http.Error(w, err.Error(), http.StatusInternalServerError)
		return
	}

	if art.Meta.MimeType != "" {
		w.Header().Set("Content-Type", art.Meta.MimeType)
	}
	if art.Meta.Filename != "" {
		w.Header().Set("Content-Disposition", mime.FormatMediaType("attachment", map[string]string{"filename": filepath.Base(art.Meta.Filename)}))
	}
	w.Header().Set("ETag", `"`+art.Meta.Sha256+`"`)
	w.Header().Set("Cache-Control", "private, no-store")
	http.ServeContent(w, r, art.Meta.Filename, stat.ModTime(), f)
}
