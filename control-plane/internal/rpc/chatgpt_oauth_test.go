package rpc

import (
	"context"
	"crypto"
	"crypto/rand"
	"crypto/rsa"
	"crypto/sha256"
	"encoding/base64"
	"encoding/json"
	"math/big"
	"net/http"
	"net/http/httptest"
	"net/url"
	"strconv"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	hcrypto "github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/crypto"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func signTestJWT(t *testing.T, priv *rsa.PrivateKey, kid string, claims map[string]any) string {
	t.Helper()
	header := map[string]any{"alg": "RS256", "typ": "JWT", "kid": kid}
	hb, _ := json.Marshal(header)
	cb, _ := json.Marshal(claims)
	signingInput := base64.RawURLEncoding.EncodeToString(hb) + "." + base64.RawURLEncoding.EncodeToString(cb)
	digest := sha256.Sum256([]byte(signingInput))
	sig, err := rsa.SignPKCS1v15(rand.Reader, priv, crypto.SHA256, digest[:])
	if err != nil {
		t.Fatalf("sign jwt: %v", err)
	}
	return signingInput + "." + base64.RawURLEncoding.EncodeToString(sig)
}

func TestChatGPTOAuthFullLifecycleAndNoTokenLeakage(t *testing.T) {
	ctx := context.Background()
	tmpDir := t.TempDir()
	st, err := store.OpenSQLite(tmpDir + "/test.db")
	if err != nil {
		t.Fatalf("open sqlite: %v", err)
	}
	defer st.Close()
	vault, err := hcrypto.LoadOrInitVault(tmpDir)
	if err != nil {
		t.Fatalf("init vault: %v", err)
	}

	// Create a ChatGPT model profile
	prof, err := st.UpsertModelProfile(ctx, &v1.ModelProfile{
		Id:      "chatgpt-main",
		Name:    "ChatGPT",
		Kind:    v1.ProviderKind_PROVIDER_KIND_CHATGPT,
		BaseUrl: "https://api.openai.com/v1",
		Model:   "gpt-5",
		Stream:  true,
	}, nil)
	if err != nil {
		t.Fatalf("upsert profile: %v", err)
	}

	privKey, err := rsa.GenerateKey(rand.Reader, 2048)
	if err != nil {
		t.Fatalf("gen rsa: %v", err)
	}
	const kid = "test-kid-1"
	const issuedClientID = "app_issued_12345"
	const secretAccess1 = "secret-access-token-initial"
	const secretAccess2 = "secret-access-token-refreshed"
	const secretRefresh1 = "secret-refresh-token-1"
	const secretRefresh2 = "secret-refresh-token-2"

	var currentNonce atomic.Value
	var refreshCalls atomic.Int32
	var revokeCalls atomic.Int32
	var failRefreshTerminal atomic.Bool

	var mockSrv *httptest.Server
	mockSrv = httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		switch r.URL.Path {
		case "/.well-known/openid-configuration":
			_ = json.NewEncoder(w).Encode(map[string]any{
				"issuer":              mockSrv.URL,
				"jwks_uri":            mockSrv.URL + "/.well-known/jwks.json",
				"revocation_endpoint": mockSrv.URL + "/oauth/revoke",
			})
		case "/.well-known/jwks.json":
			eBytes := big.NewInt(int64(privKey.PublicKey.E)).Bytes()
			_ = json.NewEncoder(w).Encode(map[string]any{
				"keys": []map[string]any{{
					"kty": "RSA",
					"kid": kid,
					"n":   base64.RawURLEncoding.EncodeToString(privKey.PublicKey.N.Bytes()),
					"e":   base64.RawURLEncoding.EncodeToString(eBytes),
				}},
			})
		case "/oauth/token":
			if err := r.ParseForm(); err != nil {
				http.Error(w, "bad form", 400)
				return
			}
			switch r.Form.Get("grant_type") {
			case "authorization_code":
				if r.Form.Get("client_id") != issuedClientID || r.Form.Get("code") != "auth-code-xyz" {
					w.WriteHeader(400)
					_ = json.NewEncoder(w).Encode(map[string]any{"error": "invalid_grant"})
					return
				}
				nonce, _ := currentNonce.Load().(string)
				idTok := signTestJWT(t, privKey, kid, map[string]any{
					"iss":   mockSrv.URL,
					"aud":   issuedClientID,
					"sub":   "user-sub-001",
					"email": "user@example.com",
					"nonce": nonce,
					"exp":   time.Now().Add(time.Hour).Unix(),
				})
				_ = json.NewEncoder(w).Encode(map[string]any{
					"access_token":  secretAccess1,
					"refresh_token": secretRefresh1,
					"id_token":      idTok,
					"expires_in":    120, // < 5m so next call triggers refresh
					"scope":         strings.Join(chatGPTScopes, " "),
				})
			case "refresh_token":
				refreshCalls.Add(1)
				if failRefreshTerminal.Load() {
					w.WriteHeader(400)
					_ = json.NewEncoder(w).Encode(map[string]any{
						"error":             "invalid_grant",
						"error_description": "refresh token revoked",
					})
					return
				}
				_ = json.NewEncoder(w).Encode(map[string]any{
					"access_token":  secretAccess2,
					"refresh_token": secretRefresh2,
					"expires_in":    3600,
					"scope":         strings.Join(chatGPTScopes, " "),
				})
			default:
				http.Error(w, "unsupported grant", 400)
			}
		case "/oauth/revoke":
			revokeCalls.Add(1)
			w.WriteHeader(200)
		default:
			http.NotFound(w, r)
		}
	}))
	defer mockSrv.Close()

	mgr := NewChatGPTOAuthManager(st, vault)
	mgr.httpClient = mockSrv.Client()
	mgr.issuer = mockSrv.URL
	mgr.authorizeEndpoint = mockSrv.URL + "/api/accounts/authorize"
	mgr.tokenEndpoint = mockSrv.URL + "/oauth/token"
	mgr.discoveryURL = mockSrv.URL + "/.well-known/openid-configuration"
	mgr.fallbackJWKSURL = mockSrv.URL + "/.well-known/jwks.json"
	mgr.fallbackRevocationURL = mockSrv.URL + "/oauth/revoke"

	// 1. StartAuth (first login -> dynamic_agent_client + agent_name_hint=HarnessGroup)
	authURLStr, state, err := mgr.StartAuth(ctx, prof.Id, "http://127.0.0.1:1455/auth/callback", false)
	if err != nil {
		t.Fatalf("StartAuth: %v", err)
	}
	parsedURL, err := url.Parse(authURLStr)
	if err != nil {
		t.Fatalf("parse authorize url: %v", err)
	}
	q := parsedURL.Query()
	if q.Get("client_id") != chatGPTRegistrationClientID {
		t.Fatalf("expected dynamic_agent_client, got %q", q.Get("client_id"))
	}
	if q.Get("agent_name_hint") != chatGPTAgentName {
		t.Fatalf("expected agent_name_hint=%s, got %q", chatGPTAgentName, q.Get("agent_name_hint"))
	}
	if !strings.HasPrefix(q.Get("ext_agent_host_id"), "urn:uuid:") {
		t.Fatalf("expected urn:uuid: host_id, got %q", q.Get("ext_agent_host_id"))
	}
	if q.Get("code_challenge_method") != "S256" || q.Get("resource") != chatGPTResource {
		t.Fatalf("unexpected PKCE/resource params: %v", q)
	}
	currentNonce.Store(q.Get("nonce"))

	// 2. CompleteAuth
	updatedProf, err := mgr.CompleteAuth(ctx, prof.Id, state, "auth-code-xyz", issuedClientID, "")
	if err != nil {
		t.Fatalf("CompleteAuth: %v", err)
	}
	if !updatedProf.OauthConnected || !updatedProf.OauthPlanUsageEnabled || updatedProf.OauthEmail != "user@example.com" {
		t.Fatalf("unexpected profile status: %+v", updatedProf)
	}

	// Verify NO raw tokens appear in ListModelProfiles or raw encrypted DB row
	list, err := st.ListModelProfiles(ctx)
	if err != nil {
		t.Fatalf("ListModelProfiles: %v", err)
	}
	listJSON, _ := json.Marshal(list)
	for _, secret := range []string{secretAccess1, secretRefresh1} {
		if strings.Contains(string(listJSON), secret) {
			t.Fatalf("secret leaked in ListModelProfiles!")
		}
	}
	rawRec, err := st.GetChatGPTOAuth(ctx, prof.Id)
	if err != nil {
		t.Fatalf("GetChatGPTOAuth: %v", err)
	}
	if strings.Contains(rawRec.EncryptedCredential, secretAccess1) || strings.Contains(rawRec.EncryptedCredential, secretRefresh1) {
		t.Fatalf("credential not encrypted at rest in SQLite!")
	}

	// 3. Auto-refresh on AccessToken (since expires_in=120 < 300s margin) & ExecutionService dispatch injection
	execSvc := NewExecutionService(st, vault, nil, nil, "http://127.0.0.1:8080", mgr)
	ep, err := execSvc.loadDecryptedModelEndpoint(ctx, prof.Id, false)
	if err != nil {
		t.Fatalf("loadDecryptedModelEndpoint: %v", err)
	}
	if ep.ApiKey != secretAccess2 {
		t.Fatalf("expected refreshed access token in dispatch bundle, got %q", ep.ApiKey)
	}
	if ep.Kind != v1.ProviderKind_PROVIDER_KIND_CHATGPT || !ep.Stream {
		t.Fatalf("expected CHATGPT kind with stream=true, got kind=%v stream=%v", ep.Kind, ep.Stream)
	}
	if refreshCalls.Load() != 1 {
		t.Fatalf("expected 1 refresh call, got %d", refreshCalls.Load())
	}

	// 4. SignOut revokes refresh token, clears credential, keeps issued client_id for next login
	signedOutProf, revoked, err := mgr.SignOut(ctx, prof.Id)
	if err != nil {
		t.Fatalf("SignOut: %v", err)
	}
	if !revoked || revokeCalls.Load() != 1 {
		t.Fatalf("expected remote revocation confirmed, revoked=%v calls=%d", revoked, revokeCalls.Load())
	}
	if signedOutProf.OauthConnected || signedOutProf.OauthEmail != "" {
		t.Fatalf("expected signed-out profile metadata cleared, got %+v", signedOutProf)
	}

	// Next StartAuth reuses issuedClientID instead of dynamic_agent_client
	authURL2, _, err := mgr.StartAuth(ctx, prof.Id, "http://127.0.0.1:1455/auth/callback", true)
	if err != nil {
		t.Fatalf("second StartAuth: %v", err)
	}
	q2 := mustParseQuery(t, authURL2)
	if q2.Get("client_id") != issuedClientID {
		t.Fatalf("expected reused client_id=%s, got %q", issuedClientID, q2.Get("client_id"))
	}
	if q2.Get("prompt") != "consent" {
		t.Fatalf("expected prompt=consent when forceConsent=true")
	}

	// 5. Terminal refresh error marks oauth_reauth_required = true
	authURL3, state3, _ := mgr.StartAuth(ctx, prof.Id, "http://127.0.0.1:1455/auth/callback", false)
	currentNonce.Store(mustParseQuery(t, authURL3).Get("nonce"))
	if _, err := mgr.CompleteAuth(ctx, prof.Id, state3, "auth-code-xyz", "", ""); err != nil {
		t.Fatalf("re-login CompleteAuth: %v", err)
	}
	failRefreshTerminal.Store(true)
	if _, err := mgr.AccessToken(ctx, prof.Id, true); err == nil {
		t.Fatalf("expected error on terminal refresh failure")
	}
	reloaded, err := st.GetModelProfile(ctx, prof.Id)
	if err != nil {
		t.Fatalf("GetModelProfile: %v", err)
	}
	if !reloaded.Profile.OauthReauthRequired || reloaded.Profile.OauthConnected {
		t.Fatalf("expected OauthReauthRequired=true and OauthConnected=false, got %+v", reloaded.Profile)
	}
}

