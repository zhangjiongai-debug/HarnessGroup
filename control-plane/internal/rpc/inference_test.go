package rpc

import (
	"connectrpc.com/connect"
	"encoding/json"
	"fmt"
	hcrypto "github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/crypto"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"net/http"
	"net/http/httptest"
	"testing"
)

func TestInferenceUsesSavedSettingsAndRequiresText(t *testing.T) {
	for _, tc := range []struct {
		kind       v1.ProviderKind
		path, body string
		ok         bool
	}{
		{v1.ProviderKind_PROVIDER_KIND_OPENAI_COMPATIBLE, "/v1/chat/completions", `{"choices":[{"message":{"content":"OK"}}]}`, true},
		{v1.ProviderKind_PROVIDER_KIND_ANTHROPIC, "/v1/messages", `{"content":[{"text":"OK"}]}`, true},
		{v1.ProviderKind_PROVIDER_KIND_OPENAI_RESPONSES, "/v1/responses", `{"output":[{"content":[{"text":"OK"}]}]}`, true},
		{v1.ProviderKind_PROVIDER_KIND_CHATGPT, "/v1/responses", "data: {\"type\":\"response.output_text.delta\",\"delta\":\"OK\"}\n\ndata: {\"type\":\"response.completed\"}\n", true},
		{v1.ProviderKind_PROVIDER_KIND_OPENAI_COMPATIBLE, "/v1/chat/completions", `{"data":[{"id":"a"}]}`, false},
	} {
		server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
			var body map[string]any
			if json.NewDecoder(r.Body).Decode(&body) != nil || r.Method != "POST" || r.URL.Path != tc.path || body["model"] != "a" || r.Header.Get("X-Tenant") != "demo" {
				t.Errorf("bad request %v %v", r.URL, body)
			}
			if tc.kind != v1.ProviderKind_PROVIDER_KIND_CHATGPT && body["temperature"] != 0.3 {
				t.Error("temperature missing")
			}
			fmt.Fprint(w, tc.body)
		}))
		temp := 0.3
		err := probeInference(t.Context(), server.Client(), &v1.ModelEndpoint{BaseUrl: server.URL + "/v1", Kind: tc.kind, Model: "a", Temperature: &temp, ExtraHeaders: map[string]string{"X-Tenant": "demo"}})
		server.Close()
		if (err == nil) != tc.ok {
			t.Fatalf("%v: %v", tc, err)
		}
	}
}

func TestAuxiliaryRoutingAndArchiveLookup(t *testing.T) {
	dir := t.TempDir()
	st, err := store.OpenSQLite(dir + "/db")
	if err != nil {
		t.Fatal(err)
	}
	defer st.Close()
	vault, err := hcrypto.LoadOrInitVault(dir)
	if err != nil {
		t.Fatal(err)
	}
	ctx := t.Context()
	for _, id := range []string{"main", "aux", "judge"} {
		if _, err = st.UpsertModelProfile(ctx, &v1.ModelProfile{Id: id, Name: id, Model: id, ReasoningEffort: v1.ReasoningEffort_REASONING_EFFORT_LOW, BaseUrl: "http://localhost"}, nil); err != nil {
			t.Fatal(err)
		}
	}
	s := ExecutionService{store: st, vault: vault}
	req := &v1.SubmitTurnRequest{MainModelProfileId: "main", AuxiliaryModelProfileId: "aux", EvaluatorModelProfileId: "judge"}
	models, err := s.resolveModelRouting(ctx, req, nil)
	if err != nil || models.GetAuxiliary().GetModel() != "aux" || models.GetLightweight().GetModel() != "aux" || models.GetEvaluator().GetModel() != "judge" {
		t.Fatalf("routing %v %v", models, err)
	}
	for _, level := range []v1.ReasoningEffort{v1.ReasoningEffort_REASONING_EFFORT_HIGH, v1.ReasoningEffort_REASONING_EFFORT_UNSPECIFIED} {
		req.MainReasoningEffort = &level
		models, err = s.resolveModelRouting(ctx, req, nil)
		if err != nil || models.Main.ReasoningEffort != level || models.Auxiliary.ReasoningEffort != v1.ReasoningEffort_REASONING_EFFORT_LOW {
			t.Fatalf("per-turn reasoning override %v %v", models, err)
		}
	}
	req.MainReasoningEffort = nil
	models, err = s.resolveModelRouting(ctx, req, nil)
	if err != nil || models.Main.ReasoningEffort != v1.ReasoningEffort_REASONING_EFFORT_LOW {
		t.Fatal("shared model was changed")
	}
	req.AuxiliaryModelProfileId = "missing"
	models, err = s.resolveModelRouting(ctx, req, nil)
	if err != nil || models.Auxiliary != nil || models.Main.Model != "main" {
		t.Fatal("fallback")
	}
	session, err := st.CreateSession(ctx, "default", "archive")
	if err != nil {
		t.Fatal(err)
	}
	sid := session.Summary.Id
	_, err = st.EnqueueTurn(ctx, &v1.RunRecord{RunId: "r", SessionId: sid, Status: v1.RunStatus_RUN_STATUS_QUEUED}, &v1.SubmitTurnRequest{UserInput: &v1.ChatMessage{Id: "original"}}, "")
	if err != nil {
		t.Fatal(err)
	}
	_, err = st.CommitRunBundle(ctx, "worker", &v1.TaskCommitBundle{RunId: "r", SessionId: sid, FinalMessages: []*v1.ChatMessage{{Id: "summary"}}, ArchiveDelta: []*v1.ChatMessage{{Id: "original"}}, GoalReviews: []string{"met"}}, 0)
	if err != nil {
		t.Fatal(err)
	}
	c := CatalogService{store: st}
	q := connect.NewRequest(&v1.GetSessionRequest{SessionId: sid})
	res, err := c.GetSession(ctx, q)
	if err != nil || len(res.Msg.Session.Archive) != 0 || len(res.Msg.Session.GoalReviews) != 1 {
		t.Fatal(err)
	}
	pos := uint32(1)
	q.Msg.ArchivePosition = &pos
	res, err = c.GetSession(ctx, q)
	if err != nil || len(res.Msg.Session.Archive) != 1 || res.Msg.Session.Archive[0].Id != "original" {
		t.Fatal(err)
	}
	pos = 2
	if _, err = c.GetSession(ctx, q); connect.CodeOf(err) != connect.CodeOutOfRange {
		t.Fatal(err)
	}
}
