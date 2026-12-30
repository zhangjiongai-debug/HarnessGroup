package scheduler

import (
	"context"
	"encoding/json"
	"errors"
	"sort"
	"strings"
	"sync"
	"time"

	"github.com/google/uuid"
)

var (
	ErrRelayWorkerOffline  = errors.New("工作节点未建立控制层中继通道")
	ErrRelayStreamNotFound = errors.New("中继流不存在或已关闭")
	ErrRelayStreamClosed   = errors.New("中继流已关闭")
	ErrRelayOpenTimeout    = errors.New("等待工作节点响应超时")
	ErrRelayQueueFull      = errors.New("中继通道发送缓冲区已满")
)

const (
	RelayWireKeepalive   byte = 0
	RelayWireControlJSON byte = 1
	RelayWireData        byte = 2
)

// RelayControlMsg is the JSON payload carried in RelayWireControlJSON frames.
type RelayControlMsg struct {
	Op                string   `json:"op"`
	StreamID          string   `json:"stream_id,omitempty"`
	WorkerID          string   `json:"worker_id,omitempty"`
	Kind              string   `json:"kind,omitempty"`
	SessionID         string   `json:"session_id,omitempty"`
	TargetHost        string   `json:"target_host,omitempty"`
	TargetPort        uint16   `json:"target_port,omitempty"`
	Cwd               string   `json:"cwd,omitempty"`
	Cols              uint16   `json:"cols,omitempty"`
	Rows              uint16   `json:"rows,omitempty"`
	Shell             string   `json:"shell,omitempty"`
	Ok                bool     `json:"ok,omitempty"`
	Code              string   `json:"code,omitempty"`
	Error             string   `json:"error,omitempty"`
	ExitCode          int32    `json:"exit_code,omitempty"`
	QuicDirectEnabled *bool    `json:"quic_direct_enabled,omitempty"`
	RunIDs            []string `json:"run_ids,omitempty"`
	SinceUnixMs       int64    `json:"since_unix_ms,omitempty"`
	UntilUnixMs       int64    `json:"until_unix_ms,omitempty"`
	MaxBytes          int      `json:"max_bytes,omitempty"`
	ClientAddrs       []string `json:"client_addrs,omitempty"`
	WorkerAddrs       []string `json:"worker_addrs,omitempty"`
}

// RelayWireFrame is a single framed message queued to either a worker or a client.
type RelayWireFrame struct {
	Type    byte
	Payload []byte
}

// RelayWorkerConn represents a worker's active reverse HTTP relay stream.
type RelayWorkerConn struct {
	ID       uint64
	WorkerID string
	SendCh   chan RelayWireFrame
	done     chan struct{}
	once     sync.Once
}

func (c *RelayWorkerConn) Close() {
	c.once.Do(func() {
		close(c.done)
	})
}

func (c *RelayWorkerConn) Done() <-chan struct{} {
	return c.done
}

func (c *RelayWorkerConn) Send(frame RelayWireFrame) bool {
	select {
	case <-c.done:
		return false
	default:
	}
	select {
	case c.SendCh <- frame:
		return true
	case <-c.done:
		return false
	default:
		return false
	}
}

// RelayStream represents a single multiplexed PTY or port_forward session
// bridged between a client HTTP response stream and a worker relay connection.
type RelayStream struct {
	StreamID  string
	WorkerID  string
	SessionID string
	Kind      string
	DownCh    chan RelayWireFrame
	ackCh     chan RelayControlMsg
	done      chan struct{}
	once      sync.Once
}

func (s *RelayStream) Close() {
	s.once.Do(func() {
		close(s.done)
	})
}

func (s *RelayStream) Done() <-chan struct{} {
	return s.done
}

type RelayBroker struct {
	mu           sync.Mutex
	nextID       uint64
	workers      map[string]*RelayWorkerConn
	streams      map[string]*RelayStream
	punchWaiters map[string]chan RelayControlMsg
}

func NewRelayBroker() *RelayBroker {
	return &RelayBroker{
		workers:      make(map[string]*RelayWorkerConn),
		streams:      make(map[string]*RelayStream),
		punchWaiters: make(map[string]chan RelayControlMsg),
	}
}

// RegisterRelayWorker attaches a worker's reverse relay stream.
func (h *Hub) RegisterRelayWorker(workerID string) *RelayWorkerConn {
	h.relay.mu.Lock()
	h.relay.nextID++
	conn := &RelayWorkerConn{
		ID:       h.relay.nextID,
		WorkerID: workerID,
		SendCh:   make(chan RelayWireFrame, 512),
		done:     make(chan struct{}),
	}
	if prev, ok := h.relay.workers[workerID]; ok {
		prev.Close()
	}
	h.relay.workers[workerID] = conn
	h.relay.mu.Unlock()
	return conn
}

