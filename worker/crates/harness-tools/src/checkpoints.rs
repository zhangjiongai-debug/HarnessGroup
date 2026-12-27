use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use harness_proto::harness::v1::{
    CheckpointBlob, CheckpointFileChange, CheckpointKind, CheckpointRecord, FileChangeDiff,
    FileSnapshot, SnapshotState,
};
use sha2::{Digest, Sha256};
use similar::{ChangeTag, TextDiff};
use uuid::Uuid;

pub const MAX_TRACKED_FILE_BYTES: u64 = 2 * 1024 * 1024;
pub const MAX_WORKSPACE_SCAN_FILES: usize = 2500;

pub const EXCLUDED_DIRECTORIES: &[&str] = &[
    ".git",
    ".build",
    "node_modules",
    "target",
    ".checkpoints",
    ".transcripts",
    ".task_outputs",
    ".memory",
    ".tasks",
    ".runtime",
    ".mailboxes",
    ".worktrees",
    "dist",
    "DerivedData",
    ".swiftpm",
    "__pycache__",
    ".venv",
    "venv",
    ".release",
    ".check",
];

fn marker(state: SnapshotState) -> FileSnapshot {
    FileSnapshot {
        state: state as i32,
        ..Default::default()
    }
}

fn change_kind(before: &Option<FileSnapshot>, after: &Option<FileSnapshot>) -> &'static str {
    if before
        .as_ref()
        .is_some_and(|s| s.state() == SnapshotState::Absent)
    {
        "created"
    } else if after
        .as_ref()
        .is_some_and(|s| s.state() == SnapshotState::Absent)
    {
        "deleted"
    } else {
        "modified"
    }
}

#[derive(Default)]
pub struct WorkspaceTree {
    files: BTreeMap<String, FileSnapshot>,
    unlisted: SnapshotState,
    skipped: i32,
}

impl WorkspaceTree {
    fn snapshot(&self, rel: &str) -> FileSnapshot {
        self.files
            .get(rel)
            .cloned()
            .unwrap_or_else(|| marker(self.unlisted))
    }
}

// No lexical rewriting: the exact path is also the key of the backup.
pub fn checked_workspace_path(root: &Path, raw: &str) -> Result<PathBuf, String> {
    let invalid = || format!("invalid workspace relative path {raw:?}");
    if raw.contains('\\')
        || raw.chars().any(char::is_control)
        || raw
            .split('/')
            .any(|c| matches!(c, "" | "." | "..") || c.eq_ignore_ascii_case(".git"))
        || raw.as_bytes().get(1) == Some(&b':')
        || Path::new(raw).is_absolute()
    {
        return Err(invalid());
    }
    let mut full = root.to_path_buf();
    for part in raw.split('/') {
        full.push(part);
        match std::fs::symlink_metadata(&full) {
            Ok(m) if m.file_type().is_symlink() => return Err(invalid()),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(invalid()),
            _ => {}
        }
    }
    Ok(PathBuf::from(raw))
}

#[derive(Debug, Clone)]
struct CachedHash {
    mtime_nanos: u128,
    size: u64,
    #[cfg(unix)]
    dev: u64,
    #[cfg(unix)]
    ino: u64,
    #[cfg(unix)]
    ctime_sec: i64,
    #[cfg(unix)]
    ctime_nsec: i64,
    snapshot: FileSnapshot,
}

#[derive(Debug, Default)]
struct TrackerState {
    checkpoints: Vec<CheckpointRecord>,
    blobs_needed: BTreeSet<String>,
    hash_cache: HashMap<PathBuf, CachedHash>,
    anchor_message_count: Option<i32>,
}

/// Content-addressed workspace checkpoint & file-change tracker for F01/F02/F03/F04.
#[derive(Clone)]
pub struct CheckpointTracker {
    workspace: PathBuf,
    blobs_dir: PathBuf,
    session_id: String,
    run_id: String,
    agent_name: String,
    enabled: bool,
    state: Arc<Mutex<TrackerState>>,
}

