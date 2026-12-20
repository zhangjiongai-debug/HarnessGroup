#!/usr/bin/env python3
"""Full-stack end-to-end verification for F01–F05 across real Go Control Plane + two independent Rust Workers."""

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
from e2e_verify import connect_unary as _connect_unary


def connect_unary(base_url: str, proc: str, payload: dict) -> dict:
    if not proc.startswith("/"):
        proc = "/" + proc
    return _connect_unary(base_url, proc, payload)

PNG_1X1_B64 = (
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
)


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

    def next_response(self, req_body):
        with self.lock:
            self.requests.append(req_body)
            if not self.queue:
                return {"text": "default ok"}
            return self.queue.pop(0)


class ScriptedLlmHandler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        body = json.loads(self.rfile.read(length).decode("utf-8")) if length else {}
        spec = self.server.next_response(body)

        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()

        def emit(payload):
            self.wfile.write(f"data: {json.dumps(payload)}\n\n".encode("utf-8"))
            self.wfile.flush()

        if "tool_calls" in spec:
            for idx, tc in enumerate(spec["tool_calls"]):
                emit({
                    "id": f"chatcmpl-{idx}",
                    "choices": [{
                        "index": 0,
                        "delta": {
                            "role": "assistant",
                            "tool_calls": [{
                                "index": idx,
                                "id": tc["id"],
                                "type": "function",
                                "function": {
                                    "name": tc["name"],
                                    "arguments": json.dumps(tc["arguments"]),
                                },
                            }],
                        },
                        "finish_reason": None,
                    }],
                })
            emit({
                "id": "chatcmpl-end",
                "choices": [{"index": 0, "delta": {}, "finish_reason": "tool_calls"}],
                "usage": {"prompt_tokens": 20, "completion_tokens": 10},
            })
        else:
            emit({
                "id": "chatcmpl-txt",
                "choices": [{
                    "index": 0,
                    "delta": {"role": "assistant", "content": spec.get("text", "done")},
                    "finish_reason": "stop",
                }],
                "usage": {"prompt_tokens": 20, "completion_tokens": 10},
            })
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()


def wait_run(base_url: str, run_id: str, timeout: float = 30.0) -> dict:
    deadline = time.time() + timeout
    while time.time() < deadline:
        res = connect_unary(base_url, "harness.v1.ExecutionService/GetRun", {"runId": run_id})
        run = res.get("run", {})
        if int(run.get("finishedAtUnixMs", 0) or 0) > 0:
            return run
        time.sleep(0.1)
    raise RuntimeError(f"Run {run_id} did not finish within {timeout}s")


def wait_workers(base_url: str, expected: int, timeout: float = 15.0):
    deadline = time.time() + timeout
    while time.time() < deadline:
        try:
            with urllib.request.urlopen(f"{base_url}/healthz", timeout=2) as r:
                data = json.loads(r.read().decode("utf-8"))
                if data.get("online_workers", 0) >= expected:
                    return
        except Exception:
            pass
        time.sleep(0.15)
    raise RuntimeError(f"Expected {expected} online workers")


def git(cwd: Path, *args: str) -> str:
    res = subprocess.run(["git", *args], cwd=cwd, check=True, capture_output=True, text=True)
    return res.stdout.strip()


