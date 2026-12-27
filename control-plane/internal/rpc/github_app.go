package rpc

import (
	"context"
	"crypto"
	"crypto/rand"
	"crypto/rsa"
	"crypto/sha256"
	"crypto/x509"
	"encoding/base64"
	"encoding/hex"
	"encoding/json"
	"encoding/pem"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"strconv"
	"strings"
	"sync"
	"time"

	"connectrpc.com/connect"
	hcrypto "github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/crypto"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

const (
	defaultGitHubAPIBaseURL = "https://api.github.com"
	defaultGitHubWebBaseURL = "https://github.com"
	githubTokenRefreshSkew  = 5 * time.Minute
	githubInstallStateTTL   = 15 * time.Minute
)

type pendingGitHubInstall struct {
	RedirectURI string
	CreatedAt   time.Time
}

// GitHubAppManager holds the GitHub App configuration (PEM encrypted in SQLite via Vault),
// signs RS256 App JWTs, and silently mints/caches 1-hour Installation Tokens for workers.
// Users authorize once by installing the App; subsequent task runs never require re-login.
type GitHubAppManager struct {
	store      store.Store
	vault      *hcrypto.Vault
	httpClient *http.Client
	apiBaseURL string
	webBaseURL string
	nowFn      func() time.Time

	mu              sync.Mutex
	cachedToken     string
	cachedExpiresAt time.Time
	cachedInstallID string
	lastError       string
	pendingStates   map[string]pendingGitHubInstall
}

func NewGitHubAppManager(st store.Store, vault *hcrypto.Vault) *GitHubAppManager {
	return &GitHubAppManager{
		store:         st,
		vault:         vault,
		httpClient:    &http.Client{Timeout: 20 * time.Second},
		apiBaseURL:    defaultGitHubAPIBaseURL,
		webBaseURL:    defaultGitHubWebBaseURL,
		nowFn:         time.Now,
		pendingStates: make(map[string]pendingGitHubInstall),
	}
}

func (m *GitHubAppManager) now() time.Time {
	if m.nowFn != nil {
		return m.nowFn()
	}
	return time.Now()
}

// parseRSAPrivateKey parses PKCS#1 ("RSA PRIVATE KEY") or PKCS#8 ("PRIVATE KEY") PEM private keys.
func parseRSAPrivateKey(pemText string) (*rsa.PrivateKey, error) {
	trimmed := strings.TrimSpace(pemText)
	if trimmed == "" {
		return nil, errors.New("private key PEM is empty")
	}
	block, _ := pem.Decode([]byte(trimmed))
	if block == nil {
		return nil, errors.New("invalid PEM format: expected BEGIN RSA PRIVATE KEY or BEGIN PRIVATE KEY")
	}
	if key, err := x509.ParsePKCS1PrivateKey(block.Bytes); err == nil {
		return key, nil
	}
	if parsed, err := x509.ParsePKCS8PrivateKey(block.Bytes); err == nil {
		if rsaKey, ok := parsed.(*rsa.PrivateKey); ok {
			return rsaKey, nil
		}
		return nil, errors.New("PKCS#8 private key is not an RSA key")
	}
	return nil, errors.New("failed to parse RSA private key (supported: PKCS#1 and PKCS#8)")
}

// signAppJWT creates a GitHub App RS256 JWT (iss=appID, iat=now-60s, exp=now+9m).
func signAppJWT(appID string, key *rsa.PrivateKey, now time.Time) (string, error) {
	appID = strings.TrimSpace(appID)
	if appID == "" {
		return "", errors.New("app_id is required")
	}
	if key == nil {
		return "", errors.New("RSA private key is required")
	}
	headerJSON := "{\"alg\":\"RS256\",\"typ\":\"JWT\"}"
	payloadObj := map[string]any{
		"iat": now.Add(-60 * time.Second).Unix(),
		"exp": now.Add(9 * time.Minute).Unix(),
		"iss": appID,
	}
	payloadBytes, err := json.Marshal(payloadObj)
	if err != nil {
		return "", err
	}
	enc := base64.RawURLEncoding
	signingInput := enc.EncodeToString([]byte(headerJSON)) + "." + enc.EncodeToString(payloadBytes)
	digest := sha256.Sum256([]byte(signingInput))
	sig, err := rsa.SignPKCS1v15(rand.Reader, key, crypto.SHA256, digest[:])
	if err != nil {
		return "", fmt.Errorf("sign RS256 JWT: %w", err)
	}
	return signingInput + "." + enc.EncodeToString(sig), nil
}

func (m *GitHubAppManager) githubRequest(ctx context.Context, method, path, bearerJWT string) ([]byte, int, error) {
	base := strings.TrimRight(m.apiBaseURL, "/")
	req, err := http.NewRequestWithContext(ctx, method, base+path, nil)
	if err != nil {
		return nil, 0, err
	}
	req.Header.Set("Authorization", "Bearer "+bearerJWT)
	req.Header.Set("Accept", "application/vnd.github+json")
	req.Header.Set("X-GitHub-Api-Version", "2022-11-28")
	req.Header.Set("User-Agent", "HarnessGroup-ControlPlane")

	resp, err := m.httpClient.Do(req)
	if err != nil {
		return nil, 0, err
	}
	defer resp.Body.Close()
	body, err := io.ReadAll(io.LimitReader(resp.Body, 1<<20))
	if err != nil {
		return nil, resp.StatusCode, err
	}
	return body, resp.StatusCode, nil
}

type githubAppMeta struct {
	ID   int64  `json:"id"`
	Slug string `json:"slug"`
	Name string `json:"name"`
}

type githubInstallation struct {
	ID                  int64  `json:"id"`
	RepositorySelection string `json:"repository_selection"`
	Account             struct {
		Login string `json:"login"`
	} `json:"account"`
}

type githubAccessTokenResponse struct {
	Token               string `json:"token"`
	ExpiresAt           string `json:"expires_at"`
	RepositorySelection string `json:"repository_selection"`
	Repositories        []struct {
		FullName string `json:"full_name"`
	} `json:"repositories"`
}

func (m *GitHubAppManager) fetchAppMeta(ctx context.Context, jwt string) (*githubAppMeta, error) {
	body, status, err := m.githubRequest(ctx, http.MethodGet, "/app", jwt)
	if err != nil {
		return nil, err
	}
	if status < 200 || status >= 300 {
		return nil, fmt.Errorf("GitHub GET /app failed (HTTP %d): %s", status, truncateErrBody(body))
	}
	var meta githubAppMeta
	if err := json.Unmarshal(body, &meta); err != nil {
		return nil, fmt.Errorf("decode GitHub /app response: %w", err)
	}
	return &meta, nil
}

func (m *GitHubAppManager) listInstallations(ctx context.Context, jwt string) ([]githubInstallation, error) {
	body, status, err := m.githubRequest(ctx, http.MethodGet, "/app/installations?per_page=100", jwt)
	if err != nil {
		return nil, err
	}
	if status < 200 || status >= 300 {
		return nil, fmt.Errorf("GitHub GET /app/installations failed (HTTP %d): %s", status, truncateErrBody(body))
	}
	var list []githubInstallation
	if err := json.Unmarshal(body, &list); err != nil {
		return nil, fmt.Errorf("decode GitHub /app/installations response: %w", err)
	}
	return list, nil
}

func (m *GitHubAppManager) mintInstallationToken(ctx context.Context, jwt, installationID string) (string, time.Time, string, []string, error) {
	path := fmt.Sprintf("/app/installations/%s/access_tokens", url.PathEscape(strings.TrimSpace(installationID)))
	body, status, err := m.githubRequest(ctx, http.MethodPost, path, jwt)
	if err != nil {
		return "", time.Time{}, "", nil, err
	}
	if status < 200 || status >= 300 {
		return "", time.Time{}, "", nil, fmt.Errorf("GitHub mint installation token failed (HTTP %d): %s", status, truncateErrBody(body))
	}
	var tokResp githubAccessTokenResponse
	if err := json.Unmarshal(body, &tokResp); err != nil {
		return "", time.Time{}, "", nil, fmt.Errorf("decode installation token response: %w", err)
	}
	if strings.TrimSpace(tokResp.Token) == "" {
		return "", time.Time{}, "", nil, errors.New("GitHub returned empty installation token")
	}
	exp, err := time.Parse(time.RFC3339, tokResp.ExpiresAt)
	if err != nil {
		exp = m.now().Add(55 * time.Minute)
	}
	repos := make([]string, 0, len(tokResp.Repositories))
	for _, r := range tokResp.Repositories {
		if r.FullName != "" {
			repos = append(repos, r.FullName)
		}
	}
	return tokResp.Token, exp, tokResp.RepositorySelection, repos, nil
}

func truncateErrBody(b []byte) string {
	s := strings.TrimSpace(string(b))
	if len(s) > 240 {
		return s[:240] + "..."
	}
	return s
}

func (m *GitHubAppManager) decryptKey(cfg *store.StoredGitHubAppConfig) (*rsa.PrivateKey, error) {
	if cfg == nil || cfg.EncryptedPrivateKey == "" {
		return nil, errors.New("GitHub App private key is not configured")
	}
	pemText, err := m.vault.Decrypt(cfg.EncryptedPrivateKey)
	if err != nil {
		return nil, fmt.Errorf("decrypt GitHub App private key: %w", err)
	}
	return parseRSAPrivateKey(pemText)
}

func (m *GitHubAppManager) buildStatus(cfg *store.StoredGitHubAppConfig) *v1.GitHubAppStatus {
	if cfg == nil || cfg.AppID == "" || cfg.EncryptedPrivateKey == "" {
		return &v1.GitHubAppStatus{Configured: false}
	}
	var repos []string
	if cfg.RepositoriesJSON != "" {
		_ = json.Unmarshal([]byte(cfg.RepositoriesJSON), &repos)
	}
	m.mu.Lock()
	valid := m.cachedToken != "" && m.cachedInstallID == cfg.InstallationID && m.cachedExpiresAt.After(m.now().Add(30*time.Second))
	expMs := int64(0)
	if valid {
		expMs = m.cachedExpiresAt.UnixMilli()
	}
	lastErr := m.lastError
	m.mu.Unlock()

	return &v1.GitHubAppStatus{
		Configured:           true,
		AppId:                cfg.AppID,
		AppSlug:              cfg.AppSlug,
		InstallationId:       cfg.InstallationID,
		AccountLogin:         cfg.AccountLogin,
		RepositorySelection:  cfg.RepositorySelection,
		Repositories:         repos,
		TokenValid:           valid,
		TokenExpiresAtUnixMs: expMs,
		UpdatedAtUnixMs:      cfg.UpdatedAtMs,
		LastError:            lastErr,
	}
}

func (m *GitHubAppManager) botIdentity(cfg *store.StoredGitHubAppConfig) (string, string) {
	slug := strings.TrimSpace(cfg.AppSlug)
	if slug == "" {
		slug = "harnessgroup"
	}
	name := slug + "[bot]"
	email := fmt.Sprintf("%s+%s[bot]@users.noreply.github.com", strings.TrimSpace(cfg.AppID), slug)
	return name, email
}

// GetInstallationToken returns a valid 1-hour Installation Token, silently minting/refreshing
// via RS256 App JWT whenever the in-memory cache is empty or within 5 minutes of expiry.
// Returns empty token with nil error when GitHub App is not configured or not installed yet.
func (m *GitHubAppManager) GetInstallationToken(ctx context.Context, forceRefresh bool) (token string, expiresAt time.Time, botName string, botEmail string, err error) {
	cfg, err := m.store.GetGitHubAppConfig(ctx)
	if errors.Is(err, store.ErrNotFound) {
		return "", time.Time{}, "", "", nil
	}
	if err != nil {
		return "", time.Time{}, "", "", err
	}
	if cfg.AppID == "" || cfg.EncryptedPrivateKey == "" || cfg.InstallationID == "" {
		return "", time.Time{}, "", "", nil
	}

	botName, botEmail = m.botIdentity(cfg)

	m.mu.Lock()
	if !forceRefresh &&
		m.cachedToken != "" &&
		m.cachedInstallID == cfg.InstallationID &&
		m.cachedExpiresAt.Sub(m.now()) > githubTokenRefreshSkew {
		tok := m.cachedToken
		exp := m.cachedExpiresAt
		m.mu.Unlock()
		return tok, exp, botName, botEmail, nil
	}
	m.mu.Unlock()

	key, err := m.decryptKey(cfg)
	if err != nil {
		m.setLastError(err.Error())
		return "", time.Time{}, "", "", err
	}
	jwt, err := signAppJWT(cfg.AppID, key, m.now())
	if err != nil {
		m.setLastError(err.Error())
		return "", time.Time{}, "", "", err
	}
	tok, exp, repoSel, repos, err := m.mintInstallationToken(ctx, jwt, cfg.InstallationID)
	if err != nil {
		m.setLastError(err.Error())
		return "", time.Time{}, "", "", err
	}

	changed := false
	if repoSel != "" && repoSel != cfg.RepositorySelection {
		cfg.RepositorySelection = repoSel
		changed = true
	}
	if repos != nil {
		if b, mErr := json.Marshal(repos); mErr == nil && string(b) != cfg.RepositoriesJSON {
			cfg.RepositoriesJSON = string(b)
			changed = true
		}
	}
	if changed {
		cfg.UpdatedAtMs = m.now().UnixMilli()
		_ = m.store.SaveGitHubAppConfig(ctx, cfg)
	}

	m.mu.Lock()
	m.cachedToken = tok
	m.cachedExpiresAt = exp
	m.cachedInstallID = cfg.InstallationID
	m.lastError = ""
	m.mu.Unlock()

	return tok, exp, botName, botEmail, nil
}

func (m *GitHubAppManager) setLastError(msg string) {
	m.mu.Lock()
	m.lastError = msg
	m.mu.Unlock()
}

const (
	projectGitHubAppPolicyPath   = "/api/v1/projects/github-app-policy"
	projectGitHubAppPolicyPrefix = "project.github_app_policy."
)

// ProjectGitHubAppPolicy controls per-project isolation for GitHub App token injection (G5).
type ProjectGitHubAppPolicy struct {
	ProjectID    string   `json:"project_id"`
	Enabled      *bool    `json:"enabled,omitempty"`
	AllowedRepos []string `json:"allowed_repos,omitempty"`
}

func (m *GitHubAppManager) GetProjectPolicy(ctx context.Context, projectID string) (*ProjectGitHubAppPolicy, error) {
	if projectID == "" || m.store == nil {
		return &ProjectGitHubAppPolicy{ProjectID: projectID}, nil
	}
	raw, err := m.store.GetMeta(ctx, projectGitHubAppPolicyPrefix+projectID)
	if err != nil || strings.TrimSpace(raw) == "" {
		return &ProjectGitHubAppPolicy{ProjectID: projectID}, nil
	}
	var pol ProjectGitHubAppPolicy
	if err := json.Unmarshal([]byte(raw), &pol); err != nil {
		return &ProjectGitHubAppPolicy{ProjectID: projectID}, nil
	}
	pol.ProjectID = projectID
	return &pol, nil
}

func (m *GitHubAppManager) SetProjectPolicy(ctx context.Context, pol *ProjectGitHubAppPolicy) error {
	if pol == nil || strings.TrimSpace(pol.ProjectID) == "" {
		return errors.New("project_id is required")
	}
	var cleaned []string
	for _, r := range pol.AllowedRepos {
		if norm := normalizeGitHubRepoSlug(r); norm != "" {
			cleaned = append(cleaned, norm)
		}
	}
	pol.AllowedRepos = cleaned
	raw, err := json.Marshal(pol)
	if err != nil {
		return err
	}
	return m.store.SetMeta(ctx, projectGitHubAppPolicyPrefix+strings.TrimSpace(pol.ProjectID), string(raw))
}

func (s *CatalogService) projectGitHubAppPolicy(w http.ResponseWriter, r *http.Request) {
	switch r.Method {
	case http.MethodGet:
		pid := strings.TrimSpace(r.URL.Query().Get("project_id"))
		if pid == "" {
			writeJSONError(w, http.StatusBadRequest, "invalid_argument", "project_id is required")
			return
		}
		pol, err := s.githubApp.GetProjectPolicy(r.Context(), pid)
		if err != nil {
			writeJSONError(w, http.StatusInternalServerError, "internal", err.Error())
			return
		}
		w.Header().Set("Content-Type", "application/json")
		w.Header().Set("Cache-Control", "no-store")
		_ = json.NewEncoder(w).Encode(pol)
	case http.MethodPost:
		defer r.Body.Close()
		var pol ProjectGitHubAppPolicy
		if err := json.NewDecoder(io.LimitReader(r.Body, 1<<20)).Decode(&pol); err != nil {
			writeJSONError(w, http.StatusBadRequest, "invalid_argument", "invalid json: "+err.Error())
			return
		}
		if err := s.githubApp.SetProjectPolicy(r.Context(), &pol); err != nil {
			writeJSONError(w, http.StatusBadRequest, "invalid_argument", err.Error())
			return
		}
		w.Header().Set("Content-Type", "application/json")
		w.Header().Set("Cache-Control", "no-store")
		_ = json.NewEncoder(w).Encode(pol)
	default:
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
	}
}

// InjectIntoBundle populates ephemeral GitHub App token fields on TaskDispatchBundle
// right before dispatch to a worker. Never logs or persists the token.
// Enforces project-level credential isolation (G5).
func (m *GitHubAppManager) InjectIntoBundle(ctx context.Context, bundle *v1.TaskDispatchBundle) {
	if bundle == nil || bundle.CompactContext {
		return
	}
	gitWs := bundle.GetWorkspace().GetGit()
	if bundle.ProjectId != "" {
		if pol, err := m.GetProjectPolicy(ctx, bundle.ProjectId); err == nil && pol != nil {
			if pol.Enabled != nil && !*pol.Enabled {
				return
			}
			if len(pol.AllowedRepos) > 0 {
				slug := extractGitHubRepoSlug(gitWs.GetRepoUrl())
				matched := false
				for _, allowed := range pol.AllowedRepos {
					if strings.EqualFold(allowed, slug) {
						matched = true
						break
					}
				}
				if !matched {
					return
				}
			}
		}
		// Do not leak the global GitHub App token to projects using a non-GitHub
		// repository or their own explicit git credential.
		if gitWs != nil && strings.TrimSpace(gitWs.RepoUrl) != "" {
			if !isGitHubHTTPSRepo(gitWs.RepoUrl) || strings.TrimSpace(gitWs.GitSecret) != "" {
				return
			}
		}
	}

	tok, exp, botName, botEmail, err := m.GetInstallationToken(ctx, false)
	if err != nil || tok == "" {
		return
	}
	bundle.GithubAccessToken = tok
	bundle.GithubTokenExpiresAtUnixMs = exp.UnixMilli()
	bundle.GithubBotName = botName
	bundle.GithubBotEmail = botEmail

	// If workspace is a GitHub HTTPS repo without explicit project git secret, inject token for clone/push.
	if gitWs != nil && gitWs.GitSecret == "" {
		if isGitHubHTTPSRepo(gitWs.RepoUrl) {
			gitWs.GitUsername = "x-access-token"
			gitWs.GitSecret = tok
		}
	}
}

func isGitHubHTTPSRepo(rawURL string) bool {
	u, err := url.Parse(strings.TrimSpace(rawURL))
	if err != nil {
		return false
	}
	host := strings.ToLower(u.Hostname())
	return u.Scheme == "https" && (host == "github.com" || strings.HasSuffix(host, ".github.com"))
}

func extractGitHubRepoSlug(rawURL string) string {
	if !isGitHubHTTPSRepo(rawURL) {
		return ""
	}
	u, err := url.Parse(strings.TrimSpace(rawURL))
	if err != nil {
		return ""
	}
	return normalizeGitHubRepoSlug(u.Path)
}

func normalizeGitHubRepoSlug(raw string) string {
	s := strings.TrimSpace(raw)
	s = strings.TrimPrefix(s, "/")
	s = strings.TrimSuffix(s, "/")
	s = strings.TrimSuffix(s, ".git")
	parts := strings.Split(s, "/")
	if len(parts) < 2 || parts[0] == "" || parts[1] == "" {
		return ""
	}
	return strings.ToLower(parts[0] + "/" + parts[1])
}

// --- CatalogService RPC handlers ---

func (s *CatalogService) GetGitHubAppStatus(
	ctx context.Context,
	_ *connect.Request[v1.GetGitHubAppStatusRequest],
) (*connect.Response[v1.GetGitHubAppStatusResponse], error) {
	cfg, err := s.store.GetGitHubAppConfig(ctx)
	if errors.Is(err, store.ErrNotFound) {
		return connect.NewResponse(&v1.GetGitHubAppStatusResponse{
			Status: &v1.GitHubAppStatus{Configured: false},
		}), nil
	}
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.GetGitHubAppStatusResponse{
		Status: s.githubApp.buildStatus(cfg),
	}), nil
}

