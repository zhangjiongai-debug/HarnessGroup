package rpc

import (
	"encoding/json"
	"errors"
	"fmt"
	"slices"
	"strings"
	"time"

	"github.com/google/uuid"
)

type projectTask struct {
	ID          string   `json:"id"`
	Subject     string   `json:"subject"`
	Description string   `json:"description"`
	BlockedBy   []string `json:"blockedBy"`
	Owner       string   `json:"owner"`
	Worktree    string   `json:"worktree"`
	AutoBound   bool     `json:"autoBound,omitempty"`
	Status      string   `json:"status"`
	Level       int      `json:"level"`
}
type teammate struct {
	Name           string   `json:"name"`
	Role           string   `json:"role"`
	Model          string   `json:"model"`
	Worktree       string   `json:"worktree"`
	Session        string   `json:"session"`
	Run            string   `json:"run"`
	Task           string   `json:"task"`
	RequirePlan    bool     `json:"requirePlan"`
	PermissionMode int32    `json:"permissionMode,omitempty"`
	Stopped        bool     `json:"stopped"`
	Error          string   `json:"error"`
	Inbox          []string `json:"inbox"`
	Plan           string   `json:"plan"`
}
type teamMessage struct {
	From    string `json:"from"`
	To      string `json:"to"`
	Content string `json:"content"`
	At      int64  `json:"at"`
}
type teamPlan struct {
	ID       string `json:"id"`
	Name     string `json:"name"`
	Task     string `json:"task"`
	Version  int    `json:"version"`
	Status   string `json:"status"`
	Body     string `json:"body"`
	Feedback string `json:"feedback"`
}

// Messages is append-only. Its 1-based index is a durable sequence, also for legacy boards.
// Only the board store sees the cursor and the in-flight delivery receipt.
type leadCursor struct {
	Delivered int
	Pending   int
	Receipt   string
}
type board struct {
	LeadCursors map[string]leadCursor `json:"leadCursors,omitempty"`
	Tasks       []*projectTask        `json:"tasks"`
	Team        []*teammate           `json:"team"`
	Messages    []teamMessage         `json:"messages"`
	Plans       []*teamPlan           `json:"plans"`
}
type commandInput struct {
	Definition                                                    string
	Args                                                          json.RawMessage
	Resume                                                        string `json:"resume_from_run_id"`
	ID, Cron, Timezone, Mode, Session, Worker, Selector, Template string
	Recurring, Durable, Enabled                                   *bool
	Subject, Description, Worktree                                string
	TaskID                                                        string `json:"task_id"`
	AddBlockedBy                                                  []string
	Name, Role, Model, Prompt                                     string
	RequirePlan                                                   bool  `json:"require_plan"`
	PermissionMode                                                int32 `json:"-"`
	Teammate, Task, Plan                                          string
	RequestID                                                     string `json:"request_id"`
	Approve                                                       *bool
	Feedback                                                      string
	To, Content                                                   string
}

func (b *board) task(id string) *projectTask {
	for _, t := range b.Tasks {
		if t.ID == id {
			return t
		}
	}
	return nil
}

func (b *board) member(name string) *teammate {
	for _, m := range b.Team {
		if m.Name == name {
			return m
		}
	}
	return nil
}

func (b *board) plan(id string) *teamPlan {
	for _, p := range b.Plans {
		if p.ID == id {
			return p
		}
	}
	return nil
}

// Recompute readiness and the longest dependency path before publishing a mutation.
func (b *board) layout() error {
	index := map[string]*projectTask{}
	for _, t := range b.Tasks {
		index[t.ID] = t
		t.Level = -1
	}
	var visit func(*projectTask) error
	visit = func(t *projectTask) error {
		if t == nil {
			return errors.New("依赖任务不存在")
		}
		if t.Level == -2 {
			return errors.New("任务依赖成环")
		}
		if t.Level >= 0 {
			return nil
		}
		t.Level = -2
		level, ready := 0, true
		for _, id := range t.BlockedBy {
			dep := index[id]
			if err := visit(dep); err != nil {
				return err
			}
			level = max(level, dep.Level+1)
			ready = ready && dep.Status == "completed"
		}
		t.Level = level
		if !ready && t.Owner != "" {
			return errors.New("请先重置已认领的下游任务")
		}
		if t.Owner == "" {
			t.Status = "ready"
			if !ready {
				t.Status = "blocked"
			}
		}
		return nil
	}
	for _, t := range b.Tasks {
		if err := visit(t); err != nil {
			return err
		}
	}
	return nil
}

