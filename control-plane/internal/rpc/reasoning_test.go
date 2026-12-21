package rpc

import (
	"context"
	"fmt"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"net/http"
	"net/http/httptest"
	"testing"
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
	m.validateReasoning(context.Background(), ep)
	if ep.ReasoningLevel != "" {
		t.Fatal(ep)
	}
	ep.Model = "b"
	ep.ReasoningLevel = " Ultra "
	m.validateReasoning(context.Background(), ep)
	if ep.ReasoningLevel != "max" {
		t.Fatalf("expected ultra to map to max, got %+v", ep)
	}
	ep.ReasoningLevel = "xhigh"
	m.validateReasoning(context.Background(), ep)
	if ep.ReasoningLevel != "" {
		t.Fatal(ep)
	}
	ep.ReasoningEffort = v1.ReasoningEffort_REASONING_EFFORT_MINIMAL
	m.validateReasoning(context.Background(), ep)
	if ep.ReasoningEffort != 0 {
		t.Fatal(ep)
	}
	// Unknown model or missing catalog metadata must preserve the configured reasoning level.
	ep.Model = "custom-model"
	ep.ReasoningLevel = "xhigh"
	m.validateReasoning(context.Background(), ep)
	if ep.ReasoningLevel != "xhigh" {
		t.Fatalf("expected unlisted model to preserve reasoning level, got %+v", ep)
	}
	// Failed catalog fetch with no cache must also preserve the configured reasoning level.
	emptyMgr := &ChatGPTOAuthManager{}
	ep2 := &v1.ModelEndpoint{ProfileId: "uncached", BaseUrl: srv.URL, Model: "a", ReasoningLevel: "ultra"}
	emptyMgr.validateReasoning(context.Background(), ep2)
	if ep2.ReasoningLevel != "max" {
		t.Fatalf("expected failed fetch to preserve reasoning level mapped from ultra to max, got %+v", ep2)
	}
}
