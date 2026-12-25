// harness-server maintains the shared directory of harness-control endpoints.
package main

import (
	"crypto/subtle"
	"database/sql"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"io"
	"log"
	"mime"
	"net"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"time"

	"github.com/google/uuid"
	"modernc.org/sqlite"
	sqlite3 "modernc.org/sqlite/lib"
)

var version = "dev"

type endpoint struct {
	ID      string `json:"id"`
	Name    string `json:"name"`
	BaseURL string `json:"baseURL"`
}

func openDirectory(dir string) (*sql.DB, error) {
	if err := os.MkdirAll(dir, 0700); err != nil {
		return nil, err
	}
	db, err := sql.Open("sqlite", filepath.Join(dir, "server.db"))
	if err != nil {
		return nil, err
	}
	db.SetMaxOpenConns(1)
	_, err = db.Exec(`PRAGMA busy_timeout = 5000;
 CREATE TABLE IF NOT EXISTS controls (
   id TEXT PRIMARY KEY NOT NULL,
   name TEXT NOT NULL,
   base_url TEXT NOT NULL UNIQUE
 )`)
	if err != nil {
		db.Close()
		return nil, err
	}
	return db, nil
}

func normalizeAddress(raw string) (string, error) {
	raw = strings.TrimSpace(raw)
	u, err := url.Parse(raw)
	if err != nil || (u.Scheme != "http" && u.Scheme != "https") || u.Hostname() == "" || u.User != nil || strings.ContainsAny(raw, "?#\\ \t\n\r") || strings.HasSuffix(u.Host, ":") {
		return "", errors.New("invalid control URL")
	}
	if p := u.Port(); p != "" {
		n, err := strconv.Atoi(p)
		if err != nil || n < 1 || n > 65535 {
			return "", errors.New("invalid port")
		}
	}
	u.Host = strings.ToLower(u.Host)
	return strings.TrimRight(u.String(), "/"), nil
}

func directoryHandler(db *sql.DB, token string) http.Handler {
	mux := http.NewServeMux()
	handle := func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Cache-Control", "no-store")
		if token != "" && subtle.ConstantTimeCompare([]byte(r.Header.Get("Authorization")), []byte("Bearer "+token)) != 1 {
			http.Error(w, "unauthorized", http.StatusUnauthorized)
			return
		}
		// This API is only used by native clients, not cross-origin web pages.
		if r.Header.Get("Origin") != "" {
			http.Error(w, "forbidden", 403)
			return
		}
		var value endpoint
		if r.Method == http.MethodPost || r.Method == http.MethodPut {
			media, _, _ := mime.ParseMediaType(r.Header.Get("Content-Type"))
			if media != "application/json" {
				http.Error(w, "expected JSON", 415)
				return
			}
			dec := json.NewDecoder(http.MaxBytesReader(w, r.Body, 16<<10))
			var input struct {
				Name    string `json:"name"`
				BaseURL string `json:"baseURL"`
			}
			dec.DisallowUnknownFields()
			if dec.Decode(&input) != nil || dec.Decode(new(any)) != io.EOF {
				http.Error(w, "invalid JSON", 400)
				return
			}
			address, err := normalizeAddress(input.BaseURL)
			if err != nil || len(address) > 4096 || len(input.Name) > 4096 {
				http.Error(w, "invalid control name or URL", 400)
				return
			}
			value.Name, value.BaseURL = strings.TrimSpace(input.Name), address
			if value.Name == "" {
				value.Name = address
			}
		}
		controls, err := apply(db, r, value)
		if err != nil {
			var se *sqlite.Error
			switch {
			case errors.Is(err, sql.ErrNoRows):
				http.Error(w, "control not found", 404)
			case errors.As(err, &se) && se.Code() == sqlite3.SQLITE_CONSTRAINT_UNIQUE:
				http.Error(w, "control URL already exists", 409)
			default:
				log.Printf("directory: %v", err)
				http.Error(w, "database error", 500)
			}
			return
		}
		w.Header().Set("Content-Type", "application/json")
		if r.Method == http.MethodPost {
			w.WriteHeader(http.StatusCreated)
		}
		json.NewEncoder(w).Encode(controls)
	}
	for _, pattern := range []string{"GET /api/v1/controls", "POST /api/v1/controls", "PUT /api/v1/controls/{id}", "DELETE /api/v1/controls/{id}"} {
		mux.HandleFunc(pattern, handle)
	}
	return mux
}

// Return the snapshot from the same transaction as the change. Clients never
// have to replace the whole shared directory or guess whether a write succeeded.
func apply(db *sql.DB, r *http.Request, value endpoint) ([]endpoint, error) {
	tx, err := db.BeginTx(r.Context(), nil)
	if err != nil {
		return nil, err
	}
	defer tx.Rollback()
	var result sql.Result
	switch r.Method {
	case http.MethodPost:
		result, err = tx.Exec(`INSERT INTO controls(id,name,base_url) VALUES(?,?,?)`, uuid.NewString(), value.Name, value.BaseURL)
	case http.MethodPut:
		result, err = tx.Exec(`UPDATE controls SET name=?,base_url=? WHERE id=?`, value.Name, value.BaseURL, r.PathValue("id"))
	case http.MethodDelete:
		result, err = tx.Exec(`DELETE FROM controls WHERE id=?`, r.PathValue("id"))
	}
	if err != nil {
		return nil, err
	}
	if result != nil {
		n, err := result.RowsAffected()
		if err != nil {
			return nil, err
		}
		if n == 0 {
			return nil, sql.ErrNoRows
		}
	}
	rows, err := tx.Query(`SELECT id,name,base_url FROM controls ORDER BY rowid`)
	if err != nil {
		return nil, err
	}
	defer rows.Close()
	controls := []endpoint{}
	for rows.Next() {
		var ep endpoint
		if err := rows.Scan(&ep.ID, &ep.Name, &ep.BaseURL); err != nil {
			return nil, err
		}
		controls = append(controls, ep)
	}
	if err := rows.Err(); err != nil {
		return nil, err
	}
	return controls, tx.Commit()
}

func main() {
	listen := flag.String("listen", "127.0.0.1:8090", "HTTP listen address")
	dir := flag.String("data-dir", "./data", "SQLite directory")
	show := flag.Bool("version", false, "print version")
	flag.Parse()
	if *show {
		fmt.Println(version)
		return
	}
	token := strings.TrimSpace(os.Getenv("HARNESS_SERVER_TOKEN"))
	host, _, err := net.SplitHostPort(*listen)
	if err != nil {
		log.Fatal(err)
	}
	if token == "" && !net.ParseIP(host).IsLoopback() && host != "localhost" {
		log.Fatal("set HARNESS_SERVER_TOKEN before listening outside loopback")
	}
	db, err := openDirectory(*dir)
	if err != nil {
		log.Fatal(err)
	}
	defer db.Close()
	srv := http.Server{Addr: *listen, Handler: directoryHandler(db, token), ReadTimeout: 10 * time.Second, WriteTimeout: 15 * time.Second, IdleTimeout: 60 * time.Second}
	log.Printf("harness-server %s listening on %s", version, *listen)
	log.Fatal(srv.ListenAndServe())
}
