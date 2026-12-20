package store

import (
	"context"
	"database/sql"
	"errors"
	"fmt"
	"time"

	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"google.golang.org/protobuf/proto"
)

var ErrCommitted = errors.New("run version already committed")
var ErrResolutionConflict = errors.New("该审批已有其他决定，正在等待工作端确认")

// Only newly inserted events are broadcast. Status and approval changes must
// become durable in the same transaction as the sequence being acknowledged.
func (s *SQLiteStore) AppendWorkerEvents(ctx context.Context, workerID string, events []*v1.RunEvent) ([]*v1.RunEvent, error) {
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return nil, err
	}
	defer tx.Rollback()
	fresh, err := appendEvents(ctx, tx, workerID, events)
	if err != nil {
		return nil, err
	}
	return fresh, tx.Commit()
}

func appendEvents(ctx context.Context, tx *sql.Tx, workerID string, events []*v1.RunEvent) ([]*v1.RunEvent, error) {
	type cursor struct {
		session  string
		seq      uint64
		finished int64
	}
	runs := map[string]*cursor{}
	var fresh []*v1.RunEvent
	for _, ev := range events {
		if ev == nil || ev.RunId == "" {
			continue
		}
		run := runs[ev.RunId]
		if run == nil {
			run = &cursor{}
			var owner string
			err := tx.QueryRowContext(ctx, "SELECT session_id,worker_id,latest_seq,finished_at_ms FROM runs WHERE id=?", ev.RunId).Scan(&run.session, &owner, &run.seq, &run.finished)
			if errors.Is(err, sql.ErrNoRows) {
				return nil, ErrNotFound
			}
			if err != nil {
				return nil, err
			}
			if workerID != "" && owner != "" && owner != workerID {
				return nil, ErrStaleRun
			}
			runs[ev.RunId] = run
		}
		if workerID != "" {
			if ev.SessionId != run.session {
				return nil, ErrStaleRun
			}
			if ev.Seq <= run.seq {
				continue
			}
			if run.finished != 0 {
				return nil, ErrStaleRun
			}
			if ev.Seq != run.seq+1 {
				return nil, fmt.Errorf("event gap for %s at %d, received %d", ev.RunId, run.seq, ev.Seq)
			}
		}
		blob, err := proto.Marshal(ev)
		if err != nil {
			return nil, err
		}
		ts := ev.TimestampUnixMs
		if ts == 0 {
			ts = time.Now().UnixMilli()
		}
		result, err := tx.ExecContext(ctx, "INSERT OR IGNORE INTO run_events(run_id,seq,proto_blob,created_at_ms) VALUES(?,?,?,?)", ev.RunId, ev.Seq, blob, ts)
		if err != nil {
			return nil, err
		}
		n, err := result.RowsAffected()
		if err != nil {
			return nil, err
		}
		if n == 0 {
			continue
		}
		run.seq = max(run.seq, ev.Seq)
		fresh = append(fresh, ev)
		status := v1.RunStatus_RUN_STATUS_UNSPECIFIED
		if workerID != "" {
			status = ev.GetStatusChanged().GetStatus()
		}
		if req := ev.GetInterruptRaised(); req != nil {
			if req.RunId != ev.RunId || req.SessionId != run.session || req.InterruptId == "" {
				return nil, ErrStaleRun
			}
			raw, err := marshalJSON(req)
			if err != nil {
				return nil, err
			}
			if _, err = tx.ExecContext(ctx, "INSERT INTO pending_interrupts(interrupt_id,run_id,session_id,proto_json) VALUES(?,?,?,?)", req.InterruptId, ev.RunId, run.session, raw); err != nil {
				return nil, err
			}
			status = v1.RunStatus_RUN_STATUS_WAITING_APPROVAL
		}
		if res := ev.GetInterruptResolved(); res != nil {
			if _, err := tx.ExecContext(ctx, "DELETE FROM pending_interrupts WHERE run_id=? AND interrupt_id=?", ev.RunId, res.InterruptId); err != nil {
				return nil, err
			}
		}
		if status != 0 || ev.GetMcpDiscovery() != nil {
			detail, err := readSession(ctx, tx, run.session)
			if err != nil {
				return nil, err
			}
			if detail.Summary.ActiveRunId != ev.RunId {
				return nil, ErrStaleRun
			}
			if status != 0 {
				if _, err := tx.ExecContext(ctx, "UPDATE runs SET status=?,worker_id=? WHERE id=?", status, workerID, ev.RunId); err != nil {
					return nil, err
				}
				detail.Summary.LastRunStatus = status
				detail.Summary.UpdatedAtUnixMs = time.Now().UnixMilli()
			}
			if d := ev.GetMcpDiscovery(); d != nil {
				detail.McpDiscovery = d
			}
			if err := saveSession(ctx, tx, detail); err != nil {
				return nil, err
			}
		}
	}
	for id, run := range runs {
		if _, err := tx.ExecContext(ctx, "UPDATE runs SET latest_seq=? WHERE id=?", run.seq, id); err != nil {
			return nil, err
		}
	}
	return fresh, nil
}

// The first decision is immutable. Keep both request and decision until the
// worker emits interrupt_resolved (or the run ends), including across reconnects.
func (s *SQLiteStore) QueueResolution(ctx context.Context, res *v1.InterruptResolution) error {
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return err
	}
	defer tx.Rollback()
	var run string
	var previous []byte
	err = tx.QueryRowContext(ctx, `SELECT p.run_id,o.resolution FROM pending_interrupts p
        LEFT JOIN interrupt_outbox o USING(interrupt_id) WHERE p.interrupt_id=?`, res.InterruptId).Scan(&run, &previous)
	if errors.Is(err, sql.ErrNoRows) {
		return ErrNotFound
	}
	if err != nil {
		return err
	}
	if res.RunId != "" && run != res.RunId {
		return ErrNotFound
	}
	res.RunId = run
	if previous != nil {
		var old v1.InterruptResolution
		if err := proto.Unmarshal(previous, &old); err != nil {
			return err
		}
		if !proto.Equal(&old, res) {
			return ErrResolutionConflict
		}
		return nil
	}
	data, err := proto.Marshal(res)
	if err != nil {
		return err
	}
	if _, err = tx.ExecContext(ctx, "INSERT INTO interrupt_outbox VALUES(?,?)", res.InterruptId, data); err != nil {
		return err
	}
	return tx.Commit()
}

func (s *SQLiteStore) PendingResolutions(ctx context.Context, workerID string) ([]*v1.InterruptResolution, error) {
	rows, err := s.db.QueryContext(ctx, `SELECT o.resolution FROM interrupt_outbox o
        JOIN pending_interrupts p USING(interrupt_id) JOIN runs r ON p.run_id=r.id
        WHERE r.worker_id=? AND r.finished_at_ms=0`, workerID)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var pending []*v1.InterruptResolution
	for rows.Next() {
		var raw []byte
		if err := rows.Scan(&raw); err != nil {
			return nil, err
		}
		var res v1.InterruptResolution
		if err := proto.Unmarshal(raw, &res); err != nil {
			return nil, err
		}
		pending = append(pending, &res)
	}
	return pending, rows.Err()
}
