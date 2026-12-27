package rpc

import (
	"context"
	"encoding/json"
	"errors"
	"log"
	"slices"
	"strings"
	"time"

	"connectrpc.com/connect"
	"github.com/google/uuid"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/scheduler"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

type cronRunKey struct{}
type cronRule struct {
	ID          string `json:"id"`
	Cron        string `json:"cron"`
	Prompt      string `json:"prompt"`
	Timezone    string `json:"timezone"`
	Mode        string `json:"mode"`
	Session     string `json:"session"`
	Model       string `json:"model"`
	Worker      string `json:"worker"`
	Selector    string `json:"selector"`
	Template    string `json:"template"`
	Enabled     bool   `json:"enabled"`
	PauseReason string `json:"pauseReason,omitempty"`
	Recurring   bool   `json:"recurring"`
	Durable     bool   `json:"durable"`
	LastMinute  int64  `json:"lastMinute"`
}
type cronRun struct {
	ID      string `json:"id"`
	Rule    string `json:"rule"`
	Prompt  string `json:"prompt"`
	Mode    string `json:"mode"`
	Session string `json:"session"`
	At      int64  `json:"at"`
	Manual  bool   `json:"manual"`
	Status  string `json:"status"`
	Done    bool   `json:"done"`
	Error   string `json:"error"`
	Summary string `json:"summary"`
	Input   int64  `json:"input"`
	Output  int64  `json:"output"`
}
type schedule struct {
	Rules []*cronRule `json:"rules"`
	Runs  []*cronRun  `json:"runs"`
}

func (b *schedule) active() bool {
	return slices.ContainsFunc(b.Rules, func(r *cronRule) bool { return r.Enabled }) ||
		slices.ContainsFunc(b.Runs, func(r *cronRun) bool { return !r.Done })
}

func (s *ExecutionService) loadSchedule(project string, raw []byte) (*schedule, error) {
	b := &schedule{}
	if raw != nil {
		if err := json.Unmarshal(raw, b); err != nil {
			return nil, err
		}
		for _, r := range s.temporary[project] {
			copy := *r
			b.Rules = append(b.Rules, &copy)
		}
	}
	return b, nil
}

// Keep temporary definitions in this control process only. The run ledger
// survives deletion of either kind of rule, including while a run is live.
func (s *ExecutionService) saveSchedule(ctx context.Context, project string, b *schedule) error {
	// Bound the project snapshot polled by clients without dropping live runs.
	completed := 0
	b.Runs = slices.DeleteFunc(b.Runs, func(run *cronRun) bool {
		if !run.Done {
			return false
		}
		completed++
		return completed > 200
	})
	disk := schedule{Runs: b.Runs}
	var temp []*cronRule
	for _, r := range b.Rules {
		if r.Durable {
			disk.Rules = append(disk.Rules, r)
		} else {
			copy := *r
			temp = append(temp, &copy)
		}
	}
	raw, err := json.Marshal(disk)
	if err != nil {
		return err
	}
	if err = s.store.SaveProjectSchedule(ctx, project, raw, b.active()); err != nil {
		return err
	}
	if s.temporary == nil {
		s.temporary = make(map[string][]*cronRule)
	}
	s.temporary[project] = temp
	return nil
}

func (s *ExecutionService) cronCommand(ctx context.Context, c boardCommand) (any, error) {
	s.scheduleMu.Lock()
	defer s.scheduleMu.Unlock()
	rows, err := s.store.ProjectSchedules(ctx, c.Project)
	if err != nil {
		return nil, err
	}
	b, err := s.loadSchedule(c.Project, rows[c.Project])
	if err != nil {
		return nil, err
	}
	q := c.Input
	now := time.Now()
	switch c.Operation {
	case "list_crons":
		if c.Run != "" {
			return b.Rules, nil
		}
		return b, nil
	case "schedule_cron":
		if _, err = cronMatches(q.Cron, now); err != nil {
			return nil, err
		}
		if strings.TrimSpace(q.Prompt) == "" {
			return nil, errors.New("请填写定时提示词")
		}
		if q.Timezone == "" {
			q.Timezone = time.Local.String()
		}
		if _, err = time.LoadLocation(q.Timezone); err != nil {
			return nil, errors.New("时区无效，请使用 Asia/Shanghai 等 IANA 时区")
		}
		if q.Mode == "" {
			q.Mode = "isolated"
		}
		switch q.Mode {
		case "isolated":
			q.Session = ""
		case "session":
			sess, e := s.store.GetSession(ctx, q.Session)
			if e != nil || sess.Summary.ProjectId != c.Project {
				return nil, errors.New("请选择本项目的会话")
			}
			if reserved, e := s.store.TeamSession(ctx, q.Session); e != nil || reserved {
				return nil, errors.New("无法绑定团队会话")
			}
		default:
			return nil, errors.New("模式必须是 isolated 或 session")
		}
		r := &cronRule{
			ID: uuid.NewString(), Cron: q.Cron, Prompt: q.Prompt, Timezone: q.Timezone, Mode: q.Mode,
			Session: q.Session, Model: q.Model, Worker: q.Worker, Selector: q.Selector, Template: q.Template,
			Enabled: true, Recurring: q.Recurring == nil || *q.Recurring, Durable: q.Durable == nil || *q.Durable, LastMinute: now.Unix() / 60,
		}
		if err := scheduler.ValidateComputeTarget(r.target()); err != nil {
			return nil, err
		}
		b.Rules = append(b.Rules, r)
		if err = s.saveSchedule(ctx, c.Project, b); err != nil {
			return nil, err
		}
		if c.Run != "" {
			return r, nil
		}
		return b, nil
	case "stop_cron_run":
		for _, run := range b.Runs {
			if run.ID == q.ID && !run.Done {
				_, err = s.CancelRun(ctx, connect.NewRequest(&v1.CancelRunRequest{RunId: q.ID}))
				return b, err
			}
		}
		return nil, errors.New("未找到可停止的定时运行")
	}
	for i, r := range b.Rules {
		if r.ID != q.ID {
			continue
		}
		switch c.Operation {
		case "enable_cron":
			if q.Enabled == nil {
				return nil, errors.New("缺少启停状态")
			}
			r.Enabled = *q.Enabled
			if r.Enabled {
				r.PauseReason = ""
			}
			r.LastMinute = max(r.LastMinute, now.Unix()/60)
		case "cancel_cron":
			b.Rules = slices.Delete(b.Rules, i, i+1)
		case "run_cron":
			return b, s.fireCron(ctx, c.Project, b, r, now, true)
		default:
			return nil, errors.New("未知定时操作")
		}
		err = s.saveSchedule(ctx, c.Project, b)
		if c.Run != "" {
			return map[string]bool{"ok": true}, err
		}
		return b, err
	}
	return nil, errors.New("定时规则不存在")
}

func (r *cronRule) target() *v1.ComputeTarget {
	switch {
	case r.Worker != "":
		return &v1.ComputeTarget{Kind: &v1.ComputeTarget_WorkerId{WorkerId: r.Worker}}
	case r.Selector != "":
		return &v1.ComputeTarget{Kind: &v1.ComputeTarget_LabelSelector{LabelSelector: r.Selector}}
	case r.Template != "":
		return &v1.ComputeTarget{Kind: &v1.ComputeTarget_K8SEnvTemplateId{K8SEnvTemplateId: r.Template}}
	}
	return nil
}

func (s *ExecutionService) fireCron(ctx context.Context, project string, b *schedule, r *cronRule, now time.Time, manual bool) error {
	if !manual {
		r.LastMinute = now.Unix() / 60
		if !r.Recurring {
			r.Enabled = false
		}
	}
	run := &cronRun{ID: uuid.NewString(), Rule: r.ID, Mode: r.Mode, Prompt: clipCron(r.Prompt), Session: r.Session, At: now.UnixMilli(), Manual: manual, Status: "QUEUED"}
	b.Runs = append([]*cronRun{run}, b.Runs...)
	// Reserve the minute and exact run ID atomically before admission. Recovery
	// reconciles that ID instead of replaying an ambiguous submission.
	if err := s.saveSchedule(ctx, project, b); err != nil {
		return err
	}
	req := &v1.SubmitTurnRequest{
		ProjectId: project, SessionId: r.Session, MainModelProfileId: r.Model, Target: r.target(),
		PolicyOverride: &v1.ExecutionPolicy{HeadlessBackground: true},
		UserInput:      &v1.ChatMessage{Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: r.Prompt}}}},
	}
	res, err := s.SubmitTurn(context.WithValue(ctx, cronRunKey{}, run.ID), connect.NewRequest(req))
	if err != nil {
		run.Status = "FAILED"
		run.Error = err.Error()
		run.Done = true
	} else {
		run.Session = res.Msg.SessionId
		run.Status = cronStatus(res.Msg.Status)
	}
	return s.saveSchedule(context.WithoutCancel(ctx), project, b)
}

