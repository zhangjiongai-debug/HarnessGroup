package scheduler

import (
	"context"
	"errors"
	"fmt"
	"strings"
	"sync"
	"sync/atomic"
	"time"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/bus"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/diag"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"google.golang.org/protobuf/proto"
)

var (
	ErrNoWorkerAvailable    = errors.New("no matching online worker available")
	ErrInvalidComputeTarget = errors.New("invalid compute target")
)

// ValidateComputeTarget rejects unimplemented or malformed compute targets before enqueueing (item 08).
func ValidateComputeTarget(target *v1.ComputeTarget) error {
	if target == nil || target.Kind == nil {
		return nil
	}
	switch t := target.Kind.(type) {
	case *v1.ComputeTarget_K8SEnvTemplateId:
		if strings.TrimSpace(t.K8SEnvTemplateId) != "" {
			return fmt.Errorf("%w: K8S 环境模板调度暂未支持，请改用 worker_id 或 label_selector", ErrInvalidComputeTarget)
		}
	case *v1.ComputeTarget_LabelSelector:
		sel := strings.TrimSpace(t.LabelSelector)
		if sel == "" {
			return nil
		}
		for _, part := range strings.Split(sel, ",") {
			part = strings.TrimSpace(part)
			if part == "" {
				return fmt.Errorf("%w: label_selector 含空表达式", ErrInvalidComputeTarget)
			}
			kv := strings.SplitN(part, "=", 2)
			if len(kv) != 2 || strings.TrimSpace(kv[0]) == "" || strings.TrimSpace(kv[1]) == "" {
				return fmt.Errorf("%w: label_selector %q 格式无效，应为 key=value（逗号分隔）", ErrInvalidComputeTarget, part)
			}
		}
	}
	return nil
}

type WorkerConn struct {
	ConnID              uint64
	WorkerID            string
	BootID              string
	Hostname            string
	OS                  string
	Arch                string
	Labels              map[string]string
	MaxConc             int32
	BuildVersion        string
	BuildCommit         string
	OneshotRunID        string
	InstanceID          string
	SandboxCapabilities *v1.SandboxCapabilities
	BrowserCapabilities *v1.BrowserCapabilities
	Quic                *QuicDirectInfo

	SendCh chan *v1.ControlToWorkerFrame

	mu            sync.Mutex
	activeRuns    map[string]map[string]bool
	cpuPercent    float64
	memoryBytes   uint64
	lastHeartbeat time.Time
	controlSeq    uint64
	closed        bool
	draining      bool
	updateStatus  *v1.UpdateStatus
}

func (w *WorkerConn) NextSeq() uint64 {
	return atomic.AddUint64(&w.controlSeq, 1)
}

// ClaimRefresh consumes a single run/profile grant, including across reconnects.
func (w *WorkerConn) ClaimRefresh(run, profile string) bool {
	w.mu.Lock()
	defer w.mu.Unlock()
	if w.closed || !w.activeRuns[run][profile] {
		return false
	}
	delete(w.activeRuns[run], profile)
	return true
}

func (w *WorkerConn) Send(frame *v1.ControlToWorkerFrame) bool {
	w.mu.Lock()
	if w.closed {
		w.mu.Unlock()
		return false
	}
	// ControlSeq is assigned exclusively in OpenTunnel's single writer loop (item 67).
	w.mu.Unlock()

	select {
	case w.SendCh <- frame:
		return true
	default:
		return false
	}
}

func (w *WorkerConn) Snapshot(instanceID string) *v1.WorkerNodeInfo {
	w.mu.Lock()
	defer w.mu.Unlock()
	labels := make(map[string]string, len(w.Labels))
	for k, v := range w.Labels {
		labels[k] = v
	}
	return &v1.WorkerNodeInfo{
		WorkerId:            w.WorkerID,
		Hostname:            w.Hostname,
		Os:                  w.OS,
		Arch:                w.Arch,
		Labels:              labels,
		MaxConcurrency:      w.MaxConc,
		ActiveRuns:          int32(len(w.activeRuns)),
		CpuPercent:          w.cpuPercent,
		MemoryBytes:         w.memoryBytes,
		LastHeartbeatUnixMs: w.lastHeartbeat.UnixMilli(),
		Online:              !w.closed,
		ConnectedInstanceId: instanceID,
		Version:             w.BuildVersion,
		BuildCommit:         w.BuildCommit,
		SandboxCapabilities: func() *v1.SandboxCapabilities {
			if w.SandboxCapabilities == nil {
				return nil
			}
			return proto.Clone(w.SandboxCapabilities).(*v1.SandboxCapabilities)
		}(),
		BrowserCapabilities: func() *v1.BrowserCapabilities {
			if w.BrowserCapabilities == nil {
				return nil
			}
			return proto.Clone(w.BrowserCapabilities).(*v1.BrowserCapabilities)
		}(),
		UpdateStatus: func() *v1.UpdateStatus {
			if w.updateStatus == nil {
				return nil
			}
			return proto.Clone(w.updateStatus).(*v1.UpdateStatus)
		}(),
	}
}

