package store

import (
	"bytes"
	"context"
	"crypto/sha256"
	"database/sql"
	"encoding/hex"
	"errors"
	"fmt"
	"sort"
	"strings"
	"time"
	"unicode/utf8"

	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

const (
	MaxCheckpointsPerSession = 80
	MaxTrackedFileBytes      = 2 * 1024 * 1024
	MaxWorkspaceScanFiles    = 2500
	maxDiffDPCells           = 1_600_000
	maxDiffRenderedLines     = 600
)

var ErrIncompleteCheckpointBlobs = errors.New("检查点快照内容不完整（部分文件超出传输上限被截断），未保存不完整的检查点")

var ExcludedCheckpointDirectories = []string{
	".git", ".build", "node_modules", "target", ".checkpoints", ".transcripts",
	".task_outputs", ".memory", ".tasks", ".runtime", ".mailboxes",
	".worktrees", "dist", "DerivedData", ".swiftpm", "__pycache__", ".venv", "venv",
}

type CheckpointRestoreMode int

const (
	RestoreModeCheckpoint CheckpointRestoreMode = iota
	RestoreModeSingleFiles
	RestoreModeAllSessionFiles
)

type CheckpointRestoreMutation struct {
	Expected           WorkspaceIdentity
	SessionID          string
	Mode               CheckpointRestoreMode
	TargetCheckpointID string
	TargetPaths        []string
	RewindMessages     bool
	AnchorMessageCount *int32
	HasGitUpdate       bool
	NewDiffPatch       string
	BackupCheckpoint   *v1.CheckpointRecord
	BackupBlobs        []*v1.CheckpointBlob
	RestoredFiles      []string
	DeletedFiles       []string
}

type CheckpointRestoreMutationResult struct {
	MessagesRewound bool
	MessageCount    int32
}

func checkpointBlobsCompleteTx(ctx context.Context, tx *sql.Tx, cp *v1.CheckpointRecord) (bool, error) {
	if cp == nil {
		return true, nil
	}
	needed := make(map[string]struct{})
	addSnap := func(s *v1.FileSnapshot) {
		if s != nil && s.State == v1.SnapshotState_SNAPSHOT_STATE_CAPTURED && s.Sha256 != "" {
			needed[s.Sha256] = struct{}{}
		}
	}
	for _, s := range cp.WorkspaceSnapshot {
		addSnap(s)
	}
	for _, ch := range cp.Changes {
		if ch != nil {
			addSnap(ch.Before)
			addSnap(ch.After)
		}
	}
	if len(needed) == 0 {
		return true, nil
	}
	hashes := make([]string, 0, len(needed))
	for h := range needed {
		hashes = append(hashes, h)
	}
	const batchSize = 400
	found := 0
	for start := 0; start < len(hashes); start += batchSize {
		end := start + batchSize
		if end > len(hashes) {
			end = len(hashes)
		}
		chunk := hashes[start:end]
		placeholders := make([]string, len(chunk))
		args := make([]any, len(chunk))
		for i, h := range chunk {
			placeholders[i] = "?"
			args[i] = h
		}
		var cnt int
		q := `SELECT COUNT(*) FROM checkpoint_blobs WHERE sha256 IN (` + strings.Join(placeholders, ",") + `)`
		if err := tx.QueryRowContext(ctx, q, args...).Scan(&cnt); err != nil {
			return false, err
		}
		found += cnt
	}
	return found == len(hashes), nil
}

const inlineDedupPrefix = "inline-dedup:"

func restoreDeduplicatedCommitImages(commit *v1.TaskCommitBundle) {
	if commit == nil {
		return
	}
	byHash := make(map[string][]byte)
	collect := func(msgs []*v1.ChatMessage) {
		for _, m := range msgs {
			if m == nil {
				continue
			}
			for _, b := range m.Blocks {
				if img := b.GetImage(); img != nil && len(img.InlineBytes) > 0 {
					sum := sha256.Sum256(img.InlineBytes)
					byHash[hex.EncodeToString(sum[:])] = img.InlineBytes
				}
			}
			for _, img := range m.CompactedImages {
				if img != nil && len(img.InlineBytes) > 0 {
					sum := sha256.Sum256(img.InlineBytes)
					byHash[hex.EncodeToString(sum[:])] = img.InlineBytes
				}
			}
		}
	}
	collect(commit.FinalMessages)
	collect(commit.ArchiveDelta)
	if len(byHash) == 0 {
		return
	}
	restore := func(msgs []*v1.ChatMessage) {
		for _, m := range msgs {
			if m == nil {
				continue
			}
			for _, b := range m.Blocks {
				if img := b.GetImage(); img != nil && len(img.InlineBytes) == 0 && strings.HasPrefix(img.ArtifactId, inlineDedupPrefix) {
					h := strings.TrimPrefix(img.ArtifactId, inlineDedupPrefix)
					if raw, ok := byHash[h]; ok {
						img.InlineBytes = raw
						img.ArtifactId = ""
					}
				}
			}
			for _, img := range m.CompactedImages {
				if img != nil && len(img.InlineBytes) == 0 && strings.HasPrefix(img.ArtifactId, inlineDedupPrefix) {
					h := strings.TrimPrefix(img.ArtifactId, inlineDedupPrefix)
					if raw, ok := byHash[h]; ok {
						img.InlineBytes = raw
						img.ArtifactId = ""
					}
				}
			}
		}
	}
	restore(commit.FinalMessages)
	restore(commit.ArchiveDelta)
}

func saveCheckpointsTx(ctx context.Context, tx *sql.Tx, sessionID, runID string, checkpoints []*v1.CheckpointRecord, blobs []*v1.CheckpointBlob, now int64) error {
	for _, blob := range blobs {
		if blob == nil || len(blob.Content) > MaxTrackedFileBytes {
			continue
		}
		h := blob.Sha256
		if h == "" {
			sum := sha256.Sum256(blob.Content)
			h = hex.EncodeToString(sum[:])
		}
		if _, err := tx.ExecContext(ctx,
			`INSERT OR IGNORE INTO checkpoint_blobs(sha256, content, size_bytes, created_at_ms) VALUES(?, ?, ?, ?)`,
			h, blob.Content, int64(len(blob.Content)), now,
		); err != nil {
			return err
		}
	}
	if len(checkpoints) == 0 {
		return nil
	}
	identity, err := workspaceIdentity(ctx, tx, sessionID)
	if err != nil {
		return err
	}
	if runID != "" {
		var dispatched WorkspaceIdentity
		err := tx.QueryRowContext(ctx, "SELECT project_id,repository_id,generation FROM run_workspaces WHERE run_id=?", runID).Scan(&dispatched.ProjectID, &dispatched.RepositoryID, &dispatched.Generation)
		if errors.Is(err, sql.ErrNoRows) {
			// An already running legacy Worker has no durable workspace proof.
			identity = WorkspaceIdentity{}
		} else if err != nil {
			return err
		} else if dispatched.ProjectID != identity.ProjectID || dispatched.Generation != identity.Generation {
			return ErrWorkspaceChanged
		} else {
			identity = dispatched
		}
	}
	var nextSeq int64
	if err := tx.QueryRowContext(ctx, `SELECT COALESCE(MAX(seq), 0) FROM session_checkpoints WHERE session_id = ?`, sessionID).Scan(&nextSeq); err != nil {
		return err
	}
	for _, cp := range checkpoints {
		if cp == nil || cp.Id == "" {
			continue
		}
		if runID != "" || len(blobs) > 0 {
			ok, err := checkpointBlobsCompleteTx(ctx, tx, cp)
			if err != nil {
				return err
			}
			if !ok {
				if runID == "" || cp.Kind == v1.CheckpointKind_CHECKPOINT_KIND_MANUAL || cp.Kind == v1.CheckpointKind_CHECKPOINT_KIND_AUTO_BACKUP {
					return ErrIncompleteCheckpointBlobs
				}
				continue
			}
		}
		identity.Bind(cp)
		cp.SessionId = sessionID
		if cp.RunId == "" {
			cp.RunId = runID
		}
		if cp.CreatedAtUnixMs == 0 {
			cp.CreatedAtUnixMs = now
		}
		nextSeq++
		raw, err := marshalJSON(cp)
		if err != nil {
			return err
		}
		if _, err := tx.ExecContext(ctx,
			`INSERT OR REPLACE INTO session_checkpoints(id, session_id, run_id, seq, kind, created_at_ms, proto_json)
			 VALUES(?, ?, ?, ?, ?, ?, ?)`,
			cp.Id, sessionID, cp.RunId, nextSeq, int32(cp.Kind), cp.CreatedAtUnixMs, raw,
		); err != nil {
			return err
		}
		if err := syncCheckpointBlobRefsTx(ctx, tx, cp); err != nil {
			return err
		}
	}
	return pruneAndGCCheckpointsTx(ctx, tx, sessionID)
}

func syncCheckpointBlobRefsTx(ctx context.Context, tx *sql.Tx, cp *v1.CheckpointRecord) error {
	if cp == nil || cp.Id == "" {
		return nil
	}
	if _, err := tx.ExecContext(ctx, `DELETE FROM checkpoint_blob_refs WHERE checkpoint_id = ?`, cp.Id); err != nil {
		return err
	}
	seen := make(map[string]struct{})
	add := func(h string) error {
		if h == "" {
			return nil
		}
		if _, dup := seen[h]; dup {
			return nil
		}
		seen[h] = struct{}{}
		_, err := tx.ExecContext(ctx, `INSERT OR IGNORE INTO checkpoint_blob_refs(checkpoint_id, sha256) VALUES(?, ?)`, cp.Id, h)
		return err
	}
	for _, ch := range cp.Changes {
		if ch.Before != nil {
			if err := add(ch.Before.Sha256); err != nil {
				return err
			}
		}
		if ch.After != nil {
			if err := add(ch.After.Sha256); err != nil {
				return err
			}
		}
	}
	for _, snap := range cp.WorkspaceSnapshot {
		if snap != nil {
			if err := add(snap.Sha256); err != nil {
				return err
			}
		}
	}
	return nil
}

func pruneAndGCCheckpointsTx(ctx context.Context, tx *sql.Tx, sessionID string) error {
	var total int
	if err := tx.QueryRowContext(ctx, `SELECT COUNT(*) FROM session_checkpoints WHERE session_id = ?`, sessionID).Scan(&total); err != nil {
		return err
	}
	if total > MaxCheckpointsPerSession {
		drop := total - MaxCheckpointsPerSession
		if _, err := tx.ExecContext(ctx,
			`DELETE FROM session_checkpoints WHERE id IN (
				SELECT id FROM session_checkpoints WHERE session_id = ? ORDER BY seq ASC LIMIT ?
			)`,
			sessionID, drop,
		); err != nil {
			return err
		}
	}
	return gcUnreferencedBlobsTx(ctx, tx)
}

func gcUnreferencedBlobsTx(ctx context.Context, tx *sql.Tx) error {
	_, err := tx.ExecContext(ctx, `DELETE FROM checkpoint_blobs WHERE sha256 NOT IN (SELECT sha256 FROM checkpoint_blob_refs)`)
	return err
}

func (s *SQLiteStore) ListCheckpoints(ctx context.Context, sessionID string) ([]*v1.CheckpointRecord, error) {
	rows, err := s.db.QueryContext(ctx,
		`SELECT proto_json FROM session_checkpoints WHERE session_id = ? ORDER BY seq ASC`,
		sessionID,
	)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	var out []*v1.CheckpointRecord
	for rows.Next() {
		var raw string
		if err := rows.Scan(&raw); err != nil {
			return nil, err
		}
		var cp v1.CheckpointRecord
		if err := pjsonUnmarshal.Unmarshal([]byte(raw), &cp); err != nil {
			return nil, err
		}
		out = append(out, &cp)
	}
	return out, rows.Err()
}

func (s *SQLiteStore) GetCheckpoint(ctx context.Context, sessionID, checkpointID string) (*v1.CheckpointRecord, error) {
	var raw string
	err := s.db.QueryRowContext(ctx,
		`SELECT proto_json FROM session_checkpoints WHERE session_id = ? AND id = ?`,
		sessionID, checkpointID,
	).Scan(&raw)
	if errors.Is(err, sql.ErrNoRows) {
		return nil, ErrNotFound
	}
	if err != nil {
		return nil, err
	}
	var cp v1.CheckpointRecord
	if err := pjsonUnmarshal.Unmarshal([]byte(raw), &cp); err != nil {
		return nil, err
	}
	return &cp, nil
}

func (s *SQLiteStore) GetCheckpointBlobs(ctx context.Context, hashes []string) (map[string][]byte, error) {
	out := make(map[string][]byte, len(hashes))
	seen := make(map[string]struct{}, len(hashes))
	for _, h := range hashes {
		if h == "" {
			continue
		}
		if _, dup := seen[h]; dup {
			continue
		}
		seen[h] = struct{}{}
		var content []byte
		err := s.db.QueryRowContext(ctx, `SELECT content FROM checkpoint_blobs WHERE sha256 = ?`, h).Scan(&content)
		if errors.Is(err, sql.ErrNoRows) {
			continue
		}
		if err != nil {
			return nil, err
		}
		out[h] = content
	}
	return out, nil
}

func (s *SQLiteStore) SaveCheckpoint(ctx context.Context, sessionID string, cp *v1.CheckpointRecord, blobs []*v1.CheckpointBlob) error {
	now := time.Now().UnixMilli()
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return err
	}
	defer tx.Rollback()
	if err := ensureSessionIdleTx(ctx, tx, sessionID); err != nil {
		return err
	}
	if cp.WorkspaceGeneration != 0 {
		id, err := workspaceIdentity(ctx, tx, sessionID)
		if err != nil {
			return err
		}
		if !id.Matches(cp) {
			return ErrWorkspaceChanged
		}
	}
	if err := saveCheckpointsTx(ctx, tx, sessionID, "", []*v1.CheckpointRecord{cp}, blobs, now); err != nil {
		return err
	}
	return tx.Commit()
}