// UnregisterRelayWorker detaches a worker's reverse relay stream and closes
// any in-flight client relay streams bound to that worker if no newer conn replaced it.
func (h *Hub) UnregisterRelayWorker(conn *RelayWorkerConn) {
	if conn == nil {
		return
	}
	conn.Close()
	h.relay.mu.Lock()
	cur, ok := h.relay.workers[conn.WorkerID]
	if ok && cur.ID == conn.ID {
		delete(h.relay.workers, conn.WorkerID)
		for id, st := range h.relay.streams {
			if st.WorkerID == conn.WorkerID {
				st.Close()
				delete(h.relay.streams, id)
			}
		}
	}
	h.relay.mu.Unlock()
}

func (h *Hub) onRelayWorkerDisconnected(workerID string) {
	h.relay.mu.Lock()
	if conn, ok := h.relay.workers[workerID]; ok {
		conn.Close()
		delete(h.relay.workers, workerID)
	}
	for id, st := range h.relay.streams {
		if st.WorkerID == workerID {
			st.Close()
			delete(h.relay.streams, id)
		}
	}
	h.relay.mu.Unlock()
}

// BroadcastRelayControl pushes a JSON control frame (e.g. quic_config) to all connected relay workers.
func (h *Hub) BroadcastRelayControl(msg RelayControlMsg) {
	payload, err := json.Marshal(msg)
	if err != nil {
		return
	}
	frame := RelayWireFrame{Type: RelayWireControlJSON, Payload: payload}
	h.relay.mu.Lock()
	conns := make([]*RelayWorkerConn, 0, len(h.relay.workers))
	for _, c := range h.relay.workers {
		conns = append(conns, c)
	}
	h.relay.mu.Unlock()
	for _, c := range conns {
		c.Send(frame)
	}
}

// RelayWorkerInfo summarizes an online worker that can serve control-plane relay streams.
type RelayWorkerInfo struct {
	WorkerID   string `json:"worker_id"`
	Hostname   string `json:"hostname"`
	OS         string `json:"os"`
	Arch       string `json:"arch"`
	RelayReady bool   `json:"relay_ready"`
}

// ListRelayWorkers lists online non-oneshot workers with their relay readiness.
func (h *Hub) ListRelayWorkers() []RelayWorkerInfo {
	h.relay.mu.Lock()
	ready := make(map[string]bool, len(h.relay.workers))
	for wid := range h.relay.workers {
		ready[wid] = true
	}
	h.relay.mu.Unlock()

	h.mu.Lock()
	out := make([]RelayWorkerInfo, 0, len(h.workers))
	for _, w := range h.workers {
		if w.OneshotRunID != "" || !h.workerOnline(w) {
			continue
		}
		out = append(out, RelayWorkerInfo{
			WorkerID:   w.WorkerID,
			Hostname:   w.Hostname,
			OS:         w.OS,
			Arch:       w.Arch,
			RelayReady: ready[w.WorkerID],
		})
	}
	h.mu.Unlock()
	sort.Slice(out, func(i, j int) bool {
		return out[i].WorkerID < out[j].WorkerID
	})
	return out
}

// ResolveRelayWorker resolves the target online worker with an active relay connection.
func (h *Hub) ResolveRelayWorker(ctx context.Context, sessionID, workerID string) string {
	workerID = strings.TrimSpace(workerID)
	sessionID = strings.TrimSpace(sessionID)

	hasRelay := func(wid string) bool {
		if wid == "" {
			return false
		}
		h.relay.mu.Lock()
		_, ok := h.relay.workers[wid]
		h.relay.mu.Unlock()
		return ok
	}

	if workerID != "" {
		if hasRelay(workerID) {
			return workerID
		}
		return ""
	}

	if sessionID != "" {
		if resolved := h.resolveBrowserWorker(ctx, sessionID); hasRelay(resolved) {
			return resolved
		}
	}

	h.relay.mu.Lock()
	ready := make(map[string]bool, len(h.relay.workers))
	for wid := range h.relay.workers {
		ready[wid] = true
	}
	h.relay.mu.Unlock()

	h.mu.Lock()
	defer h.mu.Unlock()
	var best *WorkerConn
	bestRatio := 2.0
	for _, w := range h.workers {
		if w.OneshotRunID != "" || !h.workerOnline(w) || !ready[w.WorkerID] {
			continue
		}
		w.mu.Lock()
		ratio := float64(len(w.activeRuns)) / float64(max(w.MaxConc, 1))
		w.mu.Unlock()
		if best == nil || ratio < bestRatio || (ratio == bestRatio && w.WorkerID < best.WorkerID) {
			best = w
			bestRatio = ratio
		}
	}
	if best == nil {
		// Fallback for tests or standalone relay workers not registered via OpenTunnel.
		var ids []string
		for wid := range ready {
			ids = append(ids, wid)
		}
		sort.Strings(ids)
		if len(ids) > 0 {
			return ids[0]
		}
		return ""
	}
	return best.WorkerID
}

