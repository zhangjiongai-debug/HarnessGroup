//! Deliver selected files before PreparedWorkspace drops. Never copy a Git
//! checkout, the skill directory, credential helpers, or a previous download.
use crate::workspace::PreparedWorkspace;
use futures_util::TryStreamExt;
use harness_proto::harness::v1::{content_block, ArtifactMeta, ChatMessage, FileChangeDiff};
use harness_tools::artifacts::{ArtifactClient, Receipt};
use rustix::fs::{open, openat, Mode, OFlags};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::File,
    io,
    os::unix::fs::MetadataExt,
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
};
use tokio_util::{io::ReaderStream, sync::CancellationToken};
use uuid::Uuid;

const MAX_FILES: usize = 512;

fn eligible(path: &Path) -> bool {
    path.components().all(|c| {
        let Component::Normal(name) = c else {
            return false;
        };
        let Some(name) = name.to_str() else {
            return false;
        };
        let name = name.to_ascii_lowercase();
        !name.starts_with('.')
            && !name.contains(['\\', '\n', '\r'])
            && !matches!(
                name.as_str(),
                "id_rsa" | "id_ed25519" | "credentials" | "credentials.json" | "node_modules"
            )
            && ![".key", ".pem", ".p12", ".pfx"]
                .iter()
                .any(|suffix| name.ends_with(suffix))
    })
}

fn collect(root: &Path, dir: &Path, paths: &mut BTreeSet<PathBuf>) -> io::Result<()> {
    if paths.len() > MAX_FILES {
        return Ok(());
    }
    let full = root.join(dir);
    match full.symlink_metadata() {
        Ok(m) if !m.is_dir() => return Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
        _ => {}
    }
    for entry in std::fs::read_dir(full)? {
        let entry = entry?;
        let path = dir.join(entry.file_name());
        if !eligible(&path) {
            continue;
        }
        let kind = entry.file_type()?;
        if kind.is_dir() {
            collect(root, &path, paths)?;
        } else if kind.is_file() {
            paths.insert(path);
            if paths.len() > MAX_FILES {
                break;
            }
        }
    }
    Ok(())
}

// Reopen from a directory descriptor without following links in any component.
// Do not block on FIFOs or upload hard links, even after a concurrent rename.
fn open_file(root: &Path, path: &Path) -> io::Result<Option<File>> {
    if !eligible(path) {
        return Ok(None);
    }
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
    let mut fd = open(root, flags | OFlags::DIRECTORY, Mode::empty())?;
    let mut parts = path.iter().peekable();
    while let Some(part) = parts.next() {
        let mode = if parts.peek().is_some() {
            flags | OFlags::DIRECTORY
        } else {
            flags
        };
        fd = match openat(&fd, part, mode, Mode::empty()) {
            Ok(fd) => fd,
            Err(rustix::io::Errno::NOENT | rustix::io::Errno::LOOP | rustix::io::Errno::NOTDIR) => {
                return Ok(None)
            }
            Err(e) => return Err(e.into()),
        };
    }
    let file = File::from(fd);
    let meta = file.metadata()?;
    Ok((meta.is_file() && meta.nlink() == 1).then_some(file))
}

