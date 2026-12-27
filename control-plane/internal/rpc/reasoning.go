package rpc

import (
	"context"
	"errors"
	"strings"
	"time"

	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

type reasoningSnapshot struct {
	expires time.Time
	models  map[string]*v1.ProviderModel
}

func (m *ChatGPTOAuthManager) rememberReasoning(id string, models []*v1.ProviderModel) reasoningSnapshot {
	snapshot := reasoningSnapshot{time.Now().Add(15 * time.Minute), make(map[string]*v1.ProviderModel)}
	for _, model := range models {
		snapshot.models[model.Id] = model
	}
	m.reasoningCatalog.Store(id, snapshot)
	return snapshot
}

// Validate after all session and compaction overrides. Omission selects the provider default.
func (m *ChatGPTOAuthManager) validateModelOptions(ctx context.Context, ep *v1.ModelEndpoint) error {
	effort := strings.TrimSpace(ep.ReasoningLevel)
	if effort == "" && ep.ReasoningEffort != 0 {
		effort = strings.ToLower(strings.TrimPrefix(ep.ReasoningEffort.String(), "REASONING_EFFORT_"))
	}
	if effort == "" && !ep.Priority {
		return nil
	}
	// "ultra" is a catalog preset (max reasoning with automatic task delegation), not a
	// Responses API reasoning.effort value; the API rejects it with HTTP 400. Send "max".
	if strings.EqualFold(effort, "ultra") {
		effort = "max"
		ep.ReasoningLevel = "max"
	}
	modelID := strings.TrimSpace(ep.Model)
	cached, _ := m.reasoningCatalog.Load(ep.ProfileId)
	snapshot, _ := cached.(reasoningSnapshot)
	if time.Now().After(snapshot.expires) {
		lookup, cancel := context.WithTimeout(ctx, 5*time.Second)
		defer cancel()
		client := catalogHTTPClient(peerAddrFromContext(ctx))
		defer client.CloseIdleConnections()
		baseURL := strings.TrimSpace(ep.BaseUrl)
		if baseURL == "" {
			baseURL = chatGPTAPIBase
		}
		profile := &v1.ModelProfile{Kind: ep.Kind, BaseUrl: baseURL, ExtraHeaders: ep.ExtraHeaders}
		if models, err := fetchProviderModels(lookup, client, profile, ep.ApiKey); err == nil {
			snapshot = m.rememberReasoning(ep.ProfileId, models)
		}
	}
	model := snapshot.models[modelID]
	if ep.Priority && model != nil && model.SupportsPriority != nil && !model.GetSupportsPriority() {
		return errors.New("当前 ChatGPT 模型不支持 Priority，请在模型菜单中关闭 Priority 或更换模型")
	}
	supported := model.GetSupportedReasoningLevels()
	if effort == "" || len(supported) == 0 {
		return nil
	}
	for _, level := range supported {
		if level.Effort == effort {
			return nil
		}
	}
	ep.ReasoningEffort = 0
	ep.ReasoningLevel = ""
	return nil
}
