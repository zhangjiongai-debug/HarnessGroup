package scheduler

import (
	"errors"
	"fmt"
	"sort"
	"strings"
	"time"

	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/updater"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"google.golang.org/protobuf/proto"
)

type workerUpdateRecord struct {
	WorkerID        string
	Hostname        string
	OS              string
	Arch            string
	Platform        string
	PreviousVersion string
	ExpectedTarget  string
	Status          *v1.UpdateStatus
}

func (h *Hub) onWorkerRegisteredLocked(conn *WorkerConn) {
	if h.workerUpdates == nil {
		h.workerUpdates = make(map[string]*workerUpdateRecord)
	}
	platform := updater.NormalizePlatform(conn.OS, conn.Arch)
	rec, exists := h.workerUpdates[conn.WorkerID]
	if !exists {
		return
	}
	rec.Hostname = conn.Hostname
	rec.OS = conn.OS
	rec.Arch = conn.Arch
	rec.Platform = platform

	if rec.Status != nil && (rec.Status.Phase == v1.UpdatePhase_UPDATE_PHASE_DOWNLOADING || rec.Status.Phase == v1.UpdatePhase_UPDATE_PHASE_UPDATING) {
		targetMatched := rec.ExpectedTarget != "" && updater.NormalizeVersion(conn.BuildVersion) == updater.NormalizeVersion(rec.ExpectedTarget)
		versionAdvanced := rec.PreviousVersion != "" && updater.IsNewerVersion(conn.BuildVersion, rec.PreviousVersion)
		if targetMatched || versionAdvanced {
			rec.Status = &v1.UpdateStatus{
				Phase:           v1.UpdatePhase_UPDATE_PHASE_COMPLETED,
				CurrentVersion:  conn.BuildVersion,
				TargetVersion:   rec.ExpectedTarget,
				LatestVersion:   rec.ExpectedTarget,
				Platform:        platform,
				ProgressPercent: 100,
				Message:         fmt.Sprintf("更新完成，当前版本 v%s", updater.NormalizeVersion(conn.BuildVersion)),
				UpdatedAtUnixMs: time.Now().UnixMilli(),
				Commit:          conn.BuildCommit,
			}
			conn.mu.Lock()
			conn.draining = false
			conn.updateStatus = proto.Clone(rec.Status).(*v1.UpdateStatus)
			conn.mu.Unlock()
			return
		}
	}
	if rec.Status != nil {
		conn.mu.Lock()
		conn.updateStatus = proto.Clone(rec.Status).(*v1.UpdateStatus)
		conn.mu.Unlock()
	}
}

func (h *Hub) UpdateWorkerUpdateStatus(workerID string, status *v1.UpdateStatus) {
	if status == nil || workerID == "" {
		return
	}
	cloned := proto.Clone(status).(*v1.UpdateStatus)
	if cloned.UpdatedAtUnixMs == 0 {
		cloned.UpdatedAtUnixMs = time.Now().UnixMilli()
	}

	h.mu.Lock()
	defer h.mu.Unlock()
	if h.workerUpdates == nil {
		h.workerUpdates = make(map[string]*workerUpdateRecord)
	}
	rec, ok := h.workerUpdates[workerID]
	if !ok {
		rec = &workerUpdateRecord{WorkerID: workerID}
		h.workerUpdates[workerID] = rec
	}
	if w, online := h.workers[workerID]; online {
		rec.Hostname = w.Hostname
		rec.OS = w.OS
		rec.Arch = w.Arch
		rec.Platform = updater.NormalizePlatform(w.OS, w.Arch)
		if cloned.CurrentVersion == "" {
			cloned.CurrentVersion = w.BuildVersion
		}
		if cloned.Platform == "" {
			cloned.Platform = rec.Platform
		}
		w.mu.Lock()
		wasDraining := w.draining
		w.updateStatus = proto.Clone(cloned).(*v1.UpdateStatus)
		w.draining = cloned.Phase == v1.UpdatePhase_UPDATE_PHASE_UPDATING
		exitedDraining := wasDraining && !w.draining
		w.mu.Unlock()
		if exitedDraining {
			h.drainPendingLocked()
		}
	}
	if cloned.TargetVersion != "" && rec.ExpectedTarget == "" {
		rec.ExpectedTarget = cloned.TargetVersion
	}
	rec.Status = cloned
}

