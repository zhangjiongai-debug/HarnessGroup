package rpc

import (
	"context"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"strings"
	"time"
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
func (m *ChatGPTOAuthManager) validateReasoning(ctx context.Context, ep *v1.ModelEndpoint) {
	effort := strings.TrimSpace(ep.ReasoningLevel)
	if effort == "" {
		if ep.ReasoningEffort == 0 {
			return
		}
		effort = strings.ToLower(strings.TrimPrefix(ep.ReasoningEffort.String(), "REASONING_EFFORT_"))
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
		client := catalogHTTPClient("")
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
	supported := snapshot.models[modelID].GetSupportedReasoningLevels()
	if len(supported) == 0 {
		return
	}
	for _, level := range supported {
		if level.Effort == effort {
			return
		}
	}
	ep.ReasoningEffort = 0
	ep.ReasoningLevel = ""
}