func ensureSessionIdleTx(ctx context.Context, tx *sql.Tx, sessionID string) error {
	detail, err := readSession(ctx, tx, sessionID)
	if err != nil {
		return err
	}
	if detail.Summary != nil && detail.Summary.ActiveRunId != "" {
		return ErrSessionBusy
	}
	var queued int
	if err := tx.QueryRowContext(ctx, `SELECT COUNT(*) FROM waiting_turns WHERE session_id = ?`, sessionID).Scan(&queued); err != nil {
		return err
	}
	if queued > 0 {
		return ErrSessionBusy
	}
	return nil
}

func (s *SQLiteStore) IsSessionIdle(ctx context.Context, sessionID string) (bool, error) {
	tx, err := s.db.BeginTx(ctx, &sql.TxOptions{ReadOnly: true})
	if err != nil {
		return false, err
	}
	defer tx.Rollback()
	err = ensureSessionIdleTx(ctx, tx, sessionID)
	if errors.Is(err, ErrSessionBusy) {
		return false, nil
	}
	if err != nil {
		return false, err
	}
	return true, nil
}

func (s *SQLiteStore) ApplyCheckpointRestore(ctx context.Context, m CheckpointRestoreMutation) (*CheckpointRestoreMutationResult, error) {
	now := time.Now().UnixMilli()
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return nil, err
	}
	defer tx.Rollback()

	if err := ensureSessionIdleTx(ctx, tx, m.SessionID); err != nil {
		return nil, err
	}
	if err := checkWorkspaceTx(ctx, tx, m.SessionID, m.Expected); err != nil {
		return nil, err
	}
	detail, err := readSession(ctx, tx, m.SessionID)
	if err != nil {
		return nil, err
	}

	// Load ordered checkpoints in this session.
	rows, err := tx.QueryContext(ctx,
		`SELECT id, seq, kind, proto_json FROM session_checkpoints WHERE session_id = ? ORDER BY seq ASC`,
		m.SessionID,
	)
	if err != nil {
		return nil, err
	}
	type rowItem struct {
		id   string
		seq  int64
		kind v1.CheckpointKind
		cp   *v1.CheckpointRecord
	}
	var items []rowItem
	for rows.Next() {
		var r rowItem
		var kindInt int32
		var raw string
		if err := rows.Scan(&r.id, &r.seq, &kindInt, &raw); err != nil {
			rows.Close()
			return nil, err
		}
		var cp v1.CheckpointRecord
		if err := pjsonUnmarshal.Unmarshal([]byte(raw), &cp); err != nil {
			rows.Close()
			return nil, err
		}
		r.kind = v1.CheckpointKind(kindInt)
		r.cp = &cp
		if m.Expected.Matches(&cp) {
			items = append(items, r)
		}
	}
	rows.Close()
	if err := rows.Err(); err != nil {
		return nil, err
	}

	switch m.Mode {
	case RestoreModeCheckpoint:
		idx := -1
		for i, it := range items {
			if it.id == m.TargetCheckpointID {
				idx = i
				break
			}
		}
		if idx < 0 {
			return nil, ErrNotFound
		}
		target := items[idx]
		switch target.kind {
		case v1.CheckpointKind_CHECKPOINT_KIND_MANUAL:
			// Drop tool checkpoints created after the manual snapshot.
			for _, it := range items[idx+1:] {
				if it.kind == v1.CheckpointKind_CHECKPOINT_KIND_TOOL {
					if _, err := tx.ExecContext(ctx, `DELETE FROM session_checkpoints WHERE id = ?`, it.id); err != nil {
						return nil, err
					}
				}
			}
		case v1.CheckpointKind_CHECKPOINT_KIND_AUTO_BACKUP:
			if _, err := tx.ExecContext(ctx, `DELETE FROM session_checkpoints WHERE id = ?`, target.id); err != nil {
				return nil, err
			}
		case v1.CheckpointKind_CHECKPOINT_KIND_TOOL:
			// Drop this tool checkpoint and any later tool checkpoints, keeping auto-backups.
			for _, it := range items[idx:] {
				if it.kind == v1.CheckpointKind_CHECKPOINT_KIND_TOOL {
					if _, err := tx.ExecContext(ctx, `DELETE FROM session_checkpoints WHERE id = ?`, it.id); err != nil {
						return nil, err
					}
				}
			}
		}
	case RestoreModeAllSessionFiles:
		for _, it := range items {
			if it.kind == v1.CheckpointKind_CHECKPOINT_KIND_TOOL {
				if _, err := tx.ExecContext(ctx, "DELETE FROM session_checkpoints WHERE id=?", it.id); err != nil {
					return nil, err
				}
			}
		}
	case RestoreModeSingleFiles:
		// Remove reverted paths from existing tool checkpoints so net session diff drops them cleanly.
		dropSet := make(map[string]struct{}, len(m.TargetPaths))
		for _, p := range m.TargetPaths {
			dropSet[p] = struct{}{}
		}
		for _, it := range items {
			if it.kind != v1.CheckpointKind_CHECKPOINT_KIND_TOOL {
				continue
			}
			var kept []*v1.CheckpointFileChange
			changed := false
			for _, ch := range it.cp.Changes {
				if _, drop := dropSet[ch.RelativePath]; drop {
					changed = true
					continue
				}
				kept = append(kept, ch)
			}
			if !changed {
				continue
			}
			if len(kept) == 0 {
				if _, err := tx.ExecContext(ctx, `DELETE FROM session_checkpoints WHERE id = ?`, it.id); err != nil {
					return nil, err
				}
			} else {
				it.cp.Changes = kept
				raw, err := marshalJSON(it.cp)
				if err != nil {
					return nil, err
				}
				if _, err := tx.ExecContext(ctx, `UPDATE session_checkpoints SET proto_json = ? WHERE id = ?`, raw, it.id); err != nil {
					return nil, err
				}
				if err := syncCheckpointBlobRefsTx(ctx, tx, it.cp); err != nil {
					return nil, err
				}
			}
		}
	}

	if m.BackupCheckpoint != nil {
		if err := saveCheckpointsTx(ctx, tx, m.SessionID, "", []*v1.CheckpointRecord{m.BackupCheckpoint}, m.BackupBlobs, now); err != nil {
			return nil, err
		}
	} else {
		if err := pruneAndGCCheckpointsTx(ctx, tx, m.SessionID); err != nil {
			return nil, err
		}
	}

	if m.HasGitUpdate {
		detail.LatestDiffPatch = m.NewDiffPatch
		if _, err := tx.ExecContext(ctx, `INSERT INTO session_git_captures(session_id, run_id) VALUES(?, ?)
			ON CONFLICT(session_id) DO UPDATE SET run_id=excluded.run_id`, m.SessionID, "restore"); err != nil {
			return nil, err
		}
	}

	// Rebuild detail.FileChanges to remove reverted paths or keep in sync with remaining tool checkpoints.
	if m.Mode == RestoreModeAllSessionFiles {
		detail.FileChanges = nil
	} else if m.Mode == RestoreModeSingleFiles && len(m.TargetPaths) > 0 {
		dropSet := make(map[string]struct{}, len(m.TargetPaths))
		for _, p := range m.TargetPaths {
			dropSet[p] = struct{}{}
		}
		var kept []*v1.FileChangeDiff
		for _, fc := range detail.FileChanges {
			if _, drop := dropSet[fc.Path]; !drop {
				kept = append(kept, fc)
			}
		}
		detail.FileChanges = kept
	} else if m.Mode == RestoreModeCheckpoint {
		// Filter file changes whose checkpoint_id was pruned.
		var remainingCPs = make(map[string]struct{})
		rRows, err := tx.QueryContext(ctx, `SELECT id FROM session_checkpoints WHERE session_id = ?`, m.SessionID)
		if err == nil {
			for rRows.Next() {
				var cid string
				if rRows.Scan(&cid) == nil {
					remainingCPs[cid] = struct{}{}
				}
			}
			rRows.Close()
		}
		var kept []*v1.FileChangeDiff
		for _, fc := range detail.FileChanges {
			if fc.CheckpointId == "" {
				continue
			}
			if _, ok := remainingCPs[fc.CheckpointId]; ok {
				kept = append(kept, fc)
			}
		}
		detail.FileChanges = kept
	}

	res := &CheckpointRestoreMutationResult{
		MessageCount: int32(len(detail.Messages)),
	}
	if m.RewindMessages && m.AnchorMessageCount != nil {
		anchor := int(*m.AnchorMessageCount)
		if anchor < 0 {
			anchor = 0
		}
		if anchor <= len(detail.Messages) {
			detail.Messages = RepairDanglingToolUses(detail.Messages[:anchor])
			res.MessagesRewound = true
			res.MessageCount = int32(len(detail.Messages))
		}
	}

	if detail.Summary != nil {
		detail.Summary.MessageCount = int32(len(detail.Messages))
		detail.Summary.UpdatedAtUnixMs = now
	}
	newRaw, err := marshalJSON(detail)
	if err != nil {
		return nil, err
	}
	sumRaw, err := marshalSessionSummaryJSON(detail)
	if err != nil {
		return nil, err
	}
	if _, err := tx.ExecContext(ctx,
		`UPDATE sessions SET detail_json = ?, summary_json = ?, updated_at_ms = ? WHERE id = ?`,
		newRaw, sumRaw, now, m.SessionID,
	); err != nil {
		return nil, err
	}
	if err := tx.Commit(); err != nil {
		return nil, err
	}
	return res, nil
}

