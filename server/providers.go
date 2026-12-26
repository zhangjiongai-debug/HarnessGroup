package main

import (
	"bytes"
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
)

type SupportedReasoningLevelData struct {
	Effort      string `json:"effort"`
	Description string `json:"description,omitempty"`
}

type ProviderModelData struct {
	ID                       string                        `json:"id"`
	DisplayName              string                        `json:"displayName,omitempty"`
	DefaultReasoningLevel    string                        `json:"defaultReasoningLevel,omitempty"`
	SupportedReasoningLevels []SupportedReasoningLevelData `json:"supportedReasoningLevels,omitempty"`
	SupportsPriority         *bool                         `json:"supportsPriority,omitempty"`
}

func isInternalEndpointHeader(name string) bool {
	return strings.HasPrefix(strings.ToLower(strings.TrimSpace(name)), "x-harness-")
}

func catalogHTTPClient(peer string) *http.Client {
	host, _, _ := net.SplitHostPort(peer)
	ip := net.ParseIP(host)
	local := ip != nil && ip.IsLoopback()
	dialer := &net.Dialer{Timeout: 8 * time.Second, Control: func(_, addr string, _ syscall.RawConn) error {
		dHost, _, _ := net.SplitHostPort(addr)
		dIP := net.ParseIP(dHost)
		if local && (dIP.IsLoopback() || dIP.IsPrivate()) {
			return nil
		}
		if dIP == nil || !dIP.IsGlobalUnicast() || dIP.IsPrivate() {
			return errors.New("invalid catalog destination")
		}
		return nil
	}}
	return &http.Client{
		Transport:     &http.Transport{DialContext: dialer.DialContext, TLSHandshakeTimeout: 8 * time.Second, ResponseHeaderTimeout: 15 * time.Second},
		CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse },
	}
}

func providerModelsURL(profile ModelProfileData) (*url.URL, error) {
	rawBase := strings.TrimSpace(profile.BaseURL)
	if rawBase == "" && profile.Kind == kindGemini {
		rawBase = geminiAPIBase
	} else if rawBase == "" && profile.Kind == kindChatGPT {
		rawBase = chatGPTAPIBase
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
		if (profile.Kind == kindAnthropic && !strings.HasSuffix(path, "/v1")) ||
			(path == "" && strings.EqualFold(u.Hostname(), "api.openai.com")) {
			path += "/v1"
		} else if profile.Kind == kindGemini && path == "" && strings.EqualFold(u.Hostname(), "generativelanguage.googleapis.com") {
			path += "/v1beta"
		}
		path += "/models"
	}
	u.Path, u.RawPath = path, ""
	return u, nil
}

