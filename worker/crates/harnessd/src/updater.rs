use std::cmp::Ordering;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail, Context, Result};
use flate2::read::GzDecoder;
use futures_util::StreamExt;
use harness_proto::harness::v1::{UpdatePhase, UpdateStatus};
use serde::Deserialize;
use sha2::{Digest, Sha256};

pub const DEFAULT_GITHUB_REPO: &str = "zhangjiongai-debug/HarnessGroup";
pub const DEFAULT_GITHUB_API_BASE: &str = "https://api.github.com";

pub const BUILD_VERSION: &str = env!("HARNESS_VERSION");
pub const BUILD_COMMIT: &str = env!("HARNESS_COMMIT");

#[derive(Debug, Clone)]
pub struct UpdateConfig {
    pub repo: String,
    pub api_base: String,
    pub current_version: String,
    pub commit: String,
    pub platform: String,
    pub exe_path: PathBuf,
}

impl UpdateConfig {
    pub fn from_env() -> Result<Self> {
        let repo = std::env::var("HARNESS_UPDATE_REPO")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_GITHUB_REPO.to_string());
        let api_base = std::env::var("HARNESS_UPDATE_API_BASE")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| DEFAULT_GITHUB_API_BASE.to_string())
            .trim_end_matches('/')
            .to_string();
        let raw_exe = std::env::current_exe().context("resolve current_exe")?;
        let exe_path = std::fs::canonicalize(&raw_exe).unwrap_or(raw_exe);

        Ok(Self {
            repo,
            api_base,
            current_version: BUILD_VERSION.to_string(),
            commit: BUILD_COMMIT.to_string(),
            platform: current_platform(),
            exe_path,
        })
    }
}

#[derive(Debug, Deserialize)]
struct GhReleaseAsset {
    name: String,
    #[serde(default)]
    size: i64,
    browser_download_url: String,
}

#[derive(Debug, Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhReleaseAsset>,
}

#[derive(Debug, Deserialize)]
struct PlatformAsset {
    asset_name: String,
    sha256: String,
    #[serde(default)]
    size: i64,
}

#[derive(Debug, Deserialize)]
struct ReleaseManifest {
    version: String,
    #[serde(default)]
    commit: String,
    #[serde(default)]
    assets: HashMap<String, PlatformAsset>,
}

pub fn normalize_platform(os: &str, arch: &str) -> String {
    let os_lower = os.trim().to_ascii_lowercase();
    let o = match os_lower.as_str() {
        "macos" | "darwin" => "darwin",
        "linux" => "linux",
        other => other,
    };
    let arch_lower = arch.trim().to_ascii_lowercase();
    let a = match arch_lower.as_str() {
        "aarch64" | "arm64" => "arm64",
        "x86_64" | "amd64" => "amd64",
        other => other,
    };
    format!("{o}-{a}")
}

pub fn current_platform() -> String {
    normalize_platform(std::env::consts::OS, std::env::consts::ARCH)
}

pub fn normalize_version(raw: &str) -> String {
    let mut s = raw.trim();
    for prefix in ["worker-v", "control-v", "macos-ui-v", "macos-v", "ui-v", "v", "V"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest;
            break;
        }
    }
    s.to_string()
}

/// Numeric core plus optional prerelease suffix; build metadata (`+...`) is ignored.
fn parse_version_parts(raw: &str) -> Option<(Vec<u64>, Option<String>)> {
    let clean = normalize_version(raw);
    let clean = clean.split('+').next().unwrap_or("");
    let (core, pre) = match clean.split_once('-') {
        Some((c, p)) => {
            if p.is_empty() {
                return None;
            }
            (c, Some(p.to_string()))
        }
        None => (clean, None),
    };
    if core.is_empty() {
        return None;
    }
    let mut parts = Vec::new();
    for seg in core.split('.') {
        if seg.is_empty() || !seg.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        parts.push(seg.parse::<u64>().ok()?);
    }
    Some((parts, pre))
}

