package rpc

import (
	"context"
	"errors"
	"strings"
	"time"

	"connectrpc.com/connect"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/crypto"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/deploy"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/scheduler"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/store"
	"github.com/zhangjiongai-debug/HarnessGroup/control-plane/internal/updater"
	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
)

type ClusterAdminService struct {
	store        store.Store
	vault        *crypto.Vault
	hub          *scheduler.Hub
	workerBinDir string
	publicURL    string
	updater      *updater.Manager
}

func NewClusterAdminService(
	st store.Store,
	vault *crypto.Vault,
	hub *scheduler.Hub,
	workerBinDir string,
	publicURL string,
	upd *updater.Manager,
) *ClusterAdminService {
	return &ClusterAdminService{
		store:        st,
		vault:        vault,
		hub:          hub,
		workerBinDir: workerBinDir,
		publicURL:    publicURL,
		updater:      upd,
	}
}

func (s *ClusterAdminService) ListWorkers(
	_ context.Context,
	_ *connect.Request[v1.ListWorkersRequest],
) (*connect.Response[v1.ListWorkersResponse], error) {
	return connect.NewResponse(&v1.ListWorkersResponse{
		Workers: s.hub.ListWorkers(),
	}), nil
}

func (s *ClusterAdminService) UpsertSshHost(
	ctx context.Context,
	req *connect.Request[v1.UpsertSshHostRequest],
) (*connect.Response[v1.UpsertSshHostResponse], error) {
	if req.Msg.Host == nil {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("host is required"))
	}
	var encPriv, encPass *string
	if req.Msg.PrivateKey != nil {
		e, err := s.vault.Encrypt(*req.Msg.PrivateKey)
		if err != nil {
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		encPriv = &e
	}
	if req.Msg.Password != nil {
		e, err := s.vault.Encrypt(*req.Msg.Password)
		if err != nil {
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		encPass = &e
	}
	saved, err := s.store.UpsertSshHost(ctx, req.Msg.Host, encPriv, encPass)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.UpsertSshHostResponse{Host: saved}), nil
}

func (s *ClusterAdminService) ListSshHosts(
	ctx context.Context,
	_ *connect.Request[v1.ListSshHostsRequest],
) (*connect.Response[v1.ListSshHostsResponse], error) {
	list, err := s.store.ListSshHosts(ctx)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.ListSshHostsResponse{Hosts: list}), nil
}

func (s *ClusterAdminService) DeploySshWorker(
	ctx context.Context,
	req *connect.Request[v1.DeploySshWorkerRequest],
) (*connect.Response[v1.DeploySshWorkerResponse], error) {
	stored, err := s.store.GetSshHost(ctx, req.Msg.SshHostId)
	if errors.Is(err, store.ErrNotFound) {
		return nil, connect.NewError(connect.CodeNotFound, err)
	}
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	privKey, err := s.vault.Decrypt(stored.EncryptedPrivateKey)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	pass, err := s.vault.Decrypt(stored.EncryptedPassword)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	pubURL := strings.TrimSpace(req.Msg.ControlPublicUrl)
	if pubURL == "" {
		pubURL = s.publicURL
	}
	detOS, detArch, deployLog, deployErr := deploy.DeployWorkerOverSSH(stored.Host, privKey, pass, s.workerBinDir, pubURL)
	stored.Host.DetectedOs = detOS
	stored.Host.DetectedArch = detArch
	stored.Host.LastDeployedUnixMs = time.Now().UnixMilli()
	if deployErr != nil {
		stored.Host.DeployStatus = "failed: " + deployErr.Error()
		_, _ = s.store.UpsertSshHost(ctx, stored.Host, nil, nil)
		return nil, connect.NewError(connect.CodeInternal, deployErr)
	}
	stored.Host.DeployStatus = "deployed"
	updated, err := s.store.UpsertSshHost(ctx, stored.Host, nil, nil)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.DeploySshWorkerResponse{
		Host:      updated,
		DeployLog: deployLog,
	}), nil
}

func (s *ClusterAdminService) DeleteSshHost(
	ctx context.Context,
	req *connect.Request[v1.DeleteSshHostRequest],
) (*connect.Response[v1.DeleteSshHostResponse], error) {
	if err := s.store.DeleteSshHost(ctx, req.Msg.SshHostId); err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.DeleteSshHostResponse{Ok: true}), nil
}

func (s *ClusterAdminService) UpsertK8SCluster(
	ctx context.Context,
	req *connect.Request[v1.UpsertK8SClusterRequest],
) (*connect.Response[v1.UpsertK8SClusterResponse], error) {
	if req.Msg.Cluster == nil {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("cluster is required"))
	}
	var encKC *string
	if req.Msg.KubeconfigYaml != nil {
		e, err := s.vault.Encrypt(*req.Msg.KubeconfigYaml)
		if err != nil {
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		encKC = &e
	}
	saved, err := s.store.UpsertK8SCluster(ctx, req.Msg.Cluster, encKC)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.UpsertK8SClusterResponse{Cluster: saved}), nil
}

func (s *ClusterAdminService) ListK8SClusters(
	ctx context.Context,
	_ *connect.Request[v1.ListK8SClustersRequest],
) (*connect.Response[v1.ListK8SClustersResponse], error) {
	list, err := s.store.ListK8SClusters(ctx)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.ListK8SClustersResponse{Clusters: list}), nil
}

func (s *ClusterAdminService) DeleteK8SCluster(
	ctx context.Context,
	req *connect.Request[v1.DeleteK8SClusterRequest],
) (*connect.Response[v1.DeleteK8SClusterResponse], error) {
	if err := s.store.DeleteK8SCluster(ctx, req.Msg.ClusterId); err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.DeleteK8SClusterResponse{Ok: true}), nil
}

