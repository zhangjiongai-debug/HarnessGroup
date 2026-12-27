package scheduler

import (
	"context"
	"errors"
	"sync"
	"time"

	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"google.golang.org/protobuf/proto"
)

var ErrBrowserSessionNotActive = errors.New("当前会话没有活跃的浏览器页面或对应工作节点离线")

type browserSessionEntry struct {
	workerID     string
	state        *v1.BrowserPageState
	latestFrame  *v1.BrowserStreamEvent
	streamingOn  bool
	lastStopSent time.Time
	subs         map[uint64]chan *v1.BrowserStreamEvent
}

// BrowserBroker routes ephemeral live browser frames from stateless workers to subscribed clients,
// and forwards user takeover / mouse / keyboard commands back to the owning worker over the tunnel.
type BrowserBroker struct {
	mu       sync.Mutex
	nextSub  uint64
	sessions map[string]*browserSessionEntry
}

func NewBrowserBroker() *BrowserBroker {
	return &BrowserBroker{
		sessions: make(map[string]*browserSessionEntry),
	}
}

func (h *Hub) PublishBrowserEvent(workerID string, ev *v1.BrowserStreamEvent) {
	if ev == nil || ev.SessionId == "" {
		return
	}
	var (
		targets     []chan *v1.BrowserStreamEvent
		needStart   bool
		startWorker string
		needStop    bool
		stopWorker  string
	)
	h.browser.mu.Lock()
	entry := h.browser.sessions[ev.SessionId]
	if entry == nil {
		entry = &browserSessionEntry{
			subs: make(map[uint64]chan *v1.BrowserStreamEvent),
		}
		h.browser.sessions[ev.SessionId] = entry
	}
	if workerID != "" {
		entry.workerID = workerID
	}
	if ev.State != nil {
		cloned := proto.Clone(ev.State).(*v1.BrowserPageState)
		if cloned.WorkerId == "" {
			cloned.WorkerId = entry.workerID
		}
		entry.state = cloned
		if !cloned.Active {
			entry.latestFrame = nil
			entry.streamingOn = false
		}
	}
	if len(ev.JpegFrame) > 0 {
		if len(entry.subs) > 0 {
			entry.latestFrame = proto.Clone(ev).(*v1.BrowserStreamEvent)
			entry.streamingOn = true
		} else {
			// Ignore stale frames when no subscribers remain and ask worker to stop streaming (item 60).
			entry.streamingOn = false
			if entry.workerID != "" && time.Since(entry.lastStopSent) >= 2*time.Second {
				entry.lastStopSent = time.Now()
				needStop = true
				stopWorker = entry.workerID
			}
		}
	}
	if len(entry.subs) > 0 && entry.state != nil && entry.state.Active && !entry.streamingOn && entry.workerID != "" {
		entry.streamingOn = true
		needStart = true
		startWorker = entry.workerID
	}
	targets = make([]chan *v1.BrowserStreamEvent, 0, len(entry.subs))
	for _, ch := range entry.subs {
		targets = append(targets, ch)
	}
	if len(entry.subs) == 0 && (entry.state == nil || !entry.state.Active) {
		delete(h.browser.sessions, ev.SessionId)
	}
	h.browser.mu.Unlock()

	for _, ch := range targets {
		cloned := proto.Clone(ev).(*v1.BrowserStreamEvent)
		select {
		case ch <- cloned:
		default:
			// Drop oldest unread frame so live video stays low-latency and never blocks the tunnel.
			select {
			case <-ch:
			default:
			}
			select {
			case ch <- cloned:
			default:
			}
		}
	}

	if needStart {
		h.sendBrowserCmdToWorker(startWorker, &v1.BrowserCommand{
			SessionId: ev.SessionId,
			Kind:      v1.BrowserCommandKind_BROWSER_COMMAND_KIND_SET_STREAMING,
			Streaming: true,
		})
	} else if needStop {
		h.sendBrowserCmdToWorker(stopWorker, &v1.BrowserCommand{
			SessionId: ev.SessionId,
			Kind:      v1.BrowserCommandKind_BROWSER_COMMAND_KIND_SET_STREAMING,
			Streaming: false,
		})
	}
}

