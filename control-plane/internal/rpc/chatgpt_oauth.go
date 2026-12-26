package rpc

import (
	"context"
	"crypto"
	"crypto/rand"
	"crypto/rsa"
	"crypto/sha256"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/diag"
	"io"
	"math/big"
	"net"
	"net/http"
	"net/url"
	"strings"
	"sync"
	"time"

	"github.com/google/uuid"
	hcrypto "github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/crypto"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

const (
	chatGPTIssuer                = "https://auth.openai.com"
	chatGPTAuthorizeEndpoint     = "https://auth.openai.com/api/accounts/authorize"
	chatGPTTokenEndpoint         = "https://auth.openai.com/api/accounts/oauth/token"
	chatGPTDiscoveryURL          = "https://auth.openai.com/.well-known/openid-configuration"
	chatGPTFallbackJWKSURL       = "https://auth.openai.com/.well-known/jwks.json"
	chatGPTFallbackRevocationURL = "https://auth.openai.com/oauth/revoke"
	chatGPTResource              = "https://api.openai.com/v1"
	chatGPTAPIBase               = "https://api.openai.com/v1"
	chatGPTRegistrationClientID  = "dynamic_agent_client"
	chatGPTAgentName             = "HarnessGroup"
	chatGPTPlanScope             = "chatgpt.tokens.use.direct"
	chatGPTHostIDMetaKey         = "chatgpt.extAgentHostID"
)

var chatGPTScopes = []string{
	"openid",
	"profile",
	"email",
	"offline_access",
	"resource.invoke",
	chatGPTPlanScope,
}

var chatGPTTerminalRefreshCodes = map[string]bool{
	"invalid_grant":             true,
	"invalid_refresh_token":     true,
	"token_expired":             true,
	"refresh_token_expired":     true,
	"refresh_token_invalidated": true,
	"refresh_token_reused":      true,
	"invalid_client":            true,
}

// ChatGPTCredential is stored AES-256-GCM encrypted in SQLite on the Control Plane ONLY.
// It is NEVER returned to any client RPC and NEVER logged.
type ChatGPTCredential struct {
	Email        string   `json:"email,omitempty"`
	Subject      string   `json:"subject"`
	ClientID     string   `json:"client_id"`
	IDToken      string   `json:"id_token"`
	AccessToken  string   `json:"access_token"`
	RefreshToken string   `json:"refresh_token,omitempty"`
	ExpiresAt    int64    `json:"expires_at"` // Unix seconds
	Scopes       []string `json:"scopes"`
	SavedAt      int64    `json:"saved_at"` // Unix seconds
}

func (c *ChatGPTCredential) PlanUsageEnabled() bool {
	if c == nil {
		return false
	}
	for _, s := range c.Scopes {
		if s == chatGPTPlanScope {
			return true
		}
	}
	return false
}

func (c *ChatGPTCredential) HasUsableTokens() bool {
	if c == nil {
		return false
	}
	return c.AccessToken != "" || c.RefreshToken != ""
}

func (c *ChatGPTCredential) NeedsRefresh(now time.Time, margin time.Duration) bool {
	if c == nil {
		return true
	}
	return time.Unix(c.ExpiresAt, 0).Sub(now) < margin
}

// ChatGPTRegistration preserves the per-user dynamically registered client_id across sign-out.
type ChatGPTRegistration struct {
	ClientID string `json:"client_id"`
	Email    string `json:"email,omitempty"`
	Subject  string `json:"subject,omitempty"`
}

type pendingChatGPTAuth struct {
	ProfileID        string
	RedirectURI      string
	State            string
	Nonce            string
	Verifier         string
	ExpectedClientID string
	CreatedAt        time.Time
}

type chatGPTRefreshCall struct {
	done chan struct{}
	cred *ChatGPTCredential
	err  error
}

// ChatGPTOAuthManager owns the Sign in with ChatGPT (SIWC) flow, vault storage,
// JWT verification, automatic token refresh, and remote revocation on the Control Plane.
type ChatGPTOAuthManager struct {
	reasoningCatalog sync.Map // profile ID -> reasoningSnapshot
	store            store.Store
	vault            *hcrypto.Vault
	modelSync        *ServerModelSync

	httpClient            *http.Client
	issuer                string
	authorizeEndpoint     string
	tokenEndpoint         string
	discoveryURL          string
	fallbackJWKSURL       string
	fallbackRevocationURL string
	now                   func() time.Time

	mu           sync.Mutex
	pending      map[string]*pendingChatGPTAuth
	refreshing   map[string]*chatGPTRefreshCall
	jwksCache    []byte
	jwksCachedAt time.Time
}

func NewChatGPTOAuthManager(st store.Store, vault *hcrypto.Vault) *ChatGPTOAuthManager {
	return &ChatGPTOAuthManager{
		store: st,
		vault: vault,
		httpClient: &http.Client{
			Timeout: 30 * time.Second,
		},
		issuer:                chatGPTIssuer,
		authorizeEndpoint:     chatGPTAuthorizeEndpoint,
		tokenEndpoint:         chatGPTTokenEndpoint,
		discoveryURL:          chatGPTDiscoveryURL,
		fallbackJWKSURL:       chatGPTFallbackJWKSURL,
		fallbackRevocationURL: chatGPTFallbackRevocationURL,
		now:                   time.Now,
		pending:               make(map[string]*pendingChatGPTAuth),
		refreshing:            make(map[string]*chatGPTRefreshCall),
	}
}

func (m *ChatGPTOAuthManager) hostID(ctx context.Context) (string, error) {
	if existing, err := m.store.GetMeta(ctx, chatGPTHostIDMetaKey); err == nil && strings.HasPrefix(existing, "urn:uuid:") {
		return existing, nil
	}
	id := "urn:uuid:" + strings.ToLower(uuid.NewString())
	if err := m.store.SetMeta(ctx, chatGPTHostIDMetaKey, id); err != nil {
		return "", err
	}
	return id, nil
}

func validateLoopbackRedirectURI(raw string) error {
	u, err := url.Parse(strings.TrimSpace(raw))
	if err != nil || u.Scheme != "http" || u.Path != "/auth/callback" {
		return errors.New("回调地址必须是本地回环地址（http://127.0.0.1:<port>/auth/callback）")
	}
	host := u.Hostname()
	if host != "127.0.0.1" && host != "localhost" && host != "::1" {
		if ip := net.ParseIP(host); ip == nil || !ip.IsLoopback() {
			return errors.New("回调地址必须是本地回环地址")
		}
	}
	return nil
}

func randomURLSafe(numBytes int) (string, error) {
	buf := make([]byte, numBytes)
	if _, err := io.ReadFull(rand.Reader, buf); err != nil {
		return "", err
	}
	return base64.RawURLEncoding.EncodeToString(buf), nil
}

func pkceS256Challenge(verifier string) string {
	sum := sha256.Sum256([]byte(verifier))
	return base64.RawURLEncoding.EncodeToString(sum[:])
}

// formEncode matches RFC 3986 unreserved characters (identical to HarnessStudio's ChatGPTOAuth.formEncode).
func oauthFormEncode(s string) string {
	var b strings.Builder
	for i := 0; i < len(s); i++ {
		c := s[i]
		if (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') ||
			c == '-' || c == '.' || c == '_' || c == '~' {
			b.WriteByte(c)
		} else {
			fmt.Fprintf(&b, "%%%02X", c)
		}
	}
	return b.String()
}

func encodeOAuthForm(pairs [][2]string) string {
	parts := make([]string, 0, len(pairs))
	for _, kv := range pairs {
		parts = append(parts, kv[0]+"="+oauthFormEncode(kv[1]))
	}
	return strings.Join(parts, "&")
}

func (m *ChatGPTOAuthManager) loadOAuthState(ctx context.Context, profileID string) (*ChatGPTCredential, *ChatGPTRegistration, error) {
	rec, err := m.store.GetChatGPTOAuth(ctx, profileID)
	if errors.Is(err, store.ErrNotFound) {
		return nil, nil, nil
	}
	if err != nil {
		return nil, nil, err
	}
	var cred *ChatGPTCredential
	if rec.EncryptedCredential != "" {
		plain, err := m.vault.Decrypt(rec.EncryptedCredential)
		if err != nil {
			return nil, nil, fmt.Errorf("解密 ChatGPT 凭证失败: %w", err)
		}
		var c ChatGPTCredential
		if err := json.Unmarshal([]byte(plain), &c); err == nil {
			cred = &c
		}
	}
	var reg *ChatGPTRegistration
	if rec.EncryptedRegistration != "" {
		plain, err := m.vault.Decrypt(rec.EncryptedRegistration)
		if err != nil {
			return nil, nil, fmt.Errorf("解密 ChatGPT 注册信息失败: %w", err)
		}
		var r ChatGPTRegistration
		if err := json.Unmarshal([]byte(plain), &r); err == nil && r.ClientID != "" {
			reg = &r
		}
	}
	return cred, reg, nil
}

func (m *ChatGPTOAuthManager) saveCredential(ctx context.Context, profileID string, cred *ChatGPTCredential) error {
	raw, err := json.Marshal(cred)
	if err != nil {
		return err
	}
	enc, err := m.vault.Encrypt(string(raw))
	if err != nil {
		return err
	}
	return m.store.SaveChatGPTOAuthCredential(ctx, profileID, enc)
}

func (m *ChatGPTOAuthManager) saveRegistration(ctx context.Context, profileID string, reg *ChatGPTRegistration) error {
	raw, err := json.Marshal(reg)
	if err != nil {
		return err
	}
	enc, err := m.vault.Encrypt(string(raw))
	if err != nil {
		return err
	}
	return m.store.SaveChatGPTOAuthRegistration(ctx, profileID, enc)
}

// StartAuth prepares PKCE + state + nonce on the Control Plane and returns the OpenAI authorize URL.
func (m *ChatGPTOAuthManager) StartAuth(ctx context.Context, profileID, redirectURI string, forceConsent bool) (string, string, error) {
	profileID = strings.TrimSpace(profileID)
	if profileID == "" {
		return "", "", errors.New("profile_id 不能为空")
	}
	if err := validateLoopbackRedirectURI(redirectURI); err != nil {
		return "", "", err
	}
	stored, err := m.store.GetModelProfile(ctx, profileID)
	if errors.Is(err, store.ErrNotFound) {
		return "", "", errors.New("模型配置不存在，请先保存配置后再登录 ChatGPT")
	}
	if err != nil {
		return "", "", err
	}
	if stored.Profile.Kind != v1.ProviderKind_PROVIDER_KIND_CHATGPT {
		return "", "", errors.New("当前模型配置不是 ChatGPT 登录类型")
	}

	hostID, err := m.hostID(ctx)
	if err != nil {
		return "", "", err
	}
	prevCred, reg, err := m.loadOAuthState(ctx, profileID)
	if err != nil {
		return "", "", err
	}

	state, err := randomURLSafe(32)
	if err != nil {
		return "", "", err
	}
	nonce, err := randomURLSafe(32)
	if err != nil {
		return "", "", err
	}
	verifier, err := randomURLSafe(32)
	if err != nil {
		return "", "", err
	}
	challenge := pkceS256Challenge(verifier)

	var params [][2]string
	expectedClientID := ""
	if reg != nil && reg.ClientID != "" {
		expectedClientID = reg.ClientID
		params = append(params, [2]string{"client_id", reg.ClientID})
	} else {
		params = append(params,
			[2]string{"client_id", chatGPTRegistrationClientID},
			[2]string{"agent_name_hint", chatGPTAgentName},
		)
	}
	params = append(params, [2]string{"ext_agent_host_id", hostID})
	if expectedClientID != "" {
		if prevCred != nil && prevCred.IDToken != "" {
			params = append(params, [2]string{"id_token_hint", prevCred.IDToken})
		}
		loginHint := ""
		if prevCred != nil && prevCred.Email != "" {
			loginHint = prevCred.Email
		} else if reg != nil && reg.Email != "" {
			loginHint = reg.Email
		}
		if loginHint != "" {
			params = append(params, [2]string{"login_hint", loginHint})
		}
	}
	params = append(params,
		[2]string{"response_type", "code"},
		[2]string{"redirect_uri", redirectURI},
		[2]string{"scope", strings.Join(chatGPTScopes, " ")},
		[2]string{"resource", chatGPTResource},
		[2]string{"state", state},
		[2]string{"nonce", nonce},
		[2]string{"code_challenge_method", "S256"},
		[2]string{"code_challenge", challenge},
	)
	if forceConsent {
		params = append(params, [2]string{"prompt", "consent"})
	}

	authURL := m.authorizeEndpoint + "?" + encodeOAuthForm(params)

	now := m.now()
	m.mu.Lock()
	for k, v := range m.pending {
		if now.Sub(v.CreatedAt) > 10*time.Minute {
			delete(m.pending, k)
		}
	}
	m.pending[state] = &pendingChatGPTAuth{
		ProfileID:        profileID,
		RedirectURI:      redirectURI,
		State:            state,
		Nonce:            nonce,
		Verifier:         verifier,
		ExpectedClientID: expectedClientID,
		CreatedAt:        now,
	}
	m.mu.Unlock()

	return authURL, state, nil
}

// CompleteAuth exchanges the authorization code on the Control Plane, verifies the ID token,
// encrypts and stores tokens in SQLite, and returns ONLY safe ModelProfile metadata.
func (m *ChatGPTOAuthManager) CompleteAuth(
	ctx context.Context,
	profileID, state, code, callbackClientID, callbackScope string,
) (*v1.ModelProfile, error) {
	profileID = strings.TrimSpace(profileID)
	state = strings.TrimSpace(state)
	code = strings.TrimSpace(code)
	callbackClientID = strings.TrimSpace(callbackClientID)
	if profileID == "" || state == "" || code == "" {
		return nil, errors.New("缺少授权回调参数（profile_id / state / code）")
	}

	m.mu.Lock()
	pend, ok := m.pending[state]
	if ok {
		delete(m.pending, state)
	}
	m.mu.Unlock()

	if !ok || pend.ProfileID != profileID {
		return nil, errors.New("授权回调校验失败（state 不符），请重试")
	}
	if m.now().Sub(pend.CreatedAt) > 10*time.Minute {
		return nil, errors.New("授权会话已过期，请重试")
	}

	_, reg, err := m.loadOAuthState(ctx, profileID)
	if err != nil {
		return nil, err
	}

	var clientID string
	if reg != nil && reg.ClientID != "" {
		if callbackClientID != "" && callbackClientID != reg.ClientID {
			return nil, errors.New("授权回调返回的 client_id 与已保存的不一致，已拒绝")
		}
		clientID = reg.ClientID
	} else {
		if callbackClientID == "" || callbackClientID == chatGPTRegistrationClientID {
			return nil, errors.New("注册未完成：回调中没有返回 client_id，请重试")
		}
		clientID = callbackClientID
		// Persist issued client_id even before code exchange so a retry does not re-register.
		if err := m.saveRegistration(ctx, profileID, &ChatGPTRegistration{ClientID: clientID}); err != nil {
			return nil, err
		}
	}

	tokens, err := m.postTokenEndpoint(ctx, [][2]string{
		{"grant_type", "authorization_code"},
		{"client_id", clientID},
		{"code", code},
		{"code_verifier", pend.Verifier},
		{"redirect_uri", pend.RedirectURI},
		{"resource", chatGPTResource},
	})
	if err != nil {
		return nil, err
	}
	if tokens.IDToken == "" {
		return nil, errors.New("身份令牌校验失败：没有返回身份令牌")
	}
	if err := m.verifyIDTokenSignature(ctx, tokens.IDToken); err != nil {
		return nil, err
	}
	_, claims, _, _, err := decodeJWT(tokens.IDToken)
	if err != nil {
		return nil, errors.New("身份令牌校验失败：格式无效")
	}
	subject, email, err := validateJWTClaims(claims, m.issuer, clientID, pend.Nonce, m.now())
	if err != nil {
		return nil, err
	}
	if reg != nil && reg.Subject != "" && reg.Subject != subject {
		return nil, errors.New("浏览器中登录的账号与这个配置已绑定的 ChatGPT 账号不同")
	}

	scopes := tokens.Scopes
	if len(scopes) == 0 && strings.TrimSpace(callbackScope) != "" {
		scopes = strings.FieldsFunc(callbackScope, func(r rune) bool { return r == ' ' || r == '+' })
	}
	now := m.now()
	expiresAt := now.Add(time.Duration(tokens.ExpiresIn) * time.Second).Unix()
	cred := &ChatGPTCredential{
		Email:        email,
		Subject:      subject,
		ClientID:     clientID,
		IDToken:      tokens.IDToken,
		AccessToken:  tokens.AccessToken,
		RefreshToken: tokens.RefreshToken,
		ExpiresAt:    expiresAt,
		Scopes:       scopes,
		SavedAt:      now.Unix(),
	}
	if err := m.saveRegistration(ctx, profileID, &ChatGPTRegistration{
		ClientID: clientID,
		Email:    email,
		Subject:  subject,
	}); err != nil {
		return nil, err
	}
	if err := m.saveCredential(ctx, profileID, cred); err != nil {
		return nil, err
	}
	return m.store.UpdateModelProfileOAuthStatus(
		ctx,
		profileID,
		cred.HasUsableTokens(),
		cred.Email,
		cred.PlanUsageEnabled(),
		expiresAt*1000,
		false,
	)
}

// AccessToken returns a valid in-memory access token for inference or model listing,
// automatically refreshing near expiry (serialized per profileID).
func (m *ChatGPTOAuthManager) AccessToken(ctx context.Context, profileID string, forceRefresh bool) (string, error) {
	token, _, err := m.AccessTokenWithExpiry(ctx, profileID, forceRefresh)
	return token, err
}

// chatGPTAccessTokenRefreshMargin is how long before expiry a stored ChatGPT access token is
// proactively refreshed before it is handed to a worker. Workers may run long tool calls
// (e.g. waiting on CI for 10+ minutes) between model requests, so a 5 minute margin let
// tokens expire mid-run; the ChatGPT backend answers an expired token with a generic HTTP 400.
const chatGPTAccessTokenRefreshMargin = 30 * time.Minute

// ChatGPTTokenExpiresAtHeader carries the dispatched ChatGPT access token's expiry (Unix
// milliseconds, not a secret) to the worker inside ModelEndpoint.extra_headers. It is an
// internal transport key: the worker strips it before sending any provider request, and
// Control-Plane-side provider calls skip x-harness-* keys (see IsInternalEndpointHeader).
const ChatGPTTokenExpiresAtHeader = "x-harness-chatgpt-token-expires-at-unix-ms"

// chatGPTRefreshExpiryPrefix prefixes the token expiry carried in TokenRefreshResponse.error
// on successful refreshes (see tunnel_service.go).
const chatGPTRefreshExpiryPrefix = "expires_at_unix_ms="

// IsInternalEndpointHeader reports whether an endpoint extra header is HarnessGroup-internal
// metadata that must never be forwarded to a model provider.
func IsInternalEndpointHeader(name string) bool {
	return strings.HasPrefix(strings.ToLower(strings.TrimSpace(name)), "x-harness-")
}

// AccessTokenWithExpiry is AccessToken plus the access token's expiry as Unix milliseconds
// (0 when unknown), so callers can tell workers when the token expires.
func (m *ChatGPTOAuthManager) AccessTokenWithExpiry(ctx context.Context, profileID string, forceRefresh bool) (token string, expiresAt int64, retErr error) {
	refreshed := false
	var remainingBefore any
	defer func() {
		fields := map[string]any{
			"profile_id":                 profileID,
			"force_refresh":              forceRefresh,
			"refreshed":                  refreshed,
			"success":                    retErr == nil,
			"expiry_remaining_before_ms": remainingBefore,
			"expiry_remaining_ms":        diag.RemainingMs(expiresAt),
			"purpose":                    map[bool]string{true: "worker_refresh_request", false: "dispatch_or_control_use"}[forceRefresh],
		}
		if retErr != nil {
			fields["error"] = retErr.Error()
		}
		diag.Log("chatgpt_token_access", fields)
	}()
	cred, _, err := m.loadOAuthState(ctx, profileID)
	if err != nil {
		return "", 0, err
	}
	if m.modelSync != nil && m.modelSync.Active() {
		if !forceRefresh && cred != nil && cred.HasUsableTokens() && cred.PlanUsageEnabled() && cred.AccessToken != "" && !cred.NeedsRefresh(m.now(), chatGPTAccessTokenRefreshMargin) {
			return cred.AccessToken, cred.ExpiresAt * 1000, nil
		}
		if cred != nil && cred.ExpiresAt > 0 {
			remainingBefore = cred.ExpiresAt*1000 - m.now().UnixMilli()
		}
		refreshed = true
		return m.modelSync.FetchOAuthToken(ctx, profileID, forceRefresh)
	}
	if cred == nil {
		return "", 0, errors.New("还没有登录 ChatGPT。请在 设置 → 模型 中点「使用 ChatGPT 登录」。")
	}
	if !cred.HasUsableTokens() {
		return "", 0, errors.New("ChatGPT 登录已失效，请在 设置 → 模型 中重新登录。")
	}
	if !cred.PlanUsageEnabled() {
		return "", 0, errors.New("已登录 ChatGPT，但没有授权使用 ChatGPT 套餐额度。请在 设置 → 模型 中点「重新授权」。")
	}
	if !forceRefresh && cred.AccessToken != "" && !cred.NeedsRefresh(m.now(), chatGPTAccessTokenRefreshMargin) {
		return cred.AccessToken, cred.ExpiresAt * 1000, nil
	}
	if cred.ExpiresAt > 0 {
		remainingBefore = cred.ExpiresAt*1000 - m.now().UnixMilli()
	}
	refreshed = true
	updated, err := m.Refresh(ctx, profileID)
	if err != nil {
		return "", 0, err
	}
	return updated.AccessToken, updated.ExpiresAt * 1000, nil
}

// Refresh refreshes the access token for profileID, deduplicating concurrent refresh calls.
func (m *ChatGPTOAuthManager) Refresh(ctx context.Context, profileID string) (*ChatGPTCredential, error) {
	m.mu.Lock()
	if call, ok := m.refreshing[profileID]; ok {
		m.mu.Unlock()
		select {
		case <-call.done:
			return call.cred, call.err
		case <-ctx.Done():
			return nil, ctx.Err()
		}
	}
	call := &chatGPTRefreshCall{done: make(chan struct{})}
	m.refreshing[profileID] = call
	m.mu.Unlock()

	cred, err := m.doRefresh(ctx, profileID)

	m.mu.Lock()
	call.cred = cred
	call.err = err
	close(call.done)
	delete(m.refreshing, profileID)
	m.mu.Unlock()

	return cred, err
}

func (m *ChatGPTOAuthManager) doRefresh(ctx context.Context, profileID string) (*ChatGPTCredential, error) {
	cred, _, err := m.loadOAuthState(ctx, profileID)
	if err != nil {
		return nil, err
	}
	if cred == nil {
		return nil, errors.New("还没有登录 ChatGPT。请在 设置 → 模型 中点「使用 ChatGPT 登录」。")
	}
	if cred.RefreshToken == "" {
		if cred.AccessToken == "" || cred.NeedsRefresh(m.now(), 0) {
			return nil, errors.New("ChatGPT 登录已失效，请在 设置 → 模型 中重新登录。")
		}
		return cred, nil
	}

	tokens, err := m.postTokenEndpoint(ctx, [][2]string{
		{"grant_type", "refresh_token"},
		{"client_id", cred.ClientID},
		{"refresh_token", cred.RefreshToken},
		{"resource", chatGPTResource},
	})
	if err != nil {
		var te *chatGPTTokenEndpointError
		if errors.As(err, &te) && chatGPTTerminalRefreshCodes[te.Code] {
			cleared := *cred
			cleared.AccessToken = ""
			cleared.RefreshToken = ""
			cleared.ExpiresAt = 0
			_ = m.saveCredential(ctx, profileID, &cleared)
			_, _ = m.store.UpdateModelProfileOAuthStatus(ctx, profileID, false, cleared.Email, false, 0, true)
			return nil, errors.New("ChatGPT 登录已失效，请在 设置 → 模型 中重新登录。")
		}
		return nil, err
	}

	now := m.now()
	updated := *cred
	updated.AccessToken = tokens.AccessToken
	if tokens.RefreshToken != "" {
		updated.RefreshToken = tokens.RefreshToken
	}
	if tokens.IDToken != "" {
		updated.IDToken = tokens.IDToken
	}
	if len(tokens.Scopes) > 0 {
		updated.Scopes = tokens.Scopes
	}
	updated.ExpiresAt = now.Add(time.Duration(tokens.ExpiresIn) * time.Second).Unix()
	updated.SavedAt = now.Unix()

	if err := m.saveCredential(ctx, profileID, &updated); err != nil {
		return nil, err
	}
	_, _ = m.store.UpdateModelProfileOAuthStatus(
		ctx,
		profileID,
		updated.HasUsableTokens(),
		updated.Email,
		updated.PlanUsageEnabled(),
		updated.ExpiresAt*1000,
		false,
	)
	return &updated, nil
}

// SignOut revokes the refresh token (best-effort with retries) and clears tokens while preserving registration.
func (m *ChatGPTOAuthManager) SignOut(ctx context.Context, profileID string) (*v1.ModelProfile, bool, error) {
	cred, _, err := m.loadOAuthState(ctx, profileID)
	if err != nil {
		return nil, false, err
	}
	confirmed := true
	if cred != nil && cred.RefreshToken != "" {
		confirmed = false
		endpoint := m.revocationEndpoint(ctx)
		body := encodeOAuthForm([][2]string{
			{"token", cred.RefreshToken},
			{"token_type_hint", "refresh_token"},
			{"client_id", cred.ClientID},
		})
		for attempt := 0; attempt < 3; attempt++ {
			req, reqErr := http.NewRequestWithContext(ctx, http.MethodPost, endpoint, strings.NewReader(body))
			if reqErr == nil {
				req.Header.Set("Content-Type", "application/x-www-form-urlencoded")
				req.Header.Set("Accept", "application/json")
				resp, doErr := m.httpClient.Do(req)
				if doErr == nil {
					_, _ = io.Copy(io.Discard, io.LimitReader(resp.Body, 4096))
					resp.Body.Close()
					if resp.StatusCode == http.StatusOK {
						confirmed = true
						break
					}
					if resp.StatusCode < 500 {
						break
					}
				}
			}
			select {
			case <-ctx.Done():
				break
			case <-time.After(time.Duration(300*(attempt+1)) * time.Millisecond):
			}
		}
	}
	if err := m.store.DeleteChatGPTOAuthCredential(ctx, profileID); err != nil {
		return nil, confirmed, err
	}
	prof, err := m.store.UpdateModelProfileOAuthStatus(ctx, profileID, false, "", false, 0, false)
	if err != nil {
		return nil, confirmed, err
	}
	return prof, confirmed, nil
}

type chatGPTTokenResponse struct {
	AccessToken  string
	RefreshToken string
	IDToken      string
	ExpiresIn    int
	Scopes       []string
}

type chatGPTTokenEndpointError struct {
	Status  int
	Code    string
	Message string
}

func (e *chatGPTTokenEndpointError) Error() string {
	codePart := ""
	if e.Code != "" {
		codePart = "，" + e.Code
	}
	msgPart := ""
	if e.Message != "" {
		msgPart = "：" + e.Message
	}
	return fmt.Sprintf("获取令牌失败（HTTP %d%s）%s", e.Status, codePart, msgPart)
}

func (m *ChatGPTOAuthManager) postTokenEndpoint(ctx context.Context, form [][2]string) (*chatGPTTokenResponse, error) {
	bodyStr := encodeOAuthForm(form)
	req, err := http.NewRequestWithContext(ctx, http.MethodPost, m.tokenEndpoint, strings.NewReader(bodyStr))
	if err != nil {
		return nil, err
	}
	req.Header.Set("Content-Type", "application/x-www-form-urlencoded")
	req.Header.Set("Accept", "application/json")

	resp, err := m.httpClient.Do(req)
	if err != nil {
		return nil, fmt.Errorf("无法连接 OpenAI 授权服务: %w", err)
	}
	defer resp.Body.Close()
	data, err := io.ReadAll(io.LimitReader(resp.Body, 1<<20))
	if err != nil {
		return nil, err
	}

	var obj map[string]any
	_ = json.Unmarshal(data, &obj)

	access, _ := obj["access_token"].(string)
	if resp.StatusCode < 200 || resp.StatusCode >= 300 || access == "" {
		code, _ := obj["error"].(string)
		if code == "" {
			if errObj, ok := obj["error"].(map[string]any); ok {
				code, _ = errObj["code"].(string)
			}
		}
		desc, _ := obj["error_description"].(string)
		if desc == "" {
			if errObj, ok := obj["error"].(map[string]any); ok {
				desc, _ = errObj["message"].(string)
			}
		}
		if desc == "" {
			desc, _ = obj["detail"].(string)
		}
		if len(desc) > 200 {
			desc = desc[:200]
		}
		return nil, &chatGPTTokenEndpointError{Status: resp.StatusCode, Code: code, Message: desc}
	}

	expiresIn := 3600
	if v, ok := obj["expires_in"].(float64); ok && v > 0 {
		expiresIn = int(v)
	}
	refresh, _ := obj["refresh_token"].(string)
	idToken, _ := obj["id_token"].(string)
	var scopes []string
	if sc, ok := obj["scope"].(string); ok && strings.TrimSpace(sc) != "" {
		scopes = strings.Fields(sc)
	}
	return &chatGPTTokenResponse{
		AccessToken:  access,
		RefreshToken: refresh,
		IDToken:      idToken,
		ExpiresIn:    expiresIn,
		Scopes:       scopes,
	}, nil
}

func (m *ChatGPTOAuthManager) discovery(ctx context.Context) map[string]any {
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, m.discoveryURL, nil)
	if err != nil {
		return nil
	}
	resp, err := m.httpClient.Do(req)
	if err != nil {
		return nil
	}
	defer resp.Body.Close()
	if resp.StatusCode != http.StatusOK {
		return nil
	}
	data, err := io.ReadAll(io.LimitReader(resp.Body, 512<<10))
	if err != nil {
		return nil
	}
	var obj map[string]any
	if json.Unmarshal(data, &obj) != nil {
		return nil
	}
	return obj
}

func (m *ChatGPTOAuthManager) revocationEndpoint(ctx context.Context) string {
	if d := m.discovery(ctx); d != nil {
		if ep, ok := d["revocation_endpoint"].(string); ok && strings.HasPrefix(ep, "http") {
			return ep
		}
	}
	return m.fallbackRevocationURL
}

func (m *ChatGPTOAuthManager) verifyIDTokenSignature(ctx context.Context, jwt string) error {
	m.mu.Lock()
	cached := m.jwksCache
	m.mu.Unlock()
	if len(cached) > 0 && verifyRS256JWT(jwt, cached) == nil {
		return nil
	}

	jwksURL := m.fallbackJWKSURL
	if d := m.discovery(ctx); d != nil {
		if s, ok := d["jwks_uri"].(string); ok && strings.HasPrefix(s, "http") {
			jwksURL = s
		}
	}
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, jwksURL, nil)
	if err != nil {
		return err
	}
	resp, err := m.httpClient.Do(req)
	if err != nil {
		return fmt.Errorf("身份令牌校验失败：无法获取签名公钥: %w", err)
	}
	defer resp.Body.Close()
	data, err := io.ReadAll(io.LimitReader(resp.Body, 1<<20))
	if err != nil {
		return err
	}
	if err := verifyRS256JWT(jwt, data); err != nil {
		return err
	}
	m.mu.Lock()
	m.jwksCache = data
	m.jwksCachedAt = m.now()
	m.mu.Unlock()
	return nil
}

