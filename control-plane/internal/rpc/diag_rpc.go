package rpc

import (
	"context"
	"net/http"
	"regexp"
	"strings"
	"time"

	"connectrpc.com/connect"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/diag"
)

// diagInterceptor records every ConnectRPC call handled by the control plane (procedure,
// duration, outcome) plus stream ends, so later analysis can see what clients and workers
// asked for and what failed. Request/response bodies and headers are never recorded;
// error text is redacted and truncated.
type diagInterceptor struct{}

// DiagInterceptor returns the diagnostic interceptor used when registering service handlers.
func DiagInterceptor() connect.Interceptor { return diagInterceptor{} }

var (
	secretKVRe = regexp.MustCompile(`(?i)(api[_-]?key|access[_-]?token|refresh[_-]?token|id[_-]?token|token|password|passwd|secret|authorization|cookie|credential|client[_-]?secret|private[_-]?key)([\"'\s]*[:=]\s*[\"']?)([^\s\"',;&}]+)`)
	bearerRe   = regexp.MustCompile(`(?i)bearer\s+[A-Za-z0-9._\-+/=]+`)
	skRe       = regexp.MustCompile(`\b(sk|ghp|gho|ghu|ghs|github_pat|xoxb|xoxp)-[A-Za-z0-9_\-]{6,}`)
	jwtRe      = regexp.MustCompile(`\beyJ[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{4,}`)
)

// RedactSecrets removes credential-looking substrings from free text before it is logged.
func RedactSecrets(s string) string {
	s = bearerRe.ReplaceAllString(s, "Bearer [REDACTED]")
	s = secretKVRe.ReplaceAllString(s, "${1}${2}[REDACTED]")
	s = skRe.ReplaceAllString(s, "[REDACTED]")
	s = jwtRe.ReplaceAllString(s, "[REDACTED_JWT]")
	return s
}

func diagErrFields(fields map[string]any, err error) {
	if err == nil {
		fields["ok"] = true
		return
	}
	fields["ok"] = false
	fields["error_code"] = connect.CodeOf(err).String()
	fields["error"] = truncDiag(RedactSecrets(err.Error()), 1000)
}

func (diagInterceptor) WrapUnary(next connect.UnaryFunc) connect.UnaryFunc {
	return func(ctx context.Context, req connect.AnyRequest) (connect.AnyResponse, error) {
		start := time.Now()
		resp, err := next(ctx, req)
		proc := req.Spec().Procedure
		if err == nil && diagQuietProcedure(proc) {
			return resp, err
		}
		fields := map[string]any{
			"procedure":   proc,
			"duration_ms": time.Since(start).Milliseconds(),
			"peer":        req.Peer().Addr,
			"protocol":    req.Peer().Protocol,
		}
		if ua := req.Header().Get("User-Agent"); ua != "" {
			fields["user_agent"] = truncDiag(ua, 160)
		}
		diagErrFields(fields, err)
		diag.Log("rpc_call", fields)
		return resp, err
	}
}

func diagQuietProcedure(proc string) bool {
	for _, suffix := range []string{"/GetSystemInfo", "/ListWorkers", "/GetControlUpdateStatus", "/ListSessions", "/ListProjects", "/CheckWorkerUpdates"} {
		if strings.HasSuffix(proc, suffix) {
			return true
		}
	}
	return false
}

func (diagInterceptor) WrapStreamingClient(next connect.StreamingClientFunc) connect.StreamingClientFunc {
	return next
}

type diagStreamConn struct {
	connect.StreamingHandlerConn
	recvErr error
	sendErr error
}

func (c *diagStreamConn) Receive(msg any) error {
	err := c.StreamingHandlerConn.Receive(msg)
	if err != nil {
		c.recvErr = err
	}
	return err
}

func (c *diagStreamConn) Send(msg any) error {
	err := c.StreamingHandlerConn.Send(msg)
	if err != nil {
		c.sendErr = err
	}
	return err
}

func (diagInterceptor) WrapStreamingHandler(next connect.StreamingHandlerFunc) connect.StreamingHandlerFunc {
	return func(ctx context.Context, conn connect.StreamingHandlerConn) error {
		start := time.Now()
		wrapped := &diagStreamConn{StreamingHandlerConn: conn}
		err := next(ctx, wrapped)
		fields := map[string]any{
			"procedure":   conn.Spec().Procedure,
			"duration_ms": time.Since(start).Milliseconds(),
			"peer":        conn.Peer().Addr,
		}
		diagErrFields(fields, err)
		if wrapped.recvErr != nil {
			fields["receive_end"] = truncDiag(RedactSecrets(wrapped.recvErr.Error()), 300)
		}
		if wrapped.sendErr != nil {
			fields["send_error"] = truncDiag(RedactSecrets(wrapped.sendErr.Error()), 300)
		}
		diag.Log("rpc_stream_end", fields)
		return err
	}
}

// diagHTTPMiddleware records /api/* HTTP endpoints with status and duration (no bodies/headers).
func diagHTTPMiddleware(next http.Handler) http.Handler {
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if !strings.HasPrefix(r.URL.Path, "/api/") {
			next.ServeHTTP(w, r)
			return
		}
		start := time.Now()
		rec := &diagStatusWriter{ResponseWriter: w, status: 200}
		next.ServeHTTP(rec, r)
		if rec.status < 400 && r.Method == http.MethodGet {
			return
		}
		diag.Log("http_request", map[string]any{
			"method":      r.Method,
			"path":        r.URL.Path,
			"status":      rec.status,
			"bytes":       rec.bytes,
			"duration_ms": time.Since(start).Milliseconds(),
			"peer":        r.RemoteAddr,
		})
	})
}

type diagStatusWriter struct {
	http.ResponseWriter
	status int
	bytes  int
}

func (w *diagStatusWriter) WriteHeader(code int) {
	w.status = code
	w.ResponseWriter.WriteHeader(code)
}

func (w *diagStatusWriter) Write(b []byte) (int, error) {
	n, err := w.ResponseWriter.Write(b)
	w.bytes += n
	return n, err
}

func (w *diagStatusWriter) Flush() {
	if f, ok := w.ResponseWriter.(http.Flusher); ok {
		f.Flush()
	}
}
