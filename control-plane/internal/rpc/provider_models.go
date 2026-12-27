package rpc

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/url"
	"strings"
	"syscall"
	"time"

	"connectrpc.com/connect"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

// ListProviderModels is a metadata lookup. Saved credentials are never combined with a preview.
// Never forward provider bodies, request errors (which can include URLs), or headers.
func (s *CatalogService) ListProviderModels(ctx context.Context, req *connect.Request[v1.ListProviderModelsRequest]) (*connect.Response[v1.ListProviderModelsResponse], error) {
	var profile *v1.ModelProfile
	var key string
	if preview := req.Msg.GetPreview(); preview != nil {
		if preview.Kind == v1.ProviderKind_PROVIDER_KIND_CHATGPT {
			return nil, connect.NewError(connect.CodeFailedPrecondition, errors.New("还没有登录 ChatGPT。请先保存配置并点「使用 ChatGPT 登录」，再获取模型列表。"))
		}
		profile = &v1.ModelProfile{BaseUrl: preview.BaseUrl, Kind: preview.Kind}
		key = strings.TrimSpace(preview.ApiKey)
	} else {
		id := strings.TrimSpace(req.Msg.GetProfileId())
		if id == "" {
			return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("请选择模型配置"))
		}
		stored, err := s.store.GetModelProfile(ctx, id)
		if errors.Is(err, store.ErrNotFound) {
			return nil, connect.NewError(connect.CodeNotFound, errors.New("模型配置不存在，请刷新控制层"))
		}
		if err != nil {
			return nil, connect.NewError(connect.CodeInternal, errors.New("读取模型配置失败"))
		}
		profile = stored.Profile
		if profile.Kind == v1.ProviderKind_PROVIDER_KIND_CHATGPT {
			if strings.TrimSpace(profile.BaseUrl) == "" {
				profile.BaseUrl = chatGPTAPIBase
			}
			key, err = s.oauth.AccessToken(ctx, id, false)
			if err != nil {
				return nil, connect.NewError(connect.CodeFailedPrecondition, err)
			}
		} else {
			key, err = s.vault.Decrypt(stored.EncryptedApiKey)
			if err != nil {
				return nil, connect.NewError(connect.CodeInternal, errors.New("控制层无法读取已保存的密钥"))
			}
		}
	}
	ctx, cancel := context.WithTimeout(ctx, 30*time.Second)
	defer cancel()
	client := catalogHTTPClient(req.Peer().Addr)
	defer client.CloseIdleConnections()
	models, err := fetchProviderModels(ctx, client, profile, key)
	if err != nil {
		return nil, connect.NewError(connect.CodeUnavailable, err)
	}
	if profile.Kind == v1.ProviderKind_PROVIDER_KIND_CHATGPT {
		s.oauth.rememberReasoning(profile.Id, models)
	}
	return connect.NewResponse(&v1.ListProviderModelsResponse{Models: models}), nil
}

type peerAddrCtxKey struct{}

func withPeerAddr(ctx context.Context, peer string) context.Context {
	if peer == "" {
		return ctx
	}
	return context.WithValue(ctx, peerAddrCtxKey{}, peer)
}

func peerAddrFromContext(ctx context.Context) string {
	if ctx == nil {
		return ""
	}
	if v, ok := ctx.Value(peerAddrCtxKey{}).(string); ok {
		return v
	}
	return ""
}

func catalogHTTPClient(peer string) *http.Client {
	return newCatalogHTTPClient(peer, false, 15*time.Second, 0)
}

func catalogHTTPClientWithTimeout(peer string, responseHeaderTimeout, clientTimeout time.Duration) *http.Client {
	return newCatalogHTTPClient(peer, true, responseHeaderTimeout, clientTimeout)
}

func newCatalogHTTPClient(peer string, allowEmptyPeerLocal bool, responseHeaderTimeout, clientTimeout time.Duration) *http.Client {
	host, _, _ := net.SplitHostPort(peer)
	local := (allowEmptyPeerLocal && peer == "") || net.ParseIP(host).IsLoopback()
	// Check the actual dial address, after DNS resolution. Local desktop clients can
	// also use a local model server. Never follow redirects with provider credentials.
	dialer := &net.Dialer{Timeout: 8 * time.Second, Control: func(_, addr string, _ syscall.RawConn) error {
		host, _, _ := net.SplitHostPort(addr)
		ip := net.ParseIP(host)
		if local && (ip.IsLoopback() || ip.IsPrivate()) {
			return nil
		}
		if !ip.IsGlobalUnicast() || ip.IsPrivate() {
			return errors.New("invalid catalog destination")
		}
		return nil
	}}
	return &http.Client{
		Timeout:       clientTimeout,
		Transport:     &http.Transport{DialContext: dialer.DialContext, TLSHandshakeTimeout: 8 * time.Second, ResponseHeaderTimeout: responseHeaderTimeout},
		CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse },
	}
}

