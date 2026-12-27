package updater

import (
	"archive/tar"
	"compress/gzip"
	"context"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"os"
	"path/filepath"
	"regexp"
	"runtime"
	"strconv"
	"strings"
	"sync"
	"time"

	v1 "github.com/zhangjiongai-debug/HarnessGroup/gen/go/harness/v1"
	"google.golang.org/protobuf/proto"
)

const DefaultGitHubRepo = "zhangjiongai-debug/HarnessGroup"
const DefaultGitHubAPIBase = "https://api.github.com"
const DefaultGitHubDownloadBase = "https://github.com"
const LatestChannelsTag = "latest-channels"

// Build-time metadata injected via -ldflags.
var (
	Version = "0.1.0-dev"
	Build   = "0"
	Commit  = "dev"
)

type PlatformAsset struct {
	AssetName string `json:"asset_name"`
	SHA256    string `json:"sha256"`
	Size      int64  `json:"size"`
}

type ReleaseManifest struct {
	Component   string                   `json:"component"`
	TagName     string                   `json:"tag_name,omitempty"`
	Version     string                   `json:"version"`
	Build       int                      `json:"build"`
	Commit      string                   `json:"commit"`
	PublishedAt string                   `json:"published_at"`
	Assets      map[string]PlatformAsset `json:"assets"`
}

type ghReleaseAsset struct {
	Name               string `json:"name"`
	Size               int64  `json:"size"`
	BrowserDownloadURL string `json:"browser_download_url"`
}

type ghRelease struct {
	TagName     string           `json:"tag_name"`
	Name        string           `json:"name"`
	Draft       bool             `json:"draft"`
	Prerelease  bool             `json:"prerelease"`
	PublishedAt string           `json:"published_at"`
	Assets      []ghReleaseAsset `json:"assets"`
}

type ResolvedRelease struct {
	TagName     string
	Version     string
	Commit      string
	PublishedAt string
	Manifest    ReleaseManifest
	AssetURLs   map[string]string
	AssetSizes  map[string]int64
}

type persistedUpdateState struct {
	PreviousVersion string `json:"previous_version"`
	TargetVersion   string `json:"target_version"`
	UpdatedAtUnixMs int64  `json:"updated_at_unix_ms"`
}

type Config struct {
	DataDir        string
	Repo           string
	APIBase        string
	DownloadBase   string
	GitHubToken    string
	CurrentVersion string
	Commit         string
	Platform       string
	ExecutablePath string
	HTTPClient     *http.Client
	RestartFn      func(exePath string) error
	RestartDelay   time.Duration
}

type Manager struct {
	dataDir        string
	repo           string
	apiBase        string
	downloadBase   string
	githubToken    string
	currentVersion string
	commit         string
	platform       string
	exePath        string
	client         *http.Client
	restartFn      func(exePath string) error
	restartDelay   time.Duration

	mu                  sync.Mutex
	status              *v1.UpdateStatus
	cachedWorkerLatest  string
	cachedWorkerCommit  string
	cachedWorkerChecked time.Time
}

func NormalizePlatform(osName, archName string) string {
	o := strings.ToLower(strings.TrimSpace(osName))
	switch o {
	case "macos":
		o = "darwin"
	}
	a := strings.ToLower(strings.TrimSpace(archName))
	switch a {
	case "aarch64":
		a = "arm64"
	case "x86_64":
		a = "amd64"
	}
	if o == "" {
		o = runtime.GOOS
	}
	if a == "" {
		a = runtime.GOARCH
	}
	return o + "-" + a
}

// versionPrefixes are release-track prefixes stripped before comparing versions.
var versionPrefixes = []string{"control-v", "worker-v", "macos-ui-v", "macos-v", "ui-v", "v", "V"}

func NormalizeVersion(raw string) string {
	s := strings.TrimSpace(raw)
	for _, prefix := range versionPrefixes {
		if strings.HasPrefix(s, prefix) {
			s = s[len(prefix):]
			break
		}
	}
	return s
}

// parsedVersion is a normalized semantic version: numeric core plus an optional
// prerelease suffix (anything after the first '-'). Build metadata ('+...') is ignored.
type parsedVersion struct {
	core []int
	pre  string
}

// parseVersion parses raw strictly. ok is false when the version is empty or any
// core segment is not a plain non-negative integer (e.g. "dev", "", "0.1.x").
// Such versions must never take part in "latest" selection.
func parseVersion(raw string) (parsedVersion, bool) {
	clean := NormalizeVersion(raw)
	if idx := strings.IndexByte(clean, '+'); idx >= 0 {
		clean = clean[:idx]
	}
	var pv parsedVersion
	if idx := strings.IndexByte(clean, '-'); idx >= 0 {
		pv.pre = clean[idx+1:]
		clean = clean[:idx]
		if pv.pre == "" {
			return pv, false
		}
	}
	if clean == "" {
		return pv, false
	}
	for _, seg := range strings.Split(clean, ".") {
		if seg == "" {
			return pv, false
		}
		for _, c := range seg {
			if c < '0' || c > '9' {
				return pv, false
			}
		}
		n, err := strconv.Atoi(seg)
		if err != nil {
			return pv, false
		}
		pv.core = append(pv.core, n)
	}
	return pv, true
}

