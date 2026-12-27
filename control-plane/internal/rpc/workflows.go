package rpc

import (
	"context"
	"crypto/sha256"
	"encoding/json"
	"errors"
	"fmt"
	"log"
	"os"
	"strings"
	"time"
	"unicode/utf8"

	"github.com/google/uuid"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

type workflowRun struct {
	session, parentRun, peerAddr string
	ID                           string          `json:"id"`
	Name                         string          `json:"name"`
	Model                        string          `json:"model"`
	Parent                       string          `json:"resume_from_run_id"`
	At                           int64           `json:"at"`
	Args                         json.RawMessage `json:"args,omitempty"`
	Status                       string          `json:"status"`
	Result                       string          `json:"result"`
	Error                        string          `json:"error"`
	Calls                        int             `json:"calls"`
	Cached                       int             `json:"cached"`
	Input                        int64           `json:"input"`
	Output                       int64           `json:"output"`
	Steps                        []workflowLog   `json:"steps,omitempty"`
}
type workflowLog struct {
	Phase  string `json:"phase"`
	Label  string `json:"label"`
	Key    string `json:"key"`
	Prompt string `json:"prompt"`
	Tokens int    `json:"maxTokens"`
	Status string `json:"status"`
	Result string `json:"result"`
	Error  string `json:"error"`
	Input  int64  `json:"input"`
	Output int64  `json:"output"`
}

func (s *ExecutionService) putWorkflow(project, kind, id string, value any) error {
	b, err := json.Marshal(value)
	if err != nil {
		return err
	}
	return s.store.PutWorkflow(context.Background(), project, kind, id, b)
}

func (s *ExecutionService) workflowHistory(ctx context.Context, project, id string) (workflowRun, error) {
	var r workflowRun
	if id == "" {
		return r, errors.New("缺少工作流运行 ID")
	}
	rows, err := s.store.WorkflowRecords(ctx, project, "run", id)
	if err != nil {
		return r, err
	}
	if len(rows) == 0 {
		return r, errors.New("找不到该项目的工作流运行")
	}
	if err = json.Unmarshal(rows[0], &r); err != nil {
		return r, err
	}
	logs, err := s.store.WorkflowRecords(ctx, project, "step:"+id, "")
	if err != nil {
		return r, err
	}
	for _, raw := range logs {
		var step workflowLog
		if err = json.Unmarshal(raw, &step); err != nil {
			return r, err
		}
		r.Steps = append(r.Steps, step)
	}
	return r, nil
}

func (s *ExecutionService) workflowCommand(ctx context.Context, c boardCommand) (any, error) {
	q, project := c.Input, c.Project
	switch c.Operation {
	case "save_workflow":
		d, _, err := parseWorkflow(q.Definition)
		if err != nil {
			return nil, err
		}
		encoded, err := json.Marshal(d)
		if err != nil || len(encoded) > 512<<10 {
			return nil, errors.New("保存后的定义超过 512 KiB")
		}
		if err = s.store.PutWorkflow(ctx, project, "definition", d.Name, encoded); err != nil {
			return nil, err
		}
	case "delete_workflow":
		if !workflowName.MatchString(q.Name) {
			return nil, errors.New("名称无效")
		}
		if err := s.store.PutWorkflow(ctx, project, "definition", q.Name, nil); err != nil {
			return nil, err
		}
	case "get_workflow_run":
		r, err := s.workflowHistory(ctx, project, q.ID)
		if err != nil {
			return nil, err
		}
		return map[string]any{"detail": r, "arguments": string(r.Args)}, nil
	case "stop_workflow_run":
		return s.stopWorkflowRun(ctx, project, q.ID)
	case "run_workflow", "Workflow":
		if c.Operation == "run_workflow" || q.Name != "" || q.Resume != "" {
			return s.startWorkflow(ctx, c)
		}
	}
	defs, err := s.store.WorkflowRecords(ctx, project, "definition", "")
	if err != nil {
		return nil, err
	}
	var entries []map[string]any
	for _, raw := range defs {
		d, params, e := parseWorkflow(string(raw))
		if e != nil {
			return nil, e
		}
		entry := map[string]any{"name": d.Name, "description": d.Description, "params": params}
		if c.Operation != "Workflow" {
			entry["definition"] = string(raw)
		}
		entries = append(entries, entry)
	}
	if c.Operation == "Workflow" {
		return entries, nil
	}
	rows, err := s.store.WorkflowRecords(ctx, project, "run", "")
	if err != nil {
		return nil, err
	}
	var history []json.RawMessage
	for _, b := range rows {
		history = append(history, b)
	}
	return map[string]any{"workflows": entries, "history": history}, nil
}

func (s *ExecutionService) registerWorkflowCancel(project, runID string, cancel context.CancelFunc) error {
	s.wfMu.Lock()
	defer s.wfMu.Unlock()
	if s.wfBlockedProjects[project] {
		return store.ErrProjectBusy
	}
	if s.wfCancels == nil {
		s.wfCancels = make(map[string]context.CancelFunc)
		s.wfProjects = make(map[string]string)
	}
	s.wfCancels[runID] = cancel
	s.wfProjects[runID] = project
	return nil
}

func (s *ExecutionService) unregisterWorkflowCancel(runID string) {
	s.wfMu.Lock()
	delete(s.wfCancels, runID)
	delete(s.wfProjects, runID)
	s.wfMu.Unlock()
}

func (s *ExecutionService) stopWorkflowRun(ctx context.Context, project, runID string) (any, error) {
	runID = strings.TrimSpace(runID)
	if runID == "" {
		return nil, errors.New("缺少工作流运行 ID")
	}
	r, err := s.workflowHistory(ctx, project, runID)
	if err != nil {
		return nil, err
	}
	s.wfMu.Lock()
	cancel, active := s.wfCancels[runID]
	s.wfMu.Unlock()
	if active && cancel != nil {
		cancel()
		return map[string]any{"stopped": true, "id": runID, "status": "cancelling"}, nil
	}
	if r.Status == "running" {
		r.Status = "cancelled"
		r.Error = "用户已停止工作流"
		if err := s.putWorkflow(project, "run", r.ID, r); err != nil {
			return nil, err
		}
		return map[string]any{"stopped": true, "id": runID, "status": "cancelled"}, nil
	}
	return map[string]any{"stopped": false, "id": runID, "status": r.Status}, nil
}

// CancelAndBlockProjectWorkflows prevents new workflows on a deleting project and cancels active ones (G2).
func (s *ExecutionService) CancelAndBlockProjectWorkflows(project string) {
	s.wfMu.Lock()
	if s.wfBlockedProjects == nil {
		s.wfBlockedProjects = make(map[string]bool)
	}
	s.wfBlockedProjects[project] = true
	var toCancel []context.CancelFunc
	for runID, proj := range s.wfProjects {
		if proj == project {
			if fn := s.wfCancels[runID]; fn != nil {
				toCancel = append(toCancel, fn)
			}
		}
	}
	s.wfMu.Unlock()
	for _, fn := range toCancel {
		fn()
	}
}

func (s *ExecutionService) UnblockProjectWorkflows(project string) {
	s.wfMu.Lock()
	delete(s.wfBlockedProjects, project)
	s.wfMu.Unlock()
}

func (s *ExecutionService) startWorkflow(ctx context.Context, c boardCommand) (any, error) {
	q, project := c.Input, c.Project
	s.wfMu.Lock()
	blocked := s.wfBlockedProjects[project]
	s.wfMu.Unlock()
	if blocked {
		return nil, store.ErrProjectBusy
	}
	cache := map[string]string{}
	if q.Resume != "" {
		old, err := s.workflowHistory(ctx, project, q.Resume)
		if err != nil {
			return nil, err
		}
		if old.Status == "running" || q.Name != "" && q.Name != old.Name {
			return nil, errors.New("运行尚未结束或工作流名称不匹配")
		}
		q.Name = old.Name
		if len(q.Args) == 0 {
			q.Args = old.Args
		}
		if q.Model == "" && c.Run == "" {
			q.Model = old.Model
		}
		for _, step := range old.Steps {
			if step.Status == "completed" || step.Status == "cached" {
				cache[step.Key] = step.Result
			}
		}
	}
	if !workflowName.MatchString(q.Name) {
		return nil, errors.New("需要工作流名称")
	}
	defs, err := s.store.WorkflowRecords(ctx, project, "definition", q.Name)
	if err != nil {
		return nil, err
	}
	if len(defs) == 0 {
		return nil, errors.New("未找到工作流定义")
	}
	d, required, err := parseWorkflow(string(defs[0]))
	if err != nil {
		return nil, err
	}
	args, err := workflowArgs(q.Args, required)
	if err != nil {
		return nil, err
	}
	if q.Model == "" {
		if p, e := s.store.GetProject(ctx, project); e == nil {
			q.Model = p.Project.DefaultModelProfileId
		}
	}
	ep, err := s.loadDecryptedModelEndpoint(ctx, q.Model, q.Model == "")
	if err != nil {
		return nil, err
	}
	raw, err := json.Marshal(args)
	if err != nil {
		return nil, err
	}
	r := workflowRun{peerAddr: c.peerAddr, ID: "wf_" + uuid.NewString(), Name: d.Name, Model: ep.ProfileId, Parent: q.Resume, At: time.Now().UnixMilli(), Args: raw, Status: "running"}
	if c.Run != "" {
		r.session = q.Session
		r.parentRun = c.Run
	}
	if err = s.putWorkflow(project, "run", r.ID, r); err != nil {
		return nil, err
	}
	run := func(parent context.Context) error {
		work, cancel := context.WithTimeout(parent, time.Hour)
		defer cancel()
		if err := s.registerWorkflowCancel(project, r.ID, cancel); err != nil {
			return err
		}
		defer s.unregisterWorkflowCancel(r.ID)
		result, e := s.executeWorkflow(work, project, &r, d, args, cache, ep)
		r.Status = "completed"
		r.Result = result
		if e != nil {
			if errors.Is(e, context.Canceled) || errors.Is(work.Err(), context.Canceled) {
				r.Status = "cancelled"
				r.Error = "用户已停止工作流"
			} else {
				r.Status = "failed"
				r.Error = e.Error()
			}
		}
		if err := s.putWorkflow(project, "run", r.ID, r); err != nil {
			return err
		}
		return e
	}
	if c.Operation == "Workflow" {
		if err = run(ctx); err != nil {
			return nil, fmt.Errorf("%w，续跑请传 resume_from_run_id=%s", err, r.ID)
		}
		return map[string]any{"runId": r.ID, "result": r.Result, "agents": r.Calls, "cached": r.Cached, "status": r.Status}, nil
	}
	id := r.ID
	go func() {
		if err := run(context.Background()); err != nil {
			log.Printf("workflow %s failed: %v", id, err)
		}
	}()
	return map[string]string{"runId": id}, nil
}

const workflowSystemPrompt = "Complete this workflow step using only the supplied input. No tools are available."

func workflowRouteHeader(name string) bool {
	if IsInternalEndpointHeader(name) || name == "key" || name == "x-key" {
		return false
	}
	for _, sensitive := range []string{"auth", "cookie", "token", "api-key", "api_key", "apikey", "secret", "password", "credential", "signature"} {
		if strings.Contains(name, sensitive) {
			return false
		}
	}
	return true
}

func workflowStepKey(ep *v1.ModelEndpoint, label, prompt string, tokens int) (string, error) {
	if os.Getenv("HG_CACHE_22") != "1" {
		return fmt.Sprintf("%x", sha256.Sum256([]byte(workflowString([]any{ep.ProfileId, ep.Kind, ep.BaseUrl, ep.Model, label, prompt, tokens})))), nil
	}
	url, body, err := textRequest(ep, workflowSystemPrompt, prompt, tokens, true)
	if err != nil {
		return "", err
	}
	headers := map[string]string{}
	for k, v := range ep.ExtraHeaders {
		name := strings.ToLower(strings.TrimSpace(k))
		if !workflowRouteHeader(name) {
			continue
		}
		if old, ok := headers[name]; ok && old != strings.TrimSpace(v) {
			return "", errors.New("重复的路由请求头")
		}
		headers[name] = strings.TrimSpace(v)
	}
	// Persist only a digest. Neither the URL nor any header is part of a workflow log.
	data, err := json.Marshal([]any{"step-v2", ep.ProfileId, ep.Kind, url, headers, label, body})
	if err != nil {
		return "", err
	}
	return fmt.Sprintf("%x", sha256.Sum256(data)), nil
}

func (s *ExecutionService) workflowCall(ctx context.Context, r *workflowRun, ep *v1.ModelEndpoint, l *workflowLog) error {
	select {
	case s.workflowSlots <- struct{}{}:
		defer func() { <-s.workflowSlots }()
	case <-ctx.Done():
		return ctx.Err()
	}
	client := catalogHTTPClientWithTimeout(r.peerAddr, 5*time.Minute, 5*time.Minute)
	defer client.CloseIdleConnections()
	text, usage, err := completeText(ctx, client, ep, workflowSystemPrompt, l.Prompt, l.Tokens, true)
	if r.session != "" && usage != nil {
		record := &v1.UsageRecord{Id: r.ID + "-" + l.Key, SessionId: r.session, RunId: r.parentRun, ProviderName: ep.Name, Model: ep.Model, RecordedAtUnixMs: time.Now().UnixMilli(), Usage: usage, Category: v1.UsageCategory_USAGE_CATEGORY_WORKFLOW}
		if e := s.store.RecordSessionActivityAndUsage(context.Background(), r.session, []*v1.UsageRecord{record}, nil); e != nil {
			log.Printf("workflow %s session usage: %v", r.ID, e)
		}
	}
	l.Input = usage.GetInputTokens()
	l.Output = usage.GetOutputTokens()
	if err != nil {
		return err
	}
	// OutputTokens includes reasoning/thought tokens on high-reasoning models; validate visible text length only (item 67).
	if strings.TrimSpace(text) == "" || utf8.RuneCountInString(text) > workflowChars {
		return errors.New("步骤输出为空或超长")
	}
	l.Result = text
	return nil
}

func (s *ExecutionService) executeWorkflow(ctx context.Context, project string, r *workflowRun, d workflowDefinition, args map[string]any, cache map[string]string, ep *v1.ModelEndpoint) (string, error) {
	values := map[string]string{"args": string(r.Args)}
	lookup := func(key string) (string, error) {
		if strings.HasPrefix(key, "args.") {
			return workflowString(workflowArg(args, key[5:])), nil
		}
		if v, ok := values[key]; ok {
			return v, nil
		}
		return "", fmt.Errorf("找不到 %s", key)
	}
	var last []string
	total := 0
	for _, p := range d.Phases {
		items := []any{nil}
		if p.ForEach != "" {
			src, err := lookup(p.ForEach)
			if err != nil {
				return "", err
			}
			src = strings.TrimSpace(src)
			if strings.HasPrefix(src, "```") {
				_, src, _ = strings.Cut(src, "\n")
				src = strings.TrimSpace(strings.TrimSuffix(src, "```"))
			}
			if !strings.HasPrefix(src, "[") || !json.Valid([]byte(src)) {
				return "", fmt.Errorf("%s 的 forEach 来源必须是 JSON 数组", p.Name)
			}
			dec := json.NewDecoder(strings.NewReader(src))
			dec.UseNumber()
			if err = dec.Decode(&items); err != nil {
				return "", err
			}
		}
		if len(items)*len(p.Steps) > workflowLimit-total {
			return "", errors.New("运行超过 200 步上限")
		}
		var jobs []workflowLog
		for i, item := range items {
			values["item"] = workflowString(item)
			for _, step := range p.Steps {
				label := step.Label
				if p.ForEach != "" {
					label += fmt.Sprintf("[%d]", i)
				}
				prompt, err := workflowRender(step.Prompt, lookup)
				if err != nil {
					return "", fmt.Errorf("%s: %w", label, err)
				}
				tokens := 4000
				if step.MaxTokens != nil {
					tokens = *step.MaxTokens
				}
				key, err := workflowStepKey(ep, label, prompt, tokens)
				if err != nil {
					return "", err
				}
				jobs = append(jobs, workflowLog{Phase: p.Name, Label: label, Prompt: prompt, Tokens: tokens, Key: key})
			}
		}
		width := 6
		if p.Parallel != nil && !*p.Parallel {
			width = 1
		}
		last = nil
		var sections []string
		for start := 0; start < len(jobs); start += width {
			batch := jobs[start:min(start+width, len(jobs))]
			done := make(chan error, len(batch))
			for j := range batch {
				n, l := total+j, &batch[j]
				go func() {
					if text, ok := cache[l.Key]; ok {
						l.Result = text
						l.Status = "cached"
					} else if err := s.workflowCall(ctx, r, ep, l); err != nil {
						l.Status = "failed"
						l.Error = err.Error()
					} else {
						l.Status = "completed"
					}
					done <- s.putWorkflow(project, "step:"+r.ID, fmt.Sprintf("%03d", n), l)
				}()
			}
			var failure error
			for range batch {
				if err := <-done; err != nil {
					failure = err
				}
			}
			for _, l := range batch {
				if l.Status == "cached" {
					r.Cached++
				} else {
					r.Calls++
				}
				r.Input += l.Input
				r.Output += l.Output
				if l.Error != "" && failure == nil {
					failure = fmt.Errorf("步骤 %s: %s", l.Label, l.Error)
				}
				values["steps."+l.Label] = l.Result
				last = append(last, l.Result)
				sections = append(sections, "### "+l.Label+"\n"+l.Result)
			}
			total += len(batch)
			if err := s.putWorkflow(project, "run", r.ID, r); err != nil {
				return "", err
			}
			if failure != nil {
				return "", failure
			}
		}
		values["phases."+p.Name] = strings.Join(sections, "\n\n---\n\n")
	}
	if d.Output != nil {
		return workflowRender(*d.Output, lookup)
	}
	result := strings.Join(last, "\n\n")
	if utf8.RuneCountInString(result) > workflowChars {
		return "", errors.New("汇总超过 100000 字符")
	}
	return result, nil
}
