package rpc

import (
	"bytes"
	"context"
	"encoding/base64"
	"encoding/json"
	"io"
	"net/http"
	"net/url"
	"strings"
	"time"

	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

const voicePath = "/api/v1/voice-transcription"

type voiceInput struct {
	ProfileID string   `json:"profileId"`
	Audio     []byte   `json:"audio"`
	Context   []string `json:"context"`
}

func (s *CatalogService) transcribe(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Cache-Control", "no-store")
	var in voiceInput
	if r.Method != http.MethodPost || json.NewDecoder(http.MaxBytesReader(w, r.Body, 9<<20)).Decode(&in) != nil ||
		len(in.Audio) < 44 || len(in.Audio) > 6<<20 || string(in.Audio[:4]) != "RIFF" || string(in.Audio[8:12]) != "WAVE" {
		w.WriteHeader(400)
		return
	}
	ctx, cancel := context.WithTimeout(r.Context(), 55*time.Second)
	defer cancel()
	stored, err := s.store.GetModelProfile(ctx, in.ProfileID)
	if err != nil || stored.Profile.Kind == v1.ProviderKind_PROVIDER_KIND_CHATGPT || balanceURL(stored.Profile.BaseUrl) != qwenBalance {
		w.WriteHeader(400)
		return
	}
	key, err := s.vault.Decrypt(stored.EncryptedApiKey)
	if err != nil || strings.TrimSpace(key) == "" {
		w.WriteHeader(400)
		return
	}
	base, _ := url.Parse(strings.TrimSpace(stored.Profile.BaseUrl))
	endpoint := "https://" + strings.ToLower(base.Hostname()) + "/api/v1/services/aigc/multimodal-generation/generation"
	text := recognize(ctx, s.providerClient, endpoint, strings.TrimSpace(key), in)
	if text == "" {
		w.WriteHeader(502)
		return
	}
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]string{"text": text})
}

func recognize(ctx context.Context, client *http.Client, endpoint, key string, in voiceInput) string {
	type content struct {
		Type  string            `json:"type"`
		Text  string            `json:"text,omitempty"`
		Audio map[string]string `json:"input_audio,omitempty"`
	}
	type message struct {
		Role    string    `json:"role"`
		Content []content `json:"content"`
	}
	messages := make([]message, 0, 6)
	for _, hint := range in.Context {
		if len(messages) >= 5 {
			break
		}
		runes := []rune(strings.TrimSpace(hint))
		if len(runes) == 0 {
			continue
		}
		messages = append(messages, message{"user", []content{{Type: "input_text", Text: string(runes[:min(len(runes), 400)])}}})
	}
	audio := message{"user", []content{{
		Type:  "input_audio",
		Audio: map[string]string{"data": "data:audio/wav;base64," + base64.StdEncoding.EncodeToString(in.Audio)},
	}}}
	for {
		body, _ := json.Marshal(map[string]any{
			"model": "qwen-audio-3.1-asr-flash", "input": map[string]any{"messages": append(messages, audio)},
			"parameters": map[string]any{"format": "wav", "sample_rate": 16000, "disfluency_removal_enabled": true},
		})
		req, err := http.NewRequestWithContext(ctx, http.MethodPost, endpoint, bytes.NewReader(body))
		if err != nil {
			return ""
		}
		req.Header.Set("Authorization", "Bearer "+key)
		req.Header.Set("Content-Type", "application/json")
		req.Header.Set("X-DashScope-SSE", "disable")
		res, err := client.Do(req)
		if err != nil {
			return ""
		}
		data, err := io.ReadAll(io.LimitReader(res.Body, 1<<20))
		res.Body.Close()
		if err != nil {
			return ""
		}
		ok := res.StatusCode >= 200 && res.StatusCode < 300
		if ok {
			if text := recognizedText(data); text != "" {
				return text
			}
		}
		// Retry at most once without hints. Do not replay authentication, quota or transport failures.
		if len(messages) == 0 || (!ok && res.StatusCode != 400 && res.StatusCode != 413 && res.StatusCode != 422) {
			return ""
		}
		messages = nil
	}
}

func recognizedText(data []byte) string {
	type segment struct{ Text string }
	type result struct {
		Text      string
		Sentence  segment
		Sentences []segment
		Choices   []struct {
			Message struct{ Content json.RawMessage }
		}
	}
	var response struct {
		result
		Output result
		Code   string
	}
	if json.Unmarshal(data, &response) != nil || response.Code != "" && response.Code != "200" {
		return ""
	}
	join := func(parts []segment) string {
		var b strings.Builder
		for _, part := range parts {
			b.WriteString(part.Text)
		}
		return strings.TrimSpace(b.String())
	}
	for _, out := range []result{response.Output, response.result} {
		for _, text := range []string{out.Text, out.Sentence.Text, join(out.Sentences)} {
			if text = strings.TrimSpace(text); text != "" {
				return text
			}
		}
		for _, choice := range out.Choices {
			var parts []segment
			var text string
			if json.Unmarshal(choice.Message.Content, &parts) == nil {
				text = join(parts)
			} else {
				_ = json.Unmarshal(choice.Message.Content, &text)
			}
			if text = strings.TrimSpace(text); text != "" {
				return text
			}
		}
	}
	return ""
}
