package rpc

import (
	"bytes"
	"context"
	"encoding/binary"
	"encoding/json"
	"errors"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/crypto"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/diag"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func makeTestWAV(sampleRate uint32, samples []int16) []byte {
	dataSize := len(samples) * 2
	buf := new(bytes.Buffer)
	buf.WriteString("RIFF")
	_ = binary.Write(buf, binary.LittleEndian, uint32(36+dataSize))
	buf.WriteString("WAVE")
	buf.WriteString("fmt ")
	_ = binary.Write(buf, binary.LittleEndian, uint32(16))
	_ = binary.Write(buf, binary.LittleEndian, uint16(1))
	_ = binary.Write(buf, binary.LittleEndian, uint16(1))
	_ = binary.Write(buf, binary.LittleEndian, sampleRate)
	_ = binary.Write(buf, binary.LittleEndian, sampleRate*2)
	_ = binary.Write(buf, binary.LittleEndian, uint16(2))
	_ = binary.Write(buf, binary.LittleEndian, uint16(16))
	buf.WriteString("data")
	_ = binary.Write(buf, binary.LittleEndian, uint32(dataSize))
	for _, s := range samples {
		_ = binary.Write(buf, binary.LittleEndian, s)
	}
	return buf.Bytes()
}

func TestVoiceDiagnosticsLoggingAndRedaction(t *testing.T) {
	dir := t.TempDir()
	diagPath := filepath.Join(dir, "voice-diag.jsonl")
	t.Setenv("HARNESS_CONTROL_DIAGNOSTICS_PATH", diagPath)
	diag.Init(dir)
	defer func() {
		t.Setenv("HARNESS_CONTROL_DIAGNOSTICS_PATH", "")
		diag.Init(dir)
	}()

	ctx := context.Background()
	st, err := store.OpenSQLite(filepath.Join(dir, "test.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer st.Close()
	vault, err := crypto.LoadOrInitVault(dir)
	if err != nil {
		t.Fatal(err)
	}
	svc := NewCatalogService(st, vault, nil, nil)
	secret := "sk-supersecretkey1234567890"
	encKey, err := vault.Encrypt(secret)
	if err != nil {
		t.Fatal(err)
	}
	_, err = st.UpsertModelProfile(ctx, &v1.ModelProfile{
		Id:      "qwen-1",
		Name:    "Qwen Test",
		Kind:    v1.ProviderKind_PROVIDER_KIND_OPENAI_COMPATIBLE,
		BaseUrl: "https://dashscope.aliyuncs.com/compatible-mode/v1",
	}, &encKey)
	if err != nil {
		t.Fatal(err)
	}

	// 1. Test 400 rejection (audio_too_short)
	w := httptest.NewRecorder()
	svc.transcribe(w, httptest.NewRequest(http.MethodPost, voicePath, strings.NewReader(`{"profileId":"qwen-1","audio":"dGVzdA=="}`)))
	if w.Code != 400 {
		t.Fatalf("expected 400, got %d", w.Code)
	}

	// 2. Test retry without context: attempt 1 returns 200 with NO_WORDS, attempt 2 returns 200 with text
	attempt := 0
	svc.providerClient.Transport = vendorStub(func(req *http.Request) (int, string) {
		attempt++
		if attempt == 1 {
			return 200, `{"code":"InvalidParameter","message":"NO_WORDS Bearer ` + secret + ` data:audio/wav;base64,AAAA","request_id":"req-1"}`
		}
		return 200, `{"output":{"sentence":{"text":"测试成功"}},"request_id":"req-2"}`
	})

	samples := make([]int16, 1600)
	samples[10] = -1234
	samples[20] = 2500
	wav := makeTestWAV(16000, samples)
	reqBody, _ := json.Marshal(voiceInput{ProfileID: "qwen-1", Audio: wav, Context: []string{"SwiftUI", "HarnessGroup"}})

	w2 := httptest.NewRecorder()
	svc.transcribe(w2, httptest.NewRequest(http.MethodPost, voicePath, bytes.NewReader(reqBody)))
	if w2.Code != 200 {
		t.Fatalf("expected 200, got %d: %s", w2.Code, w2.Body.String())
	}
	if attempt != 2 {
		t.Fatalf("expected 2 attempts, got %d", attempt)
	}

	rawLog, err := os.ReadFile(diagPath)
	if err != nil {
		t.Fatalf("read diag log: %v", err)
	}
	text := string(rawLog)
	if strings.Contains(text, secret) {
		t.Fatalf("secret leaked into diagnostic log")
	}
	if strings.Contains(text, "data:audio/wav;base64,AAAA") {
		t.Fatalf("audio base64 leaked into diagnostic log")
	}

	var events []map[string]any
	for _, line := range strings.Split(strings.TrimSpace(text), "\n") {
		var ev map[string]any
		if err := json.Unmarshal([]byte(line), &ev); err != nil {
			t.Fatalf("invalid jsonl line: %v", err)
		}
		events = append(events, ev)
	}
	// Other tests' background goroutines may append unrelated diagnostic events to the
	// shared log path, so only look at the voice events, in order.
	voiceEvents := events[:0]
	for _, ev := range events {
		if name, _ := ev["event"].(string); strings.HasPrefix(name, "voice_") {
			voiceEvents = append(voiceEvents, ev)
		}
	}
	events = voiceEvents
	if len(events) < 6 {
		t.Fatalf("expected at least 6 events, got %d", len(events))
	}
	if events[1]["event"] != "voice_request_rejected" || events[1]["reject_reason"] != "audio_too_short" {
		t.Fatalf("unexpected reject event: %#v", events[1])
	}
	recv := events[2]
	if recv["event"] != "voice_request_received" || recv["wav_valid"] != true || recv["wav_sample_rate"] != float64(16000) || recv["wav_peak_amplitude"] != float64(2500) || recv["wav_duration_ms"] != float64(100) {
		t.Fatalf("unexpected received event: %#v", recv)
	}
	a1 := events[3]
	if a1["event"] != "voice_qwen_attempt" || a1["attempt"] != float64(1) || a1["with_context"] != true || a1["has_no_words"] != true || a1["will_retry_without_context"] != true || a1["qwen_request_id"] != "req-1" {
		t.Fatalf("unexpected attempt 1 event: %#v", a1)
	}
	a2 := events[4]
	if a2["event"] != "voice_qwen_attempt" || a2["attempt"] != float64(2) || a2["with_context"] != false || a2["parsed_has_text"] != true || a2["parsed_text_len"] != float64(4) {
		t.Fatalf("unexpected attempt 2 event: %#v", a2)
	}
	fin := events[5]
	if fin["event"] != "voice_request_finished" || fin["http_status"] != float64(200) || fin["attempts"] != float64(2) {
		t.Fatalf("unexpected finished event: %#v", fin)
	}
}

type errRoundTripper struct{ err error }

func (e errRoundTripper) RoundTrip(*http.Request) (*http.Response, error) { return nil, e.err }

func TestVoiceErrorResponses(t *testing.T) {
	dir := t.TempDir()
	ctx := context.Background()
	st, err := store.OpenSQLite(filepath.Join(dir, "test.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer st.Close()
	vault, err := crypto.LoadOrInitVault(dir)
	if err != nil {
		t.Fatal(err)
	}
	svc := NewCatalogService(st, vault, nil, nil)
	secret := "sk-live-secret-999999"
	encKey, err := vault.Encrypt(secret)
	if err != nil {
		t.Fatal(err)
	}
	_, err = st.UpsertModelProfile(ctx, &v1.ModelProfile{
		Id:      "qwen-1",
		Name:    "Qwen",
		Kind:    v1.ProviderKind_PROVIDER_KIND_OPENAI_COMPATIBLE,
		BaseUrl: "https://dashscope.aliyuncs.com/compatible-mode/v1",
	}, &encKey)
	if err != nil {
		t.Fatal(err)
	}
	_, err = st.UpsertModelProfile(ctx, &v1.ModelProfile{
		Id:      "qwen-nokey",
		Name:    "Qwen NoKey",
		Kind:    v1.ProviderKind_PROVIDER_KIND_OPENAI_COMPATIBLE,
		BaseUrl: "https://dashscope.aliyuncs.com/compatible-mode/v1",
	}, nil)
	if err != nil {
		t.Fatal(err)
	}

	wav := makeTestWAV(16000, []int16{100, -200, 300, 400})
	call := func(profileID string) (int, map[string]string) {
		body, _ := json.Marshal(voiceInput{ProfileID: profileID, Audio: wav, Context: []string{"test"}})
		w := httptest.NewRecorder()
		svc.transcribe(w, httptest.NewRequest(http.MethodPost, voicePath, bytes.NewReader(body)))
		var resp map[string]string
		_ = json.Unmarshal(w.Body.Bytes(), &resp)
		return w.Code, resp
	}

	// 1. Missing API key -> 400 missing_api_key
	code, resp := call("qwen-nokey")
	if code != 400 || resp["code"] != "missing_api_key" || !strings.Contains(resp["message"], "密钥") {
		t.Fatalf("unexpected missing_api_key: %d %#v", code, resp)
	}

	// 2. Qwen 403 AllocationQuota.FreeTierOnly -> clear Chinese explanation (not raw English, not old generic)
	svc.providerClient.Transport = vendorStub(func(req *http.Request) (int, string) {
		return 403, `{"code":"AllocationQuota.FreeTierOnly","message":"Free quota exhausted. To continue accessing the model on a paid basis, please add funds or disable the \"use free tier only\" mode in the management console."}`
	})
	code, resp = call("qwen-1")
	wantFreeTier := "千问语音模型（qwen-audio-3.1-asr-flash）的免费额度已用完，且当前开启了“仅使用免费额度”。请充值，或在百炼管理后台关闭“仅使用免费额度”后重试。（AllocationQuota.FreeTierOnly）"
	if code != 502 || resp["code"] != "qwen_quota_free_tier_only" || resp["message"] != wantFreeTier {
		t.Fatalf("unexpected 403 FreeTierOnly:\ngot:  %d %#v\nwant: %q", code, resp, wantFreeTier)
	}

	// 3. Arrearage / balance insufficient -> clear Chinese explanation + code
	svc.providerClient.Transport = vendorStub(func(req *http.Request) (int, string) {
		return 403, `{"code":"Arrearage","message":"Access denied, please make sure your account is in good standing."}`
	})
	code, resp = call("qwen-1")
	if code != 502 || resp["code"] != "qwen_balance_insufficient" || !strings.Contains(resp["message"], "余额不足或已欠费") || !strings.Contains(resp["message"], "Arrearage") {
		t.Fatalf("unexpected Arrearage: %d %#v", code, resp)
	}

	// 4. InvalidApiKey (401) -> clear Chinese explanation + code
	svc.providerClient.Transport = vendorStub(func(req *http.Request) (int, string) {
		return 401, `{"code":"InvalidApiKey","message":"Invalid API-key provided."}`
	})
	code, resp = call("qwen-1")
	if code != 502 || resp["code"] != "qwen_invalid_api_key" || !strings.Contains(resp["message"], "密钥无效或已失效") || !strings.Contains(resp["message"], "InvalidApiKey") {
		t.Fatalf("unexpected InvalidApiKey: %d %#v", code, resp)
	}

	// 5. AccessDenied -> clear Chinese model permission explanation + code
	svc.providerClient.Transport = vendorStub(func(req *http.Request) (int, string) {
		return 403, `{"code":"AccessDenied","message":"You are not authorized to access this model."}`
	})
	code, resp = call("qwen-1")
	if code != 502 || resp["code"] != "qwen_access_denied" || !strings.Contains(resp["message"], "调用权限") || !strings.Contains(resp["message"], "AccessDenied") {
		t.Fatalf("unexpected AccessDenied: %d %#v", code, resp)
	}

	// 6. Throttling (429) -> clear Chinese rate limit explanation + code
	svc.providerClient.Transport = vendorStub(func(req *http.Request) (int, string) {
		return 429, `{"code":"Throttling.RateQuota","message":"Requests rate limit exceeded."}`
	})
	code, resp = call("qwen-1")
	if code != 502 || resp["code"] != "qwen_rate_limited" || !strings.Contains(resp["message"], "限流") || !strings.Contains(resp["message"], "Throttling.RateQuota") {
		t.Fatalf("unexpected Throttling: %d %#v", code, resp)
	}

	// 7. Unclassified Qwen error with specific message -> preserves message and code
	svc.providerClient.Transport = vendorStub(func(req *http.Request) (int, string) {
		return 400, `{"code":"CustomUpstreamError","message":"Audio codec unsupported for this region."}`
	})
	code, resp = call("qwen-1")
	if code != 502 || resp["code"] != "qwen_error" || resp["message"] != "Audio codec unsupported for this region.（CustomUpstreamError）" {
		t.Fatalf("unexpected unclassified error: %d %#v", code, resp)
	}

	// 8. Qwen 200 NO_WORDS -> 502 no_words
	svc.providerClient.Transport = vendorStub(func(req *http.Request) (int, string) {
		return 200, `{"code":"InvalidParameter","message":"NO_WORDS"}`
	})
	code, resp = call("qwen-1")
	if code != 502 || resp["code"] != "no_words" || resp["message"] != "没有识别到文字，请重新录音。" {
		t.Fatalf("unexpected NO_WORDS: %d %#v", code, resp)
	}

	// 9. Qwen 200 empty text -> 502 no_words
	svc.providerClient.Transport = vendorStub(func(req *http.Request) (int, string) {
		return 200, `{"output":{"sentence":{"text":""}}}`
	})
	code, resp = call("qwen-1")
	if code != 502 || resp["code"] != "no_words" || resp["message"] != "没有识别到文字，请重新录音。" {
		t.Fatalf("unexpected 200 empty: %d %#v", code, resp)
	}

	// 10. Transport failure with secret in error -> 502 qwen_transport_error, secret redacted
	svc.providerClient.Transport = errRoundTripper{err: errors.New("dial tcp timeout Bearer " + secret)}
	code, resp = call("qwen-1")
	if code != 502 || resp["code"] != "qwen_transport_error" || strings.Contains(resp["message"], secret) || !strings.Contains(resp["message"], "无法连接千问语音服务") {
		t.Fatalf("unexpected transport error: %d %#v", code, resp)
	}
}