func (h *Hub) SubscribeBrowser(sessionID string) (<-chan *v1.BrowserStreamEvent, []*v1.BrowserStreamEvent, func()) {
	ch := make(chan *v1.BrowserStreamEvent, 8)
	var (
		initial     []*v1.BrowserStreamEvent
		startWorker string
		subID       uint64
	)

	h.browser.mu.Lock()
	h.browser.nextSub++
	subID = h.browser.nextSub
	entry := h.browser.sessions[sessionID]
	if entry == nil {
		entry = &browserSessionEntry{
			subs: make(map[uint64]chan *v1.BrowserStreamEvent),
		}
		h.browser.sessions[sessionID] = entry
	}
	wasEmpty := len(entry.subs) == 0
	entry.subs[subID] = ch
	if entry.latestFrame != nil {
		initial = append(initial, proto.Clone(entry.latestFrame).(*v1.BrowserStreamEvent))
	} else if entry.state != nil {
		initial = append(initial, &v1.BrowserStreamEvent{
			SessionId:       sessionID,
			State:           proto.Clone(entry.state).(*v1.BrowserPageState),
			TimestampUnixMs: entry.state.UpdatedAtUnixMs,
		})
	}
	if wasEmpty {
		startWorker = entry.workerID
		if startWorker != "" {
			entry.streamingOn = true
		}
	}
	h.browser.mu.Unlock()

	if wasEmpty {
		shouldSendStart := startWorker != ""
		if startWorker == "" {
			resolved := h.resolveBrowserWorker(context.Background(), sessionID)
			if resolved != "" {
				h.browser.mu.Lock()
				if e := h.browser.sessions[sessionID]; e != nil && len(e.subs) > 0 {
					e.workerID = resolved
					e.streamingOn = true
					startWorker = resolved
					shouldSendStart = true
				}
				h.browser.mu.Unlock()
			}
		}
		if shouldSendStart && startWorker != "" {
			h.sendBrowserCmdToWorker(startWorker, &v1.BrowserCommand{
				SessionId: sessionID,
				Kind:      v1.BrowserCommandKind_BROWSER_COMMAND_KIND_SET_STREAMING,
				Streaming: true,
			})
		}
	}

	var once sync.Once
	unsub := func() {
		once.Do(func() {
			var stopWorker string
			h.browser.mu.Lock()
			if e := h.browser.sessions[sessionID]; e != nil {
				delete(e.subs, subID)
				if len(e.subs) == 0 {
					if e.streamingOn {
						e.streamingOn = false
						e.lastStopSent = time.Now()
						stopWorker = e.workerID
					}
					if e.state == nil || !e.state.Active {
						delete(h.browser.sessions, sessionID)
					}
				}
			}
			h.browser.mu.Unlock()

			if stopWorker != "" {
				h.sendBrowserCmdToWorker(stopWorker, &v1.BrowserCommand{
					SessionId: sessionID,
					Kind:      v1.BrowserCommandKind_BROWSER_COMMAND_KIND_SET_STREAMING,
					Streaming: false,
				})
			}
		})
	}

	return ch, initial, unsub
}

func (h *Hub) GetBrowserState(sessionID string) *v1.BrowserPageState {
	h.browser.mu.Lock()
	defer h.browser.mu.Unlock()
	if e := h.browser.sessions[sessionID]; e != nil && e.state != nil {
		return proto.Clone(e.state).(*v1.BrowserPageState)
	}
	return &v1.BrowserPageState{
		SessionId:       sessionID,
		Active:          false,
		Controller:      v1.BrowserController_BROWSER_CONTROLLER_AI,
		ViewportWidth:   1280,
		ViewportHeight:  860,
		UpdatedAtUnixMs: time.Now().UnixMilli(),
	}
}