const maxUpdateBytes = 256 << 20

var semver = regexp.MustCompile(`^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-[a-zA-Z0-9-]+(\.[a-zA-Z0-9-]+)*)?(\+[a-zA-Z0-9-]+(\.[a-zA-Z0-9-]+)*)?$`)
var assetBase = regexp.MustCompile(`^[a-zA-Z0-9_-][a-zA-Z0-9_.+-]*$`)

func validateAssets(manifest ReleaseManifest) error {
	for _, a := range manifest.Assets {
		if filepath.Base(a.AssetName) != a.AssetName || !assetBase.MatchString(a.AssetName) || a.Size > maxUpdateBytes {
			return errors.New("invalid update asset name or size")
		}
	}
	return nil
}

func ValidateTargetVersion(raw string) error {
	if raw != "" && !IsValidVersion(raw) {
		return errors.New("invalid target_version: expected semantic version")
	}
	return nil
}

func IsValidVersion(raw string) bool {
	if raw != strings.TrimSpace(raw) || !semver.MatchString(NormalizeVersion(raw)) {
		return false
	}
	v, ok := parseVersion(raw)
	for _, part := range strings.Split(v.pre, ".") {
		if len(part) > 1 && part[0] == '0' && strings.Trim(part, "0123456789") == "" {
			return false
		}
	}
	return ok
}

func comparePre(a, b string) int {
	as, bs := strings.Split(a, "."), strings.Split(b, ".")
	n := len(as)
	if len(bs) < n {
		n = len(bs)
	}
	for i := 0; i < n; i++ {
		x, y := as[i], bs[i]
		xn, xerr := strconv.Atoi(x)
		yn, yerr := strconv.Atoi(y)
		switch {
		case xerr == nil && yerr == nil:
			if xn != yn {
				if xn > yn {
					return 1
				}
				return -1
			}
		case xerr == nil: // numeric identifiers rank below alphanumeric ones
			return -1
		case yerr == nil:
			return 1
		default:
			if x != y {
				if x > y {
					return 1
				}
				return -1
			}
		}
	}
	switch {
	case len(as) > len(bs):
		return 1
	case len(as) < len(bs):
		return -1
	}
	return 0
}

// CompareVersions returns >0 if a > b, <0 if a < b, 0 if equal.
// Numeric core segments are compared as integers (0.1.10 > 0.1.9), missing
// segments count as 0 (0.1 == 0.1.0). A prerelease ranks below its release
// (0.1.9-rc.1 < 0.1.9). Unparseable versions ("dev", "") sort below every
// parseable version, and two unparseable versions compare equal.
func CompareVersions(a, b string) int {
	pa, oka := parseVersion(a)
	pb, okb := parseVersion(b)
	switch {
	case !oka && !okb:
		return 0
	case !oka:
		return -1
	case !okb:
		return 1
	}
	n := len(pa.core)
	if len(pb.core) > n {
		n = len(pb.core)
	}
	for i := 0; i < n; i++ {
		var va, vb int
		if i < len(pa.core) {
			va = pa.core[i]
		}
		if i < len(pb.core) {
			vb = pb.core[i]
		}
		if va != vb {
			if va > vb {
				return 1
			}
			return -1
		}
	}
	switch {
	case pa.pre == "" && pb.pre != "":
		return 1
	case pa.pre != "" && pb.pre == "":
		return -1
	case pa.pre != "":
		return comparePre(pa.pre, pb.pre)
	}
	return 0
}

// IsNewerVersion reports whether candidate is a strictly newer, valid version than current.
func IsNewerVersion(candidate, current string) bool {
	if !IsValidVersion(candidate) {
		return false
	}
	return CompareVersions(candidate, current) > 0
}

