package rpc

import (
	"context"
	"errors"
	"log"
	"net/http"
	"os"
	"sort"
	"strconv"
	"strings"
	"sync"
	"time"

	"connectrpc.com/connect"
	"github.com/google/uuid"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/artifacts"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/bus"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/crypto"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/scheduler"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"google.golang.org/protobuf/proto"
)

type autoTitlePlan struct {
	projectID   string
	auxiliaryID string
	mainID      string
	peerAddr    string
	autoTitle   bool
	chatOnly    bool
}

type ExecutionService struct {
	workflowSlots     chan struct{}
	wfMu              sync.Mutex
	wfCancels         map[string]context.CancelFunc
	wfProjects        map[string]string
	wfBlockedProjects map[string]bool
	scheduleMu        sync.Mutex
	temporary         map[string][]*cronRule
	boardMu           sync.Mutex
	tickets           sync.Map
	store             store.Store
	vault             *crypto.Vault
	bus               *bus.EventBus
	hub               *scheduler.Hub
	publicURL         string
	oauth             *ChatGPTOAuthManager
	githubApp         *GitHubAppManager
	artifacts         *artifacts.Handler
	// runEventKeepalive is the idle interval between keepalive frames on SubscribeRunEvents.
	// Zero means defaultRunEventKeepalive.
	runEventKeepalive time.Duration
	autoTitleMu       sync.Mutex
	autoTitles        map[string]autoTitlePlan
	webhookDispatched sync.Map
	webhookClient     *http.Client
}

// CleanupTerminalRun releases in-memory run state on any terminal transition (item 21)
// and dispatches optional terminal webhooks (G7).
func (s *ExecutionService) CleanupTerminalRun(runID, _ string) {
	if runID == "" {
		return
	}
	s.autoTitleMu.Lock()
	delete(s.autoTitles, runID)
	s.autoTitleMu.Unlock()
	s.tickets.Delete(runID)
	s.deliverTerminalWebhook(runID)
	if s.bus != nil {
		time.AfterFunc(30*time.Second, func() {
			s.bus.EvictRun(runID)
		})
	}
}

func (s *ExecutionService) SetArtifactHandler(h *artifacts.Handler) {
	s.artifacts = h
}

// defaultRunEventKeepalive keeps server-streaming SubscribeRunEvents connections alive while a run
// is silent (e.g. manual context compaction sends only start/end events, often >60s apart).
const defaultRunEventKeepalive = 15 * time.Second

func (s *ExecutionService) keepaliveInterval() time.Duration {
	if s.runEventKeepalive > 0 {
		return s.runEventKeepalive
	}
	return defaultRunEventKeepalive
}

func isTerminalRunStatus(st v1.RunStatus) bool {
	switch st {
	case v1.RunStatus_RUN_STATUS_COMPLETED,
		v1.RunStatus_RUN_STATUS_FAILED,
		v1.RunStatus_RUN_STATUS_CANCELLED,
		v1.RunStatus_RUN_STATUS_FAILED_WORKER_LOST,
		v1.RunStatus_RUN_STATUS_PAUSED:
		return true
	}
	return false
}

func NewExecutionService(
	st store.Store,
	vault *crypto.Vault,
	eb *bus.EventBus,
	hub *scheduler.Hub,
	publicURL string,
	oauth *ChatGPTOAuthManager,
	ghApp ...*GitHubAppManager,
) *ExecutionService {
	if oauth == nil {
		oauth = NewChatGPTOAuthManager(st, vault)
	}
	svc := &ExecutionService{
		workflowSlots: make(chan struct{}, 6),
		store:         st,
		vault:         vault,
		bus:           eb,
		hub:           hub,
		publicURL:     publicURL,
		oauth:         oauth,
		githubApp: func() *GitHubAppManager {
			if len(ghApp) > 0 && ghApp[0] != nil {
				return ghApp[0]
			}
			return NewGitHubAppManager(st, vault)
		}(),
	}
	if hub != nil {
		hub.SetTurnHandler(svc.dispatchWaitingTurn)
	}
	return svc
}

