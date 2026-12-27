package store

import (
	"context"
	"database/sql"
	"errors"
	"strings"
	"time"

	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"google.golang.org/protobuf/proto"
)

var (
	ErrSessionBusy  = errors.New("会话正在运行，请等待当前任务结束后重试")
	ErrEmptySession = errors.New("当前会话还没有可压缩的上下文")
	ErrStaleHistory = errors.New("会话历史已更新，请重新读取后提交")
	ErrStaleRun     = errors.New("run no longer owns this session")
)

// ReadyTurn is returned only after the transaction which granted ownership commits.
// History excludes Input, which is sent separately to the worker.
// When Deduplicated is true, ExistingRun holds the previously admitted run for the same
// (session_id, client_request_id) and the caller must NOT dispatch a duplicate run.
type ReadyTurn struct {
	RunID            string
	Session          *v1.SessionDetail
	Input            *v1.ChatMessage
	EncryptedOptions string
	Deduplicated     bool
	ExistingRun      *v1.RunRecord
}

func readSession(ctx context.Context, tx *sql.Tx, id string) (*v1.SessionDetail, error) {
	var raw string
	err := tx.QueryRowContext(ctx, `SELECT detail_json FROM sessions WHERE id = ?`, id).Scan(&raw)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, ErrNotFound
	}
	if err != nil {
		return nil, err
	}
	var detail v1.SessionDetail
	if err := pjsonUnmarshal.Unmarshal([]byte(raw), &detail); err != nil {
		return nil, err
	}
	if detail.GetSummary().GetId() != id || id == "" {
		return nil, errors.New("invalid session summary")
	}
	return &detail, nil
}

func saveSession(ctx context.Context, tx *sql.Tx, detail *v1.SessionDetail) error {
	raw, err := marshalJSON(detail)
	if err != nil {
		return err
	}
	_, err = tx.ExecContext(ctx, `UPDATE sessions SET detail_json = ?, updated_at_ms = ? WHERE id = ?`, raw, detail.Summary.UpdatedAtUnixMs, detail.Summary.Id)
	return err
}

func sameHistory(a, b []*v1.ChatMessage) bool {
	return proto.Equal(&v1.SessionDetail{Messages: a}, &v1.SessionDetail{Messages: b})
}

// A resend can carry a new ID and timestamp. Match only the unanswered tail
// after failure, including every content block (in particular, image bytes).
func retriesLastInput(detail *v1.SessionDetail, input *v1.ChatMessage) bool {
	if detail.Summary.LastRunStatus != v1.RunStatus_RUN_STATUS_FAILED ||
		len(detail.Messages) == 0 || input.GetRole() != "user" || input.Synthetic || len(input.Blocks) == 0 {
		return false
	}
	last := detail.Messages[len(detail.Messages)-1]
	return proto.Equal(last, &v1.ChatMessage{
		Id:               last.Id,
		CreatedAtUnixMs:  last.CreatedAtUnixMs,
		Role:             input.Role,
		Blocks:           input.Blocks,
		CompactedRequest: input.CompactedRequest,
		CompactedImages:  input.CompactedImages,
	})
}

func activateTurn(detail *v1.SessionDetail, runID string, input *v1.ChatMessage) *ReadyTurn {
	retry := retriesLastInput(detail, input)
	summary := detail.Summary
	summary.ActiveRunId = runID
	summary.LastRunStatus = v1.RunStatus_RUN_STATUS_QUEUED
	summary.LastPauseReason = v1.PauseReason_PAUSE_REASON_UNSPECIFIED
	summary.LastPauseDetail = ""
	summary.LastGoalUnverifiedReason = ""
	summary.PlanPendingApproval = false
	summary.UpdatedAtUnixMs = time.Now().UnixMilli()
	// Keep a snapshot of the previous history while persisting the current input
	// for clients reconnecting or following the next run from another device.
	history := detail.Messages
	if retry {
		n := len(history) - 1
		input = history[n]
		history = history[:n:n]
	} else if input != nil && input.Synthetic {
		detail.Messages = append(detail.Messages, input)
	} else if input != nil {
		// A new user task starts with an empty checklist, including FIFO
		// promotion. Continue, compaction and setup retries keep the old one.
		detail.Todos = nil
		detail.Messages = append(detail.Messages, input)
		if summary.Title == "新会话" && !summary.ManualTitle {
			for _, b := range input.Blocks {
				title := []rune(strings.TrimSpace(strings.ReplaceAll(b.GetText(), "\n", " ")))
				if len(title) > 0 {
					summary.Title = string(title[:min(24, len(title))])
					break
				}
			}
		}
	}
	summary.MessageCount = int32(len(detail.Messages))
	return &ReadyTurn{
		RunID: runID,
		Input: input,
		Session: &v1.SessionDetail{
			Summary:           proto.Clone(summary).(*v1.SessionSummary),
			Messages:          history,
			Archive:           detail.Archive,
			GoalReviews:       detail.GoalReviews,
			GoalReviewEntries: detail.GoalReviewEntries,
			Todos:             detail.Todos,
			LatestDiffPatch:   detail.LatestDiffPatch,
		},
	}
}

