#!/usr/bin/env python3
"""R06–R13 and S01–S06. Local-only scripted SSE provider, real control, worker and macOS ClientKit.
Run with make e2e, or pass --control and --worker to verify downloaded releases.
Add --slow to include the real 60-second goal evaluator timeout.
"""
import argparse
import base64
import http.server
import json
import os
import platform
import subprocess
import tempfile
import threading
import time
import urllib.error
from pathlib import Path

from e2e_policy import check_policy
from e2e_delivery import check_delivery
from e2e_s07_k08 import check_s07_k08
from e2e_verify import BIN_CONTROL, BIN_SERVER, BIN_WORKER, REPO_ROOT, connect_stream_events, connect_unary, pick_free_port


def tool(name, **kwargs):
    return {"tool_calls": [{"type": "function", "index": 0, "id": "call_" + name,
                            "function": {"name": name, "arguments": json.dumps(kwargs)}}]}


class Provider(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        model = body["model"]
        auth = self.headers.get("Authorization") == "Bearer fake-" + model
        self.server.calls.append((model, auth, body))
        step = self.server.steps.pop(0) if self.server.steps else "unexpected"
        if callable(step):
            step = step()
        if step == "hold":
            self.server.held.set()
            self.server.release.wait(75)
            return
        if step in ("overflow", "denied") or not auth:
            status, reason = (400, "context_length_exceeded") if step == "overflow" else (401, "unauthorized")
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(json.dumps({"error": {"code": reason, "message": reason}}).encode())
            return
        cut = isinstance(step, tuple)
        if cut:
            step, = step
        delta = step if isinstance(step, dict) else {"content": step}
        finish = "length" if cut else ("tool_calls" if "tool_calls" in delta else "stop")
        chunk = {"choices": [{"index": 0, "delta": delta, "finish_reason": finish}],
                 "usage": {"prompt_tokens": 23, "completion_tokens": 9}}
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        self.wfile.write(f"data: {json.dumps(chunk)}\n\ndata: [DONE]\n\n".encode())


def wait(fn, timeout=12):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            result = fn()
            if result:
                return result
        except urllib.error.URLError:
            pass
        time.sleep(0.05)
    raise TimeoutError(fn)


def check(args, root, server, log):
    srv_host = f"127.0.0.1:{pick_free_port()}"
    srv_url = "http://" + srv_host
    host = f"127.0.0.1:{pick_free_port()}"
    url = "http://" + host
    env = dict(PATH=os.environ["PATH"], HOME=str(root), TMPDIR=str(root), NO_PROXY="127.0.0.1")
    srv_proc = subprocess.Popen([args.server, "--listen", srv_host, "--data-dir", root / "server-data"],
                                cwd=root, env=env, stdout=log, stderr=log)
    wait(lambda: urllib_ok(srv_url + "/healthz"))
    procs = []

    def rpc(method, **payload):
        service = {"GetSystemInfo": "Catalog", "GetSession": "Catalog", "UpsertModelProfile": "Catalog",
                   "ListWorkers": "ClusterAdmin"}.get(method, "Execution")
        target = srv_url if method == "UpsertModelProfile" else url
        res = connect_unary(target, f"/harness.v1.{service}Service/{method}", payload)
        if method == "UpsertModelProfile":
            connect_unary(url, "/api/v1/models/reload", {})
        return res

    def start(node):
        for cmd in ([args.control, "--listen", host, "--data-dir", root/"data", "--public-url", url, "--server-url", srv_url],
                    [args.worker, "worker", "--control-url", url, "--worker-id", node]):
            procs.append(subprocess.Popen(cmd, cwd=root, env=env, stdout=log, stderr=log))
            wait(lambda: rpc("GetSystemInfo"))
        wait(lambda: any(w["workerId"] == node for w in rpc("ListWorkers").get("workers", [])))

    def stop():
        while procs:
            p = procs.pop()
            p.terminate()
            try:
                p.wait(5)
            except subprocess.TimeoutExpired:
                p.kill()
                p.wait()

    def script(steps):
        server.calls = []
        server.steps = list(steps)
        server.held = threading.Event()
        server.release = threading.Event()

    def turn(label, steps, expected="COMPLETED", reason=None, policy=None, sid="", evaluator="",
             resume=False, image=False, cancel=False, auxiliary=""):
        script(steps)
        options = {"permissionMode": "PERMISSION_MODE_AUTO_APPROVE", **(policy or {})}
        blocks = [{"text": label}]
        if image:
            encoded = base64.b64encode(b"x" * 530000).decode() if image == "large" else "iVBORw=="
            blocks.append({"image": {"mimeType": "image/png", "inlineBytes": encoded}})
        request = {"continueRun": True} if resume else {"userInput": {"role": "user", "blocks": blocks}}
        res = rpc("SubmitTurn", sessionId=sid, projectId="default", policyOverride=options,
                  evaluatorModelProfileId=evaluator, auxiliaryModelProfileId=auxiliary, **request)
        rid = res["runId"]
        if cancel:
            assert server.held.wait(8)
            rpc("CancelRun", runId=rid)
        rec = wait(lambda: (r if (r := rpc("GetRun", runId=rid)["run"]).get("finishedAtUnixMs") else None),
                   70 if "hold" in steps and not cancel else 15)
        server.release.set()
        detail = rpc("GetSession", sessionId=res["sessionId"])["session"]
        summary = detail["summary"]
        events = connect_stream_events(url, rid)
        terminal = events[-1]
        assert rec["status"] == summary["lastRunStatus"] == "RUN_STATUS_" + expected, (label, rec)
        assert not summary.get("activeRunId")
        assert all(ok for _, ok, _ in server.calls) and len(server.calls) == len(steps), (label, len(server.calls), rec)
        if reason:
            assert rec["pauseReason"] == summary["lastPauseReason"] == "PAUSE_REASON_" + reason
            assert rec["pauseDetail"] == summary["lastPauseDetail"]
        if expected == "CANCELLED":
            assert terminal["statusChanged"]["status"] == rec["status"]
        else:
            key = "run" + expected.title()
            assert key in terminal and sum(key in e for e in events) == 1, terminal
            if expected == "PAUSED":
                assert terminal[key]["reason"] == rec["pauseReason"]
        assert rec.get("goalUnverifiedReason") == summary.get("lastGoalUnverifiedReason") == terminal.get(
            "runCompleted", {}).get("goalUnverifiedReason")
        print(label, expected, len(steps), "requests")
        return rec, detail

    try:
        start("first")
        for name in ("main", "eval"):
            profile = dict(id=name, name=name, model=name, stream=True, isDefault=name == "main",
                           kind="PROVIDER_KIND_OPENAI_COMPATIBLE", baseUrl=f"http://127.0.0.1:{server.server_port}/v1")
            rpc("UpsertModelProfile", profile=profile, apiKey="fake-" + name)

        script(["OK"])
        probe = connect_unary(url, "/harness.v1.CatalogService/TestModel", {"profileId": "main"})
        assert probe["ok"] and len(server.calls) == 1 and server.calls[0][1]
        print("M04 saved model inference passed")
        archived, _ = turn("M02-original-marker", ["first"], image="large")
        archive_sid = archived["sessionId"]
        # Isolate the compaction call count from optional post-run memory extraction.
        _, compacted = turn("M01 compact", [tool("compact"), "working state", "done"],
                            sid=archive_sid, auxiliary="eval", policy={"memory": {"autoExtractDisabled": True}})
        assert [m for m, _, _ in server.calls] == ["main", "eval", "main"]
        assert "archive" not in compacted and compacted["messages"][0]["compactedRequest"] == "M01 compact"
        write = tool("write_file", path="proof.txt", content="once")
        limit = dict(limitTurns=True, maxRounds=1)
        paused, detail = turn("R09 write", [write, "handoff"], "PAUSED", "TURN_LIMIT", limit)
        assert len(detail["fileChanges"]) == 1 and detail["messages"][-1]["blocks"][0]["text"] == "handoff"
        # Wait for the event batch to persist before restarting both processes.
        wait(lambda: int(rpc("GetRun", runId=paused["runId"])["run"].get("latestSeq", 0)) >=
             int(connect_stream_events(url, paused["runId"])[-1]["seq"]))
        stop()
        start("second")
        migrated, _ = turn("M02 migration", [tool("read_archive", position=1), "recovered"], sid=archive_sid)
        assert migrated["workerId"] == "second"
        readback = str(server.calls[-1][2]["messages"])
        assert "M02-original-marker" in readback and base64.b64encode(b"x" * 300).decode() in readback
        sid = paused["sessionId"]
        if args.swift:
            script(["resumed"])
            rid = subprocess.check_output([args.swift, url, paused["runId"], "resume"], text=True, timeout=25).strip()
            assert rpc("GetRun", runId=rid)["run"]["workerId"] == "second" and len(server.calls) == 1
            detail = rpc("GetSession", sessionId=sid)["session"]
        else:
            _, detail = turn("R09 resume", ["resumed"], sid=sid, resume=True)
        assert len(detail["fileChanges"]) == 1 and not detail["summary"].get("lastPauseReason")
        assert [b["text"] for m in detail["messages"] if m["role"] == "user" and not m.get("synthetic")
                for b in m["blocks"] if "text" in b] == ["R09 write"]
        cancelled, _ = turn("R09 stop", ["hold"], "CANCELLED", "USER_STOPPED", cancel=True)
        turn("R09 after stop", ["done"], sid=cancelled["sessionId"], resume=True)
        turn("R09 loop", [tool("glob", pattern="*")] * 4 + ["handoff"], "PAUSED", "LOOP_GUARD",
             dict(headlessBackground=True, doomLoopProtection=True))

        _, detail = turn("R06 tool", [(write,), "fixed"])
        assert not detail.get("fileChanges") and detail["messages"][2]["blocks"][0]["toolResult"]["isError"]
        turn("R06 text", [("part",), "rest"], policy=limit)
        turn("R06 cap", [("part",)] * 4, "PAUSED", "MAX_TOKENS")
        sub = tool("subagent", prompt="inspect")
        _, detail = turn("R06 child", [sub, (write,), ("partial",), "child done", "parent done"])
        assert not detail.get("fileChanges") and "child done" in str(detail["messages"][2])
        assert "not executed" in str(server.calls[2][2]["messages"])

        child, detail = turn("R06 child cap", [sub] + [(write,)] * 4, "PAUSED", "MAX_TOKENS")
        assert not detail.get("fileChanges") and detail["messages"][2]["blocks"][0]["toolResult"]["isError"]
        turn("R06 resume parent", ["done"], sid=child["sessionId"], resume=True)

        thinking = {"reasoning_content": "private thought"}
        leak = '<tool_call>{"name":"bash"}</tool_call>'
        for name, replies in [("reasoning", [thinking]*2), ("markup", [leak]*3), ("mixed", [leak, thinking, leak, thinking])]:
            _, detail = turn("R08 " + name, replies, "PAUSED", "MALFORMED_TOOL_CALL")
            assert len(detail["messages"]) == 1
        _, detail = turn("R08 recover", [thinking, "visible"])
        assert len(detail["messages"]) == 2
        turn("R08 example", ["```xml\n" + leak + "\n```"])

        _, detail = turn("R10 image", [write, "overflow", "summary", "done"], image=True)
        assert len(detail["fileChanges"]) == 1
        anchor = detail["messages"][0]
        assert anchor["compactedRequest"] == "R10 image" and anchor["compactedImages"][0]["inlineBytes"] == "iVBORw=="
        retry = server.calls[-1][2]["messages"]
        # Project turn budgets can add a trailing transient runtime-context message.
        result = max(i for i, msg in enumerate(retry) if msg["role"] == "tool")
        assert "iVBORw==" in str(retry) and retry[result-1]["tool_calls"][0]["id"] == retry[result]["tool_call_id"]
        assert all("<runtime-context>" in str(m) for m in retry[result+1:])
        rec, _ = turn("R10 second", ["overflow", "summary", "overflow"], "FAILED", sid=detail["summary"]["id"])
        assert "被动" in rec["errorMessage"]

        goal = dict(**limit, goalCondition="tests passed")
        cases = [("eval", "denied", "401"), ("missing", None, "配置"), ("eval", "GOAL_METRIC", "无法解析"),
                 ("eval", ("GOAL_MET",), "截断"), ("eval", '{"ok":true,"reason":"verified"}', "")]
        if args.slow:
            cases.append(("eval", "hold", "超时"))
        for model, reply, expected in cases:
            rec, detail = turn("R07 " + (expected or "verified"), ["done"] + ([reply] if reply else []),
                               policy=goal, evaluator=model)
            assert [m for m, _, _ in server.calls] == (["main", "eval"] if reply else ["main"])
            if expected:
                assert expected in rec["goalUnverifiedReason"]
            else:
                assert not rec.get("goalUnverifiedReason")
                assert any(u["category"] == "USAGE_CATEGORY_EVALUATOR" for u in detail["usageRecords"])
            if expected == "401" and args.swift:
                subprocess.run([args.swift, url, rec["runId"], "goal"], check=True, timeout=20)
        check_delivery(args, root, url, server, script, rpc, wait, tool, turn, log)
        check_policy(url, root, server, script, rpc, wait, tool, args.swift)
        check_s07_k08(url, root, server, script, rpc, wait, tool)
    finally:
        stop()
        srv_proc.terminate()
        try:
            srv_proc.wait(5)
        except subprocess.TimeoutExpired:
            srv_proc.kill()
            srv_proc.wait()


def urllib_ok(target):
    import urllib.request
    with urllib.request.urlopen(target, timeout=3) as r:
        return r.status == 200


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--server", type=Path, default=BIN_SERVER)
    parser.add_argument("--control", type=Path, default=BIN_CONTROL)
    parser.add_argument("--worker", type=Path, default=BIN_WORKER)
    parser.add_argument("--swift", type=Path)
    parser.add_argument("--slow", action="store_true")
    args = parser.parse_args()
    args.server, args.control, args.worker = args.server.resolve(), args.control.resolve(), args.worker.resolve()
    with tempfile.TemporaryDirectory() as tmp, http.server.ThreadingHTTPServer(("127.0.0.1", 0), Provider) as server:
        root = Path(tmp)
        if not args.swift and platform.system() == "Darwin":
            apple = REPO_ROOT / "clients/apple"
            args.swift = root / "swift-recovery"
            subprocess.run(["xcrun", "swiftc", "-parse-as-library", "-swift-version", "5", "-target",
                            platform.machine() + "-apple-macos14.0", "-module-cache-path", root / "cache",
                            *sorted((apple / "Sources/ClientKit").glob("*.swift")), apple / "Tests/RunRecoveryE2E.swift",
                            "-o", args.swift], check=True)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            with (root / "server.log").open("w") as log:
                check(args, root, server, log)
        finally:
            server.shutdown()


if __name__ == "__main__":
    main()