func (s *ExecutionService) SubmitTurn(
	ctx context.Context,
	req *connect.Request[v1.SubmitTurnRequest],
) (*connect.Response[v1.SubmitTurnResponse], error) {
	ctx = withPeerAddr(ctx, req.Peer().Addr)
	msg := req.Msg
	if err := validatePolicyFields(msg.PolicyOverrideFields); err != nil {
		return nil, connect.NewError(connect.CodeInvalidArgument, err)
	}
	if err := normalizeAndValidatePolicy(msg.PolicyOverride); err != nil {
		return nil, connect.NewError(connect.CodeInvalidArgument, err)
	}
	if err := scheduler.ValidateComputeTarget(msg.Target); err != nil {
		return nil, connect.NewError(connect.CodeInvalidArgument, err)
	}
	projectID, sessionID, title := msg.ProjectId, msg.SessionId, "新会话"
	now := time.Now().UnixMilli()
	var options string
	input := msg.UserInput
	if inline := msg.InlineDispatch; inline != nil {
		if err := normalizeAndValidatePolicy(inline.Policy); err != nil {
			return nil, connect.NewError(connect.CodeInvalidArgument, err)
		}
		if err := scheduler.ValidateComputeTarget(inline.Target); err != nil {
			return nil, connect.NewError(connect.CodeInvalidArgument, err)
		}
		projectID, sessionID, title = inline.ProjectId, inline.SessionId, "API 会话"
		if inline.ContinueRun {
			input = nil
			inline.UserInput = nil
		} else {
			input = inline.UserInput
		}
	} else if msg.ContinueRun {
		input = nil
		msg.UserInput = nil
	} else if !msg.CompactContext && input == nil {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("user_input is required"))
	}
	if sessionID != "" && ctx.Value(teamKey{}) == nil {
		reserved, err := s.store.TeamSession(ctx, sessionID)
		if err != nil {
			return nil, err
		}
		if reserved {
			return nil, connect.NewError(connect.CodePermissionDenied, errors.New("请从团队面板向队友发信"))
		}
	}
	if input != nil {
		// Only the control plane can enqueue synthetic wake messages.
		input.Synthetic = false
		if input.Id == "" {
			input.Id = uuid.NewString()
		}
		if input.Role == "" {
			input.Role = "user"
		}
		if input.CreatedAtUnixMs == 0 {
			input.CreatedAtUnixMs = now
		}
	}
	if msg.InlineDispatch == nil && !msg.CompactContext && !msg.ContinueRun {
		// Queue only request options, never a resolved bundle with decrypted keys
		// or a snapshot of history. Workspace overrides may contain credentials.
		opts := proto.Clone(msg).(*v1.SubmitTurnRequest)
		opts.UserInput = nil
		data, err := proto.Marshal(opts)
		if err != nil {
			return nil, connect.NewError(connect.CodeInvalidArgument, err)
		}
		options, err = s.vault.Encrypt(string(data))
		if err != nil {
			return nil, connect.NewError(connect.CodeInternal, err)
		}
	}
	if sessionID == "" {
		sess, err := s.store.CreateSession(ctx, projectID, title, msg.GetChatOnly())
		if err != nil {
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		sessionID = sess.Summary.Id
	}
	rec := &v1.RunRecord{RunId: uuid.NewString(), SessionId: sessionID, Status: v1.RunStatus_RUN_STATUS_QUEUED, StartedAtUnixMs: now}
	isSpecialRun := false
	if a, ok := ctx.Value(teamKey{}).(*assignment); ok {
		rec.RunId = a.run
		isSpecialRun = true
	} else if id, ok := ctx.Value(cronRunKey{}).(string); ok {
		rec.RunId = id
		if projectID != "" {
			rec.ProjectId = projectID
		}
		isSpecialRun = true
	}
	turn, err := s.store.EnqueueTurn(ctx, rec, msg, options)
	switch {
	case errors.Is(err, store.ErrNotFound):
		return nil, connect.NewError(connect.CodeNotFound, err)
	case errors.Is(err, store.ErrSessionBusy), errors.Is(err, store.ErrStaleHistory):
		return nil, connect.NewError(connect.CodeAborted, err)
	case errors.Is(err, store.ErrEmptySession), errors.Is(err, store.ErrProjectMismatch):
		return nil, connect.NewError(connect.CodeFailedPrecondition, err)
	case err != nil:
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	if turn != nil && turn.Deduplicated && turn.ExistingRun != nil {
		return connect.NewResponse(&v1.SubmitTurnResponse{
			RunId:      turn.ExistingRun.RunId,
			SessionId:  turn.ExistingRun.SessionId,
			Status:     turn.ExistingRun.Status,
			ApiVersion: APIVersion,
		}), nil
	}
	if !isSpecialRun && !msg.CompactContext {
		resolvedProjectID := rec.ProjectId
		resolvedChatOnly := msg.GetChatOnly()
		if turn != nil && turn.Session != nil && turn.Session.Summary != nil {
			resolvedProjectID = turn.Session.Summary.ProjectId
			resolvedChatOnly = turn.Session.Summary.GetChatOnly()
		} else if sess, serr := s.store.GetSession(ctx, sessionID); serr == nil && sess != nil && sess.Summary != nil {
			resolvedProjectID = sess.Summary.ProjectId
			resolvedChatOnly = sess.Summary.GetChatOnly()
		}
		if msg.ChatOnly != nil {
			resolvedChatOnly = *msg.ChatOnly
		}
		if msg.InlineDispatch != nil && msg.InlineDispatch.ChatOnly {
			resolvedChatOnly = true
		}
		s.registerAutoTitle(rec.RunId, autoTitlePlan{
			projectID:   resolvedProjectID,
			auxiliaryID: msg.AuxiliaryModelProfileId,
			mainID:      msg.MainModelProfileId,
			peerAddr:    req.Peer().Addr,
			autoTitle:   msg.AutoTitle,
			chatOnly:    resolvedChatOnly,
		})
	}
	status := v1.RunStatus_RUN_STATUS_QUEUED
	if turn != nil {
		// Admission is committed. A disconnected HTTP client must not strand the session.
		status, err = s.dispatchTurn(context.WithoutCancel(ctx), turn, msg)
		if err != nil {
			s.failDispatch(turn, err)
			return nil, err
		}
	}
	return connect.NewResponse(&v1.SubmitTurnResponse{RunId: rec.RunId, SessionId: sessionID, Status: status, ApiVersion: APIVersion}), nil
}

func (s *ExecutionService) dispatchWaitingTurn(turn *store.ReadyTurn) {
	var opts v1.SubmitTurnRequest
	data, err := s.vault.Decrypt(turn.EncryptedOptions)
	if err == nil {
		err = proto.Unmarshal([]byte(data), &opts)
	}
	if err == nil {
		_, err = s.dispatchTurn(context.Background(), turn, &opts)
	}
	if err != nil {
		s.failDispatch(turn, err)
	}
}

func (s *ExecutionService) failDispatch(turn *store.ReadyTurn, cause error) {
	ctx := context.Background()
	now := time.Now().UnixMilli()
	next, err := s.store.UpdateRunStatus(ctx, turn.RunID, v1.RunStatus_RUN_STATUS_FAILED, "", cause.Error(), now)
	if err != nil {
		log.Printf("cannot finalize dispatch failure for %s: %v", turn.RunID, err)
		return
	}
	ev := &v1.RunEvent{RunId: turn.RunID, SessionId: turn.Session.Summary.Id, Seq: 1, TimestampUnixMs: now,
		Payload: &v1.RunEvent_RunFailed{RunFailed: &v1.RunFailed{Code: "DISPATCH_FAILED", Message: cause.Error()}}}
	_ = s.store.AppendRunEvents(ctx, []*v1.RunEvent{ev})
	s.bus.Publish(ev)
	s.CleanupTerminalRun(turn.RunID, turn.Session.Summary.Id)
	s.hub.DispatchNext(next)
}

// RecoverInflightRuns restores head-of-line runs across control-plane restarts (items 05/06).
func (s *ExecutionService) RecoverInflightRuns(ctx context.Context) {
	runs, err := s.store.ListRecoverableRuns(ctx)
	if err != nil {
		log.Printf("recover inflight runs: %v", err)
		return
	}
	for _, rr := range runs {
		if rr == nil || rr.Record == nil {
			continue
		}
		rec := rr.Record
		if !rr.Dispatched && rec.Status == v1.RunStatus_RUN_STATUS_QUEUED && rec.WorkerId == "" {
			sess, serr := s.store.GetSession(ctx, rec.SessionId)
			if serr != nil || sess == nil || sess.Summary == nil {
				continue
			}
			if rr.EncryptedOptions == "" {
				s.failDispatch(&store.ReadyTurn{RunID: rec.RunId, Session: sess}, errors.New("控制端重启前未能完成派发，请重试"))
				continue
			}
			var opts v1.SubmitTurnRequest
			data, derr := s.vault.Decrypt(rr.EncryptedOptions)
			if derr == nil {
				derr = proto.Unmarshal([]byte(data), &opts)
			}
			if derr != nil {
				s.failDispatch(&store.ReadyTurn{RunID: rec.RunId, Session: sess}, derr)
				continue
			}
			var input *v1.ChatMessage
			history := sess.Messages
			if !opts.CompactContext && !opts.ContinueRun && len(history) > 0 && history[len(history)-1].GetRole() == "user" {
				input = history[len(history)-1]
				history = history[: len(history)-1 : len(history)-1]
			}
			ready := &store.ReadyTurn{
				RunID: rec.RunId,
				Input: input,
				Session: &v1.SessionDetail{
					Summary:           sess.Summary,
					Messages:          history,
					Archive:           sess.Archive,
					GoalReviews:       sess.GoalReviews,
					GoalReviewEntries: sess.GoalReviewEntries,
					Todos:             sess.Todos,
					LatestDiffPatch:   sess.LatestDiffPatch,
				},
				EncryptedOptions: rr.EncryptedOptions,
			}
			go s.dispatchWaitingTurn(ready)
		} else if rec.WorkerId != "" {
			s.hub.TrackRecoveredRun(rec.RunId, rec.WorkerId)
		}
	}
}

func (s *ExecutionService) dispatchTurn(ctx context.Context, turn *store.ReadyTurn, msg *v1.SubmitTurnRequest) (v1.RunStatus, error) {
	sess := turn.Session
	sessionID, projectID := sess.Summary.Id, sess.Summary.ProjectId
	chatOnly := sess.Summary.GetChatOnly()
	if msg.ChatOnly != nil {
		chatOnly = *msg.ChatOnly
	}
	if msg.InlineDispatch != nil && msg.InlineDispatch.ChatOnly {
		chatOnly = true
	}
	var proj *store.StoredProject
	if !chatOnly {
		var err error
		proj, err = s.store.GetProject(ctx, projectID)
		if err != nil && !errors.Is(err, store.ErrNotFound) {
			return 0, connect.NewError(connect.CodeInternal, err)
		}
	}
	bundle := msg.InlineDispatch
	if bundle != nil {
		bundle.ProjectId, bundle.SessionId, bundle.RunId = projectID, sessionID, turn.RunID
		bundle.ChatOnly = chatOnly
		// Inline endpoints are caller supplied and cannot claim a stored OAuth grant.
		m := bundle.Models
		for _, ep := range []*v1.ModelEndpoint{m.GetMain(), m.GetEvaluator(), m.GetAuxiliary(), m.GetLightweight(), m.GetSubagentLight()} {
			if ep.GetKind() == v1.ProviderKind_PROVIDER_KIND_CHATGPT {
				ep.ProfileId = ""
			}
		}
		bundle.HistoryMessages, bundle.UserInput, bundle.Todos = sess.Messages, turn.Input, sess.Todos
		// An inline bundle may narrow the selection, but must not substitute
		// a different executable or URL for a managed project's server ID.
		if !chatOnly && len(bundle.McpServers) != 0 {
			if proj == nil {
				bundle.McpServers = nil
			} else {
				authorized, err := s.resolveMcpServers(ctx, msg, proj)
				if err != nil {
					return 0, connect.NewError(connect.CodeInternal, err)
				}
				wanted := make(map[string]bool)
				for _, spec := range bundle.McpServers {
					wanted[spec.GetId()] = true
				}
				bundle.McpServers = nil
				for _, spec := range authorized {
					if wanted[spec.Id] {
						bundle.McpServers = append(bundle.McpServers, spec)
					}
				}
			}
		}
		if !chatOnly && len(bundle.AcpAgents) != 0 {
			if bundle.CompactContext {
				bundle.AcpAgents = nil
			} else {
				authorized, err := s.resolveAcpAgents(ctx)
				if err != nil {
					return 0, connect.NewError(connect.CodeInternal, err)
				}
				wanted := make(map[string]bool)
				for _, spec := range bundle.AcpAgents {
					wanted[spec.GetId()] = true
				}
				bundle.AcpAgents = nil
				for _, spec := range authorized {
					if wanted[spec.Id] {
						bundle.AcpAgents = append(bundle.AcpAgents, spec)
					}
				}
			}
		}
		if bundle.Policy == nil {
			bundle.Policy = resolvePolicy(msg.PolicyOverride, proj, msg.PolicyOverrideFields...)
		} else {
			if err := normalizeAndValidatePolicy(bundle.Policy); err != nil {
				return 0, connect.NewError(connect.CodeInvalidArgument, err)
			}
			if len(bundle.Policy.Hooks) != 0 {
				if proj == nil {
					bundle.Policy.Hooks = nil
				} else {
					allowedHooks := proj.Project.GetDefaultPolicy().GetHooks()
					var filtered []*v1.ShellHookSpec
					for _, h := range bundle.Policy.Hooks {
						for _, allowed := range allowedHooks {
							if proto.Equal(h, allowed) {
								filtered = append(filtered, proto.Clone(allowed).(*v1.ShellHookSpec))
								break
							}
						}
					}
					bundle.Policy.Hooks = filtered
				}
			}
		}
	} else {
		routing, err := s.resolveModelRouting(ctx, msg, proj)
		if err != nil {
			return 0, connect.NewError(connect.CodeFailedPrecondition, err)
		}
		var (
			ws       *v1.WorkspaceSource
			memories []*v1.MemoryItem
			skills   []*v1.SkillBundle
			mcps     []*v1.McpServerSpec
			acps     []*v1.AcpAgentSpec
			grants   []*v1.SessionGrant
		)
		if !chatOnly {
			ws, err = s.resolveWorkspace(msg, proj, sess)
			if err != nil {
				return 0, connect.NewError(connect.CodeInternal, err)
			}
			memories, _ = s.store.ListMemories(ctx, projectID)
			skills, _ = s.resolveSkills(ctx, projectID, msg, proj)
			mcps, err = s.resolveMcpServers(ctx, msg, proj)
			if err != nil {
				return 0, connect.NewError(connect.CodeInternal, err)
			}
			if !msg.CompactContext {
				acps, err = s.resolveAcpAgents(ctx)
				if err != nil {
					return 0, connect.NewError(connect.CodeInternal, err)
				}
			}
			grants, _ = s.store.ListSessionGrants(ctx, sessionID)
		}
		bundle = &v1.TaskDispatchBundle{
			TenantId:        "default",
			ProjectId:       projectID,
			SessionId:       sessionID,
			RunId:           turn.RunID,
			Target:          msg.Target,
			Workspace:       ws,
			HistoryMessages: sess.Messages,
			Todos:           sess.Todos,
			UserInput:       turn.Input,
			Memories:        memories,
			Skills:          skills,
			McpServers:      mcps,
			AcpAgents:       acps,
			Models:          routing,
			Policy:          resolvePolicy(msg.PolicyOverride, proj, msg.PolicyOverrideFields...),
			CompactContext:  msg.CompactContext,
			ContinueRun:     msg.ContinueRun,
			SessionGrants:   grants,
			ChatOnly:        chatOnly,
		}
	}
	if chatOnly {
		// S10: Strict pure-chat isolation — no workspace, tools, rules, skills, memory, MCP, plan, or goal.
		bundle.ChatOnly = true
		bundle.Workspace = nil
		bundle.Memories = nil
		bundle.Skills = nil
		bundle.McpServers = nil
		bundle.AcpAgents = nil
		bundle.SessionGrants = nil
		bundle.Todos = nil
		if bundle.Policy == nil {
			bundle.Policy = defaultPolicy()
		}
		bundle.Policy.CustomSystemPrompt = ""
		bundle.Policy.Hooks = nil
		bundle.Policy.PlanMode = false
		bundle.Policy.GoalCondition = ""
		bundle.Policy.GoalPaused = false
		bundle.Policy.CheckpointsEnabled = false
		bundle.Policy.ToolFeatures = nil
	} else if bundle.Policy != nil {
		applySessionPlanAndGoalToPolicy(bundle.Policy, sess.Summary, msg.PolicyOverride, msg.PolicyOverrideFields)
		if bundle.Policy.GetMemory().GetDisabled() {
			bundle.Memories = nil
		}
		if bundle.Policy.GetHooksDisabled() {
			bundle.Policy.Hooks = nil
		}
	}
	bundle.PreviousTasks = nil
	if !chatOnly && !bundle.CompactContext {
		tasks, err := s.store.ListBackgroundTasks(ctx, sessionID)
		if err != nil {
			return 0, err
		}
		bundle.PreviousTasks = tasks
		// Re-resolve the original profile, workspace and permission choices on wake.
		if msg.InlineDispatch == nil && ctx.Value(teamKey{}) == nil {
			opts := proto.Clone(msg).(*v1.SubmitTurnRequest)
			opts.UserInput = nil
			opts.ContinueRun = false
			opts.WebhookUrl = ""
			opts.AutoTitle = false
			raw, err := proto.Marshal(opts)
			if err != nil {
				return 0, err
			}
			enc, err := s.vault.Encrypt(string(raw))
			if err != nil {
				return 0, err
			}
			if err = s.store.SaveWakeOptions(ctx, turn.RunID, enc); err != nil {
				return 0, err
			}
		}
	}
	bundle.Archive = sess.Archive
	if proto.Size(&v1.TaskDispatchBundle{Archive: sess.Archive}) > 512<<10 {
		bundle.Archive = make([]*v1.ChatMessage, len(sess.Archive))
		for i, m := range sess.Archive {
			bundle.Archive[i] = &v1.ChatMessage{Id: m.GetId()}
		}
	}
	filterDispatchTools(bundle, chatOnly)
	// Never let an inline request redirect a worker's files or credentials.
	bundle.ArtifactUploadBaseUrl = strings.TrimRight(s.publicURL, "/") + "/api/v1/artifacts"
	if s.artifacts != nil {
		bundle.ArtifactUploadToken = s.artifacts.MintToken(sessionID, turn.RunID)
	} else {
		bundle.ArtifactUploadToken = ""
	}
	bundle.CollaborationToken = ""
	if !chatOnly && !bundle.CompactContext {
		if err := s.bindCollaboration(ctx, bundle, msg); err != nil {
			return 0, err
		}
	}
	// Apply the committed snapshot after resolving all request paths, including
	// inline and queued overrides. Never let a stale client replace a newer base.
	if !chatOnly {
		if git := bundle.GetWorkspace().GetGit(); git != nil && !bundle.CompactContext {
			if err := s.resolveGitSnapshot(ctx, sess, git); err != nil {
				return 0, err
			}
		}
	}
	bundle.Policy.MaxArtifactBytes = store.EffectiveArtifactLimit(bundle.Policy.MaxArtifactBytes)
	if err := s.store.SetArtifactLimit(ctx, turn.RunID, bundle.Policy.MaxArtifactBytes); err != nil {
		return 0, connect.NewError(connect.CodeInternal, err)
	}
	warmWorkerID, _ := s.store.GetSessionWarmWorker(ctx, sessionID, time.Now().UnixMilli())
	if !chatOnly {
		s.githubApp.InjectIntoBundle(ctx, bundle)
	}
	if err := s.store.BindRunWorkspace(ctx, turn.RunID, sessionID, bundle.GetWorkspace().GetGit().GetRepoUrl()); err != nil {
		return 0, connect.NewError(connect.CodeInternal, err)
	}
	workerID, queued := s.hub.Dispatch(bundle, warmWorkerID)
	if queued {
		return v1.RunStatus_RUN_STATUS_QUEUED, nil
	}
	_, _ = s.store.UpdateRunStatus(ctx, turn.RunID, v1.RunStatus_RUN_STATUS_MATERIALIZING, workerID, "", 0)
	return v1.RunStatus_RUN_STATUS_MATERIALIZING, nil
}

func (s *ExecutionService) resolveGitSnapshot(ctx context.Context, sess *v1.SessionDetail, git *v1.GitWorkspace) error {
	saved := sess.LatestDiffPatch
	if git.BaseDiffPatch == saved {
		return nil
	}
	if git.BaseDiffPatch == "" {
		// A legacy plain diff lacks a repository fingerprint. Do not inject
		// it into an unrelated override.
		if !strings.HasPrefix(saved, "HarnessGroup-Git-") {
			project, err := s.store.GetProject(ctx, sess.Summary.ProjectId)
			if err != nil && !errors.Is(err, store.ErrNotFound) {
				return connect.NewError(connect.CodeInternal, err)
			}
			if project == nil || git.RepoUrl == "" || git.RepoUrl != project.Project.GetDefaultRepoUrl() {
				return connect.NewError(connect.CodeAborted, errors.New("旧版 Git 补丁缺少仓库信息，请使用原项目默认仓库恢复，或提供相同的补丁"))
			}
		}
		git.BaseDiffPatch = saved
		return nil
	}
	if saved == "" {
		// Accept caller-supplied seeds only before the first Git capture.
		// A queued override may still carry a patch that was just cleared.
		captured, err := s.store.HasGitCapture(ctx, sess.Summary.Id)
		if err != nil {
			return connect.NewError(connect.CodeInternal, err)
		}
		if !captured {
			return nil
		}
	}
	return connect.NewError(connect.CodeAborted, errors.New("Git 工作区冲突：请求补丁与会话快照不一致，请刷新会话后重试"))
}

// SubscribeRunEvents implements cursor-based (after_seq) lossless catch-up + live real-time streaming.
func (s *ExecutionService) SubscribeRunEvents(
	ctx context.Context,
	req *connect.Request[v1.SubscribeRunEventsRequest],
	stream *connect.ServerStream[v1.RunEvent],
) error {
	runID := strings.TrimSpace(req.Msg.RunId)
	if runID == "" {
		return connect.NewError(connect.CodeInvalidArgument, errors.New("run_id is required"))
	}

	// 1. Atomically subscribe to live bus and capture un-flushed in-memory events > after_seq.
	lastSeq := req.Msg.AfterSeq
	liveCh, memSnapshot, unsub := s.bus.Subscribe(runID, lastSeq)
	defer unsub()

	// 2. Replay durable historical events with seq > after_seq, merged with memSnapshot in seq order.
	history, err := s.store.ListRunEventsAfter(ctx, runID, lastSeq)
	if err != nil {
		return connect.NewError(connect.CodeInternal, err)
	}
	merged := mergeEventsBySeq(history, memSnapshot)
	for _, ev := range merged {
		if ev.Seq <= lastSeq {
			continue
		}
		if err := stream.Send(sanitizeRunEventForClient(ev)); err != nil {
			return err
		}
		lastSeq = ev.Seq
		if bus.IsTerminalEvent(ev) {
			return nil
		}
	}

	// Check if the run already reached a terminal state before our subscription.
	rec, err := s.store.GetRun(ctx, runID)
	if errors.Is(err, store.ErrNotFound) {
		return connect.NewError(connect.CodeNotFound, err)
	}
	if err == nil {
		if isTerminalRunStatus(rec.Status) {
			// Re-read durable tail events and merge with liveCh before closing (item 47).
			tail, _ := s.store.ListRunEventsAfter(ctx, runID, lastSeq)
			var liveTail []*v1.RunEvent
		drainInit:
			for {
				select {
				case ev := <-liveCh:
					if ev != nil && ev.Seq > lastSeq {
						liveTail = append(liveTail, ev)
					}
				default:
					break drainInit
				}
			}
			for _, ev := range mergeEventsBySeq(tail, liveTail) {
				if ev.Seq <= lastSeq {
					continue
				}
				if err := stream.Send(sanitizeRunEventForClient(ev)); err != nil {
					return err
				}
				lastSeq = ev.Seq
			}
			return nil
		}
	}

	// Like live deltas, queue hints use seq 0. They never enter the event log
	// or consume the worker's first sequence number. Refresh only on change.
	lastHint := ""
	queueHint := func(rec *v1.RunRecord) *v1.RunEvent {
		if lastSeq != 0 || rec.GetStatus() != v1.RunStatus_RUN_STATUS_QUEUED || s.hub == nil {
			return nil
		}
		detail := s.hub.QueueDetail(runID)
		if detail == "" || detail == lastHint {
			return nil
		}
		lastHint = detail
		return &v1.RunEvent{
			RunId: runID, SessionId: rec.SessionId, TimestampUnixMs: rec.StartedAtUnixMs,
			Payload: &v1.RunEvent_StatusChanged{StatusChanged: &v1.RunStatusChanged{
				Status: rec.Status, Detail: detail,
			}},
		}
	}
	if hint := queueHint(rec); hint != nil {
		if err := stream.Send(hint); err != nil {
			return err
		}
	}

	// 3. Forward live events with monotonic seq deduplication, emitting keepalive frames while idle.
	// Keepalive frames (seq=0, no payload) are stream-only: never persisted to SQLite nor published on the bus.
	keepalive := time.NewTicker(s.keepaliveInterval())
	defer keepalive.Stop()
	for {
		select {
		case <-ctx.Done():
			return nil
		case <-keepalive.C:
			// The run may have reached a terminal state without a terminal event reaching this stream
			// (e.g. events dropped from a full subscriber buffer); close instead of pinging forever.
			rec, err := s.store.GetRun(ctx, runID)
			if err == nil && rec != nil && isTerminalRunStatus(rec.Status) {
				stored, err := s.store.ListRunEventsAfter(ctx, runID, lastSeq)
				if err == nil {
					for _, ev := range stored {
						if ev == nil || ev.Seq <= lastSeq {
							continue
						}
						if err := stream.Send(sanitizeRunEventForClient(ev)); err != nil {
							return err
						}
						lastSeq = ev.Seq
					}
				}
			drain:
				for {
					select {
					case ev := <-liveCh:
						if ev != nil && ev.Seq > lastSeq {
							if err := stream.Send(sanitizeRunEventForClient(ev)); err != nil {
								return err
							}
							lastSeq = ev.Seq
						}
					default:
						break drain
					}
				}
				return nil
			}
			if hint := queueHint(rec); hint != nil {
				if err := stream.Send(hint); err != nil {
					return err
				}
				continue
			}
			// connect-go flushes the response writer after every stream.Send, so each frame is delivered immediately.
			if err := stream.Send(&v1.RunEvent{
				RunId:           runID,
				Seq:             0,
				TimestampUnixMs: time.Now().UnixMilli(),
			}); err != nil {
				return err
			}
		case ev := <-liveCh:
			if ev == nil {
				continue
			}
			if ev.GetStreamDelta() != nil && ev.Seq == 0 {
				if err := stream.Send(ev); err != nil {
					return err
				}
				continue
			}
			if ev.Seq <= lastSeq {
				continue
			}
			// A slow subscriber can fill the live channel. Worker events
			// are durable before broadcast, so recover the gap before moving
			// the cursor past an approval or message.
			if ev.Seq > lastSeq+1 {
				missing, err := s.store.ListRunEventsAfter(ctx, runID, lastSeq)
				if err != nil {
					return connect.NewError(connect.CodeInternal, err)
				}
				for _, item := range missing {
					if item.Seq >= ev.Seq {
						break
					}
					if err := stream.Send(sanitizeRunEventForClient(item)); err != nil {
						return err
					}
					lastSeq = item.Seq
				}
			}
			if err := stream.Send(sanitizeRunEventForClient(ev)); err != nil {
				return err
			}
			lastSeq = ev.Seq
			if bus.IsTerminalEvent(ev) {
				return nil
			}
		}
	}
}

func (s *ExecutionService) ResolveInterrupt(
	ctx context.Context,
	req *connect.Request[v1.ResolveInterruptRequest],
) (*connect.Response[v1.ResolveInterruptResponse], error) {
	res := req.Msg.Resolution
	if res == nil || res.InterruptId == "" {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("resolution with interrupt_id is required"))
	}
	if res.Decision < v1.InterruptDecision_INTERRUPT_DECISION_ALLOW_ONCE || res.Decision > v1.InterruptDecision_INTERRUPT_DECISION_ALLOW_PREFIX_RULE {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("invalid interrupt decision"))
	}
	if err := s.store.QueueResolution(ctx, res); err != nil {
		if errors.Is(err, store.ErrNotFound) {
			return nil, connect.NewError(connect.CodeNotFound, err)
		}
		if errors.Is(err, store.ErrResolutionConflict) {
			return nil, connect.NewError(connect.CodeAlreadyExists, err)
		}
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	if err := s.hub.SendInterruptResolution(res); err != nil {
		return nil, connect.NewError(connect.CodeUnavailable, errors.New("审批已保存，工作端重连后会自动转发，也可重试相同决定"))
	}
	return connect.NewResponse(&v1.ResolveInterruptResponse{Ok: true}), nil
}

