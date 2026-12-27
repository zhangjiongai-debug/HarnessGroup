package rpc

import (
	"net/http"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"connectrpc.com/connect"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func TestControlHostAndOrigin(t *testing.T) {
	for _, tc := range []struct {
		host, origin, allow string
		ok                  bool
	}{
		{"localhost:8080", "", "", true}, {"127.0.0.1", "", "", true}, {"[::1]:8080", "", "", true},
		{"public.test:443", "", "", true}, {"other.test", "", "", false},
		{"other.test", "https://other.test", "https://other.test", false},
		{"localhost", "https://localhost", "", false}, {"localhost", "null", "*", false},
		{"127.0.0.1", "https://a.test:8443", "https://a.test", false},
		{"127.0.0.1", "https://a.test", "https://b.test, https://a.test", true},
	} {
		for _, method := range []string{"OPTIONS", "POST"} {
			called := false
			h := withCORS(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) { called = true }), ServerConfig{PublicURL: "https://public.test", CORSAllowedOrigins: tc.allow})
			r := httptest.NewRequest(method, "/harness.v1.ExecutionService/SubmitTurn", nil)
			r.Host = tc.host
			if tc.origin != "" {
				r.Header.Set("Origin", tc.origin)
			}
			w := httptest.NewRecorder()
			h.ServeHTTP(w, r)
			allow := w.Header().Get("Access-Control-Allow-Origin")
			if called != (tc.ok && method == "POST") || (!tc.ok && (w.Code != 403 || allow != "")) || (tc.ok && (w.Code >= 300 || allow != tc.origin)) {
				t.Errorf("%+v %s: %d %q called=%t", tc, method, w.Code, allow, called)
			}
		}
	}
}

func TestRestoreRequiresPositiveAbsenceAndExactPath(t *testing.T) {
	s, _ := newQueueService(t)
	for _, state := range []v1.SnapshotState{0, 2, 3, 4, 5, 99} {
		targets, err := s.buildRestoreTargets(t.Context(), map[string]*v1.FileSnapshot{"x": {State: state}})
		if err == nil || targets != nil {
			t.Fatalf("unsafe state %v", state)
		}
	}
	for _, bad := range []string{"", ".", "..", "/x", "x/../y", "x/./y", "x//y", "x\n", "x\\y", "C:/test"} {
		if validateFilePath(bad) == nil {
			t.Errorf("accepted %q", bad)
		}
	}
	targets, err := s.buildRestoreTargets(t.Context(), map[string]*v1.FileSnapshot{" x ": {State: v1.SnapshotState_SNAPSHOT_STATE_ABSENT}})
	if err != nil || len(targets) != 1 || !targets[0].DeleteFile || targets[0].RelativePath != " x " {
		t.Fatal(targets, err)
	}
}

func TestCheckpointWorkspaceFences(t *testing.T) {
	for _, mode := range []string{"project", "chat", "repo", "roundtrip", "inflight"} {
		t.Run(mode, func(t *testing.T) {
			ctx := t.Context()
			s, w := newQueueService(t)
			w.Labels["exact_workspace_paths"] = "v1"
			project := func(id, url string) {
				if _, err := s.store.UpsertProject(ctx, &v1.Project{Id: id, Name: id, DefaultRepoUrl: url}, nil); err != nil {
					t.Fatal(err)
				}
			}
			project("a", "https://repo.test/a")
			project("b", "https://repo.test/b")
			sess, err := s.store.CreateSession(ctx, "a", "batch")
			if err != nil {
				t.Fatal(err)
			}
			sid := sess.Summary.Id
			change := func(id string, chat bool) {
				if _, err := s.store.UpdateSession(ctx, &v1.UpdateSessionRequest{SessionId: sid, ProjectId: &id, ChatOnly: &chat}); err != nil {
					t.Fatal(err)
				}
			}
			cp := &v1.CheckpointRecord{Id: "old", Kind: v1.CheckpointKind_CHECKPOINT_KIND_TOOL, Changes: []*v1.CheckpointFileChange{
				{RelativePath: " a ", Before: &v1.FileSnapshot{State: v1.SnapshotState_SNAPSHOT_STATE_ABSENT}, After: &v1.FileSnapshot{Sha256: "hash"}},
			}}
			if err := s.store.SaveCheckpoint(ctx, sid, cp, nil); err != nil {
				t.Fatal(err)
			}
			restore := func() error {
				_, err := s.RestoreCheckpoint(ctx, connect.NewRequest(&v1.RestoreCheckpointRequest{SessionId: sid, CheckpointId: cp.Id}))
				return err
			}
			switch mode {
			case "project":
				change("b", false)
			case "chat":
				change("default", true)
				change("b", false)
			case "repo":
				project("a", "https://repo.test/c")
			case "roundtrip":
				change("b", false)
				change("a", false)
			case "inflight":
				done := make(chan error, 1)
				go func() { done <- restore() }()
				select {
				case f := <-w.SendCh:
					a := f.GetWorkspaceAction()
					if a.GetWorkspace().GetGit().GetRepoUrl() != "https://repo.test/a" || a.RestoreTargets[0].RelativePath != " a " {
						t.Fatal("wrong dispatch")
					}
					change("b", false)
					s.hub.CompleteWorkspaceAction(&v1.WorkspaceActionResponse{ActionId: a.ActionId, Ok: true, HasGitUpdate: true, GitOutcome: &v1.GitOutcome{UncommittedDiffPatch: "old patch"}})
					if err := <-done; connect.CodeOf(err) != connect.CodeFailedPrecondition {
						t.Fatal("accepted stale result", err)
					}
					got, err := s.store.GetSession(ctx, sid)
					if err != nil || got.LatestDiffPatch != "" {
						t.Fatal("stale patch persisted")
					}
				case err := <-done:
					t.Fatalf("early result: %v", err)
				case <-time.After(3 * time.Second):
					t.Fatal("missing initial dispatch")
				}
			}
			if err := restore(); connect.CodeOf(err) != connect.CodeFailedPrecondition {
				t.Fatal("restore", err)
			}
			_, err = s.RevertSessionFiles(ctx, connect.NewRequest(&v1.RevertSessionFilesRequest{SessionId: sid, RevertAll: true}))
			if connect.CodeOf(err) != connect.CodeFailedPrecondition {
				t.Fatal("revert", err)
			}
			if len(w.SendCh) != 0 {
				t.Fatal("dispatched across workspaces")
			}
			list, err := s.ListCheckpoints(ctx, connect.NewRequest(&v1.ListCheckpointsRequest{SessionId: sid}))
			if err != nil || len(list.Msg.Checkpoints) != 1 || !list.Msg.Checkpoints[0].ReadOnly || len(list.Msg.SessionChanges) > 0 {
				t.Fatal("history", err)
			}
		})
	}
}