pub fn is_valid_version(raw: &str) -> bool {
    parse_version_parts(raw).is_some()
}

fn compare_pre(a: &str, b: &str) -> Ordering {
    let xa: Vec<&str> = a.split('.').collect();
    let xb: Vec<&str> = b.split('.').collect();
    for i in 0..xa.len().min(xb.len()) {
        let (x, y) = (xa[i], xb[i]);
        let xn = if !x.is_empty() && x.bytes().all(|c| c.is_ascii_digit()) { x.parse::<u64>().ok() } else { None };
        let yn = if !y.is_empty() && y.bytes().all(|c| c.is_ascii_digit()) { y.parse::<u64>().ok() } else { None };
        let ord = match (xn, yn) {
            (Some(l), Some(r)) => l.cmp(&r),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => x.cmp(y),
        };
        if ord != Ordering::Equal {
            return ord;
        }
    }
    xa.len().cmp(&xb.len())
}

/// Same rules as the control plane's CompareVersions: integer comparison per numeric
/// segment (0.1.10 > 0.1.9), missing segments count as 0, a prerelease ranks below its
/// release, and unparseable versions ("dev", "") sort below every parseable version.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    match (parse_version_parts(a), parse_version_parts(b)) {
        (None, None) => return Ordering::Equal,
        (None, Some(_)) => return Ordering::Less,
        (Some(_), None) => return Ordering::Greater,
        (Some((pa, pre_a)), Some((pb, pre_b))) => {
            let n = pa.len().max(pb.len());
            for i in 0..n {
                let va = pa.get(i).copied().unwrap_or(0);
                let vb = pb.get(i).copied().unwrap_or(0);
                match va.cmp(&vb) {
                    Ordering::Equal => continue,
                    ord => return ord,
                }
            }
            match (pre_a, pre_b) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Greater,
                (Some(_), None) => Ordering::Less,
                (Some(x), Some(y)) => compare_pre(&x, &y),
            }
        }
    }
}

/// Extracts the rel="next" URL from a GitHub Link header.
fn next_page_url(link: &str) -> Option<String> {
    for part in link.split(',') {
        let segs: Vec<&str> = part.split(';').map(|s| s.trim()).collect();
        if segs.len() < 2 {
            continue;
        }
        let url_part = segs[0];
        if !(url_part.starts_with('<') && url_part.ends_with('>')) {
            continue;
        }
        if segs[1..].iter().any(|p| *p == r#"rel="next""# || *p == "rel=next") {
            return Some(url_part[1..url_part.len() - 1].to_string());
        }
    }
    None
}

pub fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

pub fn make_status(
    cfg: &UpdateConfig,
    phase: UpdatePhase,
    target_version: &str,
    downloaded: i64,
    total: i64,
    progress_percent: f64,
    message: impl Into<String>,
    error: impl Into<String>,
) -> UpdateStatus {
    UpdateStatus {
        phase: phase as i32,
        current_version: cfg.current_version.clone(),
        target_version: target_version.to_string(),
        latest_version: target_version.to_string(),
        platform: cfg.platform.clone(),
        downloaded_bytes: downloaded,
        total_bytes: total,
        progress_percent,
        message: message.into(),
        error: error.into(),
        updated_at_unix_ms: now_unix_ms(),
        commit: cfg.commit.clone(),
    }
}

