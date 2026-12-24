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

// Empty permission mode inherits project defaults.
type ClientSessionPreferences struct {
	ModelProfileID  string `json:"modelProfileId"`
	ReasoningEffort string `json:"reasoningEffort"`
	Priority        bool   `json:"priority"`
	PermissionMode  string `json:"permissionMode"`
	UpdatedAtMS     int64  `json:"updatedAtMs"`
}

func (s *SQLiteStore) ClientSessionPreferences(ctx context.Context, key, session string) (*ClientSessionPreferences, error) {
	var p ClientSessionPreferences
	err := s.db.QueryRowContext(ctx, `SELECT model_profile_id, reasoning_effort, priority, permission_mode, updated_at_ms
        FROM client_session_preferences WHERE user_key=? AND session_id=?`, key, session).
		Scan(&p.ModelProfileID, &p.ReasoningEffort, &p.Priority, &p.PermissionMode, &p.UpdatedAtMS)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	return &p, nil
}

func (s *SQLiteStore) SaveClientSessionPreferences(ctx context.Context, key, session string, p ClientSessionPreferences) error {
	result, err := s.db.ExecContext(ctx, `INSERT INTO client_session_preferences
        (user_key,session_id,model_profile_id,reasoning_effort,priority,permission_mode,updated_at_ms)
        SELECT ?,id,?,?,?,?,? FROM sessions WHERE id=?
        ON CONFLICT(session_id,user_key) DO UPDATE SET model_profile_id=excluded.model_profile_id,
        reasoning_effort=excluded.reasoning_effort, priority=excluded.priority,
        permission_mode=excluded.permission_mode, updated_at_ms=excluded.updated_at_ms
        WHERE excluded.updated_at_ms > client_session_preferences.updated_at_ms`, key, p.ModelProfileID, p.ReasoningEffort, p.Priority, p.PermissionMode, p.UpdatedAtMS, session)
	if err != nil {
		return err
	}
	n, err := result.RowsAffected()
	if err == nil && n == 0 {
		return ErrNotFound
	}
	return err
}