func (h *Hub) SendWorkerUpdate(workerID, targetVersion string) (*v1.WorkerUpdateEntry, error) {
	if err := updater.ValidateTargetVersion(targetVersion); err != nil {
		return nil, err
	}
	h.mu.Lock()
	w, ok := h.workers[workerID]
	if !ok {
		h.mu.Unlock()
		return nil, ErrNoWorkerAvailable
	}
	if h.workerUpdates == nil {
		h.workerUpdates = make(map[string]*workerUpdateRecord)
	}
	platform := updater.NormalizePlatform(w.OS, w.Arch)
	cleanTarget := updater.NormalizeVersion(targetVersion)
	st := &v1.UpdateStatus{
		Phase:           v1.UpdatePhase_UPDATE_PHASE_DOWNLOADING,
		CurrentVersion:  w.BuildVersion,
		TargetVersion:   cleanTarget,
		LatestVersion:   cleanTarget,
		Platform:        platform,
		ProgressPercent: 0,
		Message:         "已下发更新指令，等待节点下载…",
		UpdatedAtUnixMs: time.Now().UnixMilli(),
		Commit:          w.BuildCommit,
	}
	h.workerUpdates[workerID] = &workerUpdateRecord{
		WorkerID:        w.WorkerID,
		Hostname:        w.Hostname,
		OS:              w.OS,
		Arch:            w.Arch,
		Platform:        platform,
		PreviousVersion: w.BuildVersion,
		ExpectedTarget:  cleanTarget,
		Status:          st,
	}
	w.mu.Lock()
	w.updateStatus = proto.Clone(st).(*v1.UpdateStatus)
	w.mu.Unlock()
	h.mu.Unlock()

	if !w.Send(&v1.ControlToWorkerFrame{
		Frame: &v1.ControlToWorkerFrame_UpdateWorker{
			UpdateWorker: &v1.WorkerUpdateCommand{
				TargetVersion: cleanTarget,
			},
		},
	}) {
		errMsg := "向工作节点发送更新指令失败"
		h.UpdateWorkerUpdateStatus(workerID, &v1.UpdateStatus{
			Phase:          v1.UpdatePhase_UPDATE_PHASE_FAILED,
			CurrentVersion: w.BuildVersion,
			TargetVersion:  cleanTarget,
			Platform:       platform,
			Message:        errMsg,
			Error:          errMsg,
		})
		return nil, errors.New(errMsg)
	}

	return &v1.WorkerUpdateEntry{
		WorkerId:       w.WorkerID,
		Hostname:       w.Hostname,
		Os:             w.OS,
		Arch:           w.Arch,
		Platform:       platform,
		Online:         true,
		CurrentVersion: w.BuildVersion,
		Status:         proto.Clone(st).(*v1.UpdateStatus),
	}, nil
}

