package rpc

import (
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"strings"
	"time"

	"connectrpc.com/connect"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

// TestModel uses only a saved configuration. Never combine a stored credential
// with a client-supplied destination or echo a provider response.
func (s *CatalogService) TestModel(ctx context.Context, req *connect.Request[v1.TestModelRequest]) (*connect.Response[v1.TestModelResponse], error) {
	id := strings.TrimSpace(req.Msg.ProfileId)
	if id == "" {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("请先保存配置"))
	}
	ctx, cancel := context.WithTimeout(ctx, 45*time.Second)
	defer cancel()
	loader := ExecutionService{store: s.store, vault: s.vault, oauth: s.oauth, modelSync: s.modelSync}
	ep, err := loader.loadDecryptedModelEndpoint(ctx, id, false)
	if err != nil {
		return nil, connect.NewError(connect.CodeFailedPrecondition, err)
	}
	client := catalogHTTPClient(req.Peer().Addr)
	defer client.CloseIdleConnections()
	if err = probeInference(ctx, client, ep); err != nil {
		return nil, connect.NewError(connect.CodeUnavailable, err)
	}
	return connect.NewResponse(&v1.TestModelResponse{Ok: true}), nil
}

func probeInference(ctx context.Context, client *http.Client, ep *v1.ModelEndpoint) error {
	u, err := providerModelsURL(&v1.ModelProfile{BaseUrl: ep.BaseUrl, Kind: ep.Kind})
	if err != nil {
		return err
	}
	path := strings.TrimSuffix(u.Path, "/models")
	const prompt = "Reply only with OK."
	body := map[string]any{"model": ep.Model, "stream": ep.Stream}
	switch ep.Kind {
	case v1.ProviderKind_PROVIDER_KIND_OPENAI_RESPONSES, v1.ProviderKind_PROVIDER_KIND_CHATGPT:
		u.Path = path + "/responses"
		body["input"] = []any{map[string]string{"role": "user", "content": prompt}}
		body["store"] = false
		if ep.Kind == v1.ProviderKind_PROVIDER_KIND_CHATGPT {
			body["stream"] = true
			body["instructions"] = "Respond concisely."
		}
	case v1.ProviderKind_PROVIDER_KIND_GEMINI:
		u.Path = path + "/interactions"
		body["input"] = prompt
		body["store"] = false
		if ep.Temperature != nil {
			body["generation_config"] = map[string]any{"temperature": *ep.Temperature}
		}
	default:
		u.Path = path + "/chat/completions"
		body["messages"] = []any{map[string]string{"role": "user", "content": prompt}}
		if ep.Kind == v1.ProviderKind_PROVIDER_KIND_ANTHROPIC {
			u.Path = path + "/messages"
			body["max_tokens"] = 64
		}
	}
	if ep.Temperature != nil && ep.Kind != v1.ProviderKind_PROVIDER_KIND_CHATGPT && ep.Kind != v1.ProviderKind_PROVIDER_KIND_GEMINI {
		body["temperature"] = *ep.Temperature
	}
	data, err := json.Marshal(body)
	if err != nil {
		return errors.New("无效的推理参数")
	}
	r, err := http.NewRequestWithContext(ctx, "POST", u.String(), bytes.NewReader(data))
	if err != nil {
		return errors.New("无效的服务地址")
	}
	r.Header.Set("Content-Type", "application/json")
	for k, v := range ep.ExtraHeaders {
		if IsInternalEndpointHeader(k) {
			continue
		}
		r.Header.Set(k, v)
	}
	if ep.Kind == v1.ProviderKind_PROVIDER_KIND_ANTHROPIC {
		r.Header.Set("anthropic-version", "2023-06-01")
		r.Header.Set("x-api-key", ep.ApiKey)
	} else if ep.Kind == v1.ProviderKind_PROVIDER_KIND_GEMINI {
		if ep.ApiKey != "" {
			r.Header.Set("x-goog-api-key", ep.ApiKey)
		}
	} else if ep.ApiKey != "" {
		r.Header.Set("Authorization", "Bearer "+ep.ApiKey)
	}
	if ep.Stream || ep.Kind == v1.ProviderKind_PROVIDER_KIND_CHATGPT {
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