func (h *Hub) SendBrowserCommand(ctx context.Context, sessionID string, cmd *v1.BrowserCommand) (*v1.BrowserPageState, error) {
	if cmd == nil || sessionID == "" {
		return nil, errors.New("session_id and command are required")
	}
	cmd.SessionId = sessionID
	workerID := h.resolveBrowserWorker(ctx, sessionID)
	if workerID == "" {
		return nil, ErrBrowserSessionNotActive
	}
	if !h.sendBrowserCmdToWorker(workerID, cmd) {
		return nil, ErrBrowserSessionNotActive
	}

	// Update cached state immediately for responsive controller/close transitions;
	// the worker will publish the authoritative state right after executing the command.
	h.browser.mu.Lock()
	entry := h.browser.sessions[sessionID]
	var state *v1.BrowserPageState
	if entry != nil && entry.state != nil {
		if cmd.Kind == v1.BrowserCommandKind_BROWSER_COMMAND_KIND_SET_CONTROLLER &&
			(cmd.Controller == v1.BrowserController_BROWSER_CONTROLLER_AI ||
				cmd.Controller == v1.BrowserController_BROWSER_CONTROLLER_USER) {
			entry.state.Controller = cmd.Controller
			if cmd.Controller == v1.BrowserController_BROWSER_CONTROLLER_AI {
				entry.state.HandoffReason = ""
			}
			entry.state.UpdatedAtUnixMs = time.Now().UnixMilli()
		} else if cmd.Kind == v1.BrowserCommandKind_BROWSER_COMMAND_KIND_CLOSE_PAGE {
			entry.state.Active = false
			entry.state.HandoffReason = ""
			entry.latestFrame = nil
			entry.streamingOn = false
			entry.state.UpdatedAtUnixMs = time.Now().UnixMilli()
		}
		state = proto.Clone(entry.state).(*v1.BrowserPageState)
	}
	h.browser.mu.Unlock()

	if state == nil {
		state = h.GetBrowserState(sessionID)
	}
	return state, nil
}

func (h *Hub) onBrowserWorkerDisconnected(workerID string) {
	type disconnectedNotice struct {
		ev      *v1.BrowserStreamEvent
		targets []chan *v1.BrowserStreamEvent
	}
	var notices []disconnectedNotice
	now := time.Now().UnixMilli()

	h.browser.mu.Lock()
	for sid, entry := range h.browser.sessions {
		if entry.workerID != workerID {
			continue
		}
		entry.workerID = ""
		entry.streamingOn = false
		entry.latestFrame = nil
		if entry.state != nil && entry.state.Active {
			entry.state.Active = false
			entry.state.ErrorMessage = "工作节点已断开连接"
			entry.state.UpdatedAtUnixMs = now
			ev := &v1.BrowserStreamEvent{
				SessionId:       sid,
				State:           proto.Clone(entry.state).(*v1.BrowserPageState),
				TimestampUnixMs: now,
			}
			targets := make([]chan *v1.BrowserStreamEvent, 0, len(entry.subs))
			for _, ch := range entry.subs {
				targets = append(targets, ch)
			}
			notices = append(notices, disconnectedNotice{ev: ev, targets: targets})
		}
		if len(entry.subs) == 0 {
			delete(h.browser.sessions, sid)
		}
	}
	h.browser.mu.Unlock()

	for _, n := range notices {
		for _, ch := range n.targets {
			select {
			case ch <- proto.Clone(n.ev).(*v1.BrowserStreamEvent):
			default:
			}
		}
	}
}

func (h *Hub) resolveBrowserWorker(ctx context.Context, sessionID string) string {
	h.browser.mu.Lock()
	var wid string
	if e := h.browser.sessions[sessionID]; e != nil {
		wid = e.workerID
	}
	h.browser.mu.Unlock()

	if wid != "" && h.isWorkerOnline(wid) {
		return wid
	}
	// Fall back to the active run's worker or warm session affinity in the store.
	if sess, err := h.store.GetSession(ctx, sessionID); err == nil && sess != nil && sess.Summary != nil {
		if runID := sess.Summary.ActiveRunId; runID != "" {
			h.mu.Lock()
			runWid := h.runToWork[runID]
			h.mu.Unlock()
			if runWid != "" && h.isWorkerOnline(runWid) {
				return runWid
			}
			if rec, err := h.store.GetRun(ctx, runID); err == nil && rec != nil && rec.WorkerId != "" && h.isWorkerOnline(rec.WorkerId) {
				return rec.WorkerId
			}
		}
		if warmWid := sess.Summary.WarmWorkerId; warmWid != "" && h.isWorkerOnline(warmWid) {
			return warmWid
		}
	}
	return ""
}

func (h *Hub) isWorkerOnline(workerID string) bool {
	h.mu.Lock()
	w := h.workers[workerID]
	h.mu.Unlock()
	if w == nil {
		return false
	}
	w.mu.Lock()
	online := !w.closed
	w.mu.Unlock()
	return online
}

func (h *Hub) sendBrowserCmdToWorker(workerID string, cmd *v1.BrowserCommand) bool {
	h.mu.Lock()
	w := h.workers[workerID]
	h.mu.Unlock()
	if w == nil {
		return false
	}
	return w.Send(&v1.ControlToWorkerFrame{
		Frame: &v1.ControlToWorkerFrame_BrowserCommand{
			BrowserCommand: proto.Clone(cmd).(*v1.BrowserCommand),
		},
	})
}