func (s *ExecutionService) ListPendingInterrupts(
	ctx context.Context,
	req *connect.Request[v1.ListPendingInterruptsRequest],
) (*connect.Response[v1.ListPendingInterruptsResponse], error) {
	list, err := s.store.ListPendingInterrupts(ctx, req.Msg.ProjectId)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.ListPendingInterruptsResponse{Interrupts: list}), nil
}

func (s *ExecutionService) RevokeSessionGrant(
	ctx context.Context,
	req *connect.Request[v1.RevokeSessionGrantRequest],
) (*connect.Response[v1.RevokeSessionGrantResponse], error) {
	if strings.TrimSpace(req.Msg.SessionId) == "" {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("session_id is required"))
	}
	if !req.Msg.RevokeAll && strings.TrimSpace(req.Msg.GrantId) == "" {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("grant_id or revoke_all is required"))
	}
	remaining, revoked, err := s.store.RevokeSessionGrant(ctx, req.Msg.SessionId, req.Msg.GrantId, req.Msg.RevokeAll)
	if errors.Is(err, store.ErrNotFound) {
		return nil, connect.NewError(connect.CodeNotFound, err)
	}
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	cmd := &v1.RevokeSessionGrantCommand{
		SessionId: req.Msg.SessionId,
		RevokeAll: req.Msg.RevokeAll,
	}
	if revoked != nil {
		cmd.Kind = revoked.Kind
		cmd.Value = revoked.Value
	}
	if sess, serr := s.store.GetSession(ctx, req.Msg.SessionId); serr == nil && sess.GetSummary().GetActiveRunId() != "" {
		cmd.RunId = sess.Summary.ActiveRunId
	}
	s.hub.SendRevokeGrant(cmd)
	return connect.NewResponse(&v1.RevokeSessionGrantResponse{Grants: remaining}), nil
}