// EnqueueTurn serializes admission across SQLite connections. Never hold the
// write transaction across model resolution, external requests or scheduling.
func (s *SQLiteStore) EnqueueTurn(ctx context.Context, rec *v1.RunRecord, req *v1.SubmitTurnRequest, encryptedOptions string) (*ReadyTurn, error) {
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return nil, err
	}
	defer tx.Rollback()
	detail, err := readSession(ctx, tx, rec.SessionId)
	if err != nil {
		return nil, err
	}
	rec.ProjectId = detail.Summary.ProjectId
	clientReqID := strings.TrimSpace(req.GetClientRequestId())
	if clientReqID != "" {
		var existing v1.RunRecord
		var st, pr int32
		qerr := tx.QueryRowContext(ctx,
			`SELECT id, session_id, project_id, worker_id, status, error_message, started_at_ms, finished_at_ms, latest_seq, pause_reason, pause_detail, goal_unverified_reason
			 FROM runs WHERE session_id = ? AND client_request_id = ?`,
			rec.SessionId, clientReqID,
		).Scan(&existing.RunId, &existing.SessionId, &existing.ProjectId, &existing.WorkerId, &st, &existing.ErrorMessage,
			&existing.StartedAtUnixMs, &existing.FinishedAtUnixMs, &existing.LatestSeq, &pr, &existing.PauseDetail, &existing.GoalUnverifiedReason)
		if qerr == nil {
			existing.Status = v1.RunStatus(st)
			existing.PauseReason = v1.PauseReason(pr)
			return &ReadyTurn{
				RunID:        existing.RunId,
				Deduplicated: true,
				ExistingRun:  &existing,
			}, nil
		}
		if !errors.Is(qerr, sql.ErrNoRows) {
			return nil, qerr
		}
	}
	var input *v1.ChatMessage
	if req.InlineDispatch == nil && !req.CompactContext && !req.ContinueRun {
		input = req.UserInput
	}
	if err := insertRun(ctx, tx, rec, req.WebhookUrl, clientReqID); err != nil {
		return nil, err
	}
	if detail.Summary.ActiveRunId != "" {
		// Manual compaction, continuation without user input, and caller-supplied snapshots must never wait on a stale base.
		if input == nil {
			return nil, ErrSessionBusy
		}
		raw, err := marshalJSON(input)
		if err != nil {
			return nil, err
		}
		if _, err := tx.ExecContext(ctx, `INSERT INTO waiting_turns(session_id,run_id,input_json,encrypted_options) VALUES(?,?,?,?)`, rec.SessionId, rec.RunId, raw, encryptedOptions); err != nil {
			return nil, err
		}
		return nil, tx.Commit()
	}
	previous := detail.Messages
	if inline := req.InlineDispatch; inline != nil {
		if len(previous) == 0 {
			detail.Messages = inline.HistoryMessages
		}
		if !inline.CompactContext && !inline.ContinueRun {
			input = inline.UserInput
		}
		if inline.ContinueRun && len(detail.Messages) == 0 {
			return nil, ErrEmptySession
		}
	} else if (req.CompactContext || req.ContinueRun) && len(detail.Messages) == 0 {
		return nil, ErrEmptySession
	}
	if !detail.Summary.ChatOnly && req.PolicyOverride != nil {
		syncSessionPlanAndGoalFromRequest(detail.Summary, req.PolicyOverride, req.PolicyOverrideFields)
	}
	ready := activateTurn(detail, rec.RunId, input)
	// An inline retry may supply either the refreshed snapshot or the original
	// base without the failed input. All other stale snapshots still conflict.
	if inline := req.InlineDispatch; inline != nil && len(previous) > 0 &&
		!sameHistory(previous, inline.HistoryMessages) && !sameHistory(ready.Session.Messages, inline.HistoryMessages) {
		return nil, ErrStaleHistory
	}
	if err := saveSession(ctx, tx, detail); err != nil {
		return nil, err
	}
	if err := tx.Commit(); err != nil {
		return nil, err
	}
	return ready, nil
}

