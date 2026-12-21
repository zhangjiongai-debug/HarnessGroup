#!/usr/bin/env python3
"""End-to-end verification for X01 (ACP config, detect, test, delegate) & X02 (ACP governance, worktree, audit)."""
import json
import os
import re
import socket
import stat
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CONTROL_BIN = os.path.join(ROOT, "bin", "harness-control")
WORKER_BIN = os.path.join(ROOT, "bin", "harnessd")


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def post_json(url, payload):
    data = json.dumps(payload).encode("utf-8")
    req = urllib.request.Request(url, data=data, headers={"Content-Type": "application/json"}, method="POST")
    with urllib.request.urlopen(req, timeout=30) as resp:
        return json.loads(resp.read().decode("utf-8"))


class MockModel:
    def __init__(self):
        self.queue = []
        self.requests = []
        self.lock = threading.Lock()

    def enqueue(self, *items):
        with self.lock:
            self.queue.extend(items)

    def start(self):
        port = free_port()
        model = self

        class Handler(BaseHTTPRequestHandler):
            def log_message(self, *args):
                pass

            def do_POST(self):
                length = int(self.headers.get("Content-Length", "0"))
                raw = self.rfile.read(length)
                body = json.loads(raw.decode("utf-8"))
                with model.lock:
                    model.requests.append(body)
                    item = model.queue.pop(0) if model.queue else {"text": "done"}
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.end_headers()
                if "tool_calls" in item:
                    tcs = []
                    for idx, (name, args) in enumerate(item["tool_calls"]):
                        tcs.append({
                            "index": idx,
                            "id": f"call_{len(model.requests)}_{idx}",
                            "type": "function",
                            "function": {"name": name, "arguments": json.dumps(args)},
                        })
                    chunk = {"choices": [{"delta": {"tool_calls": tcs}, "finish_reason": None}]}
                    self.wfile.write(f"data: {json.dumps(chunk)}\n\n".encode())
                    end = {"choices": [{"delta": {}, "finish_reason": "tool_calls"}],
                           "usage": {"prompt_tokens": 50, "completion_tokens": 20}}
                    self.wfile.write(f"data: {json.dumps(end)}\n\n".encode())
                else:
                    chunk = {"choices": [{"delta": {"content": item.get("text", "ok")}, "finish_reason": None}]}
                    self.wfile.write(f"data: {json.dumps(chunk)}\n\n".encode())
                    end = {"choices": [{"delta": {}, "finish_reason": "stop"}],
                           "usage": {"prompt_tokens": 40, "completion_tokens": 15}}
                    self.wfile.write(f"data: {json.dumps(end)}\n\n".encode())
                self.wfile.write(b"data: [DONE]\n\n")
                self.wfile.flush()

        srv = ThreadingHTTPServer(("127.0.0.1", port), Handler)
        t = threading.Thread(target=srv.serve_forever, daemon=True)
        t.start()
        return srv, f"http://127.0.0.1:{port}/v1"