func (b *board) mail(from, to, body string) {
	b.Messages = append(b.Messages, teamMessage{from, to, body, time.Now().UnixMilli()})
	if m := b.member(to); m != nil {
		m.Inbox = append(m.Inbox, from+": "+body)
		m.Error = ""
	}
}

func (b *board) invalidate(m *teammate) {
	if p := b.plan(m.Plan); p != nil && (p.Status == "pending" || p.Status == "approved") {
		p.Status = "superseded"
	}
	m.Plan = ""
}

func (b *board) assign(m *teammate, t *projectTask) {
	b.invalidate(m)
	t.Owner = m.Name
	t.Status = "running"
	m.Task = t.ID
	if t.Worktree == "" {
		t.Worktree = m.Worktree
		t.AutoBound = true
	}
	m.Inbox = append(m.Inbox, fmt.Sprintf("Assigned %s: %s\n%s", t.ID, t.Subject, t.Description))
}

func (b *board) gated(m *teammate) bool {
	p := b.plan(m.Plan)
	return m.RequirePlan && (p == nil || p.Task != m.Task || p.Status != "approved")
}

func (b *board) apply(actor, op string, q commandInput) error {
	m := b.member(actor)
	if m != nil {
		if m.Stopped {
			return errors.New("队友已停止")
		}
		switch op {
		case "submit_plan", "send_message", "complete_task", "get_task", "list_tasks", "list_teammates":
		default:
			return errors.New("仅 lead 可以执行该操作")
		}
	}
	t := b.task(q.TaskID)
	target := b.member(q.Teammate)
	switch op {
	case "list_tasks", "list_teammates", "snapshot":
		return nil
	case "create_task":
		if strings.TrimSpace(q.Subject) == "" {
			return errors.New("任务标题不能为空")
		}
		b.Tasks = append(b.Tasks, &projectTask{ID: uuid.NewString(), Subject: q.Subject, Description: q.Description, BlockedBy: q.AddBlockedBy, Worktree: q.Worktree})
	case "spawn_teammate":
		q.Name = strings.TrimSpace(q.Name)
		if q.Name == "" || q.Name == "lead" || len(q.Name) > 80 || strings.ContainsAny(q.Name, "/:\n") || b.member(q.Name) != nil {
			return errors.New("队友名称无效或已存在")
		}
		if q.Worktree == "" {
			q.Worktree = q.Name
		}
		for _, other := range b.Team {
			if !other.Stopped && other.Worktree == q.Worktree {
				return errors.New("工作树已绑定")
			}
		}
		b.Team = append(b.Team, &teammate{Name: q.Name, Role: q.Role, Worktree: q.Worktree, Model: q.Model, RequirePlan: q.RequirePlan, PermissionMode: q.PermissionMode})
		if q.Prompt != "" {
			b.mail("lead", q.Name, q.Prompt)
		}
	case "send_message":
		if strings.HasPrefix(actor, "lead:") {
			actor = "lead"
		}
		if to := b.member(q.To); q.Content == "" || q.To == actor || (q.To != "lead" && (to == nil || to.Stopped)) {
			return errors.New("收件人或内容无效")
		}
		b.mail(actor, q.To, q.Content)
	case "request_shutdown":
		if target == nil {
			return errors.New("队友不存在")
		}
		target.Stopped = true
		b.invalidate(target)
		if a := b.task(target.Task); a != nil {
			a.Owner = ""
			if a.AutoBound {
				a.Worktree = ""
				a.AutoBound = false
			}
			target.Task = ""
		}
	case "request_plan":
		if target == nil || target.Stopped {
			return errors.New("队友不存在或已停止")
		}
		if target.Run != "" {
			return errors.New("队友执行中，请待本轮结束后再申请新计划")
		}
		if q.TaskID != "" && target.Task != q.TaskID {
			if target.Task != "" || t == nil || t.Status != "ready" || (t.Worktree != "" && t.Worktree != target.Worktree) {
				return errors.New("任务不可认领")
			}
			b.assign(target, t)
		}
		if target.Task == "" && q.Task != "" {
			task := &projectTask{ID: uuid.NewString(), Subject: q.Task}
			b.Tasks = append(b.Tasks, task)
			b.assign(target, task)
		}
		b.invalidate(target)
		target.RequirePlan = true
		b.mail("lead", target.Name, "Plan required: "+q.Task)
	case "submit_plan":
		if m == nil || !b.gated(m) || strings.TrimSpace(q.Plan) == "" {
			return errors.New("当前无需计划或计划为空")
		}
		b.invalidate(m)
		version := 1
		for _, prev := range b.Plans {
			if prev.Name == m.Name && prev.Task == m.Task {
				version++
			}
		}
		p := &teamPlan{ID: uuid.NewString(), Name: m.Name, Task: m.Task, Version: version, Status: "pending", Body: q.Plan}
		m.Plan = p.ID
		b.Plans = append(b.Plans, p)
		b.mail(actor, "lead", "Plan awaiting review: "+p.ID)
	case "review_plan":
		p := b.plan(q.RequestID)
		if p == nil || p.Status != "pending" || q.Approve == nil {
			return errors.New("计划已失效或缺少审批结论")
		}
		target = b.member(p.Name)
		if target == nil || target.Stopped || target.Plan != p.ID || target.Task != p.Task {
			return errors.New("任务或计划版本已变化")
		}
		p.Status = "rejected"
		if *q.Approve {
			p.Status = "approved"
		}
		p.Feedback = q.Feedback
		b.mail("lead", p.Name, "Plan "+p.Status+": "+q.Feedback)
	default:
		if t == nil {
			return errors.New("任务不存在")
		}
		switch op {
		case "get_task":
			return nil
		case "update_task":
			if t.Owner != "" {
				return errors.New("请先重置任务")
			}
			for _, id := range q.AddBlockedBy {
				if !slices.Contains(t.BlockedBy, id) {
					t.BlockedBy = append(t.BlockedBy, id)
				}
			}
			if q.Worktree != "" {
				t.Worktree = q.Worktree
			}
		case "delete_task":
			if t.Status == "running" {
				return errors.New("请先重置任务")
			}
			for _, other := range b.Tasks {
				if slices.Contains(other.BlockedBy, t.ID) {
					return errors.New("仍有下游任务依赖")
				}
			}
			b.Tasks = slices.DeleteFunc(b.Tasks, func(a *projectTask) bool { return a == t })
		case "reset_task":
			if owner := b.member(t.Owner); owner != nil && owner.Task == t.ID {
				if owner.Run != "" {
					return errors.New("请先停止执行中的队友")
				}
				b.invalidate(owner)
				owner.Task = ""
				owner.Inbox = nil
			}
			t.Owner = ""
			if t.AutoBound {
				t.Worktree = ""
				t.AutoBound = false
			}
		case "claim_task":
			if t.Status != "ready" {
				return errors.New("任务已认领或依赖未完成")
			}
			t.Owner = actor
			t.Status = "running"
		case "complete_task":
			if t.Status != "running" || t.Owner != actor {
				return errors.New("仅任务负责人可完成")
			}
			if m != nil {
				if m.Task != t.ID || b.gated(m) {
					return errors.New("计划未批准")
				}
				m.Task = ""
				m.Plan = ""
				b.mail(actor, "lead", "Completed "+t.ID+" "+t.Subject)
			}
			t.Status = "completed"
		default:
			return errors.New("未知操作")
		}
	}
	return b.layout()
}

