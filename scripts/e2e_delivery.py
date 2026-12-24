"""S01–S06 integration tests, called by e2e_recovery with a private database."""
import contextlib
import os
import socket
import socketserver
import sqlite3
import subprocess
import threading
import time

from e2e_verify import connect_stream_events


class Relay(socketserver.BaseRequestHandler):
    """Drop a selected response direction without stopping the worker."""
    def handle(self):
        with socket.create_connection(self.server.target) as upstream:
            first = self.request.recv(65536)
            if not first:
                return
            tunnel = first.startswith(b"PRI ")
            if tunnel:
                self.server.tunnel = self.request
                self.server.connections += 1
            upstream.sendall(first)

            def forward(src, dst, downstream):
                try:
                    while data := src.recv(65536):
                        if downstream and tunnel and self.server.mute.is_set():
                            continue
                        if downstream and first.startswith(b"PUT ") and self.server.lose_upload:
                            self.server.lose_upload = False
                            break
                        dst.sendall(data)
                except OSError:
                    pass
                finally:
                    for s in (src, dst):
                        with contextlib.suppress(OSError):
                            s.shutdown(socket.SHUT_RDWR)

            thread = threading.Thread(target=forward, args=(self.request, upstream, False), daemon=True)
            thread.start()
            forward(upstream, self.request, True)
            thread.join()