func (s *CatalogService) ConfigureGitHubApp(
	ctx context.Context,
	req *connect.Request[v1.ConfigureGitHubAppRequest],
) (*connect.Response[v1.ConfigureGitHubAppResponse], error) {
	appID := strings.TrimSpace(req.Msg.AppId)
	if appID == "" {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("app_id is required"))
	}

	existing, err := s.store.GetGitHubAppConfig(ctx)
	if err != nil && !errors.Is(err, store.ErrNotFound) {
		return nil, connect.NewError(connect.CodeInternal, err)
	}

	cfg := &store.StoredGitHubAppConfig{
		AppID:            appID,
		AppSlug:          strings.TrimSpace(req.Msg.AppSlug),
		InstallationID:   strings.TrimSpace(req.Msg.InstallationId),
		RepositoriesJSON: "[]",
		UpdatedAtMs:      s.githubApp.now().UnixMilli(),
	}
	if existing != nil {
		cfg.EncryptedPrivateKey = existing.EncryptedPrivateKey
		if cfg.AppSlug == "" {
			cfg.AppSlug = existing.AppSlug
		}
		if cfg.InstallationID == "" && existing.AppID == appID {
			cfg.InstallationID = existing.InstallationID
			cfg.AccountLogin = existing.AccountLogin
			cfg.RepositorySelection = existing.RepositorySelection
			cfg.RepositoriesJSON = existing.RepositoriesJSON
		}
	}

	var rsaKey *rsa.PrivateKey
	if req.Msg.PrivateKeyPem != nil && strings.TrimSpace(*req.Msg.PrivateKeyPem) != "" {
		pemStr := strings.TrimSpace(*req.Msg.PrivateKeyPem)
		parsed, pErr := parseRSAPrivateKey(pemStr)
		if pErr != nil {
			return nil, connect.NewError(connect.CodeInvalidArgument, pErr)
		}
		enc, eErr := s.vault.Encrypt(pemStr)
		if eErr != nil {
			return nil, connect.NewError(connect.CodeInternal, eErr)
		}
		cfg.EncryptedPrivateKey = enc
		rsaKey = parsed
	} else {
		parsed, pErr := s.githubApp.decryptKey(cfg)
		if pErr != nil {
			return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("private_key_pem is required"))
		}
		rsaKey = parsed
	}

	jwt, err := signAppJWT(cfg.AppID, rsaKey, s.githubApp.now())
	if err != nil {
		return nil, connect.NewError(connect.CodeInvalidArgument, err)
	}
	if meta, mErr := s.githubApp.fetchAppMeta(ctx, jwt); mErr == nil {
		if meta.Slug != "" {
			cfg.AppSlug = meta.Slug
		}
	} else if cfg.AppSlug == "" {
		return nil, connect.NewError(connect.CodeFailedPrecondition, fmt.Errorf("failed to verify GitHub App credentials: %w", mErr))
	}

	if installs, iErr := s.githubApp.listInstallations(ctx, jwt); iErr == nil {
		if cfg.InstallationID == "" && len(installs) == 1 {
			cfg.InstallationID = strconv.FormatInt(installs[0].ID, 10)
		}
		for _, inst := range installs {
			if strconv.FormatInt(inst.ID, 10) == cfg.InstallationID {
				cfg.AccountLogin = inst.Account.Login
				cfg.RepositorySelection = inst.RepositorySelection
				break
			}
		}
	}

	if err := s.store.SaveGitHubAppConfig(ctx, cfg); err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}

	s.githubApp.mu.Lock()
	s.githubApp.cachedToken = ""
	s.githubApp.cachedExpiresAt = time.Time{}
	s.githubApp.cachedInstallID = ""
	s.githubApp.lastError = ""
	s.githubApp.mu.Unlock()

	if cfg.InstallationID != "" {
		_, _, _, _, _ = s.githubApp.GetInstallationToken(ctx, true)
		if refreshed, rErr := s.store.GetGitHubAppConfig(ctx); rErr == nil {
			cfg = refreshed
		}
	}

	return connect.NewResponse(&v1.ConfigureGitHubAppResponse{
		Status: s.githubApp.buildStatus(cfg),
	}), nil
}

