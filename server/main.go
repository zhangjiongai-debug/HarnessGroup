// harness-server maintains the shared directory of harness-control endpoints
// and unified SQLite-backed model configurations.
package main

import (
	"context"
	"database/sql"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"log"
	"mime"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"time"

	"github.com/google/uuid"
	"modernc.org/sqlite"
	sqlite3 "modernc.org/sqlite/lib"
)

var version = "dev"

type endpoint struct {
	ID      string `json:"id"`
	Name    string `json:"name"`
	BaseURL string `json:"baseURL"`
}

func openDirectory(dir string) (*sql.DB, error) {
	if err := os.MkdirAll(dir, 0700); err != nil {
		return nil, err
	}
	db, err := sql.Open("sqlite", filepath.Join(dir, "server.db"))
	if err != nil {
		return nil, err
	}
	db.SetMaxOpenConns(1)
	_, err = db.Exec(`PRAGMA busy_timeout = 5000;
 CREATE TABLE IF NOT EXISTS controls (
   id TEXT PRIMARY KEY NOT NULL,
   name TEXT NOT NULL,
   base_url TEXT NOT NULL UNIQUE
 )`)
	if err != nil {
		db.Close()
		return nil, err
	}
	if err := initModelSchemaAndSeed(db); err != nil {
		db.Close()
		return nil, err
	}
	return db, nil
}

func normalizeAddress(raw string) (string, error) {
	raw = strings.TrimSpace(raw)
	u, err := url.Parse(raw)
	if err != nil || (u.Scheme != "http" && u.Scheme != "https") || u.Hostname() == "" || u.User != nil || strings.ContainsAny(raw, "?#\\ \t\n\r") || strings.HasSuffix(u.Host, ":") {
		return "", errors.New("invalid control URL")
	}
	if p := u.Port(); p != "" {
		n, err := strconv.Atoi(p)
		if err != nil || n < 1 || n > 65535 {
			return "", errors.New("invalid port")
		}
	}
	u.Host = strings.ToLower(u.Host)
	return strings.TrimRight(u.String(), "/"), nil
}

func directoryHandler(db *sql.DB, vaults ...*Vault) http.Handler {
	var vault *Vault
	if len(vaults) > 0 && vaults[0] != nil {
		vault = vaults[0]
	} else {
		// Ephemeral deterministic fallback for unit tests that only call openDirectory(dir) + directoryHandler(db).
		v, err := loadOrInitVaultFromKey("harness-server-test-default-key")
		if err != nil {
			panic(err)
		}
		vault = v
	}
	app := newServerApp(db, vault)
	return serverHandler(app)
}

func loadOrInitVaultFromKey(raw string) (*Vault, error) {
	prev := os.Getenv("HARNESS_MASTER_KEY")
	if strings.TrimSpace(prev) != "" {
		return loadOrInitVault("")
	}
	// Construct directly without mutating global env.
	key := parseKeyMaterial(raw)
	return newVaultFromBytes(key)
}

func newVaultFromBytes(rawKey []byte) (*Vault, error) {
	tmpDir, err := os.MkdirTemp("", "harness-server-key-*")
	if err != nil {
		return nil, err
	}
	defer os.RemoveAll(tmpDir)
	if err := os.WriteFile(filepath.Join(tmpDir, "master.key"), []byte(fmt.Sprintf("%x\n", rawKey)), 0o600); err != nil {
		return nil, err
	}
	return loadOrInitVault(tmpDir)
}

