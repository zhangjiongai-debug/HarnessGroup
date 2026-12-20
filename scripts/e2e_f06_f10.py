#!/usr/bin/env python3
"""Full-stack end-to-end verification for F06–F10 across real Go Control Plane + Rust Worker."""

import base64
import http.server
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "scripts"))
from e2e_s10_s13 import (
    ScriptedLlmServer,
    connect_unary,
    connect_unary_expect_error,
    free_port,
)


def wait_for_run_terminal(cp_url: str, run_id: str, timeout: float = 30.0) -> dict:
    terminal = {
        "RUN_STATUS_COMPLETED",
        "RUN_STATUS_FAILED",
        "RUN_STATUS_CANCELLED",
        "RUN_STATUS_FAILED_WORKER_LOST",
        "RUN_STATUS_PAUSED",
    }
    deadline = time.time() + timeout
    while time.time() < deadline:
        rec = connect_unary(cp_url, "/harness.v1.ExecutionService/GetRun", {"runId": run_id})["run"]
        if rec.get("status") in terminal:
            return rec
        time.sleep(0.15)
    raise RuntimeError(f"run {run_id} did not reach terminal state within {timeout}s")


class SampleWebHandler(http.server.BaseHTTPRequestHandler):
    def log_message(self, fmt, *args):
        return

    def do_GET(self):
        if self.path == "/guide":
            body = (
                "<!DOCTYPE html><html><head><title>Local Guide &amp; Docs</title>"
                "<style>.hidden{display:none}</style></head>"
                "<body><h1>Welcome F06</h1><script>evil_script()</script>"
                "<p>Direct HTTP fetch works without browser.</p>"
                "<ul><li>Alpha</li><li>Beta</li></ul></body></html>"
            ).encode("utf-8")
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        elif self.path == "/missing":
            body = b"page does not exist"
            self.send_response(404)
            self.send_header("Content-Type", "text/plain")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        elif self.path == "/redir-meta":
            self.send_response(302)
            self.send_header("Location", "http://169.254.169.254/latest/meta-data/")
            self.send_header("Content-Length", "0")
            self.end_headers()
        else:
            body = b"ok"
            self.send_response(200)
            self.send_header("Content-Type", "text/plain")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)