func (s *ExecutionService) RetryMcpServer(
	_ context.Context,
	req *connect.Request[v1.RetryMcpServerRequest],
) (*connect.Response[v1.RetryMcpServerResponse], error) {
	if strings.TrimSpace(req.Msg.RunId) == "" || strings.TrimSpace(req.Msg.ServerId) == "" {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("run_id and server_id are required"))
	}
	if err := s.hub.SendRetryMcp(req.Msg.RunId, req.Msg.ServerId); err != nil {
		return nil, connect.NewError(connect.CodeUnavailable, err)
	}
	return connect.NewResponse(&v1.RetryMcpServerResponse{Ok: true}), nil
}

func (s *ExecutionService) CancelRun(
	ctx context.Context,
	req *connect.Request[v1.CancelRunRequest],
) (*connect.Response[v1.CancelRunResponse], error) {
	if req.Msg.RunId == "" {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("run_id is required"))
	}
	waiting, err := s.store.CancelWaitingTurn(ctx, req.Msg.RunId)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	var cancelledQueued bool
	if !waiting {
		cancelledQueued, err = s.hub.CancelRun(req.Msg.RunId)
	}
	if waiting || cancelledQueued {
		ctx = context.WithoutCancel(ctx)
		now := time.Now().UnixMilli()
		if cancelledQueued {
			next, err := s.store.UpdateRunStatus(ctx, req.Msg.RunId, v1.RunStatus_RUN_STATUS_CANCELLED, "", "cancelled while queued", now)
			if err != nil {
				return nil, connect.NewError(connect.CodeInternal, err)
			}
			s.hub.DispatchNext(next)
		}
		rec, _ := s.store.GetRun(ctx, req.Msg.RunId)
		sessID := ""
		var nextSeq uint64 = 1
		if rec != nil {
			sessID = rec.SessionId
			nextSeq = rec.LatestSeq + 1
		}
		ev := &v1.RunEvent{
			RunId:           req.Msg.RunId,
			SessionId:       sessID,
			Seq:             nextSeq,
			TimestampUnixMs: now,
			Payload: &v1.RunEvent_StatusChanged{
				StatusChanged: &v1.RunStatusChanged{
					Status: v1.RunStatus_RUN_STATUS_CANCELLED,
					Detail: "cancelled while queued",
				},
			},
		}
		_ = s.store.AppendRunEvents(ctx, []*v1.RunEvent{ev})
		s.bus.Publish(ev)
		s.CleanupTerminalRun(req.Msg.RunId, sessID)
		return connect.NewResponse(&v1.CancelRunResponse{Ok: true}), nil
	}
	if err != nil {
		rec, getErr := s.store.GetRun(ctx, req.Msg.RunId)
		if getErr != nil {
			if errors.Is(getErr, store.ErrNotFound) {
				return nil, connect.NewError(connect.CodeNotFound, getErr)
			}
			return nil, connect.NewError(connect.CodeFailedPrecondition, err)
		}
		if isTerminalRunStatus(rec.Status) {
			return connect.NewResponse(&v1.CancelRunResponse{Ok: true}), nil
		}
		// Allow cancelling head-of-line QUEUED runs left untracked after a restart (item 05),
		// while protecting freshly admitted in-flight SubmitTurn calls from racing hub.Dispatch.
		if rec.Status == v1.RunStatus_RUN_STATUS_QUEUED && rec.WorkerId == "" && time.Since(time.UnixMilli(rec.StartedAtUnixMs)) < 2*time.Second {
			return nil, connect.NewError(connect.CodeFailedPrecondition, err)
		}
		wctx := context.WithoutCancel(ctx)
		now := time.Now().UnixMilli()
		detailMsg := "cancelled (worker unreachable)"
		if rec.Status == v1.RunStatus_RUN_STATUS_QUEUED && rec.WorkerId == "" {
			detailMsg = "cancelled while queued"
		}
		next, uerr := s.store.UpdateRunStatus(wctx, req.Msg.RunId, v1.RunStatus_RUN_STATUS_CANCELLED, rec.WorkerId, detailMsg, now)
		if uerr != nil {
			return nil, connect.NewError(connect.CodeInternal, uerr)
		}
		s.hub.CompleteRun(rec.WorkerId, req.Msg.RunId, next)
		ev := &v1.RunEvent{
			RunId:           req.Msg.RunId,
			SessionId:       rec.SessionId,
			Seq:             rec.LatestSeq + 1,
			TimestampUnixMs: now,
			Payload: &v1.RunEvent_StatusChanged{
				StatusChanged: &v1.RunStatusChanged{
					Status: v1.RunStatus_RUN_STATUS_CANCELLED,
					Detail: detailMsg,
				},
			},
		}
		_ = s.store.AppendRunEvents(wctx, []*v1.RunEvent{ev})
		s.bus.Publish(ev)
		s.CleanupTerminalRun(req.Msg.RunId, rec.SessionId)
		return connect.NewResponse(&v1.CancelRunResponse{Ok: true}), nil
	}
	return connect.NewResponse(&v1.CancelRunResponse{Ok: true}), nil
}

