package rpc

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"log"
	"net/http"
	"net/url"
	"strconv"
	"strings"
	"sync"
	"time"

	"connectrpc.com/connect"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/crypto"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/diag"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"google.golang.org/protobuf/encoding/protojson"
)

const (
	modelsReloadPath        = "/api/v1/models/reload"
	modelsLegacyPreviewPath = "/api/v1/models/legacy-preview"
	modelsLegacyExportPath  = "/api/v1/models/legacy-export"
	serverURLMetaKey        = "harness.server_url"
)

var (
	wireJSONMarshal   = protojson.MarshalOptions{UseProtoNames: false}
	wireJSONUnmarshal = protojson.UnmarshalOptions{DiscardUnknown: true}
)

type serverModelBundleItem struct {
	Profile           json.RawMessage `json:"profile"`
	APIKey            string          `json:"apiKey,omitempty"`
	Billing           string          `json:"billing,omitempty"`
	OAuthCredential   string          `json:"oauthCredential,omitempty"`
	OAuthRegistration string          `json:"oauthRegistration,omitempty"`
}

type serverModelBundle struct {
	Revision int64                   `json:"revision"`
	HostID   string                  `json:"hostId,omitempty"`
	Models   []serverModelBundleItem `json:"models"`
}

func normalizeServerAddress(raw string) (string, error) {
	raw = strings.TrimSpace(raw)
	if raw == "" {
		return "", errors.New("empty server URL")
	}
	u, err := url.Parse(raw)
	if err != nil || (u.Scheme != "http" && u.Scheme != "https") || u.Hostname() == "" || u.User != nil || strings.ContainsAny(raw, "?#\\ \t\n\r") || strings.HasSuffix(u.Host, ":") {
		return "", errors.New("invalid server URL")
	}
	if p := u.Port(); p != "" {
		n, err := strconv.Atoi(p)
		if err != nil || n < 1 || n > 65535 {
			return "", errors.New("invalid server port")
		}
	}
	u.Host = strings.ToLower(u.Host)
	return strings.TrimRight(u.String(), "/"), nil
}

// ServerModelSync fetches model configurations from harness-server into control-plane memory
// without persisting any model data into control.db.
type ServerModelSync struct {
	store      store.Store
	vault      *crypto.Vault
	httpClient *http.Client
	pinned     bool

	mu        sync.Mutex
	serverURL string
	synced    bool
	revision  int64
}

func NewServerModelSync(st store.Store, vault *crypto.Vault, serverURL string, pinned bool) *ServerModelSync {
	normalized, err := normalizeServerAddress(serverURL)
	if err != nil {
		normalized = ""
	}
	if normalized == "" && !pinned {
		if saved, err := st.GetMeta(context.Background(), serverURLMetaKey); err == nil {
			if n, e := normalizeServerAddress(saved); e == nil {
				normalized = n
			}
		}
	}
	return &ServerModelSync{
		store:      st,
		vault:      vault,
		httpClient: &http.Client{Timeout: 20 * time.Second},
		pinned:     pinned && normalized != "",
		serverURL:  normalized,
	}
}

func (m *ServerModelSync) ServerURL() string {
	if m == nil {
		return ""
	}
	m.mu.Lock()
	defer m.mu.Unlock()
	return m.serverURL
}

func (m *ServerModelSync) Active() bool {
	return m != nil && m.ServerURL() != ""
}

func (m *ServerModelSync) HasSynced() bool {
	if m == nil {
		return true
	}
	m.mu.Lock()
	defer m.mu.Unlock()
	return m.synced
}

func (m *ServerModelSync) UpdateServerURLIfUnpinned(ctx context.Context, candidate string) bool {
	if m == nil {
		return false
	}
	normalized, err := normalizeServerAddress(candidate)
	if err != nil || normalized == "" {
		return false
	}
	m.mu.Lock()
	if m.pinned {
		same := m.serverURL == normalized
		m.mu.Unlock()
		return same
	}
	changed := m.serverURL != normalized
	m.serverURL = normalized
	if changed {
		m.synced = false
	}
	m.mu.Unlock()
	if changed {
		_ = m.store.SetMeta(ctx, serverURLMetaKey, normalized)
	}
	return true
}