func (s *ClusterAdminService) UpsertEnvTemplate(
	ctx context.Context,
	req *connect.Request[v1.UpsertEnvTemplateRequest],
) (*connect.Response[v1.UpsertEnvTemplateResponse], error) {
	if req.Msg.Template == nil {
		return nil, connect.NewError(connect.CodeInvalidArgument, errors.New("template is required"))
	}
	tmpl := req.Msg.Template
	if tmpl.DockerfileContent != "" {
		_, hash, tag := deploy.SynthesizeWorkerDockerfile(tmpl.DockerfileContent, "")
		tmpl.LastBuiltHash = hash
		if tmpl.LastImageRef == "" {
			tmpl.LastImageRef = tag
		}
	}
	saved, err := s.store.UpsertEnvTemplate(ctx, tmpl)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.UpsertEnvTemplateResponse{Template: saved}), nil
}

func (s *ClusterAdminService) ListEnvTemplates(
	ctx context.Context,
	req *connect.Request[v1.ListEnvTemplatesRequest],
) (*connect.Response[v1.ListEnvTemplatesResponse], error) {
	list, err := s.store.ListEnvTemplates(ctx, req.Msg.ClusterId)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.ListEnvTemplatesResponse{Templates: list}), nil
}

func (s *ClusterAdminService) DeleteEnvTemplate(
	ctx context.Context,
	req *connect.Request[v1.DeleteEnvTemplateRequest],
) (*connect.Response[v1.DeleteEnvTemplateResponse], error) {
	if err := s.store.DeleteEnvTemplate(ctx, req.Msg.TemplateId); err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.DeleteEnvTemplateResponse{Ok: true}), nil
}

func (s *ClusterAdminService) GetControlUpdateStatus(
	ctx context.Context,
	req *connect.Request[v1.GetControlUpdateStatusRequest],
) (*connect.Response[v1.GetControlUpdateStatusResponse], error) {
	if s.updater == nil {
		return nil, connect.NewError(connect.CodeFailedPrecondition, errors.New("updater not initialized"))
	}
	st, err := s.updater.CheckControlUpdate(ctx, req.Msg.CheckRemote)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.GetControlUpdateStatusResponse{Status: st}), nil
}

func (s *ClusterAdminService) TriggerControlUpdate(
	ctx context.Context,
	req *connect.Request[v1.TriggerControlUpdateRequest],
) (*connect.Response[v1.TriggerControlUpdateResponse], error) {
	if err := updater.ValidateTargetVersion(req.Msg.TargetVersion); err != nil {
		return nil, connect.NewError(connect.CodeInvalidArgument, err)
	}
	if s.updater == nil {
		return nil, connect.NewError(connect.CodeFailedPrecondition, errors.New("updater not initialized"))
	}
	st, err := s.updater.TriggerControlUpdate(ctx, req.Msg.TargetVersion)
	if err != nil {
		return nil, connect.NewError(connect.CodeInternal, err)
	}
	return connect.NewResponse(&v1.TriggerControlUpdateResponse{Status: st}), nil
}

func (s *ClusterAdminService) CheckWorkerUpdates(
	ctx context.Context,
	req *connect.Request[v1.CheckWorkerUpdatesRequest],
) (*connect.Response[v1.CheckWorkerUpdatesResponse], error) {
	var latestVer, latestCommit string
	if s.updater != nil {
		v, c, err := s.updater.CheckWorkerLatest(ctx, req.Msg.CheckRemote)
		if err != nil && req.Msg.CheckRemote {
			return nil, connect.NewError(connect.CodeInternal, err)
		}
		latestVer, latestCommit = v, c
	}
	entries := s.hub.ListWorkerUpdateEntries(latestVer)
	return connect.NewResponse(&v1.CheckWorkerUpdatesResponse{
		LatestVersion: latestVer,
		LatestCommit:  latestCommit,
		Workers:       entries,
	}), nil
}

func (s *ClusterAdminService) TriggerWorkerUpdate(
	ctx context.Context,
	req *connect.Request[v1.TriggerWorkerUpdateRequest],
) (*connect.Response[v1.TriggerWorkerUpdateResponse], error) {
	if err := updater.ValidateTargetVersion(req.Msg.TargetVersion); err != nil {
		return nil, connect.NewError(connect.CodeInvalidArgument, err)
	}
	targetVer := strings.TrimSpace(req.Msg.TargetVersion)
	if targetVer == "" && s.updater != nil {
		if v, _, err := s.updater.CheckWorkerLatest(ctx, true); err == nil && v != "" {
			targetVer = v
		}
	}

	ids := req.Msg.WorkerIds
	if len(ids) == 0 {
		for _, w := range s.hub.ListWorkers() {
			if w.Online {
				ids = append(ids, w.WorkerId)
			}
		}
	}

	var entries []*v1.WorkerUpdateEntry
	for _, id := range ids {
		id = strings.TrimSpace(id)
		if id == "" {
			continue
		}
		entry, err := s.hub.SendWorkerUpdate(id, targetVer)
		if err != nil {
			entries = append(entries, &v1.WorkerUpdateEntry{
				WorkerId: id,
				Online:   false,
				Status: &v1.UpdateStatus{
					Phase:         v1.UpdatePhase_UPDATE_PHASE_FAILED,
					TargetVersion: targetVer,
					Message:       "下发更新指令失败",
					Error:         err.Error(),
				},
			})
			continue
		}
		entries = append(entries, entry)
	}
	return connect.NewResponse(&v1.TriggerWorkerUpdateResponse{Workers: entries}), nil
}
