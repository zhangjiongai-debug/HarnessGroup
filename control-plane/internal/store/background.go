package store

import (
	"context"
	"database/sql"
	"errors"
	"strings"
	"time"

	"github.com/google/uuid"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"google.golang.org/protobuf/proto"
)

func (s *SQLiteStore) ListBackgroundTasks(ctx context.Context, sid string) ([]*v1.BackgroundTask, error) {
	rows, err := s.db.QueryContext(ctx, `SELECT t.data,r.finished_at_ms FROM background_tasks t JOIN runs r ON r.id=t.run_id WHERE t.session_id=? AND r.session_id=? ORDER BY t.rowid DESC`, sid, sid)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var tasks []*v1.BackgroundTask
	for rows.Next() {
		var blob []byte
		var finished int64
		if err = rows.Scan(&blob, &finished); err != nil {
			return nil, err
		}
		var ev v1.RunEvent
		if err = proto.Unmarshal(blob, &ev); err != nil {
			return nil, err
		}
		task := ev.GetTaskUpdated()
		if task.Status == "running" && finished != 0 {
			task.Status = "interrupted"
			task.FinishedAtMs = finished
			task.Output = "Worker stopped before returning a result"
		}
		tasks = append(tasks, task)
	}
	return tasks, rows.Err()
}

func (s *SQLiteStore) SaveWakeOptions(ctx context.Context, rid, options string) error {
	_, err := s.db.ExecContext(ctx, "INSERT OR REPLACE INTO wake_options VALUES(?,?)", rid, options)
	return err
}

// The commit receipt, result delivery and FIFO promotion share one transaction.
func queueResults(ctx context.Context, tx *sql.Tx, d *v1.SessionDetail, c *v1.TaskCommitBundle, status v1.RunStatus) error {
	var options string
	err := tx.QueryRowContext(ctx, "DELETE FROM wake_options WHERE run_id=? RETURNING options", c.RunId).Scan(&options)
	if err != nil && !errors.Is(err, sql.ErrNoRows) {
		return err
	}
	if len(c.PendingResults) == 0 || d.Summary.ChatOnly {
		return nil
	}
	now := time.Now().UnixMilli()
	msg := &v1.ChatMessage{Id: uuid.NewString(), Synthetic: true, Role: "user", CreatedAtUnixMs: now, Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: strings.Join(c.PendingResults, "\n")}}}}
	if options == "" || status != v1.RunStatus_RUN_STATUS_COMPLETED {
		d.Messages = append(d.Messages, msg)
		d.Summary.MessageCount = int32(len(d.Messages))
		return nil
	}
	r := &v1.RunRecord{RunId: uuid.NewString(), SessionId: d.Summary.Id, ProjectId: d.Summary.ProjectId, StartedAtUnixMs: now, Status: v1.RunStatus_RUN_STATUS_QUEUED}
	goalVersion, err := readSessionGoalVersionTx(ctx, tx, d.Summary.Id)
	if err != nil {
		return err
	}
	if err := insertRun(ctx, tx, r, "", "", goalVersion, options); err != nil {
		return err
	}
	raw, err := marshalJSON(msg)
	if err != nil {
		return err
	}
	_, err = tx.ExecContext(ctx, "INSERT INTO waiting_turns(session_id,run_id,input_json,encrypted_options) VALUES(?,?,?,?)", r.SessionId, r.RunId, raw, options)
	return err
}