func serverHandler(app *ServerApp) http.Handler {
	mux := http.NewServeMux()

	handleControls := func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Cache-Control", "no-store")
		// This API is only used by native clients, not cross-origin web pages.
		if r.Header.Get("Origin") != "" {
			http.Error(w, "forbidden", 403)
			return
		}
		var value endpoint
		if r.Method == http.MethodPost || r.Method == http.MethodPut {
			media, _, _ := mime.ParseMediaType(r.Header.Get("Content-Type"))
			if media != "application/json" {
				http.Error(w, "expected JSON", 415)
				return
			}
			dec := json.NewDecoder(http.MaxBytesReader(w, r.Body, 16<<10))
			var input struct {
				Name    string `json:"name"`
				BaseURL string `json:"baseURL"`
			}
			dec.DisallowUnknownFields()
			if dec.Decode(&input) != nil || dec.Decode(new(any)) != io.EOF {
				http.Error(w, "invalid JSON", 400)
				return
			}
			address, err := normalizeAddress(input.BaseURL)
			if err != nil || len(address) > 4096 || len(input.Name) > 4096 {
				http.Error(w, "invalid control name or URL", 400)
				return
			}
			value.Name, value.BaseURL = strings.TrimSpace(input.Name), address
			if value.Name == "" {
				value.Name = address
			}
		}
		controls, err := apply(app.db, r, value)
		if err != nil {
			var se *sqlite.Error
			switch {
			case errors.Is(err, sql.ErrNoRows):
				http.Error(w, "control not found", 404)
			case errors.As(err, &se) && se.Code() == sqlite3.SQLITE_CONSTRAINT_UNIQUE:
				http.Error(w, "control URL already exists", 409)
			default:
				log.Printf("directory: %v", err)
				http.Error(w, "database error", 500)
			}
			return
		}
		w.Header().Set("Content-Type", "application/json")
		if r.Method == http.MethodPost {
			w.WriteHeader(http.StatusCreated)
		}
		_ = json.NewEncoder(w).Encode(controls)
	}
	for _, pattern := range []string{"GET /api/v1/controls", "POST /api/v1/controls", "PUT /api/v1/controls/{id}", "DELETE /api/v1/controls/{id}"} {
		mux.HandleFunc(pattern, handleControls)
	}

	// Health check
	mux.HandleFunc("GET /healthz", func(w http.ResponseWriter, _ *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(map[string]any{"status": "ok", "version": version})
	})

	// Internal / Control-Plane startup & sync bundle (returns decrypted model configs in transit for in-memory control loading)
	mux.HandleFunc("GET /api/v1/models/bundle", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Cache-Control", "no-store")
		if r.Header.Get("Origin") != "" {
			http.Error(w, "forbidden", http.StatusForbidden)
			return
		}
		bundle, err := app.exportModelBundle(r.Context())
		if err != nil {
			log.Printf("export model bundle: %v", err)
			http.Error(w, "failed to load model bundle", http.StatusInternalServerError)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(bundle)
	})

	// Centralized ChatGPT OAuth access token retrieval & refresh for control planes
	mux.HandleFunc("POST /api/v1/models/oauth-token", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Cache-Control", "no-store")
		if r.Header.Get("Origin") != "" {
			http.Error(w, "forbidden", http.StatusForbidden)
			return
		}
		var in struct {
			ProfileID    string `json:"profileId"`
			ForceRefresh bool   `json:"forceRefresh"`
		}
		if json.NewDecoder(http.MaxBytesReader(w, r.Body, 4096)).Decode(&in) != nil || strings.TrimSpace(in.ProfileID) == "" {
			writeConnectError(w, http.StatusBadRequest, "invalid_argument", errors.New("profileId is required"))
			return
		}
		token, expiresAtMs, err := app.oauth.AccessTokenWithExpiry(r.Context(), strings.TrimSpace(in.ProfileID), in.ForceRefresh)
		if err != nil {
			writeConnectError(w, http.StatusBadRequest, "failed_precondition", err)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(map[string]any{
			"accessToken":     token,
			"expiresAtUnixMs": expiresAtMs,
		})
	})

	// Batch import / migration endpoint from a specified control plane's legacy SQLite into server.db
	mux.HandleFunc("POST /api/v1/models/import", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Cache-Control", "no-store")
		if r.Header.Get("Origin") != "" {
			http.Error(w, "forbidden", http.StatusForbidden)
			return
		}
		var bundle ModelBundle
		if err := json.NewDecoder(http.MaxBytesReader(w, r.Body, 8<<20)).Decode(&bundle); err != nil {
			writeConnectError(w, http.StatusBadRequest, "invalid_argument", errors.New("迁移数据包格式无效"))
			return
		}
		res, err := app.importModelBundle(r.Context(), bundle)
		if err != nil {
			log.Printf("import model bundle: %v", err)
			writeConnectError(w, http.StatusInternalServerError, "internal", fmt.Errorf("写入 harness-server 数据库失败: %w", err))
			return
		}
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(res)
	})

	// ConnectRPC-compatible Model Profile endpoints (unified client configuration against server.db)
	mux.HandleFunc("POST /harness.v1.CatalogService/ListModelProfiles", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Cache-Control", "no-store")
		if r.Header.Get("Origin") != "" {
			http.Error(w, "forbidden", http.StatusForbidden)
			return
		}
		list, err := app.listModelProfiles(r.Context())
		if err != nil {
			writeConnectError(w, http.StatusInternalServerError, "internal", err)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(map[string]any{"profiles": list})
	})

	mux.HandleFunc("POST /harness.v1.CatalogService/UpsertModelProfile", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Cache-Control", "no-store")
		if r.Header.Get("Origin") != "" {
			http.Error(w, "forbidden", http.StatusForbidden)
			return
		}
		var in struct {
			Profile *ModelProfileData `json:"profile"`
			APIKey  *string           `json:"apiKey"`
			APIKey2 *string           `json:"api_key"`
		}
		if err := json.NewDecoder(http.MaxBytesReader(w, r.Body, 256<<10)).Decode(&in); err != nil || in.Profile == nil {
			writeConnectError(w, http.StatusBadRequest, "invalid_argument", errors.New("profile is required"))
			return
		}
		rawKey := in.APIKey
		if rawKey == nil {
			rawKey = in.APIKey2
		}
		saved, err := app.upsertModelProfile(r.Context(), *in.Profile, rawKey)
		if errors.Is(err, errOriginChanged) {
			writeConnectError(w, http.StatusBadRequest, "invalid_argument", err)
			return
		}
		if err != nil {
			writeConnectError(w, http.StatusInternalServerError, "internal", err)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(map[string]any{"profile": saved})
	})

	mux.HandleFunc("POST /harness.v1.CatalogService/DeleteModelProfile", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Cache-Control", "no-store")
		if r.Header.Get("Origin") != "" {
			http.Error(w, "forbidden", http.StatusForbidden)
			return
		}
		var in struct {
			ProfileID  string `json:"profileId"`
			ProfileID2 string `json:"profile_id"`
		}
		if err := json.NewDecoder(http.MaxBytesReader(w, r.Body, 16<<10)).Decode(&in); err != nil {
			writeConnectError(w, http.StatusBadRequest, "invalid_argument", errors.New("invalid request"))
			return
		}
		id := strings.TrimSpace(in.ProfileID)
		if id == "" {
			id = strings.TrimSpace(in.ProfileID2)
		}
		if err := app.deleteModelProfile(r.Context(), id); err != nil {
			writeConnectError(w, http.StatusInternalServerError, "internal", err)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(map[string]any{"ok": true})
	})

	mux.HandleFunc("POST /harness.v1.CatalogService/ListProviderModels", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Cache-Control", "no-store")
		if r.Header.Get("Origin") != "" {
			http.Error(w, "forbidden", http.StatusForbidden)
			return
		}
		var in struct {
			ProfileID  string `json:"profileId"`
			ProfileID2 string `json:"profile_id"`
			Preview    *struct {
				Kind     any    `json:"kind"`
				BaseURL  string `json:"baseUrl"`
				BaseURL2 string `json:"base_url"`
				APIKey   string `json:"apiKey"`
				APIKey2  string `json:"api_key"`
			} `json:"preview"`
		}
		if err := json.NewDecoder(http.MaxBytesReader(w, r.Body, 64<<10)).Decode(&in); err != nil {
			writeConnectError(w, http.StatusBadRequest, "invalid_argument", errors.New("请求参数无效"))
			return
		}
		var profile ModelProfileData
		var key string
		if in.Preview != nil {
			k := normalizeProviderKind(in.Preview.Kind)
			if k == kindChatGPT {
				writeConnectError(w, http.StatusBadRequest, "failed_precondition", errors.New("还没有登录 ChatGPT。请先保存配置并点「使用 ChatGPT 登录」，再获取模型列表。"))
				return
			}
			base := in.Preview.BaseURL
			if base == "" {
				base = in.Preview.BaseURL2
			}
			ak := in.Preview.APIKey
			if ak == "" {
				ak = in.Preview.APIKey2
			}
			profile = ModelProfileData{Kind: k, BaseURL: base}
			key = strings.TrimSpace(ak)
		} else {
			id := strings.TrimSpace(in.ProfileID)
			if id == "" {
				id = strings.TrimSpace(in.ProfileID2)
			}
			if id == "" {
				writeConnectError(w, http.StatusBadRequest, "invalid_argument", errors.New("请选择模型配置"))
				return
			}
			stored, err := app.getModelProfile(r.Context(), id)
			if errors.Is(err, errModelNotFound) {
				writeConnectError(w, http.StatusNotFound, "not_found", errors.New("模型配置不存在，请刷新"))
				return
			}
			if err != nil {
				writeConnectError(w, http.StatusInternalServerError, "internal", errors.New("读取模型配置失败"))
				return
			}
			profile = stored.Profile
			key, err = app.loadDecryptedKey(r.Context(), stored)
			if err != nil {
				writeConnectError(w, http.StatusBadRequest, "failed_precondition", err)
				return
			}
		}
		ctx, cancel := context.WithTimeout(r.Context(), 30*time.Second)
		defer cancel()
		client := catalogHTTPClient(r.RemoteAddr)
		defer client.CloseIdleConnections()
		models, err := fetchProviderModels(ctx, client, profile, key)
		if err != nil {
			writeConnectError(w, http.StatusServiceUnavailable, "unavailable", err)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(map[string]any{"models": models})
	})

	mux.HandleFunc("POST /harness.v1.CatalogService/TestModel", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Cache-Control", "no-store")
		if r.Header.Get("Origin") != "" {
			http.Error(w, "forbidden", http.StatusForbidden)
			return
		}
		var in struct {
			ProfileID  string `json:"profileId"`
			ProfileID2 string `json:"profile_id"`
		}
		if err := json.NewDecoder(http.MaxBytesReader(w, r.Body, 16<<10)).Decode(&in); err != nil {
			writeConnectError(w, http.StatusBadRequest, "invalid_argument", errors.New("请先保存配置"))
			return
		}
		id := strings.TrimSpace(in.ProfileID)
		if id == "" {
			id = strings.TrimSpace(in.ProfileID2)
		}
		if id == "" {
			writeConnectError(w, http.StatusBadRequest, "invalid_argument", errors.New("请先保存配置"))
			return
		}
		ctx, cancel := context.WithTimeout(r.Context(), 45*time.Second)
		defer cancel()
		stored, err := app.getModelProfile(ctx, id)
		if err != nil {
			writeConnectError(w, http.StatusBadRequest, "failed_precondition", errors.New("模型配置不存在，请先保存配置"))
			return
		}
		key, err := app.loadDecryptedKey(ctx, stored)
		if err != nil {
			writeConnectError(w, http.StatusBadRequest, "failed_precondition", err)
			return
		}
		client := catalogHTTPClient(r.RemoteAddr)
		defer client.CloseIdleConnections()
		if err := probeInference(ctx, client, stored.Profile, key); err != nil {
			writeConnectError(w, http.StatusServiceUnavailable, "unavailable", err)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(map[string]any{"ok": true})
	})

	mux.HandleFunc("POST /harness.v1.CatalogService/StartChatGptOAuth", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Cache-Control", "no-store")
		if r.Header.Get("Origin") != "" {
			http.Error(w, "forbidden", http.StatusForbidden)
			return
		}
		var in struct {
			ProfileID    string `json:"profileId"`
			ProfileID2   string `json:"profile_id"`
			RedirectURI  string `json:"redirectUri"`
			RedirectURI2 string `json:"redirect_uri"`
			ForceConsent bool   `json:"forceConsent"`
			Force2       bool   `json:"force_consent"`
		}
		if err := json.NewDecoder(http.MaxBytesReader(w, r.Body, 16<<10)).Decode(&in); err != nil {
			writeConnectError(w, http.StatusBadRequest, "invalid_argument", errors.New("请求参数无效"))
			return
		}
		pid := strings.TrimSpace(in.ProfileID)
		if pid == "" {
			pid = strings.TrimSpace(in.ProfileID2)
		}
		ruri := strings.TrimSpace(in.RedirectURI)
		if ruri == "" {
			ruri = strings.TrimSpace(in.RedirectURI2)
		}
		authURL, state, err := app.oauth.StartAuth(r.Context(), pid, ruri, in.ForceConsent || in.Force2)
		if err != nil {
			writeConnectError(w, http.StatusBadRequest, "invalid_argument", err)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(map[string]any{"authorizeUrl": authURL, "state": state})
	})

	mux.HandleFunc("POST /harness.v1.CatalogService/CompleteChatGptOAuth", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Cache-Control", "no-store")
		if r.Header.Get("Origin") != "" {
			http.Error(w, "forbidden", http.StatusForbidden)
			return
		}
		var in struct {
			ProfileID  string `json:"profileId"`
			ProfileID2 string `json:"profile_id"`
			State      string `json:"state"`
			Code       string `json:"code"`
			ClientID   string `json:"clientId"`
			ClientID2  string `json:"client_id"`
			Scope      string `json:"scope"`
		}
		if err := json.NewDecoder(http.MaxBytesReader(w, r.Body, 32<<10)).Decode(&in); err != nil {
			writeConnectError(w, http.StatusBadRequest, "invalid_argument", errors.New("请求参数无效"))
			return
		}
		pid := strings.TrimSpace(in.ProfileID)
		if pid == "" {
			pid = strings.TrimSpace(in.ProfileID2)
		}
		cid := strings.TrimSpace(in.ClientID)
		if cid == "" {
			cid = strings.TrimSpace(in.ClientID2)
		}
		prof, err := app.oauth.CompleteAuth(r.Context(), pid, in.State, in.Code, cid, in.Scope)
		if err != nil {
			writeConnectError(w, http.StatusBadRequest, "failed_precondition", err)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(map[string]any{"profile": prof})
	})

	mux.HandleFunc("POST /harness.v1.CatalogService/SignOutChatGptOAuth", func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Cache-Control", "no-store")
		if r.Header.Get("Origin") != "" {
			http.Error(w, "forbidden", http.StatusForbidden)
			return
		}
		var in struct {
			ProfileID  string `json:"profileId"`
			ProfileID2 string `json:"profile_id"`
		}
		if err := json.NewDecoder(http.MaxBytesReader(w, r.Body, 16<<10)).Decode(&in); err != nil {
			writeConnectError(w, http.StatusBadRequest, "invalid_argument", errors.New("请求参数无效"))
			return
		}
		pid := strings.TrimSpace(in.ProfileID)
		if pid == "" {
			pid = strings.TrimSpace(in.ProfileID2)
		}
		prof, revoked, err := app.oauth.SignOut(r.Context(), pid)
		if err != nil {
			writeConnectError(w, http.StatusInternalServerError, "internal", err)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(map[string]any{"profile": prof, "remoteRevoked": revoked})
	})

	mux.HandleFunc("POST "+billingPath, app.handleBillingSettings)
	mux.HandleFunc("POST "+balancePath, app.handleProviderBalance)

	return mux
}