type queuedTask struct {
	bundle       *v1.TaskDispatchBundle
	warmWorkerID string
	enqueuedAt   time.Time
}

type Hub struct {
	instanceID string
	store      store.Store
	bus        *bus.EventBus

	mu               sync.Mutex
	nextConnID       uint64
	workers          map[string]*WorkerConn
	runToWork        map[string]string
	pending          []*queuedTask
	pendingCancels   map[string]string
	cancellingRuns   map[string]string
	turnHandler      func(*store.ReadyTurn)
	onRunTerminal    func(runID, sessionID string)
	workerUpdates    map[string]*workerUpdateRecord
	workspaceWaiters map[string]chan *v1.WorkspaceActionResponse
	browser          *BrowserBroker
	relay            *RelayBroker
}

func NewHub(instanceID string, st store.Store, eb *bus.EventBus) *Hub {
	return &Hub{
		instanceID:       instanceID,
		store:            st,
		bus:              eb,
		workers:          make(map[string]*WorkerConn),
		runToWork:        make(map[string]string),
		pendingCancels:   make(map[string]string),
		cancellingRuns:   make(map[string]string),
		workerUpdates:    make(map[string]*workerUpdateRecord),
		workspaceWaiters: make(map[string]chan *v1.WorkspaceActionResponse),
		browser:          NewBrowserBroker(),
		relay:            NewRelayBroker(),
	}
}

// SetTurnHandler wires deferred assembly without making the scheduler depend on RPC.
func (h *Hub) SetTurnHandler(handler func(*store.ReadyTurn)) {
	h.mu.Lock()
	h.turnHandler = handler
	h.mu.Unlock()
}

// SetOnRunTerminal registers a cleanup hook invoked when a run enters a terminal state (item 21).
func (h *Hub) SetOnRunTerminal(fn func(runID, sessionID string)) {
	h.mu.Lock()
	h.onRunTerminal = fn
	h.mu.Unlock()
}

func (h *Hub) notifyRunTerminal(runID, sessionID string) {
	h.mu.Lock()
	fn := h.onRunTerminal
	h.mu.Unlock()
	if fn != nil {
		fn(runID, sessionID)
	}
}

// TrackRecoveredRun restores run->worker ownership after control-plane restart (items 05/06).
func (h *Hub) TrackRecoveredRun(runID, workerID string) {
	if runID == "" || workerID == "" {
		return
	}
	h.mu.Lock()
	if _, exists := h.runToWork[runID]; !exists {
		h.runToWork[runID] = workerID
	}
	h.mu.Unlock()
}

// NotifyWorkerWritable wakes pending dispatch and cancel retries after tunnel SendCh drains (items 06/45).
func (h *Hub) NotifyWorkerWritable(w *WorkerConn) {
	if w == nil {
		return
	}
	h.mu.Lock()
	h.flushPendingCancelsLocked(w)
	h.drainPendingLocked()
	h.mu.Unlock()
}

func (h *Hub) DispatchNext(turn *store.ReadyTurn) {
	if turn == nil {
		return
	}
	h.mu.Lock()
	handler := h.turnHandler
	h.mu.Unlock()
	// Credential refresh and model resolution must not block the worker tunnel.
	go handler(turn)
}

func (h *Hub) InstanceID() string {
	return h.instanceID
}

func (h *Hub) OnlineCount() int32 {
	h.mu.Lock()
	defer h.mu.Unlock()
	return int32(len(h.workers))
}

