package rpc

import (
	"testing"

	"connectrpc.com/connect"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"google.golang.org/protobuf/proto"
)

func questionWithImage(id string, data byte) *v1.ChatMessage {
	return &v1.ChatMessage{Id: id, Blocks: []*v1.ContentBlock{
		{Kind: &v1.ContentBlock_Text{Text: "question"}},
		{Kind: &v1.ContentBlock_Image{Image: &v1.ImageRef{Filename: "image.png", MimeType: "image/png", InlineBytes: []byte{0, data}}}},
	}}
}

func TestSetupFailurePreservesInputAndRetry(t *testing.T) {
	for _, mode := range []string{"empty", "history", "legacy-worker", "inline"} {
		t.Run(mode, func(t *testing.T) {
			svc, w := newQueueService(t)
			ctx := t.Context()
			var sid string
			var history []*v1.ChatMessage
			switch mode {
			case "inline":
				history = []*v1.ChatMessage{{Id: "before", Role: "assistant"}}
			case "history", "legacy-worker":
				a := submitText(t, svc, "", "before")
				completeTurn(t, svc, w, dispatched(t, w, a.RunId))
				sid = a.SessionId
				detail, err := svc.store.GetSession(ctx, sid)
				if err != nil {
					t.Fatal(err)
				}
				history = detail.Messages
			}
			submit := func(id string, base []*v1.ChatMessage) *v1.TaskDispatchBundle {
				t.Helper()
				req := &v1.SubmitTurnRequest{SessionId: sid, UserInput: questionWithImage(id, 42)}
				if mode == "inline" {
					req = &v1.SubmitTurnRequest{InlineDispatch: &v1.TaskDispatchBundle{
						SessionId: sid, HistoryMessages: base, UserInput: req.UserInput,
					}}
				}
				res, err := svc.SubmitTurn(ctx, connect.NewRequest(req))
				if err != nil {
					t.Fatal(err)
				}
				sid = res.Msg.SessionId
				return dispatched(t, w, res.Msg.RunId)
			}
			first := submit("original", history)
			base := history
			for _, attempt := range []string{"original", "new-id"} {
				// A retry may send the original base or a refreshed session.
				msgs := first.HistoryMessages
				if mode != "legacy-worker" {
					msgs = append(msgs, first.UserInput)
				}
				next, err := svc.store.CommitRunBundle(ctx, w.WorkerID, &v1.TaskCommitBundle{
					RunId: first.RunId, SessionId: sid, ErrorMessage: "git checkout failed", FinalMessages: msgs,
				}, 0)
				if err != nil {
					t.Fatal(err)
				}
				svc.hub.CompleteRun(w.WorkerID, first.RunId, next)
				rec, err := svc.store.GetRun(ctx, first.RunId)
				if err != nil || rec.Status != v1.RunStatus_RUN_STATUS_FAILED || rec.ErrorMessage != "git checkout failed" {
					t.Fatalf("missing failure: %v %v", rec, err)
				}
				detail, err := svc.store.GetSession(ctx, sid)
				if err != nil || len(detail.Messages) != len(history)+1 || int(detail.Summary.MessageCount) != len(detail.Messages) ||
					!proto.Equal(detail.Messages[len(history)], first.UserInput) {
					t.Fatalf("lost input: %v %v", detail, err)
				}
				retry := submit(attempt, base)
				if len(retry.HistoryMessages) != len(history) || !proto.Equal(retry.UserInput, first.UserInput) ||
					retry.RunId == first.RunId {
					t.Fatalf("invalid retry: %v", retry)
				}
				first, base = retry, detail.Messages
			}
			completeTurn(t, svc, w, first)
			final, err := svc.store.GetSession(ctx, sid)
			if err != nil || len(final.Messages) != len(history)+2 || final.Messages[len(history)].Id != "original" {
				t.Fatalf("duplicate after retry: %v %v", final, err)
			}
			if mode == "inline" {
				_, err := svc.SubmitTurn(ctx, connect.NewRequest(&v1.SubmitTurnRequest{InlineDispatch: &v1.TaskDispatchBundle{
					SessionId: sid, HistoryMessages: history, UserInput: questionWithImage("late", 42),
				}}))
				if connect.CodeOf(err) != connect.CodeAborted {
					t.Fatalf("accepted stale inline history after success: %v", err)
				}
			}
		})
	}
}