func NewManager(cfg Config) *Manager {
	repo := strings.TrimSpace(cfg.Repo)
	if repo == "" {
		repo = strings.TrimSpace(os.Getenv("HARNESS_UPDATE_REPO"))
	}
	if repo == "" {
		repo = DefaultGitHubRepo
	}
	apiBase := strings.TrimSpace(cfg.APIBase)
	if apiBase == "" {
		apiBase = strings.TrimSpace(os.Getenv("HARNESS_UPDATE_API_BASE"))
	}
	if apiBase == "" {
		apiBase = DefaultGitHubAPIBase
	}
	apiBase = strings.TrimRight(apiBase, "/")

	downloadBase := strings.TrimSpace(cfg.DownloadBase)
	if downloadBase == "" {
		downloadBase = strings.TrimSpace(os.Getenv("HARNESS_UPDATE_DOWNLOAD_BASE"))
	}
	if downloadBase == "" && apiBase == DefaultGitHubAPIBase {
		downloadBase = DefaultGitHubDownloadBase
	}
	downloadBase = strings.TrimRight(downloadBase, "/")

	githubToken := strings.TrimSpace(cfg.GitHubToken)
	if githubToken == "" {
		for _, envKey := range []string{"HARNESS_GITHUB_TOKEN", "GITHUB_TOKEN", "GH_TOKEN"} {
			if v := strings.TrimSpace(os.Getenv(envKey)); v != "" {
				githubToken = v
				break
			}
		}
	}

	curVer := strings.TrimSpace(cfg.CurrentVersion)
	if curVer == "" {
		curVer = Version
	}
	commit := strings.TrimSpace(cfg.Commit)
	if commit == "" {
		commit = Commit
	}
	platform := strings.TrimSpace(cfg.Platform)
	if platform == "" {
		platform = NormalizePlatform(runtime.GOOS, runtime.GOARCH)
	}
	exePath := strings.TrimSpace(cfg.ExecutablePath)
	if exePath == "" {
		if p, err := os.Executable(); err == nil {
			if resolved, rerr := filepath.EvalSymlinks(p); rerr == nil {
				exePath = resolved
			} else {
				exePath = p
			}
		}
	}
	client := cfg.HTTPClient
	if client == nil {
		client = &http.Client{Timeout: 5 * time.Minute}
	}
	delay := cfg.RestartDelay
	if delay == 0 {
		delay = 350 * time.Millisecond
	}

	m := &Manager{
		dataDir:        cfg.DataDir,
		repo:           repo,
		apiBase:        apiBase,
		downloadBase:   downloadBase,
		githubToken:    githubToken,
		currentVersion: curVer,
		commit:         commit,
		platform:       platform,
		exePath:        exePath,
		client:         client,
		restartFn:      cfg.RestartFn,
		restartDelay:   delay,
		status: &v1.UpdateStatus{
			Phase:           v1.UpdatePhase_UPDATE_PHASE_IDLE,
			CurrentVersion:  curVer,
			Platform:        platform,
			Commit:          commit,
			UpdatedAtUnixMs: time.Now().UnixMilli(),
		},
	}

	m.loadPostRestartState()
	return m
}

func (m *Manager) stateFilePath() string {
	if m.dataDir == "" {
		return ""
	}
	return filepath.Join(m.dataDir, "control-update-state.json")
}

func (m *Manager) loadPostRestartState() {
	p := m.stateFilePath()
	if p == "" {
		return
	}
	raw, err := os.ReadFile(p)
	if err != nil {
		return
	}
	var st persistedUpdateState
	if err := json.Unmarshal(raw, &st); err != nil {
		_ = os.Remove(p)
		return
	}
	_ = os.Remove(p)
	if st.TargetVersion != "" && (NormalizeVersion(m.currentVersion) == NormalizeVersion(st.TargetVersion) || IsNewerVersion(m.currentVersion, st.PreviousVersion)) {
		m.status = &v1.UpdateStatus{
			Phase:           v1.UpdatePhase_UPDATE_PHASE_COMPLETED,
			CurrentVersion:  m.currentVersion,
			TargetVersion:   st.TargetVersion,
			LatestVersion:   m.currentVersion,
			Platform:        m.platform,
			ProgressPercent: 100,
			Message:         fmt.Sprintf("更新完成，当前版本 v%s", NormalizeVersion(m.currentVersion)),
			UpdatedAtUnixMs: time.Now().UnixMilli(),
			Commit:          m.commit,
		}
	}
}

func (m *Manager) CurrentVersion() string { return m.currentVersion }
func (m *Manager) Commit() string         { return m.commit }
func (m *Manager) Platform() string       { return m.platform }

func (m *Manager) StatusSnapshot() *v1.UpdateStatus {
	m.mu.Lock()
	defer m.mu.Unlock()
	return proto.Clone(m.status).(*v1.UpdateStatus)
}

func (m *Manager) setStatusLocked(s *v1.UpdateStatus) {
	s.CurrentVersion = m.currentVersion
	s.Platform = m.platform
	s.Commit = m.commit
	s.UpdatedAtUnixMs = time.Now().UnixMilli()
	m.status = s
}

func (m *Manager) CheckControlUpdate(ctx context.Context, checkRemote bool) (*v1.UpdateStatus, error) {
	m.mu.Lock()
	active := m.status.Phase == v1.UpdatePhase_UPDATE_PHASE_DOWNLOADING || m.status.Phase == v1.UpdatePhase_UPDATE_PHASE_UPDATING
	if active || !checkRemote {
		snap := proto.Clone(m.status).(*v1.UpdateStatus)
		m.mu.Unlock()
		return snap, nil
	}
	prevPhase := m.status.Phase
	prevMsg := m.status.Message
	m.mu.Unlock()

	rel, err := m.FetchRelease(ctx, "control", "")
	if err != nil {
		return nil, err
	}

	m.mu.Lock()
	defer m.mu.Unlock()
	// Do not clobber an update that started while we were checking.
	if m.status.Phase == v1.UpdatePhase_UPDATE_PHASE_DOWNLOADING || m.status.Phase == v1.UpdatePhase_UPDATE_PHASE_UPDATING {
		return proto.Clone(m.status).(*v1.UpdateStatus), nil
	}

	latest := ""
	if rel != nil {
		latest = rel.Version
	}
	if latest != "" && IsNewerVersion(latest, m.currentVersion) {
		m.setStatusLocked(&v1.UpdateStatus{
			Phase:         v1.UpdatePhase_UPDATE_PHASE_AVAILABLE,
			LatestVersion: latest,
			TargetVersion: latest,
			Message:       fmt.Sprintf("发现新版本 v%s", NormalizeVersion(latest)),
		})
	} else {
		phase := v1.UpdatePhase_UPDATE_PHASE_IDLE
		msg := "当前已是最新版本"
		if prevPhase == v1.UpdatePhase_UPDATE_PHASE_COMPLETED {
			phase = v1.UpdatePhase_UPDATE_PHASE_COMPLETED
			msg = prevMsg
		}
		m.setStatusLocked(&v1.UpdateStatus{
			Phase:           phase,
			LatestVersion:   latest,
			ProgressPercent: 100,
			Message:         msg,
		})
	}
	return proto.Clone(m.status).(*v1.UpdateStatus), nil
}