func (h *Hub) Register(hello *v1.WorkerHello) *WorkerConn {
	maxConc := hello.MaxConcurrency
	if maxConc <= 0 {
		maxConc = 4
	}
	labels := make(map[string]string, len(hello.Labels)+2)
	for k, v := range hello.Labels {
		labels[k] = v
	}
	quicInfo := parseQuicDirectInfo(hello.WorkerId, hello.Hostname, hello.Os, hello.Arch, labels)
	// Never expose the QUIC direct authentication token in public worker labels.
	delete(labels, "quic_token")
	if quicInfo != nil {
		labels["quic_enabled"] = "true"
	}
	if hello.Os != "" {
		labels["os"] = strings.ToLower(hello.Os)
	}
	if hello.Arch != "" {
		labels["arch"] = strings.ToLower(hello.Arch)
	}

	bootID := strings.TrimSpace(hello.Labels["boot_id"])
	isDraining := strings.EqualFold(strings.TrimSpace(hello.Labels["draining"]), "true")

	h.mu.Lock()
	h.nextConnID++
	conn := &WorkerConn{
		ConnID:       h.nextConnID,
		WorkerID:     hello.WorkerId,
		BootID:       bootID,
		Hostname:     hello.Hostname,
		OS:           hello.Os,
		Arch:         hello.Arch,
		Labels:       labels,
		MaxConc:      maxConc,
		BuildVersion: hello.BuildVersion,
		BuildCommit:  hello.BuildCommit,
		OneshotRunID: hello.OneshotRunId,
		InstanceID:   h.instanceID,
		Quic:         quicInfo,
		SandboxCapabilities: func() *v1.SandboxCapabilities {
			if hello.SandboxCapabilities == nil {
				return nil
			}
			return proto.Clone(hello.SandboxCapabilities).(*v1.SandboxCapabilities)
		}(),
		BrowserCapabilities: func() *v1.BrowserCapabilities {
			if hello.BrowserCapabilities == nil {
				return nil
			}
			return proto.Clone(hello.BrowserCapabilities).(*v1.BrowserCapabilities)
		}(),
		SendCh:        make(chan *v1.ControlToWorkerFrame, 256),
		activeRuns:    make(map[string]map[string]bool),
		lastHeartbeat: time.Now(),
		draining:      isDraining,
	}
	var restartedOrphans []string
	if prev, ok := h.workers[hello.WorkerId]; ok {
		prev.mu.Lock()
		prev.closed = true
		restarted := bootID != "" && prev.BootID != "" && bootID != prev.BootID
		if restarted {
			// Worker restarted with a new process boot_id; fail prior active runs immediately (item 07).
			for r := range prev.activeRuns {
				restartedOrphans = append(restartedOrphans, r)
				delete(h.runToWork, r)
				delete(h.pendingCancels, r)
				delete(h.cancellingRuns, r)
			}
			for r, wid := range h.runToWork {
				if wid == hello.WorkerId {
					restartedOrphans = append(restartedOrphans, r)
					delete(h.runToWork, r)
					delete(h.pendingCancels, r)
					delete(h.cancellingRuns, r)
				}
			}
		} else {
			for r := range prev.activeRuns {
				conn.activeRuns[r] = prev.activeRuns[r]
			}
		}
		prev.mu.Unlock()
	}
	_, replaced := h.workers[hello.WorkerId]
	h.workers[hello.WorkerId] = conn
	diag.Log("worker_connected", map[string]any{
		"worker_id":                    hello.WorkerId,
		"boot_id":                      bootID,
		"conn_id":                      conn.ConnID,
		"hostname":                     hello.Hostname,
		"os":                           hello.Os,
		"arch":                         hello.Arch,
		"build_version":                hello.BuildVersion,
		"build_commit":                 hello.BuildCommit,
		"draining":                     isDraining,
		"replaced_previous_connection": replaced,
	})
	h.onWorkerRegisteredLocked(conn)
	// Re-enqueue any in-flight cancels for this worker on reconnect (item 06).
	for runID, wid := range h.cancellingRuns {
		if wid == conn.WorkerID {
			h.pendingCancels[runID] = wid
		}
	}
	h.flushPendingCancelsLocked(conn)
	h.drainPendingLocked()
	h.mu.Unlock()

	for _, runID := range restartedOrphans {
		h.failOrphanedRun(runID, hello.WorkerId)
	}
	return conn
}

