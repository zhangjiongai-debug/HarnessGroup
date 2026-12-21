use std::collections::HashSet;

use harness_proto::harness::v1::{ExecutionPolicy, PermissionMode};
use serde_json::Value;

use crate::permissions::is_read_only_shell;

/// Functional category of a tool (aligned with HarnessStudio ToolCategory for M07).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolCategory {
    Core,
    Subagent,
    Mcp,
    Browser,
    Team,
    Tasks,
    Schedule,
    Workflow,
}

impl ToolCategory {
    pub fn is_optional(self) -> bool {
        matches!(
            self,
            Self::Browser | Self::Team | Self::Tasks | Self::Schedule | Self::Workflow
        )
    }
}

/// Role of the agent requesting tool definitions or executing a tool call (M07).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentRole {
    Main,
    Subagent,
    Teammate,
}

/// Unified visibility and dispatch-time access control configuration (M07).
/// Determines which tool definitions are exposed to a model AND re-checks every call at dispatch time.
#[derive(Debug, Clone)]
pub struct ToolAccessConfig {
    pub role: AgentRole,
    pub read_only: bool,
    pub browser_enabled: bool,
    pub team_tools_enabled: bool,
    pub task_graph_tools_enabled: bool,
    pub schedule_tools_enabled: bool,
    pub workflow_tools_enabled: bool,
    pub allow_mcp: bool,
    pub allow_browser: bool,
    pub acp_enabled: bool,
    pub only_tools: Option<HashSet<String>>,
    pub excluded_tools: HashSet<String>,
}

impl Default for ToolAccessConfig {
    fn default() -> Self {
        Self {
            role: AgentRole::Main,
            read_only: false,
            browser_enabled: false,
            team_tools_enabled: false,
            task_graph_tools_enabled: false,
            schedule_tools_enabled: false,
            workflow_tools_enabled: false,
            allow_mcp: true,
            allow_browser: true,
            acp_enabled: false,
            only_tools: None,
            excluded_tools: HashSet::new(),
        }
    }
}

impl ToolAccessConfig {
    pub fn from_policy(policy: &ExecutionPolicy, role: AgentRole) -> Self {
        let mode = PermissionMode::try_from(policy.permission_mode).unwrap_or(PermissionMode::Ask);
        let read_only = policy.plan_mode || mode == PermissionMode::ReadOnly;
        let tf = policy.tool_features.as_ref();
        Self {
            role,
            read_only,
            browser_enabled: tf.is_some_and(|f| f.browser_enabled),
            team_tools_enabled: tf.is_some_and(|f| f.team_tools_enabled),
            task_graph_tools_enabled: tf.is_some_and(|f| f.task_graph_tools_enabled),
            schedule_tools_enabled: tf.is_some_and(|f| f.schedule_tools_enabled),
            workflow_tools_enabled: tf.is_some_and(|f| f.workflow_tools_enabled),
            allow_mcp: !read_only && tf.and_then(|f| f.mcp_enabled).unwrap_or(true),
            allow_browser: tf.is_some_and(|f| f.browser_enabled),
            acp_enabled: false,
            only_tools: None,
            excluded_tools: if tf.and_then(|f| f.subagent_enabled) == Some(false) {
                HashSet::from([
                    "create_worktree".into(),
                    "remove_worktree".into(),
                    "subagent".into(),
                    "delegate_agent".into(),
                    "subagent_status".into(),
                    "cancel_subagent".into(),
                ])
            } else {
                HashSet::new()
            },
        }
    }

    pub fn for_subagent(&self, readonly: bool) -> Self {
        let mut cfg = self.clone();
        cfg.role = AgentRole::Subagent;
        cfg.read_only = self.read_only || readonly;
        cfg.allow_mcp = !cfg.read_only && self.allow_mcp;
        cfg.acp_enabled = false;
        cfg.excluded_tools.insert("subagent".to_string());
        cfg.excluded_tools.insert("delegate_agent".to_string());
        cfg
    }