func (s *SQLiteStore) ApplyGitMutation(
	ctx context.Context,
	sessionID string,
	expected WorkspaceIdentity,
	hasGitUpdate bool,
	newDiffPatch string,
	pushError *string,
	backupCp *v1.CheckpointRecord,
	backupBlobs []*v1.CheckpointBlob,
) error {
	now := time.Now().UnixMilli()
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return err
	}
	defer tx.Rollback()

	if err := ensureSessionIdleTx(ctx, tx, sessionID); err != nil {
		return err
	}
	detail, err := readSession(ctx, tx, sessionID)
	if err != nil {
		return err
	}
	if err := checkWorkspaceTx(ctx, tx, sessionID, expected); err != nil {
		return err
	}
	if backupCp != nil {
		if err := saveCheckpointsTx(ctx, tx, sessionID, "", []*v1.CheckpointRecord{backupCp}, backupBlobs, now); err != nil {
			return err
		}
	}
	if hasGitUpdate {
		detail.LatestDiffPatch = newDiffPatch
		if _, err := tx.ExecContext(ctx, `INSERT INTO session_git_captures(session_id, run_id) VALUES(?, ?)
			ON CONFLICT(session_id) DO UPDATE SET run_id=excluded.run_id`, sessionID, "git-action"); err != nil {
			return err
		}
	}
	if pushError != nil {
		detail.LastPushError = *pushError
	}
	if detail.Summary != nil {
		detail.Summary.UpdatedAtUnixMs = now
	}
	newRaw, err := marshalJSON(detail)
	if err != nil {
		return err
	}
	sumRaw, err := marshalSessionSummaryJSON(detail)
	if err != nil {
		return err
	}
	if _, err := tx.ExecContext(ctx,
		`UPDATE sessions SET detail_json = ?, summary_json = ?, updated_at_ms = ? WHERE id = ?`,
		newRaw, sumRaw, now, sessionID,
	); err != nil {
		return err
	}
	return tx.Commit()
}