// Unregister removes a disconnected worker connection. If the worker did not immediately reconnect
// under a newer ConnID, any in-flight runs on it are marked FAILED_WORKER_LOST after gracePeriod.
func (h *Hub) Unregister(conn *WorkerConn, gracePeriod time.Duration) {
	conn.mu.Lock()
	conn.closed = true
	conn.mu.Unlock()

	checkAndFail := func() {
		h.mu.Lock()
		cur, exists := h.workers[conn.WorkerID]
		if exists && cur.ConnID != conn.ConnID {
			// Worker already reconnected with a newer tunnel stream!
			h.mu.Unlock()
			return
		}
		if exists && cur.ConnID == conn.ConnID {
			delete(h.workers, conn.WorkerID)
		}
		var orphaned []string
		for runID, wid := range h.runToWork {
			if wid == conn.WorkerID {
				orphaned = append(orphaned, runID)
				delete(h.runToWork, runID)
				delete(h.cancellingRuns, runID)
			}
		}
		h.mu.Unlock()

		for _, runID := range orphaned {
			h.failOrphanedRun(runID, conn.WorkerID)
		}
		h.onBrowserWorkerDisconnected(conn.WorkerID)
		h.onRelayWorkerDisconnected(conn.WorkerID)
		diag.Log("worker_disconnected", map[string]any{
			"worker_id":     conn.WorkerID,
			"conn_id":       conn.ConnID,
			"build_version": conn.BuildVersion,
			"orphaned_runs": orphaned,
			"grace_ms":      gracePeriod.Milliseconds(),
		})
	}

	if gracePeriod <= 0 {
		checkAndFail()
	} else {
		time.AfterFunc(gracePeriod, checkAndFail)
	}
}

func (h *Hub) failOrphanedRun(runID, workerID string) {
	ctx := context.Background()
	rec, err := h.store.GetRun(ctx, runID)
	if err != nil {
		return
	}
	switch rec.Status {
	case v1.RunStatus_RUN_STATUS_COMPLETED,
		v1.RunStatus_RUN_STATUS_FAILED,
		v1.RunStatus_RUN_STATUS_CANCELLED,
		v1.RunStatus_RUN_STATUS_FAILED_WORKER_LOST,
		v1.RunStatus_RUN_STATUS_PAUSED:
		return
	}
	now := time.Now().UnixMilli()
	msg := fmt.Sprintf("worker %s disconnected and exceeded lease timeout", workerID)
	next, err := h.store.UpdateRunStatus(ctx, runID, v1.RunStatus_RUN_STATUS_FAILED_WORKER_LOST, workerID, msg, now)
	if err != nil {
		return
	}
	h.DispatchNext(next)
	ev := &v1.RunEvent{
		RunId:           runID,
		SessionId:       rec.SessionId,
		Seq:             rec.LatestSeq + 1,
		TimestampUnixMs: now,
		Payload: &v1.RunEvent_RunFailed{
			RunFailed: &v1.RunFailed{
				Code:      "WORKER_LOST",
				Message:   msg,
				Retryable: true,
			},
		},
	}
	_ = h.store.AppendRunEvents(ctx, []*v1.RunEvent{ev})
	h.bus.Publish(ev)
	h.notifyRunTerminal(runID, rec.SessionId)
}

func (h *Hub) UpdateHeartbeat(workerID string, hb *v1.WorkerHeartbeat) {
	h.mu.Lock()
	w, ok := h.workers[workerID]
	if !ok {
		h.mu.Unlock()
		return
	}
	w.mu.Lock()
	w.lastHeartbeat = time.Now()
	w.cpuPercent = hb.CpuPercent
	w.memoryBytes = hb.MemoryBytes
	w.mu.Unlock()
	// Periodic fallback wakeup for queued tasks and pending cancels (items 06/45).
	h.flushPendingCancelsLocked(w)
	if len(h.pending) > 0 {
		h.drainPendingLocked()
	}
	h.mu.Unlock()
}

func (h *Hub) StartReaper(ctx context.Context, leaseTimeout time.Duration) {
	if leaseTimeout <= 0 {
		leaseTimeout = 30 * time.Second
	}
	ticker := time.NewTicker(5 * time.Second)
	go func() {
		defer ticker.Stop()
		for {
			select {
			case <-ctx.Done():
				return
			case <-ticker.C:
				now := time.Now()
				var stale []*WorkerConn
				h.mu.Lock()
				for _, w := range h.workers {
					w.mu.Lock()
					expired := now.Sub(w.lastHeartbeat) > leaseTimeout
					w.mu.Unlock()
					if expired {
						stale = append(stale, w)
					} else {
						h.flushPendingCancelsLocked(w)
					}
				}
				if len(h.pending) > 0 {
					h.drainPendingLocked()
				}
				h.mu.Unlock()
				for _, w := range stale {
					h.Unregister(w, 0)
				}
			}
		}
	}()
}

func (h *Hub) ListWorkers() []*v1.WorkerNodeInfo {
	h.mu.Lock()
	list := make([]*WorkerConn, 0, len(h.workers))
	for _, w := range h.workers {
		list = append(list, w)
	}
	h.mu.Unlock()

	out := make([]*v1.WorkerNodeInfo, 0, len(list))
	for _, w := range list {
		out = append(out, w.Snapshot(h.instanceID))
	}
	return out
}

