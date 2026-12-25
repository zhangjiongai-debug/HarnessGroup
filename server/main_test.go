package main

import (
	"encoding/json"
	"net/http/httptest"
	"strings"
	"testing"
)

func TestDirectory(t *testing.T) {
	dir := t.TempDir()
	db, err := openDirectory(dir)
	if err != nil {
		t.Fatal(err)
	}
	handler := directoryHandler(db)
	const path = "/api/v1/controls"
	request := func(method, suffix, body string, status int) []endpoint {
		t.Helper()
		req := httptest.NewRequest(method, path+suffix, strings.NewReader(body))
		req.Header.Set("Content-Type", "application/json")
		w := httptest.NewRecorder()
		handler.ServeHTTP(w, req)
		if w.Code != status {
			t.Fatalf("%s %s: got %d %s, want %d", method, suffix, w.Code, w.Body.String(), status)
		}
		if status >= 400 {
			return nil
		}
		var list []endpoint
		if err := json.Unmarshal(w.Body.Bytes(), &list); err != nil || list == nil {
			t.Fatalf("expected JSON array, got %s", w.Body.String())
		}
		return list
	}
	for _, body := range []string{`{}`, `{"baseURL":"file:///tmp/test"}`, `{"baseURL":"http://u:p@host"}`, `{"baseURL":"http://host?x=1"}`, `{"baseURL":"http://host:99999"}`, `{"baseURL":"http://host"} {}`} {
		request("POST", "", body, 400)
	}
	const first = `{"baseURL":"http://HOST:8080/","name":" A "}`
	list := request("POST", "", first, 201)
	if len(list) != 1 || list[0].Name != "A" || list[0].BaseURL != "http://host:8080" || list[0].ID == "" {
		t.Fatal(list)
	}
	id := list[0].ID
	request("POST", "", `{"baseURL":"http://host:8080"}`, 409)
	list = request("POST", "", `{"baseURL":"https://b/control/"}`, 201)
	if len(list) != 2 || list[1].Name != "https://b/control" {
		t.Fatal(list)
	}
	request("PUT", "/"+list[1].ID, first, 409)
	request("DELETE", "/"+list[1].ID, "", 200)
	request("PUT", "/missing", first, 404)
	request("PUT", "/"+id, `{"baseURL":"https://new","name":"B"}`, 200)
	if err = db.Close(); err != nil {
		t.Fatal(err)
	}
	db, err = openDirectory(dir)
	if err != nil {
		t.Fatal(err)
	}
	defer db.Close()
	handler = directoryHandler(db)
	list = request("GET", "", "", 200)
	if len(list) != 1 || list[0] != (endpoint{id, "B", "https://new"}) {
		t.Fatal(list)
	}
	if len(request("DELETE", "/"+id, "", 200)) != 0 {
		t.Fatal("last entry was not removed")
	}
	request("DELETE", "/"+id, "", 404)
	if len(request("GET", "", "", 200)) != 0 {
		t.Fatal("unexpected default")
	}
}
