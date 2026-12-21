#!/usr/bin/env python3
"""A01–A04 through the real worker tunnel, with two scripted model endpoints."""
import json
import os
import subprocess
import tempfile
import threading
import time
from contextlib import ExitStack
from pathlib import Path

from e2e_s10_s13 import ScriptedLlmServer, connect_unary, connect_unary_expect_error, free_port, wait_run_terminal
from e2e_k01_k05 import wait_for_worker

ROOT = Path(__file__).resolve().parents[1]
EXEC = "/harness.v1.ExecutionService/"
CAT = "/harness.v1.CatalogService/"


def run():
    with ExitStack() as stack:
        tmp = stack.enter_context(tempfile.TemporaryDirectory())
        cp = f"127.0.0.1:{free_port()}"
        url = "http://" + cp

        def spawn(binary, *args):
            proc = stack.enter_context(subprocess.Popen(
                [binary, *args], env=dict(os.environ, NO_PROXY="localhost,127.0.0.1"),
                stdout=subprocess.DEVNULL))
            stack.callback(proc.terminate)

        def rpc(method, **data):
            return connect_unary(url, EXEC + method, data)

        spawn(os.getenv("HG_CONTROL", ROOT / "bin/harness-control"),
              "--listen", cp, "--data-dir", tmp, "--public-url", url)
        for _ in range(100):
            try:
                connect_unary(url, CAT + "GetSystemInfo", {})
                break
            except OSError:
                time.sleep(0.1)
        spawn(os.getenv("HG_WORKER", ROOT / "bin/harnessd"), "worker",
              "--control-url", url, "--worker-id", "w-a01")
        wait_for_worker(url)

        def model(name):
            server = stack.enter_context(ScriptedLlmServer(("127.0.0.1", 0)))
            threading.Thread(target=server.serve_forever, daemon=True).start()
            stack.callback(server.shutdown)
            connect_unary(url, CAT + "UpsertModelProfile", {
                "profile": {"id": name, "name": name, "model": name,
                            "kind": "PROVIDER_KIND_OPENAI_COMPATIBLE",
                            "baseUrl": f"http://127.0.0.1:{server.server_port}/v1"},
                "apiKey": "mock"})
            return server

        main, light = model("main"), model("light")
        connect_unary(url, CAT + "UpsertProject", {"project": {
            "id": "test", "name": "A01", "defaultPolicy": {
                "permissionMode": "PERMISSION_MODE_AUTO_APPROVE",
                "memory": {"disabled": True}}}})
        sid = connect_unary(url, CAT + "CreateSession", {
            "projectId": "test", "title": "A01"})["session"]["summary"]["id"]

        def submit(prompt, wake=True):
            return rpc("SubmitTurn", projectId="test", sessionId=sid,
                       mainModelProfileId="main", lightweightModelProfileId="light",
                       policyOverride={"autoWake": wake, "permissionMode": "PERMISSION_MODE_AUTO_APPROVE"},
                       userInput={"role": "user", "blocks": [{"text": prompt}]})["runId"]

        def tasks():
            return rpc("ListBackgroundTasks", sessionId=sid).get("tasks", [])

        def complete(rid):
            result = wait_run_terminal(url, rid)
            assert result["status"] == "RUN_STATUS_COMPLETED", result

        main.enqueue({"tool_calls": [("bash", {"command": "sleep 15", "run_in_background": True})]},
                     {"text": "waiting"}, {"text": "done"})
        rid = submit("cancel only this job")
        for _ in range(100):
            if tasks():
                break
            time.sleep(.05)
        job = tasks()[0]
        assert job["status"] == "running", job
        code, _ = connect_unary_expect_error(url, EXEC + "CancelBackgroundTask",
                                            {"sessionId": "other", "runId": rid, "id": job["id"]})
        assert code == 404
        rpc("CancelBackgroundTask", sessionId=sid, runId=rid, id=job["id"])
        complete(rid)
        assert tasks()[0]["status"] == "cancelled"
        print("A01 scoped cancellation passed")

        main.enqueue({"tool_calls": [("bash", {"command": "sleep 1; echo LATE_MARKER", "run_in_background": True})]},
                     {"text": "parent finished"}, {"text": "received late result"})
        rid = submit("test wake", False)
        complete(rid)
        runs = rpc("ListRuns", sessionId=sid)["runs"]
        assert runs[0]["runId"] != rid, runs
        complete(runs[0]["runId"])
        assert "LATE_MARKER" in json.dumps(main.requests[-1]["messages"][-1]), main.requests[-1]["messages"]
        print("A01 result returned to original session in new run")

        main.enqueue({"tool_calls": [("subagent", {"prompt": "original task", "model": "light",
                                                    "token_budget": 1, "readonly": True})]},
                     {"text": "paused"})
        light.enqueue({"text": "handoff marker"})
        complete(submit("budget"))
        agent = tasks()[0]
        assert agent["status"] == "paused" and "handoff marker" in agent["output"], agent
        main.enqueue({"tool_calls": [("subagent", {"prompt": "continue task", "agent_id": agent["id"],
                                                    "token_budget": 3000})]}, {"text": "done"})
        light.enqueue({"text": "resumed"})
        complete(submit("resume"))
        assert "original task" in json.dumps(light.requests[-1])
        assert tasks()[0]["output"] == "resumed"
        print("A02/A03 lightweight budget and cross-run continuation passed")

        main.enqueue({"tool_calls": [("subagent", {"prompt": "long child", "model": "light",
                                                    "run_in_background": True, "worktree": "stoppable"})]},
                     {"text": "waiting on child"}, {"text": "child stopped"})
        light.enqueue({"tool_calls": [("bash", {"command": "sleep 12"})]})
        rid = submit("cancel one child")
        for _ in range(100):
            child = tasks()[0]
            if child["runId"] == rid and "bash" in child.get("steps", []):
                break
            time.sleep(.05)
        assert child["status"] == "running" and child["runId"] == rid, child
        rpc("CancelBackgroundTask", sessionId=sid, runId=rid, id=child["id"])
        complete(rid)
        assert tasks()[0]["status"] == "cancelled"
        print("A03 background child cancellation passed")

        main.enqueue({"tool_calls": [("subagent", {"prompt": "first", "model": "light", "worktree": "auto"}),
                                     ("subagent", {"prompt": "second", "model": "main", "worktree": "review"})]})
        for server, value in ((light, "red"), (main, "blue")):
            server.enqueue({"tool_calls": [("write_file", {"path": "same.txt", "content": value})]},
                           {"text": "done"})
        main.enqueue({"text": "inspect patches"})
        complete(submit("parallel edits"))
        patches = [t["patch"] for t in tasks() if t.get("patch")]
        assert len(patches) == 2 and all(any("+" + color in p for p in patches)
                                         for color in ("red", "blue")), tasks()
        print("A04 independent parallel patches passed")

        main.enqueue({"tool_calls": [("create_worktree", {"name": "clean"}),
                                     ("remove_worktree", {"name": "clean"}),
                                     ("remove_worktree", {"name": "review"})]},
                     {"text": "checked"})
        complete(submit("release unused tree"))
        report = json.dumps(main.requests[-1]["messages"][-3:])
        assert "Worktree removed" in report and "saved patch" in report, report

        main.enqueue({"tool_calls": [("subagent", {"prompt": "deadline", "model": "light",
                                                    "timeout_seconds": 1})]}, {"text": "paused"})
        light.enqueue({"tool_calls": [("bash", {"command": "sleep 10"})]})
        complete(submit("timeout"))
        timeout = tasks()[0]
        assert timeout["status"] == "paused" and "timed out" in timeout["output"], timeout
        assert int(timeout["finishedAtMs"]) - int(timeout["startedAtMs"]) < 5000
        print("A02 deadline and A04 cleanup checks passed")


if __name__ == "__main__":
    run()
