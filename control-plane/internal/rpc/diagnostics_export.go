package rpc

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"os"
	"strings"
	"sync"
	"time"

	"github.com/google/uuid"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/diag"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/scheduler"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/updater"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

const (
	diagnosticsExportPath     = "/api/v1/diagnostics/export"
	defaultDiagMaxBytes       = 1 << 20 // 1 MiB per source
	maxDiagMaxBytes           = 4 << 20 // 4 MiB per source
	maxDiagTailReadBytes      = 16 << 20
	workerDiagFetchTimeout    = 12 * time.Second
	maxDiagWorkersPerExport   = 4
	maxDiagActivityLogEntries = 200
)

type diagnosticsExportRequest struct {
	SessionID         string `json:"session_id,omitempty"`
	IncludeWorkerLogs *bool  `json:"include_worker_logs,omitempty"`
	MaxBytesPerSource int    `json:"max_bytes_per_source,omitempty"`
}

type diagnosticsRunSnapshot struct {
	RunID            string `json:"run_id"`
	WorkerID         string `json:"worker_id,omitempty"`
	Status           string `json:"status"`
	ErrorMessage     string `json:"error_message,omitempty"`
	StartedAtUnixMs  int64  `json:"started_at_unix_ms,omitempty"`
	FinishedAtUnixMs int64  `json:"finished_at_unix_ms,omitempty"`
	LatestSeq        uint64 `json:"latest_seq,omitempty"`
	PauseReason      string `json:"pause_reason,omitempty"`
	PauseDetail      string `json:"pause_detail,omitempty"`
}

type diagnosticsActivitySnapshot struct {
	ID            string `json:"id,omitempty"`
	RunID         string `json:"run_id,omitempty"`
	Category      string `json:"category,omitempty"`
	Title         string `json:"title,omitempty"`
	Detail        string `json:"detail,omitempty"`
	Status        string `json:"status,omitempty"`
	CreatedUnixMs int64  `json:"created_at_unix_ms,omitempty"`
}

type diagnosticsSessionSnapshot struct {
	SessionID       string                        `json:"session_id"`
	ProjectID       string                        `json:"project_id,omitempty"`
	Title           string                        `json:"title,omitempty"`
	CreatedAtUnixMs int64                         `json:"created_at_unix_ms,omitempty"`
	UpdatedAtUnixMs int64                         `json:"updated_at_unix_ms,omitempty"`
	ActiveRunID     string                        `json:"active_run_id,omitempty"`
	LastRunStatus   string                        `json:"last_run_status,omitempty"`
	Runs            []diagnosticsRunSnapshot      `json:"runs,omitempty"`
	ActivityLogs    []diagnosticsActivitySnapshot `json:"activity_logs,omitempty"`
}

type diagnosticsControlLogBundle struct {
	LogPath    string `json:"log_path,omitempty"`
	LineCount  int    `json:"line_count"`
	Truncated  bool   `json:"truncated,omitempty"`
	Jsonl      string `json:"jsonl"`
	ReadError  string `json:"read_error,omitempty"`
}

type diagnosticsWorkerLogBundle struct {
	WorkerID               string `json:"worker_id"`
	Hostname               string `json:"hostname,omitempty"`
	OS                     string `json:"os,omitempty"`
	Arch                   string `json:"arch,omitempty"`
	Status                 string `json:"status"` // ok, offline, unsupported, error
	Error                  string `json:"error,omitempty"`
	DiagnosticsLogPath     string `json:"diagnostics_log_path,omitempty"`
	DiagnosticsLineCount   int    `json:"diagnostics_line_count"`
	DiagnosticsTruncated   bool   `json:"diagnostics_truncated,omitempty"`
	DiagnosticsJsonl       string `json:"diagnostics_jsonl,omitempty"`
	RuntimeLogLineCount    int    `json:"runtime_log_line_count"`
	RuntimeLogTruncated    bool   `json:"runtime_log_truncated,omitempty"`
	RuntimeLog             string `json:"runtime_log,omitempty"`
}

type diagnosticsExportResponse struct {
	ExportedAtUnixMs int64                        `json:"exported_at_unix_ms"`
	InstanceID       string                       `json:"instance_id"`
	ControlVersion   string                       `json:"control_version"`
	Session          *diagnosticsSessionSnapshot  `json:"session,omitempty"`
	WindowSinceMs    int64                        `json:"window_since_unix_ms"`
	WindowUntilMs    int64                        `json:"window_until_unix_ms"`
	ControlPlane     diagnosticsControlLogBundle  `json:"control_plane"`
	Workers          []diagnosticsWorkerLogBundle `json:"workers"`
	Warnings         []string                     `json:"warnings,omitempty"`
}