async fn upload(
    client: &ArtifactClient,
    run: &str,
    name: &str,
    root: &Path,
    path: &Path,
    limit: i64,
) -> Result<ArtifactMeta, Box<dyn std::error::Error + Send + Sync>> {
    // The same immutable ID is reused when a response is lost. Reopen
    // through the confined path on retry, never reuse a partially read body.
    let id = client
        .spill_id(&root.join(path))
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let mut retry = true;
    loop {
        let file = open_file(root, path)?.ok_or("文件已移除或不再符合交付条件")?;
        let len = file.metadata()?.len();
        if len > limit as u64 {
            return Err(format!("产物超过上限 {limit} 字节").into());
        }
        let hash = Arc::new(Mutex::new(Sha256::new()));
        let sink = hash.clone();
        let stream = ReaderStream::with_capacity(tokio::fs::File::from_std(file), 128 * 1024)
            .inspect_ok(move |chunk| sink.lock().unwrap_or_else(|e| e.into_inner()).update(chunk));
        let response = client
            .with_auth(
                client
                    .http
                    .put(format!("{}/{id}", client.base))
                    .query(&[("run_id", run), ("filename", name)])
                    .header("Content-Length", len)
                    .body(reqwest::Body::wrap_stream(stream)),
            )
            .send()
            .await;
        let response = match response {
            Ok(r) if r.status() == reqwest::StatusCode::PAYLOAD_TOO_LARGE => {
                return Err(format!("产物超过上限 {limit} 字节").into());
            }
            Ok(r) if !retry || !r.status().is_server_error() => r.error_for_status()?,
            Err(e) if !retry => return Err(e.into()),
            _ => {
                retry = false;
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                continue;
            }
        };
        if response
            .headers()
            .get("X-Harness-Artifact-Commit")
            .is_none_or(|v| v != "v1")
        {
            return Err("控制端不支持产物关联，请升级控制端".into());
        }
        let receipt: Receipt = match response.json().await {
            Ok(r) => r,
            Err(_) if retry => {
                retry = false;
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        let digest = hash
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .finalize();
        if receipt.id != id
            || receipt.run_id != run
            || receipt.filename != name
            || receipt.size_bytes != len as i64
            || receipt.sha256 != format!("{digest:x}")
            || receipt.expires_at_unix_ms <= 0
            || receipt.download_url != format!("/api/v1/artifacts/{id}")
        {
            return Err("控制端上传回执校验失败".into());
        }
        // Best-effort local mirror so native clients can pull artifacts directly via QUIC
        // without bouncing large payloads through the Control Plane.
        let root_copy = root.to_path_buf();
        let path_copy = path.to_path_buf();
        let id_copy = id.clone();
        let _ = tokio::task::spawn_blocking(move || {
            mirror_to_local_cache(&id_copy, &root_copy, &path_copy);
        })
        .await;
        return Ok(receipt.into());
    }
}

pub fn default_artifact_cache_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    PathBuf::from(home).join(".harness").join("artifact-cache")
}

const ARTIFACT_CACHE_MAX_AGE: std::time::Duration = std::time::Duration::from_secs(24 * 3600);
const ARTIFACT_CACHE_TMP_MAX_AGE: std::time::Duration = std::time::Duration::from_secs(3600);
const ARTIFACT_CACHE_MAX_BYTES: u64 = 1024 * 1024 * 1024; // 1 GiB

fn mirror_to_local_cache(id: &str, root: &Path, path: &Path) {
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return;
    }
    let cache_dir = default_artifact_cache_dir();
    if std::fs::create_dir_all(&cache_dir).is_err() {
        return;
    }
    let Ok(Some(mut src)) = open_file(root, path) else {
        return;
    };
    let tmp = cache_dir.join(format!(".{id}.tmp"));
    let dst = cache_dir.join(id);
    if let Ok(mut out) = File::create(&tmp) {
        if io::copy(&mut src, &mut out).is_ok() {
            let _ = std::fs::rename(&tmp, &dst);
        } else {
            let _ = std::fs::remove_file(&tmp);
        }
    }
    prune_local_cache(&cache_dir, ARTIFACT_CACHE_MAX_AGE, ARTIFACT_CACHE_MAX_BYTES);
}

fn prune_local_cache(cache_dir: &Path, max_age: std::time::Duration, max_total_bytes: u64) {
    let Ok(entries) = std::fs::read_dir(cache_dir) else {
        return;
    };
    let now = std::time::SystemTime::now();
    let mut kept: Vec<(PathBuf, std::time::SystemTime, u64)> = Vec::new();
    let mut total_bytes: u64 = 0;

    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let mtime = meta.modified().unwrap_or(std::time::UNIX_EPOCH);
        let age = now.duration_since(mtime).unwrap_or_default();
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str.starts_with('.') && name_str.ends_with(".tmp") {
            if age >= ARTIFACT_CACHE_TMP_MAX_AGE {
                let _ = std::fs::remove_file(&path);
            }
            continue;
        }
        if age > max_age {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        let size = meta.len();
        total_bytes = total_bytes.saturating_add(size);
        kept.push((path, mtime, size));
    }

    if total_bytes > max_total_bytes {
        kept.sort_by_key(|(_, mtime, _)| *mtime);
        for (path, _, size) in kept {
            if total_bytes <= max_total_bytes {
                break;
            }
            if std::fs::remove_file(&path).is_ok() {
                total_bytes = total_bytes.saturating_sub(size);
            }
        }
    }
}

