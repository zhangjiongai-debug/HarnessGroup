package rpc

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"log"
	"net/http"
	"strings"
	"time"

	"connectrpc.com/connect"
	"github.com/google/uuid"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

type teamKey struct{}
type assignment struct {
	name  string
	gated bool
	run   string
}
type runGrant struct {
	workflow, schedule, tasks    bool
	target                       *v1.ComputeTarget
	project, actor, model, token string
	team, readonly, gated        bool
	permissionMode               v1.PermissionMode
}

// The previously unused run token carries a versioned, single-run capability.
// It is stripped from inline bundles, never added to a prompt or a saved turn.
func (s *ExecutionService) bindCollaboration(ctx context.Context, b *v1.TaskDispatchBundle, msg *v1.SubmitTurnRequest) error {
	a, _ := ctx.Value(teamKey{}).(*assignment)
	f := b.Policy.GetToolFeatures()
	if a == nil && !f.GetTeamToolsEnabled() && !f.GetTaskGraphToolsEnabled() && !f.GetScheduleToolsEnabled() && !f.GetWorkflowToolsEnabled() {
		return nil
	}
	g := runGrant{
		workflow: a == nil && msg.InlineDispatch == nil && f.GetWorkflowToolsEnabled(),
		schedule: a == nil && msg.InlineDispatch == nil && f.GetScheduleToolsEnabled(),
		tasks:    a != nil || f.GetTaskGraphToolsEnabled() || f.GetTeamToolsEnabled(),
		target:   msg.Target, project: b.ProjectId, actor: "lead:" + b.SessionId,
		model: msg.MainModelProfileId, team: f.GetTeamToolsEnabled(),
		readonly:       b.Policy.PlanMode || b.Policy.PermissionMode == v1.PermissionMode_PERMISSION_MODE_READ_ONLY,
		permissionMode: b.Policy.PermissionMode,
	}
	mode := "lead"
	if a != nil {
		if a.run != b.RunId {
			return errors.New("队友运行已过期")
		}
		g.actor = a.name
		g.team = true
		g.gated = a.gated
		mode = "member"
		b.Policy.GoalCondition = ""
		b.Policy.Hooks = nil
		if a.gated {
			mode = "planning"
			b.Policy.PlanMode = true
			b.Policy.CheckpointsEnabled = false
			b.McpServers = nil
			b.AcpAgents = nil
			b.Skills = nil
			b.SessionGrants = nil
		}
	}
	g.token = "team-v1:" + mode + ":" + uuid.NewString()
	b.CollaborationToken = g.token
	s.tickets.Store(b.RunId, g)
	return nil
}

type boardCommand struct {
	Project   string
	Operation string
	Input     commandInput
	Run       string
	Ticket    string
	peerAddr  string
}

func (s *ExecutionService) collaboration(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Content-Type", "application/json")
	enc := json.NewEncoder(w)
	var c boardCommand
	if r.Method != "POST" || !strings.HasPrefix(r.Header.Get("Content-Type"), "application/json") || json.NewDecoder(http.MaxBytesReader(w, r.Body, 1<<20)).Decode(&c) != nil {
		w.WriteHeader(400)
		enc.Encode(map[string]string{"message": "请求格式错误"})
		return
	}
	c.peerAddr = r.RemoteAddr
	result, err := s.command(r.Context(), c)
	if err != nil {
		w.WriteHeader(409)
		enc.Encode(map[string]string{"message": err.Error()})
		return
	}
	enc.Encode(result)
}

func (s *ExecutionService) saveBoard(ctx context.Context, id string, b *board) error {
	raw, err := json.Marshal(b)
	if err != nil {
		return err
	}
	active := false
	for _, m := range b.Team {
		if !m.Stopped || m.Run != "" {
			active = true
			break
		}
	}
	return s.store.SaveProjectBoard(ctx, id, raw, active)
}