func TestChatGPTModelListParsing(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Header.Get("Authorization") != "Bearer test-oauth-token" {
			w.WriteHeader(401)
			return
		}
		_ = json.NewEncoder(w).Encode(map[string]any{
			"models": []map[string]any{
				{"slug": "gpt-5.4", "display_name": "GPT-5.4", "visibility": "list"},
				{"slug": "internal-hidden", "display_name": "Hidden", "visibility": "hide"},
			},
		})
	}))
	defer srv.Close()

	models, err := fetchProviderModels(context.Background(), srv.Client(), &v1.ModelProfile{
		Kind:    v1.ProviderKind_PROVIDER_KIND_CHATGPT,
		BaseUrl: srv.URL + "/v1",
	}, "test-oauth-token")
	if err != nil {
		t.Fatalf("fetchProviderModels: %v", err)
	}
	if len(models) != 1 || models[0].Id != "gpt-5.4" || models[0].DisplayName != "GPT-5.4" {
		t.Fatalf("unexpected parsed ChatGPT models: %+v", models)
	}
}

func mustParseQuery(t *testing.T, raw string) url.Values {
	t.Helper()
	u, err := url.Parse(raw)
	if err != nil {
		t.Fatalf("parse url: %v", err)
	}
	return u.Query()
}

// TestChatGPTWiderRefreshMarginAndExpiryPropagation verifies that tokens with less than the
// 30 minute margin are refreshed before dispatch, that the dispatch endpoint carries the token
// expiry in the internal extra header, and that internal headers are recognized.
func TestChatGPTWiderRefreshMarginAndExpiryPropagation(t *testing.T) {
	ctx := context.Background()
	tmpDir := t.TempDir()
	st, err := store.OpenSQLite(tmpDir + "/test.db")
	if err != nil {
		t.Fatalf("open sqlite: %v", err)
	}
	defer st.Close()
	vault, err := hcrypto.LoadOrInitVault(tmpDir)
	if err != nil {
		t.Fatalf("init vault: %v", err)
	}
	prof, err := st.UpsertModelProfile(ctx, &v1.ModelProfile{
		Id:           "chatgpt-margin",
		Name:         "ChatGPT",
		Kind:         v1.ProviderKind_PROVIDER_KIND_CHATGPT,
		BaseUrl:      "https://api.openai.com/v1",
		Model:        "gpt-5",
		Stream:       true,
		ExtraHeaders: map[string]string{"x-custom": "1"},
	}, nil)
	if err != nil {
		t.Fatalf("upsert profile: %v", err)
	}

	var refreshCalls atomic.Int32
	mockSrv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.URL.Path != "/oauth/token" {
			http.NotFound(w, r)
			return
		}
		refreshCalls.Add(1)
		_ = json.NewEncoder(w).Encode(map[string]any{
			"access_token":  "margin-access-refreshed",
			"refresh_token": "margin-refresh-2",
			"expires_in":    3600,
			"scope":         strings.Join(chatGPTScopes, " "),
		})
	}))
	defer mockSrv.Close()

	mgr := NewChatGPTOAuthManager(st, vault)
	mgr.httpClient = mockSrv.Client()
	mgr.tokenEndpoint = mockSrv.URL + "/oauth/token"
	now := time.Now()
	store := func(expiresIn time.Duration) {
		if err := mgr.saveCredential(ctx, prof.Id, &ChatGPTCredential{
			Subject:      "sub",
			ClientID:     "client",
			AccessToken:  "margin-access-initial",
			RefreshToken: "margin-refresh-1",
			ExpiresAt:    now.Add(expiresIn).Unix(),
			Scopes:       chatGPTScopes,
		}); err != nil {
			t.Fatalf("save credential: %v", err)
		}
	}

	// 45 minutes left: outside the 30 minute margin, no refresh.
	store(45 * time.Minute)
	tok, expMs, err := mgr.AccessTokenWithExpiry(ctx, prof.Id, false)
	if err != nil {
		t.Fatalf("AccessTokenWithExpiry: %v", err)
	}
	if tok != "margin-access-initial" || refreshCalls.Load() != 0 {
		t.Fatalf("expected no refresh with 45m left, refreshed=%d", refreshCalls.Load())
	}
	if expMs != now.Add(45*time.Minute).Unix()*1000 {
		t.Fatalf("unexpected expiry %d", expMs)
	}

	// 20 minutes left: inside the new 30 minute margin (would NOT refresh under the old 5m).
	store(20 * time.Minute)
	execSvc := NewExecutionService(st, vault, nil, nil, "http://127.0.0.1:8080", mgr)
	ep, err := execSvc.loadDecryptedModelEndpoint(ctx, prof.Id, false)
	if err != nil {
		t.Fatalf("loadDecryptedModelEndpoint: %v", err)
	}
	if refreshCalls.Load() != 1 || ep.ApiKey != "margin-access-refreshed" {
		t.Fatalf("expected refresh with 20m left, refreshed=%d", refreshCalls.Load())
	}
	got, err := strconv.ParseInt(ep.ExtraHeaders[ChatGPTTokenExpiresAtHeader], 10, 64)
	if err != nil {
		t.Fatalf("dispatch endpoint missing expiry header: %v (%v)", err, ep.ExtraHeaders)
	}
	if remaining := time.Until(time.UnixMilli(got)); remaining < 55*time.Minute || remaining > 61*time.Minute {
		t.Fatalf("unexpected dispatched expiry, remaining=%v", remaining)
	}
	if ep.ExtraHeaders["x-custom"] != "1" {
		t.Fatalf("profile extra headers lost: %v", ep.ExtraHeaders)
	}
	stored, err := st.GetModelProfile(ctx, prof.Id)
	if err != nil {
		t.Fatalf("GetModelProfile: %v", err)
	}
	if _, leaked := stored.Profile.ExtraHeaders[ChatGPTTokenExpiresAtHeader]; leaked {
		t.Fatalf("expiry header must not be persisted into the stored profile")
	}

	if !IsInternalEndpointHeader(ChatGPTTokenExpiresAtHeader) || IsInternalEndpointHeader("x-custom") {
		t.Fatalf("IsInternalEndpointHeader misclassified headers")
	}
	if chatGPTRefreshExpiryPrefix+strconv.FormatInt(got, 10) != "expires_at_unix_ms="+strconv.FormatInt(got, 10) {
		t.Fatalf("unexpected refresh expiry prefix")
	}
}