pub async fn perform_worker_update<F>(
    cfg: &UpdateConfig,
    target_version: &str,
    mut on_status: F,
) -> Result<String>
where
    F: FnMut(UpdateStatus),
{
    let want_ver = normalize_version(target_version);
    on_status(make_status(
        cfg,
        UpdatePhase::Downloading,
        &want_ver,
        0,
        0,
        0.0,
        "正在查询工作端发行包…",
        "",
    ));

    let client = reqwest::Client::builder()
        .user_agent("HarnessGroup-Worker-Updater/1.0")
        .timeout(Duration::from_secs(600))
        .build()
        .context("build http client")?;

    // Follow every page: GitHub orders /releases by tagged-commit created_at, not version,
    // and the repo publishes three tracks, so the wanted worker-v* release may be on any page.
    let mut next_url = Some(format!("{}/repos/{}/releases?per_page=100", cfg.api_base, cfg.repo));
    let mut releases: Vec<GhRelease> = Vec::new();
    let mut pages = 0;
    while let Some(releases_url) = next_url.take() {
        if pages >= 20 {
            break;
        }
        pages += 1;
        let rel_resp = client
            .get(&releases_url)
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .send()
            .await
            .context("fetch github releases")?;
        if !rel_resp.status().is_success() {
            bail!("查询 GitHub Releases 失败 (HTTP {})", rel_resp.status());
        }
        next_url = rel_resp
            .headers()
            .get("link")
            .and_then(|v| v.to_str().ok())
            .and_then(next_page_url);
        let rel_bytes = rel_resp.bytes().await.context("read releases response")?;
        let page: Vec<GhRelease> = serde_json::from_slice(&rel_bytes)
            .or_else(|_| serde_json::from_slice::<GhRelease>(&rel_bytes).map(|r| vec![r]))
            .context("parse releases json")?;
        releases.extend(page);
    }

    let manifest_name = "HarnessGroup-worker-manifest.json";
    let mut chosen: Option<(&GhRelease, String)> = None;
    for rel in &releases {
        if rel.draft {
            continue;
        }
        if !rel.tag_name.starts_with("worker-v") || !is_valid_version(&rel.tag_name) {
            continue;
        }
        let Some(m_asset) = rel.assets.iter().find(|a| a.name == manifest_name) else {
            continue;
        };
        if !want_ver.is_empty() {
            // Explicit target chosen by the control plane: match it exactly.
            if normalize_version(&rel.tag_name) != want_ver {
                continue;
            }
            chosen = Some((rel, m_asset.browser_download_url.clone()));
            break;
        }
        // No target given: pick the highest stable version, never simply the first listed.
        if rel.prerelease || normalize_version(&rel.tag_name).contains('-') {
            continue;
        }
        let better = match chosen {
            None => true,
            Some((cur, _)) => compare_versions(&rel.tag_name, &cur.tag_name) == Ordering::Greater,
        };
        if better {
            chosen = Some((rel, m_asset.browser_download_url.clone()));
        }
    }
    let (release, manifest_url) =
        chosen.ok_or_else(|| anyhow!("未找到可用的工作端发行版本 (worker-v*)"))?;

    let manifest_resp = client
        .get(&manifest_url)
        .send()
        .await
        .context("fetch worker manifest")?;
    if !manifest_resp.status().is_success() {
        bail!("下载工作端清单失败 (HTTP {})", manifest_resp.status());
    }
    let manifest: ReleaseManifest = manifest_resp
        .json()
        .await
        .context("parse worker manifest json")?;

    // The tag is the release identity; only trust the manifest version if it agrees with the tag.
    let tag_ver = normalize_version(&release.tag_name);
    let manifest_ver = normalize_version(&manifest.version);
    let resolved_ver = if is_valid_version(&manifest_ver)
        && compare_versions(&manifest_ver, &tag_ver) == Ordering::Equal
    {
        manifest_ver
    } else {
        tag_ver
    };

    let asset_meta = manifest.assets.get(&cfg.platform).ok_or_else(|| {
        anyhow!(
            "发行版 v{} 不包含当前平台 {} 的工作端构建产物",
            resolved_ver,
            cfg.platform
        )
    })?;
    let expected_sha = asset_meta.sha256.trim().to_ascii_lowercase();
    if expected_sha.is_empty() {
        bail!("发行清单缺少 SHA256 校验值，已中止更新");
    }

    let gh_asset = release
        .assets
        .iter()
        .find(|a| a.name == asset_meta.asset_name)
        .ok_or_else(|| anyhow!("发行版缺少资源 {}", asset_meta.asset_name))?;

    let expected_total = if asset_meta.size > 0 {
        asset_meta.size
    } else {
        gh_asset.size
    };

    on_status(make_status(
        cfg,
        UpdatePhase::Downloading,
        &resolved_ver,
        0,
        expected_total,
        0.0,
        format!("正在下载工作端 v{resolved_ver}…"),
        "",
    ));

    let dl_resp = client
        .get(&gh_asset.browser_download_url)
        .send()
        .await
        .context("download worker archive")?;
    if !dl_resp.status().is_success() {
        bail!("下载工作端更新包失败 (HTTP {})", dl_resp.status());
    }
    let total_bytes = if expected_total > 0 {
        expected_total
    } else {
        dl_resp.content_length().unwrap_or(0) as i64
    };

    let tmp_dir = tempfile::tempdir().context("create temp dir")?;
    let archive_path = tmp_dir.path().join(&asset_meta.asset_name);
    let mut out_file = std::fs::File::create(&archive_path).context("create archive file")?;
    let mut hasher = Sha256::new();
    let mut downloaded: i64 = 0;
    let mut last_report = Instant::now();

    let mut stream = dl_resp.bytes_stream();
    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res.context("read download chunk")?;
        out_file.write_all(&chunk).context("write archive chunk")?;
        hasher.update(&chunk);
        downloaded += chunk.len() as i64;

        if last_report.elapsed() >= Duration::from_millis(150) {
            last_report = Instant::now();
            let pct = if total_bytes > 0 {
                ((downloaded as f64) * 100.0 / (total_bytes as f64)).min(100.0)
            } else {
                0.0
            };
            on_status(make_status(
                cfg,
                UpdatePhase::Downloading,
                &resolved_ver,
                downloaded,
                total_bytes,
                pct,
                format!("正在下载工作端 v{resolved_ver} ({pct:.0}%)…"),
                "",
            ));
        }
    }
    out_file.sync_all().context("sync archive")?;
    drop(out_file);

    on_status(make_status(
        cfg,
        UpdatePhase::Updating,
        &resolved_ver,
        downloaded,
        total_bytes.max(downloaded),
        100.0,
        "正在校验 SHA256 与解压替换…",
        "",
    ));

    let actual_sha = hex::encode(hasher.finalize());
    if actual_sha != expected_sha {
        bail!("SHA256 校验失败: 期望 {expected_sha}, 实际 {actual_sha}");
    }

    extract_and_replace_binary(&archive_path, "harnessd", &cfg.exe_path)?;
    Ok(resolved_ver)
}

