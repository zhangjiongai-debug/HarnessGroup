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
type ReadyTurn struct {
	RunID            string
	Session          *v1.SessionDetail
	Input            *v1.ChatMessage
	EncryptedOptions string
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

func activateTurn(detail *v1.SessionDetail, runID string, input *v1.ChatMessage) *ReadyTurn {
	summary := detail.Summary
	summary.ActiveRunId = runID
	summary.LastRunStatus = v1.RunStatus_RUN_STATUS_QUEUED
	summary.UpdatedAtUnixMs = time.Now().UnixMilli()
	// Keep a snapshot of the previous history while persisting the current input
	// for clients reconnecting or following the next run from another device.
	history := detail.Messages
	if input != nil {
		detail.Messages = append(detail.Messages, input)
		if summary.Title == "新会话" {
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
			Summary:         summary,
			Messages:        history,
			Todos:           detail.Todos,
			LatestDiffPatch: detail.LatestDiffPatch,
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
	var input *v1.ChatMessage
	if req.InlineDispatch == nil && !req.CompactContext {
		input = req.UserInput
	}
	if err := insertRun(ctx, tx, rec, req.WebhookUrl); err != nil {
		return nil, err
	}
	if detail.Summary.ActiveRunId != "" {
		// Manual compaction and caller-supplied snapshots must never wait on a stale base.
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
	if inline := req.InlineDispatch; inline != nil {
		// Inline callers own their base snapshot. Never let an outdated base
		// replace a completed turn, even if the session is now idle.
		if len(detail.Messages) > 0 && !proto.Equal(&v1.SessionDetail{Messages: detail.Messages}, &v1.SessionDetail{Messages: inline.HistoryMessages}) {
			return nil, ErrStaleHistory
		}
	} else if req.CompactContext && len(detail.Messages) == 0 {
		return nil, ErrEmptySession
	}
	ready := activateTurn(detail, rec.RunId, input)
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
	if _, err := tx.ExecContext(ctx, `UPDATE runs SET status=?,finished_at_ms=?,error_message='cancelled while queued' WHERE id=?`, int32(v1.RunStatus_RUN_STATUS_CANCELLED), time.Now().UnixMilli(), id); err != nil {
		return false, err
	}
	return true, tx.Commit()
}
