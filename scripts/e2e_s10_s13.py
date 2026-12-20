#!/usr/bin/env python3
"""Full-stack end-to-end verification for S10–S13 across real Go Control Plane + Rust Worker."""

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
from e2e_verify import connect_unary as _connect_unary


def connect_unary(base_url: str, proc: str, payload: dict) -> dict:
    if not proc.startswith("/"):
        proc = "/" + proc
    return _connect_unary(base_url, proc, payload)


def connect_unary_expect_error(base_url: str, proc: str, payload: dict) -> tuple[int, dict]:
    if not proc.startswith("/"):
        proc = "/" + proc
    req = urllib.request.Request(
        base_url + proc,
        data=json.dumps(payload).encode("utf-8"),
        headers={"Content-Type": "application/json", "Connect-Protocol-Version": "1"},
        method="POST",
    )
    try:
        with urllib.request.urlopen(req, timeout=15) as resp:
            raise AssertionError(f"expected error for {proc}, got HTTP {resp.status}: {resp.read()}")
    except urllib.error.HTTPError as e:
        raw = e.read().decode("utf-8", errors="replace")
        try:
            body = json.loads(raw)
        except Exception:
            body = {"raw": raw}
        return e.code, body


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


class ScriptedLlmServer(http.server.ThreadingHTTPServer):
    allow_reuse_address = True

    def __init__(self, addr):
        super().__init__(addr, ScriptedLlmHandler)
        self.queue = []
        self.requests = []
        self.lock = threading.Lock()

    def enqueue(self, *responses):
        with self.lock:
            self.queue.extend(responses)

    def clear_requests(self):
        with self.lock:
            self.requests.clear()

    def next_response(self, req_body):
        with self.lock:
            self.requests.append(req_body)
            if not self.queue:
                return {"text": "ok"}
            return self.queue.pop(0)


class ScriptedLlmHandler(http.server.BaseHTTPRequestHandler):
    def log_message(self, fmt, *args):
        return

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        raw = self.rfile.read(length) if length > 0 else b"{}"
        req_body = json.loads(raw.decode("utf-8"))
        spec = self.server.next_response(req_body)

        if spec.get("status", 200) != 200:
            self.send_response(spec["status"])
            self.end_headers()
            self.wfile.write(spec.get("error", "error").encode("utf-8"))
            return

        text = spec.get("text", "")
        tool_calls = spec.get("tool_calls", [])
        usage = spec.get("usage", {"prompt_tokens": 120, "completion_tokens": 30})
        stream = bool(req_body.get("stream", False))

        if not stream:
            msg = {"role": "assistant", "content": text}
            if tool_calls:
                msg["tool_calls"] = [
                    {
                        "id": f"call_{i}",
                        "type": "function",
                        "function": {"name": name, "arguments": json.dumps(args)},
                    }
                    for i, (name, args) in enumerate(tool_calls)
                ]
            payload = {
                "id": "chatcmpl-mock",
                "object": "chat.completion",
                "choices": [{"index": 0, "message": msg, "finish_reason": "tool_calls" if tool_calls else "stop"}],
                "usage": usage,
            }
            data = json.dumps(payload).encode("utf-8")
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
            return

        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Cache-Control", "no-cache")
        self.end_headers()

        def emit(chunk):
            self.wfile.write(("data: " + json.dumps(chunk) + "\n\n").encode("utf-8"))
            self.wfile.flush()

        if text:
            emit({"choices": [{"delta": {"content": text}, "finish_reason": None}]})
        for i, (name, args) in enumerate(tool_calls):
            emit(
                {
                    "choices": [
                        {
                            "delta": {
                                "tool_calls": [
                                    {
                                        "index": i,
                                        "id": f"call_{i}",
                                        "type": "function",
                                        "function": {"name": name, "arguments": json.dumps(args)},
                                    }
                                ]
                            },
                            "finish_reason": None,
                        }
                    ]
                }
            )
        emit(
            {
                "choices": [{"delta": {}, "finish_reason": "tool_calls" if tool_calls else "stop"}],
                "usage": usage,
            }
        )
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()


def wait_run_terminal(base_url: str, run_id: str, timeout: float = 25.0) -> dict:
    deadline = time.time() + timeout
    while time.time() < deadline:
        rec = connect_unary(base_url, "/harness.v1.ExecutionService/GetRun", {"runId": run_id})["run"]
        status = rec.get("status", "")
        if status in (
            "RUN_STATUS_COMPLETED",
            "RUN_STATUS_FAILED",
            "RUN_STATUS_CANCELLED",
            "RUN_STATUS_PAUSED",
            "RUN_STATUS_FAILED_WORKER_LOST",
        ):
            return rec
        time.sleep(0.1)
    raise TimeoutError(f"run {run_id} did not terminate")