type workerRelayDiagnosticsPayload struct {
	WorkerID             string `json:"worker_id,omitempty"`
	DiagnosticsLogPath   string `json:"diagnostics_log_path,omitempty"`
	DiagnosticsLineCount int    `json:"diagnostics_line_count"`
	DiagnosticsTruncated bool   `json:"diagnostics_truncated,omitempty"`
	DiagnosticsJsonl     string `json:"diagnostics_jsonl,omitempty"`
	RuntimeLogLineCount  int    `json:"runtime_log_line_count"`
	RuntimeLogTruncated  bool   `json:"runtime_log_truncated,omitempty"`
	RuntimeLog           string `json:"runtime_log,omitempty"`
}

func (s *CatalogService) diagnosticsExport(w http.ResponseWriter, r *http.Request) {
	if r.Method != http.MethodPost {
		http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
		return
	}
	var req diagnosticsExportRequest
	if r.Body != nil {
		defer r.Body.Close()
		dec := json.NewDecoder(io.LimitReader(r.Body, 1<<20))
		if err := dec.Decode(&req); err != nil && !errors.Is(err, io.EOF) {
			writeJSONError(w, http.StatusBadRequest, "invalid_argument", "无效的诊断导出参数: "+err.Error())
			return
		}
	}

	includeWorkers := true
	if req.IncludeWorkerLogs != nil {
		includeWorkers = *req.IncludeWorkerLogs
	}
	maxBytes := req.MaxBytesPerSource
	if maxBytes <= 0 {
		maxBytes = defaultDiagMaxBytes
	}
	if maxBytes > maxDiagMaxBytes {
		maxBytes = maxDiagMaxBytes
	}

	ctx := r.Context()
	nowMs := time.Now().UnixMilli()
	var warnings []string

	sessionID := strings.TrimSpace(req.SessionID)
	var sessionDetail *v1.SessionDetail
	var runs []*v1.RunRecord

	if sessionID == "" {
		sessions, err := s.store.ListSessions(ctx, "")
		if err != nil {
			writeJSONError(w, http.StatusInternalServerError, "internal", "查询最近会话失败: "+err.Error())
			return
		}
		if len(sessions) > 0 && sessions[0] != nil {
			sessionID = sessions[0].GetId()
		} else {
			warnings = append(warnings, "未找到历史会话，仅导出最近 15 分钟的控制端与在线工作端日志")
		}
	}

	if sessionID != "" {
		detail, err := s.store.GetSession(ctx, sessionID)
		if err != nil {
			if strings.TrimSpace(req.SessionID) != "" {
				writeJSONError(w, http.StatusNotFound, "not_found", "未找到指定会话: "+err.Error())
				return
			}
			warnings = append(warnings, "读取会话详情失败: "+err.Error())
		} else {
			sessionDetail = detail
		}
		if rlist, err := s.store.ListRuns(ctx, sessionID, 50); err == nil {
			runs = rlist
		} else {
			warnings = append(warnings, "读取会话执行记录失败: "+err.Error())
		}
	}

	windowSinceMs, windowUntilMs := computeDiagnosticsWindow(sessionDetail, runs, nowMs)
	runIDs := make([]string, 0, len(runs))
	runIDSet := make(map[string]struct{}, len(runs))
	for _, run := range runs {
		if rid := strings.TrimSpace(run.GetRunId()); rid != "" {
			runIDs = append(runIDs, rid)
			runIDSet[rid] = struct{}{}
		}
	}

	var sessionSnap *diagnosticsSessionSnapshot
	if sessionDetail != nil && sessionDetail.Summary != nil {
		sum := sessionDetail.Summary
		snap := &diagnosticsSessionSnapshot{
			SessionID:       sum.GetId(),
			ProjectID:       sum.GetProjectId(),
			Title:           sum.GetTitle(),
			CreatedAtUnixMs: sum.GetCreatedAtUnixMs(),
			UpdatedAtUnixMs: sum.GetUpdatedAtUnixMs(),
			ActiveRunID:     sum.GetActiveRunId(),
			LastRunStatus:   sum.GetLastRunStatus().String(),
		}
		for _, run := range runs {
			snap.Runs = append(snap.Runs, diagnosticsRunSnapshot{
				RunID:            run.GetRunId(),
				WorkerID:         run.GetWorkerId(),
				Status:           run.GetStatus().String(),
				ErrorMessage:     run.GetErrorMessage(),
				StartedAtUnixMs:  run.GetStartedAtUnixMs(),
				FinishedAtUnixMs: run.GetFinishedAtUnixMs(),
				LatestSeq:        run.GetLatestSeq(),
				PauseReason:      run.GetPauseReason().String(),
				PauseDetail:      run.GetPauseDetail(),
			})
		}
		logs := sessionDetail.GetActivityLogs()
		if len(logs) > maxDiagActivityLogEntries {
			logs = logs[len(logs)-maxDiagActivityLogEntries:]
		}
		for _, al := range logs {
			snap.ActivityLogs = append(snap.ActivityLogs, diagnosticsActivitySnapshot{
				ID:            al.GetId(),
				RunID:         al.GetRunId(),
				Category:      al.GetCategory().String(),
				Title:         al.GetSummary(),
				Detail:        al.GetDetail(),
				Status:        al.GetSource(),
				CreatedUnixMs: al.GetCreatedAtUnixMs(),
			})
		}
		sessionSnap = snap
	}

	controlBundle := readControlDiagnosticsBundle(diag.Path(), sessionID, runIDSet, windowSinceMs, windowUntilMs, maxBytes)

	workers := make([]diagnosticsWorkerLogBundle, 0)
	if includeWorkers && s.hub != nil {
		workerInfos := s.hub.ListRelayWorkers()
		infoByID := make(map[string]scheduler.RelayWorkerInfo, len(workerInfos))
		for _, info := range workerInfos {
			infoByID[info.WorkerID] = info
		}

		targetWorkerIDs := collectTargetWorkerIDs(ctx, s.hub, sessionID, runs, workerInfos)
		if len(targetWorkerIDs) == 0 {
			warnings = append(warnings, "当前没有关联或在线的工作端节点，无法拉取工作端日志")
		} else {
			workers = make([]diagnosticsWorkerLogBundle, len(targetWorkerIDs))
			var wg sync.WaitGroup
			for i, wid := range targetWorkerIDs {
				wg.Add(1)
				go func(idx int, workerID string) {
					defer wg.Done()
					info := infoByID[workerID]
					workers[idx] = fetchWorkerDiagnosticsViaRelay(
						ctx,
						s.hub,
						workerID,
						info,
						sessionID,
						runIDs,
						windowSinceMs,
						windowUntilMs,
						maxBytes,
					)
				}(i, wid)
			}
			wg.Wait()
			for _, wb := range workers {
				if wb.Status != "ok" && wb.Error != "" {
					warnings = append(warnings, fmt.Sprintf("工作端 %s 日志拉取未完成（%s）: %s", wb.WorkerID, wb.Status, wb.Error))
				}
			}
		}
	}

	instanceID := ""
	if s.hub != nil {
		instanceID = s.hub.InstanceID()
	}

	resp := diagnosticsExportResponse{
		ExportedAtUnixMs: nowMs,
		InstanceID:       instanceID,
		ControlVersion:   updater.Version,
		Session:          sessionSnap,
		WindowSinceMs:    windowSinceMs,
		WindowUntilMs:    windowUntilMs,
		ControlPlane:     controlBundle,
		Workers:          workers,
		Warnings:         warnings,
	}

	w.Header().Set("Content-Type", "application/json")
	w.Header().Set("Cache-Control", "no-store")
	_ = json.NewEncoder(w).Encode(resp)
}

