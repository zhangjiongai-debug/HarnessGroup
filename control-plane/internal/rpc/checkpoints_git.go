package rpc

import (
	"context"
	"crypto/rand"
	"encoding/hex"
	"errors"
	"fmt"
	"sort"
	"strings"
	"time"
	"unicode"
	"unicode/utf8"

	"connectrpc.com/connect"
	"github.com/google/uuid"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/scheduler"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

func makeCheckpointID(prefix string) string {
	var b [4]byte
	_, _ = rand.Read(b[:])
	return fmt.Sprintf("%s_%s", prefix, hex.EncodeToString(b[:]))
}

func (s *ExecutionService) loadWorkspaceForSessionAction(
	ctx context.Context,
	sess *v1.SessionDetail,
) (*v1.WorkspaceSource, string, string, string, bool, error) {
	var proj *store.StoredProject
	if sess.Summary != nil && sess.Summary.ProjectId != "" {
		p, err := s.store.GetProject(ctx, sess.Summary.ProjectId)
		if err != nil && !errors.Is(err, store.ErrNotFound) {
			return nil, "", "", "", false, err
		}
		proj = p
	}
	if proj != nil && proj.Project != nil && strings.TrimSpace(proj.Project.DefaultRepoUrl) != "" {
		gitSecret, err := s.vault.Decrypt(proj.EncryptedGitSecret)
		if err != nil {
			return nil, "", "", "", false, err
		}
		ref := proj.Project.DefaultBranch
		if ref == "" {
			ref = "HEAD"
		}
		ws := &v1.WorkspaceSource{
			Kind: &v1.WorkspaceSource_Git{
				Git: &v1.GitWorkspace{
					RepoUrl:       proj.Project.DefaultRepoUrl,
					Ref:           ref,
					GitUsername:   proj.Project.GitUsername,
					GitSecret:     gitSecret,
					BaseDiffPatch: sess.LatestDiffPatch,
				},
			},
		}
		probe := &v1.TaskDispatchBundle{Workspace: ws}
		s.githubApp.InjectIntoBundle(ctx, probe)
		return ws, probe.GithubAccessToken, probe.GithubBotName, probe.GithubBotEmail, true, nil
	}
	// Scratch workspace: if previously initialized via git init (F04), pass the saved scratch git snapshot.
	if strings.HasPrefix(sess.LatestDiffPatch, "HarnessGroup-Git-") {
		ws := &v1.WorkspaceSource{
			Kind: &v1.WorkspaceSource_Git{
				Git: &v1.GitWorkspace{
					BaseDiffPatch: sess.LatestDiffPatch,
				},
			},
		}
		return ws, "", "", "", true, nil
	}
	return &v1.WorkspaceSource{
		Kind: &v1.WorkspaceSource_EmptyScratch{EmptyScratch: true},
	}, "", "", "", false, nil
}

// ListCheckpoints returns all persisted checkpoints and net session file changes (works even after worker cleanup).
func (s *ExecutionService) ListCheckpoints(
	ctx context.Context,
	req *connect.Request[v1.ListCheckpointsRequest],
) (*connect.Response[v1.ListCheckpointsResponse], error) {
	sessionID := strings.TrimSpace(req.Msg.SessionId)
	if sessionID == "" {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("session_id is required"))
	}
	if _, err := s.store.GetSession(ctx, sessionID); err != nil {
		if errors.Is(err, store.ErrNotFound) {
			return nil, connect.NewError(connect.CodeNotFound, err)
		}
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	cps, err := s.store.ListCheckpoints(ctx, sessionID)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	identity, err := s.store.WorkspaceIdentity(ctx, sessionID)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	for _, cp := range cps {
		cp.ReadOnly = !identity.Matches(cp)
	}
	// Return newest first (matching HarnessStudio CheckpointStore.list).
	reversed := make([]*v1.CheckpointRecord, len(cps))
	for i := range cps {
		reversed[i] = cps[len(cps)-1-i]
	}
	changes, err := s.store.ComputeSessionChanges(ctx, sessionID)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.ListCheckpointsResponse{
		Checkpoints:           reversed,
		SessionChanges:        changes,
		MaxTrackedFileBytes:   store.MaxTrackedFileBytes,
		MaxWorkspaceScanFiles: store.MaxWorkspaceScanFiles,
		ExcludedDirectories:   append([]string(nil), store.ExcludedCheckpointDirectories...),
	}), nil
}