func (m *ServerModelSync) Bootstrap(ctx context.Context) {
	if !m.Active() {
		return
	}
	initCtx, cancel := context.WithTimeout(ctx, 5*time.Second)
	_, err := m.SyncFromServer(initCtx)
	cancel()
	if err == nil {
		return
	}
	log.Printf("harness-control: initial model fetch from harness-server (%s) deferred: %v", m.ServerURL(), err)
	go func() {
		ticker := time.NewTicker(3 * time.Second)
		defer ticker.Stop()
		for {
			select {
			case <-ctx.Done():
				return
			case <-ticker.C:
				if !m.Active() || m.HasSynced() {
					return
				}
				tryCtx, tryCancel := context.WithTimeout(ctx, 5*time.Second)
				_, syncErr := m.SyncFromServer(tryCtx)
				tryCancel()
				if syncErr == nil {
					return
				}
			}
		}
	}()
}

func (m *ServerModelSync) SyncFromServer(ctx context.Context) (int, error) {
	if m == nil {
		return 0, nil
	}
	base := m.ServerURL()
	if base == "" {
		return 0, errors.New("harness-server URL is not configured")
	}
	replacer, ok := m.store.(store.ModelMemorySyncStore)
	if !ok {
		return 0, errors.New("store does not support in-memory model sync")
	}

	req, err := http.NewRequestWithContext(ctx, http.MethodGet, base+"/api/v1/models/bundle", nil)
	if err != nil {
		return 0, err
	}
	req.Header.Set("Accept", "application/json")
	resp, err := m.httpClient.Do(req)
	if err != nil {
		return 0, fmt.Errorf("connect harness-server (%s): %w", base, err)
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		body, _ := io.ReadAll(io.LimitReader(resp.Body, 4096))
		return 0, fmt.Errorf("harness-server (%s) HTTP %d: %s", base, resp.StatusCode, strings.TrimSpace(string(body)))
	}
	raw, err := io.ReadAll(io.LimitReader(resp.Body, 8<<20))
	if err != nil {
		return 0, err
	}
	var bundle serverModelBundle
	if err := json.Unmarshal(raw, &bundle); err != nil {
		return 0, fmt.Errorf("decode server model bundle: %w", err)
	}

	items := make([]store.MemoryModelReplaceItem, 0, len(bundle.Models))
	for _, entry := range bundle.Models {
		var prof v1.ModelProfile
		if err := wireJSONUnmarshal.Unmarshal(entry.Profile, &prof); err != nil {
			return 0, fmt.Errorf("decode model profile: %w", err)
		}
		encKey, err := m.vault.Encrypt(entry.APIKey)
		if err != nil {
			return 0, err
		}
		encBill, err := m.vault.Encrypt(entry.Billing)
		if err != nil {
			return 0, err
		}
		encCred, err := m.vault.Encrypt(entry.OAuthCredential)
		if err != nil {
			return 0, err
		}
		encReg, err := m.vault.Encrypt(entry.OAuthRegistration)
		if err != nil {
			return 0, err
		}
		items = append(items, store.MemoryModelReplaceItem{
			Profile:               &prof,
			EncryptedApiKey:       encKey,
			EncryptedBilling:      encBill,
			EncryptedCredential:   encCred,
			EncryptedRegistration: encReg,
		})
	}

	replacer.ReplaceAllModelsInMemory(items, bundle.HostID)
	m.mu.Lock()
	m.synced = true
	m.revision = bundle.Revision
	m.mu.Unlock()

	diag.Log("control_models_synced", map[string]any{
		"server_url": base,
		"count":      len(items),
		"revision":   bundle.Revision,
	})
	return len(items), nil
}

