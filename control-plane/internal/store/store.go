package store

import (
	"context"

	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

type StoredProject struct {
	Project            *v1.Project
	EncryptedGitSecret string
}

type StoredModelProfile struct {
	Profile          *v1.ModelProfile
	EncryptedApiKey  string
	EncryptedBilling string
}

type StoredChatGPTOAuth struct {
	ProfileID             string
	EncryptedCredential   string
	EncryptedRegistration string
}

type StoredGitHubAppConfig struct {
	AppID               string
	AppSlug             string
	EncryptedPrivateKey string
	InstallationID      string
	AccountLogin        string
	RepositorySelection string
	RepositoriesJSON    string
	UpdatedAtMs         int64
}

type StoredSshHost struct {
	Host                *v1.SshHostConfig
	EncryptedPrivateKey string
	EncryptedPassword   string
}

type StoredK8SCluster struct {
	Cluster             *v1.K8SClusterConfig
	EncryptedKubeconfig string
}

type StoredArtifact struct {
	Meta        *v1.ArtifactMeta
	StoragePath string
}

type StoredMcpServer struct {
	Spec             *v1.McpServerSpec
	EncryptedSecrets string
}

type RecoverableRun struct {
	Record           *v1.RunRecord
	EncryptedOptions string
	Dispatched       bool
}

// Store abstracts persistence so the Control Plane process remains 100% stateless.
// Tier 1 uses embedded pure-Go SQLite; Tier 2 swaps in PostgreSQL with identical semantics.
type Store interface {
	TeamSession(context.Context, string) (bool, error)
	ProjectSchedules(context.Context, string) (map[string][]byte, error)
	SaveProjectSchedule(context.Context, string, []byte, bool) error
	ProjectBoards(context.Context, string) (map[string][]byte, error)
	PutWorkflow(context.Context, string, string, string, []byte) error
	WorkflowRecords(context.Context, string, string, string) ([][]byte, error)
	SaveProjectBoard(context.Context, string, []byte, bool) error
	Close() error

	// Projects
	UpsertProject(ctx context.Context, p *v1.Project, encryptedGitSecret *string, updateFields ...string) (*v1.Project, error)
	GetProject(ctx context.Context, projectID string) (*StoredProject, error)
	ListProjects(ctx context.Context) ([]*v1.Project, error)
	DeleteProject(ctx context.Context, projectID string) error

	// Sessions
	ClientPosition(ctx context.Context, userKey string) (*ClientPosition, error)
	SaveClientPosition(ctx context.Context, userKey string, position ClientPosition) error
	SaveClientSessionPreferences(context.Context, string, string, ClientSessionPreferences) error
	ClientSessionPreferences(context.Context, string, string) (*ClientSessionPreferences, error)
	CreateSession(ctx context.Context, projectID, title string, chatOnly ...bool) (*v1.SessionDetail, error)
	GetSession(ctx context.Context, sessionID string) (*v1.SessionDetail, error)
	HasGitCapture(ctx context.Context, sessionID string) (bool, error)
	ListSessions(ctx context.Context, projectID string) ([]*v1.SessionSummary, error)
	UpdateSessionTitle(ctx context.Context, sessionID, title string) (*v1.SessionSummary, error)
	UpdateSession(ctx context.Context, req *v1.UpdateSessionRequest) (*v1.SessionSummary, error)
	DuplicateSession(ctx context.Context, sessionID, title string) (*v1.SessionDetail, error)
	ApplyGeneratedTitle(ctx context.Context, sessionID, expectedLastMsgID, title string, force bool, usage *v1.UsageRecord, activity *v1.ActivityEntry) (*v1.SessionSummary, bool, error)
	RecordSessionActivityAndUsage(ctx context.Context, sessionID string, usage []*v1.UsageRecord, activities []*v1.ActivityEntry) error
	// EnqueueTurn reserves the session or queues the input. Only the owner gets a snapshot.
	EnqueueTurn(ctx context.Context, rec *v1.RunRecord, req *v1.SubmitTurnRequest, encryptedOptions string) (*ReadyTurn, error)
	CancelWaitingTurn(ctx context.Context, runID string) (bool, error)
	GetSessionWarmWorker(ctx context.Context, sessionID string, nowMs int64) (string, error)
	DeleteSession(ctx context.Context, sessionID string) error

	// Model Profiles
	UpsertModelProfile(ctx context.Context, p *v1.ModelProfile, encryptedApiKey *string) (*v1.ModelProfile, error)
	UpdateModelProfileOAuthStatus(ctx context.Context, profileID string, connected bool, email string, planUsageEnabled bool, expiresAtUnixMs int64, reauthRequired bool) (*v1.ModelProfile, error)
	GetModelProfile(ctx context.Context, profileID string) (*StoredModelProfile, error)
	GetDefaultModelProfile(ctx context.Context) (*StoredModelProfile, error)
	ListModelProfiles(ctx context.Context) ([]*v1.ModelProfile, error)
	SetProfileBilling(ctx context.Context, profileID, baseURL, encrypted string) error
	DeleteModelProfile(ctx context.Context, profileID string) error

	// App metadata & ChatGPT OAuth (encrypted secrets stored ONLY on Control Plane)
	GetMeta(ctx context.Context, key string) (string, error)
	SetMeta(ctx context.Context, key, value string) error
	GetChatGPTOAuth(ctx context.Context, profileID string) (*StoredChatGPTOAuth, error)
	SaveChatGPTOAuthCredential(ctx context.Context, profileID, encryptedCredential string) error
	DeleteChatGPTOAuthCredential(ctx context.Context, profileID string) error
	SaveChatGPTOAuthRegistration(ctx context.Context, profileID, encryptedRegistration string) error
	DeleteChatGPTOAuthAll(ctx context.Context, profileID string) error

	// GitHub App (encrypted PEM private key stored ONLY on Control Plane)
	GetGitHubAppConfig(ctx context.Context) (*StoredGitHubAppConfig, error)
	SaveGitHubAppConfig(ctx context.Context, cfg *StoredGitHubAppConfig) error
	DeleteGitHubAppConfig(ctx context.Context) error

	// Memories
	ListMemories(ctx context.Context, projectID string) ([]*v1.MemoryItem, error)
	UpsertMemory(ctx context.Context, projectID string, item *v1.MemoryItem) (*v1.MemoryItem, error)
	InsertMemoryIfAbsent(ctx context.Context, projectID string, item *v1.MemoryItem) (*v1.MemoryItem, bool, error)
	DeleteMemory(ctx context.Context, projectID, slug string) error
	GetMemoryConsolidationState(ctx context.Context, projectID string) (*v1.MemoryConsolidationState, error)
	ConsolidateReplaceMemories(ctx context.Context, projectID string, expectedVersions map[string]uint64, newItems []*v1.MemoryItem, nowMs int64) ([]*v1.MemoryItem, *v1.MemoryConsolidationState, error)
	RollbackMemoryConsolidation(ctx context.Context, projectID string) ([]*v1.MemoryItem, *v1.MemoryConsolidationState, error)

	// Skills
	ListSkills(ctx context.Context, projectID string) ([]*v1.SkillBundle, error)
	UpsertSkill(ctx context.Context, projectID string, skill *v1.SkillBundle, replaceBundledFiles ...bool) (*v1.SkillBundle, error)
	DeleteSkill(ctx context.Context, skillID string) error

	// MCP Servers
	ListMcpServers(ctx context.Context) ([]*v1.McpServerSpec, error)
	UpsertMcpServer(ctx context.Context, spec *v1.McpServerSpec) (*v1.McpServerSpec, error)
	ListStoredMcpServers(ctx context.Context) ([]*StoredMcpServer, error)
	GetStoredMcpServer(ctx context.Context, mcpID string) (*StoredMcpServer, error)
	UpsertStoredMcpServer(ctx context.Context, spec *v1.McpServerSpec, encryptedSecrets string) (*v1.McpServerSpec, error)
	DeleteMcpServer(ctx context.Context, mcpID string) error

	// External ACP Agents & Audit (X01-X02)
	ListAcpAgents(ctx context.Context) ([]*StoredAcpAgent, error)
	GetAcpAgent(ctx context.Context, id string) (*StoredAcpAgent, error)
	UpsertAcpAgent(ctx context.Context, item *StoredAcpAgent) (*StoredAcpAgent, error)
	DeleteAcpAgent(ctx context.Context, id string) error
	AppendAcpAudit(ctx context.Context, rec *AcpAuditRecord) error
	ListAcpAudit(ctx context.Context, projectID, sessionID string, limit int) ([]*AcpAuditRecord, error)

	// Session Grants & Cross-session Interrupts (S08)
	ListSessionGrants(ctx context.Context, sessionID string) ([]*v1.SessionGrant, error)
	RevokeSessionGrant(ctx context.Context, sessionID, grantID string, revokeAll bool) ([]*v1.SessionGrant, *v1.SessionGrant, error)
	ListPendingInterrupts(ctx context.Context, projectID string) ([]*v1.InterruptRequest, error)

	// Checkpoints & Git State (F02–F04)
	BindRunWorkspace(ctx context.Context, runID, sessionID, repo string) error
	WorkspaceIdentity(ctx context.Context, sessionID string) (WorkspaceIdentity, error)
	ListCheckpoints(ctx context.Context, sessionID string) ([]*v1.CheckpointRecord, error)
	GetCheckpoint(ctx context.Context, sessionID, checkpointID string) (*v1.CheckpointRecord, error)
	GetCheckpointBlobs(ctx context.Context, hashes []string) (map[string][]byte, error)
	SaveCheckpoint(ctx context.Context, sessionID string, cp *v1.CheckpointRecord, blobs []*v1.CheckpointBlob) error
	IsSessionIdle(ctx context.Context, sessionID string) (bool, error)
	ComputeSessionChanges(ctx context.Context, sessionID string) ([]*v1.SessionFileChangeSummary, error)
	ApplyCheckpointRestore(ctx context.Context, m CheckpointRestoreMutation) (*CheckpointRestoreMutationResult, error)
	ApplyGitMutation(ctx context.Context, sessionID string, expected WorkspaceIdentity, hasGitUpdate bool, newDiffPatch string, pushError *string, backupCp *v1.CheckpointRecord, backupBlobs []*v1.CheckpointBlob) error

	// Runs, Events & Interrupts
	UpdateRunStatus(ctx context.Context, runID string, status v1.RunStatus, workerID string, errMsg string, finishedAtMs int64) (*ReadyTurn, error)
	MarkRunDispatched(ctx context.Context, runID string) error
	ListRecoverableRuns(ctx context.Context) ([]*RecoverableRun, error)
	GetRun(ctx context.Context, runID string) (*v1.RunRecord, error)
	ListRuns(ctx context.Context, sessionID string, limit int32) ([]*v1.RunRecord, error)
	ListBackgroundTasks(context.Context, string) ([]*v1.BackgroundTask, error)
	SaveWakeOptions(context.Context, string, string) error
	AppendRunEvents(ctx context.Context, events []*v1.RunEvent) error
	ListRunEventsAfter(ctx context.Context, runID string, afterSeq uint64) ([]*v1.RunEvent, error)
	AppendWorkerEvents(ctx context.Context, workerID string, events []*v1.RunEvent) ([]*v1.RunEvent, error)
	QueueResolution(ctx context.Context, res *v1.InterruptResolution) error
	PendingResolutions(ctx context.Context, workerID string) ([]*v1.InterruptResolution, error)
	CommitWorkerRun(ctx context.Context, workerID string, commit *v1.TaskCommitBundle, warmTTLms int64, terminal *v1.RunEvent) (*ReadyTurn, error)
	CommitRunBundle(ctx context.Context, workerID string, commit *v1.TaskCommitBundle, warmTTLms int64) (*ReadyTurn, error)

	// Artifacts
	SetArtifactLimit(ctx context.Context, runID string, limit int64) error
	ArtifactLimit(ctx context.Context, runID string) (int64, error)
	ExtendArtifact(ctx context.Context, id, runID string, expectedExpiry int64) (*v1.ArtifactMeta, error)
	SaveArtifact(ctx context.Context, meta *v1.ArtifactMeta, storagePath string) error
	ListArtifacts(ctx context.Context, sessionID, runID string) ([]*v1.ArtifactMeta, error)
	GetArtifact(ctx context.Context, artifactID string) (*StoredArtifact, error)
	DeleteExpiredArtifacts(ctx context.Context, nowMs int64) ([]string, error)

	// Cluster Compute Configs (SSH & K8s)
	UpsertSshHost(ctx context.Context, host *v1.SshHostConfig, encryptedPrivKey, encryptedPass *string) (*v1.SshHostConfig, error)
	GetSshHost(ctx context.Context, id string) (*StoredSshHost, error)
	ListSshHosts(ctx context.Context) ([]*v1.SshHostConfig, error)
	DeleteSshHost(ctx context.Context, id string) error

	UpsertK8SCluster(ctx context.Context, c *v1.K8SClusterConfig, encryptedKubeconfig *string) (*v1.K8SClusterConfig, error)
	GetK8SCluster(ctx context.Context, id string) (*StoredK8SCluster, error)
	ListK8SClusters(ctx context.Context) ([]*v1.K8SClusterConfig, error)
	DeleteK8SCluster(ctx context.Context, id string) error

	UpsertEnvTemplate(ctx context.Context, t *v1.EnvTemplate) (*v1.EnvTemplate, error)
	GetEnvTemplate(ctx context.Context, id string) (*v1.EnvTemplate, error)
	ListEnvTemplates(ctx context.Context, clusterID string) ([]*v1.EnvTemplate, error)
	DeleteEnvTemplate(ctx context.Context, id string) error

	// Storage maintenance
	StorageStats(ctx context.Context) (*StorageStats, error)
	CleanupStorage(ctx context.Context, opts StorageCleanupOptions) (*StorageCleanupResult, error)
}
