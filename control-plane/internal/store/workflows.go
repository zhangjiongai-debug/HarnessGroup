package store

import (
	"context"
	"strings"
)

// Steps are separate rows so a finished parallel call survives an interrupted batch.
func (s *SQLiteStore) PutWorkflow(ctx context.Context, project, kind, id string, data []byte) error {
	if data == nil {
		_, err := s.db.ExecContext(ctx, "DELETE FROM workflows WHERE project=? AND kind=? AND id=?", project, kind, id)
		return err
	}
	if project != "default" && (kind == "run" || strings.HasPrefix(kind, "step:")) {
		var exists bool
		if err := s.db.QueryRowContext(ctx, "SELECT EXISTS(SELECT 1 FROM projects WHERE id = ?)", project).Scan(&exists); err != nil {
			return err
		}
		if !exists {
			return ErrNotFound
		}
	}
	_, err := s.db.ExecContext(ctx, `INSERT INTO workflows(project,kind,id,data) VALUES(?,?,?,?)
 ON CONFLICT(project,kind,id) DO UPDATE SET data=excluded.data`, project, kind, id, string(data))
	return err
}

func (s *SQLiteStore) WorkflowRecords(ctx context.Context, project, kind, id string) ([][]byte, error) {
	query := "SELECT data FROM workflows WHERE project=? AND kind=?"
	args := []any{project, kind}
	if id != "" {
		query += " AND id=?"
		args = append(args, id)
	} else if kind == "run" {
		query = `SELECT json_remove(data,'$.args','$.result') FROM workflows WHERE project=? AND kind=? ORDER BY rowid DESC LIMIT 100`
	} else {
		query += " ORDER BY id"
	}
	rows, err := s.db.QueryContext(ctx, query, args...)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out [][]byte
	for rows.Next() {
		var b []byte
		if err := rows.Scan(&b); err != nil {
			return nil, err
		}
		out = append(out, b)
	}
	return out, rows.Err()
}
