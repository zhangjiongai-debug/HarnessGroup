package store

import (
	"context"
	"database/sql"
	"os"
	"path/filepath"
	"strings"
	"time"

	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

type StorageStats struct {
	DBBytes                    int64 `json:"db_bytes"`
	WALBytes                   int64 `json:"wal_bytes"`
	TotalDBBytes               int64 `json:"total_db_bytes"`
	FinishedRunEventsCount     int64 `json:"finished_run_events_count"`
	FinishedRunEventsBytes     int64 `json:"finished_run_events_bytes"`
	ActiveRunEventsCount       int64 `json:"active_run_events_count"`
	OrphanCheckpointBlobsCount int64 `json:"orphan_checkpoint_blobs_count"`
	OrphanCheckpointBlobsBytes int64 `json:"orphan_checkpoint_blobs_bytes"`
	CheckpointsCount           int64 `json:"checkpoints_count"`
	CheckpointBlobsCount       int64 `json:"checkpoint_blobs_count"`
	CheckpointBlobsBytes       int64 `json:"checkpoint_blobs_bytes"`
	ExpiredArtifactsCount      int64 `json:"expired_artifacts_count"`
	ExpiredArtifactsBytes      int64 `json:"expired_artifacts_bytes"`
	SessionsCount              int64 `json:"sessions_count"`
	SessionsBytes              int64 `json:"sessions_bytes"`
}

type StorageCleanupOptions struct {
	CleanFinishedRunEvents bool `json:"clean_finished_run_events"`
	CleanOrphanBlobs       bool `json:"clean_orphan_blobs"`
	CleanExpiredArtifacts  bool `json:"clean_expired_artifacts"`
	CleanAllCheckpoints    bool `json:"clean_all_checkpoints"`
	Vacuum                 bool `json:"vacuum"`
	// GraceSeconds preserves run_events for runs finished within the last N seconds.
	// 0 defaults to 30 seconds; negative values disable the grace window.
	GraceSeconds int64 `json:"grace_seconds,omitempty"`
}

type StorageCleanupResult struct {
	DeletedRunEvents       int64        `json:"deleted_run_events"`
	DeletedCheckpoints     int64        `json:"deleted_checkpoints"`
	DeletedCheckpointBlobs int64        `json:"deleted_checkpoint_blobs"`
	DeletedArtifacts       int64        `json:"deleted_artifacts"`
	RemovedArtifactFiles   int64        `json:"removed_artifact_files"`
	Before                 StorageStats `json:"before"`
	After                  StorageStats `json:"after"`
	FreedBytes             int64        `json:"freed_bytes"`
	VacuumError            string       `json:"vacuum_error,omitempty"`
}

func (s *SQLiteStore) dbFileSizes(ctx context.Context) (dbBytes, walBytes int64) {
	if s.dbPath != "" && !strings.HasPrefix(s.dbPath, ":memory:") {
		if info, err := os.Stat(s.dbPath); err == nil {
			dbBytes = info.Size()
		}
		if info, err := os.Stat(s.dbPath + "-wal"); err == nil {
			walBytes = info.Size()
		}
		if dbBytes > 0 || walBytes > 0 {
			return dbBytes, walBytes
		}
	}
	var pageCount, pageSize int64
	if err := s.db.QueryRowContext(ctx, `PRAGMA page_count`).Scan(&pageCount); err == nil {
		if err := s.db.QueryRowContext(ctx, `PRAGMA page_size`).Scan(&pageSize); err == nil {
			dbBytes = pageCount * pageSize
		}
	}
	return dbBytes, walBytes
}

func referencedCheckpointBlobHashes(ctx context.Context, q interface {
	QueryContext(context.Context, string, ...any) (*sql.Rows, error)
}) (map[string]struct{}, int64, error) {
	rows, err := q.QueryContext(ctx, `SELECT proto_json FROM session_checkpoints`)
	if err != nil {
		return nil, 0, err
	}
	defer rows.Close()
	referenced := make(map[string]struct{})
	var cpCount int64
	for rows.Next() {
		var raw string
		if err := rows.Scan(&raw); err != nil {
			return nil, 0, err
		}
		cpCount++
		var cp v1.CheckpointRecord
		if err := pjsonUnmarshal.Unmarshal([]byte(raw), &cp); err != nil {
			continue
		}
		for _, ch := range cp.Changes {
			if ch.Before != nil && ch.Before.Sha256 != "" {
				referenced[ch.Before.Sha256] = struct{}{}
			}
			if ch.After != nil && ch.After.Sha256 != "" {
				referenced[ch.After.Sha256] = struct{}{}
			}
		}
		for _, snap := range cp.WorkspaceSnapshot {
			if snap != nil && snap.Sha256 != "" {
				referenced[snap.Sha256] = struct{}{}
			}
		}
	}
	return referenced, cpCount, rows.Err()
}

func (s *SQLiteStore) StorageStats(ctx context.Context) (*StorageStats, error) {
	nowMs := time.Now().UnixMilli()
	st := &StorageStats{}
	st.DBBytes, st.WALBytes = s.dbFileSizes(ctx)
	st.TotalDBBytes = st.DBBytes + st.WALBytes

	if err := s.db.QueryRowContext(ctx, `
		SELECT COUNT(*), COALESCE(SUM(LENGTH(re.proto_blob)), 0)
		FROM run_events re
		LEFT JOIN runs r ON r.id = re.run_id
		WHERE r.id IS NULL OR r.finished_at_ms > 0
	`).Scan(&st.FinishedRunEventsCount, &st.FinishedRunEventsBytes); err != nil {
		return nil, err
	}

	if err := s.db.QueryRowContext(ctx, `
		SELECT COUNT(*)
		FROM run_events re
		JOIN runs r ON r.id = re.run_id
		WHERE r.finished_at_ms = 0
	`).Scan(&st.ActiveRunEventsCount); err != nil {
		return nil, err
	}

	referenced, cpCount, err := referencedCheckpointBlobHashes(ctx, s.db)
	if err != nil {
		return nil, err
	}
	st.CheckpointsCount = cpCount

	blobRows, err := s.db.QueryContext(ctx, `SELECT sha256, size_bytes FROM checkpoint_blobs`)
	if err != nil {
		return nil, err
	}
	for blobRows.Next() {
		var h string
		var sz int64
		if err := blobRows.Scan(&h, &sz); err != nil {
			blobRows.Close()
			return nil, err
		}
		st.CheckpointBlobsCount++
		st.CheckpointBlobsBytes += sz
		if _, ok := referenced[h]; !ok {
			st.OrphanCheckpointBlobsCount++
			st.OrphanCheckpointBlobsBytes += sz
		}
	}
	if err := blobRows.Err(); err != nil {
		blobRows.Close()
		return nil, err
	}
	blobRows.Close()

	if err := s.db.QueryRowContext(ctx, `
		SELECT COUNT(*), COALESCE(SUM(CAST(COALESCE(json_extract(proto_json, '$.size_bytes'), 0) AS INTEGER)), 0)
		FROM artifacts
		WHERE expires_at_ms > 0 AND expires_at_ms <= ?
	`, nowMs).Scan(&st.ExpiredArtifactsCount, &st.ExpiredArtifactsBytes); err != nil {
		return nil, err
	}

	if err := s.db.QueryRowContext(ctx, `
		SELECT COUNT(*), COALESCE(SUM(LENGTH(detail_json)), 0)
		FROM sessions
	`).Scan(&st.SessionsCount, &st.SessionsBytes); err != nil {
		return nil, err
	}

	return st, nil
}

func (s *SQLiteStore) CleanupStorage(ctx context.Context, opts StorageCleanupOptions) (*StorageCleanupResult, error) {
	before, err := s.StorageStats(ctx)
	if err != nil {
		return nil, err
	}

	res := &StorageCleanupResult{
		Before: *before,
	}
	nowMs := time.Now().UnixMilli()

	if opts.CleanFinishedRunEvents {
		graceMs := int64(30_000)
		if opts.GraceSeconds < 0 {
			graceMs = 0
		} else if opts.GraceSeconds > 0 {
			graceMs = opts.GraceSeconds * 1000
		}
		cutoff := nowMs - graceMs
		r, err := s.db.ExecContext(ctx, `
			DELETE FROM run_events
			WHERE run_id NOT IN (SELECT id FROM runs)
			   OR run_id IN (SELECT id FROM runs WHERE finished_at_ms > 0 AND finished_at_ms <= ?)
		`, cutoff)
		if err != nil {
			return nil, err
		}
		if n, err := r.RowsAffected(); err == nil {
			res.DeletedRunEvents = n
		}
	}

	if opts.CleanAllCheckpoints {
		tx, err := s.db.BeginTx(ctx, nil)
		if err != nil {
			return nil, err
		}
		defer tx.Rollback()
		// Preserve checkpoints for sessions with an active run or queued waiting turns (item 67).
		if r, err := tx.ExecContext(ctx, `
			DELETE FROM session_checkpoints
			WHERE session_id NOT IN (
				SELECT id FROM sessions WHERE COALESCE(json_extract(detail_json, '$.summary.active_run_id'), '') != ''
				UNION
				SELECT session_id FROM waiting_turns
			)
		`); err != nil {
			return nil, err
		} else if n, err := r.RowsAffected(); err == nil {
			res.DeletedCheckpoints = n
		}
		referenced, _, err := referencedCheckpointBlobHashes(ctx, tx)
		if err != nil {
			return nil, err
		}
		blobRows, err := tx.QueryContext(ctx, `SELECT sha256 FROM checkpoint_blobs`)
		if err != nil {
			return nil, err
		}
		var stale []string
		for blobRows.Next() {
			var h string
			if err := blobRows.Scan(&h); err != nil {
				blobRows.Close()
				return nil, err
			}
			if _, ok := referenced[h]; !ok {
				stale = append(stale, h)
			}
		}
		if err := blobRows.Err(); err != nil {
			blobRows.Close()
			return nil, err
		}
		blobRows.Close()
		for _, h := range stale {
			if r, err := tx.ExecContext(ctx, `DELETE FROM checkpoint_blobs WHERE sha256 = ?`, h); err != nil {
				return nil, err
			} else if n, err := r.RowsAffected(); err == nil {
				res.DeletedCheckpointBlobs += n
			}
		}
		if err := tx.Commit(); err != nil {
			return nil, err
		}
	} else if opts.CleanOrphanBlobs {
		tx, err := s.db.BeginTx(ctx, nil)
		if err != nil {
			return nil, err
		}
		defer tx.Rollback()
		referenced, _, err := referencedCheckpointBlobHashes(ctx, tx)
		if err != nil {
			return nil, err
		}
		blobRows, err := tx.QueryContext(ctx, `SELECT sha256 FROM checkpoint_blobs`)
		if err != nil {
			return nil, err
		}
		var stale []string
		for blobRows.Next() {
			var h string
			if err := blobRows.Scan(&h); err != nil {
				blobRows.Close()
				return nil, err
			}
			if _, ok := referenced[h]; !ok {
				stale = append(stale, h)
			}
		}
		if err := blobRows.Err(); err != nil {
			blobRows.Close()
			return nil, err
		}
		blobRows.Close()
		for _, h := range stale {
			if r, err := tx.ExecContext(ctx, `DELETE FROM checkpoint_blobs WHERE sha256 = ?`, h); err != nil {
				return nil, err
			} else if n, err := r.RowsAffected(); err == nil {
				res.DeletedCheckpointBlobs += n
			}
		}
		if err := tx.Commit(); err != nil {
			return nil, err
		}
	}

	if opts.CleanExpiredArtifacts {
		paths, err := s.DeleteExpiredArtifacts(ctx, nowMs)
		if err != nil {
			return nil, err
		}
		res.DeletedArtifacts = int64(len(paths))
		for _, p := range paths {
			if p != "" {
				if err := os.Remove(p); err == nil {
					res.RemovedArtifactFiles++
				}
			}
		}
	}

	if opts.CleanExpiredArtifacts || opts.CleanOrphanBlobs || opts.CleanAllCheckpoints {
		res.RemovedArtifactFiles += s.sweepStaleArtifactTempFiles(time.Now().Add(-time.Hour))
	}

	if opts.Vacuum {
		_, _ = s.db.ExecContext(ctx, `PRAGMA wal_checkpoint(TRUNCATE)`)
		if _, err := s.db.ExecContext(ctx, `VACUUM`); err != nil {
			res.VacuumError = err.Error()
		}
		_, _ = s.db.ExecContext(ctx, `PRAGMA wal_checkpoint(TRUNCATE)`)
	}

	after, err := s.StorageStats(ctx)
	if err != nil {
		return nil, err
	}
	res.After = *after
	if before.TotalDBBytes > after.TotalDBBytes {
		res.FreedBytes = before.TotalDBBytes - after.TotalDBBytes
	}
	return res, nil
}

// sweepStaleArtifactTempFiles removes orphaned blob-* temp files left behind by
// interrupted uploads in the sibling artifacts directory (item 67).
func (s *SQLiteStore) sweepStaleArtifactTempFiles(cutoff time.Time) int64 {
	if s.dbPath == "" || strings.HasPrefix(s.dbPath, ":memory:") {
		return 0
	}
	artDir := filepath.Join(filepath.Dir(s.dbPath), "artifacts")
	entries, err := os.ReadDir(artDir)
	if err != nil {
		return 0
	}
	var removed int64
	for _, entry := range entries {
		if entry.IsDir() || !strings.HasPrefix(entry.Name(), "blob-") {
			continue
		}
		info, err := entry.Info()
		if err != nil {
			continue
		}
		if info.ModTime().Before(cutoff) {
			if os.Remove(filepath.Join(artDir, entry.Name())) == nil {
				removed++
			}
		}
	}
	return removed
}