func computeDiagnosticsWindow(detail *v1.SessionDetail, runs []*v1.RunRecord, nowMs int64) (int64, int64) {
	const (
		defaultLookbackMs = 15 * 60 * 1000
		padMs             = 2 * 60 * 1000
		maxWindowSpanMs   = 2 * 60 * 60 * 1000
	)
	if len(runs) > 0 {
		// runs are sorted by started_at_ms DESC; anchor around the most recent run.
		latest := runs[0]
		since := latest.GetStartedAtUnixMs()
		until := latest.GetFinishedAtUnixMs()
		if until <= 0 {
			until = nowMs
		}
		if since <= 0 {
			since = until - defaultLookbackMs
		}
		since -= padMs
		until += padMs
		if until > nowMs {
			until = nowMs
		}
		if until-since > maxWindowSpanMs {
			since = until - maxWindowSpanMs
		}
		if since < 0 {
			since = 0
		}
		return since, until
	}
	if detail != nil && detail.Summary != nil {
		updated := detail.Summary.GetUpdatedAtUnixMs()
		if updated > 0 {
			until := updated + padMs
			if until > nowMs {
				until = nowMs
			}
			since := updated - defaultLookbackMs
			if since < 0 {
				since = 0
			}
			return since, until
		}
	}
	since := nowMs - defaultLookbackMs
	if since < 0 {
		since = 0
	}
	return since, nowMs
}