// Dispatch routes a TaskDispatchBundle to a matching online worker immediately,
// or queues it until a matching worker connects or frees a concurrency slot.
func (h *Hub) Dispatch(bundle *v1.TaskDispatchBundle, warmWorkerID string) (dispatchedWorkerID string, queued bool) {
	h.mu.Lock()
	defer h.mu.Unlock()

	// Deduplicate against already-dispatched or already-queued runs (item 45).
	if wid, active := h.runToWork[bundle.RunId]; active {
		return wid, false
	}
	for _, qt := range h.pending {
		if qt.bundle.RunId == bundle.RunId {
			return "", true
		}
	}

	if w := h.pickWorkerLocked(bundle, warmWorkerID); w != nil {
		if h.assignToWorkerLocked(w, bundle) {
			return w.WorkerID, false
		}
	}
	diag.Log("run_queued", map[string]any{
		"run_id":         bundle.RunId,
		"session_id":     bundle.SessionId,
		"warm_worker_id": warmWorkerID,
		"pending_before": len(h.pending),
	})
	h.pending = append(h.pending, &queuedTask{
		bundle:       bundle,
		warmWorkerID: warmWorkerID,
		enqueuedAt:   time.Now(),
	})
	return "", true
}

func (h *Hub) CompleteRun(workerID, runID string, next *store.ReadyTurn) {
	diag.Log("run_released", map[string]any{"run_id": runID, "worker_id": workerID})
	h.mu.Lock()
	delete(h.runToWork, runID)
	delete(h.pendingCancels, runID)
	delete(h.cancellingRuns, runID)
	if w, ok := h.workers[workerID]; ok {
		w.mu.Lock()
		delete(w.activeRuns, runID)
		w.mu.Unlock()
	}
	h.drainPendingLocked()
	h.mu.Unlock()
	h.DispatchNext(next)
}

func (h *Hub) SendInterruptResolution(res *v1.InterruptResolution) error {
	h.mu.Lock()
	wid := h.runToWork[res.RunId]
	h.mu.Unlock()
	// A restarted control plane may only have the durable worker assignment.
	if wid == "" {
		rec, err := h.store.GetRun(context.Background(), res.RunId)
		if err != nil || rec.FinishedAtUnixMs != 0 {
			return ErrNoWorkerAvailable
		}
		wid = rec.WorkerId
	}
	h.mu.Lock()
	w := h.workers[wid]
	h.mu.Unlock()
	if w == nil {
		return ErrNoWorkerAvailable
	}
	if !w.Send(&v1.ControlToWorkerFrame{
		Frame: &v1.ControlToWorkerFrame_ResolveInterrupt{ResolveInterrupt: res},
	}) {
		return errors.New("failed to enqueue interrupt resolution to worker tunnel")
	}
	return nil
}

func (h *Hub) SendRevokeGrant(cmd *v1.RevokeSessionGrantCommand) {
	if cmd == nil {
		return
	}
	var targets []*WorkerConn
	if cmd.RunId != "" {
		h.mu.Lock()
		wid := h.runToWork[cmd.RunId]
		h.mu.Unlock()
		if wid == "" {
			if rec, err := h.store.GetRun(context.Background(), cmd.RunId); err == nil && rec.FinishedAtUnixMs == 0 {
				wid = rec.WorkerId
			}
		}
		if wid != "" {
			h.mu.Lock()
			if w := h.workers[wid]; w != nil {
				targets = append(targets, w)
			}
			h.mu.Unlock()
		}
	} else {
		h.mu.Lock()
		for _, w := range h.workers {
			targets = append(targets, w)
		}
		h.mu.Unlock()
	}
	for _, w := range targets {
		w.Send(&v1.ControlToWorkerFrame{
			Frame: &v1.ControlToWorkerFrame_RevokeGrant{RevokeGrant: proto.Clone(cmd).(*v1.RevokeSessionGrantCommand)},
		})
	}
}

