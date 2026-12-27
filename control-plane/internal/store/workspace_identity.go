package store

import (
	"context"
	"crypto/sha256"
	"database/sql"
	"errors"
	"fmt"
	"strings"

	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

var ErrWorkspaceChanged = errors.New("工作区已变更或检查点归属不明，仅可查看历史")

type WorkspaceIdentity struct {
	ProjectID    string
	RepositoryID string
	Generation   int64
}

func RepositoryID(repo string) string {
	// Use the same normalized bytes as the Worker Git snapshot header. Never expose URL credentials.
	return fmt.Sprintf("%x", sha256.Sum256([]byte(strings.TrimSpace(repo))))
}

func (id WorkspaceIdentity) Matches(cp *v1.CheckpointRecord) bool {
	return id.Generation > 0 && cp.WorkspaceGeneration == id.Generation && cp.WorkspaceProjectId == id.ProjectID && cp.RepositoryId == id.RepositoryID
}

func (id WorkspaceIdentity) Bind(cp *v1.CheckpointRecord) {
	cp.WorkspaceGeneration = id.Generation
	cp.WorkspaceProjectId = id.ProjectID
	cp.RepositoryId = id.RepositoryID
}

func (s *SQLiteStore) WorkspaceIdentity(ctx context.Context, sid string) (WorkspaceIdentity, error) {
	return workspaceIdentity(ctx, s.db, sid)
}

func workspaceIdentity(ctx context.Context, q interface {
	QueryRowContext(context.Context, string, ...any) *sql.Row
}, sid string) (WorkspaceIdentity, error) {
	var id WorkspaceIdentity
	var raw string
	err := q.QueryRowContext(ctx, `SELECT s.project_id, COALESCE(p.proto_json,''), COALESCE(g.generation,1)
 FROM sessions s LEFT JOIN projects p ON p.id=s.project_id LEFT JOIN workspace_generations g ON g.session_id=s.id WHERE s.id=?`, sid).Scan(&id.ProjectID, &raw, &id.Generation)
	if err != nil {
		return id, err
	}
	var project v1.Project
	if raw != "" {
		if err := pjsonUnmarshal.Unmarshal([]byte(raw), &project); err != nil {
			return id, err
		}
	}
	id.RepositoryID = RepositoryID(project.DefaultRepoUrl)
	return id, nil
}

func checkWorkspaceTx(ctx context.Context, tx *sql.Tx, sid string, expected WorkspaceIdentity) error {
	id, err := workspaceIdentity(ctx, tx, sid)
	if err != nil {
		return err
	}
	if id != expected {
		return ErrWorkspaceChanged
	}
	return nil
}

func bumpWorkspace(ctx context.Context, tx *sql.Tx, sid string) error {
	_, err := tx.ExecContext(ctx, `INSERT INTO workspace_generations(session_id,generation) VALUES(?,2)
 ON CONFLICT(session_id) DO UPDATE SET generation=generation+1`, sid)
	return err
}

// A running or queued turn still owns the old checkout. Do not relabel its results.
func resetProjectWorkspaces(ctx context.Context, tx *sql.Tx, pid string) error {
	rows, err := tx.QueryContext(ctx, `SELECT id FROM sessions WHERE project_id=?`, pid)
	if err != nil {
		return err
	}
	var ids []string
	for rows.Next() {
		var sid string
		if err := rows.Scan(&sid); err != nil {
			rows.Close()
			return err
		}
		ids = append(ids, sid)
	}
	rows.Close()
	if err := rows.Err(); err != nil {
		return err
	}
	for _, sid := range ids {
		if err := ensureSessionIdleTx(ctx, tx, sid); err != nil {
			return err
		}
		if err := bumpWorkspace(ctx, tx, sid); err != nil {
			return err
		}
		detail, err := readSession(ctx, tx, sid)
		if err != nil {
			return err
		}
		detail.LatestDiffPatch = ""
		detail.FileChanges = nil
		detail.LastPushError = ""
		detail.Summary.WarmWorkerId = ""
		raw, err := marshalJSON(detail)
		if err != nil {
			return err
		}
		sumRaw, err := marshalSessionSummaryJSON(detail)
		if err != nil {
			return err
		}
		if _, err := tx.ExecContext(ctx, `UPDATE sessions SET detail_json=?,summary_json=?,warm_worker_id='',warm_expires_at_ms=0 WHERE id=?`, raw, sumRaw, sid); err != nil {
			return err
		}
		if _, err := tx.ExecContext(ctx, `DELETE FROM session_git_captures WHERE session_id=?`, sid); err != nil {
			return err
		}
	}
	return nil
}

// Keep the actual dispatched repository, including inline and per-turn overrides.
func (s *SQLiteStore) BindRunWorkspace(ctx context.Context, runID, sid, repo string) error {
	res, err := s.db.ExecContext(ctx, `INSERT INTO run_workspaces(run_id,project_id,repository_id,generation)
 SELECT r.id,s.project_id,?,COALESCE(g.generation,1) FROM runs r JOIN sessions s ON s.id=r.session_id
 LEFT JOIN workspace_generations g ON g.session_id=s.id WHERE r.id=? AND s.id=? AND r.project_id=s.project_id`, RepositoryID(repo), runID, sid)
	if err != nil {
		return err
	}
	n, err := res.RowsAffected()
	if err == nil && n != 1 {
		return ErrWorkspaceChanged
	}
	return err
}