func cronStatus(st v1.RunStatus) string { return strings.TrimPrefix(st.String(), "RUN_STATUS_") }
func clipCron(s string) string {
	if a := []rune(s); len(a) > 400 {
		return string(a[:400]) + "…"
	}
	return s
}

func (s *ExecutionService) refreshCron(ctx context.Context, r *cronRun) (bool, error) {
	rec, err := s.store.GetRun(ctx, r.ID)
	if errors.Is(err, store.ErrNotFound) {
		r.Status = "FAILED"
		r.Error = "运行未入队或已清理"
		r.Done = true
		return true, nil
	}
	if err != nil {
		return false, err
	}
	before := *r
	r.Session = rec.SessionId
	r.Status = cronStatus(rec.Status)
	r.Error = rec.ErrorMessage
	if r.Error == "" {
		r.Error = rec.PauseDetail
	}
	if isTerminalRunStatus(rec.Status) {
		events, err := s.store.ListRunEventsAfter(ctx, r.ID, 0)
		if err != nil {
			return false, err
		}
		for _, e := range events {
			if m := e.GetMessageAppended(); m.GetRole() == "assistant" {
				var text string
				for _, block := range m.Blocks {
					text += block.GetText()
				}
				if strings.TrimSpace(text) != "" {
					r.Summary = clipCron(text)
				}
			}
			if u := e.GetUsageRecorded().GetUsage(); u != nil {
				r.Input += u.InputTokens
				r.Output += u.OutputTokens
			}
			if end := e.GetRunCompleted(); end != nil {
				if r.Summary == "" {
					r.Summary = clipCron(end.Summary)
				}
				if u := end.TotalUsage; u != nil {
					r.Input = u.InputTokens
					r.Output = u.OutputTokens
				}
			}
			if f := e.GetRunFailed(); f != nil && r.Error == "" {
				r.Error = f.Message
			}
		}
		r.Done = true
	}
	return before != *r, nil
}

