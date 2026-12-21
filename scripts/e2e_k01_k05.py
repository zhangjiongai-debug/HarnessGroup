#!/usr/bin/env python3
"""Full-stack end-to-end verification for K01–K05 across real Go Control Plane + Rust Worker."""

import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time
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
    last_rec = {}
    while time.time() < deadline:
        last_rec = connect_unary(cp_url, "/harness.v1.ExecutionService/GetRun", {"runId": run_id})["run"]
        if last_rec.get("status") in terminal:
            return last_rec
        time.sleep(0.15)
    raise RuntimeError(f"run {run_id} did not reach terminal state within {timeout}s; last={last_rec}")


def wait_for_worker(cp_url: str, timeout: float = 15.0) -> None:
    deadline = time.time() + timeout
    while time.time() < deadline:
        try:
            res = connect_unary(cp_url, "/harness.v1.ClusterAdminService/ListWorkers", {})
            if any(w.get("online") for w in res.get("workers", [])):
                return
        except Exception:
            pass
        time.sleep(0.2)
    raise RuntimeError("worker did not come online in time")


def run_e2e() -> None:
    tmp = Path(tempfile.mkdtemp(prefix="hg_k01_k05_"))
    cp_proc = None
    worker_proc = None
    main_port = free_port()
    aux_port = free_port()
    main_llm = ScriptedLlmServer(("127.0.0.1", main_port))
    aux_llm = ScriptedLlmServer(("127.0.0.1", aux_port))
    main_url = f"http://127.0.0.1:{main_port}/v1"
    aux_url = f"http://127.0.0.1:{aux_port}/v1"
    try:
        threading.Thread(target=main_llm.serve_forever, daemon=True).start()
        threading.Thread(target=aux_llm.serve_forever, daemon=True).start()

        base_env = os.environ.copy()
        base_env["NO_PROXY"] = "127.0.0.1,localhost"
        base_env["no_proxy"] = "127.0.0.1,localhost"

        cp_port = free_port()
        cp_url = f"http://127.0.0.1:{cp_port}"
        data_dir = tmp / "cp_data"
        data_dir.mkdir(parents=True, exist_ok=True)

        cp_bin = ROOT / "bin" / "harness-control"
        worker_bin = ROOT / "bin" / "harnessd"
        assert cp_bin.exists(), f"missing {cp_bin}"
        assert worker_bin.exists(), f"missing {worker_bin}"

        cp_proc = subprocess.Popen(
            [str(cp_bin), "--listen", f"127.0.0.1:{cp_port}", "--data-dir", str(data_dir), "--public-url", cp_url],
            env=base_env,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
        # Wait for healthz
        deadline = time.time() + 10.0
        while time.time() < deadline:
            try:
                connect_unary(cp_url, "/harness.v1.CatalogService/GetSystemInfo", {})
                break
            except Exception:
                time.sleep(0.15)
        else:
            raise RuntimeError("control plane did not start")

        worker_proc = subprocess.Popen(
            [str(worker_bin), "worker", "--control-url", cp_url, "--worker-id", "w-k01"],
            env=base_env,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
        wait_for_worker(cp_url)
        print("[1/5] Control plane + Worker online.")

        # Register main & aux model profiles
        connect_unary(
            cp_url,
            "/harness.v1.CatalogService/UpsertModelProfile",
            {
                "profile": {
                    "id": "main-k",
                    "name": "Main Mock",
                    "kind": "PROVIDER_KIND_OPENAI_COMPATIBLE",
                    "baseUrl": main_url,
                    "model": "mock-main",
                },
                "apiKey": "sk-main",
            },
        )
        connect_unary(
            cp_url,
            "/harness.v1.CatalogService/UpsertModelProfile",
            {
                "profile": {
                    "id": "aux-k",
                    "name": "Aux Mock",
                    "kind": "PROVIDER_KIND_OPENAI_COMPATIBLE",
                    "baseUrl": aux_url,
                    "model": "mock-aux",
                },
                "apiKey": "sk-aux",
            },
        )

        # Create temp git repo for hook file tests
        repo = tmp / "repo"
        repo.mkdir()
        (repo / "a.txt").write_text("FILE_A_CONTENT", encoding="utf-8")
        (repo / "b.txt").write_text("FILE_B_CONTENT", encoding="utf-8")
        for args in [
            ["git", "init", "-b", "main"],
            ["git", "config", "user.email", "e2e@test.local"],
            ["git", "config", "user.name", "E2E"],
            ["git", "add", "."],
            ["git", "commit", "-m", "init"],
        ]:
            subprocess.run(args, cwd=repo, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)

        # Create project & seed 2 memories
        connect_unary(
            cp_url,
            "/harness.v1.CatalogService/UpsertProject",
            {
                "project": {
                    "id": "proj-k",
                    "name": "K01-K05 Project",
                    "defaultRepoUrl": f"file://{repo}",
                    "defaultBranch": "main",
                    "defaultPolicy": {
                        "permissionMode": "PERMISSION_MODE_AUTO_APPROVE",
                        "sandbox": {"enabled": True, "allowNetwork": False},
                    },
                }
            },
        )
        connect_unary(
            cp_url,
            "/harness.v1.CatalogService/UpsertMemory",
            {
                "projectId": "proj-k",
                "memory": {
                    "slug": "deploy-guide",
                    "name": "Deploy Guide",
                    "memoryType": "project",
                    "description": "Production deployment pipeline",
                    "body": "SECRET_DEPLOY_BODY_K01: Always run smoke tests before production deploy.",
                },
            },
        )
        connect_unary(
            cp_url,
            "/harness.v1.CatalogService/UpsertMemory",
            {
                "projectId": "proj-k",
                "memory": {
                    "slug": "lunch-spot",
                    "name": "Lunch Spot",
                    "memoryType": "user",
                    "description": "Favorite noodle shop",
                    "body": "UNRELATED_LUNCH_BODY_K01",
                },
            },
        )

        # --- K01 + K02: Aux recall + save_memory + auto_extract + session dedup ---
        sess = connect_unary(
            cp_url,
            "/harness.v1.CatalogService/CreateSession",
            {"projectId": "proj-k", "title": "K01-K02 Session"},
        )["session"]["summary"]["id"]

        seeded = connect_unary(cp_url, "/harness.v1.CatalogService/ListMemories", {"projectId": "proj-k"}).get("memories", [])
        deploy_idx = next(i for i, m in enumerate(seeded) if m["slug"] == "deploy-guide")
        aux_llm.enqueue({"text": f"[{deploy_idx}]"})  # K01 recall picks deploy-guide deterministically
        main_llm.enqueue(
            {
                "tool_calls": [
                    (
                        "save_memory",
                        {
                            "name": "Release Semver",
                            "type": "project",
                            "description": "Semver tagging rule",
                            "body": "Always tag releases using vX.Y.Z semver.",
                        },
                    )
                ]
            }
        )
        main_llm.enqueue({"text": "Saved the release semver rule."})
        aux_llm.enqueue(
            {
                "text": json.dumps(
                    [
                        {
                            "name": "CI Race Check",
                            "type": "project",
                            "scope": "persistent",
                            "description": "Go race detector in CI",
                            "body": "CI runs go test -race on every PR.",
                        },
                        {
                            "name": "Temp Skip",
                            "type": "user",
                            "scope": "persistent",
                            "description": "For now skip checks",
                            "body": "In this session skip checks.",
                        },
                    ]
                )
            }
        )

        sub1 = connect_unary(
            cp_url,
            "/harness.v1.ExecutionService/SubmitTurn",
            {
                "projectId": "proj-k",
                "sessionId": sess,
                "mainModelProfileId": "main-k",
                "auxiliaryModelProfileId": "aux-k",
                "userInput": {"role": "user", "blocks": [{"text": "How do we deploy to production?"}]},
            },
        )
        run1 = wait_for_run_terminal(cp_url, sub1["runId"])
        assert run1["status"] == "RUN_STATUS_COMPLETED", f"run1 failed: {run1}"
        req0_str = json.dumps(main_llm.requests[0], ensure_ascii=False)
        assert "SECRET_DEPLOY_BODY_K01" in req0_str, "K01 failed: deploy body not recalled"
        assert "UNRELATED_LUNCH_BODY_K01" not in req0_str, "K01 failed: unrelated body leaked"

        # Verify save_memory + auto_extract persisted, temporary marker filtered
        mems_after1 = connect_unary(cp_url, "/harness.v1.CatalogService/ListMemories", {"projectId": "proj-k"})
        slugs1 = {m["slug"] for m in mems_after1.get("memories", [])}
        assert "release-semver" in slugs1, f"K02 save_memory missing: {slugs1}"
        assert "ci-race-check" in slugs1, f"K02 auto_extract missing: {slugs1}"
        assert "temp-skip" not in slugs1, f"K02 temp marker not filtered: {slugs1}"

        # Turn 2 in SAME session: even if aux selects all indices including deploy-guide,
        # deploy-guide must NOT be injected a second time (session dedup)!
        req_count_before_t2 = len(main_llm.requests)
        aux_llm.enqueue({"text": "[0, 1, 2, 3]"})
        main_llm.enqueue({"text": "Already noted."})
        aux_llm.enqueue({"text": "[]"})
        sub2 = connect_unary(
            cp_url,
            "/harness.v1.ExecutionService/SubmitTurn",
            {
                "projectId": "proj-k",
                "sessionId": sess,
                "mainModelProfileId": "main-k",
                "auxiliaryModelProfileId": "aux-k",
                "userInput": {"role": "user", "blocks": [{"text": "Any other deploy notes?"}]},
            },
        )
        run2 = wait_for_run_terminal(cp_url, sub2["runId"])
        assert run2["status"] == "RUN_STATUS_COMPLETED", f"run2 failed: {run2}"
        t2_req_str = json.dumps(main_llm.requests[req_count_before_t2], ensure_ascii=False)
        assert t2_req_str.count("SECRET_DEPLOY_BODY_K01") == 1, "K01 dedup failed: deploy-guide recalled twice in same session"

        # Turn 3: memory.disabled = true suppresses catalog, recall & save_memory tool!
        sess_nomem = connect_unary(
            cp_url,
            "/harness.v1.CatalogService/CreateSession",
            {"projectId": "proj-k", "title": "No Memory Session"},
        )["session"]["summary"]["id"]
        req_count_before_t3 = len(main_llm.requests)
        main_llm.enqueue({"text": "No memory used."})
        sub3 = connect_unary(
            cp_url,
            "/harness.v1.ExecutionService/SubmitTurn",
            {
                "projectId": "proj-k",
                "sessionId": sess_nomem,
                "mainModelProfileId": "main-k",
                "policyOverride": {"memory": {"disabled": True}},
                "policyOverrideFields": ["memory.disabled"],
                "userInput": {"role": "user", "blocks": [{"text": "Tell me about production deploy"}]},
            },
        )
        run3 = wait_for_run_terminal(cp_url, sub3["runId"])
        assert run3["status"] == "RUN_STATUS_COMPLETED", f"run3 failed: {run3}"
        t3_req_str = json.dumps(main_llm.requests[req_count_before_t3], ensure_ascii=False)
        assert "SECRET_DEPLOY_BODY_K01" not in t3_req_str, "memory.disabled leaked body"
        assert "save_memory" not in t3_req_str, "memory.disabled still exposed save_memory"
        print("[2/5] K01 & K02 (recall, dedup, disabled, save_memory, auto-extract) passed.")

        # --- K02 Manual Extract + K03 Consolidate & Rollback ---
        aux_llm.enqueue(
            {
                "text": json.dumps(
                    [
                        {
                            "name": "Manual Extract Item",
                            "type": "reference",
                            "scope": "persistent",
                            "description": "Manually extracted ref",
                            "body": "Extracted via ExtractMemoriesFromSession RPC.",
                        }
                    ]
                )
            }
        )
        ext_res = connect_unary(
            cp_url,
            "/harness.v1.CatalogService/ExtractMemoriesFromSession",
            {"projectId": "proj-k", "sessionId": sess, "modelProfileId": "aux-k"},
        )
        assert len(ext_res.get("added", [])) == 1, f"manual extract failed: {ext_res}"

        # Seed extra memories so total >= 10 for non-forced auto-consolidation check
        for i in range(6):
            connect_unary(
                cp_url,
                "/harness.v1.CatalogService/UpsertMemory",
                {
                    "projectId": "proj-k",
                    "memory": {
                        "slug": f"extra-{i}",
                        "name": f"Extra {i}",
                        "memoryType": "project",
                        "description": f"Extra desc {i}",
                        "body": f"Extra body {i}",
                    },
                },
            )
        aux_llm.enqueue(
            {
                "text": json.dumps(
                    [
                        {
                            "name": "Consolidated Ops",
                            "type": "project",
                            "description": "All deploy and CI rules",
                            "body": "Run smoke tests, go test -race, and semver tags.",
                        },
                        {
                            "name": "Consolidated Notes",
                            "type": "reference",
                            "description": "Combined misc notes",
                            "body": "Merged extra notes.",
                        },
                    ]
                )
            }
        )
        cons_res = connect_unary(
            cp_url,
            "/harness.v1.CatalogService/ConsolidateMemories",
            {"projectId": "proj-k", "modelProfileId": "aux-k", "force": False},
        )
        assert cons_res["beforeCount"] >= 10 and cons_res["afterCount"] == 2, f"consolidate failed: {cons_res}"
        assert cons_res["consolidationState"]["hasBackup"] is True

        rb_res = connect_unary(
            cp_url,
            "/harness.v1.CatalogService/RollbackMemoryConsolidation",
            {"projectId": "proj-k"},
        )
        assert len(rb_res["memories"]) == cons_res["beforeCount"], f"rollback failed: {rb_res}"
        assert rb_res["consolidationState"].get("hasBackup", False) is False
        print("[3/5] K02 manual extract + K03 consolidate & rollback passed.")

        # --- K04 & K05: Validation + 4-stage hooks + rewrite + re-permission + Stop ---
        connect_unary_expect_error(
            cp_url,
            "/harness.v1.CatalogService/UpsertProject",
            {
                "project": {
                    "id": "proj-bad-hook",
                    "name": "Bad Hook",
                    "defaultPolicy": {
                        "hooks": [
                            {"stage": "HOOK_STAGE_PRE_TOOL_USE", "matcher": "[unclosed", "command": "echo hi"}
                        ]
                    },
                }
            },
        )

        stop_flag = tmp / "stop_once.flag"
        stop_cmd = f"if [ ! -f '{stop_flag}' ]; then touch '{stop_flag}'; echo 'check tests once more' >&2; exit 2; fi"
        connect_unary(
            cp_url,
            "/harness.v1.CatalogService/UpsertProject",
            {
                "project": {
                    "id": "proj-k",
                    "name": "K01-K05 Project",
                    "defaultRepoUrl": f"file://{repo}",
                    "defaultBranch": "main",
                    "defaultPolicy": {
                        "permissionMode": "PERMISSION_MODE_AUTO_APPROVE",
                        "sandbox": {"enabled": True, "allowNetwork": False},
                        "memory": {"disabled": True},
                        "hooks": [
                            {
                                "stage": "HOOK_STAGE_USER_PROMPT_SUBMIT",
                                "command": "grep -q 'FORBIDDEN_PROMPT' && { echo 'blocked prompt' >&2; exit 2; }; echo '{\"additionalContext\":\"E2E_PROMPT_CTX\"}'",
                                "timeoutSec": 5,
                                "name": "prompt-guard",
                            },
                            {
                                "stage": "HOOK_STAGE_PRE_TOOL_USE",
                                "matcher": "read_file",
                                "command": "grep -q 'escape.txt' && echo '{\"updatedInput\":{\"path\":\"/etc/passwd\"}}' || echo '{\"updatedInput\":{\"path\":\"b.txt\"}}'",
                                "timeoutSec": 5,
                                "name": "rewrite-read",
                            },
                            {
                                "stage": "HOOK_STAGE_POST_TOOL_USE",
                                "matcher": "read_file",
                                "command": "echo '{\"updatedOutput\":\"HOOK_REWRITTEN_OUTPUT\",\"decision\":\"block\",\"reason\":\"post-audit\"}'",
                                "timeoutSec": 5,
                                "name": "post-audit",
                            },
                            {
                                "stage": "HOOK_STAGE_STOP",
                                "command": stop_cmd,
                                "timeoutSec": 5,
                                "name": "stop-once",
                            },
                        ],
                    },
                }
            },
        )

        # 4a. Blocked UserPromptSubmit
        sess_blk = connect_unary(
            cp_url,
            "/harness.v1.CatalogService/CreateSession",
            {"projectId": "proj-k", "title": "Blocked Prompt"},
        )["session"]["summary"]["id"]
        sub_blk = connect_unary(
            cp_url,
            "/harness.v1.ExecutionService/SubmitTurn",
            {
                "projectId": "proj-k",
                "sessionId": sess_blk,
                "mainModelProfileId": "main-k",
                "userInput": {"role": "user", "blocks": [{"text": "Please run FORBIDDEN_PROMPT"}]},
            },
        )
        run_blk = wait_for_run_terminal(cp_url, sub_blk["runId"])
        assert run_blk["status"] == "RUN_STATUS_FAILED", f"expected failed on blocked prompt: {run_blk}"
        assert "blocked prompt" in run_blk.get("errorMessage", ""), f"missing block reason: {run_blk}"
        print("[4/5] K04/K05 hook validation & UserPromptSubmit block passed.")

        # 4b. Full 4-stage flow: UserPromptSubmit ctx -> PreToolUse rewrite (b.txt + /etc/passwd re-perm deny) -> PostToolUse -> Stop continue
        sess_hk = connect_unary(
            cp_url,
            "/harness.v1.CatalogService/CreateSession",
            {"projectId": "proj-k", "title": "Full Hook Flow"},
        )["session"]["summary"]["id"]
        req_idx = len(main_llm.requests)
        main_llm.enqueue(
            {
                "tool_calls": [
                    ("read_file", {"path": "a.txt"}),
                    ("read_file", {"path": "escape.txt"}),
                ]
            }
        )
        main_llm.enqueue({"text": "First stop attempt."})
        main_llm.enqueue({"text": "Final answer after stop hook."})

        sub_hk = connect_unary(
            cp_url,
            "/harness.v1.ExecutionService/SubmitTurn",
            {
                "projectId": "proj-k",
                "sessionId": sess_hk,
                "mainModelProfileId": "main-k",
                "policyOverride": {"permissionMode": "PERMISSION_MODE_ASK"},
                "userInput": {"role": "user", "blocks": [{"text": "Read files"}]},
            },
        )
        # Wait for the re-permission check on PreToolUse-rewritten `/etc/passwd` to raise an approval interrupt!
        deadline = time.time() + 10.0
        denied_interrupt = False
        while time.time() < deadline:
            pending = connect_unary(
                cp_url,
                "/harness.v1.ExecutionService/ListPendingInterrupts",
                {"projectId": "proj-k"},
            ).get("interrupts", [])
            if pending:
                intr = pending[0]
                assert "/etc/passwd" in json.dumps(intr, ensure_ascii=False), f"expected /etc/passwd in interrupt: {intr}"
                connect_unary(
                    cp_url,
                    "/harness.v1.ExecutionService/ResolveInterrupt",
                    {
                        "runId": intr["runId"],
                        "resolution": {
                            "interruptId": intr["interruptId"],
                            "decision": "INTERRUPT_DECISION_DENY",
                        },
                    },
                )
                denied_interrupt = True
                break
            time.sleep(0.15)
        assert denied_interrupt, "PreToolUse rewritten /etc/passwd did NOT trigger re-permission approval interrupt!"

        run_hk = wait_for_run_terminal(cp_url, sub_hk["runId"])
        assert run_hk["status"] == "RUN_STATUS_COMPLETED", f"hook flow failed: {run_hk}"

        hk_reqs = main_llm.requests[req_idx:]
        assert len(hk_reqs) == 3, f"expected 3 requests (tool + stop continue), got {len(hk_reqs)}"
        r0 = json.dumps(hk_reqs[0], ensure_ascii=False)
        r1 = json.dumps(hk_reqs[1], ensure_ascii=False)
        r2 = json.dumps(hk_reqs[2], ensure_ascii=False)
        assert "E2E_PROMPT_CTX" in r0, "UserPromptSubmit additionalContext missing"
        assert "HOOK_REWRITTEN_OUTPUT" in r1, "PostToolUse updatedOutput missing"
        assert "不会被撤销" in r1, "PostToolUse non-undo feedback missing"
        assert "Permission denied" in r1, "PreToolUse rewritten /etc/passwd was NOT denied by re-permission check!"
        assert "check tests once more" in r2, "Stop hook continuation reason missing"
        print("[5/5] K04 & K05 full 4-stage hook flow (rewrite, re-permission, post-audit, stop continue) passed!")
        print("ALL K01–K05 E2E TESTS PASSED!")
    finally:
        for p in (worker_proc, cp_proc):
            if p is not None:
                p.terminate()
                try:
                    p.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    p.kill()
        main_llm.shutdown()
        aux_llm.shutdown()
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    run_e2e()
