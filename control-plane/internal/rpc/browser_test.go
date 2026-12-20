package rpc

import (
	"context"
	"path/filepath"
	"testing"
	"time"

	"connectrpc.com/connect"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/bus"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/crypto"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/scheduler"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func TestToolFeaturesPolicyMergeAndExplicitDisable(t *testing.T) {
	if err := validatePolicyFields([]string{
		"tool_features.browser_enabled",
		"tool_features.team_tools_enabled",
		"tool_features.task_graph_tools_enabled",
		"tool_features.schedule_tools_enabled",
		"tool_features.workflow_tools_enabled",
	}); err != nil {
		t.Fatalf("expected valid tool_features paths, got %v", err)
	}
	if err := validatePolicyFields([]string{"tool_features.nonexistent"}); err == nil {
		t.Fatalf("expected error for invalid tool_features leaf path")
	}

	proj := &store.StoredProject{
		Project: &v1.Project{
			Id: "proj-1",
			DefaultPolicy: &v1.ExecutionPolicy{
				PermissionMode: v1.PermissionMode_PERMISSION_MODE_ASK,
				ToolFeatures: &v1.ToolFeaturePolicy{
					BrowserEnabled:   true,
					TeamToolsEnabled: true,
				},
			},
		},
	}

	// Inherit when unset.
	inherited := resolvePolicy(nil, proj)
	if !inherited.GetToolFeatures().GetBrowserEnabled() || !inherited.GetToolFeatures().GetTeamToolsEnabled() {
		t.Fatalf("expected inherited tool_features true, got %+v", inherited.GetToolFeatures())
	}

	// Explicit false via policy_override_fields disables browser without wiping team_tools_enabled.
	disabled := resolvePolicy(
		&v1.ExecutionPolicy{
			ToolFeatures: &v1.ToolFeaturePolicy{BrowserEnabled: false},
		},
		proj,
		"tool_features.browser_enabled",
	)
	if disabled.GetToolFeatures().GetBrowserEnabled() {
		t.Fatalf("expected browser_enabled=false after explicit override")
	}
	if !disabled.GetToolFeatures().GetTeamToolsEnabled() {
		t.Fatalf("expected sibling team_tools_enabled to be preserved")
	}
}

