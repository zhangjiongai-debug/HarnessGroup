package rpc

import (
	"context"
	"errors"
	"net/http"
	"net/url"
	"runtime"
	"strings"
	"time"

	"connectrpc.com/connect"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/crypto"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/scheduler"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/updater"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

const (
	APIVersion           = "v1.7.0"
	MinCompatibleVersion = "v1.0.0"
)

type CatalogService struct {
	store          store.Store
	vault          *crypto.Vault
	hub            *scheduler.Hub
	oauth          *ChatGPTOAuthManager
	modelSync      *ServerModelSync
	githubApp      *GitHubAppManager
	providerClient *http.Client
}

func NewCatalogService(st store.Store, vault *crypto.Vault, hub *scheduler.Hub, oauth *ChatGPTOAuthManager, ghApp ...*GitHubAppManager) *CatalogService {
	if oauth == nil {
		oauth = NewChatGPTOAuthManager(st, vault)
	}
	var gh *GitHubAppManager
	if len(ghApp) > 0 && ghApp[0] != nil {
		gh = ghApp[0]
	} else {
		gh = NewGitHubAppManager(st, vault)
	}
	// Share the restricted transport for billing and voice. Transcription may
	// take longer than model discovery. Billing has its own 10-second deadline.
	client := catalogHTTPClient("")
	transport := client.Transport.(*http.Transport)
	transport.ResponseHeaderTimeout = 50 * time.Second
	transport.IdleConnTimeout = 60 * time.Second
	return &CatalogService{store: st, vault: vault, hub: hub, oauth: oauth, githubApp: gh, providerClient: client}
}

func (s *CatalogService) GetSystemInfo(
	_ context.Context,
	_ *connect.Request[v1.GetSystemInfoRequest],
) (*connect.Response[v1.GetSystemInfoResponse], error) {
	return connect.NewResponse(&v1.GetSystemInfoResponse{
		ApiVersion:           APIVersion,
		MinCompatibleVersion: MinCompatibleVersion,
		Mode:                 v1.EndpointMode_ENDPOINT_MODE_CONTROL_PLANE,
		InstanceId:           s.hub.InstanceID(),
		Os:                   runtime.GOOS,
		Arch:                 runtime.GOARCH,
		OnlineWorkers:        s.hub.OnlineCount(),
		BuildVersion:         updater.Version,
		BuildCommit:          updater.Commit,
	}), nil
}

func (s *CatalogService) UpsertProject(
	ctx context.Context,
	req *connect.Request[v1.UpsertProjectRequest],
) (*connect.Response[v1.UpsertProjectResponse], error) {
	if req.Msg.Project == nil {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("project is required"))
	}
	if err := normalizeAndValidatePolicy(req.Msg.Project.DefaultPolicy); err != nil {
		return nil, connect.NewError(connect.CodeInvalidArgument, err)
	}
	var encSecret *string
	if req.Msg.GitSecret != nil {
		enc, err := s.vault.Encrypt(*req.Msg.GitSecret)
		if err != nil {
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		encSecret = &enc
	}
	p, err := s.store.UpsertProject(ctx, req.Msg.Project, encSecret, req.Msg.UpdateFields...)
	if errors.Is(err, store.ErrInvalidProjectField) {
		return nil, connect.NewError(connect.CodeInvalidArgument, err)
	}
	if errors.Is(err, store.ErrNotFound) {
		return nil, connect.NewError(connect.CodeNotFound, err)
	}
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.UpsertProjectResponse{Project: p}), nil
}

func (s *CatalogService) ListProjects(
	ctx context.Context,
	_ *connect.Request[v1.ListProjectsRequest],
) (*connect.Response[v1.ListProjectsResponse], error) {
	list, err := s.store.ListProjects(ctx)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.ListProjectsResponse{Projects: list}), nil
}

func (s *CatalogService) DeleteProject(
	ctx context.Context,
	req *connect.Request[v1.DeleteProjectRequest],
) (*connect.Response[v1.DeleteProjectResponse], error) {
	if err := s.store.DeleteProject(ctx, req.Msg.ProjectId); err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.DeleteProjectResponse{Ok: true}), nil
}