func TestMissingProfileRetryAndChangedImage(t *testing.T) {
	svc, w := newQueueService(t)
	ctx := t.Context()
	sess, err := svc.store.CreateSession(ctx, "default", "missing profile")
	if err != nil {
		t.Fatal(err)
	}
	profiles, err := svc.store.ListModelProfiles(ctx)
	if err != nil {
		t.Fatal(err)
	}
	for _, profile := range profiles {
		if err := svc.store.DeleteModelProfile(ctx, profile.Id); err != nil {
			t.Fatal(err)
		}
	}
	sid := sess.Summary.Id
	for _, id := range []string{"first", "resend"} {
		_, err = svc.SubmitTurn(ctx, connect.NewRequest(&v1.SubmitTurnRequest{SessionId: sid, UserInput: questionWithImage(id, 1)}))
		if connect.CodeOf(err) != connect.CodeFailedPrecondition {
			t.Fatalf("missing model: %v", err)
		}
	}
	runs, err := svc.store.ListRuns(ctx, sid, 10)
	if err != nil || len(runs) != 2 || runs[0].ErrorMessage == "" || len(w.SendCh) != 0 {
		t.Fatalf("bad failed attempts: %v %v", runs, err)
	}
	if _, err := svc.store.UpsertModelProfile(ctx, &v1.ModelProfile{Id: "configured"}, nil); err != nil {
		t.Fatal(err)
	}
	res, err := svc.SubmitTurn(ctx, connect.NewRequest(&v1.SubmitTurnRequest{SessionId: sid, UserInput: questionWithImage("changed", 2)}))
	if err != nil {
		t.Fatal(err)
	}
	b := dispatched(t, w, res.Msg.RunId)
	if len(b.HistoryMessages) != 1 || b.HistoryMessages[0].Id != "first" || b.UserInput.Id != "changed" {
		t.Fatalf("changed attachment was merged or failed input duplicated: %v", b)
	}
	completeTurn(t, svc, w, b)
}

func TestQueuedRetryReusesOnlyUnansweredInput(t *testing.T) {
	svc, w := newQueueService(t)
	ctx := t.Context()
	a := submitText(t, svc, "", "A")
	first := dispatched(t, w, a.RunId)
	enqueue := func(id string) string {
		t.Helper()
		req := &v1.SubmitTurnRequest{SessionId: a.SessionId, UserInput: &v1.ChatMessage{Id: id, Blocks: first.UserInput.Blocks}}
		res, err := svc.SubmitTurn(ctx, connect.NewRequest(req))
		if err != nil || res.Msg.Status != v1.RunStatus_RUN_STATUS_QUEUED {
			t.Fatalf("enqueue: %v %v", res, err)
		}
		return res.Msg.RunId
	}
	b, c := enqueue("B"), enqueue("C")
	next, err := svc.store.CommitRunBundle(ctx, w.WorkerID, &v1.TaskCommitBundle{
		RunId: a.RunId, SessionId: a.SessionId, ErrorMessage: "setup failed",
	}, 0)
	if err != nil {
		t.Fatal(err)
	}
	svc.hub.CompleteRun(w.WorkerID, a.RunId, next)
	retry := dispatched(t, w, b)
	if len(retry.HistoryMessages) != 0 || !proto.Equal(first.UserInput, retry.UserInput) {
		t.Fatal("duplicate failed question in queued retry")
	}
	completeTurn(t, svc, w, retry)
	later := dispatched(t, w, c)
	if len(later.HistoryMessages) != 2 || later.UserInput.Id != "C" {
		t.Fatal("identical text after a reply must remain a separate question")
	}
	completeTurn(t, svc, w, later)
}
