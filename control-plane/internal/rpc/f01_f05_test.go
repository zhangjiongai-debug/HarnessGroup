package rpc

import (
	"context"
	"crypto/sha256"
	"encoding/hex"
	"path/filepath"
	"strings"
	"testing"

	"connectrpc.com/connect"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func sha256Hex(b []byte) string {
	s := sha256.Sum256(b)
	return hex.EncodeToString(s[:])
}

func TestF02F03CheckpointsPersistenceDiffAndMessageRewind(t *testing.T) {
	ctx := context.Background()
	dir := t.TempDir()
	st, err := store.OpenSQLite(filepath.Join(dir, "cp.db"))
	if err != nil {
		t.Fatalf("sqlite: %v", err)
	}
	defer st.Close()

	srv, err := BuildControlServer(ctx, ServerConfig{DataDir: dir, PublicURL: "http://127.0.0.1:0"}, st)
	if err != nil {
		t.Fatalf("build server: %v", err)
	}
	execSvc := NewExecutionService(st, srv.Vault, srv.Bus, srv.Hub, "http://127.0.0.1:0", srv.OAuth, srv.GitHubApp)

	sess, err := st.CreateSession(ctx, "default", "checkpoint-test")
	if err != nil {
		t.Fatalf("create session: %v", err)
	}
	sid := sess.Summary.Id

	v0 := []byte("line1\nline2\n")
	v1b := []byte("line1\nline2-edited\nline3\n")
	v2b := []byte("line1\nline2-v2\nline3\nline4\n")
	newFile := []byte("created by bash\n")

	h0, h1, h2, hNew := sha256Hex(v0), sha256Hex(v1b), sha256Hex(v2b), sha256Hex(newFile)
	anchor0 := int32(0)
	anchor2 := int32(2)

	cp1 := &v1.CheckpointRecord{
		Id:                 "cp_0001",
		SessionId:          sid,
		AnchorMessageCount: &anchor0,
		AgentName:          "main",
		ToolName:           "edit_file",
		Title:              "edit_file a.txt",
		Kind:               v1.CheckpointKind_CHECKPOINT_KIND_TOOL,
		Changes: []*v1.CheckpointFileChange{
			{
				RelativePath: "a.txt",
				Before:       &v1.FileSnapshot{Sha256: h0, SizeBytes: int64(len(v0))},
				After:        &v1.FileSnapshot{Sha256: h1, SizeBytes: int64(len(v1b))},
				AddedLines:   2,
				RemovedLines: 1,
			},
		},
	}
	cp2 := &v1.CheckpointRecord{
		Id:                 "cp_0002",
		SessionId:          sid,
		AnchorMessageCount: &anchor2,
		AgentName:          "main",
		ToolName:           "bash",
		Title:              "bash: update a.txt and add b.txt",
		Kind:               v1.CheckpointKind_CHECKPOINT_KIND_TOOL,
		Changes: []*v1.CheckpointFileChange{
			{
				RelativePath: "a.txt",
				Before:       &v1.FileSnapshot{Sha256: h1, SizeBytes: int64(len(v1b))},
				After:        &v1.FileSnapshot{Sha256: h2, SizeBytes: int64(len(v2b))},
				AddedLines:   2,
				RemovedLines: 1,
			},
			{
				RelativePath: "b.txt",
				Before:       nil,
				After:        &v1.FileSnapshot{Sha256: hNew, SizeBytes: int64(len(newFile))},
				AddedLines:   1,
				RemovedLines: 0,
			},
		},
	}
	blobs := []*v1.CheckpointBlob{
		{Sha256: h0, Content: v0},
		{Sha256: h1, Content: v1b},
		{Sha256: h2, Content: v2b},
		{Sha256: hNew, Content: newFile},
	}

	if err := st.SaveCheckpoint(ctx, sid, cp1, blobs[:2]); err != nil {
		t.Fatalf("save cp1: %v", err)
	}
	if err := st.SaveCheckpoint(ctx, sid, cp2, blobs[1:]); err != nil {
		t.Fatalf("save cp2: %v", err)
	}

	// 1. ListCheckpoints returns newest-first and net session changes.
	listResp, err := execSvc.ListCheckpoints(ctx, connect.NewRequest(&v1.ListCheckpointsRequest{SessionId: sid}))
	if err != nil {
		t.Fatalf("ListCheckpoints: %v", err)
	}
	if len(listResp.Msg.Checkpoints) != 2 || listResp.Msg.Checkpoints[0].Id != "cp_0002" {
		t.Fatalf("expected 2 checkpoints newest first, got %+v", listResp.Msg.Checkpoints)
	}
	if len(listResp.Msg.SessionChanges) != 2 {
		t.Fatalf("expected 2 net session changes, got %d", len(listResp.Msg.SessionChanges))
	}
	if listResp.Msg.SessionChanges[0].RelativePath != "a.txt" || listResp.Msg.SessionChanges[0].TouchCount != 2 {
		t.Fatalf("unexpected a.txt summary: %+v", listResp.Msg.SessionChanges[0])
	}
	if listResp.Msg.SessionChanges[1].RelativePath != "b.txt" || listResp.Msg.SessionChanges[1].ChangeKind != "created" {
		t.Fatalf("unexpected b.txt summary: %+v", listResp.Msg.SessionChanges[1])
	}

	// 2. Offline GetCheckpointDiff: net diff and two-version comparison.
	netDiff, err := execSvc.GetCheckpointDiff(ctx, connect.NewRequest(&v1.GetCheckpointDiffRequest{
		SessionId:    sid,
		RelativePath: "a.txt",
	}))
	if err != nil {
		t.Fatalf("GetCheckpointDiff net: %v", err)
	}
	if len(netDiff.Msg.Diffs) != 1 || !strings.Contains(netDiff.Msg.Diffs[0].UnifiedDiff, "+line2-v2") {
		t.Fatalf("unexpected net diff: %+v", netDiff.Msg.Diffs)
	}

	cmpDiff, err := execSvc.GetCheckpointDiff(ctx, connect.NewRequest(&v1.GetCheckpointDiffRequest{
		SessionId:             sid,
		CheckpointId:          "cp_0001",
		CompareToCheckpointId: "cp_0002",
	}))
	if err != nil {
		t.Fatalf("GetCheckpointDiff compare: %v", err)
	}
	if len(cmpDiff.Msg.Diffs) != 2 {
		t.Fatalf("expected 2 diffs comparing cp1 -> cp2, got %d", len(cmpDiff.Msg.Diffs))
	}

	// 3. Manual checkpoint on scratch session works without a worker.
	manResp, err := execSvc.CreateManualCheckpoint(ctx, connect.NewRequest(&v1.CreateManualCheckpointRequest{
		SessionId: sid,
		Title:     "before-refactor",
	}))
	if err != nil {
		t.Fatalf("CreateManualCheckpoint: %v", err)
	}
	if len(manResp.Msg.Checkpoint.WorkspaceSnapshot) != 2 {
		t.Fatalf("expected 2 files in manual snapshot, got %+v", manResp.Msg.Checkpoint.WorkspaceSnapshot)
	}

	// 4. RepairDanglingToolUses repairs dangling assistant tool_use blocks cleanly.
	msgs := []*v1.ChatMessage{
		{Id: "m1", Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "hi"}}}},
		{Id: "m2", Role: "assistant", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_ToolUse{ToolUse: &v1.ToolUse{Id: "tu_1", Name: "bash", InputJson: "{}"}}}}},
	}
	repaired := store.RepairDanglingToolUses(msgs)
	if len(repaired) != 3 || repaired[2].Role != "user" || repaired[2].Blocks[0].GetToolResult().GetToolUseId() != "tu_1" {
		t.Fatalf("expected synthetic tool_result repair, got %+v", repaired)
	}
}
