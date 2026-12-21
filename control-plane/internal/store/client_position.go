package store

import (
	"context"
	"database/sql"
	"errors"
)

// A position is local to this control plane. Resolve the live project so
// moving a conversation between projects does not invalidate its bookmark.
type ClientPosition struct {
	SessionID  string `json:"sessionId"`
	ProjectID  string `json:"projectId"`
	OpenedAtMS int64  `json:"openedAtMs"`
}

func (s *SQLiteStore) ClientPosition(ctx context.Context, key string) (*ClientPosition, error) {
	var p ClientPosition
	err := s.db.QueryRowContext(ctx, `SELECT s.id, s.project_id, p.opened_at_ms
        FROM client_positions p JOIN sessions s ON s.id=p.session_id WHERE p.user_key=?`, key).
		Scan(&p.SessionID, &p.ProjectID, &p.OpenedAtMS)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	return &p, nil
}

func (s *SQLiteStore) SaveClientPosition(ctx context.Context, key string, p ClientPosition) error {
	// A slower request from an earlier selection must not roll back the bookmark.
	result, err := s.db.ExecContext(ctx, `INSERT INTO client_positions(user_key, session_id, opened_at_ms)
        SELECT ?, id, ? FROM sessions WHERE id=? AND project_id=?
        ON CONFLICT(user_key) DO UPDATE SET session_id=excluded.session_id, opened_at_ms=excluded.opened_at_ms
        WHERE excluded.opened_at_ms >= client_positions.opened_at_ms`, key, p.OpenedAtMS, p.SessionID, p.ProjectID)
	if err != nil {
		return err
	}
	n, err := result.RowsAffected()
	if err == nil && n == 0 {
		return ErrNotFound
	}
	return err
}