func (s *ExecutionService) GetRun(
	ctx context.Context,
	req *connect.Request[v1.GetRunRequest],
) (*connect.Response[v1.GetRunResponse], error) {
	rec, err := s.store.GetRun(ctx, req.Msg.RunId)
	if errors.Is(err, store.ErrNotFound) {
		return nil, connect.NewError(connect.CodeNotFound, err)
	}
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.GetRunResponse{Run: rec}), nil
}

func (s *ExecutionService) ListRuns(
	ctx context.Context,
	req *connect.Request[v1.ListRunsRequest],
) (*connect.Response[v1.ListRunsResponse], error) {
	list, err := s.store.ListRuns(ctx, req.Msg.SessionId, req.Msg.Limit)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.ListRunsResponse{Runs: list}), nil
}

func (s *ExecutionService) resolveWorkspace(
	req *v1.SubmitTurnRequest,
	proj *store.StoredProject,
	sess *v1.SessionDetail,
) (*v1.WorkspaceSource, error) {
	if req.WorkspaceOverride != nil && req.WorkspaceOverride.Kind != nil {
		return req.WorkspaceOverride, nil
	}
	if proj != nil && proj.Project != nil {
		p := proj.Project
		if strings.TrimSpace(p.DefaultRepoUrl) != "" {
			gitSecret, err := s.vault.Decrypt(proj.EncryptedGitSecret)
			if err != nil {
				return nil, err
			}
			ref := p.DefaultBranch
			if ref == "" {
				ref = "HEAD"
			}
			return &v1.WorkspaceSource{
				Kind: &v1.WorkspaceSource_Git{
					Git: &v1.GitWorkspace{
						RepoUrl:       p.DefaultRepoUrl,
						Ref:           ref,
						GitUsername:   p.GitUsername,
						GitSecret:     gitSecret,
						BaseDiffPatch: sess.LatestDiffPatch,
					},
				},
			}, nil
		}
	}
	if strings.HasPrefix(sess.LatestDiffPatch, "HarnessGroup-Git-") {
		return &v1.WorkspaceSource{
			Kind: &v1.WorkspaceSource_Git{
				Git: &v1.GitWorkspace{
					BaseDiffPatch: sess.LatestDiffPatch,
				},
			},
		}, nil
	}
	return &v1.WorkspaceSource{
		Kind: &v1.WorkspaceSource_EmptyScratch{EmptyScratch: true},
	}, nil
}

