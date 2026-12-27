package store

import (
	"context"
	"database/sql"
	"errors"
	"fmt"
	"strings"
	"time"

	"github.com/google/uuid"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"google.golang.org/protobuf/proto"
)

var (
	ErrChatOnlyUnsupported = errors.New("纯聊天模式不支持计划模式或目标评估，请先绑定项目")
)

const maxActivityLogsPerSession = 500

func appendUniqueUsageRecords(dst []*v1.UsageRecord, incoming []*v1.UsageRecord, runID, sessionID string) []*v1.UsageRecord {
	if len(incoming) == 0 {
		return dst
	}
	seen := make(map[string]struct{}, len(dst))
	for _, r := range dst {
		if r != nil && r.Id != "" {
			seen[r.Id] = struct{}{}
		}
	}
	for _, raw := range incoming {
		if raw == nil {
			continue
		}
		rec := proto.Clone(raw).(*v1.UsageRecord)
		if rec.Id == "" {
			rec.Id = uuid.NewString()
		}
		if _, dup := seen[rec.Id]; dup {
			continue
		}
		seen[rec.Id] = struct{}{}
		if rec.RunId == "" && runID != "" {
			rec.RunId = runID
		}
		if rec.SessionId == "" && sessionID != "" {
			rec.SessionId = sessionID
		}
		if rec.RecordedAtUnixMs == 0 {
			rec.RecordedAtUnixMs = time.Now().UnixMilli()
		}
		dst = append(dst, rec)
	}
	return dst
}

func appendUniqueActivityLogs(dst []*v1.ActivityEntry, incoming []*v1.ActivityEntry, runID, sessionID string) []*v1.ActivityEntry {
	if len(incoming) == 0 {
		return dst
	}
	seen := make(map[string]struct{}, len(dst))
	for _, e := range dst {
		if e != nil && e.Id != "" {
			seen[e.Id] = struct{}{}
		}
	}
	for _, raw := range incoming {
		if raw == nil || strings.TrimSpace(raw.Summary) == "" {
			continue
		}
		entry := proto.Clone(raw).(*v1.ActivityEntry)
		if entry.Id == "" {
			entry.Id = uuid.NewString()
		}
		if _, dup := seen[entry.Id]; dup {
			continue
		}
		seen[entry.Id] = struct{}{}
		if entry.RunId == "" && runID != "" {
			entry.RunId = runID
		}
		if entry.SessionId == "" && sessionID != "" {
			entry.SessionId = sessionID
		}
		if entry.CreatedAtUnixMs == 0 {
			entry.CreatedAtUnixMs = time.Now().UnixMilli()
		}
		dst = append(dst, entry)
	}
	if len(dst) > maxActivityLogsPerSession {
		dst = dst[len(dst)-maxActivityLogsPerSession:]
	}
	return dst
}

func newSessionActivity(sessionID, runID string, cat v1.ActivityCategory, source, summary, detail string) *v1.ActivityEntry {
	return &v1.ActivityEntry{
		Id:              uuid.NewString(),
		SessionId:       sessionID,
		RunId:           runID,
		Category:        cat,
		Source:          source,
		Summary:         summary,
		Detail:          detail,
		CreatedAtUnixMs: time.Now().UnixMilli(),
	}
}

func computePlanPendingApproval(detail *v1.SessionDetail) bool {
	if detail == nil || detail.Summary == nil {
		return false
	}
	s := detail.Summary
	if s.ChatOnly || !s.PlanMode || s.ActiveRunId != "" || len(detail.Messages) == 0 {
		return false
	}
	last := detail.Messages[len(detail.Messages)-1]
	if last == nil || last.Role != "assistant" {
		return false
	}
	hasText := false
	for _, b := range last.Blocks {
		if b.GetToolUse() != nil {
			return false
		}
		if strings.TrimSpace(b.GetText()) != "" {
			hasText = true
		}
	}
	return hasText
}