func collectTargetWorkerIDs(
	ctx context.Context,
	hub *scheduler.Hub,
	sessionID string,
	runs []*v1.RunRecord,
	onlineWorkers []scheduler.RelayWorkerInfo,
) []string {
	seen := make(map[string]struct{})
	out := make([]string, 0, maxDiagWorkersPerExport)
	add := func(wid string) {
		wid = strings.TrimSpace(wid)
		if wid == "" || len(out) >= maxDiagWorkersPerExport {
			return
		}
		if _, exists := seen[wid]; exists {
			return
		}
		seen[wid] = struct{}{}
		out = append(out, wid)
	}
	for _, run := range runs {
		add(run.GetWorkerId())
	}
	if len(out) == 0 && hub != nil {
		if resolved := hub.ResolveRelayWorker(ctx, sessionID, ""); resolved != "" {
			add(resolved)
		}
		for _, w := range onlineWorkers {
			if w.RelayReady {
				add(w.WorkerID)
			}
		}
	}
	return out
}

func readControlDiagnosticsBundle(
	logPath string,
	sessionID string,
	runIDSet map[string]struct{},
	sinceMs int64,
	untilMs int64,
	maxBytes int,
) diagnosticsControlLogBundle {
	bundle := diagnosticsControlLogBundle{LogPath: logPath}
	if strings.TrimSpace(logPath) == "" {
		bundle.ReadError = "控制端诊断日志未启用"
		return bundle
	}
	f, err := os.Open(logPath)
	if err != nil {
		if errors.Is(err, os.ErrNotExist) {
			bundle.ReadError = "控制端诊断日志文件尚未生成"
			return bundle
		}
		bundle.ReadError = err.Error()
		return bundle
	}
	defer f.Close()

	if st, err := f.Stat(); err == nil && st.Size() > maxDiagTailReadBytes {
		if _, err := f.Seek(st.Size()-maxDiagTailReadBytes, io.SeekStart); err == nil {
			// Skip the partial first line after seeking into the middle of the file.
			r := bufio.NewReaderSize(f, 64*1024)
			_, _ = r.ReadBytes('\n')
			lines, truncated := filterJSONLLines(r, sessionID, runIDSet, sinceMs, untilMs, maxBytes)
			bundle.LineCount = len(lines)
			bundle.Truncated = truncated || true
			bundle.Jsonl = strings.Join(lines, "\n")
			if len(lines) > 0 {
				bundle.Jsonl += "\n"
			}
			return bundle
		}
	}

	r := bufio.NewReaderSize(f, 64*1024)
	lines, truncated := filterJSONLLines(r, sessionID, runIDSet, sinceMs, untilMs, maxBytes)
	bundle.LineCount = len(lines)
	bundle.Truncated = truncated
	bundle.Jsonl = strings.Join(lines, "\n")
	if len(lines) > 0 {
		bundle.Jsonl += "\n"
	}
	return bundle
}

type diagLineProbe struct {
	SessionID string `json:"session_id"`
	RunID     string `json:"run_id"`
	TsUnixMs  int64  `json:"ts_unix_ms"`
}

func filterJSONLLines(
	r *bufio.Reader,
	sessionID string,
	runIDSet map[string]struct{},
	sinceMs int64,
	untilMs int64,
	maxBytes int,
) ([]string, bool) {
	var matched []string
	totalBytes := 0
	truncated := false

	for {
		raw, err := r.ReadString('\n')
		if len(raw) > 0 {
			line := strings.TrimRight(raw, "\r\n")
			if line != "" && matchesDiagnosticsLine(line, sessionID, runIDSet, sinceMs, untilMs) {
				matched = append(matched, line)
				totalBytes += len(line) + 1
				for totalBytes > maxBytes && len(matched) > 1 {
					totalBytes -= len(matched[0]) + 1
					matched = matched[1:]
					truncated = true
				}
			}
		}
		if err != nil {
			break
		}
	}
	return matched, truncated
}

func matchesDiagnosticsLine(line, sessionID string, runIDSet map[string]struct{}, sinceMs, untilMs int64) bool {
	var probe diagLineProbe
	if err := json.Unmarshal([]byte(line), &probe); err != nil {
		return false
	}
	if sessionID != "" && probe.SessionID == sessionID {
		return true
	}
	if probe.RunID != "" {
		if _, ok := runIDSet[probe.RunID]; ok {
			return true
		}
	}
	// Include contextual system/tunnel/worker events without a specific session/run ID
	// when they fall within the session's diagnostic time window.
	if probe.SessionID == "" && probe.RunID == "" && probe.TsUnixMs > 0 {
		if (sinceMs <= 0 || probe.TsUnixMs >= sinceMs) && (untilMs <= 0 || probe.TsUnixMs <= untilMs) {
			return true
		}
	}
	return false
}

