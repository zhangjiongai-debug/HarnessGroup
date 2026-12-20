package store

import (
	"context"
	"database/sql"
	"errors"
	"time"

	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

const (
	DefaultArtifactLimit = 512 << 20
	HardArtifactLimit    = 2 << 30
	ArtifactTTL          = 7 * 24 * time.Hour
)

var ErrRetentionConflict = errors.New("产物到期时间已变化，请刷新后重试")

func EffectiveArtifactLimit(n int64) int64 {
	if n <= 0 {
		return DefaultArtifactLimit
	}
	return min(n, HardArtifactLimit)
}

func (s *SQLiteStore) SetArtifactLimit(ctx context.Context, runID string, limit int64) error {
	_, err := s.db.ExecContext(ctx, "INSERT INTO artifact_limits(run_id,max_bytes) VALUES(?,?)", runID, EffectiveArtifactLimit(limit))
	return err
}

func artifactLimit(ctx context.Context, q interface {
	QueryRowContext(context.Context, string, ...any) *sql.Row
}, runID string) (int64, error) {
	var n int64
	err := q.QueryRowContext(ctx, "SELECT max_bytes FROM artifact_limits WHERE run_id=?", runID).Scan(&n)
	if errors.Is(err, sql.ErrNoRows) {
		return DefaultArtifactLimit, nil
	}
	return n, err
}

func (s *SQLiteStore) ArtifactLimit(ctx context.Context, runID string) (int64, error) {
	return artifactLimit(ctx, s.db, runID)
}

// Compare against the displayed expiry so retries cannot extend twice.
// Only published, unexpired receipts can be changed.
func (s *SQLiteStore) ExtendArtifact(ctx context.Context, id, runID string, expected int64) (*v1.ArtifactMeta, error) {
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return nil, err
	}
	defer tx.Rollback()
	var raw string
	err = tx.QueryRowContext(ctx, `SELECT a.proto_json FROM artifacts a JOIN committed_artifacts c ON c.artifact_id=a.id
        WHERE a.id=? AND c.run_id=? AND a.expires_at_ms>?`, id, runID, time.Now().UnixMilli()).Scan(&raw)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, ErrNotFound
	}
	if err != nil {
		return nil, err
	}
	var m v1.ArtifactMeta
	if err := pjsonUnmarshal.Unmarshal([]byte(raw), &m); err != nil {
		return nil, err
	}
	if m.ExpiresAtUnixMs == expected+ArtifactTTL.Milliseconds() {
		return &m, nil
	}
	if m.ExpiresAtUnixMs != expected {
		return nil, ErrRetentionConflict
	}
	m.ExpiresAtUnixMs += ArtifactTTL.Milliseconds()
	raw, err = marshalJSON(&m)
	if err != nil {
		return nil, err
	}
	if _, err = tx.ExecContext(ctx, "UPDATE artifacts SET proto_json=?, expires_at_ms=? WHERE id=?", raw, m.ExpiresAtUnixMs, id); err != nil {
		return nil, err
	}
	return &m, tx.Commit()
}

// Return only paths actually removed. A concurrent extension must never lose
// its blob between a SELECT and DELETE.
func (s *SQLiteStore) DeleteExpiredArtifacts(ctx context.Context, nowMs int64) ([]string, error) {
	rows, err := s.db.QueryContext(ctx, "DELETE FROM artifacts WHERE expires_at_ms>0 AND expires_at_ms<=? RETURNING storage_path", nowMs)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var paths []string
	for rows.Next() {
		var path string
		if err := rows.Scan(&path); err != nil {
			return nil, err
		}
		paths = append(paths, path)
	}
	return paths, rows.Err()
}