// Return the snapshot from the same transaction as the change. Clients never
// have to replace the whole shared directory or guess whether a write succeeded.
func apply(db *sql.DB, r *http.Request, value endpoint) ([]endpoint, error) {
	tx, err := db.BeginTx(r.Context(), nil)
	if err != nil {
		return nil, err
	}
	defer tx.Rollback()
	var result sql.Result
	switch r.Method {
	case http.MethodPost:
		result, err = tx.Exec(`INSERT INTO controls(id,name,base_url) VALUES(?,?,?)`, uuid.NewString(), value.Name, value.BaseURL)
	case http.MethodPut:
		result, err = tx.Exec(`UPDATE controls SET name=?,base_url=? WHERE id=?`, value.Name, value.BaseURL, r.PathValue("id"))
	case http.MethodDelete:
		result, err = tx.Exec(`DELETE FROM controls WHERE id=?`, r.PathValue("id"))
	}
	if err != nil {
		return nil, err
	}
	if result != nil {
		n, err := result.RowsAffected()
		if err != nil {
			return nil, err
		}
		if n == 0 {
			return nil, sql.ErrNoRows
		}
	}
	rows, err := tx.Query(`SELECT id,name,base_url FROM controls ORDER BY rowid`)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	controls := []endpoint{}
	for rows.Next() {
		var ep endpoint
		if err := rows.Scan(&ep.ID, &ep.Name, &ep.BaseURL); err != nil {
			return nil, err
		}
		controls = append(controls, ep)
	}
	if err := rows.Err(); err != nil {
		return nil, err
	}
	return controls, tx.Commit()
}

func main() {
	listen := flag.String("listen", "127.0.0.1:8090", "HTTP listen address")
	dir := flag.String("data-dir", "./data", "SQLite directory")
	show := flag.Bool("version", false, "print version")
	flag.Parse()
	if *show {
		fmt.Println(version)
		return
	}
	vault, err := loadOrInitVault(*dir)
	if err != nil {
		log.Fatal(err)
	}
	db, err := openDirectory(*dir)
	if err != nil {
		log.Fatal(err)
	}
	defer db.Close()
	// TestModel / provider catalog lookups can take up to 50s.
	srv := http.Server{Addr: *listen, Handler: directoryHandler(db, vault), ReadTimeout: 30 * time.Second, WriteTimeout: 60 * time.Second, IdleTimeout: 60 * time.Second}
	log.Printf("harness-server %s listening on %s", version, *listen)
	log.Fatal(srv.ListenAndServe())
}
