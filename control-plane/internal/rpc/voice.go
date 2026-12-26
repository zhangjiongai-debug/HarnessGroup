package rpc

import (
	"bytes"
	"context"
	"crypto/rand"
	"encoding/base64"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"regexp"
	"sort"
	"strings"
	"time"
	"unicode/utf8"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/diag"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

const voicePath = "/api/v1/voice-transcription"

var (
	voiceBearerRe    = regexp.MustCompile(`(?i)Bearer\s+[A-Za-z0-9._\-+/=]+`)
	voiceSKRe        = regexp.MustCompile(`sk-[A-Za-z0-9_\-]{8,}`)
	voiceDataAudioRe = regexp.MustCompile(`data:audio/[^"'\s]+`)
	voiceAuthJSONRe  = regexp.MustCompile(`(?i)("authorization"\s*:\s*)"[^"]*"`)
)

type voiceInput struct {
	ProfileID string   `json:"profileId"`
	Audio     []byte   `json:"audio"`
	Context   []string `json:"context"`
}

type wavInfo struct {
	Valid         bool
	AudioFormat   uint16
	Channels      uint16
	SampleRate    uint32
	BitsPerSample uint16
	DataBytes     int
	DurationMs    int64
	PeakAmplitude int
}

type voiceProfileMeta struct {
	ProfileID   string
	ProfileName string
	ProfileKind string
	ProfileHost string
}

type voiceRecognizeResult struct {
	Text       string
	Attempts   int
	ErrCode    string
	ErrMessage string
}

func writeVoiceError(w http.ResponseWriter, status int, code, message string) int {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	payload, _ := json.Marshal(map[string]string{
		"code":    code,
		"message": message,
	})
	payload = append(payload, '\n')
	_, _ = w.Write(payload)
	return len(payload)
}

func newVoiceReqID() string {
	var b [8]byte
	if _, err := rand.Read(b[:]); err != nil {
		return fmt.Sprintf("%d", time.Now().UnixNano())
	}
	return hex.EncodeToString(b[:])
}

func inspectWAV(audio []byte) wavInfo {
	info := wavInfo{PeakAmplitude: -1}
	if len(audio) < 12 || string(audio[:4]) != "RIFF" || string(audio[8:12]) != "WAVE" {
		return info
	}
	var hasFmt, hasData bool
	var dataStart, dataEnd int
	i := 12
	for i+8 <= len(audio) {
		chunkID := string(audio[i : i+4])
		chunkSize := int(binary.LittleEndian.Uint32(audio[i+4 : i+8]))
		start := i + 8
		if chunkSize < 0 || start > len(audio) {
			break
		}
		if chunkID == "fmt " && start+16 <= len(audio) {
			info.AudioFormat = binary.LittleEndian.Uint16(audio[start : start+2])
			info.Channels = binary.LittleEndian.Uint16(audio[start+2 : start+4])
			info.SampleRate = binary.LittleEndian.Uint32(audio[start+4 : start+8])
			info.BitsPerSample = binary.LittleEndian.Uint16(audio[start+14 : start+16])
			hasFmt = true
		} else if chunkID == "data" {
			end := start + chunkSize
			if end > len(audio) || end < start {
				end = len(audio)
			}
			info.DataBytes = end - start
			dataStart = start
			dataEnd = end
			hasData = true
		}
		next := start + chunkSize + (chunkSize & 1)
		if next <= i {
			break
		}
		i = next
	}
	info.Valid = hasFmt && hasData
	if hasFmt && hasData && info.SampleRate > 0 && info.Channels > 0 && info.BitsPerSample >= 8 {
		bytesPerSec := uint64(info.SampleRate) * uint64(info.Channels) * uint64(info.BitsPerSample/8)
		if bytesPerSec > 0 {
			info.DurationMs = int64(uint64(info.DataBytes) * 1000 / bytesPerSec)
		}
	}
	if hasData && (!hasFmt || (info.AudioFormat == 1 && info.BitsPerSample == 16)) {
		peak := 0
		for j := dataStart; j+1 < dataEnd; j += 2 {
			sample := int(int16(binary.LittleEndian.Uint16(audio[j : j+2])))
			if sample < 0 {
				sample = -sample
			}
			if sample > peak {
				peak = sample
			}
		}
		info.PeakAmplitude = peak
	}
	return info
}

func contextLengths(items []string) []int {
	out := make([]int, len(items))
	for i, item := range items {
		out[i] = utf8.RuneCountInString(item)
	}
	return out
}

func sanitizeVoiceDiag(s, secretKey string, maxRunes int) string {
	if secretKey != "" {
		s = strings.ReplaceAll(s, secretKey, "[REDACTED]")
	}
	s = voiceBearerRe.ReplaceAllString(s, "Bearer [REDACTED]")
	s = voiceSKRe.ReplaceAllString(s, "sk-[REDACTED]")
	s = voiceDataAudioRe.ReplaceAllString(s, "data:audio/[REDACTED]")
	s = voiceAuthJSONRe.ReplaceAllString(s, "$1\"[REDACTED]\"")
	if maxRunes > 0 {
		s = truncDiag(s, maxRunes)
	}
	return s
}

func stringifyJSONScalar(v any) string {
	switch x := v.(type) {
	case nil:
		return ""
	case string:
		return x
	case float64:
		if x == float64(int64(x)) {
			return fmt.Sprintf("%d", int64(x))
		}
		return fmt.Sprintf("%g", x)
	default:
		return fmt.Sprintf("%v", x)
	}
}

func inspectQwenResponse(data []byte, headerReqID, secretKey string) map[string]any {
	out := map[string]any{
		"response_bytes":      len(data),
		"response_json_valid": false,
		"response_top_keys":   []string{},
		"qwen_code":           "",
		"qwen_message":        "",
		"qwen_request_id":     headerReqID,
		"has_no_words":        bytes.Contains(data, []byte("NO_WORDS")),
	}
	var raw map[string]any
	if err := json.Unmarshal(data, &raw); err == nil && raw != nil {
		out["response_json_valid"] = true
		keys := make([]string, 0, len(raw))
		for k := range raw {
			keys = append(keys, k)
		}
		sort.Strings(keys)
		out["response_top_keys"] = keys

		code := stringifyJSONScalar(raw["code"])
		msg := stringifyJSONScalar(raw["message"])
		if errObj, ok := raw["error"].(map[string]any); ok {
			if code == "" {
				code = stringifyJSONScalar(errObj["code"])
			}
			if msg == "" {
				msg = stringifyJSONScalar(errObj["message"])
			}
		}
		reqID := stringifyJSONScalar(raw["request_id"])
		if reqID == "" {
			reqID = stringifyJSONScalar(raw["requestId"])
		}
		if reqID == "" {
			reqID = headerReqID
		}
		out["qwen_code"] = sanitizeVoiceDiag(code, secretKey, 120)
		out["qwen_message"] = sanitizeVoiceDiag(msg, secretKey, 500)
		out["qwen_request_id"] = sanitizeVoiceDiag(reqID, secretKey, 120)
		if strings.Contains(code, "NO_WORDS") || strings.Contains(msg, "NO_WORDS") {
			out["has_no_words"] = true
		}
	}
	out["response_body_preview"] = sanitizeVoiceDiag(string(data), secretKey, 2000)
	return out
}

func (s *CatalogService) transcribe(w http.ResponseWriter, r *http.Request) {
	startedAt := time.Now()
	reqID := newVoiceReqID()
	w.Header().Set("Cache-Control", "no-store")

	if r.Method != http.MethodPost {
		diag.Log("voice_request_rejected", map[string]any{
			"voice_req_id":   reqID,
			"http_status":    400,
			"reject_reason":  "method_not_post",
			"method":         r.Method,
			"content_length": r.ContentLength,
			"latency_ms":     time.Since(startedAt).Milliseconds(),
		})
		writeVoiceError(w, 400, "invalid_request", "语音识别请求方式无效。")
		return
	}

	var in voiceInput
	if err := json.NewDecoder(http.MaxBytesReader(w, r.Body, 9<<20)).Decode(&in); err != nil {
		diag.Log("voice_request_rejected", map[string]any{
			"voice_req_id":   reqID,
			"http_status":    400,
			"reject_reason":  "invalid_json",
			"method":         r.Method,
			"content_length": r.ContentLength,
			"decode_error":   sanitizeVoiceDiag(err.Error(), "", 200),
			"latency_ms":     time.Since(startedAt).Milliseconds(),
		})
		writeVoiceError(w, 400, "invalid_request", "语音识别请求格式无效。")
		return
	}

	wav := inspectWAV(in.Audio)
	ctxLens := contextLengths(in.Context)
	diag.Log("voice_request_received", map[string]any{
		"voice_req_id":        reqID,
		"profile_id":          in.ProfileID,
		"audio_bytes":         len(in.Audio),
		"wav_valid":           wav.Valid,
		"wav_audio_format":    wav.AudioFormat,
		"wav_channels":        wav.Channels,
		"wav_sample_rate":     wav.SampleRate,
		"wav_bits_per_sample": wav.BitsPerSample,
		"wav_data_bytes":      wav.DataBytes,
		"wav_duration_ms":     wav.DurationMs,
		"wav_peak_amplitude":  wav.PeakAmplitude,
		"context_count":       len(in.Context),
		"context_lengths":     ctxLens,
	})

	if len(in.Audio) < 44 || len(in.Audio) > 6<<20 || string(in.Audio[:4]) != "RIFF" || string(in.Audio[8:12]) != "WAVE" {
		reason := "audio_not_riff_wave"
		if len(in.Audio) < 44 {
			reason = "audio_too_short"
		} else if len(in.Audio) > 6<<20 {
			reason = "audio_too_large"
		}
		diag.Log("voice_request_rejected", map[string]any{
			"voice_req_id":  reqID,
			"profile_id":    in.ProfileID,
			"audio_bytes":   len(in.Audio),
			"wav_valid":     wav.Valid,
			"http_status":   400,
			"reject_reason": reason,
			"latency_ms":    time.Since(startedAt).Milliseconds(),
		})
		writeVoiceError(w, 400, "invalid_audio", "录音数据无效或超出大小限制，请重新录音。")
		return
	}

	ctx, cancel := context.WithTimeout(r.Context(), 55*time.Second)
	defer cancel()
	stored, err := s.getModelProfileWithSync(ctx, in.ProfileID)
	if err != nil {
		diag.Log("voice_request_rejected", map[string]any{
			"voice_req_id":  reqID,
			"profile_id":    in.ProfileID,
			"http_status":   400,
			"reject_reason": "profile_not_found",
			"store_error":   sanitizeVoiceDiag(err.Error(), "", 200),
			"latency_ms":    time.Since(startedAt).Milliseconds(),
		})
		writeVoiceError(w, 400, "invalid_profile", "未找到对应的千问模型配置，请在模型设置中重新选择。")
		return
	}

	base, _ := url.Parse(strings.TrimSpace(stored.Profile.BaseUrl))
	host := ""
	if base != nil {
		host = strings.ToLower(base.Hostname())
	}
	meta := voiceProfileMeta{
		ProfileID:   in.ProfileID,
		ProfileName: stored.Profile.Name,
		ProfileKind: stored.Profile.Kind.String(),
		ProfileHost: host,
	}

	if stored.Profile.Kind == v1.ProviderKind_PROVIDER_KIND_CHATGPT || balanceURL(stored.Profile.BaseUrl) != qwenBalance {
		reason := "profile_not_qwen_host"
		if stored.Profile.Kind == v1.ProviderKind_PROVIDER_KIND_CHATGPT {
			reason = "profile_is_chatgpt"
		}
		diag.Log("voice_request_rejected", map[string]any{
			"voice_req_id":  reqID,
			"profile_id":    meta.ProfileID,
			"profile_name":  meta.ProfileName,
			"profile_kind":  meta.ProfileKind,
			"profile_host":  meta.ProfileHost,
			"http_status":   400,
			"reject_reason": reason,
			"latency_ms":    time.Since(startedAt).Milliseconds(),
		})
		writeVoiceError(w, 400, "invalid_profile", "当前模型配置不支持千问语音识别，请在模型设置中选择千问配置。")
		return
	}

	key, err := s.vault.Decrypt(stored.EncryptedApiKey)
	if err != nil || strings.TrimSpace(key) == "" {
		fields := map[string]any{
			"voice_req_id":  reqID,
			"profile_id":    meta.ProfileID,
			"profile_name":  meta.ProfileName,
			"profile_kind":  meta.ProfileKind,
			"profile_host":  meta.ProfileHost,
			"http_status":   400,
			"reject_reason": "api_key_empty",
			"latency_ms":    time.Since(startedAt).Milliseconds(),
		}
		if err != nil {
			fields["reject_reason"] = "api_key_decrypt_failed"
			fields["decrypt_error"] = sanitizeVoiceDiag(err.Error(), "", 200)
		}
		diag.Log("voice_request_rejected", fields)
		writeVoiceError(w, 400, "missing_api_key", "请重新配置千问 API 密钥。")
		return
	}

	endpoint := "https://" + host + "/api/v1/services/aigc/multimodal-generation/generation"
	res := recognizeWithDiag(ctx, s.providerClient, endpoint, strings.TrimSpace(key), in, reqID, meta)
	if res.Text == "" {
		errCode := res.ErrCode
		errMsg := res.ErrMessage
		if errCode == "" {
			errCode = "no_words"
		}
		if errMsg == "" {
			errMsg = "没有识别到文字，请重新录音。"
		}
		respBytes := writeVoiceError(w, 502, errCode, errMsg)
		diag.Log("voice_request_finished", map[string]any{
			"voice_req_id":    reqID,
			"profile_id":      meta.ProfileID,
			"profile_name":    meta.ProfileName,
			"profile_kind":    meta.ProfileKind,
			"profile_host":    meta.ProfileHost,
			"http_status":     502,
			"attempts":        res.Attempts,
			"parsed_has_text": false,
			"parsed_text_len": 0,
			"response_bytes":  respBytes,
			"error_code":      errCode,
			"error_message":   errMsg,
			"latency_ms":      time.Since(startedAt).Milliseconds(),
		})
		return
	}
	w.Header().Set("Content-Type", "application/json")
	payload, _ := json.Marshal(map[string]string{"text": res.Text})
	payload = append(payload, '\n')
	_, _ = w.Write(payload)
	diag.Log("voice_request_finished", map[string]any{
		"voice_req_id":    reqID,
		"profile_id":      meta.ProfileID,
		"profile_name":    meta.ProfileName,
		"profile_kind":    meta.ProfileKind,
		"profile_host":    meta.ProfileHost,
		"http_status":     200,
		"attempts":        res.Attempts,
		"parsed_has_text": true,
		"parsed_text_len": utf8.RuneCountInString(res.Text),
		"response_bytes":  len(payload),
		"latency_ms":      time.Since(startedAt).Milliseconds(),
	})
}

func recognize(ctx context.Context, client *http.Client, endpoint, key string, in voiceInput) string {
	return recognizeWithDiag(ctx, client, endpoint, key, in, "", voiceProfileMeta{ProfileID: in.ProfileID}).Text
}

func recognizeWithDiag(ctx context.Context, client *http.Client, endpoint, key string, in voiceInput, reqID string, meta voiceProfileMeta) voiceRecognizeResult {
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

	const modelName = "qwen-audio-3.1-asr-flash"
	const sseHeader = "disable"
	params := map[string]any{"format": "wav", "sample_rate": 16000, "disfluency_removal_enabled": true}

	attempt := 0
	for {
		attempt++
		attemptStart := time.Now()
		msgLens := make([]int, len(messages))
		for i, m := range messages {
			if len(m.Content) > 0 {
				msgLens[i] = utf8.RuneCountInString(m.Content[0].Text)
			}
		}
		body, _ := json.Marshal(map[string]any{
			"model": modelName, "input": map[string]any{"messages": append(messages, audio)},
			"parameters": params,
		})

		attemptFields := map[string]any{
			"voice_req_id":            reqID,
			"attempt":                 attempt,
			"profile_id":              meta.ProfileID,
			"profile_name":            meta.ProfileName,
			"profile_kind":            meta.ProfileKind,
			"profile_host":            meta.ProfileHost,
			"endpoint":                endpoint,
			"model":                   modelName,
			"parameters":              params,
			"x_dashscope_sse":         sseHeader,
			"with_context":            len(messages) > 0,
			"context_message_count":   len(messages),
			"context_message_lengths": msgLens,
			"request_body_bytes":      len(body),
		}

		req, err := http.NewRequestWithContext(ctx, http.MethodPost, endpoint, bytes.NewReader(body))
		if err != nil {
			errStr := sanitizeVoiceDiag(err.Error(), key, 240)
			attemptFields["outcome"] = "request_build_error"
			attemptFields["error"] = errStr
			attemptFields["latency_ms"] = time.Since(attemptStart).Milliseconds()
			diag.Log("voice_qwen_attempt", attemptFields)
			return voiceRecognizeResult{Attempts: attempt, ErrCode: "qwen_request_error", ErrMessage: "构造千问语音识别请求失败：" + errStr}
		}
		req.Header.Set("Authorization", "Bearer "+key)
		req.Header.Set("Content-Type", "application/json")
		req.Header.Set("X-DashScope-SSE", sseHeader)
		res, err := client.Do(req)
		if err != nil {
			errStr := sanitizeVoiceDiag(err.Error(), key, 240)
			attemptFields["outcome"] = "transport_error"
			attemptFields["error"] = errStr
			attemptFields["latency_ms"] = time.Since(attemptStart).Milliseconds()
			diag.Log("voice_qwen_attempt", attemptFields)
			return voiceRecognizeResult{Attempts: attempt, ErrCode: "qwen_transport_error", ErrMessage: "无法连接千问语音服务：" + errStr}
		}
		data, err := io.ReadAll(io.LimitReader(res.Body, 1<<20))
		res.Body.Close()
		latencyMs := time.Since(attemptStart).Milliseconds()
		attemptFields["qwen_status"] = res.StatusCode
		attemptFields["latency_ms"] = latencyMs
		if err != nil {
			errStr := sanitizeVoiceDiag(err.Error(), key, 240)
			attemptFields["outcome"] = "body_read_error"
			attemptFields["error"] = errStr
			diag.Log("voice_qwen_attempt", attemptFields)
			return voiceRecognizeResult{Attempts: attempt, ErrCode: "qwen_transport_error", ErrMessage: "读取千问语音服务响应失败：" + errStr}
		}

		ok := res.StatusCode >= 200 && res.StatusCode < 300
		attemptFields["qwen_ok"] = ok
		for k, v := range inspectQwenResponse(data, res.Header.Get("X-Request-Id"), key) {
			attemptFields[k] = v
		}

		var text string
		if ok {
			text = recognizedText(data)
		}
		attemptFields["parsed_has_text"] = text != ""
		attemptFields["parsed_text_len"] = utf8.RuneCountInString(text)

		if ok && text != "" {
			attemptFields["outcome"] = "parsed_text"
			attemptFields["will_retry_without_context"] = false
			diag.Log("voice_qwen_attempt", attemptFields)
			return voiceRecognizeResult{Text: text, Attempts: attempt}
		}

		// Retry at most once without hints. Do not replay authentication, quota or transport failures.
		willRetry := !(len(messages) == 0 || (!ok && res.StatusCode != 400 && res.StatusCode != 413 && res.StatusCode != 422))
		attemptFields["will_retry_without_context"] = willRetry
		switch {
		case !ok:
			if hasNW, _ := attemptFields["has_no_words"].(bool); hasNW {
				attemptFields["outcome"] = "non_2xx_no_words"
			} else {
				attemptFields["outcome"] = "non_2xx"
			}
		case attemptFields["has_no_words"] == true:
			attemptFields["outcome"] = "2xx_no_words"
		case attemptFields["qwen_code"] != "" && attemptFields["qwen_code"] != "200":
			attemptFields["outcome"] = "2xx_code_error"
		default:
			attemptFields["outcome"] = "2xx_empty_parsed_text"
		}
		diag.Log("voice_qwen_attempt", attemptFields)

		if !willRetry {
			hasNW, _ := attemptFields["has_no_words"].(bool)
			qwenCode, _ := attemptFields["qwen_code"].(string)
			qwenMsg, _ := attemptFields["qwen_message"].(string)
			errCode, errMsg := formatQwenVoiceError(res.StatusCode, ok, hasNW, qwenCode, qwenMsg, modelName, key)
			return voiceRecognizeResult{Attempts: attempt, ErrCode: errCode, ErrMessage: errMsg}
		}
		messages = nil
	}
}

func formatQwenVoiceError(status int, ok bool, hasNoWords bool, qwenCode, qwenMsg, modelName, secretKey string) (string, string) {
	if hasNoWords {
		return "no_words", "没有识别到文字，请重新录音。"
	}
	cleanCode := strings.TrimSpace(sanitizeVoiceDiag(qwenCode, secretKey, 80))
	cleanMsg := strings.TrimSpace(sanitizeVoiceDiag(qwenMsg, secretKey, 300))
	lowerCode := strings.ToLower(cleanCode)
	lowerMsg := strings.ToLower(cleanMsg)

	codeTag := cleanCode
	if codeTag == "" && !ok && status > 0 {
		codeTag = fmt.Sprintf("HTTP %d", status)
	}
	withTag := func(zh string) string {
		if codeTag != "" {
			return zh + "（" + codeTag + "）"
		}
		return zh
	}

	switch {
	case lowerCode == "allocationquota.freetieronly" ||
		strings.Contains(lowerCode, "freetieronly") ||
		strings.Contains(lowerMsg, "free quota exhausted") ||
		strings.Contains(lowerMsg, "use free tier only"):
		return "qwen_quota_free_tier_only", withTag(
			fmt.Sprintf("千问语音模型（%s）的免费额度已用完，且当前开启了“仅使用免费额度”。请充值，或在百炼管理后台关闭“仅使用免费额度”后重试。", modelName),
		)

	case lowerCode == "arrearage" ||
		strings.Contains(lowerCode, "insufficientbalance") ||
		strings.Contains(lowerCode, "overdue") ||
		strings.Contains(lowerMsg, "arrearage") ||
		strings.Contains(lowerMsg, "overdue") ||
		strings.Contains(lowerMsg, "insufficient balance") ||
		strings.Contains(lowerMsg, "in debt"):
		return "qwen_balance_insufficient", withTag(
			fmt.Sprintf("千问账户余额不足或已欠费，语音模型（%s）已暂停调用。请充值后重试。", modelName),
		)

	case strings.HasPrefix(lowerCode, "allocationquota") ||
		strings.Contains(lowerCode, "quotaexhausted") ||
		strings.Contains(lowerMsg, "quota exhausted") ||
		strings.Contains(lowerMsg, "exceeded your current quota"):
		return "qwen_quota_exhausted", withTag(
			fmt.Sprintf("千问语音模型（%s）的调用额度已用完，请充值或调整额度后重试。", modelName),
		)

	case lowerCode == "invalidapikey" ||
		lowerCode == "unauthorized" ||
		strings.Contains(lowerCode, "invalid_api_key") ||
		strings.Contains(lowerMsg, "invalid api-key") ||
		strings.Contains(lowerMsg, "invalid api key") ||
		(!ok && status == 401):
		return "qwen_invalid_api_key", withTag("千问 API 密钥无效或已失效，请在模型设置中重新配置密钥。")

	case strings.Contains(lowerCode, "accessdenied") ||
		strings.Contains(lowerCode, "nopermission") ||
		lowerCode == "modelnotfound" ||
		strings.Contains(lowerMsg, "not authorized to access") ||
		strings.Contains(lowerMsg, "no permission") ||
		strings.Contains(lowerMsg, "model does not exist"):
		return "qwen_access_denied", withTag(
			fmt.Sprintf("当前千问账号没有语音模型（%s）的调用权限或模型未开通，请在百炼控制台检查模型权限。", modelName),
		)

	case strings.HasPrefix(lowerCode, "throttling") ||
		strings.Contains(lowerCode, "limitrequests") ||
		strings.Contains(lowerCode, "ratelimit") ||
		(!ok && status == 429):
		return "qwen_rate_limited", withTag("千问语音识别请求过于频繁，已触发限流，请稍后重试。")

	case lowerCode == "datainspectionfailed":
		return "qwen_content_blocked", withTag("千问语音识别请求未通过内容安全检查。")

	case strings.HasPrefix(lowerCode, "internalerror") ||
		lowerCode == "serviceunavailable" ||
		lowerCode == "systemerror" ||
		(!ok && status >= 500):
		if cleanCode != "" {
			return "qwen_upstream_error", fmt.Sprintf("千问语音服务暂时不可用（HTTP %d，%s），请稍后重试。", status, cleanCode)
		}
		return "qwen_upstream_error", fmt.Sprintf("千问语音服务暂时不可用（HTTP %d），请稍后重试。", status)

	case cleanMsg != "":
		if cleanCode != "" && !strings.Contains(cleanMsg, cleanCode) {
			return "qwen_error", cleanMsg + "（" + cleanCode + "）"
		}
		return "qwen_error", cleanMsg

	case !ok:
		if cleanCode != "" {
			return "qwen_error", fmt.Sprintf("千问语音识别请求失败（HTTP %d，%s）。", status, cleanCode)
		}
		return "qwen_error", fmt.Sprintf("千问语音识别请求失败（HTTP %d）。", status)

	case cleanCode != "" && cleanCode != "200":
		return "qwen_error", fmt.Sprintf("千问语音识别返回错误（%s）。", cleanCode)

	default:
		return "no_words", "没有识别到文字，请重新录音。"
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
