"""R11–R13. Local MCP probes, model-visible tools and remote approval checks.
Invoked by e2e_recovery.py with its isolated control plane, worker and mock SSE model.
"""
import subprocess
import sys

from e2e_verify import connect_unary, connect_stream_events


PROBE = """
import json, sys
with open(sys.argv[1], 'a') as log:
    print("start", file=log, flush=True)
    for line in sys.stdin:
        msg = json.loads(line)
        if "id" not in msg:
            continue
        print(msg["method"], file=log, flush=True)
        result = {"protocolVersion": "2024-11-05", "capabilities": {}}
        if msg["method"] == "tools/list":
            result = {"tools": [{"name": name, "inputSchema": {"type": "object"}} for name in ["probe", "other"]]}
        elif msg["method"] == "tools/call":
            result = {"content": [{"type":"text", "text":"probe success"}]}
        print(json.dumps({"jsonrpc": "2.0", "id": msg["id"], "result": result}), flush=True)
"""


def check_policy(url, root, server, script, rpc, wait, tool, swift):
    def catalog(method, **payload):
        return connect_unary(url, "/harness.v1.CatalogService/" + method, payload)

    for name in ["alpha", "beta", "broken"]:
        command = sys.executable if name != "broken" else str(root / "missing")
        catalog("UpsertMcpServer", mcpServer=dict(id=name, name=name, enabledByDefault=name == "beta",
                stdio=dict(command=command, args=["-c", PROBE, str(root / name)])))
    policy = dict(customSystemPrompt="R11_POLICY_MARKER", deniedCommandPrefixes=["echo forbidden"],
                  permissionMode="PERMISSION_MODE_READ_ONLY", sandbox={"enabled": True},
                  maxArtifactBytes="100000", maxRounds=14)
    catalog("UpsertProject", project=dict(id="one", name="one", defaultPolicy=policy,
            defaultMcpIds=["alpha", "broken"], useDefaultMcpIds=True))
    catalog("UpsertProject", project=dict(id="two", name="two"))
    catalog("UpsertProject", project=dict(id="off", name="off", useDefaultMcpIds=True))
    catalog("UpsertProject", project=dict(id="one", name="edited"), updateFields=["name"])

    def run(project, steps, expected_tools, approvals=(), mode="ASK", **extra):
        script(steps)
        res = rpc("SubmitTurn", projectId=project, userInput={"blocks": [{"text": "policy test"}]},
                  policyOverride={"permissionMode": "PERMISSION_MODE_" + mode}, **extra)
        rid = res["runId"]
        decisions = iter(approvals)
        resolved = set()

        def finished():
            detail = rpc("GetSession", sessionId=res["sessionId"])["session"]
            for item in detail.get("pendingInterrupts", []):
                iid = item["interruptId"]
                if iid in resolved:
                    continue
                expected = next(decisions, None)
                assert expected and (item["agentName"], item["toolName"]) == expected[:2], item
                resolved.add(iid)
                rpc("ResolveInterrupt", resolution=dict(runId=rid, interruptId=iid,
                    decision="INTERRUPT_DECISION_" + expected[2]))
            return detail if not detail["summary"].get("activeRunId") else None

        detail = wait(finished, 20)
        assert detail["summary"]["lastRunStatus"] == "RUN_STATUS_COMPLETED", detail["summary"]
        assert len(resolved) == len(approvals) and len(steps) == len(server.calls)
        tools = [t["function"]["name"] for t in server.calls[0][2]["tools"]]
        assert sorted(t for t in tools if t.startswith("mcp__")) == expected_tools, tools
        events = connect_stream_events(url, rid)
        assert [e["mcpDiscovery"] for e in events if "mcpDiscovery" in e] == [detail["mcpDiscovery"]]
        return rid, detail

    alpha = ["mcp__alpha__other", "mcp__alpha__probe"]
    beta = ["mcp__beta__other", "mcp__beta__probe"]
    rid, detail = run("one", [tool("bash", command="echo forbidden"), tool(alpha[1]), tool(alpha[1]),
                        tool(alpha[0]), tool("subagent", prompt="check"), tool("grep", path="../", pattern="x"),
                        "child done", "done"], alpha,
                        [("main", alpha[1], "ALLOW_ALWAYS"), ("main", alpha[0], "DENY"), ("subagent", "grep", "DENY")])
    assert "R11_POLICY_MARKER" in str(server.calls[0][2]["messages"])
    assert "Permission denied" in str(server.calls[1][2]["messages"])
    assert "probe success" in str(server.calls[2][2]["messages"])
    assert "Permission denied" in str(server.calls[-2][2]["messages"])
    assert detail["mcpDiscovery"]["servers"][1]["error"]
    if swift:
        subprocess.run([swift, url, rid, "mcp"], check=True, timeout=20)
    assert (root / "alpha").read_text().splitlines() == ["start", "initialize", "tools/list", "tools/call", "tools/call"]
    assert not (root / "beta").exists()
    print("R11/R12/R13 project inheritance, main/child approvals, MCP registration and failure status passed")

    rid, _ = run("one", [tool("bash", command="pwd"), tool("write_file", path="bad", content="x"), "done"], [], mode="READ_ONLY")
    shell = next(m for m in server.calls[1][2]["messages"] if m["role"] == "tool")
    assert f"/scratch-{rid}" in str(shell) and "[exit code" not in str(shell), shell
    assert "Permission denied" in str([m for m in server.calls[2][2]["messages"] if m["role"] == "tool"][-1])
    run("one", ["done"], [], useMcpIdsOverride=True)
    run("off", [tool(beta[0]), "done"], [], useMcpIdsOverride=True, mcpIdsOverride=["beta"])
    assert "Permission denied" in str(server.calls[-1][2]["messages"])
    assert not (root / "beta").exists() and (root / "alpha").read_text().count("start") == 1
    run("two", [tool(beta[0]), tool(beta[0]), "done"], beta,
        [("main", beta[0], "ALLOW_ONCE"), ("main", beta[0], "DENY")])
    assert (root / "beta").read_text().count("tools/call") == 1
    assert (root / "beta").read_text().count("start") == 1
    print("R12/R13 read-only execution, disabled services and project isolation passed")
