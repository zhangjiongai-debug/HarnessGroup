package artifacts

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"os"
	"path/filepath"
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
		h.handleDownload(w, r, id)
	default:
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
	}
}

func (h *Handler) handleUpload(w http.ResponseWriter, r *http.Request, id string) {
	if id == "" {
		id = uuid.NewString()
	}
	// Prevent path traversal
	id = filepath.Base(id)
	runID := r.URL.Query().Get("run_id")
	filename := r.URL.Query().Get("filename")
	if filename == "" {
		filename = id
	}
	mimeType := r.URL.Query().Get("mime_type")
	if mimeType == "" {
		mimeType = r.Header.Get("Content-Type")
	}
	if mimeType == "" {
		mimeType = "application/octet-stream"
	}

	tmpPath := filepath.Join(h.dir, id+".uploading")
	dstPath := filepath.Join(h.dir, id)
	f, err := os.OpenFile(tmpPath, os.O_CREATE|os.O_TRUNC|os.O_WRONLY, 0o600)
	if err != nil {
		http.Error(w, fmt.Sprintf("open artifact file: %v", err), http.StatusInternalServerError)
		return
	}

	hasher := sha256.New()
	limited := http.MaxBytesReader(w, r.Body, h.maxSizeBytes)
	written, copyErr := io.Copy(io.MultiWriter(f, hasher), limited)
	_ = f.Close()
	if copyErr != nil {
		_ = os.Remove(tmpPath)
		http.Error(w, fmt.Sprintf("upload failed or exceeded quota: %v", copyErr), http.StatusRequestEntityTooLarge)
		return
	}
	if err := os.Rename(tmpPath, dstPath); err != nil {
		_ = os.Remove(tmpPath)
		http.Error(w, fmt.Sprintf("finalize artifact: %v", err), http.StatusInternalServerError)
		return
	}

	now := time.Now()
	meta := &v1.ArtifactMeta{
		Id:              id,
		RunId:           runID,
		Filename:        filepath.Base(filename),
		MimeType:        mimeType,
		SizeBytes:       written,
		Sha256:          hex.EncodeToString(hasher.Sum(nil)),
		DownloadUrl:     "/api/v1/artifacts/" + id,
		ExpiresAtUnixMs: now.Add(h.ttl).UnixMilli(),
	}
	if err := h.store.SaveArtifact(r.Context(), meta, dstPath); err != nil {
		_ = os.Remove(dstPath)
		http.Error(w, fmt.Sprintf("save artifact meta: %v", err), http.StatusInternalServerError)
		return
	}

	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(meta)
}

func (h *Handler) handleDownload(w http.ResponseWriter, r *http.Request, id string) {
	if id == "" {
		http.Error(w, "artifact id required", http.StatusBadRequest)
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
		w.Header().Set("Content-Disposition", fmt.Sprintf("attachment; filename=%q", art.Meta.Filename))
	}
	http.ServeContent(w, r, art.Meta.Filename, stat.ModTime(), f)
}