// ComputeSessionChanges aggregates net file changes across all tool checkpoints in the session
// (earliest pre-edit baseline vs latest recorded state). Files reverted back to their baseline vanish.
func (s *SQLiteStore) ComputeSessionChanges(ctx context.Context, sessionID string) ([]*v1.SessionFileChangeSummary, error) {
	cps, err := s.ListCheckpoints(ctx, sessionID)
	if err != nil {
		return nil, err
	}
	identity, err := s.WorkspaceIdentity(ctx, sessionID)
	if err != nil {
		return nil, err
	}
	type acc struct {
		path      string
		baseline  *v1.FileSnapshot
		current   *v1.FileSnapshot
		touches   int32
		updatedAt int64
		isBinary  bool
	}
	byPath := make(map[string]*acc)
	var neededHashes []string
	for _, cp := range cps {
		if !identity.Matches(cp) || cp.Kind != v1.CheckpointKind_CHECKPOINT_KIND_TOOL {
			continue
		}
		for _, ch := range cp.Changes {
			if existing, ok := byPath[ch.RelativePath]; ok {
				existing.current = ch.After
				existing.touches++
				if cp.CreatedAtUnixMs > existing.updatedAt {
					existing.updatedAt = cp.CreatedAtUnixMs
				}
				if ch.IsBinary {
					existing.isBinary = true
				}
			} else {
				byPath[ch.RelativePath] = &acc{
					path:      ch.RelativePath,
					baseline:  ch.Before,
					current:   ch.After,
					touches:   1,
					updatedAt: cp.CreatedAtUnixMs,
					isBinary:  ch.IsBinary,
				}
			}
		}
	}
	for _, a := range byPath {
		if a.baseline != nil && a.baseline.Sha256 != "" {
			neededHashes = append(neededHashes, a.baseline.Sha256)
		}
		if a.current != nil && a.current.Sha256 != "" {
			neededHashes = append(neededHashes, a.current.Sha256)
		}
	}
	blobs, err := s.GetCheckpointBlobs(ctx, neededHashes)
	if err != nil {
		return nil, err
	}
	var out []*v1.SessionFileChangeSummary
	for _, a := range byPath {
		baseHash := ""
		if a.baseline != nil {
			baseHash = a.baseline.Sha256
		}
		currHash := ""
		if a.current != nil {
			currHash = a.current.Sha256
		}
		if baseHash == currHash && a.baseline.GetState() == a.current.GetState() && a.baseline.GetIsExecutable() == a.current.GetIsExecutable() {
			continue
		}
		var baseBytes, currBytes []byte
		if baseHash != "" {
			baseBytes = blobs[baseHash]
		}
		if currHash != "" {
			currBytes = blobs[currHash]
		}
		diff := ComputeUnifiedDiff(a.path, "", baseBytes, currBytes, SnapshotExists(a.baseline), SnapshotExists(a.current))
		out = append(out, &v1.SessionFileChangeSummary{
			RelativePath:        a.path,
			ChangeKind:          diff.ChangeKind,
			Baseline:            a.baseline,
			Current:             a.current,
			AddedLines:          diff.AddedLines,
			RemovedLines:        diff.RemovedLines,
			TouchCount:          a.touches,
			LastUpdatedAtUnixMs: a.updatedAt,
			IsBinary:            diff.IsBinary || a.isBinary,
		})
	}
	sort.Slice(out, func(i, j int) bool {
		return out[i].RelativePath < out[j].RelativePath
	})
	return out, nil
}