func decodeJWT(jwt string) (header map[string]any, claims map[string]any, signingInput []byte, signature []byte, err error) {
	parts := strings.Split(jwt, ".")
	if len(parts) != 3 {
		return nil, nil, nil, nil, errors.New("invalid jwt parts")
	}
	hb, err := base64.RawURLEncoding.DecodeString(parts[0])
	if err != nil {
		return nil, nil, nil, nil, err
	}
	cb, err := base64.RawURLEncoding.DecodeString(parts[1])
	if err != nil {
		return nil, nil, nil, nil, err
	}
	sb, err := base64.RawURLEncoding.DecodeString(parts[2])
	if err != nil {
		return nil, nil, nil, nil, err
	}
	if err := json.Unmarshal(hb, &header); err != nil {
		return nil, nil, nil, nil, err
	}
	if err := json.Unmarshal(cb, &claims); err != nil {
		return nil, nil, nil, nil, err
	}
	return header, claims, []byte(parts[0] + "." + parts[1]), sb, nil
}

func validateJWTClaims(claims map[string]any, issuer, clientID, nonce string, now time.Time) (subject string, email string, err error) {
	if iss, _ := claims["iss"].(string); iss != issuer {
		return "", "", errors.New("身份令牌校验失败：签发方不符")
	}
	audMatched := false
	switch a := claims["aud"].(type) {
	case string:
		audMatched = a == clientID
	case []any:
		for _, item := range a {
			if s, ok := item.(string); ok && s == clientID {
				audMatched = true
				break
			}
		}
	}
	if !audMatched {
		return "", "", errors.New("身份令牌校验失败：受众（client_id）不符")
	}
	exp, ok := claims["exp"].(float64)
	if !ok || exp <= float64(now.Unix()-60) {
		return "", "", errors.New("身份令牌校验失败：已过期")
	}
	if nonce != "" {
		if n, _ := claims["nonce"].(string); n != nonce {
			return "", "", errors.New("身份令牌校验失败：nonce 不符")
		}
	}
	sub, _ := claims["sub"].(string)
	if sub == "" {
		return "", "", errors.New("身份令牌校验失败：缺少 sub")
	}
	em, _ := claims["email"].(string)
	return sub, em, nil
}

