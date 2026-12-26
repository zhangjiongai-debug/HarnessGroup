package store

import (
	"context"
	"os"
	"path/filepath"
	"testing"
	"time"

	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func TestStorageStatsAndCleanup(t *testing.T) {
	ctx := context.Background()
	dir := t.TempDir()
	dbPath := filepath.Join(dir, "control.db")

	st, err := OpenSQLite(dbPath)
	if err != nil {
		t.Fatalf("open sqlite: %v", err)
	}
	defer st.Close()

	sess, err := st.CreateSession(ctx, "default", "cleanup test")
	if err != nil {
		t.Fatalf("create session: %v", err)
	}
	now := time.Now().UnixMilli()
	oldFinished := now - 120_000

	// Insert a finished run and an active run with run_events.
	finishedRunID := "run-finished"
	activeRunID := "run-active"
	for _, r := range []struct {
		id       string
		status   int32
		finished int64
	}{
		{finishedRunID, int32(v1.RunStatus_RUN_STATUS_COMPLETED), oldFinished},
		{activeRunID, int32(v1.RunStatus_RUN_STATUS_RUNNING), 0},
	} {
		if _, err := st.db.ExecContext(ctx,
			`INSERT INTO runs(id, session_id, project_id, status, started_at_ms, finished_at_ms, latest_seq) VALUES(?, ?, 'default', ?, ?, ?, 1)`,
			r.id, sess.Summary.Id, r.status, oldFinished-1000, r.finished,
		); err != nil {
			t.Fatalf("insert run %s: %v", r.id, err)
		}
	}

	ev1 := &v1.RunEvent{
		RunId:     finishedRunID,
		SessionId: sess.Summary.Id,
		Seq:       1,
		Payload: &v1.RunEvent_MessageAppended{
			MessageAppended: &v1.ChatMessage{
				Id:   "m1",
				Role: "assistant",
				Blocks: []*v1.ContentBlock{
					{Kind: &v1.ContentBlock_Text{Text: string(make([]byte, 4096))}},
				},
			},
		},
	}
	ev2 := &v1.RunEvent{
		RunId:     activeRunID,
		SessionId: sess.Summary.Id,
		Seq:       1,
		Payload: &v1.RunEvent_StatusChanged{
			StatusChanged: &v1.RunStatusChanged{Status: v1.RunStatus_RUN_STATUS_RUNNING},
		},
	}
	if err := st.AppendRunEvents(ctx, []*v1.RunEvent{ev1, ev2}); err != nil {
		t.Fatalf("append run events: %v", err)
	}

	// Insert an orphan checkpoint blob and a referenced checkpoint + blob.
	cp := &v1.CheckpointRecord{
		Id:        "cp-1",
		SessionId: sess.Summary.Id,
		RunId:     finishedRunID,
		Kind:      v1.CheckpointKind_CHECKPOINT_KIND_TOOL,
		Changes: []*v1.CheckpointFileChange{
			{RelativePath: "a.txt", After: &v1.FileSnapshot{Sha256: "ref-hash", SizeBytes: 4}},
		},
	}
	if err := st.SaveCheckpoint(ctx, sess.Summary.Id, cp, []*v1.CheckpointBlob{
		{Sha256: "ref-hash", Content: []byte("abcd")},
	}); err != nil {
		t.Fatalf("save checkpoint: %v", err)
	}
	if _, err := st.db.ExecContext(ctx,
		`INSERT INTO checkpoint_blobs(sha256, content, size_bytes, created_at_ms) VALUES('orphan-hash', ?, ?, ?)`,
		make([]byte, 8192), 8192, oldFinished,
	); err != nil {
		t.Fatalf("insert orphan blob: %v", err)
	}

	// Insert an expired artifact with a real file on disk.
	artFile := filepath.Join(dir, "expired.bin")
	if err := os.WriteFile(artFile, []byte("expired-data"), 0o600); err != nil {
		t.Fatalf("write artifact file: %v", err)
	}
	if err := st.SaveArtifact(ctx, &v1.ArtifactMeta{
		Id:              "art-expired",
		RunId:           finishedRunID,
		Filename:        "expired.bin",
		SizeBytes:       12,
		ExpiresAtUnixMs: oldFinished,
	}, artFile); err != nil {
		t.Fatalf("save artifact: %v", err)
	}

	stats, err := st.StorageStats(ctx)
	if err != nil {
		t.Fatalf("storage stats: %v", err)
	}
	if stats.FinishedRunEventsCount != 1 {
		t.Fatalf("expected 1 finished run event, got %d", stats.FinishedRunEventsCount)
	}
	if stats.ActiveRunEventsCount != 1 {
		t.Fatalf("expected 1 active run event, got %d", stats.ActiveRunEventsCount)
	}
	if stats.OrphanCheckpointBlobsCount != 1 || stats.OrphanCheckpointBlobsBytes != 8192 {
		t.Fatalf("unexpected orphan blobs stats: count=%d bytes=%d", stats.OrphanCheckpointBlobsCount, stats.OrphanCheckpointBlobsBytes)
	}
	if stats.ExpiredArtifactsCount != 1 {
		t.Fatalf("expected 1 expired artifact, got %d", stats.ExpiredArtifactsCount)
	}
	if stats.SessionsCount != 1 {
		t.Fatalf("expected 1 session, got %d", stats.SessionsCount)
	}

	// Run safe default cleanup (preserve checkpoints & active run events & sessions).
	res, err := st.CleanupStorage(ctx, StorageCleanupOptions{
		CleanFinishedRunEvents: true,
		CleanOrphanBlobs:       true,
		CleanExpiredArtifacts:  true,
		CleanAllCheckpoints:    false,
		Vacuum:                 true,
	})
	if err != nil {
		t.Fatalf("cleanup storage: %v", err)
	}
	if res.DeletedRunEvents != 1 {
		t.Fatalf("expected 1 deleted run event, got %d", res.DeletedRunEvents)
	}
	if res.DeletedCheckpointBlobs != 1 {
		t.Fatalf("expected 1 deleted orphan blob, got %d", res.DeletedCheckpointBlobs)
	}
	if res.DeletedArtifacts != 1 || res.RemovedArtifactFiles != 1 {
		t.Fatalf("expected 1 deleted artifact and file, got %d / %d", res.DeletedArtifacts, res.RemovedArtifactFiles)
	}
	if _, err := os.Stat(artFile); !os.IsNotExist(err) {
		t.Fatalf("expected expired artifact file to be removed")
	}
	if res.After.ActiveRunEventsCount != 1 {
		t.Fatalf("active run event must be preserved, got %d", res.After.ActiveRunEventsCount)
	}
	if res.After.SessionsCount != 1 {
		t.Fatalf("sessions must be preserved, got %d", res.After.SessionsCount)
	}
	if res.After.CheckpointsCount != 1 || res.After.CheckpointBlobsCount != 1 {
		t.Fatalf("referenced checkpoint should be preserved, got cps=%d blobs=%d", res.After.CheckpointsCount, res.After.CheckpointBlobsCount)
	}

	// Now explicitly clean all checkpoints.
	res2, err := st.CleanupStorage(ctx, StorageCleanupOptions{
		CleanAllCheckpoints: true,
		Vacuum:              true,
	})
	if err != nil {
		t.Fatalf("cleanup all checkpoints: %v", err)
	}
	if res2.DeletedCheckpoints != 1 || res2.DeletedCheckpointBlobs != 1 {
		t.Fatalf("expected 1 checkpoint and 1 blob deleted, got %d / %d", res2.DeletedCheckpoints, res2.DeletedCheckpointBlobs)
	}
	if res2.After.SessionsCount != 1 {
		t.Fatalf("sessions must still be preserved")
	}
}