def check_delivery(args, root, url, server, script, rpc, wait, tool, turn, log):
    for delay, command, code in [(0.3, "printf early", 0), (0, "sleep 0.3; exit 7", 7)]:
        def reply():
            time.sleep(delay)
            return "first reply"
        _, detail = turn("S01 background", [tool("bash", command=command, run_in_background=True),
                                            reply, "processed"], policy={"autoWake": True})
        results = [b["text"] for m in detail["messages"] if m.get("synthetic")
                   for b in m["blocks"] if "<background-results job=" in b.get("text", "")]
        assert len(results) == 1 and f'exit_code="{code}"' in results[0], results
        assert "<background-results job=" in str(server.calls[-1][2]["messages"])
    _, detail = turn("S01 cancel", [tool("bash", command="sleep 30", run_in_background=True),
                                      "hold"], "CANCELLED", cancel=True)
    assert str(detail["messages"]).count("<background-results job=") == 1
    plan = tool("todo_write", todos=[{"content": "implementation", "status": "completed"},
                                    {"content": "check", "status": "in_progress"},
                                    {"content": "later", "status": "pending"}], complete_on_success=True)
    check = tool("glob", pattern="*.md")["tool_calls"][0]
    check["index"] = 1
    plan["tool_calls"].append(check)
    rec, detail = turn("Todo settlement", [plan, "验证通过，失败时显示具体原因。"])
    items = detail["todos"]
    assert [x["status"] for x in items] == ["TODO_STATUS_COMPLETED", "TODO_STATUS_COMPLETED", "TODO_STATUS_PENDING"]
    assert items[1]["source"] == "tool" and items[1]["toolUseId"] == "call_glob"
    events = connect_stream_events(url, rec["runId"])
    assert [e["todosUpdated"]["todos"] for e in events if "todosUpdated" in e][-1] == items
    assert server.calls[0][2]["tools"] == server.calls[1][2]["tools"]
    assert items[1]["target"] not in str(server.calls[1][2])
    active = tool("todo_write", todos=[{"content": "publish", "status": "in_progress"}])
    _, unknown = turn("Todo unverified", [active, "提交已完成，GitHub 发布结果未知。"])
    assert unknown["todos"][0]["outcome"] == "unverified"
    _, cancelled = turn("Todo cancelled", [active, "hold"], "CANCELLED", cancel=True)
    assert cancelled["todos"][0]["outcome"] == "cancelled"
    scan = tool("todo_write", todos=[{"content": "扫描目录", "status": "in_progress"}])
    _, paused = turn("Todo paused", [scan, "handoff"], "PAUSED", "TURN_LIMIT",
                     policy={"limitTurns": True, "maxRounds": 1})
    assert paused["todos"][0]["outcome"] == "paused"
    reuse = tool("todo_write", complete_on_success=True)
    reuse["tool_calls"].append(check)
    _, resumed = turn("Todo resumed", [reuse, "验证通过"], resume=True, sid=paused["summary"]["id"])
    assert resumed["todos"][0]["id"] == paused["todos"][0]["id"]
    assert resumed["todos"][0]["status"] == "TODO_STATUS_COMPLETED"
    todo = tool("todo_write", todos=[{"content": "parent"}])
    child = tool("todo_write", todos=[{"content": "child"}])
    sub = tool("subagent", prompt="plan", readonly=True)
    rec, detail = turn("S03 isolated", [todo, sub, child, "child done", "done"])
    assert [t["content"] for t in detail["todos"]] == ["parent"]
    assert "[ ] child" in str(server.calls[3][2]["messages"])
    assert "[ ] parent" not in str(server.calls[3][2]["messages"])
    assert "[ ] parent" in str(server.calls[4][2]["messages"])
    assert "[ ] child" not in str(server.calls[4][2]["messages"])
    sid = rec["sessionId"]
    _, detail = turn("S02 clear", [tool("todo_write", todos=[]), "done"], resume=True, sid=sid)
    assert "Current todos:" in str(server.calls[0][2]["messages"])
    assert not detail.get("todos")
    _, detail = turn("S02 continue", [todo, "done"], resume=True, sid=sid)
    assert "Current todos:" not in str(server.calls[0][2]["messages"]) and detail["todos"]
    _, detail = turn("S02 new", ["done"], sid=sid)
    assert not detail.get("todos") and "Current todos:" not in str(server.calls[0][2]["messages"])
    path = "proof.txt"
    write = tool("write_file", path=path, content="old")
    edit = tool("write_file", path="./proof.txt", content="new")
    _, detail = turn("S03 reread", [write, tool("read_file", path=path), tool("subagent", prompt="change"),
                                     edit, "changed", write, tool("read_file", path=path), write, "done"])
    assert len(detail["fileChanges"]) == 3 and "modified on disk" in str(detail["messages"])
    failed, _ = turn("S06 limit", [write, "done"], "FAILED", policy=dict(maxArtifactBytes="2"))
    assert "超过上限 2" in failed["errorMessage"]
    with socketserver.ThreadingTCPServer(("127.0.0.1", 0), Relay) as relay:
        relay.daemon_threads = True
        relay.target = ("127.0.0.1", int(url.split(":")[-1]))
        relay.connections = 0
        relay.mute = threading.Event()
        relay.lose_upload = False
        threading.Thread(target=relay.serve_forever, daemon=True).start()
        origin = "http://127.0.0.1:" + str(relay.server_address[1])
        proc = subprocess.Popen([args.worker, "worker", "--control-url", origin, "--worker-id", "relay"],
                                env=dict(PATH=os.environ["PATH"], HOME=str(root), TMPDIR=str(root),
                                         NO_PROXY="127.0.0.1"), stdout=log, stderr=log)
        db = sqlite3.connect(root / "data/control.db")
        try:
            wait(lambda: any(w["workerId"] == "relay" for w in rpc("ListWorkers").get("workers", [])))

            def submit(mode="AUTO_APPROVE"):
                return rpc("SubmitTurn", projectId="default", target={"workerId": "relay"},
                           userInput={"blocks": [{"text": "delivery"}]},
                           policyOverride={"permissionMode": "PERMISSION_MODE_" + mode})

            def finished(run):
                rid = run["runId"]
                wait(lambda: rpc("GetRun", runId=rid)["run"].get("finishedAtUnixMs"))
                events = connect_stream_events(url, rid)
                assert [int(e["seq"]) for e in events] == list(range(1, len(events)+1))
                assert "runCompleted" in events[-1] and sum("runCompleted" in e for e in events) == 1
                detail = rpc("GetSession", sessionId=run["sessionId"])["session"]
                assert len(detail["usageRecords"]) == 2 and len(detail["fileChanges"]) == 1
                return events

            def reconnect():
                count = relay.connections
                relay.mute.clear()
                relay.tunnel.shutdown(socket.SHUT_RDWR)
                wait(lambda: relay.connections > count)

            db.execute("CREATE TRIGGER fail_final BEFORE INSERT ON run_commits "
                       "BEGIN SELECT RAISE(ABORT, 'injected write failure'); END")
            count = relay.connections
            script([write, "committed"])
            run = submit()
            wait(lambda: relay.connections > count)
            assert not rpc("GetRun", runId=run["runId"])["run"].get("finishedAtUnixMs")
            db.execute("DROP TRIGGER fail_final")
            finished(run)
            assert len(server.calls) == 2
            print("S04 SQLite failure and tunnel replay passed")

            def mute_reply():
                relay.mute.set()
                return "ack will be lost"
            relay.lose_upload = True
            script([write, mute_reply])
            run = submit()
            before = finished(run)
            assert not relay.lose_upload
            reconnect()
            time.sleep(0.3)
            assert finished(run) == before and len(server.calls) == 2
            assert db.execute("SELECT count(*) FROM artifacts WHERE run_id=?", (run["runId"],)).fetchone() == (1,)
            if args.swift:
                subprocess.run([args.swift, url, run["runId"], "extend"], check=True, timeout=20)
            print("S04/S06 lost commit and upload responses, unique receipt and extension passed")

            # Suppress both approval event ACKs *and* the forwarded decisions.
            # Wait until both dispatches have reached the model first.
            barrier = threading.Barrier(2, action=relay.mute.set, timeout=8)
            def request_approval():
                i = barrier.wait()
                return tool("write_file", path=str(root / f"approved-{i}"), content="yes")
            script([request_approval, request_approval, "approved once", "approved once"])
            runs = [submit("ASK"), submit("ASK")]
            def pending(run):
                return rpc("GetSession", sessionId=run["sessionId"])["session"].get("pendingInterrupts")
            cards = [wait(lambda: pending(run))[0] for run in runs]
            for run, card in zip(runs, cards):
                for _ in range(2):
                    rpc("ResolveInterrupt", resolution=dict(runId=run["runId"], interruptId=card["interruptId"],
                                                           decision="INTERRUPT_DECISION_ALLOW_ONCE"))
                assert pending(run) == [card]
            reconnect()
            for run in runs:
                events = finished(run)
                assert not pending(run)
                for field in ["interruptRaised", "interruptResolved", "fileChanged"]:
                    assert sum(field in e for e in events) == 1
            assert len(server.calls) == 4
            print("S05 interleaved approvals, disconnect and single execution passed")
        finally:
            db.close()
            proc.terminate()
            proc.wait(5)
            relay.shutdown()