pub async fn deliver(
    ws: &PreparedWorkspace,
    changes: &[FileChangeDiff],
    client: Option<&ArtifactClient>,
    run: &str,
    limit: i64,
    cancel: &CancellationToken,
) -> (Vec<ArtifactMeta>, Option<String>) {
    let limit = if limit > 0 {
        limit.min(2 << 30)
    } else {
        512 << 20
    };
    let mut receipts = Vec::new();
    let mut errors = Vec::new();
    for (root, dir) in [
        (&ws.runtime_dir, "tool-results"),
        (&ws.workspace_dir, "outputs"),
    ] {
        let mut paths = BTreeSet::new();
        if dir == "outputs" {
            if !ws.is_scratch() {
                continue;
            }
            paths.extend(
                changes
                    .iter()
                    .filter(|d| d.tool_name != "bash")
                    .map(|d| PathBuf::from(&d.path))
                    .filter(|p| eligible(p)),
            );
        }
        if let Err(e) = collect(root, Path::new(dir), &mut paths) {
            errors.push(format!("{dir}: {e}"))
        }
        for path in paths {
            if receipts.len() + errors.len() >= MAX_FILES {
                errors.push(format!("单次运行最多交付 {MAX_FILES} 个文件"));
                break;
            }
            let name = path.to_string_lossy();
            match open_file(root, &path) {
                Ok(Some(_)) => {}
                Ok(None) => continue,
                Err(e) => {
                    errors.push(format!("{name}: {e}"));
                    continue;
                }
            };
            let Some(client) = client else {
                return (receipts, Some("产物服务未配置".into()));
            };
            let result = tokio::select! {
                biased;
                _ = cancel.cancelled() => return (receipts,Some("任务取消，未完成的产物上传已停止".into())),
                result = upload(client, run, &name, root, &path, limit) => result,
            };
            match result {
                Ok(m) => receipts.push(m),
                Err(e) => errors.push(format!("{name}: {e}")),
            }
        }
    }
    let failure = (!errors.is_empty()).then(|| {
        format!(
            "产物交付失败（{} 项）：{}",
            errors.len(),
            errors
                .iter()
                .take(3)
                .cloned()
                .collect::<Vec<_>>()
                .join("；")
        )
    });
    (receipts, failure)
}