const geminiAPIBase = "https://generativelanguage.googleapis.com/v1beta"

func providerModelsURL(profile *v1.ModelProfile) (*url.URL, error) {
	rawBase := strings.TrimSpace(profile.BaseUrl)
	if rawBase == "" && profile.Kind == v1.ProviderKind_PROVIDER_KIND_GEMINI {
		rawBase = geminiAPIBase
	}
	u, err := url.Parse(rawBase)
	if err != nil || (u.Scheme != "https" && u.Scheme != "http") || u.Hostname() == "" || u.User != nil || u.Fragment != "" {
		return nil, errors.New("请检查模型服务的 Base URL")
	}
	path := strings.TrimRight(u.Path, "/")
	for _, suffix := range []string{"/chat/completions", "/responses", "/messages", "/interactions"} {
		if strings.HasSuffix(path, suffix) {
			path = strings.TrimSuffix(path, suffix)
			break
		}
	}
	if !strings.HasSuffix(path, "/models") {
		if (profile.Kind == v1.ProviderKind_PROVIDER_KIND_ANTHROPIC && !strings.HasSuffix(path, "/v1")) ||
			(path == "" && strings.EqualFold(u.Hostname(), "api.openai.com")) {
			path += "/v1"
		} else if profile.Kind == v1.ProviderKind_PROVIDER_KIND_GEMINI && path == "" && strings.EqualFold(u.Hostname(), "generativelanguage.googleapis.com") {
			path += "/v1beta"
		}
		path += "/models"
	}
	u.Path, u.RawPath = path, ""
	return u, nil
}

func fetchProviderModels(ctx context.Context, client *http.Client, profile *v1.ModelProfile, key string) ([]*v1.ProviderModel, error) {
	u, err := providerModelsURL(profile)
	if err != nil {
		return nil, err
	}
	var models []*v1.ProviderModel
	seen := make(map[string]bool)
	anthropic := profile.Kind == v1.ProviderKind_PROVIDER_KIND_ANTHROPIC
	gemini := profile.Kind == v1.ProviderKind_PROVIDER_KIND_GEMINI
	cursor := ""
	for page := 0; page < 8; page++ {
		if anthropic {
			query := u.Query()
			query.Set("limit", "200")
			query.Del("after_id")
			if cursor != "" {
				query.Set("after_id", cursor)
			}
			u.RawQuery = query.Encode()
		} else if gemini {
			query := u.Query()
			query.Del("pageToken")
			if cursor != "" {
				query.Set("pageToken", cursor)
			}
			u.RawQuery = query.Encode()
		}
		req, err := http.NewRequestWithContext(ctx, http.MethodGet, u.String(), nil)
		if err != nil {
			return nil, errors.New("模型服务地址无效")
		}
		req.Header.Set("Accept", "application/json")
		if anthropic {
			req.Header.Set("anthropic-version", "2023-06-01")
			if key != "" {
				req.Header.Set("x-api-key", key)
			}
		} else if gemini {
			if key != "" {
				req.Header.Set("x-goog-api-key", key)
			}
		} else if key != "" {
			req.Header.Set("Authorization", "Bearer "+key)
		}
		for name, value := range profile.ExtraHeaders {
			if IsInternalEndpointHeader(name) {
				continue
			}
			switch http.CanonicalHeaderKey(name) {
			case "Host", "Content-Length", "Cookie", "Proxy-Authorization":
				continue
			}
			if req.Header.Get(name) == "" {
				req.Header.Set(name, value)
			}
		}
		entries, next, err := fetchModelsPage(client, req)
		if err != nil {
			return nil, err
		}
		for _, entry := range entries {
			if gemini {
				entry.Id = strings.TrimSpace(strings.TrimPrefix(strings.TrimSpace(entry.Id), "models/"))
			}
			if entry.Id == "" || seen[entry.Id] {
				continue
			}
			if key != "" && (strings.Contains(entry.Id, key) || strings.Contains(entry.DisplayName, key)) {
				return nil, errors.New("模型列表中包含敏感字段，已停止读取")
			}
			seen[entry.Id] = true
			models = append(models, entry)
			if len(models) > 10000 {
				return nil, errors.New("模型列表过大")
			}
		}
		if (!anthropic && !gemini) || next == "" || cursor == next {
			break
		}
		cursor = next
	}
	if len(models) == 0 {
		return nil, errors.New("服务未返回可用模型，可手动输入模型 ID")
	}
	return models, nil
}