func (s *CatalogService) CreateSession(
	ctx context.Context,
	req *connect.Request[v1.CreateSessionRequest],
) (*connect.Response[v1.CreateSessionResponse], error) {
	sess, err := s.store.CreateSession(ctx, req.Msg.ProjectId, req.Msg.Title, req.Msg.ChatOnly)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.CreateSessionResponse{Session: sess}), nil
}

func (s *CatalogService) GetSession(
	ctx context.Context,
	req *connect.Request[v1.GetSessionRequest],
) (*connect.Response[v1.GetSessionResponse], error) {
	sess, err := s.store.GetSession(ctx, req.Msg.SessionId)
	if errors.Is(err, store.ErrNotFound) {
		return nil, connect.NewError(connect.CodeNotFound, err)
	}
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	if pos := req.Msg.ArchivePosition; pos != nil {
		if *pos == 0 || int(*pos) > len(sess.Archive) {
			return nil, connect.NewError(connect.CodeOutOfRange, errors.New("归档位置超出范围"))
		}
		sess = &v1.SessionDetail{Archive: sess.Archive[*pos-1 : *pos]}
	} else {
		sess.Archive = nil
	}
	return connect.NewResponse(&v1.GetSessionResponse{Session: sess}), nil
}

func (s *CatalogService) ListSessions(
	ctx context.Context,
	req *connect.Request[v1.ListSessionsRequest],
) (*connect.Response[v1.ListSessionsResponse], error) {
	list, err := s.store.ListSessions(ctx, req.Msg.ProjectId)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.ListSessionsResponse{Sessions: list}), nil
}

func (s *CatalogService) UpdateSession(
	ctx context.Context,
	req *connect.Request[v1.UpdateSessionRequest],
) (*connect.Response[v1.UpdateSessionResponse], error) {
	if reserved, err := s.store.TeamSession(ctx, req.Msg.SessionId); err != nil {
		return nil, err
	} else if reserved {
		return nil, connect.NewError(connect.CodeFailedPrecondition, errors.New("请先停止对应队友"))
	}
	sum, err := s.store.UpdateSession(ctx, req.Msg)
	if errors.Is(err, store.ErrNotFound) {
		return nil, connect.NewError(connect.CodeNotFound, err)
	}
	if errors.Is(err, store.ErrSessionBusy) {
		return nil, connect.NewError(connect.CodeAborted, err)
	}
	if errors.Is(err, store.ErrChatOnlyUnsupported) {
		return nil, connect.NewError(connect.CodeInvalidArgument, err)
	}
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.UpdateSessionResponse{Summary: sum}), nil
}

func (s *CatalogService) DuplicateSession(
	ctx context.Context,
	req *connect.Request[v1.DuplicateSessionRequest],
) (*connect.Response[v1.DuplicateSessionResponse], error) {
	if strings.TrimSpace(req.Msg.SessionId) == "" {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("session_id is required"))
	}
	dup, err := s.store.DuplicateSession(ctx, req.Msg.SessionId, req.Msg.Title)
	if errors.Is(err, store.ErrNotFound) {
		return nil, connect.NewError(connect.CodeNotFound, err)
	}
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.DuplicateSessionResponse{Session: dup}), nil
}

func (s *CatalogService) DeleteSession(
	ctx context.Context,
	req *connect.Request[v1.DeleteSessionRequest],
) (*connect.Response[v1.DeleteSessionResponse], error) {
	if reserved, err := s.store.TeamSession(ctx, req.Msg.SessionId); err != nil {
		return nil, err
	} else if reserved {
		return nil, connect.NewError(connect.CodeFailedPrecondition, errors.New("请先停止对应队友"))
	}
	if err := s.store.DeleteSession(ctx, req.Msg.SessionId); err != nil {
		if errors.Is(err, store.ErrSessionBusy) {
			return nil, connect.NewError(connect.CodeAborted, err)
		}
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.DeleteSessionResponse{Ok: true}), nil
}

func (s *CatalogService) getModelProfileWithSync(ctx context.Context, profileID string) (*store.StoredModelProfile, error) {
	stored, err := s.store.GetModelProfile(ctx, profileID)
	if (stored == nil || errors.Is(err, store.ErrNotFound)) && s.modelSync != nil && s.modelSync.Active() {
		if _, syncErr := s.modelSync.SyncFromServer(ctx); syncErr == nil {
			stored, err = s.store.GetModelProfile(ctx, profileID)
		}
	}
	return stored, err
}