// FetchOAuthToken retrieves or refreshes a ChatGPT OAuth access token centrally via harness-server
// so refresh token rotation updates server.db and stays consistent across multiple control planes.
func (m *ServerModelSync) FetchOAuthToken(ctx context.Context, profileID string, forceRefresh bool) (string, int64, error) {
	base := m.ServerURL()
	if base == "" {
		return "", 0, errors.New("harness-server URL is not configured")
	}
	payload, _ := json.Marshal(map[string]any{
		"profileId":    profileID,
		"forceRefresh": forceRefresh,
	})
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, base+"/api/v1/models/oauth-token", bytes.NewReader(payload))
	if err != nil {
		return "", 0, err
	}
	req.Header.Set("Content-Type", "application/json")
	resp, err := m.httpClient.Do(req)
	if err != nil {
		return "", 0, fmt.Errorf("无法连接 harness-server 刷新授权: %w", err)
	}
	defer resp.Body.Close()
	body, _ := io.ReadAll(io.LimitReader(resp.Body, 64<<10))
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		var cerr struct {
			Message string `json:"message"`
		}
		if json.Unmarshal(body, &cerr) == nil && cerr.Message != "" {
			return "", 0, errors.New(cerr.Message)
		}
		return "", 0, fmt.Errorf("harness-server 刷新令牌失败（HTTP %d）", resp.StatusCode)
	}
	var out struct {
		AccessToken     string `json:"accessToken"`
		ExpiresAtUnixMs int64  `json:"expiresAtUnixMs"`
	}
	if err := json.Unmarshal(body, &out); err != nil {
		return "", 0, err
	}
	// Refresh control-plane in-memory cache so subsequent calls within margin avoid network hops.
	_, _ = m.SyncFromServer(ctx)
	return out.AccessToken, out.ExpiresAtUnixMs, nil
}

func (m *ServerModelSync) ForwardServerJSON(ctx context.Context, procedure string, reqBody []byte) ([]byte, error) {
	base := m.ServerURL()
	if base == "" {
		return nil, connect.NewError(connect.CodeUnavailable, errors.New("harness-server 未配置"))
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, base+procedure, bytes.NewReader(reqBody))
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	req.Header.Set("Content-Type", "application/json")
	req.Header.Set("Connect-Protocol-Version", "1")
	resp, err := m.httpClient.Do(req)
	if err != nil {
		return nil, connect.NewError(connect.CodeUnavailable, fmt.Errorf("无法连接 harness-server: %w", err))
	}
	defer resp.Body.Close()
	data, err := io.ReadAll(io.LimitReader(resp.Body, 4<<20))
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		var cerr struct {
			Code    string `json:"code"`
			Message string `json:"message"`
		}
		if json.Unmarshal(data, &cerr) == nil && cerr.Message != "" {
			code := connect.CodeInternal
			switch cerr.Code {
			case "invalid_argument":
				code = connect.CodeInvalidArgument
			case "failed_precondition":
				code = connect.CodeFailedPrecondition
			case "not_found":
				code = connect.CodeNotFound
			case "unavailable":
				code = connect.CodeUnavailable
			}
			return nil, connect.NewError(code, errors.New(cerr.Message))
		}
		return nil, connect.NewError(connect.CodeInternal, fmt.Errorf("harness-server HTTP %d", resp.StatusCode))
	}
	_, _ = m.SyncFromServer(ctx)
	return data, nil
}

// reloadModels triggers an immediate reload of control-plane in-memory models from harness-server.
func (s *CatalogService) reloadModels(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Cache-Control", "no-store")
	if r.Header.Get("Origin") != "" {
		http.Error(w, "forbidden", http.StatusForbidden)
		return
	}
	if r.Method != http.MethodPost {
		w.WriteHeader(http.StatusMethodNotAllowed)
		return
	}
	var in struct {
		ServerURL string `json:"serverUrl"`
	}
	_ = json.NewDecoder(http.MaxBytesReader(w, r.Body, 8192)).Decode(&in)
	if s.modelSync != nil && strings.TrimSpace(in.ServerURL) != "" {
		s.modelSync.UpdateServerURLIfUnpinned(r.Context(), in.ServerURL)
	}
	if s.modelSync == nil || !s.modelSync.Active() {
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(map[string]any{"ok": false, "reason": "server_url_unconfigured"})
		return
	}
	ctx, cancel := context.WithTimeout(r.Context(), 15*time.Second)
	defer cancel()
	count, err := s.modelSync.SyncFromServer(ctx)
	if err != nil {
		w.Header().Set("Content-Type", "application/json")
		w.WriteHeader(http.StatusBadGateway)
		_ = json.NewEncoder(w).Encode(map[string]any{"ok": false, "error": err.Error()})
		return
	}
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]any{"ok": true, "count": count})
}