func (s *CatalogService) StartGitHubAppInstall(
	ctx context.Context,
	req *connect.Request[v1.StartGitHubAppInstallRequest],
) (*connect.Response[v1.StartGitHubAppInstallResponse], error) {
	cfg, err := s.store.GetGitHubAppConfig(ctx)
	if errors.Is(err, store.ErrNotFound) || cfg == nil || cfg.AppID == "" || cfg.EncryptedPrivateKey == "" {
		return nil, connect.NewError(connect.CodeFailedPrecondition, errors.New("please configure GitHub App ID and private key first"))
	}
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	slug := strings.TrimSpace(cfg.AppSlug)
	if slug == "" {
		key, kErr := s.githubApp.decryptKey(cfg)
		if kErr != nil {
			return nil, connect.NewError(connect.CodeInternal, kErr)
		}
		jwt, jErr := signAppJWT(cfg.AppID, key, s.githubApp.now())
		if jErr != nil {
			return nil, connect.NewError(connect.CodeInternal, jErr)
		}
		meta, mErr := s.githubApp.fetchAppMeta(ctx, jwt)
		if mErr != nil || meta.Slug == "" {
			return nil, connect.NewError(connect.CodeFailedPrecondition, errors.New("cannot resolve GitHub App slug; please fill App Slug"))
		}
		slug = meta.Slug
		cfg.AppSlug = slug
		_ = s.store.SaveGitHubAppConfig(ctx, cfg)
	}

	var rnd [16]byte
	_, _ = rand.Read(rnd[:])
	state := hex.EncodeToString(rnd[:])

	s.githubApp.mu.Lock()
	cutoff := s.githubApp.now().Add(-githubInstallStateTTL)
	for k, v := range s.githubApp.pendingStates {
		if v.CreatedAt.Before(cutoff) {
			delete(s.githubApp.pendingStates, k)
		}
	}
	s.githubApp.pendingStates[state] = pendingGitHubInstall{
		RedirectURI: strings.TrimSpace(req.Msg.RedirectUri),
		CreatedAt:   s.githubApp.now(),
	}
	s.githubApp.mu.Unlock()

	webBase := strings.TrimRight(s.githubApp.webBaseURL, "/")
	installURL := fmt.Sprintf("%s/apps/%s/installations/new?state=%s", webBase, url.PathEscape(slug), url.QueryEscape(state))
	return connect.NewResponse(&v1.StartGitHubAppInstallResponse{
		InstallUrl: installURL,
		State:      state,
	}), nil
}