func (m *Manager) CheckWorkerLatest(ctx context.Context, checkRemote bool) (string, string, error) {
	m.mu.Lock()
	if !checkRemote && m.cachedWorkerLatest != "" && time.Since(m.cachedWorkerChecked) < 5*time.Minute {
		v, c := m.cachedWorkerLatest, m.cachedWorkerCommit
		m.mu.Unlock()
		return v, c, nil
	}
	m.mu.Unlock()

	if !checkRemote {
		m.mu.Lock()
		v, c := m.cachedWorkerLatest, m.cachedWorkerCommit
		m.mu.Unlock()
		return v, c, nil
	}

	rel, err := m.FetchRelease(ctx, "worker", "")
	if err != nil {
		return "", "", err
	}
	if rel == nil {
		return "", "", nil
	}
	m.mu.Lock()
	m.cachedWorkerLatest = rel.Version
	m.cachedWorkerCommit = rel.Commit
	m.cachedWorkerChecked = time.Now()
	m.mu.Unlock()
	return rel.Version, rel.Commit, nil
}

func (m *Manager) TriggerControlUpdate(ctx context.Context, targetVersion string) (*v1.UpdateStatus, error) {
	if err := ValidateTargetVersion(targetVersion); err != nil {
		return nil, err
	}
	m.mu.Lock()
	if m.status.Phase == v1.UpdatePhase_UPDATE_PHASE_DOWNLOADING || m.status.Phase == v1.UpdatePhase_UPDATE_PHASE_UPDATING {
		snap := proto.Clone(m.status).(*v1.UpdateStatus)
		m.mu.Unlock()
		return snap, nil
	}
	m.setStatusLocked(&v1.UpdateStatus{
		Phase:           v1.UpdatePhase_UPDATE_PHASE_DOWNLOADING,
		TargetVersion:   NormalizeVersion(targetVersion),
		LatestVersion:   m.status.LatestVersion,
		ProgressPercent: 0,
		Message:         "正在查询控制端发行包…",
	})
	snap := proto.Clone(m.status).(*v1.UpdateStatus)
	m.mu.Unlock()

	go m.runControlUpdate(targetVersion)
	return snap, nil
}

func (m *Manager) failControlUpdate(target, latest string, err error) {
	m.mu.Lock()
	defer m.mu.Unlock()
	m.setStatusLocked(&v1.UpdateStatus{
		Phase:         v1.UpdatePhase_UPDATE_PHASE_FAILED,
		TargetVersion: target,
		LatestVersion: latest,
		Message:       "控制端更新失败",
		Error:         err.Error(),
	})
}

