package artifacts

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"mime"
	"net/http"
	"os"
	"path/filepath"
	"regexp"
	"strings"
	"time"

	"github.com/google/uuid"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/bus"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

type Handler struct {
	dir          string
	maxSizeBytes int64
	ttl          time.Duration
	store        store.Store
	bus          *bus.EventBus
}

func NewHandler(dataDir string, st store.Store, eb *bus.EventBus) (*Handler, error) {
	dir := filepath.Join(dataDir, "artifacts")
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return nil, fmt.Errorf("create artifacts dir: %w", err)
	}
	return &Handler{
		dir:          dir,
		maxSizeBytes: 2 * 1024 * 1024 * 1024, // 2 GiB hard ceiling
		ttl:          7 * 24 * time.Hour,
		store:        st,
		bus:          eb,
	}, nil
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

	switch r.Method {
	case http.MethodPut, http.MethodPost:
		h.handleUpload(w, r, id)
	case http.MethodGet, http.MethodHead:
		if id == "" {
			q := r.URL.Query()
			session, run := q.Get("session_id"), q.Get("run_id")
			if session == "" && run == "" {
				http.Error(w, "session_id or run_id required", 400)
				return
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
		h.handleDownload(w, r, id)
	default:
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
	}
}

var safeID = regexp.MustCompile(`^[A-Za-z0-9_-][A-Za-z0-9._-]{0,127}$`)

func (h *Handler) handleUpload(w http.ResponseWriter, r *http.Request, id string) {
	if id == "" {
		id = uuid.NewString()
	}
	if !safeID.MatchString(id) {
		http.Error(w, "invalid artifact id", 400)
		return
	}
	runID := r.URL.Query().Get("run_id")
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
	limited := http.MaxBytesReader(w, r.Body, h.maxSizeBytes)
	written, copyErr := io.Copy(io.MultiWriter(f, hasher), limited)
	closeErr := f.Close()
	if copyErr != nil {
		_ = os.Remove(dstPath)
		var tooLarge *http.MaxBytesError
		if errors.As(copyErr, &tooLarge) {
			http.Error(w, "artifact exceeds quota", http.StatusRequestEntityTooLarge)
		} else {
			http.Error(w, "artifact upload interrupted", http.StatusInternalServerError)
		}
		return
	}
	if closeErr != nil {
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
		if errors.Is(err, store.ErrArtifactExists) {
			http.Error(w, err.Error(), http.StatusConflict)
			return
		}
		http.Error(w, "cannot save artifact metadata", http.StatusInternalServerError)
		return
	}

	w.Header().Set("Content-Type", "application/json")
	w.Header().Set("X-Harness-Artifact-Commit", "v1")
	_ = json.NewEncoder(w).Encode(meta)
}

func (h *Handler) handleDownload(w http.ResponseWriter, r *http.Request, id string) {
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