// OpenRelayStream sends an open request to the target worker and awaits its OpenAck.
func (h *Hub) OpenRelayStream(ctx context.Context, workerID string, openMsg RelayControlMsg) (*RelayStream, RelayControlMsg, error) {
	openMsg.Op = "open"
	payload, err := json.Marshal(openMsg)
	if err != nil {
		return nil, RelayControlMsg{}, err
	}

	st := &RelayStream{
		StreamID:  openMsg.StreamID,
		WorkerID:  workerID,
		SessionID: openMsg.SessionID,
		Kind:      openMsg.Kind,
		DownCh:    make(chan RelayWireFrame, 256),
		ackCh:     make(chan RelayControlMsg, 1),
		done:      make(chan struct{}),
	}

	h.relay.mu.Lock()
	wconn := h.relay.workers[workerID]
	if wconn == nil {
		h.relay.mu.Unlock()
		return nil, RelayControlMsg{}, ErrRelayWorkerOffline
	}
	h.relay.streams[openMsg.StreamID] = st
	h.relay.mu.Unlock()

	if !wconn.Send(RelayWireFrame{Type: RelayWireControlJSON, Payload: payload}) {
		h.CloseRelayStream(openMsg.StreamID, false)
		return nil, RelayControlMsg{}, ErrRelayQueueFull
	}

	timer := time.NewTimer(8 * time.Second)
	defer timer.Stop()

	select {
	case ack := <-st.ackCh:
		if !ack.Ok {
			h.CloseRelayStream(openMsg.StreamID, false)
			return nil, ack, nil
		}
		return st, ack, nil
	case <-st.Done():
		h.CloseRelayStream(openMsg.StreamID, false)
		return nil, RelayControlMsg{}, ErrRelayStreamClosed
	case <-ctx.Done():
		h.CloseRelayStream(openMsg.StreamID, true)
		return nil, RelayControlMsg{}, ctx.Err()
	case <-timer.C:
		h.CloseRelayStream(openMsg.StreamID, true)
		return nil, RelayControlMsg{}, ErrRelayOpenTimeout
	}
}

// SendRelayDataToWorker forwards raw binary data from client to the owning worker.
func (h *Hub) SendRelayDataToWorker(streamID string, data []byte) error {
	h.relay.mu.Lock()
	st := h.relay.streams[streamID]
	var wconn *RelayWorkerConn
	if st != nil {
		wconn = h.relay.workers[st.WorkerID]
	}
	h.relay.mu.Unlock()

	if st == nil {
		return ErrRelayStreamNotFound
	}
	if wconn == nil {
		return ErrRelayWorkerOffline
	}
	if len(streamID) > 255 {
		return errors.New("stream_id too long")
	}
	buf := make([]byte, 1+len(streamID)+len(data))
	buf[0] = byte(len(streamID))
	copy(buf[1:], streamID)
	copy(buf[1+len(streamID):], data)

	select {
	case wconn.SendCh <- RelayWireFrame{Type: RelayWireData, Payload: buf}:
		return nil
	case <-wconn.Done():
		return ErrRelayWorkerOffline
	case <-st.Done():
		return ErrRelayStreamClosed
	case <-time.After(5 * time.Second):
		return ErrRelayQueueFull
	}
}

// SendRelayControlToWorker forwards a JSON control message (resize, half_close, close) to the worker.
func (h *Hub) SendRelayControlToWorker(streamID string, msg RelayControlMsg) error {
	msg.StreamID = streamID
	payload, err := json.Marshal(msg)
	if err != nil {
		return err
	}
	h.relay.mu.Lock()
	st := h.relay.streams[streamID]
	var wconn *RelayWorkerConn
	if st != nil {
		wconn = h.relay.workers[st.WorkerID]
	}
	h.relay.mu.Unlock()

	if st == nil {
		return ErrRelayStreamNotFound
	}
	if wconn == nil {
		return ErrRelayWorkerOffline
	}
	if !wconn.Send(RelayWireFrame{Type: RelayWireControlJSON, Payload: payload}) {
		return ErrRelayQueueFull
	}
	return nil
}

// CloseRelayStream removes a relay stream and optionally notifies the worker.
func (h *Hub) CloseRelayStream(streamID string, notifyWorker bool) {
	h.relay.mu.Lock()
	st := h.relay.streams[streamID]
	var wconn *RelayWorkerConn
	if st != nil {
		delete(h.relay.streams, streamID)
		wconn = h.relay.workers[st.WorkerID]
	}
	h.relay.mu.Unlock()

	if st != nil {
		st.Close()
	}
	if notifyWorker && wconn != nil {
		payload, _ := json.Marshal(RelayControlMsg{Op: "close", StreamID: streamID})
		wconn.Send(RelayWireFrame{Type: RelayWireControlJSON, Payload: payload})
	}
}