func (m *Manager) runControlUpdate(targetVersion string) {
	ctx, cancel := context.WithTimeout(context.Background(), 10*time.Minute)
	defer cancel()

	rel, err := m.FetchRelease(ctx, "control", targetVersion)
	if err != nil {
		m.failControlUpdate(targetVersion, "", fmt.Errorf("查询发行版本失败: %w", err))
		return
	}
	if rel == nil {
		m.failControlUpdate(targetVersion, "", errors.New("未找到可用的控制端发行版本"))
		return
	}

	assetMeta, ok := rel.Manifest.Assets[m.platform]
	if !ok {
		m.failControlUpdate(rel.Version, rel.Version, fmt.Errorf("发行版 v%s 不包含当前平台 %s 的构建产物", rel.Version, m.platform))
		return
	}
	if strings.TrimSpace(assetMeta.SHA256) == "" {
		m.failControlUpdate(rel.Version, rel.Version, errors.New("发行清单缺少 SHA256 校验值，已中止更新"))
		return
	}
	downloadURL, ok := rel.AssetURLs[assetMeta.AssetName]
	if !ok || downloadURL == "" {
		m.failControlUpdate(rel.Version, rel.Version, fmt.Errorf("发行版中缺少资源 %s 的下载链接", assetMeta.AssetName))
		return
	}

	totalSize := assetMeta.Size
	if totalSize <= 0 {
		totalSize = rel.AssetSizes[assetMeta.AssetName]
	}

	m.mu.Lock()
	m.setStatusLocked(&v1.UpdateStatus{
		Phase:           v1.UpdatePhase_UPDATE_PHASE_DOWNLOADING,
		TargetVersion:   rel.Version,
		LatestVersion:   rel.Version,
		TotalBytes:      totalSize,
		ProgressPercent: 0,
		Message:         fmt.Sprintf("正在下载控制端 v%s…", rel.Version),
	})
	m.mu.Unlock()

	tmpDir, err := os.MkdirTemp("", "harness-control-update-*")
	if err != nil {
		m.failControlUpdate(rel.Version, rel.Version, fmt.Errorf("创建临时目录失败: %w", err))
		return
	}
	defer os.RemoveAll(tmpDir)

	archivePath := filepath.Join(tmpDir, assetMeta.AssetName)
	if err := m.downloadWithProgress(ctx, downloadURL, archivePath, totalSize, rel.Version); err != nil {
		m.failControlUpdate(rel.Version, rel.Version, fmt.Errorf("下载更新包失败: %w", err))
		return
	}

	m.mu.Lock()
	m.setStatusLocked(&v1.UpdateStatus{
		Phase:           v1.UpdatePhase_UPDATE_PHASE_UPDATING,
		TargetVersion:   rel.Version,
		LatestVersion:   rel.Version,
		DownloadedBytes: totalSize,
		TotalBytes:      totalSize,
		ProgressPercent: 100,
		Message:         "正在校验 SHA256 与解压替换…",
	})
	m.mu.Unlock()

	actualSHA, err := fileSHA256(archivePath)
	if err != nil {
		m.failControlUpdate(rel.Version, rel.Version, fmt.Errorf("计算校验和失败: %w", err))
		return
	}
	if !strings.EqualFold(actualSHA, strings.TrimSpace(assetMeta.SHA256)) {
		m.failControlUpdate(rel.Version, rel.Version, fmt.Errorf("SHA256 校验失败: 期望 %s, 实际 %s", assetMeta.SHA256, actualSHA))
		return
	}

	if err := extractAndReplaceBinary(archivePath, "harness-control", m.exePath); err != nil {
		m.failControlUpdate(rel.Version, rel.Version, fmt.Errorf("替换可执行文件失败: %w", err))
		return
	}

	if p := m.stateFilePath(); p != "" {
		_ = os.MkdirAll(filepath.Dir(p), 0o755)
		raw, _ := json.Marshal(persistedUpdateState{
			PreviousVersion: m.currentVersion,
			TargetVersion:   rel.Version,
			UpdatedAtUnixMs: time.Now().UnixMilli(),
		})
		_ = os.WriteFile(p, raw, 0o644)
	}

	m.mu.Lock()
	m.setStatusLocked(&v1.UpdateStatus{
		Phase:           v1.UpdatePhase_UPDATE_PHASE_UPDATING,
		TargetVersion:   rel.Version,
		LatestVersion:   rel.Version,
		DownloadedBytes: totalSize,
		TotalBytes:      totalSize,
		ProgressPercent: 100,
		Message:         fmt.Sprintf("已替换二进制，正在重启控制端至 v%s…", rel.Version),
	})
	m.mu.Unlock()

	if m.restartDelay > 0 {
		time.Sleep(m.restartDelay)
	}

	if m.restartFn != nil {
		if err := m.restartFn(m.exePath); err != nil {
			m.failControlUpdate(rel.Version, rel.Version, fmt.Errorf("重启控制端失败: %w", err))
			return
		}
	} else {
		m.mu.Lock()
		m.setStatusLocked(&v1.UpdateStatus{
			Phase:           v1.UpdatePhase_UPDATE_PHASE_COMPLETED,
			TargetVersion:   rel.Version,
			LatestVersion:   rel.Version,
			DownloadedBytes: totalSize,
			TotalBytes:      totalSize,
			ProgressPercent: 100,
			Message:         fmt.Sprintf("更新完成（v%s）", rel.Version),
		})
		m.mu.Unlock()
	}
}