func (s *ExecutionService) resolveModelRouting(
	ctx context.Context,
	req *v1.SubmitTurnRequest,
	proj *store.StoredProject,
) (*v1.ModelRouting, error) {
	mainID := strings.TrimSpace(req.MainModelProfileId)
	if mainID == "" && proj != nil && proj.Project != nil {
		mainID = strings.TrimSpace(proj.Project.DefaultModelProfileId)
	}
	mainProfile, mainEp, err := s.loadDecryptedModelProfileAndEndpoint(ctx, mainID, true)
	if err != nil {
		return nil, err
	}
	if req.MainReasoningEffort != nil || req.MainReasoningLevel != "" {
		mainEp.ReasoningLevel = req.MainReasoningLevel
		mainEp.ReasoningEffort = req.GetMainReasoningEffort()
	}
	routing := &v1.ModelRouting{Main: mainEp}
	if evalID := strings.TrimSpace(req.EvaluatorModelProfileId); evalID != "" {
		ep, e := s.loadDecryptedModelEndpoint(ctx, evalID, false)
		if e != nil {
			// R07: Never silently fall back to main model when an explicit evaluator profile fails to load/decrypt.
			// Dispatch an explicit broken evaluator endpoint so the worker reports Goal Unverified with the exact reason.
			routing.Evaluator = &v1.ModelEndpoint{
				ProfileId: evalID,
				Name:      evalID,
				Model:     "",
				BaseUrl:   "",
			}
		} else {
			routing.Evaluator = ep
		}
	}
	if id := strings.TrimSpace(req.AuxiliaryModelProfileId); id != "" {
		routing.Auxiliary, _ = s.loadDecryptedModelEndpoint(ctx, id, false)
	}
	if req.LightweightModelProfileId != "" {
		if ep, e := s.loadDecryptedModelEndpoint(ctx, req.LightweightModelProfileId, false); e == nil {
			routing.Lightweight = ep
		}
	}
	if routing.Lightweight == nil && mainProfile != nil {
		compactionModel := strings.TrimSpace(mainProfile.CompactionModel)
		if compactionModel != "" || mainProfile.CompactionReasoningEffort != nil || mainProfile.CompactionReasoningLevel != "" {
			lw := proto.Clone(mainEp).(*v1.ModelEndpoint)
			if compactionModel != "" {
				lw.Model = compactionModel
			}
			if mainProfile.CompactionReasoningEffort != nil || mainProfile.CompactionReasoningLevel != "" {
				lw.ReasoningLevel = mainProfile.CompactionReasoningLevel
				lw.ReasoningEffort = mainProfile.GetCompactionReasoningEffort()
			}
			routing.Lightweight = lw
		}
	}
	if mainProfile != nil {
		if subLightModel := strings.TrimSpace(mainProfile.SubagentLightModel); subLightModel != "" {
			sl := proto.Clone(mainEp).(*v1.ModelEndpoint)
			sl.Model = subLightModel
			routing.SubagentLight = sl
		}
	}
	if routing.Lightweight == nil && routing.Auxiliary != nil {
		routing.Lightweight = proto.Clone(routing.Auxiliary).(*v1.ModelEndpoint)
	}
	if req.LightweightReasoningEffort != nil || req.LightweightReasoningLevel != "" {
		if routing.Lightweight == nil && routing.Main != nil {
			routing.Lightweight = proto.Clone(routing.Main).(*v1.ModelEndpoint)
		}
		if routing.Lightweight != nil {
			routing.Lightweight.ReasoningLevel = req.LightweightReasoningLevel
			routing.Lightweight.ReasoningEffort = req.GetLightweightReasoningEffort()
		}
	}
	// Set Priority after cloning auxiliary routes. Never transfer an opt-in to a
	// different account when a deleted profile falls back to the default.
	mainEp.Priority = req.MainPriority && !req.CompactContext && mainEp.Kind == v1.ProviderKind_PROVIDER_KIND_CHATGPT &&
		(mainID == "" || mainEp.ProfileId == mainID)
	for _, ep := range []*v1.ModelEndpoint{routing.Main, routing.Lightweight, routing.Evaluator, routing.Auxiliary, routing.SubagentLight} {
		if ep.GetKind() == v1.ProviderKind_PROVIDER_KIND_CHATGPT {
			if err := s.oauth.validateModelOptions(ctx, ep); err != nil {
				return nil, err
			}
		}
	}
	return routing, nil
}