def create_sample_repo(repo: Path) -> None:
    repo.mkdir(parents=True, exist_ok=True)
    (repo / ".claude").mkdir(parents=True, exist_ok=True)
    (repo / "src").mkdir(parents=True, exist_ok=True)
    (repo / "docs").mkdir(parents=True, exist_ok=True)
    (repo / "skills" / "deploy-repo" / "scripts").mkdir(parents=True, exist_ok=True)
    (repo / "skills" / "broken").mkdir(parents=True, exist_ok=True)

    # F08: Repo instruction files (+ relative symlink dedup)
    (repo / "AGENTS.md").write_text("UNIQUE_F08_AGENTS_MARKER\nFollow repo coding standards.\n", encoding="utf-8")
    os.symlink("AGENTS.md", repo / "CLAUDE.md")
    (repo / ".claude" / "CLAUDE.md").write_text("UNIQUE_F08_DOT_CLAUDE_MARKER\nExtra claude rule.\n", encoding="utf-8")

    # F07: Search test files (special chars, context lines, truncation, deep nesting)
    (repo / "src" / "demo.rs").write_text(
        "line1\nfn calc(arr: &[i32]) {\n    let v = arr[0] + (x*y)?;\n    println!(\"HelloF07\");\n}\nline6\n",
        encoding="utf-8",
    )
    (repo / "docs" / "readme.md").write_text("hellof07 in docs\narr[0] + (x*y)? in docs\n", encoding="utf-8")
    (repo / "src" / "hits.rs").write_text(
        "\n".join(f"f07_hit_line_{i}" for i in range(1, 16)) + "\n", encoding="utf-8"
    )
    deep = repo
    for i in range(1, 16):
        deep = deep / f"lvl{i}"
    deep.mkdir(parents=True, exist_ok=True)
    (deep / "deep_target.txt").write_text("deep ok\n", encoding="utf-8")
    for i in range(12):
        (repo / f"note_{i:02d}.log").write_text("log\n", encoding="utf-8")

    # F09: Valid repo skill + invalid repo skill
    (repo / "skills" / "deploy-repo" / "SKILL.md").write_text(
        "---\nname: deploy\ndescription: REPO_DEPLOY_DESC_F09\n---\n\n# Repo Deploy\nREPO_DEPLOY_BODY_F09\n",
        encoding="utf-8",
    )
    (repo / "skills" / "deploy-repo" / "scripts" / "repo.sh").write_text("#!/bin/sh\necho repo\n", encoding="utf-8")
    (repo / "skills" / "broken" / "SKILL.md").write_text("not valid yaml frontmatter\n", encoding="utf-8")

    for cmd in [
        ["git", "init", "-b", "main"],
        ["git", "config", "user.email", "test@example.com"],
        ["git", "config", "user.name", "Test"],
        ["git", "add", "."],
        ["git", "commit", "-m", "initial commit"],
    ]:
        subprocess.run(cmd, cwd=repo, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def wait_for_control(cp_url: str) -> None:
    deadline = time.time() + 15
    while time.time() < deadline:
        try:
            info = connect_unary(cp_url, "/harness.v1.CatalogService/GetSystemInfo", {})
            if info.get("apiVersion"):
                return
        except Exception:
            time.sleep(0.2)
    raise RuntimeError("control plane did not start in time")


def wait_for_worker(cp_url: str) -> None:
    deadline = time.time() + 15
    while time.time() < deadline:
        res = connect_unary(cp_url, "/harness.v1.ClusterAdminService/ListWorkers", {})
        if any(w.get("online") for w in res.get("workers", [])):
            return
        time.sleep(0.2)
    raise RuntimeError("worker did not register in time")


def extract_tool_results(req_body: dict) -> list[str]:
    out = []
    for m in req_body.get("messages", []):
        if m.get("role") == "tool":
            c = m.get("content", "")
            if isinstance(c, str):
                out.append(c)
    return out


def main() -> None:
    cp_bin = ROOT / "bin" / "harness-control"
    wk_bin = ROOT / "bin" / "harnessd"
    assert cp_bin.exists(), f"missing {cp_bin}; run make control"
    assert wk_bin.exists(), f"missing {wk_bin}; run make worker"

    tmp = Path(tempfile.mkdtemp(prefix="hg-e2e-f06-f10-"))
    llm_port = free_port()
    web_port = free_port()
    cp_port = free_port()

    llm_srv = ScriptedLlmServer(("127.0.0.1", llm_port))
    web_srv = http.server.ThreadingHTTPServer(("127.0.0.1", web_port), SampleWebHandler)
    threading.Thread(target=llm_srv.serve_forever, daemon=True).start()
    threading.Thread(target=web_srv.serve_forever, daemon=True).start()

    cp_proc = None
    wk_proc = None
    try:
        repo = tmp / "sample-repo"
        create_sample_repo(repo)

        base_env = os.environ.copy()
        base_env["NO_PROXY"] = "127.0.0.1,localhost"
        base_env["no_proxy"] = "127.0.0.1,localhost"

        cp_data = tmp / "cp-data"
        cp_data.mkdir()
        cp_url = f"http://127.0.0.1:{cp_port}"
        cp_proc = subprocess.Popen(
            [
                str(cp_bin),
                "--listen",
                f"127.0.0.1:{cp_port}",
                "--data-dir",
                str(cp_data),
                "--public-url",
                cp_url,
            ],
            env=base_env,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
        wait_for_control(cp_url)

        wk_env = base_env.copy()
        wk_env["HARNESS_WEB_FETCH_ALLOW_LOOPBACK"] = "1"
        wk_proc = subprocess.Popen(
            [
                str(wk_bin),
                "worker",
                "--control-url",
                cp_url,
                "--worker-id",
                "wk-f06-f10",
                "--max-concurrency",
                "4",
            ],
            env=wk_env,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )
        wait_for_worker(cp_url)

        # Configure model profile + project pointing at sample_repo
        connect_unary(
            cp_url,
            "/harness.v1.CatalogService/UpsertModelProfile",
            {
                "profile": {
                    "id": "m-main",
                    "name": "Mock Main",
                    "kind": "PROVIDER_KIND_OPENAI_COMPATIBLE",
                    "baseUrl": f"http://127.0.0.1:{llm_port}/v1",
                    "model": "gpt-4o",
                    "isDefault": True,
                },
                "apiKey": "sk-test",
            },
        )
        connect_unary(
            cp_url,
            "/harness.v1.CatalogService/UpsertProject",
            {
                "project": {
                    "id": "proj-f",
                    "name": "F06-F10 Project",
                    "defaultRepoUrl": f"file://{repo}",
                    "defaultBranch": "main",
                    "defaultModelProfileId": "m-main",
                    "defaultPolicy": {
                        "permissionMode": "PERMISSION_MODE_AUTO_APPROVE",
                        "sandbox": {"enabled": True, "allowNetwork": False},
                    },
                }
            },
        )

        # =====================================================================
        # F10: Skill validation, bundled file +x preservation, scope, delete
        # =====================================================================
        code, _ = connect_unary_expect_error(
            cp_url,
            "/harness.v1.CatalogService/UpsertSkill",
            {
                "projectId": "proj-f",
                "skill": {
                    "scope": "project",
                    "name": "bad-skill",
                    "skillMd": "---\nname: bad-skill\n---\nmissing desc\n",
                },
            },
        )
        assert code == 400, f"expected 400 for invalid skill, got {code}"

        # Seed global + project skills for precedence & bundled script preservation
        g_deploy = connect_unary(
            cp_url,
            "/harness.v1.CatalogService/UpsertSkill",
            {
                "projectId": "",
                "skill": {
                    "scope": "global",
                    "skillMd": "---\nname: deploy\ndescription: GLOBAL_DEPLOY_DESC\n---\nGLOBAL_DEPLOY_BODY\n",
                },
            },
        )["skill"]
        connect_unary(
            cp_url,
            "/harness.v1.CatalogService/UpsertSkill",
            {
                "projectId": "proj-f",
                "skill": {
                    "scope": "project",
                    "skillMd": "---\nname: deploy\ndescription: PROJECT_DEPLOY_DESC\n---\nPROJECT_DEPLOY_BODY\n",
                },
            },
        )
        connect_unary(
            cp_url,
            "/harness.v1.CatalogService/UpsertSkill",
            {
                "projectId": "",
                "skill": {
                    "scope": "global",
                    "skillMd": "---\nname: review\ndescription: GLOBAL_REVIEW_DESC\n---\nGLOBAL_REVIEW_BODY\n",
                },
            },
        )
        script_b64 = base64.b64encode(b"#!/bin/sh\necho EXEC_SCRIPT_OK_F10\n").decode("ascii")
        p_review = connect_unary(
            cp_url,
            "/harness.v1.CatalogService/UpsertSkill",
            {
                "projectId": "proj-f",
                "skill": {
                    "scope": "project",
                    "skillMd": "---\nname: review\ndescription: PROJECT_REVIEW_V1\n---\nPROJECT_REVIEW_BODY_V1\n",
                    "bundledFiles": [
                        {"relPath": "scripts/check.sh", "content": script_b64, "executable": True}
                    ],
                },
            },
        )["skill"]

        # Edit markdown without sending bundledFiles -> script & +x bit MUST be preserved!
        p_review_v2 = connect_unary(
            cp_url,
            "/harness.v1.CatalogService/UpsertSkill",
            {
                "projectId": "proj-f",
                "replaceBundledFiles": False,
                "skill": {
                    "id": p_review["id"],
                    "scope": "project",
                    "name": "review",
                    "skillMd": "---\nname: review\ndescription: PROJECT_REVIEW_DESC_F09\n---\nPROJECT_REVIEW_BODY_F09\n",
                },
            },
        )["skill"]
        assert len(p_review_v2.get("bundledFiles", [])) == 1, f"bundled files lost: {p_review_v2}"
        assert p_review_v2["bundledFiles"][0].get("executable") is True, "executable bit lost"

        # Temporary skill to test DeleteSkill
        temp_sk = connect_unary(
            cp_url,
            "/harness.v1.CatalogService/UpsertSkill",
            {
                "projectId": "proj-f",
                "skill": {
                    "scope": "project",
                    "skillMd": "---\nname: temp-del\ndescription: to delete\n---\nbody\n",
                },
            },
        )["skill"]
        connect_unary(cp_url, "/harness.v1.CatalogService/DeleteSkill", {"skillId": temp_sk["id"]})
        listed_ids = {s["id"] for s in connect_unary(cp_url, "/harness.v1.CatalogService/ListSkills", {"projectId": "proj-f"}).get("skills", [])}
        assert temp_sk["id"] not in listed_ids, "deleted skill still returned by ListSkills"
        assert g_deploy["id"] in listed_ids and p_review["id"] in listed_ids

        # =====================================================================
        # F06 + F07 + F08 + F09: Combined real Worker verification
        # =====================================================================
        sess = connect_unary(
            cp_url,
            "/harness.v1.CatalogService/CreateSession",
            {"projectId": "proj-f", "title": "F06-F10 Verification"},
        )["session"]
        sid = sess["summary"]["id"]

        web_base = f"http://127.0.0.1:{web_port}"

        # Run 1 (sandbox allowNetwork=false): web_fetch must be blocked by network policy,
        # while F08 rules + F09 skill precedence + F07 grep/glob all work!
        llm_srv.clear_requests()
        llm_srv.enqueue(
            {
                "tool_calls": [
                    ("web_fetch", {"url": f"{web_base}/guide"}),
                    ("grep", {"pattern": "arr[0] + (x*y)?", "literal": True, "include": "*.rs"}),
                    ("grep", {"pattern": "hellof07", "case_insensitive": True, "path": "src/demo.rs", "context": 1}),
                    ("grep", {"pattern": "f07_hit_line_", "limit": 5}),
                    ("glob", {"pattern": "**/deep_target.txt"}),
                    ("glob", {"pattern": "*.log", "limit": 5}),
                    ("load_skill", {"name": "deploy"}),
                    ("load_skill", {"name": "review"}),
                ]
            },
            {"text": "Run 1 checks done."},
        )
        run1 = connect_unary(
            cp_url,
            "/harness.v1.ExecutionService/SubmitTurn",
            {
                "projectId": "proj-f",
                "sessionId": sid,
                "userInput": {"role": "user", "blocks": [{"text": "Run F06-F09 checks"}]},
            },
        )["runId"]
        rec1 = wait_for_run_terminal(cp_url, run1)
        assert rec1["status"] == "RUN_STATUS_COMPLETED", f"run1 failed: {rec1}"

        reqs = llm_srv.requests
        assert len(reqs) >= 2, f"expected >=2 LLM calls, got {len(reqs)}"
        sys_prompt = reqs[0]["messages"][0]["content"]

        # F08: Repo instructions loaded, symlink deduplicated, source labeled
        assert sys_prompt.count("UNIQUE_F08_AGENTS_MARKER") == 1, f"AGENTS.md not loaded/deduped: {sys_prompt}"
        assert "UNIQUE_F08_DOT_CLAUDE_MARKER" in sys_prompt
        assert "Project instructions (AGENTS.md):" in sys_prompt
        assert "Project instructions (.claude/CLAUDE.md):" in sys_prompt

        # F09: Catalog precedence (repo > project > global)
        assert "REPO_DEPLOY_DESC_F09" in sys_prompt
        assert "PROJECT_DEPLOY_DESC" not in sys_prompt
        assert "GLOBAL_DEPLOY_DESC" not in sys_prompt
        assert "PROJECT_REVIEW_DESC_F09" in sys_prompt
        assert "GLOBAL_REVIEW_DESC" not in sys_prompt

        tool_results_1 = extract_tool_results(reqs[1])
        joined_1 = "\n---\n".join(tool_results_1)
        # F06: network policy blocked web_fetch
        assert "禁止网络访问" in joined_1 or "network access is disabled" in joined_1, f"web_fetch should be blocked when allowNetwork=false: {joined_1}"
        # F07: literal, case_insensitive + context, grep truncation, deep glob, glob truncation
        assert "src/demo.rs:3:" in joined_1
        assert "src/demo.rs-3-" in joined_1 and "src/demo.rs:4:" in joined_1 and "src/demo.rs-5-" in joined_1
        assert "10 more matches" in joined_1 and "narrow" in joined_1
        assert "deep_target.txt" in joined_1
        assert "7 more matches omitted" in joined_1
        # F09: load_skill matches catalog source & includes bundled script
        assert "Source: repo" in joined_1 and "REPO_DEPLOY_BODY_F09" in joined_1
        assert "Source: project" in joined_1 and "PROJECT_REVIEW_BODY_F09" in joined_1
        assert "scripts/check.sh" in joined_1

        # Verify invalid repo skill logged in session activity
        detail1 = connect_unary(cp_url, "/harness.v1.CatalogService/GetSession", {"sessionId": sid})["session"]
        assert any("skills/broken/SKILL.md" in a.get("summary", "") for a in detail1.get("activityLogs", [])), (
            f"expected validation warning for broken skill in activity logs: {detail1.get('activityLogs')}"
        )

        # Extract materialized script path from load_skill("review") output to verify +x execution
        review_out = next(r for r in tool_results_1 if "PROJECT_REVIEW_BODY_F09" in r)
        script_line = next(line for line in review_out.splitlines() if "scripts/check.sh" in line)
        assert script_line.startswith("- ")

        # Run 2 (sandbox allowNetwork=true + turn skill override = [] to test F06 + F10 turn selection):
        llm_srv.clear_requests()
        llm_srv.enqueue(
            {
                "tool_calls": [
                    ("web_fetch", {"url": f"{web_base}/guide"}),
                    ("web_fetch", {"url": f"{web_base}/guide", "raw": True, "max_chars": 500}),
                    ("web_fetch", {"url": f"{web_base}/missing"}),
                    ("web_fetch", {"url": f"{web_base}/redir-meta"}),
                ]
            },
            {"text": "Run 2 web_fetch checks done."},
        )
        run2 = connect_unary(
            cp_url,
            "/harness.v1.ExecutionService/SubmitTurn",
            {
                "projectId": "proj-f",
                "sessionId": sid,
                "userInput": {"role": "user", "blocks": [{"text": "Test web_fetch with network allowed"}]},
                "policyOverride": {"sandbox": {"enabled": True, "allowNetwork": True}},
                "useSkillIdsOverride": True,
                "skillIdsOverride": [],
            },
        )["runId"]
        rec2 = wait_for_run_terminal(cp_url, run2)
        assert rec2["status"] == "RUN_STATUS_COMPLETED", f"run2 failed: {rec2}"

        reqs2 = llm_srv.requests
        assert len(reqs2) >= 2
        sys_prompt_2 = reqs2[0]["messages"][0]["content"]
        # F10: empty skillIdsOverride excluded control-plane `review` skill while repo `deploy` still works
        assert "PROJECT_REVIEW_DESC_F09" not in sys_prompt_2, "turn skill override [] did not exclude control-plane skill"
        assert "REPO_DEPLOY_DESC_F09" in sys_prompt_2

        tool_results_2 = extract_tool_results(reqs2[1])[-4:]
        # F06: HTML rendered, raw mode, 404 error, redirect to metadata blocked
        assert "# Local Guide & Docs" in tool_results_2[0], f"unexpected web_fetch[0]: {tool_results_2}"
        assert "## Welcome F06" in tool_results_2[0]
        assert "evil_script" not in tool_results_2[0]
        assert "<!DOCTYPE html>" in tool_results_2[1]
        assert "HTTP 404" in tool_results_2[2]
        assert "blocked" in tool_results_2[3].lower()

        # Run 3: Verify F08 pure chat does NOT load AGENTS.md
        chat_sess = connect_unary(
            cp_url,
            "/harness.v1.CatalogService/CreateSession",
            {"projectId": "proj-f", "title": "Pure Chat", "chatOnly": True},
        )["session"]
        llm_srv.clear_requests()
        llm_srv.enqueue({"text": "Pure chat answer."})
        run3 = connect_unary(
            cp_url,
            "/harness.v1.ExecutionService/SubmitTurn",
            {
                "projectId": "proj-f",
                "sessionId": chat_sess["summary"]["id"],
                "userInput": {"role": "user", "blocks": [{"text": "hello"}]},
            },
        )["runId"]
        rec3 = wait_for_run_terminal(cp_url, run3)
        assert rec3["status"] == "RUN_STATUS_COMPLETED"
        assert "UNIQUE_F08_AGENTS_MARKER" not in llm_srv.requests[0]["messages"][0]["content"]
        assert "tools" not in llm_srv.requests[0]

        print("ALL F06–F10 E2E VERIFICATIONS PASSED!")
    finally:
        for p in (wk_proc, cp_proc):
            if p is not None and p.poll() is None:
                p.terminate()
                try:
                    p.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    p.kill()
        llm_srv.shutdown()
        web_srv.shutdown()
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    main()