func (s *CatalogService) UpsertModelProfile(
	ctx context.Context,
	req *connect.Request[v1.UpsertModelProfileRequest],
) (*connect.Response[v1.UpsertModelProfileResponse], error) {
	if req.Msg.Profile == nil {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("profile is required"))
	}
	if s.modelSync != nil && s.modelSync.Active() {
		body, err := wireJSONMarshal.Marshal(req.Msg)
		if err != nil {
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		rawResp, err := s.modelSync.ForwardServerJSON(ctx, "/harness.v1.CatalogService/UpsertModelProfile", body)
		if err != nil {
			return nil, err
		}
		var out v1.UpsertModelProfileResponse
		if err := wireJSONUnmarshal.Unmarshal(rawResp, &out); err != nil {
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		return connect.NewResponse(&out), nil
	}
	prof := req.Msg.Profile
	if prof.Kind == v1.ProviderKind_PROVIDER_KIND_CHATGPT {
		if strings.TrimSpace(prof.BaseUrl) == "" {
			prof.BaseUrl = chatGPTAPIBase
		}
		prof.Stream = true
	} else if prof.Kind == v1.ProviderKind_PROVIDER_KIND_GEMINI && strings.TrimSpace(prof.BaseUrl) == "" {
		prof.BaseUrl = geminiAPIBase
	}
	// Never reuse a stored secret on a different origin.
	if prof.Id != "" && req.Msg.ApiKey == nil {
		existing, err := s.store.GetModelProfile(ctx, prof.Id)
		if err != nil && !errors.Is(err, store.ErrNotFound) {
			return nil, connect.NewError(connect.CodeInternal, errors.New("读取模型配置失败"))
		}
		if existing != nil && existing.EncryptedApiKey != "" {
			before, e1 := url.Parse(strings.TrimSpace(existing.Profile.BaseUrl))
			after, e2 := url.Parse(strings.TrimSpace(prof.BaseUrl))
			if e1 != nil || e2 != nil || before.Scheme != after.Scheme || !strings.EqualFold(before.Host, after.Host) {
				return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("更换模型服务地址时请提供新地址对应的密钥"))
			}
		}
	}
	var encKey *string
	if req.Msg.ApiKey != nil {
		rawKey := *req.Msg.ApiKey
		enc, err := s.vault.Encrypt(rawKey)
		if err != nil {
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		encKey = &enc
		prof.MaskedApiKey = crypto.MaskSecret(rawKey)
	}
	saved, err := s.store.UpsertModelProfile(ctx, prof, encKey)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.UpsertModelProfileResponse{Profile: saved}), nil
}

func (s *CatalogService) ListModelProfiles(
	ctx context.Context,
	_ *connect.Request[v1.ListModelProfilesRequest],
) (*connect.Response[v1.ListModelProfilesResponse], error) {
	if s.modelSync != nil && s.modelSync.Active() && !s.modelSync.HasSynced() {
		_, _ = s.modelSync.SyncFromServer(ctx)
	}
	list, err := s.store.ListModelProfiles(ctx)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.ListModelProfilesResponse{Profiles: list}), nil
}

func (s *CatalogService) DeleteModelProfile(
	ctx context.Context,
	req *connect.Request[v1.DeleteModelProfileRequest],
) (*connect.Response[v1.DeleteModelProfileResponse], error) {
	if s.modelSync != nil && s.modelSync.Active() {
		body, err := wireJSONMarshal.Marshal(req.Msg)
		if err != nil {
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		if _, err := s.modelSync.ForwardServerJSON(ctx, "/harness.v1.CatalogService/DeleteModelProfile", body); err != nil {
			return nil, err
		}
		return connect.NewResponse(&v1.DeleteModelProfileResponse{Ok: true}), nil
	}
	if err := s.store.DeleteModelProfile(ctx, req.Msg.ProfileId); err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.DeleteModelProfileResponse{Ok: true}), nil
}

