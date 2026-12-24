package rpc

import (
	"bytes"
	"context"
	"encoding/json"
	"net/http/httptest"
	"path/filepath"
	"strings"
	"testing"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
)

func TestClientPosition(t *testing.T) {
	ctx := context.Background()
	path := filepath.Join(t.TempDir(), "control.db")
	open := func() *store.SQLiteStore {
		st, err := store.OpenSQLite(path)
		if err != nil {
			t.Fatal(err)
		}
		return st
	}
	st := open()
	defer func() { st.Close() }()
	create := func() string {
		d, err := st.CreateSession(ctx, "default", "test")
		if err != nil {
			t.Fatal(err)
		}
		return d.Summary.Id
	}
	a, b := create(), create()
	request := func(key string, p *store.ClientPosition, status int) *store.ClientPosition {
		t.Helper()
		data, _ := json.Marshal(map[string]any{"userKey": key, "position": p})
		w := httptest.NewRecorder()
		(&CatalogService{store: st}).clientPosition(w, httptest.NewRequest("POST", "/api/v1/client-position", bytes.NewReader(data)))
		if w.Code != status {
			t.Fatalf("got %d (%s), want %d", w.Code, w.Body, status)
		}
		if status != 200 {
			return nil
		}
		var res struct {
			Position *store.ClientPosition `json:"position"`
		}
		if err := json.Unmarshal(w.Body.Bytes(), &res); err != nil {
			t.Fatal(err)
		}
		return res.Position
	}
	alice, bob := strings.Repeat("a", 64), strings.Repeat("b", 64)
	request("", nil, 400)
	first := &store.ClientPosition{SessionID: a, ProjectID: "default", OpenedAtMS: 100}
	last := &store.ClientPosition{SessionID: b, ProjectID: "default", OpenedAtMS: 200}
	request(alice, first, 204)
	if request(bob, nil, 200) != nil {
		t.Fatal("unexpected position for new user")
	}
	request(bob, first, 204)
	request(alice, last, 204)
	request(alice, first, 409)
	request(alice, &store.ClientPosition{SessionID: a, ProjectID: "wrong", OpenedAtMS: 300}, 409)
	request(alice, &store.ClientPosition{SessionID: "unknown", ProjectID: "default", OpenedAtMS: 300}, 409)
	prefs := func(key, session string, p *store.ClientSessionPreferences, status int) *store.ClientSessionPreferences {
		t.Helper()
		data, _ := json.Marshal(map[string]any{"userKey": key, "sessionId": session, "preferences": p})
		w := httptest.NewRecorder()
		(&CatalogService{store: st}).clientSessionPreferences(w, httptest.NewRequest("POST", "/api/v1/client-session-preferences", bytes.NewReader(data)))
		if w.Code != status {
			t.Fatalf("got %d (%s), want %d", w.Code, w.Body, status)
		}
		if status != 200 {
			return nil
		}
		var res struct {
			Preferences *store.ClientSessionPreferences `json:"preferences"`
		}
		if err := json.Unmarshal(w.Body.Bytes(), &res); err != nil {
			t.Fatal(err)
		}
		return res.Preferences
	}
	saved := store.ClientSessionPreferences{ModelProfileID: "alpha", Priority: true, ReasoningEffort: "REASONING_EFFORT_HIGH", PermissionMode: "PERMISSION_MODE_AUTO_APPROVE", UpdatedAtMS: 200}
	prefs(alice, b, &saved, 204)
	older := store.ClientSessionPreferences{ModelProfileID: "beta", ReasoningEffort: "REASONING_EFFORT_UNSPECIFIED", UpdatedAtMS: 100}
	prefs(alice, b, &older, 409)
	prefs(alice, "missing", &saved, 409)
	if prefs(bob, b, nil, 200) != nil || prefs(alice, a, nil, 200) != nil {
		t.Fatal("settings leaked to another user or session")
	}
	prefs(alice, a, &older, 204)
	bad := saved
	bad.PermissionMode = "INVALID"
	prefs(bob, a, &bad, 400)
	st.Close()
	st = open()
	if got := prefs(alice, b, nil, 200); got == nil || *got != saved {
		t.Fatalf("after restart got %+v", got)
	}
	if got := prefs(alice, a, nil, 200); got == nil || *got != older {
		t.Fatalf("wrong second session: %+v", got)
	}
	saved.Priority = false
	saved.UpdatedAtMS++
	prefs(alice, b, &saved, 204)
	if got := prefs(alice, b, nil, 200); got == nil || *got != saved {
		t.Fatalf("turning Priority off changed other settings: %+v", got)
	}
	for user, want := range map[string]*store.ClientPosition{alice: last, bob: first} {
		if got := request(user, nil, 200); got == nil || *got != *want {
			t.Fatalf("after restart got %+v, want %+v", got, want)
		}
	}
	if err := st.DeleteSession(ctx, b); err != nil {
		t.Fatal(err)
	}
	if prefs(alice, b, nil, 200) != nil {
		t.Fatal("deleted session retained approval")
	}
	if request(alice, nil, 200) != nil {
		t.Fatal("deleted session still bookmarked")
	}
	if got := request(bob, nil, 200); got == nil || *got != *first {
		t.Fatal("deletion affected another user")
	}
}