func fetchProviderModels(ctx context.Context, client *http.Client, profile ModelProfileData, key string) ([]ProviderModelData, error) {
	u, err := providerModelsURL(profile)
	if err != nil {
		return nil, err
	}
	var models []ProviderModelData
	seen := make(map[string]bool)
	anthropic := profile.Kind == kindAnthropic
	gemini := profile.Kind == kindGemini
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
			if isInternalEndpointHeader(name) {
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
				entry.ID = strings.TrimSpace(strings.TrimPrefix(strings.TrimSpace(entry.ID), "models/"))
			}
			if entry.ID == "" || seen[entry.ID] {
				continue
			}
			if key != "" && (strings.Contains(entry.ID, key) || strings.Contains(entry.DisplayName, key)) {
				return nil, errors.New("模型列表中包含敏感字段，已停止读取")
			}
			seen[entry.ID] = true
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

func fetchModelsPage(client *http.Client, req *http.Request) ([]ProviderModelData, string, error) {
	resp, err := client.Do(req)
	if err != nil {
		return nil, "", errors.New("服务无法连接模型接口，请检查地址与网络")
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
	var models []ProviderModelData
	for _, entry := range items {
		id, _ := entry.(string)
		var model ProviderModelData
		if obj, ok := entry.(map[string]any); ok {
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
				model.SupportedReasoningLevels = append(model.SupportedReasoningLevels, SupportedReasoningLevelData{
					Effort:      effort,
					Description: field(level, "description"),
				})
			}
		}
		if id = strings.TrimSpace(id); id != "" {
			model.ID = id
			models = append(models, model)
		}
	}
	next := field(root, "nextPageToken", "next_page_token")
	if next == "" && (root["has_more"] == true || root["hasMore"] == true) {
		next = field(root, "last_id", "lastId")
		if next == "" && len(models) > 0 {
			next = models[len(models)-1].ID
		}
	}
	return models, next, nil
}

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

func (a *ServerApp) loadDecryptedKey(ctx context.Context, stored *StoredServerProfile) (string, error) {
	if stored.Profile.Kind == kindChatGPT {
		token, _, err := a.oauth.AccessTokenWithExpiry(ctx, stored.Profile.ID, false)
		return token, err
	}
	key, err := a.vault.Decrypt(stored.EncryptedAPIKey)
	if err != nil {
		return "", errors.New("服务无法读取已保存的密钥")
	}
	return key, nil
}

func probeInference(ctx context.Context, client *http.Client, profile ModelProfileData, apiKey string) error {
	u, err := providerModelsURL(profile)
	if err != nil {
		return err
	}
	path := strings.TrimSuffix(u.Path, "/models")
	const prompt = "Reply only with OK."
	stream := profile.Stream
	body := map[string]any{"model": profile.Model, "stream": stream}
	switch profile.Kind {
	case kindOpenAIResponses, kindChatGPT:
		u.Path = path + "/responses"
		body["input"] = []any{map[string]string{"role": "user", "content": prompt}}
		body["store"] = false
		if profile.Kind == kindChatGPT {
			stream = true
			body["stream"] = true
			body["instructions"] = "Respond concisely."
		}
	case kindGemini:
		u.Path = path + "/interactions"
		body["input"] = prompt
		body["store"] = false
		if profile.Temperature != nil {
			body["generation_config"] = map[string]any{"temperature": *profile.Temperature}
		}
	default:
		u.Path = path + "/chat/completions"
		body["messages"] = []any{map[string]string{"role": "user", "content": prompt}}
		if profile.Kind == kindAnthropic {
			u.Path = path + "/messages"
			body["max_tokens"] = 64
		}
	}
	if profile.Temperature != nil && profile.Kind != kindChatGPT && profile.Kind != kindGemini {
		body["temperature"] = *profile.Temperature
	}
	data, err := json.Marshal(body)
	if err != nil {
		return errors.New("无效的推理参数")
	}
	r, err := http.NewRequestWithContext(ctx, http.MethodPost, u.String(), bytes.NewReader(data))
	if err != nil {
		return errors.New("无效的服务地址")
	}
	r.Header.Set("Content-Type", "application/json")
	for k, v := range profile.ExtraHeaders {
		if isInternalEndpointHeader(k) {
			continue
		}
		r.Header.Set(k, v)
	}
	if profile.Kind == kindAnthropic {
		r.Header.Set("anthropic-version", "2023-06-01")
		r.Header.Set("x-api-key", apiKey)
	} else if profile.Kind == kindGemini {
		if apiKey != "" {
			r.Header.Set("x-goog-api-key", apiKey)
		}
	} else if apiKey != "" {
		r.Header.Set("Authorization", "Bearer "+apiKey)
	}
	if stream {
		r.Header.Set("Accept", "text/event-stream")
	}
	resp, err := client.Do(r)
	if err != nil {
		return errors.New("推理请求失败，请检查服务地址和网络")
	}
	defer resp.Body.Close()
	if resp.StatusCode/100 != 2 {
		return fmt.Errorf("推理失败（HTTP %d）", resp.StatusCode)
	}
	raw, err := io.ReadAll(io.LimitReader(resp.Body, 2<<20))
	if err != nil {
		return errors.New("推理响应读取失败")
	}
	var result struct {
		Choices    []struct{ Message struct{ Content string } }
		Content    []struct{ Text string }
		Output     []struct{ Content []struct{ Text string } }
		Steps      []struct {
			Type    string
			Content []struct{ Text string }
		}
		OutputText string `json:"output_text"`
	}
	if json.Unmarshal(raw, &result) == nil {
		if strings.TrimSpace(result.OutputText) != "" {
			return nil
		}
		for _, c := range result.Choices {
			if strings.TrimSpace(c.Message.Content) != "" {
				return nil
			}
		}
		for _, c := range result.Content {
			if strings.TrimSpace(c.Text) != "" {
				return nil
			}
		}
		for _, o := range result.Output {
			for _, c := range o.Content {
				if strings.TrimSpace(c.Text) != "" {
					return nil
				}
			}
		}
		for _, step := range result.Steps {
			if step.Type != "" && step.Type != "model_output" {
				continue
			}
			for _, c := range step.Content {
				if strings.TrimSpace(c.Text) != "" {
					return nil
				}
			}
		}
	}
	var text bool
	for _, line := range strings.Split(string(raw), "\n") {
		var event struct {
			Type      string
			EventType string `json:"event_type"`
			Delta     json.RawMessage
			Step      struct {
				Type    string
				Content []struct{ Text string }
			}
			Choices []struct {
				Delta  struct{ Content string }
				Finish string `json:"finish_reason"`
			}
		}
		if strings.HasPrefix(line, "data:") && json.Unmarshal([]byte(strings.TrimPrefix(line, "data:")), &event) == nil {
			for _, choice := range event.Choices {
				if strings.TrimSpace(choice.Delta.Content) != "" {
					text = true
				}
				if text && choice.Finish == "stop" {
					return nil
				}
			}
			evType := event.Type
			if evType == "" {
				evType = event.EventType
			}
			switch evType {
			case "response.output_text.delta":
				var piece string
				if json.Unmarshal(event.Delta, &piece) == nil && strings.TrimSpace(piece) != "" {
					text = true
				}
			case "content_block_delta":
				var delta struct{ Text string }
				if json.Unmarshal(event.Delta, &delta) == nil && strings.TrimSpace(delta.Text) != "" {
					text = true
				}
			case "step.start":
				if event.Step.Type == "model_output" {
					for _, c := range event.Step.Content {
						if strings.TrimSpace(c.Text) != "" {
							text = true
						}
					}
				}
			case "step.delta":
				var delta struct {
					Type string
					Text string
				}
				if json.Unmarshal(event.Delta, &delta) == nil && delta.Type == "text" && strings.TrimSpace(delta.Text) != "" {
					text = true
				}
			case "message_stop", "interaction.completed":
				if text {
					return nil
				}
			}
			if text && evType == "response.completed" {
				return nil
			}
		}
	}
	return errors.New("服务未返回有效推理正文")
}