// One control process owns the SQLite database. Serialize manual commands and
// idle assignment through the same lock, including validation and durable save.
func (s *ExecutionService) command(ctx context.Context, c boardCommand) (any, error) {
	actor := "lead"
	op := c.Operation
	if c.Run != "" || c.Ticket != "" {
		v, ok := s.tickets.Load(c.Run)
		g, _ := v.(runGrant)
		if !ok || g.token != c.Ticket {
			return nil, errors.New("无效运行授权")
		}
		rec, err := s.store.GetRun(ctx, c.Run)
		if err != nil || isTerminalRunStatus(rec.Status) {
			return nil, errors.New("运行已结束")
		}
		actor = g.actor
		c.Project = g.project
		c.Input.Model = g.model
		c.Input.PermissionMode = int32(g.permissionMode)
		switch op {
		case "Workflow":
			c.Input.Session = rec.SessionId
			if !g.workflow || g.readonly {
				return nil, errors.New("当前策略禁止工作流")
			}
		case "schedule_cron", "list_crons", "cancel_cron":
			if !g.schedule || (g.readonly && op != "list_crons") {
				return nil, errors.New("当前策略禁止定时操作")
			}
			c.Input.Session = strings.TrimPrefix(actor, "lead:")
			c.Input.Worker = g.target.GetWorkerId()
			c.Input.Selector = g.target.GetLabelSelector()
			c.Input.Template = g.target.GetK8SEnvTemplateId()
		case "lead_inbox", "lead_inbox_ack":
			if !g.team || !strings.HasPrefix(actor, "lead:") {
				return nil, errors.New("仅 lead 可读取")
			}
		case "get_task", "list_tasks":
			if !g.tasks {
				return nil, errors.New("当前策略禁止任务图操作")
			}
		case "create_task", "claim_task", "complete_task", "update_task":
			if !g.tasks || g.readonly || g.gated {
				return nil, errors.New("只读或计划未批准")
			}
		case "list_teammates", "send_message", "spawn_teammate", "request_shutdown", "review_plan", "submit_plan", "request_plan":
			if !g.team || g.readonly && op != "list_teammates" {
				return nil, errors.New("当前策略禁止团队操作")
			}
		default:
			return nil, errors.New("非模型工具")
		}
	}
	if c.Project == "" {
		return nil, errors.New("缺少项目")
	}
	if _, err := s.store.GetProject(ctx, c.Project); err != nil && c.Project != "default" {
		return nil, err
	}
	switch op {
	case "Workflow", "list_workflows", "save_workflow", "delete_workflow", "run_workflow", "get_workflow_run", "stop_workflow_run":
		return s.workflowCommand(ctx, c)
	case "schedule_cron", "list_crons", "cancel_cron", "enable_cron", "run_cron", "stop_cron_run":
		return s.cronCommand(ctx, c)
	}
	s.boardMu.Lock()
	defer s.boardMu.Unlock()
	rows, err := s.store.ProjectBoards(ctx, c.Project)
	if err != nil {
		return nil, err
	}
	b := &board{}
	if raw := rows[c.Project]; raw != nil {
		if err = json.Unmarshal(raw, b); err != nil {
			return nil, err
		}
	}
	if m := b.member(actor); c.Run != "" && !strings.HasPrefix(actor, "lead:") && (m == nil || m.Run != c.Run) {
		return nil, errors.New("队友运行已过期")
	}
	if (op == "lead_inbox" || op == "lead_inbox_ack") && c.Run != "" {
		receipt := c.Input.RequestID
		if receipt != "" {
			receipt = c.Run + ":" + receipt
		}
		page, changed := b.leadPage(strings.TrimPrefix(actor, "lead:"), receipt, op == "lead_inbox_ack")
		if changed {
			if err = s.saveBoard(ctx, c.Project, b); err != nil {
				return nil, err
			}
		}
		return page, nil
	}
	if op == "list_teammates" && c.Run != "" {
		// A teammate may see the roster and its own correspondence only.
		if m := b.member(actor); m != nil {
			messages := []teamMessage{}
			for _, mail := range b.Messages {
				if mail.To == actor || mail.From == actor {
					messages = append(messages, mail)
				}
			}
			b.Messages = messages
			plans := []*teamPlan{}
			for _, p := range b.Plans {
				if p.Name == actor {
					plans = append(plans, p)
				}
			}
			b.Plans = plans
			for _, other := range b.Team {
				other.Inbox = nil
			}
		}
	}
	if err = b.apply(actor, op, c.Input); err != nil {
		return nil, err
	}
	switch op {
	case "get_task":
		return b.task(c.Input.TaskID), nil
	case "list_tasks":
		return b.Tasks, nil
	case "list_teammates", "snapshot":
		b.LeadCursors = nil
		return b, nil
	}
	if err = s.saveBoard(ctx, c.Project, b); err != nil {
		return nil, err
	}
	if op == "request_shutdown" {
		if rid := b.member(c.Input.Teammate).Run; rid != "" {
			_, err = s.CancelRun(context.WithoutCancel(ctx), connect.NewRequest(&v1.CancelRunRequest{RunId: rid}))
			if err != nil {
				// The worker can commit between sending its last message and cancellation.
				rec, e := s.store.GetRun(ctx, rid)
				if e != nil || !isTerminalRunStatus(rec.Status) {
					return nil, err
				}
			}
		}
	}
	if c.Run != "" {
		if op == "create_task" {
			return b.Tasks[len(b.Tasks)-1], nil
		}
		if t := b.task(c.Input.TaskID); t != nil {
			return t, nil
		}
		return map[string]bool{"ok": true}, nil
	}
	b.LeadCursors = nil
	return b, nil
}