def main():
    tmp = Path(tempfile.mkdtemp(prefix="hg-e2e-s10-s13-"))
    cp_proc = None
    wk_proc = None
    llm_srv = None
    try:
        # 1. Init a local git repository for project binding test.
        repo_dir = tmp / "demo-repo"
        repo_dir.mkdir()
        subprocess.run(["git", "init", "-b", "main"], cwd=repo_dir, check=True, stdout=subprocess.DEVNULL)
        subprocess.run(["git", "config", "user.email", "test@example.com"], cwd=repo_dir, check=True)
        subprocess.run(["git", "config", "user.name", "Test"], cwd=repo_dir, check=True)
        (repo_dir / "hello.txt").write_text("REPO_CONTENT_S10\n", encoding="utf-8")
        subprocess.run(["git", "add", "."], cwd=repo_dir, check=True)
        subprocess.run(["git", "commit", "-m", "init"], cwd=repo_dir, check=True, stdout=subprocess.DEVNULL)

        # 2. Start mock LLM server, Control Plane, and Worker.
        llm_port = free_port()
        llm_srv = ScriptedLlmServer(("127.0.0.1", llm_port))
        threading.Thread(target=llm_srv.serve_forever, daemon=True).start()
        llm_url = f"http://127.0.0.1:{llm_port}/v1"

        cp_port = free_port()
        cp_url = f"http://127.0.0.1:{cp_port}"
        cp_bin = ROOT / "bin" / "harness-control"
        wk_bin = ROOT / "bin" / "harnessd"
        assert cp_bin.exists() and wk_bin.exists(), "Build control and worker binaries first"

        cp_data = tmp / "cp-data"
        cp_data.mkdir()
        proc_env = dict(os.environ)
        proc_env["NO_PROXY"] = "127.0.0.1,localhost"
        cp_proc = subprocess.Popen(
            [str(cp_bin), "--listen", f"127.0.0.1:{cp_port}", "--data-dir", str(cp_data), "--public-url", cp_url],
            env=proc_env,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
        cp_ready = False
        for _ in range(50):
            try:
                urllib.request.urlopen(cp_url + "/healthz", timeout=1).read()
                cp_ready = True
                break
            except Exception:
                time.sleep(0.1)
        assert cp_ready, "control plane did not become ready"

        wk_proc = subprocess.Popen(
            [str(wk_bin), "worker", "--control-url", cp_url, "--worker-id", "worker-s10-s13", "--max-concurrency", "4"],
            env=proc_env,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
        wk_ready = False
        for _ in range(50):
            workers = connect_unary(cp_url, "/harness.v1.ClusterAdminService/ListWorkers", {}).get("workers", [])
            if any(w.get("online") for w in workers):
                wk_ready = True
                break
            time.sleep(0.1)
        assert wk_ready, f"worker did not register online; stderr={wk_proc.stderr.read().decode(errors='replace') if wk_proc.poll() is not None else 'still running'}"

        # Register main & auxiliary model profiles.
        connect_unary(
            cp_url,
            "/harness.v1.CatalogService/UpsertModelProfile",
            {
                "profile": {
                    "id": "main-p",
                    "name": "MainMock",
                    "kind": "PROVIDER_KIND_OPENAI_COMPATIBLE",
                    "baseUrl": llm_url,
                    "model": "mock-main",
                    "stream": True,
                    "isDefault": True,
                },
                "apiKey": "sk-mock",
            },
        )
        connect_unary(
            cp_url,
            "/harness.v1.CatalogService/UpsertModelProfile",
            {
                "profile": {
                    "id": "aux-p",
                    "name": "AuxMock",
                    "kind": "PROVIDER_KIND_OPENAI_COMPATIBLE",
                    "baseUrl": llm_url,
                    "model": "mock-aux",
                    "stream": False,
                },
                "apiKey": "sk-aux",
            },
        )

        # Register project with Git repo, custom prompt, memory, and skill.
        connect_unary(
            cp_url,
            "/harness.v1.CatalogService/UpsertProject",
            {
                "project": {
                    "id": "proj-s10",
                    "name": "DemoRepo",
                    "defaultRepoUrl": str(repo_dir),
                    "defaultBranch": "main",
                    "defaultPolicy": {
                        "permissionMode": "PERMISSION_MODE_AUTO_APPROVE",
                        "customSystemPrompt": "UNIQUE_PROJECT_RULE_S10",
                    },
                }
            },
        )
        connect_unary(
            cp_url,
            "/harness.v1.CatalogService/UpsertMemory",
            {
                "projectId": "proj-s10",
                "memory": {
                    "slug": "mem-1",
                    "name": "Project Rule",
                    "memoryType": "project",
                    "description": "UNIQUE_MEMORY_S10",
                    "body": "Always test",
                },
            },
        )
        connect_unary(
            cp_url,
            "/harness.v1.CatalogService/UpsertSkill",
            {
                "projectId": "proj-s10",
                "skill": {
                    "id": "sk-1",
                    "scope": "project",
                    "name": "demo-skill",
                    "description": "UNIQUE_SKILL_S10",
                    "skillMd": "Skill body",
                },
            },
        )

        # =====================================================================
        # S10: Pure chat (0 tools, no repo, no rules/skills/memories) -> idle bind project
        # =====================================================================
        s10_sess = connect_unary(
            cp_url,
            "/harness.v1.CatalogService/CreateSession",
            {"projectId": "proj-s10", "title": "新会话", "chatOnly": True},
        )["session"]
        sid10 = s10_sess["summary"]["id"]
        assert s10_sess["summary"]["chatOnly"] is True

        llm_srv.clear_requests()
        llm_srv.enqueue({"text": "你好，这是纯聊天回复。", "usage": {"prompt_tokens": 50, "completion_tokens": 12}})
        r1 = connect_unary(
            cp_url,
            "/harness.v1.ExecutionService/SubmitTurn",
            {
                "projectId": "proj-s10",
                "sessionId": sid10,
                "userInput": {"role": "user", "blocks": [{"text": "纯聊天问候"}]},
            },
        )["runId"]
        rec1 = wait_run_terminal(cp_url, r1)
        assert rec1["status"] == "RUN_STATUS_COMPLETED", rec1
        assert len(llm_srv.requests) == 1
        chat_req = llm_srv.requests[0]
        assert not chat_req.get("tools"), f"chat-only must send 0 tools, got {chat_req.get('tools')}"
        chat_sys = chat_req["messages"][0]["content"]
        assert "UNIQUE_PROJECT_RULE_S10" not in chat_sys
        assert "UNIQUE_MEMORY_S10" not in chat_sys
        assert "UNIQUE_SKILL_S10" not in chat_sys

        # Idle bind to proj-s10 -> preserves conversation history and unlocks repo + tools + rules!
        bound_sum = connect_unary(
            cp_url,
            "/harness.v1.CatalogService/UpdateSession",
            {"sessionId": sid10, "projectId": "proj-s10", "chatOnly": False},
        )["summary"]
        assert bound_sum.get("chatOnly", False) is False
        assert bound_sum["projectId"] == "proj-s10"

        llm_srv.clear_requests()
        llm_srv.enqueue(
            {"text": "", "tool_calls": [("read_file", {"path": "hello.txt"})], "usage": {"prompt_tokens": 200, "completion_tokens": 20}},
            {"text": "已读取仓库文件 REPO_CONTENT_S10。", "usage": {"prompt_tokens": 260, "completion_tokens": 25}},
        )
        r2 = connect_unary(
            cp_url,
            "/harness.v1.ExecutionService/SubmitTurn",
            {
                "projectId": "proj-s10",
                "sessionId": sid10,
                "userInput": {"role": "user", "blocks": [{"text": "读取 hello.txt"}]},
            },
        )["runId"]
        rec2 = wait_run_terminal(cp_url, r2)
        assert rec2["status"] == "RUN_STATUS_COMPLETED", rec2
        bound_req = llm_srv.requests[0]
        assert len(bound_req.get("tools", [])) >= 6, "bound project should expose tools"
        bound_sys = bound_req["messages"][0]["content"]
        assert "UNIQUE_PROJECT_RULE_S10" in bound_sys
        assert "UNIQUE_MEMORY_S10" in bound_sys
        assert "UNIQUE_SKILL_S10" in bound_sys
        # Verify earlier pure-chat conversation history is preserved in the request!
        assert "纯聊天问候" in json.dumps(bound_req["messages"], ensure_ascii=False)
        assert "REPO_CONTENT_S10" in json.dumps(llm_srv.requests[1]["messages"], ensure_ascii=False)
        print("S10 E2E passed: chat-only 0 tools + idle project binding with preserved history!")

        # =====================================================================
        # S11: Cross-client plan mode & goal state (MET goal never re-triggers)
        # =====================================================================
        s11_sess = connect_unary(
            cp_url,
            "/harness.v1.CatalogService/CreateSession",
            {"projectId": "proj-s10", "title": "新会话"},
        )["session"]
        sid11 = s11_sess["summary"]["id"]

        # Client A enables plan mode.
        connect_unary(cp_url, "/harness.v1.CatalogService/UpdateSession", {"sessionId": sid11, "planMode": True})
        llm_srv.clear_requests()
        llm_srv.enqueue({"text": "方案：1. 修改文件；2. 验证。"})
        r_plan = connect_unary(
            cp_url,
            "/harness.v1.ExecutionService/SubmitTurn",
            {"projectId": "proj-s10", "sessionId": sid11, "userInput": {"role": "user", "blocks": [{"text": "给出方案"}]}},
        )["runId"]
        assert wait_run_terminal(cp_url, r_plan)["status"] == "RUN_STATUS_COMPLETED"

        # Client B reads session and sees planMode=true & planPendingApproval=true.
        det11 = connect_unary(cp_url, "/harness.v1.CatalogService/GetSession", {"sessionId": sid11})["session"]
        assert det11["summary"]["planMode"] is True and det11["summary"]["planPendingApproval"] is True

        # Client B approves plan and sets a goal.
        connect_unary(
            cp_url,
            "/harness.v1.CatalogService/UpdateSession",
            {"sessionId": sid11, "planMode": False, "goalCondition": "确认 hello.txt 存在"},
        )
        llm_srv.clear_requests()
        # Main model also serves as fallback evaluator: 2 calls -> must record 2 UsageRecords (MAIN + EVALUATOR)!
        llm_srv.enqueue(
            {"text": "已确认 hello.txt 存在。", "usage": {"prompt_tokens": 180, "completion_tokens": 22}},
            {"text": '{"ok":true,"reason":"hello.txt 已确认","impossible":false}', "usage": {"prompt_tokens": 150, "completion_tokens": 18}},
        )
        r_goal = connect_unary(
            cp_url,
            "/harness.v1.ExecutionService/SubmitTurn",
            {"projectId": "proj-s10", "sessionId": sid11, "userInput": {"role": "user", "blocks": [{"text": "按计划执行"}]}},
        )["runId"]
        assert wait_run_terminal(cp_url, r_goal)["status"] == "RUN_STATUS_COMPLETED"

        det11_met = connect_unary(cp_url, "/harness.v1.CatalogService/GetSession", {"sessionId": sid11})["session"]
        assert det11_met["summary"]["goalStatus"] == "GOAL_STATUS_MET", det11_met["summary"]
        assert len(det11_met.get("goalReviewEntries", [])) == 1
        goal_run_usages = [u for u in det11_met["usageRecords"] if u.get("runId") == r_goal]
        cats = [u.get("category") for u in goal_run_usages]
        assert "USAGE_CATEGORY_MAIN" in cats and "USAGE_CATEGORY_EVALUATOR" in cats, f"expected MAIN + EVALUATOR, got {cats}"

        # Client C sends another turn: already-MET goal MUST NOT trigger evaluator again!
        llm_srv.clear_requests()
        llm_srv.enqueue({"text": "好的，不客气。"})
        r_after_met = connect_unary(
            cp_url,
            "/harness.v1.ExecutionService/SubmitTurn",
            {"projectId": "proj-s10", "sessionId": sid11, "userInput": {"role": "user", "blocks": [{"text": "谢谢"}]}},
        )["runId"]
        assert wait_run_terminal(cp_url, r_after_met)["status"] == "RUN_STATUS_COMPLETED"
        assert len(llm_srv.requests) == 1, f"MET goal must not trigger evaluator again; got {len(llm_srv.requests)} calls"
        print("S11 E2E passed: cross-client plan approval, server-held goal & MET non-retrigger!")

        # =====================================================================
        # S12 & S13: Auto-title (auxiliary model + manual lock + failure fallback),
        #            DuplicateSession, and compaction preserving historical usage + activity logs
        # =====================================================================
        llm_srv.clear_requests()
        llm_srv.enqueue({"text": "验证仓库文件与目标", "usage": {"prompt_tokens": 90, "completion_tokens": 11}})
        t_resp = connect_unary(
            cp_url,
            "/harness.v1.CatalogService/GenerateSessionTitle",
            {"sessionId": sid11, "runId": r_goal, "auxiliaryModelProfileId": "aux-p"},
        )
        assert t_resp["updated"] is True and t_resp["summary"]["title"] == "验证仓库文件与目标", t_resp
        assert t_resp["usageRecord"]["category"] == "USAGE_CATEGORY_TITLE"
        assert t_resp["usageRecord"]["runId"] == r_goal and t_resp["usageRecord"]["sessionId"] == sid11
        assert llm_srv.requests[0]["model"] == "mock-aux"

        # Failure preserves old title!
        llm_srv.clear_requests()
        llm_srv.enqueue({"status": 500, "error": "boom"})
        t_fail = connect_unary(
            cp_url,
            "/harness.v1.CatalogService/GenerateSessionTitle",
            {"sessionId": sid11, "auxiliaryModelProfileId": "aux-p"},
        )
        assert t_fail.get("updated", False) is False and t_fail["summary"]["title"] == "验证仓库文件与目标"

        # Manual rename locks manual_title; subsequent GenerateSessionTitle must not overwrite!
        connect_unary(cp_url, "/harness.v1.CatalogService/UpdateSession", {"sessionId": sid11, "title": "人工固定标题"})
        llm_srv.clear_requests()
        t_locked = connect_unary(
            cp_url,
            "/harness.v1.CatalogService/GenerateSessionTitle",
            {"sessionId": sid11, "auxiliaryModelProfileId": "aux-p"},
        )
        assert t_locked.get("updated", False) is False and t_locked["summary"]["title"] == "人工固定标题"
        assert len(llm_srv.requests) == 0

        # Manual compaction: must preserve ALL pre-compaction usage + append USAGE_CATEGORY_COMPACTION!
        before_comp = connect_unary(cp_url, "/harness.v1.CatalogService/GetSession", {"sessionId": sid11})["session"]
        pre_usage_count = len(before_comp["usageRecords"])
        llm_srv.clear_requests()
        llm_srv.enqueue({"text": "压缩后的摘要：已完成方案、目标验证与文件确认。", "usage": {"prompt_tokens": 310, "completion_tokens": 45}})
        r_comp = connect_unary(
            cp_url,
            "/harness.v1.ExecutionService/SubmitTurn",
            {
                "projectId": "proj-s10",
                "sessionId": sid11,
                "compactContext": True,
                "lightweightModelProfileId": "aux-p",
            },
        )["runId"]
        assert wait_run_terminal(cp_url, r_comp)["status"] == "RUN_STATUS_COMPLETED"
        after_comp = connect_unary(cp_url, "/harness.v1.CatalogService/GetSession", {"sessionId": sid11})["session"]
        assert len(after_comp["usageRecords"]) == pre_usage_count + 1
        assert after_comp["usageRecords"][-1]["category"] == "USAGE_CATEGORY_COMPACTION"
        assert after_comp["usageRecords"][-1]["runId"] == r_comp
        act_cats = {a.get("category") for a in after_comp.get("activityLogs", [])}
        assert "ACTIVITY_CATEGORY_COMPACTION" in act_cats
        assert "ACTIVITY_CATEGORY_GOAL" in act_cats
        assert "ACTIVITY_CATEGORY_TITLE" in act_cats

        # Duplicate session: independent copy with history & compacted state, no active run or grants!
        dup = connect_unary(cp_url, "/harness.v1.CatalogService/DuplicateSession", {"sessionId": sid11})["session"]
        assert dup["summary"]["id"] != sid11
        assert dup["summary"]["title"] == "人工固定标题 副本"
        assert dup["summary"].get("activeRunId", "") == ""
        assert len(dup.get("sessionGrants", [])) == 0
        assert len(dup["messages"]) == len(after_comp["messages"])
        assert len(dup["usageRecords"]) == len(after_comp["usageRecords"])
        print("S12 & S13 E2E passed: auto-title, manual lock, failure fallback, duplicate session, compaction usage & activity logs!")
        print("ALL S10–S13 E2E TESTS PASSED!")
    finally:
        if wk_proc:
            wk_proc.terminate()
            wk_proc.wait(timeout=5)
        if cp_proc:
            cp_proc.terminate()
            cp_proc.wait(timeout=5)
        if llm_srv:
            llm_srv.shutdown()
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    main()