// The live preview points at a local file during execution. Persist an
// addressable reference instead, without rewriting user or assistant text.
pub fn link_logs(messages: &mut [ChatMessage], runtime: &Path, receipts: &[ArtifactMeta]) {
    let logs: std::collections::HashMap<_, _> = receipts
        .iter()
        .filter(|m| m.filename.starts_with("tool-results/"))
        .map(|m| (runtime.join(&m.filename), &m.id))
        .collect();
    if logs.is_empty() {
        return;
    }
    for msg in messages {
        for block in &mut msg.blocks {
            let text = match block.kind.as_mut() {
                Some(content_block::Kind::ToolResult(r)) => &mut r.content,
                Some(content_block::Kind::Text(t)) if msg.synthetic => t,
                _ => continue,
            };
            if !text.contains("<persisted-output>") {
                continue;
            }
            let mut result = String::new();
            for line in text.split_inclusive('\n') {
                if let Some(id) = line
                    .strip_prefix("Full output: ")
                    .and_then(|p| logs.get(Path::new(p.trim_end())))
                {
                    result.push_str(&format!("Full output: artifact://{id}\n"));
                } else {
                    result.push_str(line)
                }
            }
            *text = result;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn only_link_delivered_logs() {
        use harness_proto::harness::v1::{ContentBlock, ToolResult};
        let text = "<persisted-output>\nFull output: /rt/tool-results/x.txt\nPreview:\nhello";
        let mut messages = [ChatMessage {
            blocks: vec![
                ContentBlock {
                    kind: Some(content_block::Kind::Text(text.into())),
                },
                ContentBlock {
                    kind: Some(content_block::Kind::ToolResult(ToolResult {
                        content: text.into(),
                        ..Default::default()
                    })),
                },
            ],
            ..Default::default()
        }];
        let original = messages.clone();
        link_logs(&mut messages, Path::new("/rt"), &[]);
        assert_eq!(messages, original);
        link_logs(
            &mut messages,
            Path::new("/rt"),
            &[ArtifactMeta {
                id: "abc".into(),
                filename: "tool-results/x.txt".into(),
                ..Default::default()
            }],
        );
        assert_eq!(messages[0].blocks[0], original[0].blocks[0]);
        assert!(
            matches!(&messages[0].blocks[1].kind,Some(content_block::Kind::ToolResult(r)) if r.content==text.replace("/rt/tool-results/x.txt","artifact://abc"))
        );
    }

    #[tokio::test]
    async fn scratch_selection_and_quota() -> Result<(), Box<dyn std::error::Error>> {
        let run = Uuid::new_v4().to_string();
        let ws = PreparedWorkspace::materialize(&run, None, &[]).await?;
        let client = ArtifactClient::new("http://127.0.0.1:0".into(), "session".into(), String::new())?;
        std::fs::write(ws.workspace_dir.join("report.txt"), "report")?;
        // An arbitrary scratch file outside outputs/ is not selected.
        assert_eq!(
            deliver(&ws, &[], Some(&client), &run, 2, &CancellationToken::new()).await,
            (vec![], None)
        );
        let changes = [FileChangeDiff {
            path: "report.txt".into(),
            ..Default::default()
        }];
        let (files, error) = deliver(
            &ws,
            &changes,
            Some(&client),
            &run,
            2,
            &CancellationToken::new(),
        )
        .await;
        assert!(files.is_empty());
        assert!(error.is_some_and(|e| e.contains("report.txt") && e.contains("超过上限")));
        Ok(())
    }

    #[tokio::test]
    async fn cancellation_aborts_stalled_upload() -> Result<(), Box<dyn std::error::Error>> {
        let run = Uuid::new_v4().to_string();
        let ws = PreparedWorkspace::materialize(&run, None, &[]).await?;
        std::fs::create_dir(ws.workspace_dir.join("outputs"))?;
        std::fs::write(ws.workspace_dir.join("outputs/file"), "test")?;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let client = ArtifactClient::new(
            format!("http://{}", listener.local_addr()?),
            "session".into(),
            String::new(),
        )?;
        let cancel = CancellationToken::new();
        let transfer = deliver(&ws, &[], Some(&client), &run, 100, &cancel);
        tokio::pin!(transfer);
        let _connection = tokio::select! {
            connection=listener.accept()=>connection?,
            _=&mut transfer=>return Err("upload ended before connection".into()),
            _=tokio::time::sleep(std::time::Duration::from_secs(3))=>return Err("no connection".into()),
        };
        cancel.cancel();
        let (files, err) =
            tokio::time::timeout(std::time::Duration::from_secs(1), transfer).await?;
        assert!(files.is_empty() && err.is_some_and(|e| e.contains("任务取消")));
        Ok(())
    }

    #[test]
    fn selection_is_confined() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path().join("outputs");
        std::fs::create_dir(&dir)?;
        std::fs::write(dir.join("ok"), "ok")?;
        std::fs::write(dir.join(".env"), "private")?;
        std::fs::write(dir.join("test.pem"), "private")?;
        let outside = tempfile::tempdir()?;
        std::fs::write(outside.path().join("secret"), "private")?;
        symlink(outside.path(), dir.join("escape"))?;
        symlink(outside.path().join("secret"), dir.join("link"))?;
        let mut paths = BTreeSet::new();
        collect(root.path(), Path::new("outputs"), &mut paths)?;
        assert_eq!(paths, BTreeSet::from([PathBuf::from("outputs/ok")]));
        std::fs::hard_link(outside.path().join("secret"), dir.join("hard"))?;
        for p in [
            "outputs/escape/secret",
            "outputs/link",
            "outputs/hard",
            "../secret",
            "/etc/passwd",
            "outputs/.env",
        ] {
            assert!(open_file(root.path(), Path::new(p))?.is_none())
        }
        assert!(open_file(root.path(), Path::new("outputs/ok"))?.is_some());
        Ok(())
    }

    #[test]
    fn prune_local_cache_enforces_ttl_and_size_cap() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let cache = dir.path();
        std::fs::write(cache.join("a"), vec![b'a'; 60])?;
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(cache.join("b"), vec![b'b'; 60])?;
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(cache.join("c"), vec![b'c'; 60])?;

        // Enforce 120-byte cap: oldest entry ("a") should be evicted.
        prune_local_cache(cache, std::time::Duration::from_secs(3600), 120);
        assert!(!cache.join("a").exists());
        assert!(cache.join("b").exists());
        assert!(cache.join("c").exists());

        // Enforce short TTL: all remaining entries should be evicted.
        std::thread::sleep(std::time::Duration::from_millis(20));
        prune_local_cache(cache, std::time::Duration::from_millis(5), 1024);
        assert!(!cache.join("b").exists());
        assert!(!cache.join("c").exists());
        Ok(())
    }
}
