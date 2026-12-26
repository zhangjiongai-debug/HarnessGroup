package rpc

import (
	"encoding/json"
	"fmt"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/crypto"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

const workflowExample = `{"name":"map","phases":[{"name":"map","forEach":"args.rows","steps":[{"label":"a","prompt":"{{item}}"}]},{"name":"reduce","steps":[{"label":"b","prompt":"{{steps.a[1]}} {{phases.map}}"}]}],"output":"{{steps.b}} {{args.note}}"}`

func TestWorkflowValidation(t *testing.T) {
	_, keys, err := parseWorkflow(workflowExample)
	if err != nil {
		t.Fatal(err)
	}
	for _, change := range [][2]string{{"map", "../bad"}, {"args.rows", "steps.b"}, {"{{item}}", "{{steps.a}}"}, {"{{args.note}}", "{{item}}"}, {"{{steps.a[1]}}", "{{steps.a}}"}, {"{{phases.map}}", "{{phases.reduce}}"}, {"\"b\"", "\"a\""}, {"\"prompt\"", "\"maxTokens\":32001,\"prompt\""}, {"{{item}}", strings.Repeat("大", 100001)}} {
		if _, _, err := parseWorkflow(strings.Replace(workflowExample, change[0], change[1], 1)); err == nil {
			t.Error(change[0])
		}
	}
	for _, raw := range []string{`[]`, `{}`, `{"rows":[],"note":" "}`, `{"rows":123,"note":true}`, `{"rows":[],"note":null}`} {
		if _, err := workflowArgs([]byte(raw), keys); err == nil {
			t.Error(raw)
		}
	}
	if _, err := workflowRender("{{a}}{{a}}", func(string) (string, error) { return strings.Repeat("大", 50001), nil }); err == nil {
		t.Fatal("oversized render")
	}
	if got, err := workflowRender("{{a}}", func(string) (string, error) { return "{{b}}", nil }); err != nil || got != "{{b}}" {
		t.Fatal(got, err)
	}
	for _, s := range []string{`{"choices":[{"finish_reason":"length"}]}`, `{"stop_reason":"max_tokens"}`, `data: {"type":"response.incomplete"}`, `data: {"type":"message_delta","delta":{"stop_reason":"max_tokens"}}`, `data: {"choices":[{"delta":{"content":"partial"}}]}`} {
		if checkCompletionEnd([]byte(s)) == nil {
			t.Error(s)
		}
	}
}

func TestWorkflowParallelResume(t *testing.T) {
	var mu sync.Mutex
	active, peak, calls := 0, 0, 0
	first := true
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		var req struct {
			Messages []struct{ Content string }
			Tools    json.RawMessage
			Max      int `json:"max_tokens"`
		}
		if err := json.NewDecoder(r.Body).Decode(&req); err != nil || req.Tools != nil || req.Max != 4000 || len(req.Messages) != 2 {
			t.Error("bad request", err)
			return
		}
		prompt := req.Messages[1].Content
		mu.Lock()
		calls++
		active++
		peak = max(peak, active)
		finish := "stop"
		if first && prompt == "1" {
			first = false
			finish = "length"
		}
		mu.Unlock()
		defer func() { mu.Lock(); active--; mu.Unlock() }()
		if prompt == "0" {
			time.Sleep(50 * time.Millisecond)
		} else {
			time.Sleep(5 * time.Millisecond)
		}
		json.NewEncoder(w).Encode(map[string]any{"choices": []any{map[string]any{"message": map[string]string{"content": "out" + prompt}, "finish_reason": finish}}, "usage": map[string]int{"prompt_tokens": 7, "completion_tokens": 3}})
	}))
	defer server.Close()
	ctx := t.Context()
	dir := t.TempDir()
	vault, err := crypto.LoadOrInitVault(dir)
	if err != nil {
		t.Fatal(err)
	}
	open := func() *store.SQLiteStore {
		db, e := store.OpenSQLite(filepath.Join(dir, "workflow.db"))
		if e != nil {
			t.Fatal(e)
		}
		return db
	}
	db := open()
	key, _ := vault.Encrypt("mock")
	_, err = db.UpsertModelProfile(ctx, &v1.ModelProfile{Id: "m", Name: "m", Model: "mock", BaseUrl: server.URL + "/v1", Kind: v1.ProviderKind_PROVIDER_KIND_OPENAI_COMPATIBLE}, &key)
	if err != nil {
		t.Fatal(err)
	}
	svc := &ExecutionService{store: db, vault: vault, workflowSlots: make(chan struct{}, 6)}
	command := func(op string, q commandInput) (any, error) {
		return svc.command(ctx, boardCommand{Project: "default", Operation: op, Input: q})
	}
	if _, err := command("save_workflow", commandInput{Definition: workflowExample}); err != nil {
		t.Fatal(err)
	}
	_, err = command("Workflow", commandInput{Name: "map", Model: "m", Args: []byte(`{"rows":[0,1,2,3,4,5,6],"note":"ok"}`)})
	if err == nil || !strings.Contains(err.Error(), "截断") {
		t.Fatal(err)
	}
	_, id, _ := strings.Cut(err.Error(), "resume_from_run_id=")
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
	db = open()
	defer db.Close()
	if _, err := db.UpsertModelProfile(ctx, &v1.ModelProfile{Id: "m", Name: "m", Model: "mock", BaseUrl: server.URL + "/v1", Kind: v1.ProviderKind_PROVIDER_KIND_OPENAI_COMPATIBLE}, &key); err != nil {
		t.Fatal(err)
	}
	svc.store = db
	old, err := svc.workflowHistory(ctx, "default", id)
	if err != nil || len(old.Steps) != 6 || old.Status != "failed" || old.Input != 42 || old.Steps[0].Result != "out0" || old.Steps[1].Status != "failed" {
		t.Fatal(old, err)
	}
	if _, err = svc.workflowHistory(ctx, "other", id); err == nil {
		t.Fatal("project leak")
	}
	result, err := command("Workflow", commandInput{Resume: id})
	if err != nil {
		t.Fatal(err)
	}
	obj := result.(map[string]any)
	if obj["cached"] != 5 || obj["agents"] != 3 || !strings.HasPrefix(obj["result"].(string), "outout1 ### a[0]\nout0\n\n---\n\n### a[1]\nout1") || !strings.HasSuffix(obj["result"].(string), "out6 ok") {
		t.Fatal(obj)
	}
	mu.Lock()
	if peak < 2 || peak > 6 || calls != 9 {
		t.Error(peak, calls)
	}
	peak = 0
	mu.Unlock()
	serial := strings.Replace(workflowExample, "\"forEach\"", "\"parallel\":false,\"forEach\"", 1)
	if _, err = command("save_workflow", commandInput{Definition: serial}); err != nil {
		t.Fatal(err)
	}
	_, err = command("Workflow", commandInput{Name: "map", Model: "m", Args: []byte(`{"rows":[1,2],"note":"ok"}`)})
	if err != nil {
		t.Fatal(err)
	}
	_, err = command("Workflow", commandInput{Name: "map", Model: "m", Args: []byte(fmt.Sprintf(`{"rows":[%s0],"note":"ok"}`, strings.Repeat("0,", 200)))})
	if err == nil || !strings.Contains(err.Error(), "200") {
		t.Fatal(err)
	}
	mu.Lock()
	defer mu.Unlock()
	if peak != 1 || calls != 12 {
		t.Error(peak, calls)
	}
}