// CreateManualCheckpoint captures a full content-addressed workspace snapshot when the session is idle.
func (s *ExecutionService) CreateManualCheckpoint(
	ctx context.Context,
	req *connect.Request[v1.CreateManualCheckpointRequest],
) (*connect.Response[v1.CreateManualCheckpointResponse], error) {
	sessionID := strings.TrimSpace(req.Msg.SessionId)
	if sessionID == "" {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("session_id is required"))
	}
	idle, err := s.store.IsSessionIdle(ctx, sessionID)
	if err != nil {
		if errors.Is(err, store.ErrNotFound) {
			return nil, connect.NewError(connect.CodeNotFound, err)
		}
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	if !idle {
		return nil, connect.NewError(connect.CodeFailedPrecondition, store.ErrSessionBusy)
	}
	identity, err := s.store.WorkspaceIdentity(ctx, sessionID)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	sess, err := s.store.GetSession(ctx, sessionID)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	anchor := int32(len(sess.Messages))
	title := strings.TrimSpace(req.Msg.Title)
	ws, ghToken, botName, botEmail, isGit, err := s.loadWorkspaceForSessionAction(ctx, sess)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}

	var cp *v1.CheckpointRecord
	var blobs []*v1.CheckpointBlob

	if isGit {
		warmWorker, _ := s.store.GetSessionWarmWorker(ctx, sessionID, time.Now().UnixMilli())
		actionCtx, cancel := context.WithTimeout(ctx, 60*time.Second)
		defer cancel()
		if err := s.checkDispatchWorkspace(ctx, sessionID, identity, sess, ws); err != nil {
			return nil, err
		}
		resp, err := s.hub.ExecuteWorkspaceAction(actionCtx, &v1.WorkspaceActionRequest{
			ActionId:          uuid.NewString(),
			SessionId:         sessionID,
			Kind:              v1.WorkspaceActionKind_WORKSPACE_ACTION_KIND_CAPTURE_CHECKPOINT,
			Workspace:         ws,
			GithubAccessToken: ghToken,
			GithubBotName:     botName,
			GithubBotEmail:    botEmail,
			CheckpointTitle:   title,
		}, req.Msg.Target, warmWorker)
		if err != nil {
			if errors.Is(err, scheduler.ErrNoWorkerAvailable) {
				return nil, connect.NewError(connect.CodeUnavailable, errors.New("没有在线的工作节点可用于创建工作区快照"))
			}
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		if !resp.Ok || resp.Checkpoint == nil {
			return nil, connect.NewError(connect.CodeInternal, errors.New(nonEmpty(resp.ErrorMessage, "创建手动检查点失败")))
		}
		cp = resp.Checkpoint
		cp.SessionId = sessionID
		cp.AnchorMessageCount = &anchor
		cp.AgentName = "user"
		cp.ToolName = "manual"
		cp.Kind = v1.CheckpointKind_CHECKPOINT_KIND_MANUAL
		blobs = resp.Blobs
	} else {
		// Scratch workspace: build snapshot from latest known states across existing checkpoints.
		existing, err := s.store.ListCheckpoints(ctx, sessionID)
		if err != nil {
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		tree := make(map[string]*v1.FileSnapshot)
		for _, rec := range existing {
			if !identity.Matches(rec) {
				continue
			}
			if rec.Kind == v1.CheckpointKind_CHECKPOINT_KIND_MANUAL && len(rec.WorkspaceSnapshot) > 0 {
				tree = make(map[string]*v1.FileSnapshot, len(rec.WorkspaceSnapshot))
				for k, v := range rec.WorkspaceSnapshot {
					tree[k] = v
				}
			} else if rec.Kind == v1.CheckpointKind_CHECKPOINT_KIND_TOOL {
				for _, ch := range rec.Changes {
					if store.SnapshotExists(ch.After) {
						tree[ch.RelativePath] = ch.After
					} else {
						delete(tree, ch.RelativePath)
					}
				}
			}
		}
		if title == "" {
			title = fmt.Sprintf("手动检查点（%d 个文件）", len(tree))
		}
		cp = &v1.CheckpointRecord{
			Id:                 makeCheckpointID("cp"),
			SessionId:          sessionID,
			CreatedAtUnixMs:    time.Now().UnixMilli(),
			AnchorMessageCount: &anchor,
			AgentName:          "user",
			ToolName:           "manual",
			Title:              title,
			Kind:               v1.CheckpointKind_CHECKPOINT_KIND_MANUAL,
			WorkspaceSnapshot:  tree,
		}
	}

	identity.Bind(cp)
	if err := s.store.SaveCheckpoint(ctx, sessionID, cp, blobs); err != nil {
		if errors.Is(err, store.ErrSessionBusy) || errors.Is(err, store.ErrWorkspaceChanged) || errors.Is(err, store.ErrIncompleteCheckpointBlobs) {
			return nil, connect.NewError(connect.CodeFailedPrecondition, err)
		}
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.CreateManualCheckpointResponse{Checkpoint: cp}), nil
}

// GetCheckpointDiff computes unified diffs offline from stored content-addressed blobs:
// - checkpoint_id + compare_to_checkpoint_id: compare two checkpoints' snapshots/versions
// - checkpoint_id only: show that checkpoint's before->after diffs
// - relative_path only (checkpoint_id empty): show net session diff for that file
func (s *ExecutionService) GetCheckpointDiff(
	ctx context.Context,
	req *connect.Request[v1.GetCheckpointDiffRequest],
) (*connect.Response[v1.GetCheckpointDiffResponse], error) {
	sessionID := strings.TrimSpace(req.Msg.SessionId)
	if sessionID == "" {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("session_id is required"))
	}
	cpID := strings.TrimSpace(req.Msg.CheckpointId)
	compareID := strings.TrimSpace(req.Msg.CompareToCheckpointId)
	relPath := req.Msg.RelativePath

	if cpID == "" {
		// Net session diff (for one path or all paths).
		changes, err := s.store.ComputeSessionChanges(ctx, sessionID)
		if err != nil {
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		var hashes []string
		for _, c := range changes {
			if relPath != "" && c.RelativePath != relPath {
				continue
			}
			if c.Baseline != nil {
				hashes = append(hashes, c.Baseline.Sha256)
			}
			if c.Current != nil {
				hashes = append(hashes, c.Current.Sha256)
			}
		}
		blobs, err := s.store.GetCheckpointBlobs(ctx, hashes)
		if err != nil {
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		var diffs []*v1.FileUnifiedDiff
		for _, c := range changes {
			if relPath != "" && c.RelativePath != relPath {
				continue
			}
			var oldBytes, newBytes []byte
			if c.Baseline != nil {
				oldBytes = blobs[c.Baseline.Sha256]
			}
			if c.Current != nil {
				newBytes = blobs[c.Current.Sha256]
			}
			diffs = append(diffs, store.ComputeUnifiedDiff(c.RelativePath, "", oldBytes, newBytes, store.SnapshotExists(c.Baseline), store.SnapshotExists(c.Current)))
		}
		return connect.NewResponse(&v1.GetCheckpointDiffResponse{Diffs: diffs}), nil
	}

	cp, err := s.store.GetCheckpoint(ctx, sessionID, cpID)
	if err != nil {
		if errors.Is(err, store.ErrNotFound) {
			return nil, connect.NewError(connect.CodeNotFound, err)
		}
		return nil, connect.NewError(connect.CodeInternal, err)
	}

	if compareID != "" {
		other, err := s.store.GetCheckpoint(ctx, sessionID, compareID)
		if err != nil {
			if errors.Is(err, store.ErrNotFound) {
				return nil, connect.NewError(connect.CodeNotFound, err)
			}
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		leftMap := snapshotMapForCheckpoint(cp)
		rightMap := snapshotMapForCheckpoint(other)
		pathSet := make(map[string]struct{}, len(leftMap)+len(rightMap))
		var hashes []string
		for p, snap := range leftMap {
			pathSet[p] = struct{}{}
			if snap != nil {
				hashes = append(hashes, snap.Sha256)
			}
		}
		for p, snap := range rightMap {
			pathSet[p] = struct{}{}
			if snap != nil {
				hashes = append(hashes, snap.Sha256)
			}
		}
		blobs, err := s.store.GetCheckpointBlobs(ctx, hashes)
		if err != nil {
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		paths := make([]string, 0, len(pathSet))
		for p := range pathSet {
			if relPath != "" && p != relPath {
				continue
			}
			paths = append(paths, p)
		}
		sort.Strings(paths)
		var diffs []*v1.FileUnifiedDiff
		for _, p := range paths {
			l, lok := leftMap[p]
			r, rok := rightMap[p]
			if lok && rok && l.GetSha256() == r.GetSha256() && l.GetState() == r.GetState() && l.GetIsExecutable() == r.GetIsExecutable() {
				continue
			}
			var oldBytes, newBytes []byte
			if lok && l != nil {
				oldBytes = blobs[l.Sha256]
			}
			if rok && r != nil {
				newBytes = blobs[r.Sha256]
			}
			d := store.ComputeUnifiedDiff(p, "", oldBytes, newBytes, store.SnapshotExists(l), store.SnapshotExists(r))
			if lok && rok && l.GetSha256() == r.GetSha256() && l.GetIsExecutable() != r.GetIsExecutable() {
				oldMode, newMode := "100644", "100755"
				if l.GetIsExecutable() {
					oldMode, newMode = "100755", "100644"
				}
				d.UnifiedDiff = fmt.Sprintf("old mode %s\nnew mode %s\n", oldMode, newMode)
				d.AddedLines = 0
				d.RemovedLines = 0
			}
			diffs = append(diffs, d)
		}
		return connect.NewResponse(&v1.GetCheckpointDiffResponse{Diffs: diffs}), nil
	}

	// Single checkpoint before->after diffs.
	var hashes []string
	for _, ch := range cp.Changes {
		if ch.Before != nil {
			hashes = append(hashes, ch.Before.Sha256)
		}
		if ch.After != nil {
			hashes = append(hashes, ch.After.Sha256)
		}
	}
	blobs, err := s.store.GetCheckpointBlobs(ctx, hashes)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	var diffs []*v1.FileUnifiedDiff
	for _, ch := range cp.Changes {
		if relPath != "" && ch.RelativePath != relPath {
			continue
		}
		var oldBytes, newBytes []byte
		if ch.Before != nil {
			oldBytes = blobs[ch.Before.Sha256]
		}
		if ch.After != nil {
			newBytes = blobs[ch.After.Sha256]
		}
		diffs = append(diffs, store.ComputeUnifiedDiff(ch.RelativePath, "", oldBytes, newBytes, store.SnapshotExists(ch.Before), store.SnapshotExists(ch.After)))
	}
	return connect.NewResponse(&v1.GetCheckpointDiffResponse{Diffs: diffs}), nil
}

func snapshotMapForCheckpoint(cp *v1.CheckpointRecord) map[string]*v1.FileSnapshot {
	out := make(map[string]*v1.FileSnapshot)
	if len(cp.WorkspaceSnapshot) > 0 {
		for k, v := range cp.WorkspaceSnapshot {
			out[k] = v
		}
		return out
	}
	for _, ch := range cp.Changes {
		if cp.Kind == v1.CheckpointKind_CHECKPOINT_KIND_AUTO_BACKUP {
			if ch.Before != nil {
				out[ch.RelativePath] = ch.Before
			}
		} else if ch.After != nil {
			out[ch.RelativePath] = ch.After
		}
	}
	return out
}

// RestoreCheckpoint rewinds workspace files to a checkpoint (creating an auto-backup first),
// updates the R03 Git snapshot so subsequent runs on any worker read the restored state,
// and optionally rewinds conversation messages while repairing dangling tool_use/tool_result pairs.
func (s *ExecutionService) RestoreCheckpoint(
	ctx context.Context,
	req *connect.Request[v1.RestoreCheckpointRequest],
) (*connect.Response[v1.RestoreCheckpointResponse], error) {
	sessionID := strings.TrimSpace(req.Msg.SessionId)
	cpID := strings.TrimSpace(req.Msg.CheckpointId)
	if sessionID == "" || cpID == "" {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("session_id and checkpoint_id are required"))
	}
	idle, err := s.store.IsSessionIdle(ctx, sessionID)
	if err != nil {
		if errors.Is(err, store.ErrNotFound) {
			return nil, connect.NewError(connect.CodeNotFound, err)
		}
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	if !idle {
		return nil, connect.NewError(connect.CodeFailedPrecondition, store.ErrSessionBusy)
	}

	identity, err := s.store.WorkspaceIdentity(ctx, sessionID)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	cps, err := s.store.ListCheckpoints(ctx, sessionID)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	idx := -1
	for i, c := range cps {
		if c.Id == cpID {
			idx = i
			break
		}
	}
	if idx < 0 {
		return nil, connect.NewError(connect.CodeNotFound, fmt.Errorf("找不到检查点 %s", cpID))
	}
	target := cps[idx]
	if !identity.Matches(target) {
		return nil, connect.NewError(connect.CodeFailedPrecondition, store.ErrWorkspaceChanged)
	}

	// Build target path states: only an explicit ABSENT snapshot permits deletion.
	targetStates := make(map[string]*v1.FileSnapshot)
	createBackup := target.Kind != v1.CheckpointKind_CHECKPOINT_KIND_AUTO_BACKUP
	backupNote := ""

	switch target.Kind {
	case v1.CheckpointKind_CHECKPOINT_KIND_MANUAL:
		backupNote = fmt.Sprintf("回滚到「%s」前自动备份", target.Title)
		for p, snap := range target.WorkspaceSnapshot {
			if snap.GetSha256() != "" {
				targetStates[p] = snap
			}
		}
		// Any files created by tool checkpoints after this manual snapshot should be deleted.
		for _, later := range cps[idx+1:] {
			if !identity.Matches(later) {
				return nil, connect.NewError(connect.CodeFailedPrecondition, store.ErrWorkspaceChanged)
			}
			if later.Kind != v1.CheckpointKind_CHECKPOINT_KIND_TOOL {
				continue
			}
			for _, ch := range later.Changes {
				if _, seen := targetStates[ch.RelativePath]; seen {
					continue
				}
				if snap, ok := target.WorkspaceSnapshot[ch.RelativePath]; ok {
					targetStates[ch.RelativePath] = snap
				} else if target.UnlistedState == v1.SnapshotState_SNAPSHOT_STATE_SCAN_LIMIT || target.UnlistedState == v1.SnapshotState_SNAPSHOT_STATE_READ_FAILED {
					targetStates[ch.RelativePath] = &v1.FileSnapshot{State: target.UnlistedState}
				} else {
					// Only the first later mutation can prove absence. A manual
					// snapshot may omit files for reasons other than deletion.
					targetStates[ch.RelativePath] = ch.Before
				}
			}
		}
	case v1.CheckpointKind_CHECKPOINT_KIND_AUTO_BACKUP:
		for _, ch := range target.Changes {
			targetStates[ch.RelativePath] = ch.Before
		}
	case v1.CheckpointKind_CHECKPOINT_KIND_TOOL:
		backupNote = fmt.Sprintf("回滚「%s」前自动备份", target.Title)
		for _, rec := range cps[idx:] {
			if !identity.Matches(rec) {
				return nil, connect.NewError(connect.CodeFailedPrecondition, store.ErrWorkspaceChanged)
			}
			if rec.Kind != v1.CheckpointKind_CHECKPOINT_KIND_TOOL {
				continue
			}
			for _, ch := range rec.Changes {
				if _, seen := targetStates[ch.RelativePath]; !seen {
					targetStates[ch.RelativePath] = ch.Before
				}
			}
		}
	default:
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("不支持的检查点类型"))
	}

	restoreTargets, err := s.buildRestoreTargets(ctx, targetStates)
	if err != nil {
		return nil, connect.NewError(connect.CodeFailedPrecondition, err)
	}

	sess, err := s.store.GetSession(ctx, sessionID)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	ws, ghToken, botName, botEmail, isGit, err := s.loadWorkspaceForSessionAction(ctx, sess)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}

	var hasGitUpdate bool
	var newDiffPatch string
	var backupCp *v1.CheckpointRecord
	var backupBlobs []*v1.CheckpointBlob
	var restoredFiles, deletedFiles []string

	if isGit && len(restoreTargets) > 0 {
		warmWorker, _ := s.store.GetSessionWarmWorker(ctx, sessionID, time.Now().UnixMilli())
		actionCtx, cancel := context.WithTimeout(ctx, 60*time.Second)
		defer cancel()
		if err := s.checkDispatchWorkspace(ctx, sessionID, identity, sess, ws); err != nil {
			return nil, err
		}
		resp, err := s.hub.ExecuteWorkspaceAction(actionCtx, &v1.WorkspaceActionRequest{
			ActionId:          uuid.NewString(),
			SessionId:         sessionID,
			Kind:              v1.WorkspaceActionKind_WORKSPACE_ACTION_KIND_RESTORE_FILES,
			Workspace:         ws,
			GithubAccessToken: ghToken,
			GithubBotName:     botName,
			GithubBotEmail:    botEmail,
			RestoreTargets:    restoreTargets,
			CaptureBackup:     createBackup,
			CheckpointTitle:   backupNote,
		}, req.Msg.Target, warmWorker)
		if err != nil {
			if errors.Is(err, scheduler.ErrNoWorkerAvailable) {
				return nil, connect.NewError(connect.CodeUnavailable, errors.New("没有在线的工作节点可用于还原工作区文件"))
			}
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		if !resp.Ok {
			return nil, connect.NewError(connect.CodeInternal, errors.New(nonEmpty(resp.ErrorMessage, "还原检查点失败")))
		}
		hasGitUpdate = resp.HasGitUpdate
		if resp.GitOutcome != nil {
			newDiffPatch = resp.GitOutcome.UncommittedDiffPatch
		}
		backupCp = resp.Checkpoint
		backupBlobs = resp.Blobs
		restoredFiles = resp.RestoredFiles
		deletedFiles = resp.DeletedFiles
	} else {
		// Scratch or no file mutations: synthesize backup from current session changes on control plane.
		if createBackup && len(targetStates) > 0 {
			backupCp = s.synthesizeBackupFromStore(ctx, sessionID, targetStates, backupNote)
		}
		for _, rt := range restoreTargets {
			if rt.DeleteFile {
				deletedFiles = append(deletedFiles, rt.RelativePath)
			} else {
				restoredFiles = append(restoredFiles, rt.RelativePath)
			}
		}
	}

	rewindMsgs := req.Msg.RewindMessages && target.Kind != v1.CheckpointKind_CHECKPOINT_KIND_AUTO_BACKUP
	mutRes, err := s.store.ApplyCheckpointRestore(ctx, store.CheckpointRestoreMutation{
		Expected:           identity,
		SessionID:          sessionID,
		Mode:               store.RestoreModeCheckpoint,
		TargetCheckpointID: cpID,
		RewindMessages:     rewindMsgs,
		AnchorMessageCount: target.AnchorMessageCount,
		HasGitUpdate:       hasGitUpdate,
		NewDiffPatch:       newDiffPatch,
		BackupCheckpoint:   backupCp,
		BackupBlobs:        backupBlobs,
		RestoredFiles:      restoredFiles,
		DeletedFiles:       deletedFiles,
	})
	if err != nil {
		if errors.Is(err, store.ErrSessionBusy) || errors.Is(err, store.ErrWorkspaceChanged) {
			return nil, connect.NewError(connect.CodeFailedPrecondition, err)
		}
		return nil, connect.NewError(connect.CodeInternal, err)
	}

	backupID := ""
	if backupCp != nil {
		backupID = backupCp.Id
	}
	return connect.NewResponse(&v1.RestoreCheckpointResponse{
		RestoredFiles:      restoredFiles,
		DeletedFiles:       deletedFiles,
		BackupCheckpointId: backupID,
		MessagesRewound:    mutRes.MessagesRewound,
		MessageCount:       mutRes.MessageCount,
	}), nil
}

// RevertSessionFiles reverts a single file, selected files, or all modified files in a session
// back to their pre-session baselines (saving an auto-backup first).
func (s *ExecutionService) RevertSessionFiles(
	ctx context.Context,
	req *connect.Request[v1.RevertSessionFilesRequest],
) (*connect.Response[v1.RevertSessionFilesResponse], error) {
	sessionID := strings.TrimSpace(req.Msg.SessionId)
	if sessionID == "" {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("session_id is required"))
	}
	if !req.Msg.RevertAll && len(req.Msg.RelativePaths) == 0 {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("relative_paths or revert_all is required"))
	}
	idle, err := s.store.IsSessionIdle(ctx, sessionID)
	if err != nil {
		if errors.Is(err, store.ErrNotFound) {
			return nil, connect.NewError(connect.CodeNotFound, err)
		}
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	if !idle {
		return nil, connect.NewError(connect.CodeFailedPrecondition, store.ErrSessionBusy)
	}

	identity, err := s.store.WorkspaceIdentity(ctx, sessionID)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	changes, err := s.store.ComputeSessionChanges(ctx, sessionID)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	wanted := make(map[string]bool, len(req.Msg.RelativePaths))
	for _, p := range req.Msg.RelativePaths {
		if err := validateFilePath(p); err != nil {
			return nil, connect.NewError(connect.CodeInvalidArgument, err)
		}
		wanted[p] = true
	}
	targetStates := make(map[string]*v1.FileSnapshot)
	var targetPaths []string
	for _, ch := range changes {
		if req.Msg.RevertAll || wanted[ch.RelativePath] {
			targetStates[ch.RelativePath] = ch.Baseline
			targetPaths = append(targetPaths, ch.RelativePath)
		}
	}
	if len(targetPaths) == 0 || (!req.Msg.RevertAll && len(targetPaths) != len(wanted)) {
		cps, err := s.store.ListCheckpoints(ctx, sessionID)
		if err != nil {
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		for _, cp := range cps {
			if identity.Matches(cp) {
				continue
			}
			if req.Msg.RevertAll {
				return nil, connect.NewError(connect.CodeFailedPrecondition, store.ErrWorkspaceChanged)
			}
			for _, ch := range cp.Changes {
				if wanted[ch.RelativePath] {
					return nil, connect.NewError(connect.CodeFailedPrecondition, store.ErrWorkspaceChanged)
				}
			}
		}
	}
	if len(targetPaths) == 0 {
		return connect.NewResponse(&v1.RevertSessionFilesResponse{}), nil
	}

	restoreTargets, err := s.buildRestoreTargets(ctx, targetStates)
	if err != nil {
		return nil, connect.NewError(connect.CodeFailedPrecondition, err)
	}

	backupNote := fmt.Sprintf("全部还原（%d 个文件）前自动备份", len(targetPaths))
	if !req.Msg.RevertAll && len(targetPaths) == 1 {
		backupNote = fmt.Sprintf("还原 %s 前自动备份", targetPaths[0])
	}

	sess, err := s.store.GetSession(ctx, sessionID)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	ws, ghToken, botName, botEmail, isGit, err := s.loadWorkspaceForSessionAction(ctx, sess)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}

	var hasGitUpdate bool
	var newDiffPatch string
	var backupCp *v1.CheckpointRecord
	var backupBlobs []*v1.CheckpointBlob
	var restoredFiles, deletedFiles []string

	if isGit {
		warmWorker, _ := s.store.GetSessionWarmWorker(ctx, sessionID, time.Now().UnixMilli())
		actionCtx, cancel := context.WithTimeout(ctx, 60*time.Second)
		defer cancel()
		if err := s.checkDispatchWorkspace(ctx, sessionID, identity, sess, ws); err != nil {
			return nil, err
		}
		resp, err := s.hub.ExecuteWorkspaceAction(actionCtx, &v1.WorkspaceActionRequest{
			ActionId:          uuid.NewString(),
			SessionId:         sessionID,
			Kind:              v1.WorkspaceActionKind_WORKSPACE_ACTION_KIND_RESTORE_FILES,
			Workspace:         ws,
			GithubAccessToken: ghToken,
			GithubBotName:     botName,
			GithubBotEmail:    botEmail,
			RestoreTargets:    restoreTargets,
			CaptureBackup:     true,
			CheckpointTitle:   backupNote,
		}, req.Msg.Target, warmWorker)
		if err != nil {
			if errors.Is(err, scheduler.ErrNoWorkerAvailable) {
				return nil, connect.NewError(connect.CodeUnavailable, errors.New("没有在线的工作节点可用于还原工作区文件"))
			}
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		if !resp.Ok {
			return nil, connect.NewError(connect.CodeInternal, errors.New(nonEmpty(resp.ErrorMessage, "还原文件失败")))
		}
		hasGitUpdate = resp.HasGitUpdate
		if resp.GitOutcome != nil {
			newDiffPatch = resp.GitOutcome.UncommittedDiffPatch
		}
		backupCp = resp.Checkpoint
		backupBlobs = resp.Blobs
		restoredFiles = resp.RestoredFiles
		deletedFiles = resp.DeletedFiles
	} else {
		backupCp = s.synthesizeBackupFromStore(ctx, sessionID, targetStates, backupNote)
		for _, rt := range restoreTargets {
			if rt.DeleteFile {
				deletedFiles = append(deletedFiles, rt.RelativePath)
			} else {
				restoredFiles = append(restoredFiles, rt.RelativePath)
			}
		}
	}

	mode := store.RestoreModeSingleFiles
	if req.Msg.RevertAll {
		mode = store.RestoreModeAllSessionFiles
	}
	if _, err := s.store.ApplyCheckpointRestore(ctx, store.CheckpointRestoreMutation{
		Expected:         identity,
		SessionID:        sessionID,
		Mode:             mode,
		TargetPaths:      targetPaths,
		HasGitUpdate:     hasGitUpdate,
		NewDiffPatch:     newDiffPatch,
		BackupCheckpoint: backupCp,
		BackupBlobs:      backupBlobs,
		RestoredFiles:    restoredFiles,
		DeletedFiles:     deletedFiles,
	}); err != nil {
		if errors.Is(err, store.ErrSessionBusy) || errors.Is(err, store.ErrWorkspaceChanged) {
			return nil, connect.NewError(connect.CodeFailedPrecondition, err)
		}
		return nil, connect.NewError(connect.CodeInternal, err)
	}

	backupID := ""
	if backupCp != nil {
		backupID = backupCp.Id
	}
	return connect.NewResponse(&v1.RevertSessionFilesResponse{
		RestoredFiles:      restoredFiles,
		DeletedFiles:       deletedFiles,
		BackupCheckpointId: backupID,
	}), nil
}

// RunGitAction executes user-facing Git operations (init, status, stage, unstage, discard with backup,
// commit, diff, commit_diff, pull, push) on an online worker and persists the updated R03 Git snapshot.
func (s *ExecutionService) RunGitAction(
	ctx context.Context,
	req *connect.Request[v1.RunGitActionRequest],
) (*connect.Response[v1.RunGitActionResponse], error) {
	sessionID := strings.TrimSpace(req.Msg.SessionId)
	if sessionID == "" {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("session_id is required"))
	}
	for _, p := range req.Msg.Paths {
		if err := validateFilePath(p); err != nil {
			return nil, connect.NewError(connect.CodeInvalidArgument, err)
		}
	}
	action := req.Msg.Action
	if action == v1.GitActionKind_GIT_ACTION_KIND_UNSPECIFIED {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("git action is required"))
	}
	isMutating := action != v1.GitActionKind_GIT_ACTION_KIND_STATUS &&
		action != v1.GitActionKind_GIT_ACTION_KIND_DIFF &&
		action != v1.GitActionKind_GIT_ACTION_KIND_COMMIT_DIFF
	if isMutating {
		idle, err := s.store.IsSessionIdle(ctx, sessionID)
		if err != nil {
			if errors.Is(err, store.ErrNotFound) {
				return nil, connect.NewError(connect.CodeNotFound, err)
			}
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		if !idle {
			return nil, connect.NewError(connect.CodeFailedPrecondition, store.ErrSessionBusy)
		}
	}

	identity, err := s.store.WorkspaceIdentity(ctx, sessionID)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	sess, err := s.store.GetSession(ctx, sessionID)
	if err != nil {
		if errors.Is(err, store.ErrNotFound) {
			return nil, connect.NewError(connect.CodeNotFound, err)
		}
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	ws, ghToken, botName, botEmail, _, err := s.loadWorkspaceForSessionAction(ctx, sess)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}

	warmWorker, _ := s.store.GetSessionWarmWorker(ctx, sessionID, time.Now().UnixMilli())
	timeout := 60 * time.Second
	if action == v1.GitActionKind_GIT_ACTION_KIND_PULL || action == v1.GitActionKind_GIT_ACTION_KIND_PUSH {
		timeout = 90 * time.Second
	}
	actionCtx, cancel := context.WithTimeout(ctx, timeout)
	defer cancel()

	if err := s.checkDispatchWorkspace(ctx, sessionID, identity, sess, ws); err != nil {
		return nil, err
	}
	resp, err := s.hub.ExecuteWorkspaceAction(actionCtx, &v1.WorkspaceActionRequest{
		ActionId:          uuid.NewString(),
		SessionId:         sessionID,
		Kind:              v1.WorkspaceActionKind_WORKSPACE_ACTION_KIND_GIT,
		Workspace:         ws,
		GithubAccessToken: ghToken,
		GithubBotName:     botName,
		GithubBotEmail:    botEmail,
		GitAction:         req.Msg,
		CaptureBackup:     action == v1.GitActionKind_GIT_ACTION_KIND_DISCARD,
	}, req.Msg.Target, warmWorker)
	if err != nil {
		if errors.Is(err, scheduler.ErrNoWorkerAvailable) {
			return nil, connect.NewError(connect.CodeUnavailable, errors.New("没有在线的工作节点可执行 Git 操作"))
		}
		return nil, connect.NewError(connect.CodeInternal, err)
	}

	// Persist last push error even when push fails!
	if !resp.Ok {
		if action == v1.GitActionKind_GIT_ACTION_KIND_PUSH {
			pushErr := nonEmpty(resp.ErrorMessage, "推送失败")
			_ = s.store.ApplyGitMutation(ctx, sessionID, identity, false, "", &pushErr, nil, nil)
		}
		return nil, connect.NewError(connect.CodeFailedPrecondition, errors.New(nonEmpty(resp.ErrorMessage, "Git 操作失败")))
	}

	if resp.HasGitUpdate || resp.Checkpoint != nil || action == v1.GitActionKind_GIT_ACTION_KIND_PUSH {
		newPatch := ""
		if resp.GitOutcome != nil {
			newPatch = resp.GitOutcome.UncommittedDiffPatch
		}
		var pushErrPtr *string
		if action == v1.GitActionKind_GIT_ACTION_KIND_PUSH {
			empty := ""
			pushErrPtr = &empty
		}
		if err := s.store.ApplyGitMutation(ctx, sessionID, identity, resp.HasGitUpdate, newPatch, pushErrPtr, resp.Checkpoint, resp.Blobs); err != nil {
			if errors.Is(err, store.ErrSessionBusy) || errors.Is(err, store.ErrWorkspaceChanged) {
				return nil, connect.NewError(connect.CodeFailedPrecondition, err)
			}
			return nil, connect.NewError(connect.CodeInternal, err)
		}
	}

	if resp.GitStatus != nil && resp.GitStatus.LastPushError == "" && action != v1.GitActionKind_GIT_ACTION_KIND_PUSH {
		resp.GitStatus.LastPushError = sess.LastPushError
	}
	backupID := ""
	if resp.Checkpoint != nil {
		backupID = resp.Checkpoint.Id
	}
	return connect.NewResponse(&v1.RunGitActionResponse{
		Status:             resp.GitStatus,
		Message:            resp.GitMessage,
		BackupCheckpointId: backupID,
		Diffs:              resp.Diffs,
		CommitHash:         resp.CommitHash,
	}), nil
}

func (s *ExecutionService) buildRestoreTargets(ctx context.Context, targetStates map[string]*v1.FileSnapshot) ([]*v1.RestoreFileTarget, error) {
	paths := make([]string, 0, len(targetStates))
	var hashes []string
	for p, snap := range targetStates {
		if err := validateFilePath(p); err != nil {
			return nil, err
		}
		paths = append(paths, p)
		if snap != nil && snap.Sha256 != "" {
			hashes = append(hashes, snap.Sha256)
		}
	}
	sort.Strings(paths)
	blobs, err := s.store.GetCheckpointBlobs(ctx, hashes)
	if err != nil {
		return nil, err
	}
	targets := make([]*v1.RestoreFileTarget, 0, len(paths))
	for _, p := range paths {
		snap := targetStates[p]
		switch snap.GetState() {
		case v1.SnapshotState_SNAPSHOT_STATE_TOO_LARGE:
			return nil, fmt.Errorf("%q 超过 2 MiB，未保存旧内容，无法还原", p)
		case v1.SnapshotState_SNAPSHOT_STATE_READ_FAILED:
			return nil, fmt.Errorf("%q 旧内容读取失败，无法还原", p)
		case v1.SnapshotState_SNAPSHOT_STATE_SCAN_LIMIT:
			return nil, fmt.Errorf("%q 超出扫描文件数上限，无法还原", p)
		case v1.SnapshotState_SNAPSHOT_STATE_CAPTURED, v1.SnapshotState_SNAPSHOT_STATE_UNSPECIFIED:
			if snap.GetSha256() == "" {
				return nil, fmt.Errorf("%q 缺少旧内容，无法确认文件原先不存在", p)
			}
		case v1.SnapshotState_SNAPSHOT_STATE_ABSENT:
			if snap.Sha256 != "" {
				return nil, fmt.Errorf("%q 快照状态冲突", p)
			}
			targets = append(targets, &v1.RestoreFileTarget{
				RelativePath: p,
				DeleteFile:   true,
			})
			continue
		default:
			return nil, fmt.Errorf("%q 快照状态未知", p)
		}
		content, ok := blobs[snap.Sha256]
		if !ok {
			return nil, fmt.Errorf("检查点快照数据缺失（%s）", p)
		}
		targets = append(targets, &v1.RestoreFileTarget{
			RelativePath: p,
			DeleteFile:   false,
			Content:      content,
			IsExecutable: snap.IsExecutable,
		})
	}
	return targets, nil
}

func (s *ExecutionService) synthesizeBackupFromStore(
	ctx context.Context,
	sessionID string,
	targetStates map[string]*v1.FileSnapshot,
	note string,
) *v1.CheckpointRecord {
	changes, err := s.store.ComputeSessionChanges(ctx, sessionID)
	if err != nil {
		return nil
	}
	byPath := make(map[string]*v1.FileSnapshot, len(changes))
	for _, ch := range changes {
		byPath[ch.RelativePath] = ch.Current
	}
	var backupChanges []*v1.CheckpointFileChange
	paths := make([]string, 0, len(targetStates))
	for p := range targetStates {
		paths = append(paths, p)
	}
	sort.Strings(paths)
	for _, p := range paths {
		if byPath[p] == nil {
			byPath[p] = &v1.FileSnapshot{State: v1.SnapshotState_SNAPSHOT_STATE_READ_FAILED}
		}
		backupChanges = append(backupChanges, &v1.CheckpointFileChange{
			RelativePath: p,
			Before:       byPath[p],
		})
	}
	if len(backupChanges) == 0 {
		return nil
	}
	return &v1.CheckpointRecord{
		Id:              makeCheckpointID("bak"),
		SessionId:       sessionID,
		CreatedAtUnixMs: time.Now().UnixMilli(),
		AgentName:       "system",
		ToolName:        "backup",
		Title:           note,
		Kind:            v1.CheckpointKind_CHECKPOINT_KIND_AUTO_BACKUP,
		Changes:         backupChanges,
	}
}

func nonEmpty(v, fallback string) string {
	if strings.TrimSpace(v) != "" {
		return v
	}
	return fallback
}

func validateFilePath(p string) error {
	invalid := func() error { return fmt.Errorf("无效工作区路径 %q", p) }
	if !utf8.ValidString(p) || strings.Contains(p, "\\") || strings.IndexFunc(p, unicode.IsControl) >= 0 || len(p) > 1 && p[1] == ':' {
		return invalid()
	}
	for _, part := range strings.Split(p, "/") {
		if part == "" || part == "." || part == ".." || strings.EqualFold(part, ".git") {
			return invalid()
		}
	}
	return nil
}

func (s *ExecutionService) checkDispatchWorkspace(ctx context.Context, sid string, expected store.WorkspaceIdentity, sess *v1.SessionDetail, ws *v1.WorkspaceSource) error {
	current, err := s.store.WorkspaceIdentity(ctx, sid)
	if err != nil {
		return connect.NewError(connect.CodeInternal, err)
	}
	if current != expected || sess.GetSummary().GetChatOnly() || sess.GetSummary().GetProjectId() != expected.ProjectID || store.RepositoryID(ws.GetGit().GetRepoUrl()) != expected.RepositoryID {
		return connect.NewError(connect.CodeFailedPrecondition, store.ErrWorkspaceChanged)
	}
	return nil
}
