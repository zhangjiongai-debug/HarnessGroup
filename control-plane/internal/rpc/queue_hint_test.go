package rpc

import (
	"context"
	"net/http/httptest"
	"strings"
	"testing"
	"time"

	"connectrpc.com/connect"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1/harnessv1connect"
)

func TestQueueHintAndAutomaticDispatch(t *testing.T) {
	svc, initial := newQueueService(t)
	svc.hub.Unregister(initial, 0)
	svc.runEventKeepalive = 30 * time.Millisecond
	_, handler := harnessv1connect.NewExecutionServiceHandler(svc)
	server := httptest.NewServer(handler)
	defer server.Close()
	ctx, cancel := context.WithTimeout(t.Context(), 5*time.Second)
	defer cancel()

	dropped := submitText(t, svc, "", "cancel")
	if _, err := svc.CancelRun(ctx, connect.NewRequest(&v1.CancelRunRequest{RunId: dropped.RunId})); err != nil {
		t.Fatal(err)
	}
	first := submitText(t, svc, "", "first")
	waiting := submitText(t, svc, "", "second")
	later := submitText(t, svc, waiting.SessionId, "same session")
	if waiting.Status != v1.RunStatus_RUN_STATUS_QUEUED || svc.hub.QueueDetail(later.RunId) != "" {
		t.Fatal("session queue should not get a worker warning")
	}

	client := harnessv1connect.NewExecutionServiceClient(server.Client(), server.URL)
	stream, err := client.SubscribeRunEvents(ctx, connect.NewRequest(&v1.SubscribeRunEventsRequest{RunId: waiting.RunId}))
	if err != nil {
		t.Fatal(err)
	}
	defer stream.Close()
	next := func() *v1.RunEvent {
		t.Helper()
		for stream.Receive() {
			if !isKeepaliveFrame(stream.Msg()) {
				return stream.Msg()
			}
		}
		t.Fatalf("expected event: %v", stream.Err())
		return nil
	}
	checkHint := func(reason string) {
		t.Helper()
		ev := next()
		change := ev.GetStatusChanged()
		if ev.Seq != 0 || ev.RunId != waiting.RunId || change.GetStatus() != v1.RunStatus_RUN_STATUS_QUEUED ||
			!strings.Contains(change.GetDetail(), reason) || !strings.Contains(change.GetDetail(), "自动执行") {
			t.Fatalf("want %s, got %v", reason, ev)
		}
	}
	checkHint("没有在线")
	worker := svc.hub.Register(&v1.WorkerHello{WorkerId: "online", MaxConcurrency: 1})
	task := dispatched(t, worker, first.RunId)
	checkHint("繁忙")
	if !stream.Receive() || !isKeepaliveFrame(stream.Msg()) {
		t.Fatal("unchanged hints should not repeat")
	}
	completeTurn(t, svc, worker, task)
	dispatched(t, worker, waiting.RunId)
	if detail := svc.hub.QueueDetail(waiting.RunId); detail != "" {
		t.Fatalf("stale queue hint %q", detail)
	}
	if history, err := svc.store.ListRunEventsAfter(ctx, waiting.RunId, 0); err != nil || len(history) != 0 {
		t.Fatalf("queue hint entered history: %v %v", history, err)
	}
	svc.bus.Publish(&v1.RunEvent{RunId: waiting.RunId, Seq: 1, Payload: &v1.RunEvent_StatusChanged{
		StatusChanged: &v1.RunStatusChanged{Status: v1.RunStatus_RUN_STATUS_MATERIALIZING},
	}})
	if ev := next(); ev.Seq != 1 || ev.GetStatusChanged().GetStatus() != v1.RunStatus_RUN_STATUS_MATERIALIZING {
		t.Fatalf("first worker event lost: %v", ev)
	}
	rec, err := svc.store.GetRun(ctx, dropped.RunId)
	if err != nil || rec.Status != v1.RunStatus_RUN_STATUS_CANCELLED || rec.WorkerId != "" {
		t.Fatalf("cancelled run changed: %v %v", rec, err)
	}
}

func TestQueueHintMatchesTarget(t *testing.T) {
	svc, _ := newQueueService(t)
	for _, tc := range []struct {
		target *v1.ComputeTarget
		want   string
	}{
		{&v1.ComputeTarget{Kind: &v1.ComputeTarget_WorkerId{WorkerId: "absent"}}, "指定工作节点离线"},
		{&v1.ComputeTarget{Kind: &v1.ComputeTarget_LabelSelector{LabelSelector: "os=other"}}, "没有匹配"},
	} {
		res, err := svc.SubmitTurn(t.Context(), connect.NewRequest(&v1.SubmitTurnRequest{
			Target: tc.target, UserInput: &v1.ChatMessage{Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: "test"}}}},
		}))
		if err != nil {
			t.Fatal(err)
		}
		if detail := svc.hub.QueueDetail(res.Msg.RunId); !strings.Contains(detail, tc.want) {
			t.Fatalf("want %s, got %q", tc.want, detail)
		}
	}
}