func (m *Manager) downloadWithProgress(ctx context.Context, url, dstPath string, expectedSize int64, targetVer string) error {
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, url, nil)
	if err != nil {
		return err
	}
	req.Header.Set("User-Agent", "HarnessGroup-Control-Updater/1.0")
	resp, err := m.client.Do(req)
	if err != nil {
		return err
	}
	defer resp.Body.Close()
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		return fmt.Errorf("HTTP %d", resp.StatusCode)
	}

	if expectedSize > maxUpdateBytes || resp.ContentLength > maxUpdateBytes {
		return errors.New("update exceeds 256 MiB")
	}
	total := expectedSize
	if total <= 0 && resp.ContentLength > 0 {
		total = resp.ContentLength
	}

	out, err := os.Create(dstPath)
	if err != nil {
		return err
	}
	defer out.Close()

	buf := make([]byte, 64*1024)
	var downloaded int64
	lastReport := time.Now()

	for {
		n, rerr := resp.Body.Read(buf)
		if n > 0 {
			if downloaded+int64(n) > maxUpdateBytes {
				return errors.New("update exceeds 256 MiB")
			}
			if _, werr := out.Write(buf[:n]); werr != nil {
				return werr
			}
			downloaded += int64(n)
			now := time.Now()
			if now.Sub(lastReport) >= 100*time.Millisecond || rerr == io.EOF {
				lastReport = now
				pct := 0.0
				if total > 0 {
					pct = float64(downloaded) * 100.0 / float64(total)
					if pct > 100 {
						pct = 100
					}
				}
				m.mu.Lock()
				m.setStatusLocked(&v1.UpdateStatus{
					Phase:           v1.UpdatePhase_UPDATE_PHASE_DOWNLOADING,
					TargetVersion:   targetVer,
					LatestVersion:   targetVer,
					DownloadedBytes: downloaded,
					TotalBytes:      total,
					ProgressPercent: pct,
					Message:         fmt.Sprintf("正在下载控制端 v%s (%.0f%%)…", targetVer, pct),
				})
				m.mu.Unlock()
			}
		}
		if rerr == io.EOF {
			break
		}
		if rerr != nil {
			return rerr
		}
	}
	return out.Sync()
}

// releaseIsNewer reports whether candidate is a newer release than current:
// higher semantic version first, then newer PublishedAt on a tie.
func releaseIsNewer(candidate, current *ghRelease) bool {
	cmp := CompareVersions(candidate.TagName, current.TagName)
	if cmp != 0 {
		return cmp > 0
	}
	cp, curp := parsePublishedAt(candidate.PublishedAt), parsePublishedAt(current.PublishedAt)
	return cp.After(curp)
}

func parsePublishedAt(raw string) time.Time {
	t, err := time.Parse(time.RFC3339, strings.TrimSpace(raw))
	if err != nil {
		return time.Time{}
	}
	return t
}

const releasesPerPage = 100
const maxReleasePages = 20

// nextPageURL extracts the rel="next" URL from a GitHub Link header, or "".
func nextPageURL(link string) string {
	for _, part := range strings.Split(link, ",") {
		segs := strings.Split(strings.TrimSpace(part), ";")
		if len(segs) < 2 {
			continue
		}
		urlPart := strings.TrimSpace(segs[0])
		if !strings.HasPrefix(urlPart, "<") || !strings.HasSuffix(urlPart, ">") {
			continue
		}
		for _, param := range segs[1:] {
			param = strings.TrimSpace(param)
			if param == `rel="next"` || param == "rel=next" {
				return urlPart[1 : len(urlPart)-1]
			}
		}
	}
	return ""
}

// listAllReleases fetches every page of the repository's releases, following the
// Link: rel="next" header. GitHub orders /releases by the tagged commit's
// created_at (not by version or publish time), and the repository publishes three
// tracks (macos-v*, control-v*, worker-v*), so the newest release of one track can
// sit on any page once the total exceeds one page.
func (m *Manager) listAllReleases(ctx context.Context) ([]ghRelease, error) {
	next := fmt.Sprintf("%s/repos/%s/releases?per_page=%d", m.apiBase, m.repo, releasesPerPage)
	var all []ghRelease
	for page := 0; next != "" && page < maxReleasePages; page++ {
		data, link, err := m.fetchBytesWithLink(ctx, next, true)
		if err != nil {
			return nil, err
		}
		var releases []ghRelease
		if err := json.Unmarshal(data, &releases); err != nil {
			var single ghRelease
			if err2 := json.Unmarshal(data, &single); err2 != nil {
				return nil, fmt.Errorf("解析 GitHub Releases 响应失败: %w", err)
			}
			releases = []ghRelease{single}
		}
		all = append(all, releases...)
		next = nextPageURL(link)
	}
	return all, nil
}

// releaseVersion returns the normalized version of a track release tag, and
// whether the tag belongs to the track and carries a valid version.
func releaseVersion(tag, tagPrefix string) (string, bool) {
	tag = strings.TrimSpace(tag)
	if !strings.HasPrefix(tag, tagPrefix) {
		return "", false
	}
	v := NormalizeVersion(tag)
	if !IsValidVersion(v) {
		return "", false
	}
	return v, true
}

type httpStatusError struct {
	URL        string
	StatusCode int
	Body       string
}

func (e *httpStatusError) Error() string {
	return fmt.Sprintf("请求 %s 失败 (HTTP %d): %s", e.URL, e.StatusCode, e.Body)
}