def run_e2e():
    tmp = Path(tempfile.mkdtemp(prefix="hg-f01-f05-"))
    procs = []
    llm = ScriptedLlmServer(("127.0.0.1", 0))
    llm_port = llm.server_address[1]
    llm_thread = threading.Thread(target=llm.serve_forever, daemon=True)
    llm_thread.start()

    try:
        # 1. Seed a bare remote repo with initial commit (README.md + obsolete.txt).
        bare = tmp / "remote.git"
        seed = tmp / "seed"
        bare.mkdir()
        seed.mkdir()
        git(bare, "init", "--bare")
        git(seed, "init", "-b", "main")
        git(seed, "config", "user.name", "Tester")
        git(seed, "config", "user.email", "test@example.com")
        (seed / "README.md").write_text("initial readme\n")
        (seed / "obsolete.txt").write_text("to be deleted\n")
        git(seed, "add", "-A")
        git(seed, "commit", "-m", "init commit")
        git(seed, "remote", "add", "origin", str(bare))
        git(seed, "push", "-u", "origin", "main")

        # 2. Start Control Plane + two independent Rust Workers (worker-a, worker-b).
        cp_port = free_port()
        base_url = f"http://127.0.0.1:{cp_port}"
        data_dir = tmp / "cp-data"
        data_dir.mkdir()
        cp_bin = ROOT / "bin" / "harness-control"
        wk_bin = ROOT / "bin" / "harnessd"
        assert cp_bin.exists() and wk_bin.exists(), "Build bin/harness-control and bin/harnessd first"

        cp_proc = subprocess.Popen(
            [str(cp_bin), "--listen", f"127.0.0.1:{cp_port}", "--data-dir", str(data_dir), "--public-url", base_url],
            stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
        )
        procs.append(cp_proc)

        for wid in ("worker-a", "worker-b"):
            p = subprocess.Popen(
                [str(wk_bin), "--control-url", base_url, "--worker-id", wid],
                stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
            )
            procs.append(p)

        wait_workers(base_url, 2)
        print("Control plane + worker-a + worker-b online.")

        # 3. Create vision model profile & text-only model profile + Git project.
        vision_prof = connect_unary(base_url, "harness.v1.CatalogService/UpsertModelProfile", {
            "profile": {
                "id": "m-vision",
                "name": "Mock Vision",
                "kind": "PROVIDER_KIND_OPENAI_COMPATIBLE",
                "baseUrl": f"http://127.0.0.1:{llm_port}/v1",
                "model": "gpt-4o",
                "stream": True,
                "isDefault": True,
            },
            "apiKey": "sk-mock",
        })["profile"]
        text_prof = connect_unary(base_url, "harness.v1.CatalogService/UpsertModelProfile", {
            "profile": {
                "id": "m-text",
                "name": "Mock DeepSeek",
                "kind": "PROVIDER_KIND_OPENAI_COMPATIBLE",
                "baseUrl": f"http://127.0.0.1:{llm_port}/v1",
                "model": "deepseek-chat",
                "stream": True,
            },
            "apiKey": "sk-mock",
        })["profile"]

        proj = connect_unary(base_url, "harness.v1.CatalogService/UpsertProject", {
            "project": {
                "id": "proj-git",
                "name": "Git E2E Project",
                "defaultRepoUrl": str(bare),
                "defaultBranch": "main",
                "defaultModelProfileId": vision_prof["id"],
                "defaultPolicy": {
                    "permissionMode": "PERMISSION_MODE_AUTO_APPROVE",
                    "checkpointsEnabled": True,
                    "sandbox": {"enabled": False, "allowNetwork": True},
                },
            }
        })["project"]

        sess = connect_unary(base_url, "harness.v1.CatalogService/CreateSession", {
            "projectId": proj["id"],
            "title": "F01-F05 E2E",
        })["session"]
        sid = sess["summary"]["id"]

        # === F01 + F02: Foreground bash creates, modifies, and deletes files -> captured in fileChanges & checkpoints ===
        llm.enqueue(
            {"tool_calls": [{
                "id": "call_bash_f01",
                "name": "bash",
                "arguments": {
                    "command": "printf 'bash modified\\n' > README.md && printf 'brand new\\n' > bash_new.txt && rm obsolete.txt"
                },
            }]},
            {"text": "bash edits complete"},
        )
        sub1 = connect_unary(base_url, "harness.v1.ExecutionService/SubmitTurn", {
            "projectId": proj["id"],
            "sessionId": sid,
            "target": {"workerId": "worker-a"},
            "userInput": {"role": "user", "blocks": [{"text": "run bash mutation"}]},
        })
        run1 = wait_run(base_url, sub1["runId"])
        assert run1["status"] == "RUN_STATUS_COMPLETED", f"run1 failed: {run1}"

        detail1 = connect_unary(base_url, "harness.v1.CatalogService/GetSession", {"sessionId": sid})["session"]
        fcs = detail1.get("fileChanges", [])
        fc_map = {c["path"]: c for c in fcs}
        assert set(fc_map.keys()) == {"README.md", "bash_new.txt", "obsolete.txt"}, f"F01 mismatch: {fc_map}"
        assert fc_map["README.md"]["changeKind"] == "modified"
        assert fc_map["bash_new.txt"]["changeKind"] == "created"
        assert fc_map["obsolete.txt"]["changeKind"] == "deleted"
        for c in fcs:
            assert c["toolName"] == "bash"
            assert c["agentName"] == "main"
            assert c["sessionId"] == sid
            assert c.get("anchorMessageCount", 0) == 0
            assert c.get("checkpointId")
        print("PASS F01: foreground bash created/modified/deleted tracked with session/agent/tool/anchor metadata.")

        # F02: Checkpoints persist after worker-a cleaned up temp dir; create manual snapshot & compare offline.
        cp_list = connect_unary(base_url, "harness.v1.ExecutionService/ListCheckpoints", {"sessionId": sid})
        assert len(cp_list.get("checkpoints", [])) == 1, f"expected 1 tool checkpoint: {cp_list}"
        cp_bash_id = cp_list["checkpoints"][0]["id"]
        assert len(cp_list.get("sessionChanges", [])) == 3
        assert int(cp_list.get("maxTrackedFileBytes", 0)) == 2 * 1024 * 1024
        assert ".git" in cp_list.get("excludedDirectories", [])

        manual_cp = connect_unary(base_url, "harness.v1.ExecutionService/CreateManualCheckpoint", {
            "sessionId": sid,
            "title": "after-bash-snapshot",
            "target": {"workerId": "worker-b"},
        })["checkpoint"]
        assert manual_cp["kind"] == "CHECKPOINT_KIND_MANUAL"
        assert "bash_new.txt" in manual_cp.get("workspaceSnapshot", {})

        # Turn 2: edit README.md again via edit_file so we can test version comparison & single-file/checkpoint rewind.
        llm.enqueue(
            {"tool_calls": [{
                "id": "call_edit_2",
                "name": "edit_file",
                "arguments": {"path": "README.md", "old_text": "bash modified", "new_text": "second edit"},
            }]},
            {"text": "edited README again"},
        )
        sub2 = connect_unary(base_url, "harness.v1.ExecutionService/SubmitTurn", {
            "projectId": proj["id"],
            "sessionId": sid,
            "target": {"workerId": "worker-a"},
            "userInput": {"role": "user", "blocks": [{"text": "edit readme again"}]},
        })
        assert wait_run(base_url, sub2["runId"])["status"] == "RUN_STATUS_COMPLETED"

        cp_list2 = connect_unary(base_url, "harness.v1.ExecutionService/ListCheckpoints", {"sessionId": sid})
        cp_edit_id = cp_list2["checkpoints"][0]["id"]
        cmp_diffs = connect_unary(base_url, "harness.v1.ExecutionService/GetCheckpointDiff", {
            "sessionId": sid,
            "checkpointId": manual_cp["id"],
            "compareToCheckpointId": cp_edit_id,
        }).get("diffs", [])
        assert any(d["path"] == "README.md" and "+second edit" in d["unifiedDiff"] for d in cmp_diffs), cmp_diffs
        print("PASS F02: tool + manual checkpoints persisted, listed after cleanup, and compared offline.")

        # === F03: Single-file revert, checkpoint rewind with message truncation, and cross-worker read ===
        rev_one = connect_unary(base_url, "harness.v1.ExecutionService/RevertSessionFiles", {
            "sessionId": sid,
            "relativePaths": ["README.md"],
            "target": {"workerId": "worker-a"},
        })
        assert "README.md" in rev_one.get("restoredFiles", [])
        assert rev_one.get("backupCheckpointId"), "expected pre-revert backup checkpoint"

        # Read README.md on worker-b to verify cross-worker restored state!
        llm.enqueue(
            {"tool_calls": [{"id": "call_rf_b", "name": "read_file", "arguments": {"path": "README.md"}}]},
            {"text": "read verified"},
        )
        sub_check = connect_unary(base_url, "harness.v1.ExecutionService/SubmitTurn", {
            "projectId": proj["id"],
            "sessionId": sid,
            "target": {"workerId": "worker-b"},
            "userInput": {"role": "user", "blocks": [{"text": "check README on worker-b"}]},
        })
        assert wait_run(base_url, sub_check["runId"])["status"] == "RUN_STATUS_COMPLETED"
        # Verify the tool result returned to the model on worker-b contains 'initial readme'!
        last_req_msgs = llm.requests[-1]["messages"]
        assert any(m.get("role") == "tool" and "initial readme" in m.get("content", "") for m in last_req_msgs), last_req_msgs

        # Now rewind to cp_bash_id WITH rewindMessages=True -> restores obsolete.txt, deletes bash_new.txt, truncates messages to anchor=0!
        rew = connect_unary(base_url, "harness.v1.ExecutionService/RestoreCheckpoint", {
            "sessionId": sid,
            "checkpointId": cp_bash_id,
            "rewindMessages": True,
            "target": {"workerId": "worker-a"},
        })
        assert rew.get("backupCheckpointId"), "expected pre-rewind auto backup"
        assert rew.get("messagesRewound") is True
        assert int(rew.get("messageCount", 0)) == 0
        sess_after_rew = connect_unary(base_url, "harness.v1.CatalogService/GetSession", {"sessionId": sid})["session"]
        assert len(sess_after_rew.get("messages", [])) == 0
        assert "bash_new.txt" in rew.get("deletedFiles", [])
        assert "obsolete.txt" in rew.get("restoredFiles", [])

        # Restore the auto-backup checkpoint to verify undo-of-rollback works cleanly!
        undo_bak = connect_unary(base_url, "harness.v1.ExecutionService/RestoreCheckpoint", {
            "sessionId": sid,
            "checkpointId": rew["backupCheckpointId"],
            "rewindMessages": False,
            "target": {"workerId": "worker-b"},
        })
        assert "bash_new.txt" in undo_bak.get("restoredFiles", [])
        print("PASS F03: single-file revert, checkpoint rewind + message truncation, backup undo, and cross-worker read verified.")

        # === F04: User-facing Git operations (status, stage, unstage, discard+backup, commit, cross-worker commit_diff, push, error) ===
        st1 = connect_unary(base_url, "harness.v1.ExecutionService/RunGitAction", {
            "sessionId": sid,
            "action": "GIT_ACTION_KIND_STATUS",
            "target": {"workerId": "worker-a"},
        })["status"]
        assert st1["isRepo"] is True
        assert st1["deliveryState"] == "GIT_DELIVERY_STATE_UNCOMMITTED"

        # Stage bash_new.txt then unstage it.
        st_staged = connect_unary(base_url, "harness.v1.ExecutionService/RunGitAction", {
            "sessionId": sid,
            "action": "GIT_ACTION_KIND_STAGE",
            "paths": ["bash_new.txt"],
            "target": {"workerId": "worker-a"},
        })["status"]
        assert any(f["path"] == "bash_new.txt" for f in st_staged.get("staged", []))

        st_unstaged = connect_unary(base_url, "harness.v1.ExecutionService/RunGitAction", {
            "sessionId": sid,
            "action": "GIT_ACTION_KIND_UNSTAGE",
            "paths": ["bash_new.txt"],
            "target": {"workerId": "worker-b"},
        })["status"]
        assert not any(f["path"] == "bash_new.txt" for f in st_unstaged.get("staged", []))

        # Discard obsolete.txt deletion with automatic backup!
        disc = connect_unary(base_url, "harness.v1.ExecutionService/RunGitAction", {
            "sessionId": sid,
            "action": "GIT_ACTION_KIND_DISCARD",
            "paths": ["obsolete.txt"],
            "target": {"workerId": "worker-a"},
        })
        assert disc.get("backupCheckpointId"), "discard must create backup checkpoint"

        # Commit bash_new.txt -> COMMITTED_UNPUSHED, ahead=1!
        com = connect_unary(base_url, "harness.v1.ExecutionService/RunGitAction", {
            "sessionId": sid,
            "action": "GIT_ACTION_KIND_COMMIT",
            "commitMessage": "feat: deliver bash_new.txt",
            "stageAllIfEmpty": True,
            "target": {"workerId": "worker-a"},
        })
        commit_sha = com["commitHash"]
        assert commit_sha
        assert com["status"]["deliveryState"] == "GIT_DELIVERY_STATE_COMMITTED_UNPUSHED"
        assert com["status"]["ahead"] == 1

        # Switch to worker-b and inspect status & commit diff (unpushed commit survived worker switch!).
        cdiff = connect_unary(base_url, "harness.v1.ExecutionService/RunGitAction", {
            "sessionId": sid,
            "action": "GIT_ACTION_KIND_COMMIT_DIFF",
            "commitHash": commit_sha,
            "target": {"workerId": "worker-b"},
        })
        assert any(d["path"] == "bash_new.txt" and "+brand new" in d["unifiedDiff"] for d in cdiff.get("diffs", []))

        # Push from worker-b to bare remote -> PUSHED, ahead=0, and remote contains commit!
        pushed = connect_unary(base_url, "harness.v1.ExecutionService/RunGitAction", {
            "sessionId": sid,
            "action": "GIT_ACTION_KIND_PUSH",
            "targetBranch": "main",
            "target": {"workerId": "worker-b"},
        })
        assert pushed["status"]["deliveryState"] == "GIT_DELIVERY_STATE_PUSHED"
        assert int(pushed["status"].get("ahead", 0)) == 0
        assert git(bare, "rev-parse", "refs/heads/main") == commit_sha

        # Verify scratch session git init works and push without remote returns explicit error!
        scratch_sess = connect_unary(base_url, "harness.v1.CatalogService/CreateSession", {
            "projectId": "default",
            "title": "Scratch Git Init",
        })["session"]
        scratch_sid = scratch_sess["summary"]["id"]
        init_res = connect_unary(base_url, "harness.v1.ExecutionService/RunGitAction", {
            "sessionId": scratch_sid,
            "action": "GIT_ACTION_KIND_INIT",
            "target": {"workerId": "worker-a"},
        })
        assert init_res["status"]["isRepo"] is True
        push_err_seen = False
        try:
            connect_unary(base_url, "harness.v1.ExecutionService/RunGitAction", {
                "sessionId": scratch_sid,
                "action": "GIT_ACTION_KIND_PUSH",
                "target": {"workerId": "worker-b"},
            })
        except urllib.error.HTTPError as e:
            err_body = e.read().decode("utf-8", errors="replace")
            assert len(err_body) > 5
            push_err_seen = True
        assert push_err_seen, "expected explicit push failure on repo without remote"
        print("PASS F04: git init, status, stage, unstage, discard+backup, commit, cross-worker commit_diff, push, and push error verified.")

        # === F05: read_image (main + subagent) + text-only model guards ===
        img_sess = connect_unary(base_url, "harness.v1.CatalogService/CreateSession", {
            "projectId": "default",
            "title": "F05 Image E2E",
        })["session"]
        img_sid = img_sess["summary"]["id"]

        # Main agent generates PNG via bash, calls read_image -> NEXT LLM request carries data:image/png;base64!
        # Also calls subagent which calls read_image -> subagent's NEXT LLM request carries data:image/png;base64!
        req_count_before = len(llm.requests)
        llm.enqueue(
            {"tool_calls": [{
                "id": "call_gen_png",
                "name": "bash",
                "arguments": {
                    "command": f"python3 -c \"import base64; open('chart.png','wb').write(base64.b64decode('{PNG_1X1_B64}'))\""
                },
            }]},
            {"tool_calls": [{
                "id": "call_read_img",
                "name": "read_image",
                "arguments": {"path": "chart.png"},
            }]},
            {"tool_calls": [{
                "id": "call_sub_img",
                "name": "subagent",
                "arguments": {"prompt": "inspect chart.png", "readonly": True},
            }]},
            # Subagent turn 1: call read_image
            {"tool_calls": [{
                "id": "sub_read_img",
                "name": "read_image",
                "arguments": {"path": "chart.png"},
            }]},
            # Subagent turn 2: reply after seeing image
            {"text": "subagent saw red pixel png"},
            # Main final reply
            {"text": "main and subagent inspected chart.png"},
        )
        sub_img = connect_unary(base_url, "harness.v1.ExecutionService/SubmitTurn", {
            "projectId": "default",
            "sessionId": img_sid,
            "mainModelProfileId": vision_prof["id"],
            "target": {"workerId": "worker-a"},
            "policyOverride": {
                "permissionMode": "PERMISSION_MODE_AUTO_APPROVE",
                "sandbox": {"enabled": False, "allowNetwork": False},
            },
            "policyOverrideFields": ["sandbox.enabled"],
            "userInput": {"role": "user", "blocks": [{"text": "create and inspect chart.png"}]},
        })
        run_img = wait_run(base_url, sub_img["runId"])
        assert run_img["status"] == "RUN_STATUS_COMPLETED", f"F05 vision run failed: {run_img}"

        f05_reqs = llm.requests[req_count_before:]
        def has_png_image_url(req_payload) -> bool:
            for m in req_payload.get("messages", []):
                c = m.get("content")
                if isinstance(c, list):
                    for part in c:
                        if part.get("type") == "image_url" and str(part.get("image_url", {}).get("url", "")).startswith("data:image/png;base64,"):
                            return True
            return False

        # f05_reqs[2] is main's request right after read_image; f05_reqs[4] is subagent's request right after subagent read_image!
        assert has_png_image_url(f05_reqs[2]), f"main next request missing image_url: {f05_reqs[2]}"
        assert has_png_image_url(f05_reqs[4]), f"subagent next request missing image_url: {f05_reqs[4]}"

        # Text-only model rejects user image attachment BEFORE calling model!
        reqs_before_text = len(llm.requests)
        sub_txt_att = connect_unary(base_url, "harness.v1.ExecutionService/SubmitTurn", {
            "projectId": "default",
            "sessionId": img_sid,
            "mainModelProfileId": text_prof["id"],
            "target": {"workerId": "worker-a"},
            "userInput": {
                "role": "user",
                "blocks": [
                    {"text": "describe image"},
                    {"image": {"mimeType": "image/png", "inlineBytes": PNG_1X1_B64, "width": 1, "height": 1, "filename": "x.png"}},
                ],
            },
        })
        run_txt_att = wait_run(base_url, sub_txt_att["runId"])
        assert run_txt_att["status"] == "RUN_STATUS_FAILED"
        assert "不支持图片输入" in run_txt_att.get("errorMessage", "")
        assert len(llm.requests) == reqs_before_text, "text-only model must not be called for image attachment"

        # Text-only model calling read_image tool gets explicit error and zero attached images!
        llm.enqueue(
            {"tool_calls": [{"id": "call_txt_ri", "name": "read_image", "arguments": {"path": "chart.png"}}]},
            {"text": "acknowledged text-only model cannot read images"},
        )
        sub_txt_tool = connect_unary(base_url, "harness.v1.ExecutionService/SubmitTurn", {
            "projectId": "default",
            "sessionId": img_sid,
            "mainModelProfileId": text_prof["id"],
            "target": {"workerId": "worker-a"},
            "userInput": {"role": "user", "blocks": [{"text": "try read_image"}]},
        })
        run_txt_tool = wait_run(base_url, sub_txt_tool["runId"])
        assert run_txt_tool["status"] == "RUN_STATUS_COMPLETED"
        last_txt_req = llm.requests[-1]
        assert not has_png_image_url(last_txt_req)
        assert any(m.get("role") == "tool" and "does not support image input" in m.get("content", "") for m in last_txt_req["messages"])
        print("PASS F05: read_image (main & subagent) attaches actual PNG to next vision request, and text-only model guards work.")

        print("\nALL F01–F05 FULL-STACK E2E CHECKS PASSED!")
    finally:
        llm.shutdown()
        for p in procs:
            p.terminate()
        for p in procs:
            try:
                p.wait(timeout=3)
            except Exception:
                p.kill()
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    run_e2e()
