use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use harness_proto::harness::v1::{
    CheckpointBlob, CheckpointFileChange, CheckpointKind, CheckpointRecord, FileChangeDiff,
    FileSnapshot,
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

#[derive(Debug, Clone)]
struct CachedHash {
    mtime_nanos: u128,
    size: u64,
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
            .to_string_lossy()
            .replace('\\', "/")
    }

    fn blob_path(&self, sha256: &str) -> PathBuf {
        self.blobs_dir.join(sha256)
    }

    pub fn read_blob(&self, snap: Option<&FileSnapshot>) -> Option<Vec<u8>> {
        let s = snap?;
        std::fs::read(self.blob_path(&s.sha256)).ok()
    }

    /// Captures a single regular file (<= MAX_TRACKED_FILE_BYTES, not a symlink) into the local content-addressed blob store.
    pub fn capture_file(&self, path: &Path) -> Option<FileSnapshot> {
        let meta = std::fs::symlink_metadata(path).ok()?;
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
        let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        {
            let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(cached) = st.hash_cache.get(&canonical) {
                if cached.mtime_nanos == mtime_nanos
                    && cached.size == size
                    && self.blob_path(&cached.snapshot.sha256).exists()
                {
                    let mut snap = cached.snapshot.clone();
                    snap.is_executable = is_executable;
                    return Some(snap);
                }
            }
        }
        let bytes = std::fs::read(&canonical).ok()?;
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
        let snap = FileSnapshot {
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
                snapshot: snap.clone(),
            },
        );
        Some(snap)
    }

    /// Scans trackable regular files inside the workspace, skipping excluded dirs, symlinks, and files > 2 MiB.
    /// Returns `(BTreeMap<relative_path, FileSnapshot>, skipped_count)`.
    pub fn capture_workspace_tree(&self) -> (BTreeMap<String, FileSnapshot>, i32) {
        let mut tree = BTreeMap::new();
        let mut skipped = 0i32;
        let mut scanned = 0usize;
        self.walk_dir(&self.workspace, Path::new(""), &mut tree, &mut scanned, &mut skipped);
        (tree, skipped)
    }

    fn walk_dir(
        &self,
        root: &Path,
        rel_dir: &Path,
        tree: &mut BTreeMap<String, FileSnapshot>,
        scanned: &mut usize,
        skipped: &mut i32,
    ) {
        if *scanned >= MAX_WORKSPACE_SCAN_FILES {
            return;
        }
        let full = if rel_dir.as_os_str().is_empty() {
            root.to_path_buf()
        } else {
            root.join(rel_dir)
        };
        let Ok(entries) = std::fs::read_dir(&full) else {
            return;
        };
        let mut items: Vec<_> = entries.filter_map(Result::ok).collect();
        items.sort_by_key(|e| e.file_name());
        for entry in items {
            if *scanned >= MAX_WORKSPACE_SCAN_FILES {
                *skipped += 1;
                break;
            }
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if EXCLUDED_DIRECTORIES.contains(&name_str.as_ref())
                || name_str == ".scheduled_tasks.json"
            {
                continue;
            }
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                *skipped += 1;
                continue;
            }
            let child_rel = if rel_dir.as_os_str().is_empty() {
                PathBuf::from(&name)
            } else {
                rel_dir.join(&name)
            };
            if meta.is_dir() {
                self.walk_dir(root, &child_rel, tree, scanned, skipped);
            } else if meta.is_file() {
                if meta.len() > MAX_TRACKED_FILE_BYTES {
                    *skipped += 1;
                    continue;
                }
                *scanned += 1;
                if let Some(snap) = self.capture_file(&path) {
                    tree.insert(child_rel.to_string_lossy().replace('\\', "/"), snap);
                }
            }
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
        if before.as_ref().map(|s| s.sha256.as_str()) == after.as_ref().map(|s| s.sha256.as_str()) {
            return (None, None);
        }
        let rel = self.relative_path(path);
        let old_bytes = self.read_blob(before.as_ref());
        let new_bytes = self.read_blob(after.as_ref());
        let (unified_diff, added, removed, is_binary) =
            compute_unified_diff(&rel, old_bytes.as_deref(), new_bytes.as_deref());
        let change_kind = match (&before, &after) {
            (None, Some(_)) => "created",
            (Some(_), None) => "deleted",
            _ => "modified",
        };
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
        before_tree: &BTreeMap<String, FileSnapshot>,
        command_preview: &str,
    ) -> (Vec<FileChangeDiff>, Option<CheckpointRecord>) {
        let (after_tree, skipped) = self.capture_workspace_tree();
        let mut all_paths = BTreeSet::new();
        for k in before_tree.keys() {
            all_paths.insert(k.clone());
        }
        for k in after_tree.keys() {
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
            let before = before_tree.get(&rel).cloned();
            let after = after_tree.get(&rel).cloned();
            if before.as_ref().map(|s| s.sha256.as_str())
                == after.as_ref().map(|s| s.sha256.as_str())
            {
                continue;
            }
            let old_bytes = self.read_blob(before.as_ref());
            let new_bytes = self.read_blob(after.as_ref());
            let (unified_diff, added, removed, is_binary) =
                compute_unified_diff(&rel, old_bytes.as_deref(), new_bytes.as_deref());
            let change_kind = match (&before, &after) {
                (None, Some(_)) => "created",
                (Some(_), None) => "deleted",
                _ => "modified",
            };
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
            format!("手动检查点（{} 个文件）", tree.len())
        } else {
            clean.to_string()
        };
        let mut hashes = BTreeSet::new();
        let mut map = HashMap::with_capacity(tree.len());
        for (k, v) in tree {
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
            skipped_files_count: skipped,
        };
        let blobs = self.load_blobs(&hashes);
        (rec, blobs)
    }

    /// Captures a pre-rollback / pre-discard safety backup checkpoint for specific relative paths.
    pub fn capture_backup_checkpoint(
        &self,
        rel_paths: &[String],
        note: &str,
    ) -> (Option<CheckpointRecord>, Vec<CheckpointBlob>) {
        let mut sorted: Vec<String> = rel_paths
            .iter()
            .map(|p| p.trim().trim_start_matches('/').to_string())
            .filter(|p| !p.is_empty())
            .collect();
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
            return (None, Vec::new());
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
        };
        let blobs = self.load_blobs(&hashes);
        (Some(rec), blobs)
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
        // Bound total inline blob payload per commit to 24 MiB so we stay well within the 64 MiB tunnel frame limit.
        const MAX_INLINE_BLOBS_TOTAL: usize = 24 * 1024 * 1024;
        let mut total = 0usize;
        let mut out = Vec::new();
        for h in hashes {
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
        assert!(tree.contains_key("src/main.rs"));
        assert!(!tree.keys().any(|k| k.starts_with(".release/")));
        assert!(!tree.keys().any(|k| k.starts_with(".check/")));

        let _ = std::fs::remove_dir_all(&base);
    }
}