// fetchReleaseFromChannel resolves a release directly from GitHub's web/CDN
// download endpoints without touching api.github.com (avoiding the 60 req/hr
// anonymous REST API rate limit).
func (m *Manager) fetchReleaseFromChannel(ctx context.Context, component, wantVer string) (*ResolvedRelease, error) {
	tagPrefix := component + "-v"
	var manifestURL string
	var expectedTag string
	if wantVer != "" {
		expectedTag = tagPrefix + wantVer
		manifestURL = fmt.Sprintf("%s/%s/releases/download/%s/HarnessGroup-%s-manifest.json", m.downloadBase, m.repo, expectedTag, component)
	} else {
		manifestURL = fmt.Sprintf("%s/%s/releases/download/%s/HarnessGroup-%s-latest.json", m.downloadBase, m.repo, LatestChannelsTag, component)
	}

	manifestRaw, err := m.fetchBytes(ctx, manifestURL, false)
	if err != nil {
		return nil, err
	}
	var manifest ReleaseManifest
	if err := json.Unmarshal(manifestRaw, &manifest); err != nil {
		return nil, fmt.Errorf("解析频道清单失败: %w", err)
	}

	var tagName, ver string
	if wantVer != "" {
		tagName = expectedTag
		ver = wantVer
		if mv := NormalizeVersion(manifest.Version); IsValidVersion(mv) && CompareVersions(mv, wantVer) == 0 {
			ver = mv
		}
	} else {
		mv := NormalizeVersion(manifest.Version)
		tv, tok := releaseVersion(manifest.TagName, tagPrefix)
		switch {
		case IsValidVersion(mv):
			ver = mv
			if tok && CompareVersions(tv, mv) == 0 {
				tagName = strings.TrimSpace(manifest.TagName)
			} else {
				tagName = tagPrefix + mv
			}
		case tok:
			ver = tv
			tagName = strings.TrimSpace(manifest.TagName)
		default:
			return nil, fmt.Errorf("频道清单缺少有效版本号")
		}
	}

	if err := validateAssets(manifest); err != nil {
		return nil, err
	}
	assetURLs := make(map[string]string, len(manifest.Assets))
	assetSizes := make(map[string]int64, len(manifest.Assets))
	for _, a := range manifest.Assets {
		if strings.TrimSpace(a.AssetName) == "" {
			continue
		}
		assetURLs[a.AssetName] = fmt.Sprintf("%s/%s/releases/download/%s/%s", m.downloadBase, m.repo, tagName, a.AssetName)
		assetSizes[a.AssetName] = a.Size
	}

	return &ResolvedRelease{
		TagName:     tagName,
		Version:     ver,
		Commit:      manifest.Commit,
		PublishedAt: manifest.PublishedAt,
		Manifest:    manifest,
		AssetURLs:   assetURLs,
		AssetSizes:  assetSizes,
	}, nil
}

func (m *Manager) FetchRelease(ctx context.Context, component, targetVersion string) (*ResolvedRelease, error) {
	tagPrefix := component + "-v"
	manifestName := fmt.Sprintf("HarnessGroup-%s-manifest.json", component)
	if err := ValidateTargetVersion(targetVersion); err != nil {
		return nil, err
	}
	wantVer := NormalizeVersion(targetVersion)

	// Prefer static web/CDN download endpoints to avoid api.github.com anonymous rate limits.
	if m.downloadBase != "" {
		rel, err := m.fetchReleaseFromChannel(ctx, component, wantVer)
		if err == nil && rel != nil {
			return rel, nil
		}
		var statusErr *httpStatusError
		if wantVer != "" && errors.As(err, &statusErr) && statusErr.StatusCode == http.StatusNotFound {
			return nil, nil
		}
		// Fall back to GitHub REST API (e.g., before latest-channels has been published).
	}

	releases, err := m.listAllReleases(ctx)
	if err != nil {
		return nil, err
	}

	var chosen *ghRelease
	var manifestURL string
	for i := range releases {
		rel := &releases[i]
		if rel.Draft {
			continue
		}
		if _, ok := releaseVersion(rel.TagName, tagPrefix); !ok {
			continue
		}
		var relManifestURL string
		for _, a := range rel.Assets {
			if a.Name == manifestName {
				relManifestURL = a.BrowserDownloadURL
				break
			}
		}
		if relManifestURL == "" {
			continue
		}
		if wantVer != "" {
			// Explicit target: match that exact normalized version.
			if NormalizeVersion(rel.TagName) != wantVer {
				continue
			}
			chosen = rel
			manifestURL = relManifestURL
			break
		}
		// Latest: GitHub's /releases list is not ordered by semantic version,
		// so scan every candidate and keep the highest version.
		if rel.Prerelease || strings.Contains(NormalizeVersion(rel.TagName), "-") {
			continue
		}
		if chosen == nil || releaseIsNewer(rel, chosen) {
			chosen = rel
			manifestURL = relManifestURL
		}
	}
	if chosen == nil {
		return nil, nil
	}

	manifestRaw, err := m.fetchBytes(ctx, manifestURL, false)
	if err != nil {
		return nil, fmt.Errorf("下载清单 %s 失败: %w", manifestName, err)
	}
	var manifest ReleaseManifest
	if err := json.Unmarshal(manifestRaw, &manifest); err != nil {
		return nil, fmt.Errorf("解析清单 %s 失败: %w", manifestName, err)
	}
	// The tag is the release identity; trust the manifest version only if it
	// agrees with the tag (otherwise a mislabeled manifest could misreport latest).
	tagVer := NormalizeVersion(chosen.TagName)
	ver := NormalizeVersion(manifest.Version)
	if ver == "" || !IsValidVersion(ver) || CompareVersions(ver, tagVer) != 0 {
		ver = tagVer
	}

	if err := validateAssets(manifest); err != nil {
		return nil, err
	}
	assetURLs := make(map[string]string, len(chosen.Assets))
	assetSizes := make(map[string]int64, len(chosen.Assets))
	for _, a := range chosen.Assets {
		assetURLs[a.Name] = a.BrowserDownloadURL
		assetSizes[a.Name] = a.Size
	}

	return &ResolvedRelease{
		TagName:     chosen.TagName,
		Version:     ver,
		Commit:      manifest.Commit,
		PublishedAt: manifest.PublishedAt,
		Manifest:    manifest,
		AssetURLs:   assetURLs,
		AssetSizes:  assetSizes,
	}, nil
}

