package rpc

import (
	"context"
	"fmt"
	"net/http"
	"net/http/httptest"
	"testing"
	"time"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/crypto"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func TestChatGPTReasoningCatalog(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		fmt.Fprint(w, `{"models":[{"slug":"a","default_reasoning_level":"medium","supported_reasoning_levels":[{"effort":"medium"},{"effort":"ultra","description":"Deep"},{"effort":"ultra"},{}]},{"slug":"b","supported_reasoning_levels":[{"effort":"max"}]},{"slug":"hidden","visibility":"hide"}]}`)
	}))
	defer srv.Close()
	req, _ := http.NewRequest("GET", srv.URL, nil)
	models, _, err := fetchModelsPage(srv.Client(), req)
	if err != nil || len(models) != 2 || models[0].DefaultReasoningLevel != "medium" || len(models[0].SupportedReasoningLevels) != 2 || models[0].SupportedReasoningLevels[1].Description != "Deep" {
		t.Fatalf("%v %v", models, err)
	}
	m := &ChatGPTOAuthManager{}
	m.rememberReasoning("p", models)
	// "ultra" maps to "max"; model "a" does not list "max", so it falls back to the default.
	ep := &v1.ModelEndpoint{ProfileId: "p", Model: " a ", ReasoningLevel: "ultra"}
	m.validateModelOptions(context.Background(), ep)
	if ep.ReasoningLevel != "" {
		t.Fatal(ep)
	}
	ep.Model = "b"
	ep.ReasoningLevel = " Ultra "
	m.validateModelOptions(context.Background(), ep)
	if ep.ReasoningLevel != "max" {
		t.Fatalf("expected ultra to map to max, got %+v", ep)
	}
	ep.ReasoningLevel = "xhigh"
	m.validateModelOptions(context.Background(), ep)
	if ep.ReasoningLevel != "" {
		t.Fatal(ep)
	}
	ep.ReasoningEffort = v1.ReasoningEffort_REASONING_EFFORT_MINIMAL
	m.validateModelOptions(context.Background(), ep)
	if ep.ReasoningEffort != 0 {
		t.Fatal(ep)
	}
	// Unknown model or missing catalog metadata must preserve the configured reasoning level.
	ep.Model = "custom-model"
	ep.ReasoningLevel = "xhigh"
	m.validateModelOptions(context.Background(), ep)
	if ep.ReasoningLevel != "xhigh" {
		t.Fatalf("expected unlisted model to preserve reasoning level, got %+v", ep)
	}
	// Failed catalog fetch with no cache must also preserve the configured reasoning level.
	emptyMgr := &ChatGPTOAuthManager{}
	ep2 := &v1.ModelEndpoint{ProfileId: "uncached", BaseUrl: srv.URL, Model: "a", ReasoningLevel: "ultra"}
	emptyMgr.validateModelOptions(context.Background(), ep2)
	if ep2.ReasoningLevel != "max" {
		t.Fatalf("expected failed fetch to preserve reasoning level mapped from ultra to max, got %+v", ep2)
	}
}

func TestPriorityCatalog(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		fmt.Fprint(w, `{"models":[
			{"slug":"fast","service_tiers":[{"id":"fast"}],"supported_reasoning_levels":[{"effort":"max"}]},
			{"slug":"priority","service_tiers":["priority"]},
			{"slug":"legacy","additional_speed_tiers":["fast"]},
			{"slug":"standard","service_tiers":[{"id":"default"}]},
			{"slug":"empty","additional_speed_tiers":[]},
			{"slug":"unknown"}
		]}`)
	}))
	defer srv.Close()
	req, _ := http.NewRequest("GET", srv.URL, nil)
	models, _, err := fetchModelsPage(srv.Client(), req)
	if err != nil || len(models) != 6 {
		t.Fatalf("catalog: %v %v", models, err)
	}
	m := &ChatGPTOAuthManager{}
	m.rememberReasoning("p", models)
	for _, model := range models {
		denied := model.Id == "standard" || model.Id == "empty"
		if (model.SupportsPriority == nil) != (model.Id == "unknown") || model.GetSupportsPriority() != (!denied && model.Id != "unknown") {
			t.Fatalf("unexpected support: %v", model)
		}
		ep := &v1.ModelEndpoint{ProfileId: "p", Model: model.Id, Priority: true}
		if err := m.validateModelOptions(context.Background(), ep); (err != nil) != denied {
			t.Fatalf("%s with default reasoning: %v", model.Id, err)
		}
		ep.Priority = false
		if err := m.validateModelOptions(context.Background(), ep); err != nil || ep.Priority {
			t.Fatalf("%s default mode: %v", model.Id, err)
		}
	}
}

func TestChatGPTMainPriorityRouting(t *testing.T) {
	ctx := context.Background()
	dir := t.TempDir()
	st, err := store.OpenSQLite(dir + "/test.db")
	if err != nil {
		t.Fatal(err)
	}
	defer st.Close()
	vault, err := crypto.LoadOrInitVault(dir)
	if err != nil {
		t.Fatal(err)
	}
	p, err := st.UpsertModelProfile(ctx, &v1.ModelProfile{
		Id: "chat", Name: "ChatGPT", Kind: v1.ProviderKind_PROVIDER_KIND_CHATGPT, Model: "gpt-5",
		IsDefault: true, CompactionModel: "compact", SubagentLightModel: "light",
	}, nil)
	if err != nil {
		t.Fatal(err)
	}
	mgr := NewChatGPTOAuthManager(st, vault)
	if err := mgr.saveCredential(ctx, p.Id, &ChatGPTCredential{
		Subject: "test", ClientID: "client", AccessToken: "test", RefreshToken: "test",
		ExpiresAt: time.Now().Add(time.Hour).Unix(), Scopes: chatGPTScopes,
	}); err != nil {
		t.Fatal(err)
	}
	supported := true
	mgr.rememberReasoning(p.Id, []*v1.ProviderModel{{Id: p.Model, SupportsPriority: &supported,
		SupportedReasoningLevels: []*v1.SupportedReasoningLevel{{Effort: "max"}},
	}})
	svc := NewExecutionService(st, vault, nil, nil, "", mgr)
	for _, tc := range []struct {
		id                        string
		on, compact, resume, want bool
	}{
		{p.Id, false, false, false, false},
		{p.Id, true, false, false, true},
		{p.Id, true, false, true, true},
		{p.Id, true, true, false, false},
		{"deleted", true, false, false, false},
	} {
		r, err := svc.resolveModelRouting(ctx, &v1.SubmitTurnRequest{
			MainModelProfileId: tc.id, MainReasoningLevel: "max", MainPriority: tc.on,
			EvaluatorModelProfileId: p.Id, AuxiliaryModelProfileId: p.Id,
			CompactContext: tc.compact, ContinueRun: tc.resume,
		}, nil)
		if err != nil {
			t.Fatalf("case %+v: %v", tc, err)
		}
		if r.Main.Priority != tc.want || r.Main.ReasoningLevel != "max" {
			t.Fatalf("case %+v: got Priority=%t, effort=%q", tc, r.Main.Priority, r.Main.ReasoningLevel)
		}
		for _, ep := range []*v1.ModelEndpoint{r.Evaluator, r.Auxiliary, r.Lightweight, r.SubagentLight} {
			if ep == nil || ep.Priority {
				t.Fatalf("missing or priority background route: %q", ep.GetModel())
			}
		}
	}
}