func (s *CatalogService) StartChatGptOAuth(
	ctx context.Context,
	req *connect.Request[v1.StartChatGptOAuthRequest],
) (*connect.Response[v1.StartChatGptOAuthResponse], error) {
	if s.modelSync != nil && s.modelSync.Active() {
		body, err := wireJSONMarshal.Marshal(req.Msg)
		if err != nil {
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		rawResp, err := s.modelSync.ForwardServerJSON(ctx, "/harness.v1.CatalogService/StartChatGptOAuth", body)
		if err != nil {
			return nil, err
		}
		var out v1.StartChatGptOAuthResponse
		if err := wireJSONUnmarshal.Unmarshal(rawResp, &out); err != nil {
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		return connect.NewResponse(&out), nil
	}
	authURL, state, err := s.oauth.StartAuth(ctx, req.Msg.ProfileId, req.Msg.RedirectUri, req.Msg.ForceConsent)
	if err != nil {
		return nil, connect.NewError(connect.CodeInvalidArgument, err)
	}
	return connect.NewResponse(&v1.StartChatGptOAuthResponse{
		AuthorizeUrl: authURL,
		State:        state,
	}), nil
}

func (s *CatalogService) CompleteChatGptOAuth(
	ctx context.Context,
	req *connect.Request[v1.CompleteChatGptOAuthRequest],
) (*connect.Response[v1.CompleteChatGptOAuthResponse], error) {
	if s.modelSync != nil && s.modelSync.Active() {
		body, err := wireJSONMarshal.Marshal(req.Msg)
		if err != nil {
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		rawResp, err := s.modelSync.ForwardServerJSON(ctx, "/harness.v1.CatalogService/CompleteChatGptOAuth", body)
		if err != nil {
			return nil, err
		}
		var out v1.CompleteChatGptOAuthResponse
		if err := wireJSONUnmarshal.Unmarshal(rawResp, &out); err != nil {
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		return connect.NewResponse(&out), nil
	}
	prof, err := s.oauth.CompleteAuth(ctx, req.Msg.ProfileId, req.Msg.State, req.Msg.Code, req.Msg.ClientId, req.Msg.Scope)
	if err != nil {
		return nil, connect.NewError(connect.CodeFailedPrecondition, err)
	}
	return connect.NewResponse(&v1.CompleteChatGptOAuthResponse{Profile: prof}), nil
}

func (s *CatalogService) SignOutChatGptOAuth(
	ctx context.Context,
	req *connect.Request[v1.SignOutChatGptOAuthRequest],
) (*connect.Response[v1.SignOutChatGptOAuthResponse], error) {
	if s.modelSync != nil && s.modelSync.Active() {
		body, err := wireJSONMarshal.Marshal(req.Msg)
		if err != nil {
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		rawResp, err := s.modelSync.ForwardServerJSON(ctx, "/harness.v1.CatalogService/SignOutChatGptOAuth", body)
		if err != nil {
			return nil, err
		}
		var out v1.SignOutChatGptOAuthResponse
		if err := wireJSONUnmarshal.Unmarshal(rawResp, &out); err != nil {
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		return connect.NewResponse(&out), nil
	}
	prof, revoked, err := s.oauth.SignOut(ctx, req.Msg.ProfileId)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.SignOutChatGptOAuthResponse{
		Profile:       prof,
		RemoteRevoked: revoked,
	}), nil
}

func (s *CatalogService) ListMemories(
	ctx context.Context,
	req *connect.Request[v1.ListMemoriesRequest],
) (*connect.Response[v1.ListMemoriesResponse], error) {
	pid := req.Msg.ProjectId
	if pid == "" {
		pid = "default"
	}
	list, err := s.store.ListMemories(ctx, pid)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	state, err := s.store.GetMemoryConsolidationState(ctx, pid)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.ListMemoriesResponse{
		Memories:           list,
		ConsolidationState: state,
	}), nil
}

func (s *CatalogService) UpsertMemory(
	ctx context.Context,
	req *connect.Request[v1.UpsertMemoryRequest],
) (*connect.Response[v1.UpsertMemoryResponse], error) {
	if req.Msg.Memory == nil {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("memory is required"))
	}
	if err := ValidateAndNormalizeMemory(req.Msg.Memory); err != nil {
		return nil, connect.NewError(connect.CodeInvalidArgument, err)
	}
	pid := req.Msg.ProjectId
	if pid == "" {
		pid = "default"
	}
	saved, err := s.store.UpsertMemory(ctx, pid, req.Msg.Memory)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.UpsertMemoryResponse{Memory: saved}), nil
}

func (s *CatalogService) DeleteMemory(
	ctx context.Context,
	req *connect.Request[v1.DeleteMemoryRequest],
) (*connect.Response[v1.DeleteMemoryResponse], error) {
	pid := req.Msg.ProjectId
	if pid == "" {
		pid = "default"
	}
	if err := s.store.DeleteMemory(ctx, pid, req.Msg.Slug); err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.DeleteMemoryResponse{Ok: true}), nil
}

func (s *CatalogService) ListSkills(
	ctx context.Context,
	req *connect.Request[v1.ListSkillsRequest],
) (*connect.Response[v1.ListSkillsResponse], error) {
	list, err := s.store.ListSkills(ctx, req.Msg.ProjectId)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.ListSkillsResponse{Skills: list}), nil
}