func (h *Hub) SendRetryMcp(runID, serverID string) error {
	return h.sendRunControl(runID, &v1.ControlToWorkerFrame{Frame: &v1.ControlToWorkerFrame_RetryMcp{RetryMcp: &v1.RetryMcpServerCommand{RunId: runID, ServerId: serverID}}})
}
func (h *Hub) CancelBackgroundTask(req *v1.CancelBackgroundTaskRequest) error {
	return h.sendRunControl(req.RunId, &v1.ControlToWorkerFrame{Frame: &v1.ControlToWorkerFrame_CancelTask{CancelTask: req}})
}
func (h *Hub) sendRunControl(runID string, frame *v1.ControlToWorkerFrame) error {
	h.mu.Lock()
	wid := h.runToWork[runID]
	h.mu.Unlock()
	if wid == "" {
		rec, err := h.store.GetRun(context.Background(), runID)
		if err != nil || rec.FinishedAtUnixMs != 0 {
			return ErrNoWorkerAvailable
		}
		wid = rec.WorkerId
	}
	h.mu.Lock()
	w := h.workers[wid]
	h.mu.Unlock()
	if w == nil {
		return ErrNoWorkerAvailable
	}
	if !w.Send(frame) {
		return errors.New("failed to enqueue worker control")
	}
	return nil
}

func (h *Hub) flushPendingCancelsLocked(w *WorkerConn) {
	if w == nil || len(h.pendingCancels) == 0 {
		return
	}
	for runID, wid := range h.pendingCancels {
		if wid != w.WorkerID {
			continue
		}
		if w.Send(&v1.ControlToWorkerFrame{
			Frame: &v1.ControlToWorkerFrame_CancelRunId{CancelRunId: runID},
		}) {
			delete(h.pendingCancels, runID)
		}
	}
}

func (h *Hub) CancelRun(runID string) (cancelledQueued bool, err error) {
	h.mu.Lock()
	for i, qt := range h.pending {
		if qt.bundle.RunId == runID {
			h.pending = append(h.pending[:i], h.pending[i+1:]...)
			h.mu.Unlock()
			return true, nil
		}
	}
	wid := h.runToWork[runID]
	h.mu.Unlock()

	if wid == "" && h.store != nil {
		if rec, gerr := h.store.GetRun(context.Background(), runID); gerr == nil && rec.FinishedAtUnixMs == 0 && rec.WorkerId != "" {
			wid = rec.WorkerId
		}
	}

	h.mu.Lock()
	w := h.workers[wid]
	workerClosed := false
	if w != nil {
		w.mu.Lock()
		workerClosed = w.closed
		w.mu.Unlock()
	}
	if w == nil || workerClosed {
		if wid != "" {
			h.pendingCancels[runID] = wid
			h.cancellingRuns[runID] = wid
		}
		h.mu.Unlock()
		return false, ErrNoWorkerAvailable
	}
	h.cancellingRuns[runID] = wid
	sent := w.Send(&v1.ControlToWorkerFrame{
		Frame: &v1.ControlToWorkerFrame_CancelRunId{CancelRunId: runID},
	})
	if !sent {
		// Worker is online but SendCh is saturated; record for immediate retry on drain/reconnect (item 06).
		h.pendingCancels[runID] = wid
	} else {
		delete(h.pendingCancels, runID)
	}
	h.mu.Unlock()
	return false, nil
}

// QueueDetail describes only tasks waiting for dispatch. Later turns waiting
// for the session owner are not in pending and must not get a worker warning.
func (h *Hub) QueueDetail(runID string) string {
	h.mu.Lock()
	defer h.mu.Unlock()
	for _, task := range h.pending {
		b := task.bundle
		if b.RunId != runID {
			continue
		}
		if h.pickWorkerLocked(b, task.warmWorkerID) != nil {
			// A free slot does not guarantee that the tunnel can accept a send.
			return "已排队，派发到工作节点后将自动执行"
		}
		if h.pickWorkerForWorkspaceActionLocked(b.Target, task.warmWorkerID) != nil {
			return "工作节点繁忙，有空闲名额后将自动执行"
		}
		if id := strings.TrimSpace(b.Target.GetWorkerId()); id != "" {
			if w := h.workers[id]; w != nil {
				w.mu.Lock()
				draining := !w.closed && w.draining
				w.mu.Unlock()
				if draining {
					return "指定工作节点暂不接收任务，恢复后将自动执行"
				}
			}
			return "指定工作节点离线，节点可用后将自动执行"
		}
		for _, w := range h.workers {
			if h.workerOnline(w) {
				return "没有匹配的工作节点，匹配的节点可用后将自动执行"
			}
		}
		if len(h.workers) == 0 {
			return "没有在线的工作节点，节点上线并空闲后将自动执行"
		}
		return "工作节点暂不可用，恢复后将自动执行"
	}
	return ""
}