func (s *CatalogService) CompleteGitHubAppInstall(
	ctx context.Context,
	req *connect.Request[v1.CompleteGitHubAppInstallRequest],
) (*connect.Response[v1.CompleteGitHubAppInstallResponse], error) {
	cfg, err := s.store.GetGitHubAppConfig(ctx)
	if errors.Is(err, store.ErrNotFound) || cfg == nil {
		return nil, connect.NewError(connect.CodeFailedPrecondition, errors.New("GitHub App is not configured"))
	}
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}

	if st := strings.TrimSpace(req.Msg.State); st != "" {
		s.githubApp.mu.Lock()
		pending, ok := s.githubApp.pendingStates[st]
		if ok {
			delete(s.githubApp.pendingStates, st)
		}
		s.githubApp.mu.Unlock()
		if !ok || s.githubApp.now().Sub(pending.CreatedAt) > githubInstallStateTTL {
			return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("invalid or expired GitHub App install state"))
		}
	}

	key, err := s.githubApp.decryptKey(cfg)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	jwt, err := signAppJWT(cfg.AppID, key, s.githubApp.now())
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}

	installID := strings.TrimSpace(req.Msg.InstallationId)
	installs, iErr := s.githubApp.listInstallations(ctx, jwt)
	if installID == "" {
		if iErr != nil {
			return nil, connect.NewError(connect.CodeFailedPrecondition, fmt.Errorf("failed to query GitHub installations: %w", iErr))
		}
		if len(installs) == 0 {
			return nil, connect.NewError(connect.CodeFailedPrecondition, errors.New("未检测到 GitHub App 安装记录，请先在浏览器中完成安装授权"))
		}
		installID = strconv.FormatInt(installs[len(installs)-1].ID, 10)
	}

	cfg.InstallationID = installID
	for _, inst := range installs {
		if strconv.FormatInt(inst.ID, 10) == installID {
			cfg.AccountLogin = inst.Account.Login
			cfg.RepositorySelection = inst.RepositorySelection
			break
		}
	}
	cfg.UpdatedAtMs = s.githubApp.now().UnixMilli()
	if err := s.store.SaveGitHubAppConfig(ctx, cfg); err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}

	if _, _, _, _, err := s.githubApp.GetInstallationToken(ctx, true); err != nil {
		return nil, connect.NewError(connect.CodeFailedPrecondition, err)
	}
	if refreshed, rErr := s.store.GetGitHubAppConfig(ctx); rErr == nil {
		cfg = refreshed
	}
	return connect.NewResponse(&v1.CompleteGitHubAppInstallResponse{
		Status: s.githubApp.buildStatus(cfg),
	}), nil
}