type legacyPreviewItem struct {
	Profile    json.RawMessage `json:"profile"`
	HasAPIKey  bool            `json:"hasApiKey"`
	HasBilling bool            `json:"hasBilling"`
	HasOAuth   bool            `json:"hasOAuth"`
}

// legacyModelsPreview returns non-secret metadata about legacy models still present in this control's SQLite database.
func (s *CatalogService) legacyModelsPreview(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Cache-Control", "no-store")
	if r.Header.Get("Origin") != "" {
		http.Error(w, "forbidden", http.StatusForbidden)
		return
	}
	if r.Method != http.MethodPost {
		w.WriteHeader(http.StatusMethodNotAllowed)
		return
	}
	exporter, ok := s.store.(store.ModelMemorySyncStore)
	if !ok {
		http.Error(w, "unsupported store", http.StatusNotImplemented)
		return
	}
	rows, _, hasTable, err := exporter.ExportLegacySQLiteModels(r.Context())
	if err != nil {
		http.Error(w, err.Error(), http.StatusInternalServerError)
		return
	}
	items := make([]legacyPreviewItem, 0, len(rows))
	for _, row := range rows {
		raw, err := wireJSONMarshal.Marshal(row.Profile)
		if err != nil {
			continue
		}
		items = append(items, legacyPreviewItem{
			Profile:    raw,
			HasAPIKey:  row.EncryptedApiKey != "",
			HasBilling: row.EncryptedBilling != "",
			HasOAuth:   row.EncryptedCredential != "" || row.Profile.OauthConnected,
		})
	}
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]any{
		"supported":      true,
		"hasLegacyTable": hasTable,
		"profiles":       items,
	})
}

// legacyModelsExport reads and decrypts all legacy model profiles, API keys, billing credentials, and ChatGPT OAuth
// credentials from this control's SQLite database so the client can migrate them into harness-server's SQLite.
func (s *CatalogService) legacyModelsExport(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Cache-Control", "no-store")
	if r.Header.Get("Origin") != "" {
		http.Error(w, "forbidden", http.StatusForbidden)
		return
	}
	if r.Method != http.MethodPost {
		w.WriteHeader(http.StatusMethodNotAllowed)
		return
	}
	exporter, ok := s.store.(store.ModelMemorySyncStore)
	if !ok {
		http.Error(w, "unsupported store", http.StatusNotImplemented)
		return
	}
	rows, hostID, _, err := exporter.ExportLegacySQLiteModels(r.Context())
	if err != nil {
		http.Error(w, err.Error(), http.StatusInternalServerError)
		return
	}
	models := make([]serverModelBundleItem, 0, len(rows))
	for _, row := range rows {
		rawProf, err := wireJSONMarshal.Marshal(row.Profile)
		if err != nil {
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		// Best-effort decrypt using this control's Vault; if a secret cannot be decrypted (e.g. rotated master.key),
		// migrate the profile configuration cleanly with an empty secret rather than aborting the entire migration.
		apiKey, err := s.vault.Decrypt(row.EncryptedApiKey)
		if err != nil {
			apiKey = ""
		}
		billing, err := s.vault.Decrypt(row.EncryptedBilling)
		if err != nil {
			billing = ""
		}
		oauthCred, err := s.vault.Decrypt(row.EncryptedCredential)
		if err != nil {
			oauthCred = ""
		}
		oauthReg, err := s.vault.Decrypt(row.EncryptedRegistration)
		if err != nil {
			oauthReg = ""
		}
		models = append(models, serverModelBundleItem{
			Profile:           rawProf,
			APIKey:            apiKey,
			Billing:           billing,
			OAuthCredential:   oauthCred,
			OAuthRegistration: oauthReg,
		})
	}
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(serverModelBundle{
		HostID: hostID,
		Models: models,
	})
}