fn extract_and_replace_binary(
    archive_path: &Path,
    binary_name: &str,
    target_exe: &Path,
) -> Result<()> {
    let target_dir = target_exe
        .parent()
        .ok_or_else(|| anyhow!("无法定位可执行文件所在目录"))?;

    let file = std::fs::File::open(archive_path).context("open downloaded archive")?;
    let gz = GzDecoder::new(file);
    let mut archive = tar::Archive::new(gz);

    let mut replaced = false;
    for entry_res in archive.entries().context("read tar entries")? {
        let mut entry = entry_res.context("read tar entry")?;
        let entry_path = entry.path().context("read tar entry path")?;
        let fname = entry_path.file_name().and_then(|s| s.to_str());
        if fname != Some(binary_name) {
            continue;
        }

        let mut tmp = tempfile::Builder::new()
            .prefix("harnessd.update-")
            .tempfile_in(target_dir)
            .context("create same-dir temp binary")?;
        std::io::copy(&mut entry, &mut tmp).context("extract binary")?;
        tmp.as_file().sync_all().context("sync extracted binary")?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let perms = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(tmp.path(), perms).context("chmod 0755")?;
        }

        tmp.persist(target_exe)
            .map_err(|e| anyhow!("原子替换二进制失败: {}", e.error))?;
        replaced = true;
        break;
    }

    if !replaced {
        bail!("更新包中未找到二进制文件 {binary_name}");
    }
    Ok(())
}