func (s *CatalogService) TestGitHubAppConnection(
	ctx context.Context,
	_ *connect.Request[v1.TestGitHubAppConnectionRequest],
) (*connect.Response[v1.TestGitHubAppConnectionResponse], error) {
	cfg, err := s.store.GetGitHubAppConfig(ctx)
	if errors.Is(err, store.ErrNotFound) || cfg == nil {
		return nil, connect.NewError(connect.CodeFailedPrecondition, errors.New("GitHub App is not configured"))
	}
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	key, err := s.githubApp.decryptKey(cfg)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	jwt, err := signAppJWT(cfg.AppID, key, s.githubApp.now())
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	if meta, mErr := s.githubApp.fetchAppMeta(ctx, jwt); mErr == nil && meta.Slug != "" {
		cfg.AppSlug = meta.Slug
	}
	if installs, iErr := s.githubApp.listInstallations(ctx, jwt); iErr == nil {
		if cfg.InstallationID == "" && len(installs) > 0 {
			cfg.InstallationID = strconv.FormatInt(installs[len(installs)-1].ID, 10)
		}
		for _, inst := range installs {
			if strconv.FormatInt(inst.ID, 10) == cfg.InstallationID {
				cfg.AccountLogin = inst.Account.Login
				cfg.RepositorySelection = inst.RepositorySelection
				break
			}
		}
		cfg.UpdatedAtMs = s.githubApp.now().UnixMilli()
		_ = s.store.SaveGitHubAppConfig(ctx, cfg)
	}
	if cfg.InstallationID == "" {
		return nil, connect.NewError(connect.CodeFailedPrecondition, errors.New("GitHub App 尚未安装到任何账号或仓库，请先点击「在 GitHub 安装并授权」"))
	}
	if _, _, _, _, err := s.githubApp.GetInstallationToken(ctx, true); err != nil {
		return nil, connect.NewError(connect.CodeFailedPrecondition, err)
	}
	if refreshed, rErr := s.store.GetGitHubAppConfig(ctx); rErr == nil {
		cfg = refreshed
	}
	return connect.NewResponse(&v1.TestGitHubAppConnectionResponse{
		Status: s.githubApp.buildStatus(cfg),
	}), nil
}

func (s *CatalogService) DisconnectGitHubApp(
	ctx context.Context,
	_ *connect.Request[v1.DisconnectGitHubAppRequest],
) (*connect.Response[v1.DisconnectGitHubAppResponse], error) {
	if err := s.store.DeleteGitHubAppConfig(ctx); err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	s.githubApp.mu.Lock()
	s.githubApp.cachedToken = ""
	s.githubApp.cachedExpiresAt = time.Time{}
	s.githubApp.cachedInstallID = ""
	s.githubApp.lastError = ""
	s.githubApp.pendingStates = make(map[string]pendingGitHubInstall)
	s.githubApp.mu.Unlock()
	return connect.NewResponse(&v1.DisconnectGitHubAppResponse{Ok: true}), nil
}
