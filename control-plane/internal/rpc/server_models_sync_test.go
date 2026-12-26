package rpc

import (
	"bytes"
	"context"
	"database/sql"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"strings"
	"sync/atomic"
	"testing"

	"connectrpc.com/connect"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/crypto"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	_ "modernc.org/sqlite"
)

func TestControlLoadsModelsFromServerIntoMemoryWithoutSQLitePersistence(t *testing.T) {
	ctx := context.Background()
	var versionFlag atomic.Int32
	mockServer := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/api/v1/models/bundle" {
			http.NotFound(w, r)
			return
		}
		w.Header().Set("Content-Type", "application/json")
		if versionFlag.Load() == 0 {
			_, _ = w.Write([]byte(`{
				"revision": 1,
				"hostId": "urn:uuid:aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
				"models": [
					{
						"profile": {
							"id": "srv-deepseek",
							"name": "Server DeepSeek",
							"kind": "PROVIDER_KIND_OPENAI_COMPATIBLE",
							"baseUrl": "https://api.deepseek.com/v1",
							"model": "deepseek-reasoner",
							"hasApiKey": true,
							"maskedApiKey": "sk-••••1111",
							"stream": true,
							"isDefault": true
						},
						"apiKey": "sk-server-live-1111"
					}
				]
			}`))
			return
		}
		_, _ = w.Write([]byte(`{
			"revision": 2,
			"models": [
				{
					"profile": {
						"id": "srv-gemini",
						"name": "Server Gemini",
						"kind": "PROVIDER_KIND_GEMINI",
						"baseUrl": "https://generativelanguage.googleapis.com/v1beta",
						"model": "gemini-2.5-pro",
						"hasApiKey": true,
						"maskedApiKey": "AIz••••2222",
						"stream": true,
						"isDefault": true
					},
					"apiKey": "AIza-server-live-2222"
				}
			]
		}`))
	}))
	defer mockServer.Close()

	dataDir := t.TempDir()
	dbPath := filepath.Join(dataDir, "control.db")
	st, err := store.OpenSQLite(dbPath)
	if err != nil {
		t.Fatal(err)
	}
	defer st.Close()

	ctrl, err := BuildControlServer(ctx, ServerConfig{
		DataDir:         dataDir,
		PublicURL:       "http://127.0.0.1:8080",
		ServerURL:       mockServer.URL,
		ServerURLPinned: true,
	}, st)
	if err != nil {
		t.Fatal(err)
	}

	// 1. Verify control loaded srv-deepseek into memory on startup (replacing any in-memory presets).
	profiles, err := st.ListModelProfiles(ctx)
	if err != nil {
		t.Fatal(err)
	}
	if len(profiles) != 1 || profiles[0].Id != "srv-deepseek" || profiles[0].Model != "deepseek-reasoner" {
		t.Fatalf("expected [srv-deepseek] in control memory, got %+v", profiles)
	}
	loader := ExecutionService{store: st, vault: ctrl.Vault, oauth: ctrl.OAuth, modelSync: ctrl.ModelSync}
	ep, err := loader.loadDecryptedModelEndpoint(ctx, "srv-deepseek", false)
	if err != nil || ep.ApiKey != "sk-server-live-1111" {
		t.Fatalf("expected decrypted server key in memory dispatch endpoint, got ep=%+v err=%v", ep, err)
	}

	// 2. Verify reload endpoint updates control's memory when server models change.
	versionFlag.Store(1)
	reloadReq := httptest.NewRequest(http.MethodPost, modelsReloadPath, bytes.NewReader([]byte(`{}`)))
	reloadW := httptest.NewRecorder()
	ctrl.Handler.ServeHTTP(reloadW, reloadReq)
	if reloadW.Code != http.StatusOK {
		t.Fatalf("reload failed: %d %s", reloadW.Code, reloadW.Body.String())
	}
	profiles, err = st.ListModelProfiles(ctx)
	if err != nil || len(profiles) != 1 || profiles[0].Id != "srv-gemini" {
		t.Fatalf("expected [srv-gemini] after reload, got %+v err=%v", profiles, err)
	}
	ep2, err := loader.loadDecryptedModelEndpoint(ctx, "srv-gemini", false)
	if err != nil || ep2.ApiKey != "AIza-server-live-2222" {
		t.Fatalf("expected reloaded key, got ep=%+v err=%v", ep2, err)
	}

	// 3. Verify ZERO model tables or rows exist in control.db SQLite!
	rawDB, err := sql.Open("sqlite", dbPath)
	if err != nil {
		t.Fatal(err)
	}
	defer rawDB.Close()
	var tableCount int
	if err := rawDB.QueryRow(`SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name IN ('model_profiles', 'chatgpt_oauth')`).Scan(&tableCount); err != nil {
		t.Fatal(err)
	}
	if tableCount != 0 {
		t.Fatalf("expected 0 model tables persisted in control.db, found %d", tableCount)
	}
}

