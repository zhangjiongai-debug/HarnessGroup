package rpc

import (
	"connectrpc.com/connect"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"testing"
	"time"
)

func TestResolutionSurvivesFailedForwardAndRaisedReplay(t *testing.T) {
	ctx := t.Context()
	svc, w := newQueueService(t)
	a := submitText(t, svc, "", "question")
	dispatched(t, w, a.RunId)
	req := &v1.InterruptRequest{InterruptId: "approval", RunId: a.RunId, SessionId: a.SessionId}
	raised := &v1.RunEvent{RunId: a.RunId, SessionId: a.SessionId, Seq: 1, Payload: &v1.RunEvent_InterruptRaised{InterruptRaised: req}}
	save := func(n int, events ...*v1.RunEvent) {
		fresh, err := svc.store.AppendWorkerEvents(ctx, w.WorkerID, events)
		if err != nil || len(fresh) != n {
			t.Fatal(fresh, err)
		}
	}
	save(1, raised)
	svc.hub.Unregister(w, time.Second)
	res := &v1.InterruptResolution{InterruptId: "approval", RunId: a.RunId, Decision: v1.InterruptDecision_INTERRUPT_DECISION_ALLOW_ONCE}
	resolve := func(want connect.Code) {
		_, err := svc.ResolveInterrupt(ctx, connect.NewRequest(&v1.ResolveInterruptRequest{Resolution: res}))
		if (want == 0 && err != nil) || (want != 0 && connect.CodeOf(err) != want) {
			t.Fatal(want, err)
		}
	}
	res.RunId = "another"
	resolve(connect.CodeNotFound)
	res.RunId = a.RunId
	resolve(connect.CodeUnavailable)
	save(0, raised)
	if detail, err := svc.store.GetSession(ctx, a.SessionId); err != nil || len(detail.PendingInterrupts) != 1 {
		t.Fatal(err, detail)
	}
	if list, err := svc.store.PendingResolutions(ctx, w.WorkerID); err != nil || len(list) != 1 {
		t.Fatal(err, list)
	}
	w = svc.hub.Register(&v1.WorkerHello{WorkerId: w.WorkerID})
	res.Decision = v1.InterruptDecision_INTERRUPT_DECISION_DENY
	resolve(connect.CodeAlreadyExists)
	res.Decision = v1.InterruptDecision_INTERRUPT_DECISION_ALLOW_ONCE
	resolve(0)
	done := &v1.RunEvent{RunId: a.RunId, SessionId: a.SessionId, Seq: 2, Payload: &v1.RunEvent_InterruptResolved{InterruptResolved: res}}
	save(1, done)
	save(0, raised, done)
	resolve(connect.CodeNotFound)
	if list, err := svc.store.PendingResolutions(ctx, w.WorkerID); err != nil || len(list) != 0 {
		t.Fatal(err, list)
	}
}