impl CheckpointTracker {
    pub fn new(
        workspace: PathBuf,
        runtime_dir: &Path,
        session_id: String,
        run_id: String,
        agent_name: String,
        enabled: bool,
    ) -> Self {
        let canonical_ws = workspace.canonicalize().unwrap_or(workspace);
        let blobs_dir = runtime_dir.join("checkpoint-blobs");
        Self {
            workspace: canonical_ws,
            blobs_dir,
            session_id,
            run_id,
            agent_name,
            enabled,
            state: Arc::new(Mutex::new(TrackerState::default())),
        }
    }

    pub fn for_subagent(&self, agent_name: impl Into<String>) -> Self {
        Self {
            workspace: self.workspace.clone(),
            blobs_dir: self.blobs_dir.clone(),
            session_id: self.session_id.clone(),
            run_id: self.run_id.clone(),
            agent_name: agent_name.into(),
            enabled: self.enabled,
            state: Arc::clone(&self.state),
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn agent_name(&self) -> &str {
        &self.agent_name
    }

    pub fn set_anchor_message_count(&self, count: i32) {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .anchor_message_count = Some(count);
    }

    pub fn anchor_message_count(&self) -> Option<i32> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .anchor_message_count
    }

    pub fn relative_path(&self, path: &Path) -> String {
        let canonical = path.canonicalize().unwrap_or_else(|_| {
            match (
                path.parent().and_then(|p| p.canonicalize().ok()),
                path.file_name(),
            ) {
                (Some(parent), Some(name)) => parent.join(name),
                _ => path.to_path_buf(),
            }
        });
        canonical
            .strip_prefix(&self.workspace)
            .unwrap_or(&canonical)
            .to_str()
            .unwrap_or("")
            .to_owned()
    }

    fn blob_path(&self, sha256: &str) -> PathBuf {
        self.blobs_dir.join(sha256)
    }

    pub fn read_blob(&self, snap: Option<&FileSnapshot>) -> Option<Vec<u8>> {
        let s = snap?;
        std::fs::read(self.blob_path(&s.sha256)).ok()
    }

    /// Actively invalidates cached file hashes after in-place writes/edits (item 29).
    pub fn invalidate_path(&self, path: &Path) {
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.hash_cache.remove(&canonical);
        st.hash_cache.remove(path);
    }

    /// Captures a single regular file (<= MAX_TRACKED_FILE_BYTES, not a symlink) into the local content-addressed blob store.
    pub fn capture_file(&self, path: &Path) -> Option<FileSnapshot> {
        let state = match std::fs::symlink_metadata(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => SnapshotState::Absent,
            Ok(meta) if meta.is_file() && meta.len() > MAX_TRACKED_FILE_BYTES => {
                SnapshotState::TooLarge
            }
            Ok(meta) if meta.is_file() => {
                return Some(
                    self.capture_content(path, meta)
                        .unwrap_or_else(|| marker(SnapshotState::ReadFailed)),
                )
            }
            _ => SnapshotState::ReadFailed,
        };
        Some(marker(state))
    }

    fn capture_content(&self, path: &Path, meta: std::fs::Metadata) -> Option<FileSnapshot> {
        if meta.file_type().is_symlink() || !meta.is_file() {
            return None;
        }
        let size = meta.len();
        if size > MAX_TRACKED_FILE_BYTES {
            return None;
        }
        let is_executable = is_executable_meta(&meta);
        let mtime_nanos = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        #[cfg(unix)]
        let (dev, ino, ctime_sec, ctime_nsec) = {
            use std::os::unix::fs::MetadataExt;
            (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
        };
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        {
            let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(cached) = st.hash_cache.get(&canonical) {
                #[cfg(unix)]
                let identity_matches = cached.dev == dev
                    && cached.ino == ino
                    && cached.ctime_sec == ctime_sec
                    && cached.ctime_nsec == ctime_nsec;
                #[cfg(not(unix))]
                let identity_matches = true;
                if cached.mtime_nanos == mtime_nanos
                    && cached.size == size
                    && identity_matches
                    && self.blob_path(&cached.snapshot.sha256).exists()
                {
                    let mut snap = cached.snapshot.clone();
                    snap.is_executable = is_executable;
                    return Some(snap);
                }
            }
        }
        let bytes = std::fs::read(&canonical).ok()?;
        if bytes.len() as u64 > MAX_TRACKED_FILE_BYTES {
            return Some(marker(SnapshotState::TooLarge));
        }
        let hash = format!("{:x}", Sha256::digest(&bytes));
        let dest = self.blob_path(&hash);
        if !dest.exists() {
            let _ = std::fs::create_dir_all(&self.blobs_dir);
            let tmp = self
                .blobs_dir
                .join(format!(".tmp-{}-{}", hash, Uuid::new_v4().simple()));
            if std::fs::write(&tmp, &bytes).is_ok() {
                let _ = std::fs::rename(&tmp, &dest);
            }
        }
        if !dest.is_file() {
            return None;
        }
        let snap = FileSnapshot {
            state: SnapshotState::Captured as i32,
            sha256: hash,
            size_bytes: bytes.len() as i64,
            is_executable,
        };
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.hash_cache.insert(
            canonical,
            CachedHash {
                mtime_nanos,
                size,
                #[cfg(unix)]
                dev,
                #[cfg(unix)]
                ino,
                #[cfg(unix)]
                ctime_sec,
                #[cfg(unix)]
                ctime_nsec,
                snapshot: snap.clone(),
            },
        );
        Some(snap)
    }

    pub fn capture_workspace_tree(&self) -> (WorkspaceTree, i32) {
        let mut tree = WorkspaceTree {
            unlisted: SnapshotState::Absent,
            ..Default::default()
        };
        self.walk_dir(Path::new(""), &mut tree);
        let skipped = tree.skipped;
        (tree, skipped)
    }

    fn walk_dir(&self, rel: &Path, tree: &mut WorkspaceTree) {
        let Ok(entries) = std::fs::read_dir(self.workspace.join(rel)) else {
            tree.unlisted = SnapshotState::ReadFailed;
            tree.skipped += 1;
            return;
        };
        let mut items: Vec<_> = entries
            .filter_map(|e| match e {
                Ok(entry) => Some(entry),
                Err(_) => {
                    tree.unlisted = SnapshotState::ReadFailed;
                    tree.skipped += 1;
                    None
                }
            })
            .collect();
        items.sort_by_key(|e| e.file_name());
        for entry in items {
            if tree.files.len() >= MAX_WORKSPACE_SCAN_FILES {
                tree.unlisted = SnapshotState::ScanLimit;
                tree.skipped += 1;
                break;
            }
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                tree.unlisted = SnapshotState::ReadFailed;
                tree.skipped += 1;
                continue;
            };
            if EXCLUDED_DIRECTORIES.contains(&name) || name == ".scheduled_tasks.json" {
                continue;
            }
            let child = rel.join(name);
            if entry.file_type().is_ok_and(|t| t.is_dir()) {
                self.walk_dir(&child, tree);
                continue;
            }
            let snap = self
                .capture_file(&entry.path())
                .unwrap_or_else(|| marker(SnapshotState::ReadFailed));
            if snap.state() != SnapshotState::Captured {
                tree.skipped += 1;
            }
            tree.files
                .insert(child.to_string_lossy().into_owned(), snap);
        }
    }

    /// Records a single-file tool mutation (`write_file` / `edit_file`) returning both `FileChangeDiff` and optional `CheckpointRecord`.
    pub fn record_single_file_mutation(
        &self,
        path: &Path,
        before: Option<FileSnapshot>,
        tool_name: &str,
    ) -> (Option<FileChangeDiff>, Option<CheckpointRecord>) {
        let after = self.capture_file(path);
        if before == after {
            return (None, None);
        }
        let rel = self.relative_path(path);
        let old_bytes = self.read_blob(before.as_ref());
        let new_bytes = self.read_blob(after.as_ref());
        let (unified_diff, added, removed, is_binary) =
            compute_unified_diff(&rel, old_bytes.as_deref(), new_bytes.as_deref());
        let change_kind = change_kind(&before, &after);
        let now = now_ms();
        let anchor = self.anchor_message_count();
        let cp_id = if self.enabled {
            make_id("cp")
        } else {
            String::new()
        };

        let diff = FileChangeDiff {
            path: rel.clone(),
            unified_diff,
            change_kind: change_kind.to_string(),
            tool_name: tool_name.to_string(),
            timestamp_unix_ms: now,
            session_id: self.session_id.clone(),
            agent_name: self.agent_name.clone(),
            anchor_message_count: anchor,
            added_lines: added,
            removed_lines: removed,
            is_binary,
            checkpoint_id: cp_id.clone(),
        };

        let cp = if self.enabled {
            let rec = CheckpointRecord {
                id: cp_id,
                session_id: self.session_id.clone(),
                run_id: self.run_id.clone(),
                created_at_unix_ms: now,
                anchor_message_count: anchor,
                agent_name: self.agent_name.clone(),
                tool_name: tool_name.to_string(),
                title: format!("{tool_name} {rel}"),
                kind: CheckpointKind::Tool as i32,
                changes: vec![CheckpointFileChange {
                    relative_path: rel,
                    before: before.clone(),
                    after: after.clone(),
                    added_lines: added,
                    removed_lines: removed,
                    is_binary,
                }],
                workspace_snapshot: HashMap::new(),
                skipped_files_count: 0,
                ..Default::default()
            };
            self.push_checkpoint(rec.clone());
            Some(rec)
        } else {
            None
        };

        (Some(diff), cp)
    }

    /// Records workspace file mutations caused by a foreground shell command (`bash`, F01/F02).
    pub fn record_workspace_mutation(
        &self,
        before_tree: &WorkspaceTree,
        command_preview: &str,
    ) -> (Vec<FileChangeDiff>, Option<CheckpointRecord>) {
        let (after_tree, skipped) = self.capture_workspace_tree();
        let mut all_paths = BTreeSet::new();
        for k in before_tree.files.keys() {
            all_paths.insert(k.clone());
        }
        for k in after_tree.files.keys() {
            all_paths.insert(k.clone());
        }

        let now = now_ms();
        let anchor = self.anchor_message_count();
        let cp_id = if self.enabled {
            make_id("cp")
        } else {
            String::new()
        };

        let mut diffs = Vec::new();
        let mut cp_changes = Vec::new();

        for rel in all_paths {
            let before = Some(before_tree.snapshot(&rel));
            let after = Some(after_tree.snapshot(&rel));
            if before == after {
                continue;
            }
            let old_bytes = self.read_blob(before.as_ref());
            let new_bytes = self.read_blob(after.as_ref());
            let (unified_diff, added, removed, is_binary) =
                compute_unified_diff(&rel, old_bytes.as_deref(), new_bytes.as_deref());
            let change_kind = change_kind(&before, &after);
            diffs.push(FileChangeDiff {
                path: rel.clone(),
                unified_diff,
                change_kind: change_kind.to_string(),
                tool_name: "bash".to_string(),
                timestamp_unix_ms: now,
                session_id: self.session_id.clone(),
                agent_name: self.agent_name.clone(),
                anchor_message_count: anchor,
                added_lines: added,
                removed_lines: removed,
                is_binary,
                checkpoint_id: cp_id.clone(),
            });
            cp_changes.push(CheckpointFileChange {
                relative_path: rel,
                before,
                after,
                added_lines: added,
                removed_lines: removed,
                is_binary,
            });
        }

        if diffs.is_empty() {
            return (Vec::new(), None);
        }

        let cp = if self.enabled {
            let one_line: String = command_preview
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ");
            let label = if one_line.chars().count() > 48 {
                format!("{}…", one_line.chars().take(48).collect::<String>())
            } else {
                one_line
            };
            let rec = CheckpointRecord {
                id: cp_id,
                session_id: self.session_id.clone(),
                run_id: self.run_id.clone(),
                created_at_unix_ms: now,
                anchor_message_count: anchor,
                agent_name: self.agent_name.clone(),
                tool_name: "bash".to_string(),
                title: format!("bash: {label}"),
                kind: CheckpointKind::Tool as i32,
                changes: cp_changes,
                workspace_snapshot: HashMap::new(),
                skipped_files_count: skipped,
                ..Default::default()
            };
            self.push_checkpoint(rec.clone());
            Some(rec)
        } else {
            None
        };

        (diffs, cp)
    }

    /// Captures a manual full-workspace checkpoint and returns `(record, blobs)`.
    pub fn capture_manual_checkpoint(
        &self,
        raw_title: &str,
    ) -> (CheckpointRecord, Vec<CheckpointBlob>) {
        let (tree, skipped) = self.capture_workspace_tree();
        let clean = raw_title.trim();
        let title = if clean.is_empty() {
            format!("手动检查点（{} 个文件）", tree.files.len())
        } else {
            clean.to_string()
        };
        let mut hashes = BTreeSet::new();
        let mut map = HashMap::with_capacity(tree.files.len());
        for (k, v) in tree.files {
            hashes.insert(v.sha256.clone());
            map.insert(k, v);
        }
        let rec = CheckpointRecord {
            id: make_id("cp"),
            session_id: self.session_id.clone(),
            run_id: self.run_id.clone(),
            created_at_unix_ms: now_ms(),
            anchor_message_count: self.anchor_message_count(),
            agent_name: "user".to_string(),
            tool_name: "manual".to_string(),
            title,
            kind: CheckpointKind::Manual as i32,
            changes: Vec::new(),
            workspace_snapshot: map,
            unlisted_state: tree.unlisted as i32,
            skipped_files_count: skipped,
            ..Default::default()
        };
        let blobs = self.load_blobs(&hashes);
        (rec, blobs)
    }

    /// Captures a pre-rollback / pre-discard safety backup checkpoint for specific relative paths.
    pub fn capture_backup_checkpoint(
        &self,
        rel_paths: &[String],
        note: &str,
    ) -> Result<(Option<CheckpointRecord>, Vec<CheckpointBlob>), String> {
        let mut sorted = rel_paths.to_vec();
        for path in &sorted {
            checked_workspace_path(&self.workspace, path)?;
        }
        sorted.sort();
        sorted.dedup();
        let mut changes = Vec::new();
        let mut hashes = BTreeSet::new();
        for rel in sorted {
            let full = self.workspace.join(&rel);
            let live = self.capture_file(&full);
            if let Some(ref snap) = live {
                hashes.insert(snap.sha256.clone());
            }
            changes.push(CheckpointFileChange {
                relative_path: rel,
                before: live,
                after: None,
                added_lines: 0,
                removed_lines: 0,
                is_binary: false,
            });
        }
        if changes.is_empty() {
            return Ok((None, Vec::new()));
        }
        let rec = CheckpointRecord {
            id: make_id("bak"),
            session_id: self.session_id.clone(),
            run_id: self.run_id.clone(),
            created_at_unix_ms: now_ms(),
            anchor_message_count: None,
            agent_name: "system".to_string(),
            tool_name: "backup".to_string(),
            title: note.to_string(),
            kind: CheckpointKind::AutoBackup as i32,
            changes,
            workspace_snapshot: HashMap::new(),
            skipped_files_count: 0,
            ..Default::default()
        };
        let blobs = self.load_blobs(&hashes);
        Ok((Some(rec), blobs))
    }

    fn push_checkpoint(&self, rec: CheckpointRecord) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        for ch in &rec.changes {
            if let Some(ref b) = ch.before {
                st.blobs_needed.insert(b.sha256.clone());
            }
            if let Some(ref a) = ch.after {
                st.blobs_needed.insert(a.sha256.clone());
            }
        }
        for snap in rec.workspace_snapshot.values() {
            st.blobs_needed.insert(snap.sha256.clone());
        }
        st.checkpoints.push(rec);
    }

