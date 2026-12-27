package rpc

import (
	"context"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"strings"
	"testing"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/crypto"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

type vendorStub func(*http.Request) (int, string)

func (f vendorStub) RoundTrip(r *http.Request) (*http.Response, error) {
	status, body := f(r)
	return &http.Response{StatusCode: status, Body: io.NopCloser(strings.NewReader(body)), Header: http.Header{}}, nil
}

func TestBillingQueries(t *testing.T) {
	for _, tc := range []struct {
		vendor, body, want string
		status             int
	}{
		{"qwen", `{"Success":true,"Code":"200","Data":{"AvailableAmount":"1,234.56","Currency":"CNY"}}`, "1234.56", 200},
		{"qwen", `{"Success":true,"Data":{"AvailableAmount":0}}`, "0", 200},
		{"qwen", `{"Success":false,"Data":{"AvailableAmount":"0.00"}}`, "", 200},
		{"qwen", `{"Success":true,"Data":{"AvailableAmount":"1,2"}}`, "", 200},
		{"qwen", `{}`, "", 403},
		{"xai", `{"coreInvoice":{"prepaidCredits":{"val":"-1000"},"prepaidCreditsUsed":{"val":"-582"}}}`, "4.18", 200},
		{"xai", `{"coreInvoice":{"prepaidCreditsUsed":{"val":-1000}}}`, "0.00", 200},
		{"xai", `{"coreInvoice":{"prepaidCreditsUsed":{"val":-1001}}}`, "-0.01", 200},
		{"xai", `{"coreInvoice":{"prepaidCredits":{"val":"-1000"}}}`, "", 200},
		{"xai", `{}`, "", 401},
	} {
		keys := billingKeys{tc.vendor, "team-1", "independent-secret"}
		client := &http.Client{Transport: vendorStub(func(r *http.Request) (int, string) {
			if tc.vendor == "qwen" {
				q := r.URL.Query()
				if r.URL.Host != "business.aliyuncs.com" || q.Get("Action") != "QueryAccountBalance" || q.Get("Signature") == "" || q.Get("AccessKeyId") != keys.Account || strings.Contains(r.URL.String(), keys.Secret) || r.Header.Get("Authorization") != "" {
					t.Fatal("bad BSS request")
				}
			} else {
				if r.Header.Get("Authorization") != "Bearer "+keys.Secret || !strings.HasPrefix(r.URL.String(), xaiBilling+"team-1/") {
					t.Fatal("bad management request")
				}
				if strings.HasSuffix(r.URL.Path, "/prepaid/balance") {
					return 200, `{"total":{"val":"-1000"}}`
				}
				if !strings.HasSuffix(r.URL.Path, "/postpaid/invoice/preview") {
					t.Fatal("unexpected billing path")
				}
			}
			return tc.status, tc.body
		})}
		amount, ok := queryBilling(context.Background(), client, keys)
		if ok != (tc.want != "") || amount.Value != tc.want {
			t.Errorf("%+v got %+v", tc, amount)
		}
	}
}

func TestBillingLifecycle(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	dir := t.TempDir()
	st, err := store.OpenSQLite(filepath.Join(dir, "test.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer st.Close()
	srv, err := BuildControlServer(ctx, ServerConfig{DataDir: dir}, st)
	if err != nil {
		t.Fatal(err)
	}
	p, err := st.UpsertModelProfile(ctx, &v1.ModelProfile{Id: "m", BaseUrl: "https://api.x.ai/v1"}, nil)
	if err != nil {
		t.Fatal(err)
	}
	post := func(path, body string, status int, origin string) string {
		t.Helper()
		w := httptest.NewRecorder()
		r := httptest.NewRequest("POST", path, strings.NewReader(body))
		r.Host = "localhost"
		r.Header.Set("Origin", origin)
		srv.Handler.ServeHTTP(w, r)
		if w.Code != status || strings.Contains(w.Body.String(), "independent-secret") {
			t.Fatalf("unexpected response %d %s", w.Code, w.Body.String())
		}
		return w.Body.String()
	}
	for _, path := range []string{billingPath, balancePath, voicePath} {
		post(path, "{}", 403, "https://other.example")
	}
	post(balancePath, `{"profileId":"m"}`, 428, "")
	body := func(action, account string) string {
		return fmt.Sprintf(`{"profileId":"m","baseUrl":"https://api.x.ai/v1","action":"%s","keys":{"vendor":"xai","account":"%s","secret":"independent-secret"}}`, action, account)
	}
	post(billingPath, body("save", "../bad"), 400, "")
	post(billingPath, body("save", "team"), 200, "")
	p.Name = "renamed"
	if _, err = st.UpsertModelProfile(ctx, p, nil); err != nil {
		t.Fatal(err)
	}
	stored, err := st.GetModelProfile(ctx, p.Id)
	if err != nil || stored.EncryptedApiKey != "" || stored.EncryptedBilling == "" || strings.Contains(stored.EncryptedBilling, "independent-secret") {
		t.Fatal("billing was not isolated")
	}
	if !strings.Contains(post(billingPath, body("status", ""), 200, ""), `"configured":true`) {
		t.Fatal("missing saved keys")
	}
	post(billingPath, body("clear", ""), 200, "")
	post(balancePath, `{"profileId":"m"}`, 428, "")
	post(billingPath, body("save", "team"), 200, "")
	p.BaseUrl = "https://dashscope.aliyuncs.com/compatible-mode/v1"
	if _, err = st.UpsertModelProfile(ctx, p, nil); err != nil {
		t.Fatal(err)
	}
	post(balancePath, `{"profileId":"m"}`, 428, "")
	post(billingPath, body("save", "team"), 409, "")
	post(voicePath, `{"profileId":"m","audio":"dGVzdA=="}`, 400, "")
}

func TestVoiceRecognition(t *testing.T) {
	if balanceURL("https://dashscope.aliyuncs.com.fake.org") != "" || balanceURL("https://api.x.ai.fake.org") != "" {
		t.Fatal("lookalike")
	}
	for _, status := range []int{400, 401, 200} {
		calls := 0
		client := &http.Client{Transport: vendorStub(func(r *http.Request) (int, string) {
			calls++
			var body struct {
				Input struct{ Messages []json.RawMessage }
			}
			if json.NewDecoder(r.Body).Decode(&body) != nil || r.Header.Get("Authorization") != "Bearer model-key" {
				t.Fatal("invalid voice request")
			}
			msgs := body.Input.Messages
			if len(msgs) == 0 || !strings.Contains(string(msgs[len(msgs)-1]), "data:audio/wav;base64,") {
				t.Fatal("missing audio")
			}
			if calls == 1 {
				if len(msgs) != 6 || strings.Count(string(msgs[0]), "词") != 400 {
					t.Fatal("unbounded hints")
				}
				return status, `{"code":"BadContext"}`
			}
			if len(msgs) != 1 {
				t.Fatal("expected audio only")
			}
			return 200, `{"output":{"choices":[{"message":{"content":[{"text":"在 HarnessGroup 里"},{"text":"运行 Go tests。"}]}}]}}`
		})}
		text := recognizeWithDiag(context.Background(), client, "https://dashscope.aliyuncs.com/test", "model-key", voiceInput{Audio: []byte("wav"), Context: []string{strings.Repeat("词", 450), "a", "b", "c", "d", "e"}}, "", voiceProfileMeta{}).Text
		if status == 401 {
			if text != "" || calls != 1 {
				t.Fatal("retried auth error")
			}
		} else if text != "在 HarnessGroup 里运行 Go tests。" || calls != 2 {
			t.Fatalf("fallback failed: %q", text)
		}
	}
}

func TestProviderHandlersKeepCredentialsSeparate(t *testing.T) {
	ctx := context.Background()
	dir := t.TempDir()
	st, err := store.OpenSQLite(filepath.Join(dir, "test.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer st.Close()
	vault, err := crypto.LoadOrInitVault(dir)
	if err != nil {
		t.Fatal(err)
	}
	svc := NewCatalogService(st, vault, nil, nil)
	modelKey, err := vault.Encrypt("model-secret")
	if err != nil {
		t.Fatal(err)
	}
	_, err = st.UpsertModelProfile(ctx, &v1.ModelProfile{Id: "m", BaseUrl: "https://dashscope.aliyuncs.com/compatible-mode/v1"}, &modelKey)
	if err != nil {
		t.Fatal(err)
	}
	fail := false
	svc.providerClient.Transport = vendorStub(func(req *http.Request) (int, string) {
		if fail {
			return 403, `{"message":"model-secret independent-secret"}`
		}
		switch req.URL.Host {
		case "business.aliyuncs.com":
			if req.Header.Get("Authorization") != "" || req.URL.Query().Get("AccessKeyId") != "account" {
				t.Fatal("wrong billing credentials")
			}
			return 200, `{"Success":true,"Code":"200","Data":{"AvailableAmount":"0.00"}}`
		case "dashscope.aliyuncs.com":
			if req.URL.Path != "/api/v1/services/aigc/multimodal-generation/generation" || req.Header.Get("Authorization") != "Bearer model-secret" {
				t.Fatal("wrong ASR credentials")
			}
			return 200, `{"output":{"sentence":{"text":"检查 SwiftUI 界面"}}}`
		}
		t.Fatal("unexpected host")
		return 0, ""
	})
	call := func(handler http.HandlerFunc, body string, status int, want string) {
		t.Helper()
		w := httptest.NewRecorder()
		handler(w, httptest.NewRequest("POST", "/", strings.NewReader(body)))
		if w.Code != status || strings.TrimSpace(w.Body.String()) != want || w.Header().Get("Cache-Control") != "no-store" {
			t.Errorf("%d %s", w.Code, w.Body.String())
		}
	}
	call(svc.billingSettings, `{"profileId":"m","baseUrl":"https://dashscope.aliyuncs.com/compatible-mode/v1","action":"save","keys":{"vendor":"qwen","account":"account","secret":"independent-secret"}}`, 200, `{"configured":true}`)
	call(svc.providerBalance, `{"profileId":"m"}`, 200, `[{"currency":"CNY","value":"0.00"}]`)
	audio := append([]byte("RIFF0000WAVE"), make([]byte, 40)...)
	data, _ := json.Marshal(voiceInput{ProfileID: "m", Audio: audio, Context: []string{"SwiftUI"}})
	call(svc.transcribe, string(data), 200, `{"text":"检查 SwiftUI 界面"}`)
	fail = true
	call(svc.providerBalance, `{"profileId":"m"}`, 502, "")
	w := httptest.NewRecorder()
	svc.transcribe(w, httptest.NewRequest("POST", "/", strings.NewReader(string(data))))
	if w.Code != 502 || w.Header().Get("Cache-Control") != "no-store" || strings.Contains(w.Body.String(), "model-secret") || !strings.Contains(w.Body.String(), `"code":"qwen_error"`) {
		t.Errorf("unexpected transcribe 502: %d %s", w.Code, w.Body.String())
	}
}