// RepairDanglingToolUses guarantees strict tool_use / tool_result pairing after truncating messages
// during checkpoint rewind (mirrors HarnessStudio's repairDanglingToolUses & R09 logic).
func RepairDanglingToolUses(messages []*v1.ChatMessage) []*v1.ChatMessage {
	if len(messages) == 0 {
		return nil
	}
	out := make([]*v1.ChatMessage, 0, len(messages))
	for _, m := range messages {
		if m != nil {
			out = append(out, m)
		}
	}
	// Strip any leading orphan tool_result messages with no prior assistant tool_use.
	for len(out) > 0 && out[0].Role == "user" && isToolResultOnlyMessage(out[0]) {
		out = out[1:]
	}
	// Ensure every assistant tool_use has a matching tool_result in the immediately following user message.
	repaired := make([]*v1.ChatMessage, 0, len(out)+1)
	for i := 0; i < len(out); i++ {
		msg := out[i]
		repaired = append(repaired, msg)
		if msg.Role != "assistant" {
			continue
		}
		var callIDs []string
		for _, b := range msg.Blocks {
			if tu := b.GetToolUse(); tu != nil && tu.Id != "" {
				callIDs = append(callIDs, tu.Id)
			}
		}
		if len(callIDs) == 0 {
			continue
		}
		answered := make(map[string]bool, len(callIDs))
		if i+1 < len(out) && out[i+1].Role == "user" {
			for _, b := range out[i+1].Blocks {
				if tr := b.GetToolResult(); tr != nil {
					answered[tr.ToolUseId] = true
				}
			}
			var missing []*v1.ContentBlock
			for _, cid := range callIDs {
				if !answered[cid] {
					missing = append(missing, &v1.ContentBlock{
						Kind: &v1.ContentBlock_ToolResult{
							ToolResult: &v1.ToolResult{
								ToolUseId: cid,
								Content:   "[tool execution interrupted by checkpoint rewind]",
								IsError:   true,
							},
						},
					})
				}
			}
			if len(missing) > 0 {
				nextMsg := &v1.ChatMessage{
					Id:              out[i+1].Id,
					Role:            out[i+1].Role,
					Blocks:          append(append([]*v1.ContentBlock{}, out[i+1].Blocks...), missing...),
					CreatedAtUnixMs: out[i+1].CreatedAtUnixMs,
					Synthetic:       out[i+1].Synthetic,
				}
				out[i+1] = nextMsg
			}
		} else {
			var missing []*v1.ContentBlock
			for _, cid := range callIDs {
				missing = append(missing, &v1.ContentBlock{
					Kind: &v1.ContentBlock_ToolResult{
						ToolResult: &v1.ToolResult{
							ToolUseId: cid,
							Content:   "[tool execution interrupted by checkpoint rewind]",
							IsError:   true,
						},
					},
				})
			}
			repaired = append(repaired, &v1.ChatMessage{
				Id:              fmt.Sprintf("rewind-repair-%d", i),
				Role:            "user",
				Blocks:          missing,
				CreatedAtUnixMs: time.Now().UnixMilli(),
				Synthetic:       true,
			})
		}
	}
	return repaired
}

