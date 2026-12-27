#!/usr/bin/env python3
"""D01–D03 through the real worker tunnel, with two scripted model endpoints."""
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


def run(schedule_test=None, *, workflow=False):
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
              "--control-url", url, "--worker-id", "w-d01")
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
            "id": "test", "name": "D01", "defaultPolicy": {
                "permissionMode": "PERMISSION_MODE_AUTO_APPROVE",
                "toolFeatures": {"teamToolsEnabled": not workflow, "workflowToolsEnabled": workflow,
                                 "scheduleToolsEnabled": schedule_test is not None and not workflow}, "memory": {"disabled": True}}}})
        sid = connect_unary(url, CAT + "CreateSession", {
            "projectId": "test", "title": "D01"})["session"]["summary"]["id"]

        def submit(prompt, wake=True):
            return rpc("SubmitTurn", projectId="test", sessionId=sid,
                       mainModelProfileId="main", lightweightModelProfileId="light",
                       policyOverride={"autoWake": wake, "permissionMode": "PERMISSION_MODE_AUTO_APPROVE"},
                       userInput={"role": "user", "blocks": [{"text": prompt}]})["runId"]

        path = "/api/v1/collaboration"

        def board(op="snapshot", **data):
            return connect_unary(url, path, {"project": "test", "operation": op, "input": data})

        if schedule_test:
            schedule_test(main, lambda prompt: wait_run_terminal(url, submit(prompt)), board, sid)
            if workflow:
                session = connect_unary(url, CAT + "GetSession", {"sessionId": sid})["session"]
                usages = [u for u in session["usageRecords"] if u.get("category") == "USAGE_CATEGORY_WORKFLOW"]
                assert len(usages) == 2, usages
            return

        def wait(predicate):
            for _ in range(180):
                b = board()
                if predicate(b):
                    return b
                time.sleep(.1)
            raise AssertionError(b)

        main.enqueue({"tool_calls": [("create_task", {"subject": "first"})]}, {"text": "ok"})
        wait_run_terminal(url, submit("make project task"))
        first = board()["tasks"][0]["id"]
        second = board("create_task", subject="second")["tasks"][1]
        main.enqueue({"tool_calls": [("update_task", {"task_id": second["id"], "addBlockedBy": [first]}),
                                      ("list_tasks", {}), ("get_task", {"task_id": first})]}, {"text": "ok"})
        wait_run_terminal(url, submit("set up dependency"))
        second = board()["tasks"][1]
        assert second["status"] == "blocked" and second["level"] == 1
        main.enqueue({"tool_calls": [("claim_task", {"task_id": first}),
                                      ("complete_task", {"task_id": first})]}, {"text": "ok"})
        wait_run_terminal(url, submit("finish first"))
        assert board()["tasks"][1]["status"] == "ready", board()
        print("D01 dependency and owner passed")
        light.enqueue({"tool_calls": [("bash", {"command": "pwd"}),
                                      ("write_file", {"path": "x", "content": "bad"}),
                                      ("complete_task", {"task_id": second["id"]}),
                                      ("submit_plan", {"plan": "draft"})]}, {"text": "waiting"})
        board("spawn_teammate", name="dev", role="code", model="light", require_plan=True, worktree="feature")
        b = wait(lambda b: b["plans"] and not b["team"][0]["run"])
        tools = {t["function"]["name"] for t in light.requests[0]["tools"]}
        assert not tools.intersection({"bash", "write_file", "edit_file", "complete_task", "subagent"})
        assert b["tasks"][1]["status"] == "running" and b["tasks"][1]["worktree"] == "feature"
        assert b["plans"][0]["body"] == "draft"
        old = b["plans"][0]["id"]
        light.enqueue({"tool_calls": [("submit_plan", {"plan": "revision"})]}, {"text": "waiting"})
        board("review_plan", request_id=old, approve=False, feedback="add tests")
        b = wait(lambda b: len(b["plans"]) == 2 and not b["team"][0]["run"])
        assert "add tests" in json.dumps(light.requests[-1])
        assert connect_unary_expect_error(url, path, {"project": "test", "operation": "review_plan",
            "input": {"request_id": old, "approve": True}})[0] == 409
        light.enqueue({"tool_calls": [("write_file", {"path": "x", "content": "FILE_FROM_APPROVED_RUN"}),
                                      ("send_message", {"to": "lead", "content": "ready"}),
                                      ("complete_task", {"task_id": second["id"]})]}, {"text": "done"})
        main.enqueue({"tool_calls": [("list_teammates", {}),
                                      ("review_plan", {"request_id": b["plans"][-1]["id"], "approve": True})]},
                     {"text": "ok"})
        wait_run_terminal(url, submit("review revised plan"))
        b = wait(lambda b: b["tasks"][1]["status"] == "completed" and not b["team"][0]["run"])
        assert any(m["content"] == "ready" for m in b["messages"])
        assert b["team"][0]["session"] != sid
        print("D03 planning gate, review versions and approval passed")
        light.enqueue({"tool_calls": [("read_file", {"path": "x"}), ("send_message", {"to": "lead", "content": "pong"})]}, {"text": "idle"})
        main.enqueue({"tool_calls": [("send_message", {"to": "dev", "content": "ping"})]}, {"text": "ok"})
        inbox_start = len(main.requests)
        wait_run_terminal(url, submit("ping"))
        wait(lambda b: b["messages"][-1]["content"] == "pong" and not b["team"][0]["run"])
        results = [m for m in light.requests[-1]["messages"] if m["role"] == "tool"]
        assert "FILE_FROM_APPROVED_RUN" in str(results[-2:]), results[-2:]
        wait_run_terminal(url, submit("check mailbox"))
        wait_run_terminal(url, submit("check mailbox again"))
        # Chat Completions uses transient reminders. The teammate can finish
        # before the second ping round or between runs, but is delivered once.
        notes = [m["content"] for r in main.requests[inbox_start:] for m in r["messages"]
                 if m["role"] == "user" and "Recent team messages" in str(m.get("content"))]
        assert sum("pong" in str(n) for n in notes) == 1, notes
        assert not any("leadCursors" in str(n) or "Receipt" in str(n) for n in notes)
        assert connect_unary_expect_error(url, EXEC + "SubmitTurn", {
            "inlineDispatch": {"sessionId": b["team"][0]["session"], "projectId": "test",
                               "userInput": {"role": "user", "blocks": [{"text": "blocked"}]}}})[0] == 403
        assert board("request_shutdown", teammate="dev")["team"][0]["stopped"]
        main.enqueue({"tool_calls": [("spawn_teammate", {"name": "qa", "role": "review"})]}, {"text": "ok"})
        wait_run_terminal(url, submit("spawn idle teammate"))
        assert board()["team"][-1]["name"] == "qa"
        main.enqueue({"tool_calls": [("request_plan", {"teammate": "qa", "task": "verify result"})]},
                     {"text": "ok"}, {"text": "waiting"})
        wait_run_terminal(url, submit("ask for plan"))
        wait(lambda b: b["team"][-1]["requirePlan"] and not b["team"][-1]["run"] and not b["team"][-1]["inbox"])
        main.enqueue({"tool_calls": [("request_shutdown", {"teammate": "qa"})]}, {"text": "ok"})
        wait_run_terminal(url, submit("stop qa"))
        assert board()["team"][-1]["stopped"] and board()["tasks"][-1]["status"] == "ready"
        print("D02 team mailbox, scratch recovery, shutdown and release passed")


if __name__ == "__main__":
    run()