func TestUncapturedBaselineRefusesRestoreBeforeDispatch(t *testing.T) {
	ctx := t.Context()
	s, w := newQueueService(t)
	if _, err := s.store.UpsertProject(ctx, &v1.Project{Id: "a", Name: "A", DefaultRepoUrl: "https://repo.test/a"}, nil); err != nil {
		t.Fatal(err)
	}
	sess, err := s.store.CreateSession(ctx, "a", "shrink")
	if err != nil {
		t.Fatal(err)
	}
	sid := sess.Summary.Id
	large := &v1.FileSnapshot{State: v1.SnapshotState_SNAPSHOT_STATE_TOO_LARGE}
	change := &v1.CheckpointFileChange{RelativePath: "data", Before: large, After: &v1.FileSnapshot{State: v1.SnapshotState_SNAPSHOT_STATE_CAPTURED, Sha256: "small"}}
	for _, cp := range []*v1.CheckpointRecord{
		{Id: "manual", Kind: v1.CheckpointKind_CHECKPOINT_KIND_MANUAL, WorkspaceSnapshot: map[string]*v1.FileSnapshot{"data": large}},
		{Id: "tool", Kind: v1.CheckpointKind_CHECKPOINT_KIND_TOOL, Changes: []*v1.CheckpointFileChange{change}},
		{Id: "backup", Kind: v1.CheckpointKind_CHECKPOINT_KIND_AUTO_BACKUP, Changes: []*v1.CheckpointFileChange{change}},
	} {
		if err := s.store.SaveCheckpoint(ctx, sid, cp, nil); err != nil {
			t.Fatal(err)
		}
	}
	for _, id := range []string{"manual", "tool", "backup"} {
		_, err := s.RestoreCheckpoint(ctx, connect.NewRequest(&v1.RestoreCheckpointRequest{SessionId: sid, CheckpointId: id}))
		if connect.CodeOf(err) != connect.CodeFailedPrecondition || !strings.Contains(err.Error(), "2 MiB") {
			t.Fatalf("%s: %v", id, err)
		}
	}
	for _, all := range []bool{false, true} {
		_, err := s.RevertSessionFiles(ctx, connect.NewRequest(&v1.RevertSessionFilesRequest{SessionId: sid, RelativePaths: []string{"data"}, RevertAll: all}))
		if connect.CodeOf(err) != connect.CodeFailedPrecondition {
			t.Fatal(err)
		}
	}
	if len(w.SendCh) != 0 {
		t.Fatal("unsafe rollback was dispatched")
	}
}

func TestLegacyWorkerCannotTrimRestoreOrGitPaths(t *testing.T) {
	s, w := newQueueService(t)
	for _, a := range []*v1.WorkspaceActionRequest{
		{ActionId: "r", RestoreTargets: []*v1.RestoreFileTarget{{RelativePath: " notes.txt"}}},
		{ActionId: "g", GitAction: &v1.RunGitActionRequest{Paths: []string{"notes.txt "}}},
	} {
		if _, err := s.hub.ExecuteWorkspaceAction(t.Context(), a, nil, ""); err == nil {
			t.Fatal("dispatched to legacy worker")
		}
		if len(w.SendCh) > 0 {
			t.Fatal("legacy worker received action")
		}
	}
}
