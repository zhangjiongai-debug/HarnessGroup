package scheduler

import (
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/bus"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"testing"
	"time"
)

func TestQuicTicketInteropAndStableFallback(t *testing.T) {
	h := NewHub("test", nil, bus.NewEventBus())
	for _, id := range []string{"z", "a", "m"} {
		h.Register(&v1.WorkerHello{WorkerId: id, Labels: map[string]string{"quic_token": "batch1-test-key", "quic_addrs": "localhost:123", "quic_cert_sha256": "abc"}})
	}
	for i := 0; i < 100; i++ {
		direct := h.ResolveQuicDirect(t.Context(), "", "")
		if direct == nil || direct.WorkerID != "a" {
			t.Fatal("unstable fallback")
		}
		if !direct.IssueTicket("s", "browser", time.Unix(1000, 0)) || direct.Token != "7b22776f726b65725f6964223a2261222c2273657373696f6e5f6964223a2273222c226361706162696c697479223a2262726f77736572222c22657870697265735f6174223a313036307d.00b50e30476fc3ae1a14b61b254907eb6b102bf97f171cb145645d818586fe80" {
			t.Fatal("ticket mismatch")
		}
	}
	for _, info := range h.ListQuicWorkers() {
		if info.Token != "" || info.IssueTicket("s", "pty", time.Now()) {
			t.Fatal("credentials leaked in worker list")
		}
	}
}