    pub fn is_optional_category_enabled(&self, cat: ToolCategory) -> bool {
        match cat {
            ToolCategory::Browser => self.browser_enabled && self.allow_browser,
            ToolCategory::Team => self.team_tools_enabled || self.role == AgentRole::Teammate,
            ToolCategory::Tasks => {
                self.task_graph_tools_enabled
                    || self.team_tools_enabled
                    || self.role == AgentRole::Teammate
            }
            ToolCategory::Schedule => self.schedule_tools_enabled,
            ToolCategory::Workflow => self.workflow_tools_enabled && self.role == AgentRole::Main,
            ToolCategory::Core | ToolCategory::Subagent | ToolCategory::Mcp => true,
        }
    }

    /// Evaluates whether a tool with the given metadata should be visible and callable.
    pub fn allows_tool(&self, name: &str, category: ToolCategory, mutating: bool) -> bool {
        if self.role == AgentRole::Subagent
            && matches!(
                category,
                ToolCategory::Team | ToolCategory::Tasks | ToolCategory::Schedule
            )
        {
            return false;
        }
        if self.role == AgentRole::Teammate
            && matches!(
                category,
                ToolCategory::Team | ToolCategory::Tasks | ToolCategory::Schedule
            )
            && !matches!(
                name,
                "list_tasks"
                    | "get_task"
                    | "complete_task"
                    | "send_message"
                    | "list_teammates"
                    | "submit_plan"
            )
        {
            return false;
        }
        if name == "submit_plan" && self.role != AgentRole::Teammate {
            return false;
        }
        if self.excluded_tools.contains(name) {
            return false;
        }
        if name == "delegate_agent" && (!self.acp_enabled || self.role != AgentRole::Main) {
            return false;
        }
        if matches!(
            name,
            "create_worktree"
                | "remove_worktree"
                | "check_background"
                | "cancel_background"
                | "subagent_status"
                | "cancel_subagent"
                | "subagent"
                | "delegate_agent"
                | "compact"
                | "read_archive"
        ) && self.role != AgentRole::Main
        {
            return false;
        }
        if category.is_optional() && !self.is_optional_category_enabled(category) {
            return false;
        }
        if let Some(ref only) = self.only_tools {
            let allowed = only.contains(name)
                || (category == ToolCategory::Mcp && self.allow_mcp)
                || (category == ToolCategory::Browser
                    && self.allow_browser
                    && self.browser_enabled);
            if !allowed {
                return false;
            }
        }
        if category == ToolCategory::Mcp && !self.allow_mcp {
            return false;
        }
        if self.read_only
            && mutating
            && name != "bash"
            && !(self.role == AgentRole::Teammate && matches!(name, "submit_plan" | "send_message"))
        {
            return false;
        }
        true
    }

    /// Dispatch-time double check (M07): blocks unadvertised or disabled tools even if the model
    /// hallucinates a tool call directly.
    pub fn check_call(
        &self,
        name: &str,
        category: ToolCategory,
        mutating: bool,
        input: &Value,
    ) -> Result<(), String> {
        if !self.allows_tool(name, category, mutating) {
            if category == ToolCategory::Browser && !self.browser_enabled {
                return Err(format!(
                    "工具 '{name}' 未启用：请在设置中开启「启用 AI 浏览器」后再试。"
                ));
            }
            if self.read_only && mutating {
                return Err(format!("只读/计划模式下禁止调用写入类工具 '{name}'。"));
            }
            return Err(format!("工具 '{name}' 在当前角色或策略下不可用。"));
        }
        if self.read_only && name == "bash" {
            let cmd = input["command"].as_str().unwrap_or_default();
            let bg = input["run_in_background"].as_bool().unwrap_or(false);
            if bg || !is_read_only_shell(cmd) {
                return Err(
                    "只读模式下 bash 仅允许执行前台只读检查命令（如 ls/cat/rg/git status/log/diff）。"
                        .to_string(),
                );
            }
        }
        Ok(())
    }
}

