package scheduler

import (
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"testing"
)

func TestRefreshOnlyOnceForAssignedChatGPTProfile(t *testing.T) {
	h := NewHub("test", nil, nil)
	w := h.Register(&v1.WorkerHello{WorkerId: "w"})
	other := h.Register(&v1.WorkerHello{WorkerId: "other"})
	if !h.assignToWorkerLocked(w, &v1.TaskDispatchBundle{RunId: "run", Models: &v1.ModelRouting{Main: &v1.ModelEndpoint{ProfileId: "api"}, Auxiliary: &v1.ModelEndpoint{ProfileId: "chat", Kind: v1.ProviderKind_PROVIDER_KIND_CHATGPT}}}) {
		t.Fatal("assignment")
	}
	if other.ClaimRefresh("run", "chat") || w.ClaimRefresh("run", "api") || w.ClaimRefresh("other", "chat") || !w.ClaimRefresh("run", "chat") || w.ClaimRefresh("run", "chat") {
		t.Fatal("incorrect refresh scope")
	}
}
