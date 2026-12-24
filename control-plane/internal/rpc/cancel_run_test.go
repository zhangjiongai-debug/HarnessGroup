package rpc

import (
	"testing"
	"time"

	"connectrpc.com/connect"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func TestCancelRunFallsBackWhenWorkerUnreachable(t *testing.T) {
	svc, worker := newQueueService(t)
	ctx := t.Context()

	a := submitText(t, svc, "", "A")
	dispatched(t, worker, a.RunId)

	// Move run to FINALIZING (e.g. RunCompleted received, RunCommit stuck/oversized).
	if _, err := svc.store.UpdateRunStatus(ctx, a.RunId, v1.RunStatus_RUN_STATUS_FINALIZING, worker.WorkerID, "finalizing", 0); err != nil {
		t.Fatal(err)
	}

	// Disconnect worker with a grace window so the run remains non-terminal while unreachable.
	svc.hub.Unregister(worker, time.Minute)

	resp, err := svc.CancelRun(ctx, connect.NewRequest(&v1.CancelRunRequest{RunId: a.RunId}))
	if err != nil {
		t.Fatalf("CancelRun failed for unreachable worker: %v", err)
	}
	if !resp.Msg.Ok {
		t.Fatal("expected Ok=true")
	}

	rec, err := svc.store.GetRun(ctx, a.RunId)
	if err != nil {
		t.Fatal(err)
	}
	if rec.Status != v1.RunStatus_RUN_STATUS_CANCELLED {
		t.Fatalf("want RUN_STATUS_CANCELLED, got %v", rec.Status)
	}

	detail, err := svc.store.GetSession(ctx, a.SessionId)
	if err != nil {
		t.Fatal(err)
	}
	if detail.Summary.ActiveRunId != "" {
		t.Fatalf("expected ActiveRunId to be cleared, got %q", detail.Summary.ActiveRunId)
	}
}
