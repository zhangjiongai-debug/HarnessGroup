package rpc

import (
	"encoding/json"
	"strings"
	"testing"

	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func TestBatch5LeadReceipt(t *testing.T) {
	b := board{}
	for i := 0; i < 10; i++ {
		b.mail("a", "lead", "same")
	}
	b.mail("lead", "a", "private")
	page, dirty := b.leadPage("one", "a", false)
	if !dirty || len(page) != 8 {
		t.Fatal(page)
	}
	raw, _ := json.Marshal(b)
	var restored board
	if err := json.Unmarshal(raw, &restored); err != nil {
		t.Fatal(err)
	}
	retry, _ := restored.leadPage("one", "b", false)
	if len(retry) != 8 {
		t.Fatal(retry)
	}
	if _, changed := restored.leadPage("one", "a", true); changed {
		t.Fatal("late ACK")
	}
	restored.leadPage("one", "b", true)
	if page, _ = restored.leadPage("one", "c", false); len(page) != 2 {
		t.Fatal(page)
	}
	restored.leadPage("one", "c", true)
	if page, _ = restored.leadPage("one", "d", false); len(page) != 0 || page == nil {
		t.Fatal(page)
	}
	restored.mail("a", "lead", "same")
	if page, _ = restored.leadPage("one", "e", false); len(page) != 1 {
		t.Fatal(page)
	}
	if page, _ = restored.leadPage("two", "f", false); len(page) != 8 {
		t.Fatal(page)
	}
	encoded, _ := json.Marshal(page)
	if strings.Contains(string(encoded), "Receipt") || strings.Contains(string(encoded), "leadCursors") {
		t.Fatal(string(encoded))
	}
}

func TestBatch5WorkflowKeyAndTemperature(t *testing.T) {
	t.Setenv("HG_CACHE_22", "1")
	temp := 0.0
	ep := &v1.ModelEndpoint{ProfileId: "p", Model: "model", BaseUrl: "https://example.org/v1/responses", Temperature: &temp, ExtraHeaders: map[string]string{"X-Tenant": "a", "Authorization": "secret"}}
	key := func() string {
		k, err := workflowStepKey(ep, "l", "p", 500)
		if err != nil || len(k) != 64 {
			t.Fatal(err, k)
		}
		return k
	}
	before := key()
	ep.BaseUrl = "https://example.org/v1"
	ep.ExtraHeaders = map[string]string{"x-tenant": "a", "Authorization": "new", "X-Harness-Internal": "secret"}
	if key() != before {
		t.Fatal("equivalent URL or credentials changed key")
	}
	ep.ExtraHeaders["x-tenant"] = "b"
	if key() == before {
		t.Fatal("route reuse")
	}
	before = key()
	temp = 0.5
	if key() == before {
		t.Fatal("temperature reuse")
	}
	for _, k := range []v1.ProviderKind{v1.ProviderKind_PROVIDER_KIND_GEMINI, v1.ProviderKind_PROVIDER_KIND_OPENAI_COMPATIBLE, v1.ProviderKind_PROVIDER_KIND_ANTHROPIC, v1.ProviderKind_PROVIDER_KIND_OPENAI_RESPONSES, v1.ProviderKind_PROVIDER_KIND_CHATGPT} {
		ep.Kind = k
		_, body, err := textRequest(ep, "s", "p", 500, true)
		if err != nil {
			t.Fatal(err)
		}
		if k == v1.ProviderKind_PROVIDER_KIND_GEMINI {
			body = body["generation_config"].(map[string]any)
			if body["max_output_tokens"] != 500 {
				t.Fatal(body)
			}
		}
		if k == v1.ProviderKind_PROVIDER_KIND_CHATGPT {
			if body["temperature"] != nil {
				t.Fatal(body)
			}
			continue
		}
		if body["temperature"] != temp {
			t.Fatal(k, body)
		}
	}
	t.Setenv("HG_CACHE_22", "0")
	ep.Kind = v1.ProviderKind_PROVIDER_KIND_OPENAI_RESPONSES
	_, body, _ := textRequest(ep, "s", "p", 1, true)
	if body["temperature"] != nil {
		t.Fatal(body)
	}
}

func TestBatch5PlanBundle(t *testing.T) {
	t.Setenv("HG_CACHE_66_PLAN", "1")
	off := false
	b := &v1.TaskDispatchBundle{Policy: &v1.ExecutionPolicy{PlanMode: true, ToolFeatures: &v1.ToolFeaturePolicy{SubagentEnabled: &off}}, AcpAgents: []*v1.AcpAgentSpec{{}}, McpServers: []*v1.McpServerSpec{{Name: "test", Transport: &v1.McpServerSpec_Stdio{}}}}
	filterDispatchTools(b, false)
	if len(b.AcpAgents) != 0 || len(b.McpServers) != 1 || b.McpServers[0].Transport != nil {
		t.Fatal("credentials in plan bundle")
	}
	b.Policy.ToolFeatures.McpEnabled = &off
	filterDispatchTools(b, false)
	if len(b.McpServers) != 0 {
		t.Fatal("disabled MCP advertised")
	}
}
