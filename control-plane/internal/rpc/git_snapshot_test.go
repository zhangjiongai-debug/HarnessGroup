package rpc

import (
	"strings"
	"testing"

	"connectrpc.com/connect"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func TestSessionGitSnapshot(t *testing.T) {
	svc, worker := newQueueService(t)
	ctx := t.Context()
	// The worker owns the versioned payload. The control plane must preserve
	// every byte even when the next turn arrived before capture finished.
	const patch = "HarnessGroup-Git-v1 {}\nW diff --git a/new b/new\nW +hello 世界  \r\n"
	first := submitText(t, svc, "", "first")
	dispatched(t, worker, first.RunId)
	sid := first.SessionId
	session := func() *v1.SessionDetail {
		t.Helper()
		detail, err := svc.store.GetSession(ctx, sid)
		if err != nil {
			t.Fatal(err)
		}
		return detail
	}
	finish := func(id string, git *v1.GitOutcome, failure string) {
		t.Helper()
		next, err := svc.store.CommitRunBundle(ctx, worker.WorkerID, &v1.TaskCommitBundle{
			RunId: id, SessionId: sid, GitOutcome: git, ErrorMessage: failure,
		}, warmAffinityTTLms)
		if err != nil {
			t.Fatal(err)
		}
		svc.hub.CompleteRun(worker.WorkerID, id, next)
	}
	workspace := func(base string) *v1.WorkspaceSource {
		return &v1.WorkspaceSource{Kind: &v1.WorkspaceSource_Git{Git: &v1.GitWorkspace{
			RepoUrl: "repo", Ref: "main", BaseDiffPatch: base,
		}}}
	}
	submit := func(req *v1.SubmitTurnRequest) string {
		t.Helper()
		res, err := svc.SubmitTurn(ctx, connect.NewRequest(req))
		if err != nil {
			t.Fatal(err)
		}
		return res.Msg.RunId
	}
	queued := submit(&v1.SubmitTurnRequest{SessionId: sid, WorkspaceOverride: workspace(""), UserInput: questionWithImage("queued", 1)})
	finish(first.RunId, &v1.GitOutcome{HeadSha: "base", UncommittedDiffPatch: patch}, "")
	if got := dispatched(t, worker, queued).GetWorkspace().GetGit(); got.GetBaseDiffPatch() != patch || got.Ref != "main" {
		t.Fatalf("queued override lost the latest snapshot: %v", got)
	}
	finish(queued, nil, "Git conflict")
	compact := submit(&v1.SubmitTurnRequest{SessionId: sid, CompactContext: true})
	dispatched(t, worker, compact)
	finish(compact, nil, "")
	if session().LatestDiffPatch != patch {
		t.Fatal("failure or compaction cleared the saved snapshot")
	}

	_, err := svc.SubmitTurn(ctx, connect.NewRequest(&v1.SubmitTurnRequest{
		SessionId: sid, UserInput: questionWithImage("stale", 2), WorkspaceOverride: workspace("old"),
	}))
	if connect.CodeOf(err) != connect.CodeAborted || session().LatestDiffPatch != patch {
		t.Fatalf("stale base should conflict without losing the patch: %v", err)
	}
	inline := submit(&v1.SubmitTurnRequest{InlineDispatch: &v1.TaskDispatchBundle{
		SessionId: sid, HistoryMessages: session().Messages, UserInput: questionWithImage("inline", 3),
		Workspace: workspace(""),
	}})
	if dispatched(t, worker, inline).GetWorkspace().GetGit().GetBaseDiffPatch() != patch {
		t.Fatal("inline retry lost the snapshot")
	}
	stale := submit(&v1.SubmitTurnRequest{SessionId: sid, WorkspaceOverride: workspace(patch), UserInput: questionWithImage("old snapshot", 4)})
	read := submit(&v1.SubmitTurnRequest{SessionId: sid, WorkspaceOverride: workspace(""), UserInput: questionWithImage("read", 5)})
	finish(inline, &v1.GitOutcome{HeadSha: "base"}, "")
	if got := dispatched(t, worker, read).GetWorkspace().GetGit(); got == nil || got.BaseDiffPatch != "" || session().LatestDiffPatch != "" {
		t.Fatal("queued turn resurrected the reverted change")
	}
	rec, err := svc.store.GetRun(ctx, stale)
	if err != nil || rec.Status != v1.RunStatus_RUN_STATUS_FAILED || !strings.Contains(rec.ErrorMessage, "快照不一致") {
		t.Fatalf("stale queued base was not rejected: %v, %v", rec, err)
	}
	finish(read, nil, "")
	_, err = svc.SubmitTurn(ctx, connect.NewRequest(&v1.SubmitTurnRequest{InlineDispatch: &v1.TaskDispatchBundle{
		SessionId: sid, HistoryMessages: session().Messages, UserInput: questionWithImage("resend", 6),
		Workspace: workspace(patch),
	}}))
	if connect.CodeOf(err) != connect.CodeAborted || session().LatestDiffPatch != "" {
		t.Fatalf("cleared snapshot was imported again: %v", err)
	}
}

func TestGitCaptureContract(t *testing.T) {
	svc, worker := newQueueService(t)
	tunnel := NewWorkerTunnelService(svc.store, svc.bus, svc.hub)
	ctx := t.Context()
	const patch = "diff --git a/tracked.txt b/tracked.txt\n+edited\n"
	sid := ""
	turn := func(name string, verified bool, git *v1.GitOutcome, failure, wantPatch string, unconfirmed bool) {
		t.Helper()
		run := submitText(t, svc, sid, name)
		dispatched(t, worker, run.RunId)
		sid = run.SessionId
		commit := &v1.TaskCommitBundle{RunId: run.RunId, SessionId: sid, GitOutcome: git, ErrorMessage: failure}
		ev := &v1.RunEvent{Payload: &v1.RunEvent_RunCompleted{RunCompleted: &v1.RunCompleted{GitOutcome: git}}}
		if err := tunnel.checkGitCapture(ctx, verified, commit, ev); err != nil {
			t.Fatal(err)
		}
		if unconfirmed {
			if commit.GitOutcome != nil || ev.GetRunFailed().GetCode() != "GIT_CAPTURE_UNCONFIRMED" ||
				ev.GetRunFailed().GetMessage() != commit.ErrorMessage || !strings.Contains(commit.ErrorMessage, failure) {
				t.Fatalf("%s: missing capture error: %v, %v", name, commit, ev)
			}
		} else if commit.ErrorMessage != failure {
			t.Fatalf("%s: unexpected error %q", name, commit.ErrorMessage)
		}
		next, err := svc.store.CommitRunBundle(ctx, worker.WorkerID, commit, warmAffinityTTLms)
		if err != nil {
			t.Fatal(err)
		}
		svc.hub.CompleteRun(worker.WorkerID, run.RunId, next)
		detail, err := svc.store.GetSession(ctx, sid)
		if err != nil || detail.LatestDiffPatch != wantPatch {
			t.Fatalf("%s: persisted snapshot %q, %v", name, detail.GetLatestDiffPatch(), err)
		}
		rec, err := svc.store.GetRun(ctx, run.RunId)
		if err != nil || rec.ErrorMessage != commit.ErrorMessage || (rec.Status == v1.RunStatus_RUN_STATUS_FAILED) != (failure != "" || unconfirmed) {
			t.Fatalf("%s: run status %v, %v", name, rec, err)
		}
	}
	turn("legacy initial clean", false, &v1.GitOutcome{HeadSha: "base"}, "", "", false)
	if captured, err := svc.store.HasGitCapture(ctx, sid); err != nil || captured {
		t.Fatalf("unconfirmed empty patch treated as a capture: %v", err)
	}
	checkBase := func(repo, base, want string, conflict bool) {
		t.Helper()
		detail, err := svc.store.GetSession(ctx, sid)
		if err != nil {
			t.Fatal(err)
		}
		git := &v1.GitWorkspace{RepoUrl: repo, BaseDiffPatch: base}
		err = svc.resolveGitSnapshot(ctx, detail, git)
		if (conflict && connect.CodeOf(err) != connect.CodeAborted) || (!conflict && err != nil) || git.BaseDiffPatch != want {
			t.Fatalf("resolve base for %q: got %q, %v", repo, git.BaseDiffPatch, err)
		}
	}
	checkBase("repo", patch, patch, false)
	turn("legacy patch", false, &v1.GitOutcome{UncommittedDiffPatch: patch}, "", patch, false)
	detail, err := svc.store.GetSession(ctx, sid)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := svc.store.UpsertProject(ctx, &v1.Project{Id: detail.Summary.ProjectId, DefaultRepoUrl: "repo"}, nil); err != nil {
		t.Fatal(err)
	}
	checkBase("repo", "", patch, false)
	checkBase("unrelated", "", "", true)
	turn("scratch", true, nil, "", patch, false)
	turn("capture failure", true, nil, "Git 变更采集失败", patch, false)
	turn("legacy ambiguous", false, &v1.GitOutcome{HeadSha: "base", Pushed: true}, "", patch, true)
	turn("missing HEAD", true, &v1.GitOutcome{Pushed: true}, "", patch, true)
	turn("inconsistent", true, &v1.GitOutcome{HeadSha: "base", ChangedFiles: []string{"tracked.txt"}}, "model error", patch, true)
	turn("confirmed clean after model error", true, &v1.GitOutcome{HeadSha: "base"}, "model error", "", false)
	if captured, err := svc.store.HasGitCapture(ctx, sid); err != nil || !captured {
		t.Fatalf("clean snapshot not recorded: %v", err)
	}
	checkBase("repo", patch, patch, true)
	if err := svc.store.DeleteSession(ctx, sid); err != nil {
		t.Fatal(err)
	}
	if captured, err := svc.store.HasGitCapture(ctx, sid); err != nil || captured {
		t.Fatalf("orphaned capture marker: %v", err)
	}
}