func isToolResultOnlyMessage(m *v1.ChatMessage) bool {
	if len(m.Blocks) == 0 {
		return false
	}
	hasTR := false
	for _, b := range m.Blocks {
		if b.GetToolResult() != nil {
			hasTR = true
		} else if b.GetText() != "" || b.GetImage() != nil {
			return false
		}
	}
	return hasTR
}

func isBinaryBytes(data []byte) bool {
	if len(data) == 0 {
		return false
	}
	probe := data
	if len(probe) > 8192 {
		probe = probe[:8192]
	}
	if bytes.IndexByte(probe, 0) >= 0 {
		return true
	}
	return !utf8.Valid(data)
}

func splitDiffLines(data []byte, exists bool) []string {
	if !exists || len(data) == 0 {
		return nil
	}
	s := strings.ReplaceAll(string(data), "\r\n", "\n")
	s = strings.ReplaceAll(s, "\r", "\n")
	s = strings.TrimSuffix(s, "\n")
	if s == "" {
		return nil
	}
	return strings.Split(s, "\n")
}

// ComputeUnifiedDiff computes a unified diff with line stats directly in Go (works offline without Git).
func ComputeUnifiedDiff(path, oldPath string, oldData, newData []byte, oldExists, newExists bool) *v1.FileUnifiedDiff {
	kind := "modified"
	if !oldExists && newExists {
		kind = "created"
	} else if oldExists && !newExists {
		kind = "deleted"
	} else if oldPath != "" && oldPath != path {
		kind = "renamed"
	}

	if (oldExists && isBinaryBytes(oldData)) || (newExists && isBinaryBytes(newData)) {
		return &v1.FileUnifiedDiff{
			Path:        path,
			OldPath:     oldPath,
			ChangeKind:  kind,
			IsBinary:    true,
			UnifiedDiff: fmt.Sprintf("Binary files a/%s and b/%s differ\n", path, path),
		}
	}

	oldLines := splitDiffLines(oldData, oldExists)
	newLines := splitDiffLines(newData, newExists)
	if len(oldLines) == len(newLines) {
		same := true
		for i := range oldLines {
			if oldLines[i] != newLines[i] {
				same = false
				break
			}
		}
		if same {
			return &v1.FileUnifiedDiff{
				Path:       path,
				OldPath:    oldPath,
				ChangeKind: kind,
			}
		}
	}

	prefix := 0
	minLen := len(oldLines)
	if len(newLines) < minLen {
		minLen = len(newLines)
	}
	for prefix < minLen && oldLines[prefix] == newLines[prefix] {
		prefix++
	}
	suffix := 0
	for suffix < (minLen-prefix) && oldLines[len(oldLines)-1-suffix] == newLines[len(newLines)-1-suffix] {
		suffix++
	}

	midOld := oldLines[prefix : len(oldLines)-suffix]
	midNew := newLines[prefix : len(newLines)-suffix]

	type op struct {
		kind byte // ' ', '-', '+'
		text string
	}
	ops := make([]op, 0, len(oldLines)+len(newLines))
	for i := 0; i < prefix; i++ {
		ops = append(ops, op{' ', oldLines[i]})
	}
	truncated := false
	if len(midOld) == 0 {
		for _, l := range midNew {
			ops = append(ops, op{'+', l})
		}
	} else if len(midNew) == 0 {
		for _, l := range midOld {
			ops = append(ops, op{'-', l})
		}
	} else if len(midOld)*len(midNew) <= maxDiffDPCells {
		n, m := len(midOld), len(midNew)
		stride := m + 1
		dp := make([]int, (n+1)*stride)
		for i := n - 1; i >= 0; i-- {
			row := i * stride
			nextRow := (i + 1) * stride
			a := midOld[i]
			for j := m - 1; j >= 0; j-- {
				if a == midNew[j] {
					dp[row+j] = dp[nextRow+j+1] + 1
				} else if dp[nextRow+j] >= dp[row+j+1] {
					dp[row+j] = dp[nextRow+j]
				} else {
					dp[row+j] = dp[row+j+1]
				}
			}
		}
		i, j := 0, 0
		for i < n && j < m {
			if midOld[i] == midNew[j] {
				ops = append(ops, op{' ', midOld[i]})
				i++
				j++
			} else if dp[(i+1)*stride+j] >= dp[i*stride+j+1] {
				ops = append(ops, op{'-', midOld[i]})
				i++
			} else {
				ops = append(ops, op{'+', midNew[j]})
				j++
			}
		}
		for ; i < n; i++ {
			ops = append(ops, op{'-', midOld[i]})
		}
		for ; j < m; j++ {
			ops = append(ops, op{'+', midNew[j]})
		}
	} else {
		for _, l := range midOld {
			ops = append(ops, op{'-', l})
		}
		for _, l := range midNew {
			ops = append(ops, op{'+', l})
		}
		if len(midOld)+len(midNew) > maxDiffRenderedLines {
			truncated = true
		}
	}
	for i := len(oldLines) - suffix; i < len(oldLines); i++ {
		ops = append(ops, op{' ', oldLines[i]})
	}

	type numbered struct {
		kind    byte
		oldLine int
		newLine int
		text    string
	}
	raw := make([]numbered, 0, len(ops))
	oldIdx, newIdx := 1, 1
	var added, removed int32
	for _, o := range ops {
		switch o.kind {
		case ' ':
			raw = append(raw, numbered{' ', oldIdx, newIdx, o.text})
			oldIdx++
			newIdx++
		case '-':
			raw = append(raw, numbered{'-', oldIdx, 0, o.text})
			oldIdx++
			removed++
		case '+':
			raw = append(raw, numbered{'+', 0, newIdx, o.text})
			newIdx++
			added++
		}
	}

	const ctxLines = 3
	var windows [][2]int
	for idx, r := range raw {
		if r.kind == ' ' {
			continue
		}
		lo := idx - ctxLines
		if lo < 0 {
			lo = 0
		}
		hi := idx + ctxLines
		if hi >= len(raw) {
			hi = len(raw) - 1
		}
		if len(windows) > 0 && lo <= windows[len(windows)-1][1]+1 {
			if hi > windows[len(windows)-1][1] {
				windows[len(windows)-1][1] = hi
			}
		} else {
			windows = append(windows, [2]int{lo, hi})
		}
	}

	var sb strings.Builder
	aHeader := "--- a/" + path
	if !oldExists {
		aHeader = "--- /dev/null"
	}
	bHeader := "+++ b/" + path
	if !newExists {
		bHeader = "+++ /dev/null"
	}
	sb.WriteString(aHeader + "\n" + bHeader + "\n")
	rendered := 0
	for _, win := range windows {
		slice := raw[win[0] : win[1]+1]
		oldStart, newStart := 0, 0
		oldCount, newCount := 0, 0
		for _, l := range slice {
			if l.kind != '+' {
				if oldStart == 0 {
					oldStart = l.oldLine
				}
				oldCount++
			}
			if l.kind != '-' {
				if newStart == 0 {
					newStart = l.newLine
				}
				newCount++
			}
		}
		if oldCount == 0 {
			oldStart = 0
		}
		if newCount == 0 {
			newStart = 0
		}
		fmt.Fprintf(&sb, "@@ -%d,%d +%d,%d @@\n", oldStart, oldCount, newStart, newCount)
		for _, l := range slice {
			if rendered >= maxDiffRenderedLines {
				truncated = true
				break
			}
			sb.WriteByte(l.kind)
			sb.WriteString(l.text)
			sb.WriteByte('\n')
			rendered++
		}
		if truncated {
			break
		}
	}

	return &v1.FileUnifiedDiff{
		Path:         path,
		OldPath:      oldPath,
		ChangeKind:   kind,
		IsBinary:     false,
		AddedLines:   added,
		RemovedLines: removed,
		UnifiedDiff:  sb.String(),
		Truncated:    truncated,
	}
}

func SnapshotExists(s *v1.FileSnapshot) bool {
	return s != nil && s.State != v1.SnapshotState_SNAPSHOT_STATE_ABSENT
}
