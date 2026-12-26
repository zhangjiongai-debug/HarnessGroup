package main

import (
	"bytes"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"testing"
)

func TestServerModelsSQLitePersistenceAndMigrationImport(t *testing.T) {
	dir := t.TempDir()
	vault, err := loadOrInitVault(dir)
	if err != nil {
		t.Fatal(err)
	}
	db, err := openDirectory(dir)
	if err != nil {
		t.Fatal(err)
	}
	app := newServerApp(db, vault)
	app.disableNotify = true
	handler := serverHandler(app)

	postJSON := func(path string, payload any, wantStatus int) []byte {
		t.Helper()
		raw, err := json.Marshal(payload)
		if err != nil {
			t.Fatal(err)
		}
		req := httptest.NewRequest(http.MethodPost, path, bytes.NewReader(raw))
		req.Header.Set("Content-Type", "application/json")
		w := httptest.NewRecorder()
		handler.ServeHTTP(w, req)
		if w.Code != wantStatus {
			t.Fatalf("POST %s: got %d (%s), want %d", path, w.Code, w.Body.String(), wantStatus)
		}
		return w.Body.Bytes()
	}

	// 1. Initial seed has 3 presets
	var listRes struct {
		Profiles []ModelProfileData `json:"profiles"`
	}
	if err := json.Unmarshal(postJSON("/harness.v1.CatalogService/ListModelProfiles", map[string]any{}, 200), &listRes); err != nil {
		t.Fatal(err)
	}
	if len(listRes.Profiles) != 3 {
		t.Fatalf("expected 3 seeded presets, got %d", len(listRes.Profiles))
	}

	// 2. Upsert a profile with secret API key and custom settings
	temp := 0.25
	upBody := postJSON("/harness.v1.CatalogService/UpsertModelProfile", map[string]any{
		"profile": map[string]any{
			"id":          "qwen-prod",
			"name":        "千问生产",
			"kind":        kindOpenAICompatible,
			"baseUrl":     "https://dashscope.aliyuncs.com/compatible-mode/v1",
			"model":       "qwen-max",
			"temperature": temp,
			"stream":      true,
			"isDefault":   true,
		},
		"apiKey": "sk-qwen-secret-987654",
	}, 200)
	var upRes struct {
		Profile ModelProfileData `json:"profile"`
	}
	if err := json.Unmarshal(upBody, &upRes); err != nil {
		t.Fatal(err)
	}
	if !upRes.Profile.HasAPIKey || upRes.Profile.MaskedAPIKey != "sk-••••7654" || !upRes.Profile.IsDefault {
		t.Fatalf("unexpected upserted profile: %+v", upRes.Profile)
	}
	if bytes.Contains(upBody, []byte("sk-qwen-secret-987654")) {
		t.Fatal("raw API key leaked in UpsertModelProfile response")
	}

	// Origin change without supplying a new API key must be rejected.
	postJSON("/harness.v1.CatalogService/UpsertModelProfile", map[string]any{
		"profile": map[string]any{
			"id":      "qwen-prod",
			"name":    "千问生产",
			"kind":    kindOpenAICompatible,
			"baseUrl": "https://evil.example.com/v1",
			"model":   "qwen-max",
		},
	}, 400)

	// Save billing credentials on server.db
	postJSON("/api/v1/provider-billing", map[string]any{
		"profileId": "qwen-prod",
		"baseUrl":   "https://dashscope.aliyuncs.com/compatible-mode/v1",
		"action":    "save",
		"keys": map[string]string{
			"vendor":  "qwen",
			"account": "LTAI_TEST_123",
			"secret":  "aliyun-billing-secret",
		},
	}, 200)

	// Verify raw SQLite ciphertext never contains plaintext secrets
	var encKey, encBill string
	if err := db.QueryRow(`SELECT encrypted_api_key, encrypted_billing FROM model_profiles WHERE id = 'qwen-prod'`).Scan(&encKey, &encBill); err != nil {
		t.Fatal(err)
	}
	if encKey == "" || encBill == "" || bytes.Contains([]byte(encKey+encBill), []byte("sk-qwen-secret-987654")) || bytes.Contains([]byte(encKey+encBill), []byte("aliyun-billing-secret")) {
		t.Fatal("secrets were not encrypted at rest in server.db")
	}

	// Cross-origin request to /api/v1/models/bundle must be blocked
	crossReq := httptest.NewRequest(http.MethodGet, "/api/v1/models/bundle", nil)
	crossReq.Header.Set("Origin", "https://attacker.example")
	crossW := httptest.NewRecorder()
	handler.ServeHTTP(crossW, crossReq)
	if crossW.Code != http.StatusForbidden {
		t.Fatalf("expected 403 for cross-origin bundle request, got %d", crossW.Code)
	}

	// 3. Import migration bundle from a specified control plane
	importRaw := postJSON("/api/v1/models/import", map[string]any{
		"hostId": "urn:uuid:11111111-2222-3333-4444-555555555555",
		"models": []map[string]any{
			{
				"profile": map[string]any{
					"id":        "migrated-claude",
					"name":      "Migrated Claude",
					"kind":      kindAnthropic,
					"baseUrl":   "https://api.anthropic.com",
					"model":     "claude-opus-4-6",
					"stream":    true,
					"isDefault": true,
				},
				"apiKey": "sk-ant-migrated-112233",
			},
			{
				"profile": map[string]any{
					"id":   "migrated-chatgpt",
					"name": "Migrated ChatGPT",
					"kind": kindChatGPT,
				},
				"oauthCredential":   `{"email":"dev@example.com","subject":"sub-1","client_id":"cid-1","id_token":"id.jwt.tok","access_token":"at-migrated","refresh_token":"rt-migrated","expires_at":1999999999,"scopes":["openid","chatgpt.tokens.use.direct"],"saved_at":1700000000}`,
				"oauthRegistration": `{"client_id":"cid-1","email":"dev@example.com","subject":"sub-1"}`,
			},
		},
	}, 200)
	var importRes ImportModelsResult
	if err := json.Unmarshal(importRaw, &importRes); err != nil {
		t.Fatal(err)
	}
	if importRes.MigratedCount != 2 || importRes.CredentialsCount != 2 {
		t.Fatalf("unexpected import result: %+v", importRes)
	}

	// 4. Close and reopen server.db to verify persistence across restarts and bundle export for control startup
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	db, err = openDirectory(dir)
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	app = newServerApp(db, vault)
	app.disableNotify = true
	handler = serverHandler(app)

	bundleReq := httptest.NewRequest(http.MethodGet, "/api/v1/models/bundle", nil)
	bundleW := httptest.NewRecorder()
	handler.ServeHTTP(bundleW, bundleReq)
	if bundleW.Code != 200 {
		t.Fatalf("GET /api/v1/models/bundle: got %d %s", bundleW.Code, bundleW.Body.String())
	}
	var bundle ModelBundle
	if err := json.Unmarshal(bundleW.Body.Bytes(), &bundle); err != nil {
		t.Fatal(err)
	}
	if bundle.HostID != "urn:uuid:11111111-2222-3333-4444-555555555555" {
		t.Fatalf("expected migrated hostId, got %q", bundle.HostID)
	}
	foundClaude := false
	foundChatGPT := false
	foundQwen := false
	for _, m := range bundle.Models {
		switch m.Profile.ID {
		case "migrated-claude":
			foundClaude = m.APIKey == "sk-ant-migrated-112233" && m.Profile.IsDefault
		case "migrated-chatgpt":
			foundChatGPT = m.Profile.OAuthConnected && m.Profile.OAuthEmail == "dev@example.com" && m.OAuthCredential != ""
		case "qwen-prod":
			foundQwen = m.APIKey == "sk-qwen-secret-987654" && m.Billing != "" && !m.Profile.IsDefault
		}
	}
	if !foundClaude || !foundChatGPT || !foundQwen {
		t.Fatalf("bundle missing expected models after reopen: claude=%v chatgpt=%v qwen=%v", foundClaude, foundChatGPT, foundQwen)
	}
}