    /// Returns all checkpoints and deduplicated content-addressed blobs captured during this run.
    pub fn snapshot_for_commit(&self) -> (Vec<CheckpointRecord>, Vec<CheckpointBlob>) {
        let (cps, hashes) = {
            let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            (st.checkpoints.clone(), st.blobs_needed.clone())
        };
        let blobs = self.load_blobs(&hashes);
        (cps, blobs)
    }

    fn load_blobs(&self, hashes: &BTreeSet<String>) -> Vec<CheckpointBlob> {
        // Bound total inline blob payload per commit to 40 MiB so we stay well within the 128 MiB tunnel frame limit.
        const MAX_INLINE_BLOBS_TOTAL: usize = 40 * 1024 * 1024;
        let mut total = 0usize;
        let mut out = Vec::new();
        for h in hashes {
            if h.is_empty() {
                continue;
            }
            let Ok(bytes) = std::fs::read(self.blob_path(h)) else {
                continue;
            };
            if total + bytes.len() > MAX_INLINE_BLOBS_TOTAL {
                break;
            }
            total += bytes.len();
            out.push(CheckpointBlob {
                sha256: h.clone(),
                content: bytes,
            });
        }
        out
    }
}

pub fn is_binary_bytes(data: &[u8]) -> bool {
    if data.is_empty() {
        return false;
    }
    let probe = &data[..data.len().min(8192)];
    if probe.contains(&0) {
        return true;
    }
    std::str::from_utf8(data).is_err()
}