#[cfg(unix)]
pub fn exec_self(exe_path: &Path) -> Result<()> {
    use std::os::unix::process::CommandExt;
    let err = std::process::Command::new(exe_path)
        .args(std::env::args_os().skip(1))
        .exec();
    Err(anyhow!("exec self failed: {err}"))
}

#[cfg(not(unix))]
pub fn exec_self(exe_path: &Path) -> Result<()> {
    std::process::Command::new(exe_path)
        .args(std::env::args_os().skip(1))
        .spawn()
        .context("spawn updated worker")?;
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    fn make_tar_gz(name: &str, payload: &[u8]) -> (Vec<u8>, String) {
        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        {
            let mut tar_builder = tar::Builder::new(&mut gz);
            let mut header = tar::Header::new_gnu();
            header.set_size(payload.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            tar_builder
                .append_data(&mut header, name, payload)
                .expect("append tar entry");
            tar_builder.finish().expect("finish tar");
        }
        let bytes = gz.finish().expect("finish gzip");
        let sha = hex::encode(Sha256::digest(&bytes));
        (bytes, sha)
    }

    async fn spawn_mock_server(routes: HashMap<String, Vec<u8>>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("local_addr");
        let base = format!("http://{addr}");
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                let routes = routes.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let Ok(n) = sock.read(&mut buf).await else {
                        return;
                    };
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/");
                    if let Some(body) = routes.get(path) {
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = sock.write_all(head.as_bytes()).await;
                        let _ = sock.write_all(body).await;
                    } else {
                        let _ = sock
                            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                            .await;
                    }
                });
            }
        });
        base
    }

    #[test]
    fn test_platform_and_version_helpers() {
        assert_eq!(normalize_platform("macos", "aarch64"), "darwin-arm64");
        assert_eq!(normalize_platform("linux", "x86_64"), "linux-amd64");
        assert_eq!(compare_versions("0.1.9", "0.1.8"), Ordering::Greater);
        assert_eq!(compare_versions("0.1.10", "0.1.9"), Ordering::Greater);
        assert_eq!(compare_versions("0.1.0", "0.1.0-dev"), Ordering::Greater);
    }

    #[tokio::test]
    async fn test_worker_update_success_and_atomic_replace() {
        let new_bin = b"#!/bin/sh\necho worker-0.1.9\n";
        let (archive, sha) = make_tar_gz("harnessd", new_bin);

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        drop(listener);
        let _ = addr;

        // Build routes dynamically with a two-step server using a shared port.
        let srv_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let srv_addr = srv_listener.local_addr().expect("addr");
        let base = format!("http://{srv_addr}");

        let releases_json = serde_json::json!([
            {
                "tag_name": "control-v0.1.99",
                "draft": false,
                "assets": []
            },
            {
                "tag_name": "worker-v0.1.9",
                "draft": false,
                "assets": [
                    {
                        "name": "HarnessGroup-worker-manifest.json",
                        "size": 128,
                        "browser_download_url": format!("{base}/manifest.json")
                    },
                    {
                        "name": "HarnessGroup-worker-darwin-arm64.tar.gz",
                        "size": archive.len(),
                        "browser_download_url": format!("{base}/worker.tar.gz")
                    }
                ]
            }
        ])
        .to_string()
        .into_bytes();

        let manifest_json = serde_json::json!({
            "component": "worker",
            "version": "0.1.9",
            "commit": "abc1234",
            "assets": {
                "darwin-arm64": {
                    "asset_name": "HarnessGroup-worker-darwin-arm64.tar.gz",
                    "sha256": sha,
                    "size": archive.len()
                }
            }
        })
        .to_string()
        .into_bytes();

        let mut routes = HashMap::new();
        routes.insert("/repos/test/repo/releases?per_page=100".to_string(), releases_json);
        routes.insert("/manifest.json".to_string(), manifest_json);
        routes.insert("/worker.tar.gz".to_string(), archive);

        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = srv_listener.accept().await else {
                    break;
                };
                let routes = routes.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let Ok(n) = sock.read(&mut buf).await else { return; };
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("/");
                    if let Some(body) = routes.get(path) {
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = sock.write_all(head.as_bytes()).await;
                        let _ = sock.write_all(body).await;
                    } else {
                        let _ = sock.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await;
                    }
                });
            }
        });

        let tmp = tempfile::tempdir().expect("tempdir");
        let exe_path = tmp.path().join("harnessd");
        std::fs::write(&exe_path, b"old-worker").expect("write old");

        let cfg = UpdateConfig {
            repo: "test/repo".to_string(),
            api_base: base,
            current_version: "0.1.8".to_string(),
            commit: "old".to_string(),
            platform: "darwin-arm64".to_string(),
            exe_path: exe_path.clone(),
        };

        let mut phases = Vec::new();
        let ver = perform_worker_update(&cfg, "", |st| phases.push(st.phase))
            .await
            .expect("update should succeed");
        assert_eq!(ver, "0.1.9");
        assert!(phases.contains(&(UpdatePhase::Downloading as i32)));
        assert!(phases.contains(&(UpdatePhase::Updating as i32)));
        let got = std::fs::read(&exe_path).expect("read new exe");
        assert_eq!(got, new_bin);
    }

    #[tokio::test]
    async fn test_worker_update_sha256_mismatch_preserves_binary() {
        let (archive, _) = make_tar_gz("harnessd", b"tampered");
        let srv_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let srv_addr = srv_listener.local_addr().expect("addr");
        let base = format!("http://{srv_addr}");

        let releases_json = serde_json::json!([
            {
                "tag_name": "worker-v0.1.9",
                "draft": false,
                "assets": [
                    {
                        "name": "HarnessGroup-worker-manifest.json",
                        "size": 128,
                        "browser_download_url": format!("{base}/manifest.json")
                    },
                    {
                        "name": "HarnessGroup-worker-linux-amd64.tar.gz",
                        "size": archive.len(),
                        "browser_download_url": format!("{base}/worker.tar.gz")
                    }
                ]
            }
        ])
        .to_string()
        .into_bytes();

        let manifest_json = serde_json::json!({
            "component": "worker",
            "version": "0.1.9",
            "assets": {
                "linux-amd64": {
                    "asset_name": "HarnessGroup-worker-linux-amd64.tar.gz",
                    "sha256": "0000000000000000000000000000000000000000000000000000000000000000",
                    "size": archive.len()
                }
            }
        })
        .to_string()
        .into_bytes();

        let mut routes = HashMap::new();
        routes.insert("/repos/test/repo/releases?per_page=100".to_string(), releases_json);
        routes.insert("/manifest.json".to_string(), manifest_json);
        routes.insert("/worker.tar.gz".to_string(), archive);

        let _unused = spawn_mock_server; // silence unused helper if any
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = srv_listener.accept().await else {
                    break;
                };
                let routes = routes.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let Ok(n) = sock.read(&mut buf).await else { return; };
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let path = req.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("/");
                    if let Some(body) = routes.get(path) {
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            body.len()
                        );
                        let _ = sock.write_all(head.as_bytes()).await;
                        let _ = sock.write_all(body).await;
                    }
                });
            }
        });

        let tmp = tempfile::tempdir().expect("tempdir");
        let exe_path = tmp.path().join("harnessd");
        std::fs::write(&exe_path, b"original-worker").expect("write old");

        let cfg = UpdateConfig {
            repo: "test/repo".to_string(),
            api_base: base,
            current_version: "0.1.8".to_string(),
            commit: "old".to_string(),
            platform: "linux-amd64".to_string(),
            exe_path: exe_path.clone(),
        };

        let err = perform_worker_update(&cfg, "", |_| {}).await;
        assert!(err.is_err());
        assert_eq!(std::fs::read(&exe_path).expect("read"), b"original-worker");
    }
}