func (s *ExecutionService) runTeam(ctx context.Context) {
	ticker := time.NewTicker(time.Second)
	defer ticker.Stop()
	for {
		select {
		case <-ctx.Done():
			return
		case <-ticker.C:
			if err := s.advanceTeam(ctx); err != nil && ctx.Err() == nil {
				log.Printf("team: %v", err)
			}
		}
	}
}

func (s *ExecutionService) advanceTeam(ctx context.Context) error {
	s.boardMu.Lock()
	defer s.boardMu.Unlock()
	s.tickets.Range(func(k, v any) bool {
		rec, err := s.store.GetRun(ctx, k.(string))
		if err == nil && isTerminalRunStatus(rec.Status) {
			s.tickets.Delete(k)
		}
		return true
	})
	rows, err := s.store.ProjectBoards(ctx, "")
	if err != nil {
		return err
	}
	for id, raw := range rows {
		b := &board{}
		if err = json.Unmarshal(raw, b); err != nil {
			return err
		}
		for _, m := range b.Team {
			if m.Run != "" {
				rec, e := s.store.GetRun(ctx, m.Run)
				if e == nil && !isTerminalRunStatus(rec.Status) {
					continue
				}
				if e != nil || rec.Status != v1.RunStatus_RUN_STATUS_COMPLETED {
					m.Error = "运行中断，请发信重试"
					if rec != nil && rec.ErrorMessage != "" {
						m.Error = rec.ErrorMessage
					}
				}
				m.Run = ""
				if err = s.saveBoard(ctx, id, b); err != nil {
					return err
				}
			}
			if m.Stopped || m.Error != "" {
				continue
			}
			if m.Task == "" && len(m.Inbox) == 0 {
				if p := b.plan(m.Plan); p != nil && p.Status == "approved" {
					m.Plan = ""
					if err = s.saveBoard(ctx, id, b); err != nil {
						return err
					}
				}
			}
			if m.Task == "" && m.Plan == "" {
				for _, t := range b.Tasks {
					if t.Status == "ready" && (t.Worktree == "" || t.Worktree == m.Worktree) {
						b.assign(m, t)
						break
					}
				}
			}
			if len(m.Inbox) == 0 {
				continue
			}
			if m.Session == "" {
				sess, e := s.store.CreateSession(ctx, id, "团队 · "+m.Name+" · "+m.Worktree, false)
				if e != nil {
					return e
				}
				m.Session = sess.Summary.Id
			}
			// Reserve before dispatch. A crash cannot cause an unacknowledged turn to run twice.
			m.Run = uuid.NewString()
			if err = s.saveBoard(ctx, id, b); err != nil {
				return err
			}
			a := &assignment{m.Name, b.gated(m), m.Run}
			instruction := "Work in this isolated session. Report via send_message(to=lead). Call complete_task only after success."
			if a.gated {
				instruction = "Plan required. Only inspect files and submit_plan, then stop. Wait for approval."
			}
			prompt := fmt.Sprintf("Teammate %s (%s), worktree %s, task_id=%s. %s\n%s", m.Name, m.Role, m.Worktree, m.Task, instruction, strings.Join(m.Inbox, "\n"))
			req := &v1.SubmitTurnRequest{
				ProjectId: id, SessionId: m.Session, MainModelProfileId: m.Model,
				Target:    &v1.ComputeTarget{Kind: &v1.ComputeTarget_LabelSelector{LabelSelector: "collaboration=v1"}},
				UserInput: &v1.ChatMessage{Role: "user", Blocks: []*v1.ContentBlock{{Kind: &v1.ContentBlock_Text{Text: prompt}}}},
			}
			if m.PermissionMode != 0 {
				req.PolicyOverride = &v1.ExecutionPolicy{PermissionMode: v1.PermissionMode(m.PermissionMode)}
			}
			_, e := s.SubmitTurn(context.WithValue(ctx, teamKey{}, a), connect.NewRequest(req))
			if e != nil {
				m.Run = ""
				m.Error = e.Error()
			} else {
				m.Inbox = nil
			}
			if err = s.saveBoard(ctx, id, b); err != nil {
				return err
			}
		}
	}
	return nil
}