func (m *Manager) fetchBytes(ctx context.Context, url string, acceptAPI bool) ([]byte, error) {
	data, _, err := m.fetchBytesWithLink(ctx, url, acceptAPI)
	return data, err
}

func (m *Manager) fetchBytesWithLink(ctx context.Context, url string, acceptAPI bool) ([]byte, string, error) {
	req, err := http.NewRequestWithContext(ctx, http.MethodGet, url, nil)
	if err != nil {
		return nil, "", err
	}
	req.Header.Set("User-Agent", "HarnessGroup-Control-Updater/1.0")
	if acceptAPI {
		req.Header.Set("Accept", "application/vnd.github+json")
		req.Header.Set("X-GitHub-Api-Version", "2022-11-28")
		if m.githubToken != "" {
			req.Header.Set("Authorization", "Bearer "+m.githubToken)
		}
	}
	resp, err := m.client.Do(req)
	if err != nil {
		return nil, "", err
	}
	defer resp.Body.Close()
	if resp.StatusCode < 200 || resp.StatusCode >= 300 {
		body, _ := io.ReadAll(io.LimitReader(resp.Body, 512))
		return nil, "", &httpStatusError{
			URL:        url,
			StatusCode: resp.StatusCode,
			Body:       strings.TrimSpace(string(body)),
		}
	}
	data, err := io.ReadAll(io.LimitReader(resp.Body, (16<<20)+1))
	if len(data) > 16<<20 {
		return nil, "", errors.New("release metadata exceeds 16 MiB")
	}
	return data, resp.Header.Get("Link"), err
}

func fileSHA256(path string) (string, error) {
	f, err := os.Open(path)
	if err != nil {
		return "", err
	}
	defer f.Close()
	h := sha256.New()
	if _, err := io.Copy(h, f); err != nil {
		return "", err
	}
	return hex.EncodeToString(h.Sum(nil)), nil
}

func extractAndReplaceBinary(archivePath, binaryName, targetExePath string) error {
	if targetExePath == "" {
		return errors.New("无法定位当前可执行文件路径")
	}
	f, err := os.Open(archivePath)
	if err != nil {
		return err
	}
	defer f.Close()

	gz, err := gzip.NewReader(f)
	if err != nil {
		return fmt.Errorf("解压 gzip 失败: %w", err)
	}
	defer gz.Close()

	limited := &io.LimitedReader{R: gz, N: maxUpdateBytes + 1}
	tr := tar.NewReader(limited)
	targetDir := filepath.Dir(targetExePath)
	var found bool
	var tmpPath string

	for {
		hdr, err := tr.Next()
		if errors.Is(err, io.EOF) {
			break
		}
		if err != nil {
			return fmt.Errorf("读取 tar 失败: %w", err)
		}
		if hdr.Size > maxUpdateBytes {
			return errors.New("tar entry exceeds 256 MiB")
		}
		if hdr.Typeflag != tar.TypeReg {
			continue
		}
		if filepath.Base(hdr.Name) != binaryName {
			continue
		}
		tmpFile, err := os.CreateTemp(targetDir, binaryName+".update-*")
		if err != nil {
			return fmt.Errorf("创建同目录临时文件失败: %w", err)
		}
		tmpPath = tmpFile.Name()
		if _, err := io.Copy(tmpFile, tr); err != nil {
			tmpFile.Close()
			_ = os.Remove(tmpPath)
			return err
		}
		if err := tmpFile.Sync(); err != nil {
			tmpFile.Close()
			_ = os.Remove(tmpPath)
			return err
		}
		if err := tmpFile.Close(); err != nil {
			_ = os.Remove(tmpPath)
			return err
		}
		if err := os.Chmod(tmpPath, 0o755); err != nil {
			_ = os.Remove(tmpPath)
			return err
		}
		found = true
		break
	}
	if !found {
		return fmt.Errorf("更新包中未找到二进制文件 %s", binaryName)
	}
	if _, err := io.Copy(io.Discard, limited); err != nil || limited.N == 0 {
		_ = os.Remove(tmpPath)
		return errors.New("invalid or oversized decompressed update")
	}
	if err := os.Rename(tmpPath, targetExePath); err != nil {
		_ = os.Remove(tmpPath)
		return fmt.Errorf("原子替换失败: %w", err)
	}
	return nil
}