def write_mock_acp(path):
    code = r'''#!/usr/bin/env python3
import json, os, sys

def send(obj):
    sys.stdout.write(json.dumps(obj) + "\n")
    sys.stdout.flush()

req_id = 500
def call_client(method, params):
    global req_id
    req_id += 1
    cid = req_id
    send({"jsonrpc": "2.0", "id": cid, "method": method, "params": params})
    while True:
        line = sys.stdin.readline()
        if not line:
            raise EOFError("eof")
        msg = json.loads(line)
        if msg.get("id") == cid and "method" not in msg:
            return msg.get("result", {}) if "error" not in msg else {"_error": msg["error"]}

sessions = {}
counter = 0

for raw in sys.stdin:
    raw = raw.strip()
    if not raw:
        continue
    msg = json.loads(raw)
    mid = msg.get("id")
    method = msg.get("method")
    params = msg.get("params") or {}
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": mid, "result": {
            "protocolVersion": 1,
            "agentCapabilities": {"loadSession": True},
            "agentInfo": {"name": "mock-acp-cli", "version": "2.0"},
            "authMethods": [{"id": "api-key", "name": "API Key"}],
        }})
    elif method == "session/new":
        counter += 1
        sid = f"ext_sess_{counter}"
        sessions[sid] = {"mcp": params.get("mcpServers", []), "mode": "default", "loaded": False}
        send({"jsonrpc": "2.0", "id": mid, "result": {"sessionId": sid, "modes": {"currentModeId": "default"}}})
    elif method == "session/load":
        sid = params.get("sessionId")
        sessions[sid] = {"mcp": params.get("mcpServers", []), "mode": "default", "loaded": True}
        send({"jsonrpc": "2.0", "id": mid, "result": {"loaded": True}})
    elif method == "session/set_mode":
        sid = params.get("sessionId")
        if sid in sessions:
            sessions[sid]["mode"] = params.get("modeId", "default")
        send({"jsonrpc": "2.0", "id": mid, "result": {}})
    elif method == "session/prompt":
        sid = params.get("sessionId")
        s = sessions[sid]
        prompt = params.get("prompt", [{}])[0].get("text", "")
        if "FULL_FLOW" in prompt:
            send({"jsonrpc": "2.0", "method": "session/update", "params": {
                "sessionId": sid,
                "update": {"sessionUpdate": "tool_call", "toolCallId": "t1", "title": "write report", "kind": "edit", "status": "running"},
            }})
            call_client("fs/write_text_file", {"sessionId": sid, "path": "report.txt", "content": "alpha\nbeta\ngamma\n"})
            r = call_client("fs/read_text_file", {"sessionId": sid, "path": "report.txt", "line": 2, "limit": 1})
            t = call_client("terminal/create", {"sessionId": sid, "command": "printf", "args": ["hello_acp_world"], "outputByteLimit": 9})
            tid = t["terminalId"]
            call_client("terminal/wait_for_exit", {"sessionId": sid, "terminalId": tid})
            tout = call_client("terminal/output", {"sessionId": sid, "terminalId": tid})
            call_client("terminal/release", {"sessionId": sid, "terminalId": tid})
            send({"jsonrpc": "2.0", "method": "session/update", "params": {
                "sessionId": sid,
                "update": {"sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed"},
            }})
            mcps = ",".join(m.get("name", "") for m in s["mcp"])
            secret_ok = os.environ.get("MOCK_ACP_SECRET") == "top-secret-xyz"
            reply = f"mode={s['mode']} read={r.get('content')} term={tout.get('output')} trunc={tout.get('truncated')} mcp={mcps} secret={secret_ok}"
        elif "RESUME_CHECK" in prompt:
            reply = f"resumed_sid={sid} loaded={s['loaded']}"
        elif "WORKTREE_EDIT" in prompt:
            call_client("fs/write_text_file", {"sessionId": sid, "path": "isolated.txt", "content": "in-worktree\n"})
            reply = "worktree_done"
        elif "READONLY_PERM" in prompt:
            p = call_client("session/request_permission", {
                "sessionId": sid,
                "toolCall": {"title": "Modify file", "kind": "edit"},
                "options": [{"optionId": "ok_1", "kind": "allow_once"}, {"optionId": "no_1", "kind": "reject_once"}],
            })
            reply = f"perm_option={p.get('outcome', {}).get('optionId')}"
        else:
            reply = f"echo:{prompt}"
        send({"jsonrpc": "2.0", "method": "session/update", "params": {
            "sessionId": sid,
            "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": reply}},
        }})
        send({"jsonrpc": "2.0", "id": mid, "result": {"stopReason": "end_turn"}})
'''
    with open(path, "w", encoding="utf-8") as f:
        f.write(code)
    os.chmod(path, os.stat(path).st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)