func sessionHasWaitingTurnsTx(ctx context.Context, tx *sql.Tx, sessionID string) (bool, error) {
	var waiting bool
	err := tx.QueryRowContext(ctx, `SELECT EXISTS(SELECT 1 FROM waiting_turns WHERE session_id = ?)`, sessionID).Scan(&waiting)
	return waiting, err
}

func (s *SQLiteStore) UpdateSession(ctx context.Context, req *v1.UpdateSessionRequest) (*v1.SessionSummary, error) {
	if req == nil || strings.TrimSpace(req.SessionId) == "" {
		return nil, ErrNotFound
	}
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return nil, err
	}
	defer tx.Rollback()

	detail, err := readSession(ctx, tx, req.SessionId)
	if err != nil {
		return nil, err
	}
	now := time.Now().UnixMilli()
	sum := detail.Summary
	prevGoalCondition := sum.GoalCondition
	prevGoalStatus := sum.GoalStatus

	// 1. Title & manual_title flag (S12)
	if trimmedTitle := strings.TrimSpace(req.Title); trimmedTitle != "" {
		sum.Title = trimmedTitle
		if req.ManualTitle != nil {
			sum.ManualTitle = *req.ManualTitle
		} else {
			sum.ManualTitle = true
		}
	} else if req.ManualTitle != nil {
		sum.ManualTitle = *req.ManualTitle
	}

	// 2. Project binding / switching & chat_only mode (S10)
	if req.ProjectId != nil || req.ChatOnly != nil {
		waiting, err := sessionHasWaitingTurnsTx(ctx, tx, sum.Id)
		if err != nil {
			return nil, err
		}
		if sum.ActiveRunId != "" || waiting {
			return nil, ErrSessionBusy
		}
		targetProjectID := sum.ProjectId
		if req.ProjectId != nil {
			targetProjectID = strings.TrimSpace(*req.ProjectId)
			if targetProjectID == "" {
				targetProjectID = "default"
			}
		}
		targetProjectName := targetProjectID
		if targetProjectID != "default" {
			var projJSON string
			err := tx.QueryRowContext(ctx, `SELECT proto_json FROM projects WHERE id = ?`, targetProjectID).Scan(&projJSON)
			if errors.Is(err, sql.ErrNoRows) {
				return nil, ErrNotFound
			}
			if err != nil {
				return nil, err
			}
			var proj v1.Project
			if pjsonUnmarshal.Unmarshal([]byte(projJSON), &proj) == nil && strings.TrimSpace(proj.Name) != "" {
				targetProjectName = proj.Name
			}
		} else {
			targetProjectName = "默认工作区"
		}

		targetChatOnly := sum.ChatOnly
		if req.ChatOnly != nil {
			targetChatOnly = *req.ChatOnly
		} else if req.ProjectId != nil && targetProjectID != "default" {
			targetChatOnly = false
		}

		projectChanged := targetProjectID != sum.ProjectId
		chatOnlyChanged := targetChatOnly != sum.ChatOnly
		if projectChanged || chatOnlyChanged {
			if err := bumpWorkspace(ctx, tx, sum.Id); err != nil {
				return nil, err
			}
			detail.FileChanges = nil
			wasChatOnly := sum.ChatOnly
			sum.ProjectId = targetProjectID
			sum.ChatOnly = targetChatOnly
			sum.WarmWorkerId = ""

			if targetChatOnly {
				sum.PlanMode = false
				sum.PlanPendingApproval = false
				sum.GoalCondition = ""
				sum.GoalStatus = v1.GoalStatus_GOAL_STATUS_UNSPECIFIED
				sum.GoalPaused = false
				sum.LastGoalUnverifiedReason = ""
			}

			// Clear project-scoped ephemeral workspace state when leaving a project or entering chat-only.
			if (!wasChatOnly && projectChanged) || targetChatOnly {
				detail.LatestDiffPatch = ""
				detail.LastPushError = ""
				detail.McpDiscovery = nil
				detail.SandboxStatus = nil
				if _, err := tx.ExecContext(ctx, `DELETE FROM session_git_captures WHERE session_id = ?`, sum.Id); err != nil {
					return nil, err
				}
				if _, err := tx.ExecContext(ctx, `DELETE FROM session_grants WHERE session_id = ?`, sum.Id); err != nil {
					return nil, err
				}
			}

			var summaryText string
			switch {
			case targetChatOnly:
				summaryText = "会话已切换为纯聊天模式（不载入工具、仓库、记忆、技能与 MCP）"
			case wasChatOnly:
				summaryText = fmt.Sprintf("纯聊天会话已绑定项目「%s」（保留历史对话）", targetProjectName)
			default:
				summaryText = fmt.Sprintf("会话已切换至项目「%s」（已清除原项目工作区快照与会话授权）", targetProjectName)
			}
			detail.ActivityLogs = appendUniqueActivityLogs(detail.ActivityLogs, []*v1.ActivityEntry{
				newSessionActivity(sum.Id, "", v1.ActivityCategory_ACTIVITY_CATEGORY_SESSION, "会话", summaryText, ""),
			}, "", sum.Id)

			if _, err := tx.ExecContext(ctx,
				`UPDATE sessions SET project_id = ?, warm_worker_id = '', warm_expires_at_ms = 0 WHERE id = ?`,
				targetProjectID, sum.Id,
			); err != nil {
				return nil, err
			}
		}
	}

	// 3. Cross-client Plan Mode state (S11)
	if req.PlanMode != nil {
		if sum.ChatOnly && *req.PlanMode {
			return nil, ErrChatOnlyUnsupported
		}
		if sum.PlanMode != *req.PlanMode {
			sum.PlanMode = *req.PlanMode
			if !sum.PlanMode {
				sum.PlanPendingApproval = false
			} else {
				sum.PlanPendingApproval = computePlanPendingApproval(detail)
			}
			msg := "已退出计划模式"
			if sum.PlanMode {
				msg = "已进入计划模式（只读）"
			}
			detail.ActivityLogs = appendUniqueActivityLogs(detail.ActivityLogs, []*v1.ActivityEntry{
				newSessionActivity(sum.Id, "", v1.ActivityCategory_ACTIVITY_CATEGORY_SESSION, "计划", msg, ""),
			}, "", sum.Id)
		}
	}

	// 4. Cross-client Goal state (S11)
	if req.GoalCondition != nil {
		trimmedGoal := strings.TrimSpace(*req.GoalCondition)
		if sum.ChatOnly && trimmedGoal != "" {
			return nil, ErrChatOnlyUnsupported
		}
		if trimmedGoal == "" {
			sum.GoalCondition = ""
			sum.GoalStatus = v1.GoalStatus_GOAL_STATUS_UNSPECIFIED
			sum.GoalPaused = false
			sum.LastGoalUnverifiedReason = ""
			detail.ActivityLogs = appendUniqueActivityLogs(detail.ActivityLogs, []*v1.ActivityEntry{
				newSessionActivity(sum.Id, "", v1.ActivityCategory_ACTIVITY_CATEGORY_GOAL, "目标", "已清除目标（保留历史评估记录）", ""),
			}, "", sum.Id)
		} else {
			sum.GoalCondition = trimmedGoal
			sum.LastGoalUnverifiedReason = ""
			if req.GoalPaused != nil {
				sum.GoalPaused = *req.GoalPaused
			} else {
				sum.GoalPaused = false
			}
			if req.GoalStatus != nil {
				sum.GoalStatus = *req.GoalStatus
			} else if sum.GoalPaused {
				sum.GoalStatus = v1.GoalStatus_GOAL_STATUS_PAUSED
			} else {
				sum.GoalStatus = v1.GoalStatus_GOAL_STATUS_ACTIVE
			}
			detail.ActivityLogs = appendUniqueActivityLogs(detail.ActivityLogs, []*v1.ActivityEntry{
				newSessionActivity(sum.Id, "", v1.ActivityCategory_ACTIVITY_CATEGORY_GOAL, "目标", "已设定目标："+trimmedGoal, ""),
			}, "", sum.Id)
		}
	} else {
		if req.GoalPaused != nil && sum.GoalCondition != "" {
			sum.GoalPaused = *req.GoalPaused
			if *req.GoalPaused {
				if sum.GoalStatus != v1.GoalStatus_GOAL_STATUS_MET {
					sum.GoalStatus = v1.GoalStatus_GOAL_STATUS_PAUSED
				}
				detail.ActivityLogs = appendUniqueActivityLogs(detail.ActivityLogs, []*v1.ActivityEntry{
					newSessionActivity(sum.Id, "", v1.ActivityCategory_ACTIVITY_CATEGORY_GOAL, "目标", "已暂停目标评估", ""),
				}, "", sum.Id)
			} else {
				if sum.GoalStatus == v1.GoalStatus_GOAL_STATUS_PAUSED || sum.GoalStatus == v1.GoalStatus_GOAL_STATUS_UNVERIFIED || sum.GoalStatus == v1.GoalStatus_GOAL_STATUS_UNSPECIFIED {
					sum.GoalStatus = v1.GoalStatus_GOAL_STATUS_ACTIVE
				}
				detail.ActivityLogs = appendUniqueActivityLogs(detail.ActivityLogs, []*v1.ActivityEntry{
					newSessionActivity(sum.Id, "", v1.ActivityCategory_ACTIVITY_CATEGORY_GOAL, "目标", "已恢复目标评估", ""),
				}, "", sum.Id)
			}
		}
		if req.GoalStatus != nil {
			if sum.ChatOnly && *req.GoalStatus != v1.GoalStatus_GOAL_STATUS_UNSPECIFIED {
				return nil, ErrChatOnlyUnsupported
			}
			sum.GoalStatus = *req.GoalStatus
			switch *req.GoalStatus {
			case v1.GoalStatus_GOAL_STATUS_ACTIVE:
				sum.GoalPaused = false
			case v1.GoalStatus_GOAL_STATUS_PAUSED:
				sum.GoalPaused = true
			case v1.GoalStatus_GOAL_STATUS_UNSPECIFIED:
				sum.GoalCondition = ""
				sum.GoalPaused = false
			}
		}
	}

	if sum.GoalCondition != prevGoalCondition ||
		(prevGoalStatus == v1.GoalStatus_GOAL_STATUS_MET && sum.GoalStatus != v1.GoalStatus_GOAL_STATUS_MET) {
		if _, err := bumpSessionGoalVersionTx(ctx, tx, sum.Id); err != nil {
			return nil, err
		}
	}

	sum.UpdatedAtUnixMs = now
	if err := saveSession(ctx, tx, detail); err != nil {
		return nil, err
	}
	if err := tx.Commit(); err != nil {
		return nil, err
	}
	return sum, nil
}

