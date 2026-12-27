package rpc

import (
	"bytes"
	"context"
	"encoding/json"
	"net/http"
	"net/url"
	"strings"
	"time"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/diag"
)

type webhookTerminalPayload struct {
	DeliveryID       string `json:"delivery_id"`
	RunID            string `json:"run_id"`
	SessionID        string `json:"session_id"`
	ProjectID        string `json:"project_id"`
	Status           string `json:"status"`
	ErrorMessage     string `json:"error_message,omitempty"`
	FinishedAtUnixMs int64  `json:"finished_at_unix_ms"`
}

// deliverTerminalWebhook dispatches at-most-once asynchronous terminal webhook
// notifications for runs that recorded a webhook_url on SubmitTurn (G7).
// Delivery failures are logged and never re-run the model.
func (s *ExecutionService) deliverTerminalWebhook(runID string) {
	if runID == "" || s.store == nil {
		return
	}
	if _, loaded := s.webhookDispatched.LoadOrStore(runID, struct{}{}); loaded {
		return
	}
	go func() {
		defer time.AfterFunc(5*time.Minute, func() {
			s.webhookDispatched.Delete(runID)
		})
		ctx, cancel := context.WithTimeout(context.Background(), 5*time.Second)
		rawURL, werr := s.store.GetRunWebhookURL(ctx, runID)
		rec, err := s.store.GetRun(ctx, runID)
		cancel()
		if werr != nil || err != nil || rec == nil {
			return
		}
		rawURL = strings.TrimSpace(rawURL)
		if rawURL == "" || !isTerminalRunStatus(rec.Status) {
			return
		}
		u, err := url.Parse(rawURL)
		if err != nil || (u.Scheme != "http" && u.Scheme != "https") || u.Hostname() == "" {
			diag.Log("webhook_skipped", map[string]any{
				"run_id": runID,
				"reason": "invalid_url",
			})
			return
		}

		payload := webhookTerminalPayload{
			DeliveryID:       runID,
			RunID:            rec.RunId,
			SessionID:        rec.SessionId,
			ProjectID:        rec.ProjectId,
			Status:           rec.Status.String(),
			ErrorMessage:     rec.ErrorMessage,
			FinishedAtUnixMs: rec.FinishedAtUnixMs,
		}
		body, err := json.Marshal(payload)
		if err != nil {
			return
		}

		client := s.webhookClient
		if client == nil {
			client = catalogHTTPClientWithTimeout("", 10*time.Second, 0)
		}

		backoffs := []time.Duration{0, 1 * time.Second, 3 * time.Second}
		var lastStatus int
		var lastErr string
		for attempt, wait := range backoffs {
			if wait > 0 {
				time.Sleep(wait)
			}
			reqCtx, reqCancel := context.WithTimeout(context.Background(), 10*time.Second)
			req, reqErr := http.NewRequestWithContext(reqCtx, http.MethodPost, rawURL, bytes.NewReader(body))
			if reqErr != nil {
				reqCancel()
				lastErr = reqErr.Error()
				break
			}
			req.Header.Set("Content-Type", "application/json")
			req.Header.Set("Idempotency-Key", runID)
			req.Header.Set("X-Harness-Delivery-Id", runID)
			req.Header.Set("X-Harness-Event", "run.terminal")

			resp, doErr := client.Do(req)
			reqCancel()
			if doErr != nil {
				lastErr = doErr.Error()
				continue
			}
			lastStatus = resp.StatusCode
			_ = resp.Body.Close()
			if resp.StatusCode >= 200 && resp.StatusCode < 300 {
				diag.Log("webhook_delivered", map[string]any{
					"run_id":   runID,
					"attempt":  attempt + 1,
					"status":   resp.StatusCode,
					"endpoint": u.Host,
				})
				return
			}
			if resp.StatusCode >= 400 && resp.StatusCode < 500 && resp.StatusCode != http.StatusTooManyRequests {
				break
			}
		}
		diag.Log("webhook_failed", map[string]any{
			"run_id":   runID,
			"status":   lastStatus,
			"error":    lastErr,
			"endpoint": u.Host,
		})
	}()
}
