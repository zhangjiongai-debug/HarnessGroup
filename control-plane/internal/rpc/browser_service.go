package rpc

import (
	"context"
	"errors"
	"strings"
	"time"

	"connectrpc.com/connect"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/scheduler"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func (s *ExecutionService) SubscribeBrowser(
	ctx context.Context,
	req *connect.Request[v1.SubscribeBrowserRequest],
	stream *connect.ServerStream[v1.BrowserStreamEvent],
) error {
	sessionID := strings.TrimSpace(req.Msg.SessionId)
	if sessionID == "" {
		return connect.NewError(connect.CodeInvalidArgument, errors.New("session_id is required"))
	}

	ch, initial, unsub := s.hub.SubscribeBrowser(sessionID)
	defer unsub()

	for _, ev := range initial {
		if err := stream.Send(ev); err != nil {
			return err
		}
	}

	keepalive := time.NewTicker(s.keepaliveInterval())
	defer keepalive.Stop()

	for {
		select {
		case <-ctx.Done():
			return nil
		case <-keepalive.C:
			if err := stream.Send(&v1.BrowserStreamEvent{
				SessionId:       sessionID,
				TimestampUnixMs: time.Now().UnixMilli(),
			}); err != nil {
				return err
			}
		case ev := <-ch:
			if ev == nil {
				continue
			}
			if err := stream.Send(ev); err != nil {
				return err
			}
		}
	}
}

func (s *ExecutionService) SetBrowserController(
	ctx context.Context,
	req *connect.Request[v1.SetBrowserControllerRequest],
) (*connect.Response[v1.SetBrowserControllerResponse], error) {
	sessionID := strings.TrimSpace(req.Msg.SessionId)
	if sessionID == "" {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("session_id is required"))
	}
	ctrl := req.Msg.Controller
	if ctrl != v1.BrowserController_BROWSER_CONTROLLER_AI && ctrl != v1.BrowserController_BROWSER_CONTROLLER_USER {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("controller must be AI or USER"))
	}
	state, err := s.hub.SendBrowserCommand(ctx, sessionID, &v1.BrowserCommand{
		SessionId:  sessionID,
		Kind:       v1.BrowserCommandKind_BROWSER_COMMAND_KIND_SET_CONTROLLER,
		Controller: ctrl,
	})
	if errors.Is(err, scheduler.ErrBrowserSessionNotActive) {
		return nil, connect.NewError(connect.CodeFailedPrecondition, err)
	}
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.SetBrowserControllerResponse{State: state}), nil
}

func (s *ExecutionService) SendBrowserInput(
	ctx context.Context,
	req *connect.Request[v1.SendBrowserInputRequest],
) (*connect.Response[v1.SendBrowserInputResponse], error) {
	sessionID := strings.TrimSpace(req.Msg.SessionId)
	if sessionID == "" || req.Msg.Input == nil {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("session_id and input are required"))
	}
	kind := v1.BrowserCommandKind_BROWSER_COMMAND_KIND_INPUT
	if req.Msg.Input.Kind == v1.BrowserInputKind_BROWSER_INPUT_KIND_CLOSE {
		kind = v1.BrowserCommandKind_BROWSER_COMMAND_KIND_CLOSE_PAGE
	}
	_, err := s.hub.SendBrowserCommand(ctx, sessionID, &v1.BrowserCommand{
		SessionId: sessionID,
		Kind:      kind,
		Input:     req.Msg.Input,
	})
	if errors.Is(err, scheduler.ErrBrowserSessionNotActive) {
		return nil, connect.NewError(connect.CodeFailedPrecondition, err)
	}
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.SendBrowserInputResponse{Ok: true}), nil
}

func (s *ExecutionService) GetBrowserState(
	_ context.Context,
	req *connect.Request[v1.GetBrowserStateRequest],
) (*connect.Response[v1.GetBrowserStateResponse], error) {
	sessionID := strings.TrimSpace(req.Msg.SessionId)
	if sessionID == "" {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("session_id is required"))
	}
	return connect.NewResponse(&v1.GetBrowserStateResponse{
		State: s.hub.GetBrowserState(sessionID),
	}), nil
}