func (s *SQLiteStore) DuplicateSession(ctx context.Context, sessionID, customTitle string) (*v1.SessionDetail, error) {
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return nil, err
	}
	defer tx.Rollback()

	src, err := readSession(ctx, tx, sessionID)
	if err != nil {
		return nil, err
	}
	now := time.Now().UnixMilli()
	newID := uuid.NewString()

	dup := proto.Clone(src).(*v1.SessionDetail)
	title := strings.TrimSpace(customTitle)
	if title == "" {
		base := strings.TrimSpace(src.Summary.Title)
		if base == "" {
			base = "新会话"
		}
		title = base + " 副本"
	}

	dup.Summary.Id = newID
	dup.Summary.Title = title
	dup.Summary.ActiveRunId = ""
	dup.Summary.WarmWorkerId = ""
	dup.Summary.PendingInterruptCount = 0
	dup.Summary.CreatedAtUnixMs = now
	dup.Summary.UpdatedAtUnixMs = now
	dup.Summary.MessageCount = int32(len(dup.Messages))
	switch dup.Summary.LastRunStatus {
	case v1.RunStatus_RUN_STATUS_QUEUED,
		v1.RunStatus_RUN_STATUS_BUILDING_IMAGE,
		v1.RunStatus_RUN_STATUS_STARTING_POD,
		v1.RunStatus_RUN_STATUS_MATERIALIZING,
		v1.RunStatus_RUN_STATUS_RUNNING,
		v1.RunStatus_RUN_STATUS_WAITING_APPROVAL,
		v1.RunStatus_RUN_STATUS_FINALIZING:
		dup.Summary.LastRunStatus = v1.RunStatus_RUN_STATUS_UNSPECIFIED
	}
	dup.Summary.PlanPendingApproval = computePlanPendingApproval(dup)

	// Explicitly exclude active runs, pending interrupts, and session-scoped grants.
	dup.PendingInterrupts = nil
	dup.SessionGrants = nil

	// Re-scope copied usage and activity entries to the new session while preserving history.
	for _, u := range dup.UsageRecords {
		if u != nil {
			u.SessionId = newID
		}
	}
	for _, a := range dup.ActivityLogs {
		if a != nil {
			a.SessionId = newID
		}
	}
	dup.ActivityLogs = appendUniqueActivityLogs(dup.ActivityLogs, []*v1.ActivityEntry{
		newSessionActivity(newID, "", v1.ActivityCategory_ACTIVITY_CATEGORY_SESSION, "会话",
			fmt.Sprintf("由会话「%s」复制创建（已排除活跃任务与临时授权）", src.Summary.Title), ""),
	}, "", newID)

	raw, err := marshalJSON(dup)
	if err != nil {
		return nil, err
	}
	sumRaw, err := marshalSessionSummaryJSON(dup)
	if err != nil {
		return nil, err
	}
	if _, err := tx.ExecContext(ctx,
		`INSERT INTO sessions(id, project_id, detail_json, summary_json, warm_worker_id, warm_expires_at_ms, updated_at_ms) VALUES(?, ?, ?, ?, '', 0, ?)`,
		newID, dup.Summary.ProjectId, raw, sumRaw, now,
	); err != nil {
		return nil, err
	}

	if _, err := tx.ExecContext(ctx, "INSERT INTO workspace_generations(session_id,generation) SELECT ?,generation FROM workspace_generations WHERE session_id=?", newID, sessionID); err != nil {
		return nil, err
	}
	// Preserve git capture marker so clean-state restoration works identically.
	var hasGit bool
	if err := tx.QueryRowContext(ctx, `SELECT EXISTS(SELECT 1 FROM session_git_captures WHERE session_id = ?)`, sessionID).Scan(&hasGit); err != nil {
		return nil, err
	}
	if hasGit {
		if _, err := tx.ExecContext(ctx, `INSERT INTO session_git_captures(session_id, run_id) VALUES(?, '')`, newID); err != nil {
			return nil, err
		}
	}

	// Preserve access to unexpired committed artifacts from the source session.
	if _, err := tx.ExecContext(ctx, `
		INSERT OR IGNORE INTO session_artifact_refs(session_id, artifact_id, copied_at_ms)
		SELECT ?, a.id, ?
		FROM artifacts a
		WHERE a.expires_at_ms > ?
		  AND (
			a.id IN (
				SELECT c.artifact_id FROM committed_artifacts c
				JOIN runs r ON r.id = c.run_id
				WHERE r.session_id = ?
			)
			OR a.id IN (
				SELECT sar.artifact_id FROM session_artifact_refs sar
				WHERE sar.session_id = ?
			)
		  )`,
		newID, now, now, sessionID, sessionID,
	); err != nil {
		return nil, err
	}

	// Copy checkpoint metadata (content-addressed blobs are deduplicated by sha256).
	cpRows, err := tx.QueryContext(ctx,
		`SELECT seq, kind, created_at_ms, proto_json FROM session_checkpoints WHERE session_id = ? ORDER BY seq ASC`,
		sessionID,
	)
	if err != nil {
		return nil, err
	}
	type copiedCP struct {
		seq       int64
		kind      int32
		createdAt int64
		raw       string
	}
	var cps []copiedCP
	for cpRows.Next() {
		var item copiedCP
		if err := cpRows.Scan(&item.seq, &item.kind, &item.createdAt, &item.raw); err != nil {
			cpRows.Close()
			return nil, err
		}
		cps = append(cps, item)
	}
	cpRows.Close()
	for _, item := range cps {
		var cp v1.CheckpointRecord
		if err := pjsonUnmarshal.Unmarshal([]byte(item.raw), &cp); err != nil {
			continue
		}
		cp.Id = uuid.NewString()
		cp.SessionId = newID
		cp.RunId = ""
		cpJSON, err := marshalJSON(&cp)
		if err != nil {
			return nil, err
		}
		if _, err := tx.ExecContext(ctx,
			`INSERT INTO session_checkpoints(id, session_id, run_id, seq, kind, created_at_ms, proto_json) VALUES(?, ?, '', ?, ?, ?, ?)`,
			cp.Id, newID, item.seq, item.kind, item.createdAt, cpJSON,
		); err != nil {
			return nil, err
		}
		if err := syncCheckpointBlobRefsTx(ctx, tx, &cp); err != nil {
			return nil, err
		}
	}

	if err := tx.Commit(); err != nil {
		return nil, err
	}
	return s.GetSession(ctx, newID)
}