func (h *Hub) drainPendingLocked() {
	if len(h.pending) == 0 {
		return
	}
	remaining := h.pending[:0]
	for _, qt := range h.pending {
		if w := h.pickWorkerLocked(qt.bundle, qt.warmWorkerID); w != nil && h.assignToWorkerLocked(w, qt.bundle) {
			diag.Log("run_dequeued", map[string]any{
				"run_id":    qt.bundle.RunId,
				"worker_id": w.WorkerID,
				"wait_ms":   time.Since(qt.enqueuedAt).Milliseconds(),
			})
			go func(runID, workerID string) {
				_, _ = h.store.UpdateRunStatus(context.Background(), runID, v1.RunStatus_RUN_STATUS_MATERIALIZING, workerID, "", 0)
			}(qt.bundle.RunId, w.WorkerID)
			continue
		}
		remaining = append(remaining, qt)
	}
	h.pending = remaining
}

func (h *Hub) assignToWorkerLocked(w *WorkerConn, bundle *v1.TaskDispatchBundle) bool {
	w.mu.Lock()
	if w.closed || w.draining || int32(len(w.activeRuns)) >= w.MaxConc {
		w.mu.Unlock()
		return false
	}
	profiles := map[string]bool{}
	m := bundle.Models
	for _, ep := range []*v1.ModelEndpoint{m.GetMain(), m.GetEvaluator(), m.GetLightweight(), m.GetAuxiliary(), m.GetSubagentLight()} {
		if ep.GetKind() == v1.ProviderKind_PROVIDER_KIND_CHATGPT && ep.ProfileId != "" {
			profiles[ep.ProfileId] = true
		}
	}
	w.activeRuns[bundle.RunId] = profiles
	w.mu.Unlock()

	if !w.Send(&v1.ControlToWorkerFrame{
		Frame: &v1.ControlToWorkerFrame_DispatchRun{DispatchRun: bundle},
	}) {
		w.mu.Lock()
		delete(w.activeRuns, bundle.RunId)
		w.mu.Unlock()
		return false
	}
	h.runToWork[bundle.RunId] = w.WorkerID
	if h.store != nil {
		go func(runID string) {
			_ = h.store.MarkRunDispatched(context.Background(), runID)
		}(bundle.RunId)
	}
	diag.Log("run_assigned", map[string]any{
		"run_id":       bundle.RunId,
		"session_id":   bundle.SessionId,
		"worker_id":    w.WorkerID,
		"compact":      bundle.GetCompactContext(),
		"chat_only":    bundle.ChatOnly,
		"continue_run": bundle.ContinueRun,
	})
	return true
}

func (h *Hub) pickWorkerLocked(bundle *v1.TaskDispatchBundle, warmWorkerID string) *WorkerConn {
	// 1. Oneshot worker specifically launched for this run_id.
	for _, w := range h.workers {
		if w.OneshotRunID != "" && w.OneshotRunID == bundle.RunId && h.workerHasSlot(w) {
			return w
		}
	}

	var explicitID, selector string
	if bundle.Target != nil {
		switch t := bundle.Target.Kind.(type) {
		case *v1.ComputeTarget_WorkerId:
			explicitID = strings.TrimSpace(t.WorkerId)
		case *v1.ComputeTarget_LabelSelector:
			selector = strings.TrimSpace(t.LabelSelector)
		}
	}

	// 2. Explicit worker_id target.
	if explicitID != "" {
		if w, ok := h.workers[explicitID]; ok && h.workerHasSlot(w) {
			return w
		}
		return nil
	}

	// 3. 15-minute soft affinity warm worker cache hit.
	if warmWorkerID != "" {
		if w, ok := h.workers[warmWorkerID]; ok && w.OneshotRunID == "" && h.workerHasSlot(w) && matchesSelector(w.Labels, selector) {
			return w
		}
	}

	// 4. Least-loaded worker matching label_selector.
	var best *WorkerConn
	bestRatio := 2.0
	for _, w := range h.workers {
		if w.OneshotRunID != "" || !h.workerHasSlot(w) || !matchesSelector(w.Labels, selector) {
			continue
		}
		w.mu.Lock()
		ratio := float64(len(w.activeRuns)) / float64(w.MaxConc)
		w.mu.Unlock()
		if best == nil || ratio < bestRatio || (ratio == bestRatio && w.WorkerID < best.WorkerID) {
			best = w
			bestRatio = ratio
		}
	}
	return best
}

func (h *Hub) workerHasSlot(w *WorkerConn) bool {
	w.mu.Lock()
	defer w.mu.Unlock()
	return !w.closed && !w.draining && int32(len(w.activeRuns)) < w.MaxConc
}

func (h *Hub) workerOnline(w *WorkerConn) bool {
	w.mu.Lock()
	defer w.mu.Unlock()
	return !w.closed && !w.draining
}