func verifyRS256JWT(jwt string, jwksData []byte) error {
	header, _, signingInput, sig, err := decodeJWT(jwt)
	if err != nil {
		return errors.New("身份令牌校验失败：格式无效")
	}
	if alg, _ := header["alg"].(string); alg != "RS256" {
		return errors.New("身份令牌校验失败：不支持的签名算法")
	}
	kid, _ := header["kid"].(string)

	var jwks struct {
		Keys []struct {
			Kty string `json:"kty"`
			Kid string `json:"kid"`
			N   string `json:"n"`
			E   string `json:"e"`
		} `json:"keys"`
	}
	if err := json.Unmarshal(jwksData, &jwks); err != nil {
		return errors.New("身份令牌校验失败：无法读取签名公钥")
	}

	digest := sha256.Sum256(signingInput)
	for _, k := range jwks.Keys {
		if k.Kty != "RSA" {
			continue
		}
		if kid != "" && k.Kid != kid {
			continue
		}
		nb, err1 := base64.RawURLEncoding.DecodeString(k.N)
		eb, err2 := base64.RawURLEncoding.DecodeString(k.E)
		if err1 != nil || err2 != nil || len(nb) == 0 || len(eb) == 0 {
			continue
		}
		eVal := new(big.Int).SetBytes(eb)
		if !eVal.IsInt64() {
			continue
		}
		pub := &rsa.PublicKey{
			N: new(big.Int).SetBytes(nb),
			E: int(eVal.Int64()),
		}
		if rsa.VerifyPKCS1v15(pub, crypto.SHA256, digest[:], sig) == nil {
			return nil
		}
	}
	return errors.New("身份令牌校验失败：签名校验失败")
}
