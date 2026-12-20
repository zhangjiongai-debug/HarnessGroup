use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path, PathBuf};

use harness_proto::harness::v1::SkillBundle;

use crate::permissions::path_stays_inside;

const MAX_SKILL_MD_BYTES: u64 = 1_048_576; // 1 MiB
const MAX_REPO_BUNDLED_FILES: usize = 128;

/// Origin of a resolved skill, ordered by override precedence:
/// Repository > Project > Global (F09).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SkillSource {
    Global = 1,
    Project = 2,
    Repository = 3,
}

impl SkillSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Repository => "repo",
            Self::Project => "project",
            Self::Global => "global",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedSkill {
    pub name: String,
    pub description: String,
    pub skill_md: String,
    pub source: SkillSource,
    pub base_dir: PathBuf,
    pub bundled_files: Vec<String>,
    pub control_bundle: Option<SkillBundle>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillValidationIssue {
    pub location: String,
    pub reason: String,
}

/// Validates a skill name: English letters, digits, hyphen and underscore; must start with a letter.
pub fn validate_skill_name(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err("技能名不能为空".to_string());
    }
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return Err("技能名不能为空".to_string());
    };
    if !first.is_ascii_alphabetic() {
        return Err("技能名只能用英文字母、数字、连字符和下划线，并以字母开头".to_string());
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err("技能名只能用英文字母、数字、连字符和下划线，并以字母开头".to_string());
    }
    Ok(name.to_string())
}

/// Parses YAML frontmatter delimited by leading `---` and closing `---`.
pub fn parse_frontmatter(text: &str) -> (HashMap<String, String>, String) {
    let lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    if lines.first().map(|l| l.trim()) != Some("---") {
        return (HashMap::new(), text.to_string());
    }
    let Some(close_rel) = lines.iter().skip(1).position(|l| l.trim() == "---") else {
        return (HashMap::new(), text.to_string());
    };
    let close = close_rel + 1;
    let mut meta = HashMap::new();
    for line in &lines[1..close] {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let key = k.trim();
        if key.is_empty() {
            continue;
        }
        let mut val = v.trim();
        if val.len() >= 2
            && ((val.starts_with('"') && val.ends_with('"'))
                || (val.starts_with('\'') && val.ends_with('\'')))
        {
            val = &val[1..val.len() - 1];
        }
        meta.insert(key.to_string(), val.to_string());
    }
    let body = lines[(close + 1)..].join("\n").trim().to_string();
    (meta, body)
}

/// Strictly validates a `SKILL.md` document (aligned with HarnessStudio SkillDocument.validateMarkdown).
pub fn validate_skill_markdown(text: &str) -> Result<(String, String), String> {
    if text.trim().is_empty() {
        return Err("内容不能为空".to_string());
    }
    let lines: Vec<&str> = text
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    if lines.first().map(|l| l.trim()) != Some("---") {
        return Err("缺少 YAML 头（文件需以 --- 开头）".to_string());
    }
    if !lines.iter().skip(1).any(|l| l.trim() == "---") {
        return Err("YAML 头没有结束的 ---".to_string());
    }
    let (meta, _) = parse_frontmatter(text);
    let raw_name = meta.get("name").map(String::as_str).unwrap_or("").trim();
    if raw_name.is_empty() {
        return Err("头信息里需要 name 字段".to_string());
    }
    let name = validate_skill_name(raw_name).map_err(|e| format!("头信息里的 name 无效：{e}"))?;
    let desc = meta
        .get("description")
        .map(String::as_str)
        .unwrap_or("")
        .trim();
    if desc.is_empty() {
        return Err("头信息里需要 description 字段（一句话说明何时使用）".to_string());
    }
    Ok((name, desc.to_string()))
}