func (s *ExecutionService) loadDecryptedModelEndpoint(ctx context.Context, profileID string, fallbackDefault bool) (*v1.ModelEndpoint, error) {
	_, ep, err := s.loadDecryptedModelProfileAndEndpoint(ctx, profileID, fallbackDefault)
	return ep, err
}

func (s *ExecutionService) loadDecryptedModelProfileAndEndpoint(ctx context.Context, profileID string, fallbackDefault bool) (*v1.ModelProfile, *v1.ModelEndpoint, error) {
	var (
		stored *store.StoredModelProfile
		err    error
	)
	if profileID != "" {
		stored, err = s.store.GetModelProfile(ctx, profileID)
	}
	if (stored == nil || errors.Is(err, store.ErrNotFound)) && fallbackDefault {
		stored, err = s.store.GetDefaultModelProfile(ctx)
	}
	if err != nil {
		return nil, nil, errors.New("no model profile configured")
	}
	p := stored.Profile
	baseURL := p.BaseUrl
	stream := p.Stream
	var apiKey string
	if p.Kind == v1.ProviderKind_PROVIDER_KIND_CHATGPT {
		// Obtain a fresh in-memory OAuth access token (auto-refreshing near expiry).
		// The token is injected into TaskDispatchBundle strictly in memory for the worker.
		var expiresAtMs int64
		apiKey, expiresAtMs, err = s.oauth.AccessTokenWithExpiry(ctx, p.Id, false)
		if err != nil {
			return nil, nil, err
		}
		if expiresAtMs > 0 {
			// Tell the worker when this token expires so it can refresh proactively.
			// Copied so the stored profile's header map is never mutated.
			headers := make(map[string]string, len(p.ExtraHeaders)+1)
			for k, v := range p.ExtraHeaders {
				headers[k] = v
			}
			headers[ChatGPTTokenExpiresAtHeader] = strconv.FormatInt(expiresAtMs, 10)
			p = proto.Clone(p).(*v1.ModelProfile)
			p.ExtraHeaders = headers
		}
		if strings.TrimSpace(baseURL) == "" {
			baseURL = chatGPTAPIBase
		}
		stream = true
	} else {
		if p.Kind == v1.ProviderKind_PROVIDER_KIND_GEMINI && strings.TrimSpace(baseURL) == "" {
			baseURL = geminiAPIBase
		}
		apiKey, err = s.vault.Decrypt(stored.EncryptedApiKey)
		if err != nil {
			return nil, nil, err
		}
	}
	return p, &v1.ModelEndpoint{
		ProfileId:              p.Id,
		Name:                   p.Name,
		Kind:                   p.Kind,
		BaseUrl:                baseURL,
		ApiKey:                 apiKey,
		Model:                  p.Model,
		MaxTokens:              p.MaxTokens,
		Temperature:            p.Temperature,
		Stream:                 stream,
		UseMaxCompletionTokens: p.UseMaxCompletionTokens,
		ExtraHeaders:           p.ExtraHeaders,
		ReasoningEffort:        p.ReasoningEffort,
		ReasoningLevel:         p.ReasoningLevel,
	}, nil
}

func (s *ExecutionService) resolveSkills(
	ctx context.Context,
	projectID string,
	req *v1.SubmitTurnRequest,
	proj *store.StoredProject,
) ([]*v1.SkillBundle, error) {
	all, err := s.store.ListSkills(ctx, projectID)
	if err != nil {
		return nil, err
	}
	var filter map[string]struct{}
	if req.UseSkillIdsOverride {
		filter = toSet(req.SkillIdsOverride)
	} else if proj != nil && proj.Project != nil && len(proj.Project.DefaultSkillIds) > 0 {
		filter = toSet(proj.Project.DefaultSkillIds)
	}
	candidates := all
	if filter != nil {
		candidates = make([]*v1.SkillBundle, 0, len(filter))
		for _, sk := range all {
			if _, ok := filter[sk.Id]; ok {
				candidates = append(candidates, sk)
			}
		}
	}
	// F09: Deduplicate same-name skills with deterministic priority: project > global.
	byName := make(map[string]*v1.SkillBundle, len(candidates))
	order := make([]string, 0, len(candidates))
	for _, sk := range candidates {
		key := strings.ToLower(strings.TrimSpace(sk.Name))
		if key == "" {
			key = sk.Id
		}
		existing, exists := byName[key]
		if !exists {
			order = append(order, key)
			byName[key] = sk
			continue
		}
		if strings.EqualFold(sk.Scope, "project") && !strings.EqualFold(existing.Scope, "project") {
			byName[key] = sk
		}
	}
	out := make([]*v1.SkillBundle, 0, len(order))
	for _, key := range order {
		out = append(out, byName[key])
	}
	return out, nil
}

func (s *ExecutionService) resolveMcpServers(
	ctx context.Context,
	req *v1.SubmitTurnRequest,
	proj *store.StoredProject,
) ([]*v1.McpServerSpec, error) {
	if proj == nil || proj.Project == nil || (req.UseMcpIdsOverride && len(req.McpIdsOverride) == 0) {
		return nil, nil
	}
	allStored, err := s.store.ListStoredMcpServers(ctx)
	if err != nil {
		return nil, err
	}
	var selected map[string]struct{}
	if proj.Project.UseDefaultMcpIds || len(proj.Project.DefaultMcpIds) > 0 {
		selected = toSet(proj.Project.DefaultMcpIds)
	}
	requested := toSet(req.McpIdsOverride)
	var out []*v1.McpServerSpec
	for _, stored := range allStored {
		m := stored.Spec
		if m == nil {
			continue
		}
		// An explicit workspace selection is an upper bound, even on retries.
		if selected != nil {
			if _, ok := selected[m.Id]; !ok {
				continue
			}
		} else if !req.UseMcpIdsOverride && !m.EnabledByDefault {
			continue
		}
		if req.UseMcpIdsOverride {
			if _, ok := requested[m.Id]; !ok {
				continue
			}
		}
		decrypted, err := decryptMcpForDispatch(s.vault, stored)
		if err != nil {
			return nil, err
		}
		out = append(out, decrypted)
	}
	return out, nil
}

