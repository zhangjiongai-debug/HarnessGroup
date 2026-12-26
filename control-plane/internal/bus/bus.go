package bus

import (
	"sync"

	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

const maxInFlightRingPerRun = 2048

// EventBus distributes real-time RunEvents to active UI / API subscribers and holds a bounded
// in-memory ring of recent events per active run so subscribers arriving within the 200ms
// SQLite batch-coalescing window never miss an un-flushed StreamDelta.
type EventBus struct {
	mu      sync.RWMutex
	nextID  uint64
	runSubs map[string]map[uint64]chan *v1.RunEvent
	recent  map[string][]*v1.RunEvent
}

func NewEventBus() *EventBus {
	return &EventBus{
		runSubs: make(map[string]map[uint64]chan *v1.RunEvent),
		recent:  make(map[string][]*v1.RunEvent),
	}
}

// Subscribe atomically registers a live channel AND returns any recent in-memory events
// for runID with seq > afterSeq, eliminating any race with async database batch flushing.
func (b *EventBus) Subscribe(runID string, afterSeq uint64) (<-chan *v1.RunEvent, []*v1.RunEvent, func()) {
	ch := make(chan *v1.RunEvent, 512)
	b.mu.Lock()
	b.nextID++
	subID := b.nextID
	subs, ok := b.runSubs[runID]
	if !ok {
		subs = make(map[uint64]chan *v1.RunEvent)
		b.runSubs[runID] = subs
	}
	subs[subID] = ch

	var snapshot []*v1.RunEvent
	if ring := b.recent[runID]; len(ring) > 0 {
		for _, ev := range ring {
			if ev.Seq > afterSeq {
				snapshot = append(snapshot, ev)
			}
		}
	}
	b.mu.Unlock()

	var once sync.Once
	unsub := func() {
		once.Do(func() {
			b.mu.Lock()
			if m, exists := b.runSubs[runID]; exists {
				delete(m, subID)
				if len(m) == 0 {
					delete(b.runSubs, runID)
				}
			}
			b.mu.Unlock()
		})
	}
	return ch, snapshot, unsub
}

// Publish records durable events in the active run ring and broadcasts to all live subscribers without blocking.
func (b *EventBus) Publish(ev *v1.RunEvent) {
	if ev == nil || ev.RunId == "" {
		return
	}
	_, isDelta := ev.Payload.(*v1.RunEvent_StreamDelta)
	b.mu.Lock()
	if !(isDelta && ev.Seq == 0) {
		ring := append(b.recent[ev.RunId], ev)
		if len(ring) > maxInFlightRingPerRun {
			ring = ring[len(ring)-maxInFlightRingPerRun:]
		}
		b.recent[ev.RunId] = ring
	}

	subs := b.runSubs[ev.RunId]
	targets := make([]chan *v1.RunEvent, 0, len(subs))
	for _, ch := range subs {
		targets = append(targets, ch)
	}
	b.mu.Unlock()

	for _, ch := range targets {
		select {
		case ch <- ev:
		default:
		}
	}
}

// EvictRun releases the in-memory ring once all events for a completed run are durably flushed.
func (b *EventBus) EvictRun(runID string) {
	b.mu.Lock()
	delete(b.recent, runID)
	b.mu.Unlock()
}

// IsTerminalEvent returns true when a RunEvent signals the end of a run's event stream.
func IsTerminalEvent(ev *v1.RunEvent) bool {
	if ev == nil {
		return false
	}
	switch p := ev.Payload.(type) {
	case *v1.RunEvent_RunCompleted, *v1.RunEvent_RunFailed, *v1.RunEvent_RunPaused:
		return true
	case *v1.RunEvent_StatusChanged:
		if p.StatusChanged == nil {
			return false
		}
		switch p.StatusChanged.Status {
		case v1.RunStatus_RUN_STATUS_COMPLETED,
			v1.RunStatus_RUN_STATUS_FAILED,
			v1.RunStatus_RUN_STATUS_CANCELLED,
			v1.RunStatus_RUN_STATUS_FAILED_WORKER_LOST,
			v1.RunStatus_RUN_STATUS_PAUSED:
			return true
		}
	}
	return false
}