func (h *Hub) ListWorkerUpdateEntries(latestVersion string) []*v1.WorkerUpdateEntry {
	h.mu.Lock()
	defer h.mu.Unlock()

	seen := make(map[string]bool)
	var out []*v1.WorkerUpdateEntry

	for _, w := range h.workers {
		seen[w.WorkerID] = true
		platform := updater.NormalizePlatform(w.OS, w.Arch)
		w.mu.Lock()
		var st *v1.UpdateStatus
		if w.updateStatus != nil {
			st = proto.Clone(w.updateStatus).(*v1.UpdateStatus)
		}
		online := !w.closed
		w.mu.Unlock()

		if st == nil {
			if rec, ok := h.workerUpdates[w.WorkerID]; ok && rec.Status != nil {
				st = proto.Clone(rec.Status).(*v1.UpdateStatus)
			}
		}
		st = enrichWorkerStatus(st, w.BuildVersion, w.BuildCommit, platform, latestVersion)
		out = append(out, &v1.WorkerUpdateEntry{
			WorkerId:       w.WorkerID,
			Hostname:       w.Hostname,
			Os:             w.OS,
			Arch:           w.Arch,
			Platform:       platform,
			Online:         online,
			CurrentVersion: w.BuildVersion,
			Status:         st,
		})
	}

	// Include recently disconnected workers that are mid-restart (UPDATING) so UI keeps showing progress!
	for wid, rec := range h.workerUpdates {
		if seen[wid] || rec.Status == nil {
			continue
		}
		if rec.Status.Phase == v1.UpdatePhase_UPDATE_PHASE_UPDATING ||
			rec.Status.Phase == v1.UpdatePhase_UPDATE_PHASE_DOWNLOADING {
			// Expire stale restarting entries after 5 minutes.
			if time.Now().UnixMilli()-rec.Status.UpdatedAtUnixMs > int64((5*time.Minute)/time.Millisecond) {
				continue
			}
			st := proto.Clone(rec.Status).(*v1.UpdateStatus)
			if st.Phase == v1.UpdatePhase_UPDATE_PHASE_UPDATING && strings.TrimSpace(st.Message) == "" {
				st.Message = "工作节点正在重启并重新连接…"
			}
			out = append(out, &v1.WorkerUpdateEntry{
				WorkerId:       rec.WorkerID,
				Hostname:       rec.Hostname,
				Os:             rec.OS,
				Arch:           rec.Arch,
				Platform:       rec.Platform,
				Online:         false,
				CurrentVersion: rec.PreviousVersion,
				Status:         st,
			})
		}
	}

	sort.Slice(out, func(i, j int) bool {
		return out[i].WorkerId < out[j].WorkerId
	})
	return out
}

func enrichWorkerStatus(st *v1.UpdateStatus, curVer, commit, platform, latestVer string) *v1.UpdateStatus {
	if st == nil {
		st = &v1.UpdateStatus{
			Phase:           v1.UpdatePhase_UPDATE_PHASE_IDLE,
			CurrentVersion:  curVer,
			Platform:        platform,
			Commit:          commit,
			UpdatedAtUnixMs: time.Now().UnixMilli(),
		}
	}
	if st.CurrentVersion == "" {
		st.CurrentVersion = curVer
	}
	if st.Platform == "" {
		st.Platform = platform
	}
	if st.Commit == "" {
		st.Commit = commit
	}
	if latestVer != "" {
		st.LatestVersion = latestVer
		newer := updater.IsNewerVersion(latestVer, st.CurrentVersion)
		switch st.Phase {
		case v1.UpdatePhase_UPDATE_PHASE_IDLE, v1.UpdatePhase_UPDATE_PHASE_UNSPECIFIED, v1.UpdatePhase_UPDATE_PHASE_COMPLETED:
			// A finished update must not hide a newer release published afterwards.
			if newer {
				st.Phase = v1.UpdatePhase_UPDATE_PHASE_AVAILABLE
				st.TargetVersion = latestVer
				st.ProgressPercent = 0
				st.Message = fmt.Sprintf("可更新至 v%s", updater.NormalizeVersion(latestVer))
			}
		case v1.UpdatePhase_UPDATE_PHASE_AVAILABLE:
			// A stale "available" (worker already at or above latest) is cleared.
			if !newer {
				st.Phase = v1.UpdatePhase_UPDATE_PHASE_IDLE
				st.TargetVersion = ""
				st.Message = "当前已是最新版本"
			} else {
				st.TargetVersion = latestVer
				st.Message = fmt.Sprintf("可更新至 v%s", updater.NormalizeVersion(latestVer))
			}
		}
	}
	return st
}