func (s *SQLiteStore) ApplyGeneratedTitle(
	ctx context.Context,
	sessionID, expectedLastMsgID, title string,
	force bool,
	usage *v1.UsageRecord,
	activity *v1.ActivityEntry,
) (*v1.SessionSummary, bool, error) {
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return nil, false, err
	}
	defer tx.Rollback()

	detail, err := readSession(ctx, tx, sessionID)
	if err != nil {
		return nil, false, err
	}
	if usage != nil {
		detail.UsageRecords = appendUniqueUsageRecords(detail.UsageRecords, []*v1.UsageRecord{usage}, usage.RunId, sessionID)
	}
	if activity != nil {
		detail.ActivityLogs = appendUniqueActivityLogs(detail.ActivityLogs, []*v1.ActivityEntry{activity}, activity.RunId, sessionID)
	}

	updated := false
	lastID := ""
	if len(detail.Messages) > 0 {
		lastID = detail.Messages[len(detail.Messages)-1].GetId()
	}
	trimmed := strings.TrimSpace(title)
	// Manual title always wins. Non-forced auto-titling must also skip if the session
	// was already auto-titled or if a newer message arrived since the request started.
	canApply := trimmed != "" && !detail.Summary.ManualTitle && (force || !detail.Summary.AutoTitled)
	if canApply && (expectedLastMsgID == "" || expectedLastMsgID == lastID) {
		detail.Summary.Title = trimmed
		detail.Summary.AutoTitled = true
		detail.Summary.UpdatedAtUnixMs = time.Now().UnixMilli()
		updated = true
	}

	if err := saveSession(ctx, tx, detail); err != nil {
		return nil, false, err
	}
	if err := tx.Commit(); err != nil {
		return nil, false, err
	}
	return detail.Summary, updated, nil
}

func (s *SQLiteStore) RecordSessionActivityAndUsage(
	ctx context.Context,
	sessionID string,
	usage []*v1.UsageRecord,
	activities []*v1.ActivityEntry,
) error {
	if len(usage) == 0 && len(activities) == 0 {
		return nil
	}
	tx, err := s.db.BeginTx(ctx, nil)
	if err != nil {
		return err
	}
	defer tx.Rollback()
	detail, err := readSession(ctx, tx, sessionID)
	if err != nil {
		return err
	}
	detail.UsageRecords = appendUniqueUsageRecords(detail.UsageRecords, usage, "", sessionID)
	detail.ActivityLogs = appendUniqueActivityLogs(detail.ActivityLogs, activities, "", sessionID)
	if err := saveSession(ctx, tx, detail); err != nil {
		return err
	}
	return tx.Commit()
}