func (h *Hub) pickWorkerForWorkspaceActionLocked(target *v1.ComputeTarget, warmWorkerID string) *WorkerConn {
	var explicitID, selector string
	if target != nil {
		switch t := target.Kind.(type) {
		case *v1.ComputeTarget_WorkerId:
			explicitID = strings.TrimSpace(t.WorkerId)
		case *v1.ComputeTarget_LabelSelector:
			selector = strings.TrimSpace(t.LabelSelector)
		}
	}
	if explicitID != "" {
		if w, ok := h.workers[explicitID]; ok && h.workerOnline(w) {
			return w
		}
		return nil
	}
	if warmWorkerID != "" {
		if w, ok := h.workers[warmWorkerID]; ok && w.OneshotRunID == "" && h.workerOnline(w) && matchesSelector(w.Labels, selector) {
			return w
		}
	}
	var best *WorkerConn
	bestRatio := 2.0
	for _, w := range h.workers {
		if w.OneshotRunID != "" || !h.workerOnline(w) || !matchesSelector(w.Labels, selector) {
			continue
		}
		w.mu.Lock()
		ratio := float64(len(w.activeRuns)) / float64(w.MaxConc)
		w.mu.Unlock()
		if best == nil || ratio < bestRatio || (ratio == bestRatio && w.WorkerID < best.WorkerID) {
			best = w
			bestRatio = ratio
		}
	}
	return best
}

// ExecuteWorkspaceAction sends a synchronous workspace operation (checkpoint capture,
// restore/revert, or Git command) to an online worker over the reverse tunnel and awaits its result.
func (h *Hub) ExecuteWorkspaceAction(
	ctx context.Context,
	req *v1.WorkspaceActionRequest,
	target *v1.ComputeTarget,
	warmWorkerID string,
) (*v1.WorkspaceActionResponse, error) {
	if req == nil || req.ActionId == "" {
		return nil, errors.New("workspace action requires action_id")
	}
	if err := ValidateComputeTarget(target); err != nil {
		return nil, err
	}
	ch := make(chan *v1.WorkspaceActionResponse, 1)
	h.mu.Lock()
	w := h.pickWorkerForWorkspaceActionLocked(target, warmWorkerID)
	if w == nil {
		h.mu.Unlock()
		return nil, ErrNoWorkerAvailable
	}
	if w.Labels["exact_workspace_paths"] != "v1" {
		// Early Workers trim restore and backup paths and interpret Git pathspecs.
		unsafe := func(p string) bool {
			return strings.TrimSpace(p) != p || strings.ContainsAny(p, "*?[") || strings.HasPrefix(p, ":")
		}
		for _, target := range req.RestoreTargets {
			if unsafe(target.RelativePath) {
				h.mu.Unlock()
				return nil, errors.New("请先升级 Worker 以无损恢复该路径")
			}
		}
		for _, p := range req.GetGitAction().GetPaths() {
			if unsafe(p) {
				h.mu.Unlock()
				return nil, errors.New("请先升级 Worker 以无损操作该 Git 路径")
			}
		}
	}
	h.workspaceWaiters[req.ActionId] = ch
	h.mu.Unlock()

	defer func() {
		h.mu.Lock()
		delete(h.workspaceWaiters, req.ActionId)
		h.mu.Unlock()
	}()

	if !w.Send(&v1.ControlToWorkerFrame{
		Frame: &v1.ControlToWorkerFrame_WorkspaceAction{WorkspaceAction: req},
	}) {
		return nil, errors.New("failed to enqueue workspace action to worker tunnel")
	}

	select {
	case resp := <-ch:
		return resp, nil
	case <-ctx.Done():
		return nil, ctx.Err()
	}
}

func (h *Hub) CompleteWorkspaceAction(resp *v1.WorkspaceActionResponse) {
	if resp == nil || resp.ActionId == "" {
		return
	}
	h.mu.Lock()
	ch := h.workspaceWaiters[resp.ActionId]
	h.mu.Unlock()
	if ch != nil {
		select {
		case ch <- resp:
		default:
		}
	}
}

func matchesSelector(labels map[string]string, selector string) bool {
	if selector == "" {
		return true
	}
	for _, part := range strings.Split(selector, ",") {
		part = strings.TrimSpace(part)
		if part == "" {
			return false
		}
		kv := strings.SplitN(part, "=", 2)
		if len(kv) != 2 {
			return false
		}
		k := strings.TrimSpace(kv[0])
		v := strings.TrimSpace(kv[1])
		if k == "" || v == "" || !strings.EqualFold(labels[k], v) {
			return false
		}
	}
	return true
}