// finishTurn transfers ownership to the FIFO head in the same transaction as
// the previous run's final history, including cancellation and worker loss.
func finishTurn(ctx context.Context, tx *sql.Tx, detail *v1.SessionDetail) (*ReadyTurn, error) {
	if _, err := tx.ExecContext(ctx, `DELETE FROM pending_interrupts WHERE run_id = ?`, detail.Summary.ActiveRunId); err != nil {
		return nil, err
	}
	detail.Summary.ActiveRunId = ""
	var id, raw, options string
	err := tx.QueryRowContext(ctx, `DELETE FROM waiting_turns WHERE position =
		(SELECT position FROM waiting_turns WHERE session_id = ? ORDER BY position LIMIT 1)
		RETURNING run_id, input_json, encrypted_options`, detail.Summary.Id).Scan(&id, &raw, &options)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	var input v1.ChatMessage
	if err := pjsonUnmarshal.Unmarshal([]byte(raw), &input); err != nil {
		return nil, err
	}
	ready := activateTurn(detail, id, &input)
	ready.EncryptedOptions = options
	return ready, nil
}

// CancelWaitingTurn removes only an unpromoted request, leaving its predecessor untouched.
func (s *SQLiteStore) CancelWaitingTurn(ctx context.Context, id string) (bool, error) {
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return false, err
	}
	defer tx.Rollback()
	r, err := tx.ExecContext(ctx, `DELETE FROM waiting_turns WHERE run_id=?`, id)
	if err != nil {
		return false, err
	}
	n, err := r.RowsAffected()
	if err != nil || n == 0 {
		return false, err
	}
	if _, err := tx.ExecContext(ctx, `UPDATE runs SET status=?,finished_at_ms=?,error_message='cancelled while queued',pause_reason=?,pause_detail='cancelled while queued' WHERE id=?`, int32(v1.RunStatus_RUN_STATUS_CANCELLED), time.Now().UnixMilli(), int32(v1.PauseReason_PAUSE_REASON_USER_STOPPED), id); err != nil {
		return false, err
	}
	return true, tx.Commit()
}

func hasPolicyOverrideField(fields []string, name string) bool {
	for _, f := range fields {
		if f == name {
			return true
		}
	}
	return false
}

// syncSessionPlanAndGoalFromRequest keeps server-held session plan & goal state in sync
// when a turn explicitly supplies policy_override fields (e.g. legacy clients or API callers),
// while guaranteeing that an already-MET goal is never silently re-activated.
func syncSessionPlanAndGoalFromRequest(sum *v1.SessionSummary, ov *v1.ExecutionPolicy, fields []string) {
	if sum == nil || ov == nil {
		return
	}
	if ov.PlanMode {
		sum.PlanMode = true
	} else if hasPolicyOverrideField(fields, "plan_mode") {
		sum.PlanMode = false
		sum.PlanPendingApproval = false
	}

	trimmedGoal := strings.TrimSpace(ov.GoalCondition)
	if trimmedGoal != "" {
		if trimmedGoal != sum.GoalCondition {
			// A genuinely new goal replaces the previous goal and activates evaluation.
			sum.GoalCondition = trimmedGoal
			sum.GoalPaused = ov.GoalPaused
			if ov.GoalPaused {
				sum.GoalStatus = v1.GoalStatus_GOAL_STATUS_PAUSED
			} else {
				sum.GoalStatus = v1.GoalStatus_GOAL_STATUS_ACTIVE
			}
		} else if sum.GoalStatus != v1.GoalStatus_GOAL_STATUS_MET {
			// Same goal that has NOT been met yet: sync pause toggle if provided.
			if ov.GoalPaused {
				sum.GoalPaused = true
				sum.GoalStatus = v1.GoalStatus_GOAL_STATUS_PAUSED
			} else if hasPolicyOverrideField(fields, "goal_paused") {
				sum.GoalPaused = false
				if sum.GoalStatus == v1.GoalStatus_GOAL_STATUS_PAUSED || sum.GoalStatus == v1.GoalStatus_GOAL_STATUS_UNSPECIFIED {
					sum.GoalStatus = v1.GoalStatus_GOAL_STATUS_ACTIVE
				}
			}
		}
	} else if hasPolicyOverrideField(fields, "goal_condition") {
		sum.GoalCondition = ""
		sum.GoalPaused = false
		sum.GoalStatus = v1.GoalStatus_GOAL_STATUS_UNSPECIFIED
		sum.LastGoalUnverifiedReason = ""
	} else if sum.GoalCondition != "" && sum.GoalStatus != v1.GoalStatus_GOAL_STATUS_MET {
		if ov.GoalPaused {
			sum.GoalPaused = true
			sum.GoalStatus = v1.GoalStatus_GOAL_STATUS_PAUSED
		} else if hasPolicyOverrideField(fields, "goal_paused") {
			sum.GoalPaused = false
			if sum.GoalStatus == v1.GoalStatus_GOAL_STATUS_PAUSED || sum.GoalStatus == v1.GoalStatus_GOAL_STATUS_UNSPECIFIED {
				sum.GoalStatus = v1.GoalStatus_GOAL_STATUS_ACTIVE
			}
		}
	}
}
