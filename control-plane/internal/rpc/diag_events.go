package rpc

import (
	"unicode/utf8"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/diag"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func truncDiag(s string, n int) string {
	if utf8.RuneCountInString(s) <= n {
		return s
	}
	r := []rune(s)
	return string(r[:n])
}

func usageDiag(u *v1.TokenUsage) map[string]any {
	if u == nil {
		return nil
	}
	return map[string]any{
		"input_tokens":       u.InputTokens,
		"output_tokens":      u.OutputTokens,
		"cache_read_tokens":  u.CacheReadTokens,
		"cache_write_tokens": u.CacheWriteTokens,
	}
}

// diagRunEvent mirrors lifecycle, usage and activity events forwarded by workers into the
// control-plane diagnostic log. It never modifies the event.
func diagRunEvent(workerID string, ev *v1.RunEvent) {
	if ev == nil {
		return
	}
	fields := map[string]any{
		"run_id":           ev.RunId,
		"session_id":       ev.SessionId,
		"worker_id":        workerID,
		"seq":              ev.Seq,
		"event_ts_unix_ms": ev.TimestampUnixMs,
	}
	var name string
	switch p := ev.Payload.(type) {
	case *v1.RunEvent_StatusChanged:
		name = "run_status_changed"
		fields["status"] = p.StatusChanged.GetStatus().String()
		fields["detail"] = truncDiag(p.StatusChanged.GetDetail(), 500)
		fields["round"] = p.StatusChanged.GetRound()
	case *v1.RunEvent_UsageRecorded:
		name = "usage_forwarded"
		u := p.UsageRecorded
		fields["category"] = u.GetCategory().String()
		fields["provider_name"] = u.GetProviderName()
		fields["model"] = u.GetModel()
		fields["usage"] = usageDiag(u.GetUsage())
	case *v1.RunEvent_RunCompleted:
		name = "run_completed"
		fields["total_usage"] = usageDiag(p.RunCompleted.GetTotalUsage())
	case *v1.RunEvent_RunFailed:
		name = "run_failed"
		fields["code"] = p.RunFailed.GetCode()
		fields["message"] = truncDiag(p.RunFailed.GetMessage(), 4000)
		fields["retryable"] = p.RunFailed.GetRetryable()
	case *v1.RunEvent_RunPaused:
		name = "run_paused"
		fields["reason"] = p.RunPaused.GetReason().String()
		fields["detail"] = truncDiag(p.RunPaused.GetDetail(), 1000)
		fields["total_usage"] = usageDiag(p.RunPaused.GetTotalUsage())
	case *v1.RunEvent_ActivityLogged:
		name = "activity"
		a := p.ActivityLogged
		fields["category"] = a.GetCategory().String()
		fields["source"] = a.GetSource()
		fields["summary"] = truncDiag(a.GetSummary(), 500)
		fields["detail"] = truncDiag(a.GetDetail(), 2000)
	default:
		return
	}
	diag.Log(name, fields)
}