/// Static metadata classification for built-in and dynamic tools.
pub fn classify_tool(name: &str) -> (ToolCategory, bool) {
    if name.starts_with("mcp__") || name == "connect_mcp" {
        return (ToolCategory::Mcp, true);
    }
    match name {
        "create_task" | "update_task" | "claim_task" | "complete_task" => {
            (ToolCategory::Tasks, true)
        }
        "list_tasks" | "get_task" => (ToolCategory::Tasks, false),
        "schedule_cron" | "cancel_cron" => (ToolCategory::Schedule, true),
        "list_crons" => (ToolCategory::Schedule, false),
        "Workflow" | "workflow" => (ToolCategory::Workflow, true),
        "list_teammates" => (ToolCategory::Team, false),
        "spawn_teammate" | "request_plan" | "review_plan" | "submit_plan" | "send_message"
        | "request_shutdown" => (ToolCategory::Team, true),
        "write_file" | "edit_file" | "save_memory" => (ToolCategory::Core, true),
        "create_worktree" | "remove_worktree" => (ToolCategory::Subagent, true),
        "subagent" | "delegate_agent" => (ToolCategory::Subagent, false),
        "browser_click" | "browser_type" | "browser_press_key" => (ToolCategory::Browser, true),
        "browser_navigate" | "browser_snapshot" | "browser_scroll" | "browser_screenshot"
        | "browser_wait" | "browser_back" | "browser_handoff" | "browser_close" => {
            (ToolCategory::Browser, false)
        }
        _ => (ToolCategory::Core, false),
    }
}

pub fn is_browser_tool(name: &str) -> bool {
    classify_tool(name).0 == ToolCategory::Browser
}

#[cfg(test)]
mod tests {
    use super::*;
    use harness_proto::harness::v1::ToolFeaturePolicy;
    use serde_json::json;

    #[test]
    fn collaboration_tools_follow_role_and_switches() {
        let defs = crate::collaboration::definitions();
        assert_eq!(defs.len(), 17);
        let mut access = ToolAccessConfig::default();
        let visible = |cfg: &ToolAccessConfig, name: &str| {
            let (cat, write) = classify_tool(name);
            cfg.check_call(name, cat, write, &json!({})).is_ok()
        };
        assert!(defs.iter().all(|d| !visible(&access, &d.name)));
        access.task_graph_tools_enabled = true;
        assert_eq!(defs.iter().filter(|d| visible(&access, &d.name)).count(), 6);
        access.workflow_tools_enabled = true;
        assert!(visible(&access, "Workflow"));
        access.schedule_tools_enabled = true;
        for name in ["schedule_cron", "cancel_cron", "list_crons"] {
            assert!(visible(&access, name));
        }
        access.team_tools_enabled = true;
        assert!(visible(&access, "review_plan"));
        assert!(!visible(&access, "submit_plan"));
        assert!(defs
            .iter()
            .all(|d| !visible(&access.for_subagent(false), &d.name)));
        access.role = AgentRole::Teammate;
        assert!(visible(&access, "submit_plan"));
        assert!(!visible(&access, "review_plan"));
        assert!(!visible(&access, "spawn_teammate"));
    }

    #[test]
    fn browser_tools_hidden_and_blocked_when_disabled() {
        let policy = ExecutionPolicy::default();
        let cfg = ToolAccessConfig::from_policy(&policy, AgentRole::Main);
        assert!(!cfg.browser_enabled);
        let (cat, mutating) = classify_tool("browser_navigate");
        assert!(!cfg.allows_tool("browser_navigate", cat, mutating));
        let err = cfg
            .check_call(
                "browser_navigate",
                cat,
                mutating,
                &json!({"url": "https://example.com"}),
            )
            .expect_err("must reject disabled browser tool");
        assert!(err.contains("启用 AI 浏览器"));
    }

    #[test]
    fn browser_mutating_tools_blocked_in_readonly_or_plan_mode() {
        let policy = ExecutionPolicy {
            plan_mode: true,
            tool_features: Some(ToolFeaturePolicy {
                browser_enabled: true,
                ..Default::default()
            }),
            ..Default::default()
        };
        let cfg = ToolAccessConfig::from_policy(&policy, AgentRole::Main);
        assert!(cfg.browser_enabled);
        assert!(cfg.read_only);
        let (nav_cat, nav_mut) = classify_tool("browser_navigate");
        let (click_cat, click_mut) = classify_tool("browser_click");
        assert!(cfg.allows_tool("browser_navigate", nav_cat, nav_mut));
        assert!(!cfg.allows_tool("browser_click", click_cat, click_mut));
        assert!(cfg
            .check_call("browser_click", click_cat, click_mut, &json!({"ref": 1}))
            .is_err());
    }
}
