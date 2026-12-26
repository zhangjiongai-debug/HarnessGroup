package store

import (
	"context"
	"path/filepath"
	"strings"
	"testing"
	"time"

	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"google.golang.org/protobuf/proto"
)

func TestPurgePersistedStreamDeltasMigration(t *testing.T) {
	ctx := context.Background()
	dbPath := filepath.Join(t.TempDir(), "legacy.db")

	st, err := OpenSQLite(dbPath)
	if err != nil {
		t.Fatalf("open sqlite: %v", err)
	}
	sess, err := st.CreateSession(ctx, "default", "legacy")
	if err != nil {
		t.Fatalf("create session: %v", err)
	}
	runID := "run-legacy"
	if _, err := st.EnqueueTurn(ctx, &v1.RunRecord{
		RunId:           runID,
		SessionId:       sess.Summary.Id,
		ProjectId:       "default",
		Status:          v1.RunStatus_RUN_STATUS_RUNNING,
		StartedAtUnixMs: time.Now().UnixMilli(),
	}, &v1.SubmitTurnRequest{}, ""); err != nil {
		t.Fatalf("enqueue: %v", err)
	}

	// Simulate pre-migration DB rows containing both durable events and legacy StreamDeltas.
	legacyEvents := []*v1.RunEvent{
		{RunId: runID, SessionId: sess.Summary.Id, Seq: 1, Payload: &v1.RunEvent_StatusChanged{StatusChanged: &v1.RunStatusChanged{Status: v1.RunStatus_RUN_STATUS_RUNNING}}},
		{RunId: runID, SessionId: sess.Summary.Id, Seq: 2, Payload: &v1.RunEvent_StreamDelta{StreamDelta: &v1.StreamDelta{MessageId: "m1", Delta: &v1.StreamDelta_Text{Text: "he"}}}},
		{RunId: runID, SessionId: sess.Summary.Id, Seq: 3, Payload: &v1.RunEvent_StreamDelta{StreamDelta: &v1.StreamDelta{MessageId: "m1", Delta: &v1.StreamDelta_Text{Text: "llo"}}}},
		{RunId: runID, SessionId: sess.Summary.Id, Seq: 4, Payload: &v1.RunEvent_MessageAppended{MessageAppended: &v1.ChatMessage{Id: "m1", Role: "assistant"}}},
		{RunId: runID, SessionId: sess.Summary.Id, Seq: 5, Payload: &v1.RunEvent_RunCompleted{RunCompleted: &v1.RunCompleted{Summary: "ok"}}},
	}
	for _, ev := range legacyEvents {
		blob, err := proto.Marshal(ev)
		if err != nil {
			t.Fatalf("marshal: %v", err)
		}
		if _, err := st.db.ExecContext(ctx, `INSERT INTO run_events(run_id, seq, proto_blob, created_at_ms) VALUES(?, ?, ?, ?)`,
			ev.RunId, ev.Seq, blob, time.Now().UnixMilli()); err != nil {
			t.Fatalf("raw insert: %v", err)
		}
	}
	// Reset migration marker so reopening executes the one-time purge.
	if _, err := st.db.ExecContext(ctx, `DELETE FROM app_meta WHERE key = ?`, purgeStreamDeltasMetaKey); err != nil {
		t.Fatalf("clear meta: %v", err)
	}
	if err := st.Close(); err != nil {
		t.Fatalf("close: %v", err)
	}

	// Reopen: migration must purge only StreamDelta rows and preserve durable events.
	st2, err := OpenSQLite(dbPath)
	if err != nil {
		t.Fatalf("reopen sqlite: %v", err)
	}
	defer st2.Close()

	remaining, err := st2.ListRunEventsAfter(ctx, runID, 0)
	if err != nil {
		t.Fatalf("list events: %v", err)
	}
	if len(remaining) != 3 {
		t.Fatalf("expected 3 durable events remaining, got %d", len(remaining))
	}
	wantSeqs := []uint64{1, 4, 5}
	for i, ev := range remaining {
		if ev.Seq != wantSeqs[i] {
			t.Fatalf("remaining[%d].Seq = %d, want %d", i, ev.Seq, wantSeqs[i])
		}
		if ev.GetStreamDelta() != nil {
			t.Fatalf("unexpected StreamDelta remaining: %+v", ev)
		}
	}
	meta, err := st2.GetMeta(ctx, purgeStreamDeltasMetaKey)
	if err != nil {
		t.Fatalf("get meta: %v", err)
	}
	if !strings.HasPrefix(meta, "deleted=2 ") {
		t.Fatalf("unexpected migration meta value: %q", meta)
	}
}