func TestBrowserBrokerStreamingControlInputAndDisconnect(t *testing.T) {
	ctx := context.Background()
	st, err := store.OpenSQLite(filepath.Join(t.TempDir(), "cp.db"))
	if err != nil {
		t.Fatalf("store: %v", err)
	}
	defer st.Close()
	vault, err := crypto.LoadOrInitVault(t.TempDir())
	if err != nil {
		t.Fatalf("vault: %v", err)
	}
	eb := bus.NewEventBus()
	hub := scheduler.NewHub("cp-test", st, eb)
	svc := NewExecutionService(st, vault, eb, hub, "http://127.0.0.1:8080", nil)

	sess, err := st.CreateSession(ctx, "default", "Browser Test")
	if err != nil {
		t.Fatalf("create session: %v", err)
	}
	sid := sess.Summary.Id

	worker := hub.Register(&v1.WorkerHello{
		WorkerId:       "worker-browser-1",
		Hostname:       "test-host",
		Os:             "darwin",
		Arch:           "arm64",
		MaxConcurrency: 2,
		BrowserCapabilities: &v1.BrowserCapabilities{
			Available:      true,
			ExecutableName: "Google Chrome",
			Detail:         "/Applications/Google Chrome.app",
		},
	})
	workers := hub.ListWorkers()
	if len(workers) != 1 || !workers[0].GetBrowserCapabilities().GetAvailable() {
		t.Fatalf("expected worker browser capabilities to be reported, got %+v", workers)
	}

	// Subscribe BEFORE page opens; verify opening page triggers SET_STREAMING(true).
	subCh, _, unsub := hub.SubscribeBrowser(sid)

	hub.PublishBrowserEvent(worker.WorkerID, &v1.BrowserStreamEvent{
		SessionId: sid,
		State: &v1.BrowserPageState{
			SessionId:      sid,
			WorkerId:       worker.WorkerID,
			Active:         true,
			Url:            "https://example.com",
			Title:          "Example",
			Controller:     v1.BrowserController_BROWSER_CONTROLLER_AI,
			ViewportWidth:  1280,
			ViewportHeight: 860,
		},
	})

	// Expect SET_STREAMING(true) on worker tunnel.
	select {
	case frame := <-worker.SendCh:
		cmd := frame.GetBrowserCommand()
		if cmd == nil || cmd.Kind != v1.BrowserCommandKind_BROWSER_COMMAND_KIND_SET_STREAMING || !cmd.Streaming {
			t.Fatalf("expected SET_STREAMING(true), got %+v", frame)
		}
	case <-time.After(time.Second):
		t.Fatalf("timed out waiting for SET_STREAMING(true)")
	}

	// Publish a JPEG frame and confirm subscriber receives it.
	hub.PublishBrowserEvent(worker.WorkerID, &v1.BrowserStreamEvent{
		SessionId:   sid,
		JpegFrame:   []byte{0xFF, 0xD8, 0xFF, 0xE0},
		FrameWidth:  1280,
		FrameHeight: 860,
		FrameSeq:    1,
	})

	var sawFrame bool
	deadline := time.After(time.Second)
	for !sawFrame {
		select {
		case ev := <-subCh:
			if len(ev.JpegFrame) == 4 && ev.FrameSeq == 1 {
				sawFrame = true
			}
		case <-deadline:
			t.Fatalf("did not receive live JPEG frame")
		}
	}

	// SetBrowserController -> USER forwards to worker.
	ctrlResp, err := svc.SetBrowserController(ctx, connect.NewRequest(&v1.SetBrowserControllerRequest{
		SessionId:  sid,
		Controller: v1.BrowserController_BROWSER_CONTROLLER_USER,
	}))
	if err != nil {
		t.Fatalf("SetBrowserController: %v", err)
	}
	if ctrlResp.Msg.GetState().GetController() != v1.BrowserController_BROWSER_CONTROLLER_USER {
		t.Fatalf("expected USER controller state, got %+v", ctrlResp.Msg.GetState())
	}
	select {
	case frame := <-worker.SendCh:
		cmd := frame.GetBrowserCommand()
		if cmd == nil || cmd.Kind != v1.BrowserCommandKind_BROWSER_COMMAND_KIND_SET_CONTROLLER ||
			cmd.Controller != v1.BrowserController_BROWSER_CONTROLLER_USER {
			t.Fatalf("expected SET_CONTROLLER(USER), got %+v", frame)
		}
	case <-time.After(time.Second):
		t.Fatalf("timed out waiting for SET_CONTROLLER")
	}

	// SendBrowserInput -> forwards mouse click to worker.
	_, err = svc.SendBrowserInput(ctx, connect.NewRequest(&v1.SendBrowserInputRequest{
		SessionId: sid,
		Input: &v1.BrowserInputEvent{
			Kind:       v1.BrowserInputKind_BROWSER_INPUT_KIND_MOUSE_PRESSED,
			X:          320,
			Y:          240,
			Button:     "left",
			ClickCount: 1,
		},
	}))
	if err != nil {
		t.Fatalf("SendBrowserInput: %v", err)
	}
	select {
	case frame := <-worker.SendCh:
		cmd := frame.GetBrowserCommand()
		if cmd == nil || cmd.Kind != v1.BrowserCommandKind_BROWSER_COMMAND_KIND_INPUT || cmd.GetInput().GetX() != 320 {
			t.Fatalf("expected INPUT command, got %+v", frame)
		}
	case <-time.After(time.Second):
		t.Fatalf("timed out waiting for INPUT command")
	}

	// Unsubscribe sends SET_STREAMING(false).
	unsub()
	select {
	case frame := <-worker.SendCh:
		cmd := frame.GetBrowserCommand()
		if cmd == nil || cmd.Kind != v1.BrowserCommandKind_BROWSER_COMMAND_KIND_SET_STREAMING || cmd.Streaming {
			t.Fatalf("expected SET_STREAMING(false), got %+v", frame)
		}
	case <-time.After(time.Second):
		t.Fatalf("timed out waiting for SET_STREAMING(false)")
	}

	// Re-subscribe and disconnect worker -> marks page inactive with error notice.
	subCh2, _, unsub2 := hub.SubscribeBrowser(sid)
	defer unsub2()
	hub.Unregister(worker, 0)
	var sawDisconnect bool
	deadline2 := time.After(time.Second)
	for !sawDisconnect {
		select {
		case ev := <-subCh2:
			if ev.State != nil && !ev.State.Active && ev.State.ErrorMessage != "" {
				sawDisconnect = true
			}
		case <-deadline2:
			t.Fatalf("expected disconnect notice on browser stream")
		}
	}
	if hub.GetBrowserState(sid).Active {
		t.Fatalf("expected browser state inactive after worker disconnect")
	}
}