func (s *ExecutionService) runSchedules(ctx context.Context) {
	ticker := time.NewTicker(3 * time.Second)
	defer ticker.Stop()
	for {
		if err := s.advanceSchedules(ctx, time.Now()); err != nil && ctx.Err() == nil {
			log.Printf("cron: %v", err)
		}
		select {
		case <-ctx.Done():
			return
		case <-ticker.C:
		}
	}
}
func (s *ExecutionService) advanceSchedules(ctx context.Context, now time.Time) error {
	s.scheduleMu.Lock()
	defer s.scheduleMu.Unlock()
	rows, err := s.store.ProjectSchedules(ctx, "")
	if err != nil {
		return err
	}
	var failures []error
	for project, raw := range rows {
		b, err := s.loadSchedule(project, raw)
		if err != nil {
			failures = append(failures, err)
			continue
		}
		dirty := false
		for _, run := range b.Runs {
			if run.Done {
				continue
			}
			changed, e := s.refreshCron(ctx, run)
			if e != nil {
				failures = append(failures, e)
			}
			dirty = dirty || changed
		}
		if dirty || !b.active() {
			if err = s.saveSchedule(ctx, project, b); err != nil {
				failures = append(failures, err)
				continue
			}
		}
		for _, r := range b.Rules {
			if !r.Enabled || r.LastMinute >= now.Unix()/60 {
				continue
			}
			loc, e := time.LoadLocation(r.Timezone)
			if e != nil {
				failures = append(failures, e)
				continue
			}
			due, e := cronMatches(r.Cron, now.In(loc))
			if e != nil {
				failures = append(failures, e)
				continue
			}
			if due {
				if e = s.fireCron(ctx, project, b, r, now, false); e != nil {
					failures = append(failures, e)
					break
				}
			}
		}
	}
	return errors.Join(failures...)
}

// PauseSchedulesForReboundSession auto-pauses session-bound schedule rules (durable and temporary)
// when the bound session moves to another project or chat-only mode (item 04).
func (s *ExecutionService) PauseSchedulesForReboundSession(ctx context.Context, oldProjectID, sessionID, reason string) int {
	if oldProjectID == "" || sessionID == "" {
		return 0
	}
	s.scheduleMu.Lock()
	defer s.scheduleMu.Unlock()
	rows, err := s.store.ProjectSchedules(ctx, oldProjectID)
	if err != nil {
		return 0
	}
	b, err := s.loadSchedule(oldProjectID, rows[oldProjectID])
	if err != nil {
		return 0
	}
	paused := 0
	for _, r := range b.Rules {
		if r.Mode == "session" && r.Session == sessionID && r.Enabled {
			r.Enabled = false
			r.PauseReason = reason
			paused++
		}
	}
	if paused > 0 {
		_ = s.saveSchedule(ctx, oldProjectID, b)
	}
	return paused
}

// ClearProjectTemporarySchedules removes in-memory temporary schedule rules when deleting a project (item 13).
func (s *ExecutionService) ClearProjectTemporarySchedules(projectID string) {
	s.scheduleMu.Lock()
	delete(s.temporary, projectID)
	s.scheduleMu.Unlock()
}