func (s *CatalogService) UpsertSkill(
	ctx context.Context,
	req *connect.Request[v1.UpsertSkillRequest],
) (*connect.Response[v1.UpsertSkillResponse], error) {
	if req.Msg.Skill == nil {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("skill is required"))
	}
	if err := ValidateAndNormalizeSkill(req.Msg.ProjectId, req.Msg.Skill); err != nil {
		return nil, connect.NewError(connect.CodeInvalidArgument, err)
	}
	saved, err := s.store.UpsertSkill(ctx, req.Msg.ProjectId, req.Msg.Skill, req.Msg.ReplaceBundledFiles)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.UpsertSkillResponse{Skill: saved}), nil
}

func (s *CatalogService) DeleteSkill(
	ctx context.Context,
	req *connect.Request[v1.DeleteSkillRequest],
) (*connect.Response[v1.DeleteSkillResponse], error) {
	if strings.TrimSpace(req.Msg.SkillId) == "" {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("skill_id is required"))
	}
	if err := s.store.DeleteSkill(ctx, req.Msg.SkillId); err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.DeleteSkillResponse{Ok: true}), nil
}

func (s *CatalogService) ListMcpServers(
	ctx context.Context,
	_ *connect.Request[v1.ListMcpServersRequest],
) (*connect.Response[v1.ListMcpServersResponse], error) {
	stored, err := s.store.ListStoredMcpServers(ctx)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	list := make([]*v1.McpServerSpec, 0, len(stored))
	for _, item := range stored {
		masked, err := maskMcpForCatalog(s.vault, item)
		if err != nil {
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		if masked != nil {
			list = append(list, masked)
		}
	}
	return connect.NewResponse(&v1.ListMcpServersResponse{McpServers: list}), nil
}

func (s *CatalogService) UpsertMcpServer(
	ctx context.Context,
	req *connect.Request[v1.UpsertMcpServerRequest],
) (*connect.Response[v1.UpsertMcpServerResponse], error) {
	if req.Msg.McpServer == nil {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("mcp_server is required"))
	}
	allStored, err := s.store.ListStoredMcpServers(ctx)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	if err := validateMcpSpecAndCollision(req.Msg.McpServer, allStored); err != nil {
		code := connect.CodeInvalidArgument
		if strings.Contains(err.Error(), "冲突") {
			code = connect.CodeAlreadyExists
		}
		return nil, connect.NewError(code, err)
	}
	var existing *store.StoredMcpServer
	if req.Msg.McpServer.Id != "" {
		for _, item := range allStored {
			if item.Spec != nil && item.Spec.Id == req.Msg.McpServer.Id {
				existing = item
				break
			}
		}
	}
	sanitized, encSecrets, err := prepareMcpForStorage(s.vault, existing, req.Msg.McpServer, req.Msg.PreserveSecretKeys)
	if err != nil {
		return nil, connect.NewError(connect.CodeInvalidArgument, err)
	}
	saved, err := s.store.UpsertStoredMcpServer(ctx, sanitized, encSecrets)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.UpsertMcpServerResponse{McpServer: saved}), nil
}

func (s *CatalogService) DeleteMcpServer(
	ctx context.Context,
	req *connect.Request[v1.DeleteMcpServerRequest],
) (*connect.Response[v1.DeleteMcpServerResponse], error) {
	if err := s.store.DeleteMcpServer(ctx, req.Msg.McpId); err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.DeleteMcpServerResponse{Ok: true}), nil
}