func fetchWorkerDiagnosticsViaRelay(
	ctx context.Context,
	hub *scheduler.Hub,
	workerID string,
	info scheduler.RelayWorkerInfo,
	sessionID string,
	runIDs []string,
	sinceMs int64,
	untilMs int64,
	maxBytes int,
) diagnosticsWorkerLogBundle {
	out := diagnosticsWorkerLogBundle{
		WorkerID: workerID,
		Hostname: info.Hostname,
		OS:       info.OS,
		Arch:     info.Arch,
	}

	fetchCtx, cancel := context.WithTimeout(ctx, workerDiagFetchTimeout)
	defer cancel()

	streamID := "diag-" + uuid.NewString()
	openMsg := scheduler.RelayControlMsg{
		StreamID:    streamID,
		Kind:        "diagnostics",
		SessionID:   sessionID,
		RunIDs:      runIDs,
		SinceUnixMs: sinceMs,
		UntilUnixMs: untilMs,
		MaxBytes:    maxBytes,
	}

	st, ack, err := hub.OpenRelayStream(fetchCtx, workerID, openMsg)
	if err != nil {
		if errors.Is(err, scheduler.ErrRelayWorkerOffline) {
			out.Status = "offline"
			out.Error = "工作端离线或未建立中继通道"
			return out
		}
		out.Status = "error"
		out.Error = err.Error()
		return out
	}
	if st == nil {
		if strings.Contains(strings.ToLower(ack.Error), "unsupported") {
			out.Status = "unsupported"
			out.Error = "当前工作端版本暂不支持远程诊断日志拉取，请升级工作端"
		} else {
			out.Status = "error"
			out.Error = ack.Error
			if out.Error == "" {
				out.Error = "工作端拒绝了诊断日志流"
			}
		}
		return out
	}
	defer hub.CloseRelayStream(streamID, true)

	// Allow both diagnostics JSONL and runtime log plus JSON envelope overhead.
	hardCap := maxBytes*2 + 512*1024
	var buf bytes.Buffer

	for {
		select {
		case frame := <-st.DownCh:
			switch frame.Type {
			case scheduler.RelayWireData:
				if buf.Len()+len(frame.Payload) > hardCap {
					out.Status = "error"
					out.Error = "工作端返回的诊断数据超出体积上限"
					return out
				}
				buf.Write(frame.Payload)
			case scheduler.RelayWireControlJSON:
				var ctrl scheduler.RelayControlMsg
				if json.Unmarshal(frame.Payload, &ctrl) == nil {
					if ctrl.Op == "close" || ctrl.Op == "half_close" {
						if ctrl.Error != "" && buf.Len() == 0 {
							out.Status = "error"
							out.Error = ctrl.Error
							return out
						}
						goto done
					}
				}
			}
		case <-st.Done():
			// Drain any remaining buffered data frames before finishing.
			for {
				select {
				case frame := <-st.DownCh:
					if frame.Type == scheduler.RelayWireData && buf.Len()+len(frame.Payload) <= hardCap {
						buf.Write(frame.Payload)
					}
				default:
					goto done
				}
			}
		case <-fetchCtx.Done():
			out.Status = "error"
			out.Error = "拉取工作端诊断日志超时"
			return out
		}
	}

done:
	if buf.Len() == 0 {
		out.Status = "error"
		out.Error = "工作端未返回诊断数据"
		return out
	}
	var payload workerRelayDiagnosticsPayload
	if err := json.Unmarshal(buf.Bytes(), &payload); err != nil {
		out.Status = "error"
		out.Error = "解析工作端诊断数据失败: " + err.Error()
		return out
	}
	out.Status = "ok"
	out.DiagnosticsLogPath = payload.DiagnosticsLogPath
	out.DiagnosticsLineCount = payload.DiagnosticsLineCount
	out.DiagnosticsTruncated = payload.DiagnosticsTruncated
	out.DiagnosticsJsonl = payload.DiagnosticsJsonl
	out.RuntimeLogLineCount = payload.RuntimeLogLineCount
	out.RuntimeLogTruncated = payload.RuntimeLogTruncated
	out.RuntimeLog = payload.RuntimeLog
	return out
}