// RequestNatPunch asks a worker over its reverse relay control channel to refresh STUN,
// send UDP hole-punching packets toward clientAddrs, and return its latest UDP endpoints.
func (h *Hub) RequestNatPunch(ctx context.Context, workerID string, clientAddrs []string) ([]string, error) {
	workerID = strings.TrimSpace(workerID)
	if workerID == "" {
		return nil, ErrRelayWorkerOffline
	}
	punchID := "punch-" + uuid.NewString()
	msg := RelayControlMsg{
		Op:          "nat_punch",
		StreamID:    punchID,
		WorkerID:    workerID,
		ClientAddrs: clientAddrs,
	}
	payload, err := json.Marshal(msg)
	if err != nil {
		return nil, err
	}

	ch := make(chan RelayControlMsg, 1)
	h.relay.mu.Lock()
	wconn := h.relay.workers[workerID]
	if wconn == nil {
		h.relay.mu.Unlock()
		return nil, ErrRelayWorkerOffline
	}
	h.relay.punchWaiters[punchID] = ch
	h.relay.mu.Unlock()

	defer func() {
		h.relay.mu.Lock()
		delete(h.relay.punchWaiters, punchID)
		h.relay.mu.Unlock()
	}()

	if !wconn.Send(RelayWireFrame{Type: RelayWireControlJSON, Payload: payload}) {
		return nil, ErrRelayQueueFull
	}

	timer := time.NewTimer(2500 * time.Millisecond)
	defer timer.Stop()

	select {
	case ack := <-ch:
		if !ack.Ok && ack.Error != "" {
			return ack.WorkerAddrs, errors.New(ack.Error)
		}
		return ack.WorkerAddrs, nil
	case <-wconn.Done():
		return nil, ErrRelayWorkerOffline
	case <-ctx.Done():
		return nil, ctx.Err()
	case <-timer.C:
		return nil, ErrRelayOpenTimeout
	}
}

// DeliverRelayFromWorker routes an inbound worker message (open_ack, nat_punch_ack, data, exit, half_close, close) to the client stream.
func (h *Hub) DeliverRelayFromWorker(workerID, streamID, op string, body []byte) error {
	if op == "nat_punch_ack" {
		h.relay.mu.Lock()
		ch := h.relay.punchWaiters[streamID]
		h.relay.mu.Unlock()
		if ch == nil {
			return nil
		}
		var ack RelayControlMsg
		if err := json.Unmarshal(body, &ack); err != nil {
			return err
		}
		ack.Op = "nat_punch_ack"
		ack.StreamID = streamID
		ack.WorkerID = workerID
		select {
		case ch <- ack:
		default:
		}
		return nil
	}

	h.relay.mu.Lock()
	st := h.relay.streams[streamID]
	h.relay.mu.Unlock()
	if st == nil || st.WorkerID != workerID {
		return ErrRelayStreamNotFound
	}

	switch op {
	case "open_ack":
		var ack RelayControlMsg
		if err := json.Unmarshal(body, &ack); err != nil {
			return err
		}
		ack.Op = "open_ack"
		ack.StreamID = streamID
		ack.WorkerID = workerID
		select {
		case st.ackCh <- ack:
		default:
		}
		return nil
	case "data":
		cp := make([]byte, len(body))
		copy(cp, body)
		select {
		case st.DownCh <- RelayWireFrame{Type: RelayWireData, Payload: cp}:
			return nil
		case <-st.Done():
			return ErrRelayStreamClosed
		case <-time.After(10 * time.Second):
			return ErrRelayQueueFull
		}
	case "exit":
		var msg RelayControlMsg
		_ = json.Unmarshal(body, &msg)
		msg.Op = "exit"
		msg.StreamID = streamID
		raw, _ := json.Marshal(msg)
		select {
		case st.DownCh <- RelayWireFrame{Type: RelayWireControlJSON, Payload: raw}:
		case <-st.Done():
		case <-time.After(2 * time.Second):
		}
		return nil
	case "half_close", "close":
		var msg RelayControlMsg
		if len(body) > 0 {
			_ = json.Unmarshal(body, &msg)
		}
		msg.Op = op
		msg.StreamID = streamID
		raw, _ := json.Marshal(msg)
		select {
		case st.DownCh <- RelayWireFrame{Type: RelayWireControlJSON, Payload: raw}:
		case <-st.Done():
		case <-time.After(2 * time.Second):
		}
		if op == "close" {
			h.CloseRelayStream(streamID, false)
		}
		return nil
	default:
		return errors.New("unknown relay op")
	}
}