def main():
    assert os.path.exists(CONTROL_BIN) and os.path.exists(WORKER_BIN), "Build bin/harness-control and bin/harnessd first"
    tmp = tempfile.mkdtemp(prefix="hg-e2e-x01-")
    acp_script = os.path.join(tmp, "mock_acp.py")
    write_mock_acp(acp_script)

    model = MockModel()
    model_srv, model_url = model.start()
    cp_port = free_port()
    cp_url = f"http://127.0.0.1:{cp_port}"

    cp_proc = subprocess.Popen(
        [CONTROL_BIN, "--listen", f"127.0.0.1:{cp_port}", "--data-dir", os.path.join(tmp, "cp")],
        stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True,
    )
    worker_proc = None
    try:
        for _ in range(100):
            try:
                urllib.request.urlopen(f"{cp_url}/healthz", timeout=1)
                break
            except Exception:
                time.sleep(0.1)

        worker_proc = subprocess.Popen(
            [WORKER_BIN, "--control-url", cp_url, "--worker-id", "worker-acp-1"],
            stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True,
        )
        for _ in range(100):
            h = json.loads(urllib.request.urlopen(f"{cp_url}/healthz", timeout=1).read())
            if h.get("online_workers", 0) >= 1:
                break
            time.sleep(0.1)

        # 1. Detect ACP agents on target worker
        det = post_json(f"{cp_url}/api/v1/acp", {"operation": "detect_agents", "worker_id": "worker-acp-1", "save": False})
        assert "agents" in det, det

        # 2. Upsert mock ACP agent with secret env (verify redaction)
        up = post_json(f"{cp_url}/api/v1/acp", {
            "operation": "upsert_agent",
            "agent": {
                "name": "mock-acp",
                "command": "python3",
                "args": [acp_script],
                "env": {"PLAIN_K": "v1", "MOCK_ACP_SECRET": "top-secret-xyz"},
                "default_mode": "plan",
                "pass_mcp_servers": True,
                "enabled": True,
            },
        })
        agent_dto = up["agent"]
        assert "MOCK_ACP_SECRET" not in (agent_dto.get("env") or {}), agent_dto
        assert "MOCK_ACP_SECRET" in (agent_dto.get("secret_env_keys") or []), agent_dto

        # 3. Test ACP agent on target worker
        test_res = post_json(f"{cp_url}/api/v1/acp", {
            "operation": "test_agent",
            "id": agent_dto["id"],
            "worker_id": "worker-acp-1",
        })
        assert test_res["ok"] is True, test_res
        assert test_res["protocol_version"] == 1 and test_res["supports_load_session"] is True, test_res

        # Setup model profile, MCP server, project, session
        prof = post_json(f"{cp_url}/harness.v1.CatalogService/UpsertModelProfile", {
            "profile": {
                "name": "mock-llm",
                "kind": "PROVIDER_KIND_OPENAI_COMPATIBLE",
                "baseUrl": model_url,
                "model": "mock-model",
            },
            "apiKey": "dummy",
            "setAsDefault": True,
        })["profile"]

        mcp_srv = post_json(f"{cp_url}/harness.v1.CatalogService/UpsertMcpServer", {
            "mcpServer": {
                "name": "selected-mcp",
                "stdio": {"command": "echo", "args": ["ok"]},
                "enabledByDefault": True,
            },
        })["mcpServer"]

        proj = post_json(f"{cp_url}/harness.v1.CatalogService/UpsertProject", {
            "project": {
                "name": "acp-proj",
                "defaultMcpServerIds": [mcp_srv["id"]],
                "defaultPolicy": {
                    "permissionMode": "PERMISSION_MODE_AUTO_APPROVE",
                    "checkpointsEnabled": True,
                    "sandbox": {"enabled": False},
                },
            },
        })["project"]

        sess = post_json(f"{cp_url}/harness.v1.CatalogService/CreateSession", {
            "projectId": proj["id"], "title": "ACP E2E",
        })["session"]["summary"]

        def submit_and_wait(text, policy_override=None):
            req = {
                "projectId": proj["id"],
                "sessionId": sess["id"],
                "mainModelProfileId": prof["id"],
                "userInput": {"role": "user", "blocks": [{"text": text}]},
            }
            if policy_override:
                req["policyOverride"] = policy_override
            rid = post_json(f"{cp_url}/harness.v1.ExecutionService/SubmitTurn", req)["runId"]
            for _ in range(150):
                rec = post_json(f"{cp_url}/harness.v1.ExecutionService/GetRun", {"runId": rid})["run"]
                if rec.get("finishedAtUnixMs", 0) != 0:
                    return rec
                time.sleep(0.1)
            raise TimeoutError(f"run {rid} did not finish")

        # 4. Run 1: delegate_agent full flow (MCP forwarding, mode, fs write+checkpoint, fs read, terminal)
        model.enqueue(
            {"tool_calls": [("delegate_agent", {"agent": "mock-acp", "prompt": "FULL_FLOW"})]},
            {"text": "full flow complete"},
        )
        run1 = submit_and_wait("run full acp flow")
        assert run1["status"] == "RUN_STATUS_COMPLETED", run1
        first_tools = [t["function"]["name"] for t in model.requests[0].get("tools", [])]
        assert "delegate_agent" in first_tools, first_tools
        tool_result_1 = model.requests[1]["messages"][-1]["content"]
        assert "mode=plan" in tool_result_1, tool_result_1
        assert "read=beta" in tool_result_1, tool_result_1
        assert "term=acp_world trunc=True" in tool_result_1, tool_result_1
        assert "mcp=selected-mcp" in tool_result_1, tool_result_1
        assert "secret=True" in tool_result_1, tool_result_1
        m_sid = re.search(r"acp_session_id=([A-Za-z0-9_-]+)", tool_result_1)
        assert m_sid, tool_result_1
        ext_sid = m_sid.group(1)

        # Verify checkpoint recorded for fs/write_text_file
        cps = post_json(f"{cp_url}/harness.v1.ExecutionService/ListCheckpoints", {"sessionId": sess["id"]})
        assert len(cps.get("checkpoints", [])) >= 1, cps

        # 5. Run 2: subagent(agent="acp:mock-acp", session_id=ext_sid) cross-run session/load resume
        model.enqueue(
            {"tool_calls": [("subagent", {"agent": "acp:mock-acp", "session_id": ext_sid, "prompt": "RESUME_CHECK"})]},
            {"text": "resumed"},
        )
        run2 = submit_and_wait("resume acp session")
        assert run2["status"] == "RUN_STATUS_COMPLETED", run2
        tool_result_2 = model.requests[-1]["messages"][-1]["content"]
        assert f"resumed_sid={ext_sid} loaded=True" in tool_result_2, tool_result_2

        # 6. Run 3: delegate_agent with worktree="auto"
        model.enqueue(
            {"tool_calls": [("delegate_agent", {"agent": "mock-acp", "prompt": "WORKTREE_EDIT", "worktree": "auto"})]},
            {"text": "wt done"},
        )
        run3 = submit_and_wait("worktree acp edit")
        assert run3["status"] == "RUN_STATUS_COMPLETED", run3
        tool_result_3 = model.requests[-1]["messages"][-1]["content"]
        assert "worktree_done" in tool_result_3 and "saved patch" in tool_result_3, tool_result_3

        # 7. Run 4: ReadOnly mode rejects write permission request
        model.enqueue(
            {"tool_calls": [("delegate_agent", {"agent": "mock-acp", "prompt": "READONLY_PERM"})]},
            {"text": "ro checked"},
        )
        run4 = submit_and_wait("readonly perm check", policy_override={"permissionMode": "PERMISSION_MODE_READ_ONLY"})
        assert run4["status"] == "RUN_STATUS_COMPLETED", run4
        tool_result_4 = model.requests[-1]["messages"][-1]["content"]
        assert "perm_option=no_1" in tool_result_4, tool_result_4

        # 8. Verify persisted audit records
        audits = post_json(f"{cp_url}/api/v1/acp", {"operation": "list_audit", "project_id": proj["id"]})["records"]
        assert len(audits) >= 4, audits
        assert any(a.get("worktree") for a in audits), audits
        assert any("report.txt" in " ".join(a.get("files_changed", [])) for a in audits), audits

        print("X01–X02 E2E passed (detect, upsert/redact, test, delegate_agent, subagent acp: resume, MCP, mode, checkpoints, terminal, worktree, readonly reject, audit)")
    finally:
        if worker_proc:
            worker_proc.terminate()
            worker_proc.wait(timeout=5)
        cp_proc.terminate()
        cp_proc.wait(timeout=5)
        model_srv.shutdown()


if __name__ == "__main__":
    main()