pub fn compute_unified_diff(
    rel_path: &str,
    old_bytes: Option<&[u8]>,
    new_bytes: Option<&[u8]>,
) -> (String, i32, i32, bool) {
    if old_bytes.is_some_and(is_binary_bytes) || new_bytes.is_some_and(is_binary_bytes) {
        return (
            format!("Binary files a/{rel_path} and b/{rel_path} differ\n"),
            0,
            0,
            true,
        );
    }
    let old_text = old_bytes
        .and_then(|b| std::str::from_utf8(b).ok())
        .unwrap_or("");
    let new_text = new_bytes
        .and_then(|b| std::str::from_utf8(b).ok())
        .unwrap_or("");
    let diff = TextDiff::from_lines(old_text, new_text);
    let mut added = 0i32;
    let mut removed = 0i32;
    for change in diff.iter_all_changes() {
        match change.tag() {
            ChangeTag::Insert => added += 1,
            ChangeTag::Delete => removed += 1,
            ChangeTag::Equal => {}
        }
    }
    let old_header = if old_bytes.is_some() {
        format!("a/{rel_path}")
    } else {
        "/dev/null".to_string()
    };
    let new_header = if new_bytes.is_some() {
        format!("b/{rel_path}")
    } else {
        "/dev/null".to_string()
    };
    let unified = diff
        .unified_diff()
        .context_radius(3)
        .header(&old_header, &new_header)
        .to_string();
    (unified, added, removed, false)
}

