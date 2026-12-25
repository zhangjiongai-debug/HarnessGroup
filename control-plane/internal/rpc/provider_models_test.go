package rpc_test

import (
	"context"
	"fmt"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"strings"
	"testing"

	"connectrpc.com/connect"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/rpc"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1/harnessv1connect"
)

func TestProviderModelCatalog(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	dir := t.TempDir()
	st, err := store.OpenSQLite(filepath.Join(dir, "catalog.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer st.Close()
	srv, err := rpc.BuildControlServer(ctx, rpc.ServerConfig{DataDir: dir}, st)
	if err != nil {
		t.Fatal(err)
	}
	cp := httptest.NewServer(srv.Handler)
	defer cp.Close()
	client := harnessv1connect.NewCatalogServiceClient(cp.Client(), cp.URL)
	secret := "test-key-only-in-control-plane"
	provider := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if r.Method != http.MethodGet {
			t.Errorf("unexpected method %s", r.Method)
		}
		switch r.URL.Path {
		case "/v1/models":
			if r.Header.Get("Authorization") != "Bearer "+secret || r.Header.Get("X-Test") != "value" || r.URL.RawQuery != "" {
				t.Error("saved key or custom header missing, or unexpected query")
			}
			fmt.Fprint(w, `{"data":[{"id":"m1","secret":"not-for-clients"},{"id":"m1"},"m2",{"name":"m3"}]}`)
		case "/anthropic/v1/models":
			if r.Header.Get("x-api-key") != "preview-key" || r.Header.Get("anthropic-version") == "" || r.Header.Get("Authorization") != "" || r.URL.Query().Get("limit") != "200" {
				t.Error("invalid preview request")
			}
			if r.URL.Query().Get("after_id") == "" {
				fmt.Fprint(w, `{"data":[{"id":"a","display_name":"Alpha"}],"has_more":true,"last_id":"a"}`)
			} else {
				fmt.Fprint(w, `{"data":[{"id":"a"},{"id":"b"}]}`)
			}
		case "/gemini/v1beta/models":
			if r.Header.Get("x-goog-api-key") != "gemini-key" || r.Header.Get("Authorization") != "" {
				t.Error("invalid gemini models auth header")
			}
			if r.URL.Query().Get("pageToken") == "" {
				fmt.Fprint(w, `{"models":[{"name":"models/gemini-2.5-pro","displayName":"Gemini 2.5 Pro"}],"nextPageToken":"p2"}`)
			} else {
				fmt.Fprint(w, `{"models":[{"name":"models/gemini-2.5-flash","displayName":"Gemini 2.5 Flash"}]}`)
			}
		case "/error/models":
			http.Error(w, secret, http.StatusUnauthorized)
		case "/redirect/models":
			http.Redirect(w, r, "/should-not-be-called", http.StatusFound)
		default:
			t.Errorf("unexpected path %s", r.URL.Path)
		}
	}))
	defer provider.Close()
	saved, err := client.UpsertModelProfile(ctx, connect.NewRequest(&v1.UpsertModelProfileRequest{
		Profile: &v1.ModelProfile{Name: "test", Kind: v1.ProviderKind_PROVIDER_KIND_OPENAI_RESPONSES, BaseUrl: provider.URL + "/v1/responses", ExtraHeaders: map[string]string{"X-Test": "value"}}, ApiKey: &secret,
	}))
	if err != nil {
		t.Fatal(err)
	}
	id := saved.Msg.Profile.Id
	result, err := client.ListProviderModels(ctx, connect.NewRequest(&v1.ListProviderModelsRequest{Source: &v1.ListProviderModelsRequest_ProfileId{ProfileId: id}}))
	if err != nil {
		t.Fatal(err)
	}
	if len(result.Msg.Models) != 3 || result.Msg.Models[1].Id != "m2" || strings.Contains(result.Msg.String(), secret) || strings.Contains(result.Msg.String(), "not-for-clients") {
		t.Fatal("invalid model filtering")
	}
	before, err := client.ListModelProfiles(ctx, connect.NewRequest(&v1.ListModelProfilesRequest{}))
	if err != nil {
		t.Fatal(err)
	}
	preview := func(base string) (*connect.Response[v1.ListProviderModelsResponse], error) {
		return client.ListProviderModels(ctx, connect.NewRequest(&v1.ListProviderModelsRequest{Source: &v1.ListProviderModelsRequest_Preview{Preview: &v1.ProviderPreview{BaseUrl: base, Kind: v1.ProviderKind_PROVIDER_KIND_ANTHROPIC, ApiKey: "preview-key"}}}))
	}
	result, err = preview(provider.URL + "/anthropic/v1/messages")
	if err != nil || len(result.Msg.Models) != 2 || result.Msg.Models[0].DisplayName != "Alpha" {
		t.Fatalf("unexpected pages: %v", err)
	}
	geminiRes, err := client.ListProviderModels(ctx, connect.NewRequest(&v1.ListProviderModelsRequest{Source: &v1.ListProviderModelsRequest_Preview{Preview: &v1.ProviderPreview{BaseUrl: provider.URL + "/gemini/v1beta/interactions", Kind: v1.ProviderKind_PROVIDER_KIND_GEMINI, ApiKey: "gemini-key"}}}))
	if err != nil || len(geminiRes.Msg.Models) != 2 || geminiRes.Msg.Models[0].Id != "gemini-2.5-pro" || geminiRes.Msg.Models[1].Id != "gemini-2.5-flash" {
		t.Fatalf("unexpected gemini models: %+v err=%v", geminiRes, err)
	}
	profiles, err := client.ListModelProfiles(ctx, connect.NewRequest(&v1.ListModelProfilesRequest{}))
	if err != nil || len(profiles.Msg.Profiles) != len(before.Msg.Profiles) {
		t.Fatal("preview persisted")
	}
	for _, path := range []string{"/error/models", "/redirect/models"} {
		if _, err := preview(provider.URL + path); err == nil || strings.Contains(err.Error(), secret) {
			t.Fatalf("wrong error handling at %s", path)
		}
	}
	saved.Msg.Profile.BaseUrl = "https://different.example/v1"
	if _, err := client.UpsertModelProfile(ctx, connect.NewRequest(&v1.UpsertModelProfileRequest{Profile: saved.Msg.Profile})); connect.CodeOf(err) != connect.CodeInvalidArgument {
		t.Fatal("stored key reused on a different origin")
	}
}
