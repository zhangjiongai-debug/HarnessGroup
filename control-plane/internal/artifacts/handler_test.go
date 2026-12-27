package artifacts

import (
	"encoding/json"
	"errors"
	"io"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"strings"
	"testing"
	"testing/iotest"
	"time"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"google.golang.org/protobuf/proto"
)

func TestArtifactDelivery(t *testing.T) {
	ctx := t.Context()
	dir := t.TempDir()
	st, err := store.OpenSQLite(filepath.Join(dir, "test.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer st.Close()
	h, err := NewHandler(dir, st, nil)
	if err != nil {
		t.Fatal(err)
	}
	session, err := st.CreateSession(ctx, "default", "scratch")
	if err != nil {
		t.Fatal(err)
	}
	sid := session.Summary.Id
	turn, err := st.EnqueueTurn(ctx, &v1.RunRecord{RunId: "first", SessionId: sid}, &v1.SubmitTurnRequest{UserInput: &v1.ChatMessage{Id: "q"}}, "")
	if err != nil || turn == nil {
		t.Fatal(err)
	}
	tok := h.MintToken(sid, "first")
	request := func(method, path, body string, code int) string {
		t.Helper()
		w := httptest.NewRecorder()
		r := httptest.NewRequest(method, "/api/v1/artifacts"+path, strings.NewReader(body))
		r.Header.Set("Authorization", "Bearer "+tok)
		if code == 206 {
			r.Header.Set("Range", "bytes=2-4")
		}
		h.ServeHTTP(w, r)
		if w.Code != code {
			t.Fatalf("%s %s: %d %s", method, path, w.Code, w.Body)
		}
		return strings.TrimSpace(w.Body.String())
	}
	request("GET", "", "", 400)
	request("PUT", "/x?filename=../a", "", 400)
	h.maxSizeBytes = 8
	request("PUT", "/too-big", "123456789", 413)
	request("GET", "/too-big", "", 404)
	upload := func(id, body string) *v1.ArtifactMeta {
		t.Helper()
		var m v1.ArtifactMeta
		if err := json.Unmarshal([]byte(request("PUT", "/"+id+"?run_id=first&filename=outputs/a", body, 200)), &m); err != nil {
			t.Fatal(err)
		}
		return &m
	}
	a := upload("a", "abcdefgh")
	b := upload("b", "")
	request("PUT", "/a", "changed", http.StatusConflict)
	if got := request("GET", "/a", "", 206); got != "cde" {
		t.Fatal(got)
	}
	list := "?session_id=" + sid
	if got := request("GET", list, "", 200); got != "[]" {
		t.Fatal(got)
	}
	c := &v1.TaskCommitBundle{RunId: "first", SessionId: sid, Artifacts: []*v1.ArtifactMeta{a, b}}
	// A forged second receipt must roll back the first attachment too.
	saved := b.Sha256
	b.Sha256 = a.Sha256
	if _, err := st.CommitRunBundle(ctx, "worker", c, 0); !errors.Is(err, store.ErrInvalidArtifact) {
		t.Fatal(err)
	}
	if got := request("GET", list, "", 200); got != "[]" {
		t.Fatal(got)
	}
	b.Sha256 = saved
	if _, err := st.CommitRunBundle(ctx, "worker", c, 0); err != nil {
		t.Fatal(err)
	}
	for _, q := range []string{list, "?run_id=first"} {
		var items []*v1.ArtifactMeta
		if err := json.Unmarshal([]byte(request("GET", q, "", http.StatusOK)), &items); err != nil || len(items) != 2 || !proto.Equal(items[0], b) || !proto.Equal(items[1], a) {
			t.Fatal(items, err)
		}
	}
	if got := request("GET", "?run_id=first&session_id=other", "", 200); got != "[]" {
		t.Fatal(got)
	}
	h.ttl = -time.Second
	upload("expired", "bye")
	request("GET", "/expired", "", 410)
	if paths, err := st.DeleteExpiredArtifacts(ctx, a.ExpiresAtUnixMs+10000); err != nil || len(paths) != 3 {
		t.Fatal(paths, err)
	}
	if got := request("GET", list, "", 200); got != "[]" {
		t.Fatal(got)
	}
}

func TestRunQuotaInterruptionAndRetention(t *testing.T) {
	ctx := t.Context()
	dir := t.TempDir()
	st, err := store.OpenSQLite(filepath.Join(dir, "quota.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer st.Close()
	h, err := NewHandler(dir, st, nil)
	if err != nil {
		t.Fatal(err)
	}
	sess, err := st.CreateSession(ctx, "default", "test")
	if err != nil {
		t.Fatal(err)
	}
	sid := sess.Summary.Id
	if _, err := st.EnqueueTurn(ctx, &v1.RunRecord{RunId: "r", SessionId: sid}, &v1.SubmitTurnRequest{UserInput: &v1.ChatMessage{Id: "m"}}, ""); err != nil {
		t.Fatal(err)
	}
	if err := st.SetArtifactLimit(ctx, "r", 3); err != nil {
		t.Fatal(err)
	}
	if store.EffectiveArtifactLimit(0) != 512<<20 || store.EffectiveArtifactLimit(4<<30) != 2<<30 {
		t.Fatal("bad default or hard ceiling")
	}
	tok := h.MintToken(sid, "r")
	upload := func(body io.Reader, want int) *v1.ArtifactMeta {
		t.Helper()
		w := httptest.NewRecorder()
		r := httptest.NewRequest("PUT", "/api/v1/artifacts/file?run_id=r", body)
		r.Header.Set("Authorization", "Bearer "+tok)
		h.ServeHTTP(w, r)
		if w.Code != want {
			t.Fatal(w.Code, w.Body)
		}
		if want != 200 {
			return nil
		}
		var m v1.ArtifactMeta
		if err := json.Unmarshal(w.Body.Bytes(), &m); err != nil {
			t.Fatal(err)
		}
		return &m
	}
	upload(strings.NewReader("1234"), 413)
	upload(io.LimitReader(strings.NewReader("1234"), 4), 413)
	upload(io.MultiReader(strings.NewReader("1"), iotest.ErrReader(io.ErrUnexpectedEOF)), 500)
	if _, err := st.GetArtifact(ctx, "file"); !errors.Is(err, store.ErrNotFound) {
		t.Fatal("partial receipt")
	}
	m := upload(strings.NewReader("123"), 200)
	if !proto.Equal(m, upload(strings.NewReader("123"), 200)) {
		t.Fatal("retry changed receipt")
	}
	upload(strings.NewReader("321"), 409)
	if _, err := st.ExtendArtifact(ctx, "file", "r", m.ExpiresAtUnixMs); !errors.Is(err, store.ErrNotFound) {
		t.Fatal("extended before commit", err)
	}
	if _, err := st.CommitRunBundle(ctx, "w", &v1.TaskCommitBundle{RunId: "r", SessionId: sid, Artifacts: []*v1.ArtifactMeta{m}}, 0); err != nil {
		t.Fatal(err)
	}
	extended, err := st.ExtendArtifact(ctx, "file", "r", m.ExpiresAtUnixMs)
	if err != nil || extended.ExpiresAtUnixMs != m.ExpiresAtUnixMs+store.ArtifactTTL.Milliseconds() {
		t.Fatal(extended, err)
	}
	if paths, err := st.DeleteExpiredArtifacts(ctx, m.ExpiresAtUnixMs); err != nil || len(paths) != 0 {
		t.Fatal(paths, err)
	}
	if paths, err := st.DeleteExpiredArtifacts(ctx, extended.ExpiresAtUnixMs); err != nil || len(paths) != 1 {
		t.Fatal(paths, err)
	}
	if _, err := st.ExtendArtifact(ctx, "file", "r", extended.ExpiresAtUnixMs); !errors.Is(err, store.ErrNotFound) {
		t.Fatal("resurrected", err)
	}
}

func TestArtifactAuthEnforcement(t *testing.T) {
	ctx := t.Context()
	dir := t.TempDir()
	st, err := store.OpenSQLite(filepath.Join(dir, "auth.db"))
	if err != nil {
		t.Fatal(err)
	}
	defer st.Close()
	h, err := NewHandler(dir, st, nil)
	if err != nil {
		t.Fatal(err)
	}
	sess, err := st.CreateSession(ctx, "default", "auth")
	if err != nil {
		t.Fatal(err)
	}
	sid := sess.Summary.Id
	if _, err := st.EnqueueTurn(ctx, &v1.RunRecord{RunId: "run-a", SessionId: sid}, &v1.SubmitTurnRequest{UserInput: &v1.ChatMessage{Id: "m1"}}, ""); err != nil {
		t.Fatal(err)
	}

	// 1. Missing token on PUT -> 401
	w := httptest.NewRecorder()
	r := httptest.NewRequest("PUT", "/api/v1/artifacts/a1?run_id=run-a", strings.NewReader("hello"))
	h.ServeHTTP(w, r)
	if w.Code != http.StatusUnauthorized {
		t.Fatalf("missing token PUT: got %d, want 401", w.Code)
	}

	// 2. Forged/invalid token on PUT -> 401
	w = httptest.NewRecorder()
	r = httptest.NewRequest("PUT", "/api/v1/artifacts/a1?run_id=run-a", strings.NewReader("hello"))
	r.Header.Set("Authorization", "Bearer art-v1|"+sid+"|run-a|9999999999|deadbeef")
	h.ServeHTTP(w, r)
	if w.Code != http.StatusUnauthorized {
		t.Fatalf("forged token PUT: got %d, want 401", w.Code)
	}

	// 3. Valid token for run-a attempting PUT for run-b -> 403
	tokA := h.MintToken(sid, "run-a")
	w = httptest.NewRecorder()
	r = httptest.NewRequest("PUT", "/api/v1/artifacts/a1?run_id=run-b", strings.NewReader("hello"))
	r.Header.Set("Authorization", "Bearer "+tokA)
	h.ServeHTTP(w, r)
	if w.Code != http.StatusForbidden {
		t.Fatalf("cross-run PUT: got %d, want 403", w.Code)
	}

	// 4. Valid token for run-a succeeds on PUT
	w = httptest.NewRecorder()
	r = httptest.NewRequest("PUT", "/api/v1/artifacts/a1?run_id=run-a", strings.NewReader("hello"))
	r.Header.Set("Authorization", "Bearer "+tokA)
	h.ServeHTTP(w, r)
	if w.Code != http.StatusOK {
		t.Fatalf("valid token PUT: got %d, want 200", w.Code)
	}

	// 5. Cross-session GET list with token for other session -> 403
	tokOther := h.MintToken("other-session", "run-other")
	w = httptest.NewRecorder()
	r = httptest.NewRequest("GET", "/api/v1/artifacts?session_id="+sid, nil)
	r.Header.Set("Authorization", "Bearer "+tokOther)
	h.ServeHTTP(w, r)
	if w.Code != http.StatusForbidden {
		t.Fatalf("cross-session GET list: got %d, want 403", w.Code)
	}

	// 6. Cross-run GET download with token for other session -> 403
	w = httptest.NewRecorder()
	r = httptest.NewRequest("GET", "/api/v1/artifacts/a1", nil)
	r.Header.Set("Authorization", "Bearer "+tokOther)
	h.ServeHTTP(w, r)
	if w.Code != http.StatusForbidden {
		t.Fatalf("cross-run GET download: got %d, want 403", w.Code)
	}

	// 7. Non-loopback unauthenticated GET -> 401
	w = httptest.NewRecorder()
	r = httptest.NewRequest("GET", "/api/v1/artifacts/a1", nil)
	r.RemoteAddr = "198.51.100.2:44321"
	h.ServeHTTP(w, r)
	if w.Code != http.StatusUnauthorized {
		t.Fatalf("non-loopback unauth GET: got %d, want 401", w.Code)
	}

	// 8. Loopback unauthenticated GET (local desktop client) -> 200
	w = httptest.NewRecorder()
	r = httptest.NewRequest("GET", "/api/v1/artifacts/a1", nil)
	r.RemoteAddr = "127.0.0.1:51234"
	h.ServeHTTP(w, r)
	if w.Code != http.StatusOK {
		t.Fatalf("loopback unauth GET: got %d, want 200", w.Code)
	}
}