func defaultPolicy() *v1.ExecutionPolicy {
	limitTurns := false
	doomLoop := true
	softCap := int32(160_000)
	autoWake := true
	return &v1.ExecutionPolicy{
		PermissionMode:         v1.PermissionMode_PERMISSION_MODE_ASK,
		MaxRounds:              120,
		InterruptTimeoutSec:    1800,
		MaxArtifactBytes:       store.DefaultArtifactLimit,
		CheckpointsEnabled:     true,
		LimitTurns:             &limitTurns,
		DoomLoopProtection:     &doomLoop,
		BackgroundMaxTurns:     80,
		SubagentMaxTurns:       30,
		SubagentTimeoutSeconds: 900,
		CustomContextLimit:     false,
		ContextCharLimit:       100_000,
		ContextSoftCapTokens:   &softCap,
		AutoWake:               &autoWake,
		Sandbox: &v1.SandboxPolicy{
			Enabled:      true,
			AllowNetwork: false,
		},
	}
}

func toSet(items []string) map[string]struct{} {
	m := make(map[string]struct{}, len(items))
	for _, item := range items {
		m[item] = struct{}{}
	}
	return m
}

func mergeEventsBySeq(a, b []*v1.RunEvent) []*v1.RunEvent {
	if len(b) == 0 {
		return a
	}
	if len(a) == 0 {
		return b
	}
	bySeq := make(map[uint64]*v1.RunEvent, len(a)+len(b))
	for _, ev := range a {
		if ev != nil {
			bySeq[ev.Seq] = ev
		}
	}
	for _, ev := range b {
		if ev != nil {
			bySeq[ev.Seq] = ev
		}
	}
	out := make([]*v1.RunEvent, 0, len(bySeq))
	for _, ev := range bySeq {
		out = append(out, ev)
	}
	sort.Slice(out, func(i, j int) bool { return out[i].Seq < out[j].Seq })
	return out
}

func (s *ExecutionService) registerAutoTitle(runID string, plan autoTitlePlan) {
	s.autoTitleMu.Lock()
	defer s.autoTitleMu.Unlock()
	if s.autoTitles == nil {
		s.autoTitles = make(map[string]autoTitlePlan)
	}
	s.autoTitles[runID] = plan
}

func (s *ExecutionService) takeAutoTitle(runID string) (autoTitlePlan, bool) {
	s.autoTitleMu.Lock()
	defer s.autoTitleMu.Unlock()
	if s.autoTitles == nil {
		return autoTitlePlan{}, false
	}
	plan, ok := s.autoTitles[runID]
	delete(s.autoTitles, runID)
	return plan, ok
}

func hasExplicitField(fields []string, name string) bool {
	for _, f := range fields {
		if f == name {
			return true
		}
	}
	return false
}

// applySessionPlanAndGoalToPolicy applies server-persisted session plan mode and goal state
// onto the resolved execution policy (S11), ensuring a MET goal never re-triggers.
func applySessionPlanAndGoalToPolicy(policy *v1.ExecutionPolicy, sum *v1.SessionSummary, ov *v1.ExecutionPolicy, fields []string) {
	if policy == nil || sum == nil {
		return
	}
	if !ov.GetPlanMode() && !hasExplicitField(fields, "plan_mode") {
		policy.PlanMode = sum.PlanMode
	}
	if sum.GoalStatus == v1.GoalStatus_GOAL_STATUS_MET {
		// Never re-trigger an already-met goal unless the caller supplied a brand-new different goal.
		reqGoal := strings.TrimSpace(ov.GetGoalCondition())
		if reqGoal == "" || reqGoal == sum.GoalCondition {
			policy.GoalCondition = ""
			policy.GoalPaused = false
			return
		}
	}
	if strings.TrimSpace(ov.GetGoalCondition()) == "" && !hasExplicitField(fields, "goal_condition") {
		if sum.GoalCondition != "" {
			policy.GoalCondition = sum.GoalCondition
		}
	}
	if !ov.GetGoalPaused() && !hasExplicitField(fields, "goal_paused") {
		if sum.GoalPaused || sum.GoalStatus == v1.GoalStatus_GOAL_STATUS_PAUSED {
			policy.GoalPaused = true
		}
	}
}

// sanitizeTaskForClient strips subagent execution details before sending to clients;
// clients only need running counts (todo_write already shows what is being worked on).
func sanitizeTaskForClient(t *v1.BackgroundTask) *v1.BackgroundTask {
	if t == nil || t.GetKind() != "subagent" {
		return t
	}
	cloned, ok := proto.Clone(t).(*v1.BackgroundTask)
	if !ok || cloned == nil {
		return t
	}
	cloned.Output = ""
	cloned.RequestJson = ""
	cloned.Messages = nil
	cloned.Steps = nil
	cloned.Patch = ""
	cloned.Worktree = ""
	return cloned
}

func sanitizeRunEventForClient(ev *v1.RunEvent) *v1.RunEvent {
	if ev == nil {
		return nil
	}
	tu, ok := ev.Payload.(*v1.RunEvent_TaskUpdated)
	if !ok || tu.TaskUpdated == nil || tu.TaskUpdated.GetKind() != "subagent" {
		return ev
	}
	cloned, ok := proto.Clone(ev).(*v1.RunEvent)
	if !ok || cloned == nil {
		return ev
	}
	cloned.Payload = &v1.RunEvent_TaskUpdated{TaskUpdated: sanitizeTaskForClient(tu.TaskUpdated)}
	return cloned
}

func (s *ExecutionService) ListBackgroundTasks(ctx context.Context, req *connect.Request[v1.ListBackgroundTasksRequest]) (*connect.Response[v1.ListBackgroundTasksResponse], error) {
	tasks, err := s.store.ListBackgroundTasks(ctx, req.Msg.SessionId)
	if err != nil {
		return nil, err
	}
	out := make([]*v1.BackgroundTask, 0, len(tasks))
	for _, t := range tasks {
		out = append(out, sanitizeTaskForClient(t))
	}
	return connect.NewResponse(&v1.ListBackgroundTasksResponse{Tasks: out}), nil
}
func (s *ExecutionService) CancelBackgroundTask(ctx context.Context, req *connect.Request[v1.CancelBackgroundTaskRequest]) (*connect.Response[v1.CancelBackgroundTaskResponse], error) {
	tasks, err := s.store.ListBackgroundTasks(ctx, req.Msg.SessionId)
	if err != nil {
		return nil, err
	}
	for _, t := range tasks {
		if t.Id == req.Msg.Id && t.RunId == req.Msg.RunId && t.Status == "running" {
			if err = s.hub.CancelBackgroundTask(req.Msg); err != nil {
				return nil, connect.NewError(connect.CodeUnavailable, err)
			}
			return connect.NewResponse(&v1.CancelBackgroundTaskResponse{}), nil
		}
	}
	return nil, connect.NewError(connect.CodeNotFound, errors.New("未找到该会话中的运行任务"))
}

func filterDispatchTools(bundle *v1.TaskDispatchBundle, chatOnly bool) {
	// Do not send credentials or executable specs to a worker that cannot
	// use MCP in this run. This also protects older workers during upgrades.
	features := bundle.Policy.GetToolFeatures()
	if chatOnly || bundle.CompactContext || (features != nil && features.SubagentEnabled != nil && !features.GetSubagentEnabled()) {
		bundle.AcpAgents = nil
	}
	if chatOnly || (features != nil && features.McpEnabled != nil && !features.GetMcpEnabled()) || bundle.CompactContext ||
		bundle.Policy.GetPermissionMode() == v1.PermissionMode_PERMISSION_MODE_READ_ONLY {
		bundle.McpServers = nil
	} else if bundle.Policy.GetPlanMode() {
		if os.Getenv("HG_CACHE_66_PLAN") == "1" {
			for i, spec := range bundle.McpServers {
				bundle.McpServers[i] = &v1.McpServerSpec{Id: spec.GetId(), Name: spec.GetName()}
			}
		} else {
			bundle.McpServers = nil
		}
	}
}