pub fn sanitize_rel_path(raw: &str) -> Option<String> {
    let normalized = raw.trim().replace('\\', "/");
    let p = Path::new(&normalized);
    let mut parts: Vec<String> = Vec::new();
    for comp in p.components() {
        match comp {
            Component::Normal(os) => {
                let s = os.to_str()?;
                if !s.is_empty() {
                    parts.push(s.to_string());
                }
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    if parts.is_empty() {
        return None;
    }
    let joined = parts.join("/");
    if joined.eq_ignore_ascii_case("SKILL.md") {
        return None;
    }
    Some(joined)
}

/// Scans `<workspace>/skills/*/SKILL.md`, parses and validates frontmatter, and collects sibling bundled files.
pub fn scan_repository_skills(workspace: &Path) -> (Vec<ResolvedSkill>, Vec<SkillValidationIssue>) {
    let skills_root = workspace.join("skills");
    if !skills_root.is_dir() || !path_stays_inside(&skills_root, workspace) {
        return (Vec::new(), Vec::new());
    }
    let Ok(read_dir) = std::fs::read_dir(&skills_root) else {
        return (Vec::new(), Vec::new());
    };
    let mut entries: Vec<PathBuf> = read_dir.flatten().map(|e| e.path()).collect();
    entries.sort();

    let mut found = Vec::new();
    let mut issues = Vec::new();

    for entry_dir in entries {
        let Some(dir_name) = entry_dir.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if dir_name.starts_with('.') {
            continue;
        }
        if !entry_dir.is_dir() || !path_stays_inside(&entry_dir, workspace) {
            continue;
        }
        let manifest = entry_dir.join("SKILL.md");
        if !manifest.exists() {
            continue;
        }
        let loc = format!("skills/{dir_name}/SKILL.md");
        if !manifest.is_file() || !path_stays_inside(&manifest, workspace) {
            issues.push(SkillValidationIssue {
                location: loc,
                reason: "SKILL.md 不是工作区内的普通文件".to_string(),
            });
            continue;
        }
        let Ok(meta) = std::fs::metadata(&manifest) else {
            issues.push(SkillValidationIssue {
                location: loc,
                reason: "无法读取 SKILL.md 元数据".to_string(),
            });
            continue;
        };
        if meta.len() > MAX_SKILL_MD_BYTES {
            issues.push(SkillValidationIssue {
                location: loc,
                reason: format!("SKILL.md 超过大小上限 ({} bytes)", meta.len()),
            });
            continue;
        }
        let content = match std::fs::read_to_string(&manifest) {
            Ok(c) => c,
            Err(e) => {
                issues.push(SkillValidationIssue {
                    location: loc,
                    reason: format!("无法以 UTF-8 读取 SKILL.md：{e}"),
                });
                continue;
            }
        };
        match validate_skill_markdown(&content) {
            Ok((name, description)) => {
                let bundled_files = collect_repo_bundled_files(&entry_dir, workspace);
                found.push(ResolvedSkill {
                    name,
                    description,
                    skill_md: content,
                    source: SkillSource::Repository,
                    base_dir: entry_dir,
                    bundled_files,
                    control_bundle: None,
                });
            }
            Err(reason) => {
                issues.push(SkillValidationIssue {
                    location: loc,
                    reason,
                });
            }
        }
    }

    (found, issues)
}

fn collect_repo_bundled_files(skill_dir: &Path, workspace: &Path) -> Vec<String> {
    let mut files = Vec::new();
    let mut stack = vec![skill_dir.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        children.sort();
        for p in children {
            if files.len() >= MAX_REPO_BUNDLED_FILES {
                break;
            }
            let Some(fname) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if fname.starts_with('.') {
                continue;
            }
            if !path_stays_inside(&p, workspace) || !path_stays_inside(&p, skill_dir) {
                continue;
            }
            if p.is_dir() {
                stack.push(p);
            } else if p.is_file() {
                if let Ok(rel) = p.strip_prefix(skill_dir) {
                    let rel_str = rel.to_string_lossy().replace('\\', "/");
                    if !rel_str.eq_ignore_ascii_case("SKILL.md") {
                        files.push(rel_str);
                    }
                }
            }
        }
    }
    files.sort();
    files
}

/// Resolves and merges dispatched control-plane skills with repository `skills/*/SKILL.md`.
/// Precedence on duplicate names (case-insensitive): Repository > Project > Global.
pub fn resolve_skills(
    workspace: &Path,
    runtime_dir: &Path,
    dispatched: &[SkillBundle],
) -> (Vec<ResolvedSkill>, Vec<SkillValidationIssue>) {
    let mut issues = Vec::new();
    let mut by_key: BTreeMap<String, ResolvedSkill> = BTreeMap::new();

    // 1. Dispatched control-plane skills (global and project).
    for sk in dispatched {
        let source = if sk.scope.eq_ignore_ascii_case("project") {
            SkillSource::Project
        } else {
            SkillSource::Global
        };
        let loc = if sk.name.trim().is_empty() {
            format!("control-plane:{}", sk.id)
        } else {
            format!("control-plane:{}:{}", source.as_str(), sk.name.trim())
        };

        let (name, description) = if sk.skill_md.trim_start().starts_with("---") {
            match validate_skill_markdown(&sk.skill_md) {
                Ok((fm_name, fm_desc)) => (fm_name, fm_desc),
                Err(reason) => {
                    issues.push(SkillValidationIssue {
                        location: loc,
                        reason,
                    });
                    continue;
                }
            }
        } else {
            let name = match validate_skill_name(&sk.name) {
                Ok(n) => n,
                Err(reason) => {
                    issues.push(SkillValidationIssue {
                        location: loc,
                        reason,
                    });
                    continue;
                }
            };
            let mut desc = sk.description.trim().to_string();
            if desc.is_empty() {
                desc = sk
                    .skill_md
                    .lines()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or("")
                    .replace('#', "")
                    .trim()
                    .to_string();
            }
            (name, desc)
        };

        let mut bundled: Vec<String> = sk
            .bundled_files
            .iter()
            .filter_map(|bf| sanitize_rel_path(&bf.rel_path))
            .collect();
        bundled.sort();
        bundled.dedup();

        let candidate = ResolvedSkill {
            base_dir: runtime_dir.join("skills").join(&name),
            name,
            description,
            skill_md: sk.skill_md.clone(),
            source,
            bundled_files: bundled,
            control_bundle: Some(sk.clone()),
        };

        let key = candidate.name.to_ascii_lowercase();
        match by_key.get(&key) {
            Some(existing) if existing.source >= candidate.source => {}
            _ => {
                by_key.insert(key, candidate);
            }
        }
    }

    // 2. Repository skills (highest precedence).
    let (repo_skills, repo_issues) = scan_repository_skills(workspace);
    issues.extend(repo_issues);
    for candidate in repo_skills {
        let key = candidate.name.to_ascii_lowercase();
        match by_key.get(&key) {
            Some(existing) if existing.source == SkillSource::Repository => {
                issues.push(SkillValidationIssue {
                    location: candidate.base_dir.display().to_string(),
                    reason: format!(
                        "仓库中存在重复技能名 '{}'（已保留 {}）",
                        candidate.name,
                        existing.base_dir.display()
                    ),
                });
            }
            _ => {
                by_key.insert(key, candidate);
            }
        }
    }

    (by_key.into_values().collect(), issues)
}

/// Materializes only winning control-plane skills into `<runtime_dir>/skills/<name>`.
pub fn materialize_resolved_skills(skills: &[ResolvedSkill]) -> Result<(), std::io::Error> {
    for skill in skills {
        let Some(ref bundle) = skill.control_bundle else {
            continue;
        };
        std::fs::create_dir_all(&skill.base_dir)?;
        std::fs::write(skill.base_dir.join("SKILL.md"), &skill.skill_md)?;
        for bf in &bundle.bundled_files {
            let Some(clean_rel) = sanitize_rel_path(&bf.rel_path) else {
                continue;
            };
            let target = skill.base_dir.join(&clean_rel);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&target, &bf.content)?;
            #[cfg(unix)]
            if bf.executable {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use harness_proto::harness::v1::SkillFile;

    #[test]
    fn f09_validate_skill_markdown_and_names() {
        assert!(validate_skill_name("deploy-check_1").is_ok());
        assert!(validate_skill_name("1bad").is_err());
        assert!(validate_skill_name("bad space").is_err());
        assert!(validate_skill_name("").is_err());

        let valid = "---\nname: demo-skill\ndescription: Run smoke checks\n---\n\n# Demo\nSteps here.\n";
        let (n, d) = validate_skill_markdown(valid).unwrap_or_else(|e| panic!("unexpected: {e}"));
        assert_eq!(n, "demo-skill");
        assert_eq!(d, "Run smoke checks");

        assert!(validate_skill_markdown("no frontmatter").is_err());
        assert!(validate_skill_markdown("---\nname: demo\n").is_err());
        assert!(validate_skill_markdown("---\nname: demo\n---\nbody").is_err());
        assert!(validate_skill_markdown("---\nname: 123bad\ndescription: x\n---\n").is_err());
    }

    #[test]
    fn f09_discovery_validation_and_precedence() -> std::io::Result<()> {
        let ws = tempfile::tempdir()?;
        let rt = tempfile::tempdir()?;

        // Valid repo skill overriding both project and global
        let repo_dir = ws.path().join("skills/deploy-dir");
        std::fs::create_dir_all(repo_dir.join("scripts"))?;
        std::fs::write(
            repo_dir.join("SKILL.md"),
            "---\nname: deploy\ndescription: REPO_DESC\n---\nREPO_BODY\n",
        )?;
        std::fs::write(repo_dir.join("scripts/check.sh"), "#!/bin/sh\necho ok\n")?;

        // Invalid repo skill (missing description)
        let bad_dir = ws.path().join("skills/broken");
        std::fs::create_dir_all(&bad_dir)?;
        std::fs::write(bad_dir.join("SKILL.md"), "---\nname: broken\n---\nno desc\n")?;

        // Dispatched skills: global + project for `deploy` and `review`, global-only for `lint`
        let dispatched = vec![
            SkillBundle {
                id: "g-deploy".into(),
                scope: "global".into(),
                name: "deploy".into(),
                description: "GLOBAL_DESC".into(),
                skill_md: "---\nname: deploy\ndescription: GLOBAL_DESC\n---\nGLOBAL_BODY\n".into(),
                bundled_files: vec![],
            },
            SkillBundle {
                id: "p-deploy".into(),
                scope: "project".into(),
                name: "deploy".into(),
                description: "PROJECT_DESC".into(),
                skill_md: "---\nname: deploy\ndescription: PROJECT_DESC\n---\nPROJECT_BODY\n".into(),
                bundled_files: vec![],
            },
            SkillBundle {
                id: "g-review".into(),
                scope: "global".into(),
                name: "review".into(),
                description: "GLOBAL_REVIEW".into(),
                skill_md: "---\nname: review\ndescription: GLOBAL_REVIEW\n---\nGLOBAL_REV_BODY\n".into(),
                bundled_files: vec![],
            },
            SkillBundle {
                id: "p-review".into(),
                scope: "project".into(),
                name: "review".into(),
                description: "PROJECT_REVIEW".into(),
                skill_md: "---\nname: review\ndescription: PROJECT_REVIEW\n---\nPROJECT_REV_BODY\n".into(),
                bundled_files: vec![SkillFile {
                    rel_path: "scripts/lint.sh".into(),
                    content: b"#!/bin/sh\necho lint\n".to_vec(),
                    executable: true,
                }],
            },
            SkillBundle {
                id: "g-lint".into(),
                scope: "global".into(),
                name: "lint".into(),
                description: "GLOBAL_LINT".into(),
                skill_md: "Legacy body without frontmatter".into(),
                bundled_files: vec![],
            },
        ];

        let (resolved, issues) = resolve_skills(ws.path(), rt.path(), &dispatched);
        assert_eq!(issues.len(), 1);
        assert!(issues[0].location.contains("skills/broken/SKILL.md"));

        assert_eq!(resolved.len(), 3);
        let deploy = resolved.iter().find(|s| s.name == "deploy").unwrap_or_else(|| panic!("missing deploy"));
        assert_eq!(deploy.source, SkillSource::Repository);
        assert_eq!(deploy.description, "REPO_DESC");
        assert!(deploy.skill_md.contains("REPO_BODY"));
        assert_eq!(deploy.base_dir, repo_dir);
        assert_eq!(deploy.bundled_files, vec!["scripts/check.sh"]);

        let review = resolved.iter().find(|s| s.name == "review").unwrap_or_else(|| panic!("missing review"));
        assert_eq!(review.source, SkillSource::Project);
        assert_eq!(review.description, "PROJECT_REVIEW");
        assert!(review.skill_md.contains("PROJECT_REV_BODY"));
        assert_eq!(review.bundled_files, vec!["scripts/lint.sh"]);

        let lint = resolved.iter().find(|s| s.name == "lint").unwrap_or_else(|| panic!("missing lint"));
        assert_eq!(lint.source, SkillSource::Global);
        assert_eq!(lint.description, "GLOBAL_LINT");

        materialize_resolved_skills(&resolved)?;
        assert!(rt.path().join("skills/review/scripts/lint.sh").is_file());
        assert!(!rt.path().join("skills/deploy").exists());
        Ok(())
    }
}