func TestLegacyControlSQLiteExportForServerMigration(t *testing.T) {
	ctx := context.Background()
	dataDir := t.TempDir()
	vault, err := crypto.LoadOrInitVault(dataDir)
	if err != nil {
		t.Fatal(err)
	}
	dbPath := filepath.Join(dataDir, "control.db")

	// Simulate an existing pre-upgrade control.db with legacy SQLite model_profiles & chatgpt_oauth tables.
	legacyDB, err := sql.Open("sqlite", dbPath)
	if err != nil {
		t.Fatal(err)
	}
	_, err = legacyDB.Exec(`
		CREATE TABLE model_profiles (
			id TEXT PRIMARY KEY,
			proto_json TEXT NOT NULL,
			encrypted_api_key TEXT NOT NULL DEFAULT '',
			is_default INTEGER NOT NULL DEFAULT 0,
			encrypted_billing TEXT NOT NULL DEFAULT ''
		);
		CREATE TABLE chatgpt_oauth (
			profile_id TEXT PRIMARY KEY,
			encrypted_credential TEXT NOT NULL DEFAULT '',
			encrypted_registration TEXT NOT NULL DEFAULT '',
			updated_at_ms INTEGER NOT NULL DEFAULT 0
		);
		CREATE TABLE app_meta (
			key TEXT PRIMARY KEY,
			value TEXT NOT NULL
		);
	`)
	if err != nil {
		t.Fatal(err)
	}
	encKey, _ := vault.Encrypt("sk-legacy-control-key-9999")
	encBill, _ := vault.Encrypt(`{"vendor":"qwen","account":"LTAI_LEGACY","secret":"sec-legacy"}`)
	encCred, _ := vault.Encrypt(`{"email":"legacy@example.com","subject":"sub-legacy","client_id":"cid-legacy","access_token":"at-legacy","refresh_token":"rt-legacy","expires_at":1999999999,"scopes":["openid","chatgpt.tokens.use.direct"]}`)
	encReg, _ := vault.Encrypt(`{"client_id":"cid-legacy","email":"legacy@example.com","subject":"sub-legacy"}`)

	_, err = legacyDB.Exec(
		`INSERT INTO model_profiles(id, proto_json, encrypted_api_key, is_default, encrypted_billing) VALUES(?, ?, ?, 1, ?)`,
		"legacy-qwen",
		`{"id":"legacy-qwen","name":"旧控制端千问","kind":"PROVIDER_KIND_OPENAI_COMPATIBLE","base_url":"https://dashscope.aliyuncs.com/compatible-mode/v1","model":"qwen-plus","masked_api_key":"sk-••••9999","stream":true,"is_default":true}`,
		encKey,
		encBill,
	)
	if err != nil {
		t.Fatal(err)
	}
	_, err = legacyDB.Exec(
		`INSERT INTO model_profiles(id, proto_json, encrypted_api_key, is_default, encrypted_billing) VALUES(?, ?, '', 0, '')`,
		"legacy-chatgpt",
		`{"id":"legacy-chatgpt","name":"旧控制端 ChatGPT","kind":"PROVIDER_KIND_CHATGPT","base_url":"https://api.openai.com/v1","model":"gpt-5","stream":true,"oauth_connected":true,"oauth_email":"legacy@example.com","oauth_plan_usage_enabled":true}`,
	)
	if err != nil {
		t.Fatal(err)
	}
	_, err = legacyDB.Exec(
		`INSERT INTO chatgpt_oauth(profile_id, encrypted_credential, encrypted_registration, updated_at_ms) VALUES('legacy-chatgpt', ?, ?, 1700000000000)`,
		encCred, encReg,
	)
	if err != nil {
		t.Fatal(err)
	}
	_, _ = legacyDB.Exec(`INSERT INTO app_meta(key, value) VALUES('chatgpt.extAgentHostID', 'urn:uuid:12345678-1234-1234-1234-123456789abc')`)
	_ = legacyDB.Close()

	st, err := store.OpenSQLite(dbPath)
	if err != nil {
		t.Fatal(err)
	}
	defer st.Close()
	ctrl, err := BuildControlServer(ctx, ServerConfig{DataDir: dataDir}, st)
	if err != nil {
		t.Fatal(err)
	}

	// Normal CatalogService.ListModelProfiles reads from memory (not legacy SQLite!)
	cat := NewCatalogService(st, ctrl.Vault, ctrl.Hub, ctrl.OAuth)
	memList, err := cat.ListModelProfiles(ctx, connect.NewRequest(&v1.ListModelProfilesRequest{}))
	if err != nil {
		t.Fatal(err)
	}
	for _, p := range memList.Msg.Profiles {
		if p.Id == "legacy-qwen" {
			t.Fatal("legacy SQLite model should not be auto-used in memory without migration to server")
		}
	}

	// 1. Preview endpoint returns metadata without leaking any plaintext secrets
	prevReq := httptest.NewRequest(http.MethodPost, modelsLegacyPreviewPath, bytes.NewReader([]byte(`{}`)))
	prevW := httptest.NewRecorder()
	ctrl.Handler.ServeHTTP(prevW, prevReq)
	if prevW.Code != http.StatusOK {
		t.Fatalf("preview status %d: %s", prevW.Code, prevW.Body.String())
	}
	if strings.Contains(prevW.Body.String(), "sk-legacy-control-key-9999") || strings.Contains(prevW.Body.String(), "at-legacy") {
		t.Fatal("secret leaked in legacy-preview!")
	}

	// 2. Export endpoint decrypts all legacy models + keys + billing + OAuth for server import
	expReq := httptest.NewRequest(http.MethodPost, modelsLegacyExportPath, bytes.NewReader([]byte(`{}`)))
	expW := httptest.NewRecorder()
	ctrl.Handler.ServeHTTP(expW, expReq)
	if expW.Code != http.StatusOK {
		t.Fatalf("export status %d: %s", expW.Code, expW.Body.String())
	}
	var exported serverModelBundle
	if err := json.Unmarshal(expW.Body.Bytes(), &exported); err != nil {
		t.Fatal(err)
	}
	if exported.HostID != "urn:uuid:12345678-1234-1234-1234-123456789abc" || len(exported.Models) != 2 {
		t.Fatalf("unexpected export bundle: %+v", exported)
	}
	if exported.Models[0].APIKey != "sk-legacy-control-key-9999" || !strings.Contains(exported.Models[0].Billing, "LTAI_LEGACY") {
		t.Fatalf("missing decrypted API key or billing in export: %+v", exported.Models[0])
	}
	if !strings.Contains(exported.Models[1].OAuthCredential, "rt-legacy") || !strings.Contains(exported.Models[1].OAuthRegistration, "cid-legacy") {
		t.Fatalf("missing decrypted OAuth credentials in export: %+v", exported.Models[1])
	}
}