#[cfg(unix)]
fn is_executable_meta(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    (meta.permissions().mode() & 0o111) != 0
}

#[cfg(not(unix))]
fn is_executable_meta(_meta: &std::fs::Metadata) -> bool {
    false
}

fn make_id(prefix: &str) -> String {
    format!("{prefix}_{}", &Uuid::new_v4().simple().to_string()[..8])
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn capture_workspace_tree_excludes_release_and_check_dirs() {
        let base = std::env::temp_dir().join(format!("hg-cp-test-{}", Uuid::new_v4().simple()));
        let ws = base.join("ws");
        let rt = base.join("rt");
        std::fs::create_dir_all(ws.join("src")).unwrap();
        std::fs::create_dir_all(ws.join(".release")).unwrap();
        std::fs::create_dir_all(ws.join(".check")).unwrap();
        std::fs::write(ws.join("src/main.rs"), "fn main() {}\n").unwrap();
        std::fs::write(ws.join(".release/app.bin"), "release-artifact").unwrap();
        std::fs::write(ws.join(".check/tmp.log"), "check-output").unwrap();

        let tracker = CheckpointTracker::new(
            ws.clone(),
            &rt,
            "sess-1".into(),
            "run-1".into(),
            "main".into(),
            true,
        );
        let (tree, _skipped) = tracker.capture_workspace_tree();
        assert!(tree.files.contains_key("src/main.rs"));
        assert!(!tree.files.keys().any(|k| k.starts_with(".release/")));
        assert!(!tree.files.keys().any(|k| k.starts_with(".check/")));

        let _ = std::fs::remove_dir_all(&base);
    }
    #[test]
    fn boundaries_and_uncaptured_files_never_become_creations() {
        let dir = tempfile::tempdir().unwrap();
        let ws = dir.path().join("ws");
        std::fs::create_dir(&ws).unwrap();
        let tracker = CheckpointTracker::new(
            ws.clone(),
            dir.path(),
            "s".into(),
            "r".into(),
            "m".into(),
            true,
        );
        let path = ws.join("data");
        assert_eq!(
            tracker.capture_file(&path).unwrap().state(),
            SnapshotState::Absent
        );
        for size in [
            MAX_TRACKED_FILE_BYTES - 1,
            MAX_TRACKED_FILE_BYTES,
            MAX_TRACKED_FILE_BYTES + 1,
        ] {
            std::fs::File::create(&path).unwrap().set_len(size).unwrap();
            let expected = if size > MAX_TRACKED_FILE_BYTES {
                SnapshotState::TooLarge
            } else {
                SnapshotState::Captured
            };
            assert_eq!(tracker.capture_file(&path).unwrap().state(), expected);
        }
        let (backup, _) = tracker
            .capture_backup_checkpoint(&["data".into()], "backup")
            .unwrap();
        assert_eq!(
            backup.unwrap().changes[0].before.as_ref().unwrap().state(),
            SnapshotState::TooLarge
        );
        let (before, _) = tracker.capture_workspace_tree();
        std::fs::write(&path, "smaller").unwrap();
        let (diff, cp) = tracker.record_workspace_mutation(&before, "shrink");
        assert_eq!(diff[0].change_kind, "modified");
        assert_eq!(
            cp.unwrap().changes[0].before.as_ref().unwrap().state(),
            SnapshotState::TooLarge
        );
        let (before, _) = tracker.capture_workspace_tree();
        std::fs::File::create(&path)
            .unwrap()
            .set_len(MAX_TRACKED_FILE_BYTES + 1)
            .unwrap();
        std::fs::write(ws.join("new"), "new").unwrap();
        let (diff, cp) = tracker.record_workspace_mutation(&before, "grow");
        assert_eq!(diff[0].change_kind, "modified");
        assert_eq!(diff[1].change_kind, "created");
        let cp = cp.unwrap();
        assert_eq!(
            cp.changes[0].after.as_ref().unwrap().state(),
            SnapshotState::TooLarge
        );
        assert_eq!(
            cp.changes[1].before.as_ref().unwrap().state(),
            SnapshotState::Absent
        );
        assert_eq!(
            tracker.capture_file(&ws).unwrap().state(),
            SnapshotState::ReadFailed
        );
    }

    #[test]
    fn scan_limit_is_not_absence() {
        let dir = tempfile::tempdir().unwrap();
        let ws = dir.path().join("ws");
        std::fs::create_dir(&ws).unwrap();
        let tracker = CheckpointTracker::new(
            ws.clone(),
            dir.path(),
            "s".into(),
            "r".into(),
            "m".into(),
            true,
        );
        for i in 0..=MAX_WORKSPACE_SCAN_FILES {
            std::fs::write(ws.join(format!("{i:05}")), b"a").unwrap();
        }
        let (before, skipped) = tracker.capture_workspace_tree();
        assert!(skipped > 0);
        std::fs::remove_file(ws.join("00000")).unwrap();
        let (_, cp) = tracker.record_workspace_mutation(&before, "remove first");
        let cp = cp.unwrap();
        assert_eq!(
            cp.changes.last().unwrap().before.as_ref().unwrap().state(),
            SnapshotState::ScanLimit
        );
    }
}