func fetchModelsPage(client *http.Client, req *http.Request) ([]*v1.ProviderModel, string, error) {
	resp, err := client.Do(req)
	if err != nil {
		return nil, "", errors.New("控制层无法连接模型服务，请检查地址与网络")
	}
	defer resp.Body.Close()
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		switch resp.StatusCode {
		case 401, 403:
			return nil, "", errors.New("模型服务拒绝访问，请检查已保存的密钥及权限")
		case 404:
			return nil, "", errors.New("未找到模型列表接口，请检查 Base URL 或手动输入模型 ID")
		default:
			return nil, "", fmt.Errorf("获取模型列表失败（HTTP %d）", resp.StatusCode)
		}
	}
	const limit = 8 << 20
	body, err := io.ReadAll(io.LimitReader(resp.Body, limit+1))
	if err != nil || len(body) > limit {
		return nil, "", errors.New("模型列表读取失败或响应过大")
	}
	var payload any
	if json.Unmarshal(body, &payload) != nil {
		return nil, "", errors.New("无法解析模型服务返回的列表")
	}
	items, _ := payload.([]any)
	root, _ := payload.(map[string]any)
	for _, name := range []string{"data", "models", "result"} {
		if list, ok := root[name].([]any); ok {
			items = list
			break
		}
	}
	field := func(obj map[string]any, names ...string) string {
		for _, name := range names {
			if value, ok := obj[name].(string); ok && strings.TrimSpace(value) != "" {
				return strings.TrimSpace(value)
			}
		}
		return ""
	}
	var models []*v1.ProviderModel
	for _, entry := range items {
		id, _ := entry.(string)
		model := &v1.ProviderModel{}
		if obj, ok := entry.(map[string]any); ok {
			// ChatGPT-plan GET /v1/models returns { models: [{ slug, display_name, visibility }] }.
			if vis, ok := obj["visibility"].(string); ok && vis != "" && vis != "list" {
				continue
			}
			id = field(obj, "slug", "id", "model", "name")
			model.DisplayName = field(obj, "display_name", "displayName", "name")
			model.DefaultReasoningLevel = field(obj, "default_reasoning_level")
			model.SupportsPriority = prioritySupport(obj)
			levels, _ := obj["supported_reasoning_levels"].([]any)
			seen := make(map[string]bool)
			for _, item := range levels {
				level, _ := item.(map[string]any)
				effort := field(level, "effort")
				if effort == "" || seen[effort] {
					continue
				}
				seen[effort] = true
				model.SupportedReasoningLevels = append(model.SupportedReasoningLevels, &v1.SupportedReasoningLevel{Effort: effort, Description: field(level, "description")})
			}
		}
		if id = strings.TrimSpace(id); id != "" {
			model.Id = id
			models = append(models, model)
		}
	}
	next := field(root, "nextPageToken", "next_page_token")
	if next == "" && (root["has_more"] == true || root["hasMore"] == true) {
		next = field(root, "last_id", "lastId")
		if next == "" && len(models) > 0 {
			next = models[len(models)-1].Id
		}
	}
	return models, next, nil
}

// The current catalog calls Priority "fast". Older catalogs may list only
// additional_speed_tiers. Missing metadata is not evidence of a denial.
func prioritySupport(model map[string]any) *bool {
	var supported *bool
	for _, key := range []string{"service_tiers", "additional_speed_tiers"} {
		tiers, ok := model[key].([]any)
		if !ok {
			continue
		}
		if len(tiers) == 0 {
			supported = new(bool)
		}
		for _, tier := range tiers {
			id, _ := tier.(string)
			if obj, ok := tier.(map[string]any); ok {
				id, _ = obj["id"].(string)
			}
			switch strings.ToLower(strings.TrimSpace(id)) {
			case "priority", "fast":
				ok := true
				return &ok
			case "":
				continue
			default:
				supported = new(bool)
			}
		}
	}
	return supported
}