// Read the oldest outstanding page to avoid skipping bursts. Preserve newest-first
// presentation inside each page. A lost response can be fetched again before ACK.
func (b *board) leadPage(session, receipt string, ack bool) ([]teamMessage, bool) {
	cur := b.LeadCursors[session]
	before := cur
	page := []teamMessage{}
	if ack {
		if receipt != "" && cur.Receipt == receipt {
			cur = leadCursor{Delivered: cur.Pending}
		}
	} else {
		end := len(b.Messages)
		if cur.Pending > cur.Delivered {
			end = min(end, cur.Pending)
		}
		pos := cur.Delivered
		for pos < end && len(page) < 8 {
			mail := b.Messages[pos]
			pos++
			if mail.To != "lead" {
				continue
			}
			if r := []rune(mail.Content); len(r) > 400 {
				mail.Content = string(r[:400]) + "…"
			}
			page = append(page, mail)
		}
		for i, j := 0, len(page)-1; i < j; i, j = i+1, j-1 {
			page[i], page[j] = page[j], page[i]
		}
		if len(page) > 0 && receipt != "" {
			cur.Pending, cur.Receipt = pos, receipt
		} else {
			cur = leadCursor{Delivered: pos}
		}
	}
	if cur == before {
		return page, false
	}
	if b.LeadCursors == nil {
		b.LeadCursors = make(map[string]leadCursor)
	}
	b.LeadCursors[session] = cur
	return page, true
}
