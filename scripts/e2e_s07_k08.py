"""S07–S09 and K06–K08 end-to-end checks.
Invoked by e2e_recovery.py with its isolated control plane, worker, and mock SSE model.
"""
import http.server
import json
import sys
import threading
import urllib.error
from pathlib import Path

from e2e_verify import connect_unary, connect_stream_events

PNG_1X1_B64 = (
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="
)

RETRY_STDIO_MCP = """
import json, os, sys
flag = sys.argv[1]
seen_env = os.environ.get("API_TOKEN", "")
if not os.path.exists(flag):
    sys.exit(1)
for line in sys.stdin:
    msg = json.loads(line)
    if "id" not in msg:
        continue
    m = msg["method"]
    if m == "initialize":
        res = {"protocolVersion": "2025-06-18", "capabilities": {}}
    elif m == "tools/list":
        cur = msg.get("params", {}).get("cursor")
        if not cur:
            res = {"tools": [{"name": "step_one", "inputSchema": {"type": "object"}}], "nextCursor": "c2"}
        else:
            res = {"tools": [{"name": "step_two", "inputSchema": {"type": "object"}}], "nextCursor": "c2"}
    elif m == "tools/call":
        res = {"content": [{"type": "text", "text": "env_ok=" + str(seen_env == "secret-env-8888")}]}
    else:
        res = {}
    print(json.dumps({"jsonrpc": "2.0", "id": msg["id"], "result": res}), flush=True)
"""


class MockHttpMcpHandler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        body = self.rfile.read(length).decode("utf-8") if length else "{}"
        req = json.loads(body)
        auth = self.headers.get("Authorization", "")
        self.server.seen_auth.append(auth)
        method = req.get("method", "")
        if method == "notifications/initialized":
            self.send_response(202)
            self.end_headers()
            return
        req_id = req.get("id")
        if method == "initialize":
            resp = {"jsonrpc": "2.0", "id": req_id, "result": {"protocolVersion": "2025-06-18", "capabilities": {}}}
        elif method == "tools/list":
            cursor = (req.get("params") or {}).get("cursor")
            self.server.list_cursors.append(cursor)
            if not cursor:
                resp = {
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": {
                        "tools": [
                            {"name": "err_tool", "inputSchema": {"type": "object"}},
                            {"name": "rich_tool", "inputSchema": {"type": "object"}},
                        ],
                        "nextCursor": "p2",
                    },
                }
            else:
                resp = {
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": {
                        "tools": [{"name": "proto_err_tool", "inputSchema": {"type": "object"}}],
                        # Duplicate cursor intentionally sent to verify loop guard
                        "nextCursor": "p2",
                    },
                }
        elif method == "tools/call":
            name = (req.get("params") or {}).get("name")
            if name == "err_tool":
                resp = {
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": {
                        "isError": True,
                        "content": [{"type": "text", "text": "domain failure from mcp tool"}],
                    },
                }
            elif name == "rich_tool":
                resp = {
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "result": {
                        "content": [
                            {"type": "text", "text": "auth_ok=" + str(auth == "Bearer secret-xyz-9999")},
                            {"type": "image", "mimeType": "image/png", "data": PNG_1X1_B64},
                            {"type": "resource", "resource": {"uri": "mem://note", "text": "embedded resource text"}},
                        ]
                    },
                }
            elif name == "proto_err_tool":
                resp = {
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "error": {"code": -32001, "message": "upstream protocol error"},
                }
            else:
                resp = {"jsonrpc": "2.0", "id": req_id, "result": {"content": []}}
        else:
            resp = {"jsonrpc": "2.0", "id": req_id, "result": {}}

        payload = json.dumps(resp).encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)


def check_s07_k08(url, root, server, script, rpc, wait, tool):
    def catalog(method, **payload):
        return connect_unary(url, "/harness.v1.CatalogService/" + method, payload)

    def cluster(method, **payload):
        return connect_unary(url, "/harness.v1.ClusterAdminService/" + method, payload)

    # --- S07: Worker sandbox capabilities & run sandbox status ---
    workers = cluster("ListWorkers").get("workers", [])
    assert workers and workers[0].get("sandboxCapabilities", {}).get("backend"), workers
    print(f"S07 worker capabilities verified: {workers[0]['sandboxCapabilities']['backend']}")

    # --- K08: MCP secret masking, origin guard, and normalized prefix collision ---
    mcp_srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), MockHttpMcpHandler)
    mcp_srv.seen_auth = []
    mcp_srv.list_cursors = []
    mcp_thread = threading.Thread(target=mcp_srv.serve_forever, daemon=True)
    mcp_thread.start()
    mcp_url = f"http://127.0.0.1:{mcp_srv.server_address[1]}/mcp"

    try:
        saved_http = catalog(
            "UpsertMcpServer",
            mcpServer=dict(
                id="k08-http",
                name="K08 Demo",
                http=dict(
                    url=mcp_url,
                    headers={"Authorization": "Bearer secret-xyz-9999", "X-Env": "test"},
                ),
            ),
        )["mcpServer"]
        assert "secret-xyz-9999" not in saved_http["http"]["headers"].get("Authorization", ""), saved_http
        assert saved_http["http"]["headers"].get("X-Env") == "test"

        # Preserving secret on same origin works
        catalog(
            "UpsertMcpServer",
            mcpServer=dict(
                id="k08-http",
                name="K08 Demo",
                http=dict(url=mcp_url + "?v=2", headers={"X-Env": "test2"}),
            ),
            preserveSecretKeys=["Authorization"],
        )

        # Changing origin while preserving secret MUST fail
        try:
            catalog(
                "UpsertMcpServer",
                mcpServer=dict(
                    id="k08-http",
                    name="K08 Demo",
                    http=dict(url="http://127.0.0.1:1/other"),
                ),
                preserveSecretKeys=["Authorization"],
            )
            raise AssertionError("expected origin change with preserved secret to fail")
        except urllib.error.HTTPError as e:
            assert e.code == 400, e

        # Normalized prefix collision MUST fail ("K08 Demo" vs "k08_demo")
        try:
            catalog(
                "UpsertMcpServer",
                mcpServer=dict(
                    id="k08-dup",
                    name="k08_demo",
                    stdio=dict(command=sys.executable, args=["-c", "pass"]),
                ),
            )
            raise AssertionError("expected normalized prefix collision to fail")
        except urllib.error.HTTPError as e:
            assert e.code in (400, 409), e

        # Stdio MCP server with secret env & delayed readiness flag for K07
        flag = Path(root) / "k07_ready"
        saved_stdio = catalog(
            "UpsertMcpServer",
            mcpServer=dict(
                id="k07-stdio",
                name="K07 Stdio",
                stdio=dict(
                    command=sys.executable,
                    args=["-c", RETRY_STDIO_MCP, str(flag)],
                    env={"API_TOKEN": "secret-env-8888", "PLAIN": "hello"},
                ),
            ),
        )["mcpServer"]
        assert "secret-env-8888" not in saved_stdio["stdio"]["env"].get("API_TOKEN", ""), saved_stdio
        assert saved_stdio["stdio"]["env"].get("PLAIN") == "hello"

        # --- S09: Granular policy project validation, save/readback & enforcement ---
        proj_policy = dict(
            permissionMode="PERMISSION_MODE_AUTO_APPROVE",
            deniedCommandPrefixes=["echo blocked_s09"],
            allowedCommandPrefixes=["git status"],
            sandbox=dict(
                enabled=True,
                allowNetwork=False,
                protectedWritePaths=["locked.txt"],
            ),
        )
        proj = catalog(
            "UpsertProject",
            project=dict(
                id="proj-s07-k08",
                name="S07-K08 Project",
                defaultPolicy=proj_policy,
                defaultMcpIds=["k08-http", "k07-stdio"],
                useDefaultMcpIds=True,
            ),
        )["project"]
        assert proj["defaultPolicy"]["sandbox"]["protectedWritePaths"] == ["locked.txt"]
        assert proj["defaultPolicy"]["deniedCommandPrefixes"] == ["echo blocked_s09"]

        # Helper to run a turn with optional approval handler
        def run_turn(steps, sid="", approvals=(), policy_override=None, policy_fields=None, on_approval_start=None):
            script(steps)
            req = dict(
                projectId="proj-s07-k08",
                sessionId=sid,
                userInput={"blocks": [{"text": "verify"}]},
            )
            if policy_override is not None:
                req["policyOverride"] = policy_override
            if policy_fields is not None:
                req["policyOverrideFields"] = policy_fields
            res = rpc("SubmitTurn", **req)
            rid = res["runId"]
            decisions = iter(approvals)
            resolved = set()

            def finished():
                detail = rpc("GetSession", sessionId=res["sessionId"])["session"]
                for item in detail.get("pendingInterrupts", []):
                    iid = item["interruptId"]
                    if iid in resolved:
                        continue
                    if on_approval_start:
                        on_approval_start(res["sessionId"], item)
                    exp = next(decisions, None)
                    assert exp is not None, f"unexpected interrupt: {item}"
                    resolved.add(iid)
                    resolution = dict(
                        runId=rid,
                        interruptId=iid,
                        decision="INTERRUPT_DECISION_" + exp[0],
                    )
                    if len(exp) > 1 and exp[1]:
                        resolution["allowedPrefix"] = exp[1]
                    if len(exp) > 2 and exp[2]:
                        resolution["feedback"] = exp[2]
                    rpc("ResolveInterrupt", resolution=resolution)
                return detail if not detail["summary"].get("activeRunId") else None

            detail = wait(finished, 25)
            assert detail["summary"]["lastRunStatus"] == "RUN_STATUS_COMPLETED", detail["summary"]
            assert len(resolved) == len(approvals), (len(resolved), len(approvals))
            return rid, detail

        # --- K06 + S07 + S09 verification in AUTO_APPROVE ---
        rid, detail = run_turn(
            [
                tool("write_file", path="locked.txt", content="nope"),
                tool("bash", command="echo blocked_s09"),
                tool("mcp__K08_Demo__err_tool"),
                tool("mcp__K08_Demo__rich_tool"),
                tool("mcp__K08_Demo__proto_err_tool"),
                "k06 done",
            ]
        )
        # S07: SandboxStatus persisted on session and emitted as RunEvent
        assert detail.get("sandboxStatus", {}).get("backend"), detail
        events = connect_stream_events(url, rid)
        assert any("sandboxStatus" in e for e in events), events

        # K06: HTTP pagination fetched 2 pages & guarded against duplicate cursor
        assert mcp_srv.list_cursors == [None, "p2"], mcp_srv.list_cursors
        first_tools = [t["function"]["name"] for t in server.calls[0][2]["tools"]]
        assert "mcp__K08_Demo__err_tool" in first_tools
        assert "mcp__K08_Demo__rich_tool" in first_tools
        assert "mcp__K08_Demo__proto_err_tool" in first_tools
        assert "connect_mcp" in first_tools

        # S09: protectedWritePaths & deniedCommandPrefixes blocked even in AUTO_APPROVE
        tool_results = [
            b["toolResult"]
            for m in detail["messages"]
            for b in m.get("blocks", [])
            if "toolResult" in b
        ]
        assert tool_results[0]["isError"] and "受保护" in tool_results[0]["content"], tool_results[0]
        assert tool_results[1]["isError"] and "禁止前缀" in tool_results[1]["content"], tool_results[1]
        # K06: isError=true preserved; rich_tool decoded PNG image + resource + decrypted Authorization; protocol error distinct
        assert tool_results[2]["isError"] and "domain failure from mcp tool" in tool_results[2]["content"], tool_results[2]
        assert not tool_results[3].get("isError") and "auth_ok=True" in tool_results[3]["content"], tool_results[3]
        assert "embedded resource text" in tool_results[3]["content"], tool_results[3]
        assert len(tool_results[3].get("images", [])) == 1, tool_results[3]
        assert tool_results[4]["isError"] and "MCP protocol error" in tool_results[4]["content"], tool_results[4]
        # Verify rich_tool image was forwarded to model in next request
        assert "data:image/png;base64," in str(server.calls[4][2]["messages"])
        print("S07, S09, K06 & K08 HTTP checks passed")

        # --- K07: On-demand connect_mcp retry + unauthorized rejection + live tool refresh ---
        # Initially k07-stdio failed because flag file didn't exist
        stdio_status = next(s for s in detail["mcpDiscovery"]["servers"] if s["serverId"] == "k07-stdio")
        assert stdio_status["state"] == "MCP_CONNECTION_STATE_FAILED", stdio_status

        def connect_mcp_call(target_name):
            return {
                "tool_calls": [
                    {
                        "type": "function",
                        "index": 0,
                        "id": "call_connect_mcp_" + target_name.replace(" ", "_"),
                        "function": {"name": "connect_mcp", "arguments": json.dumps({"name": target_name})},
                    }
                ]
            }

        # Start a run while flag still doesn't exist so k07-stdio fails at run startup,
        # then create the flag mid-run via bash and recover via connect_mcp!
        rid_k07, detail_k07 = run_turn(
            [
                connect_mcp_call("unauthorized-server"),
                tool("bash", command=f"printf ready > '{flag}'", bypass_sandbox=True),
                connect_mcp_call("K07 Stdio"),
                tool("mcp__K07_Stdio__step_two"),
                "k07 done",
            ]
        )
        # Round 0 MUST NOT have k07-stdio tools yet (it failed at startup)
        initial_k07_tools = [t["function"]["name"] for t in server.calls[0][2]["tools"]]
        assert "mcp__K07_Stdio__step_two" not in initial_k07_tools, initial_k07_tools

        k07_events = [e["mcpDiscovery"] for e in connect_stream_events(url, rid_k07) if "mcpDiscovery" in e]
        assert any(
            s["serverId"] == "k07-stdio" and s.get("state") == "MCP_CONNECTION_STATE_CONNECTING"
            for ev in k07_events
            for s in ev.get("servers", [])
        ), k07_events
        # Round 3 (after connect_mcp succeeded mid-run) MUST have refreshed tools including both paginated stdio tools
        refreshed_tools = [t["function"]["name"] for t in server.calls[3][2]["tools"]]
        assert "mcp__K07_Stdio__step_one" in refreshed_tools and "mcp__K07_Stdio__step_two" in refreshed_tools, refreshed_tools
        k07_results = [
            b["toolResult"]
            for m in detail_k07["messages"]
            for b in m.get("blocks", [])
            if "toolResult" in b
        ]
        assert k07_results[0].get("isError") and "未获准" in k07_results[0]["content"], k07_results[0]
        assert not k07_results[1].get("isError"), k07_results[1]
        assert not k07_results[2].get("isError") and "发现 2 个工具" in k07_results[2]["content"], k07_results[2]
        assert not k07_results[3].get("isError") and "env_ok=True" in k07_results[3]["content"], k07_results[3]
        print("K07 on-demand connect_mcp, pagination, env decryption & tool refresh passed")

        # --- S08: Session grant persistence across turns, revocation, denial feedback, cross-session list ---
        ask_policy = dict(permissionMode="PERMISSION_MODE_ASK")
        saw_cross_session = []

        def check_pending_list(sid, item):
            pend = rpc("ListPendingInterrupts", projectId="proj-s07-k08").get("interrupts", [])
            if any(p["interruptId"] == item["interruptId"] and p["sessionId"] == sid for p in pend):
                saw_cross_session.append(item["interruptId"])

        # Turn 1 in ASK mode: grant rich_tool for session, deny err_tool with feedback
        _, detail_s08 = run_turn(
            [tool("mcp__K08_Demo__rich_tool"), tool("mcp__K08_Demo__err_tool"), "turn1 done"],
            approvals=[
                ("ALLOW_FOR_SESSION",),
                ("DENY", None, "请不要调用 err_tool，改用安全方案"),
            ],
            policy_override=ask_policy,
            on_approval_start=check_pending_list,
        )
        sid_s08 = detail_s08["summary"]["id"]
        assert len(saw_cross_session) == 2, saw_cross_session
        assert any(g["value"] == "mcp__K08_Demo__rich_tool" for g in detail_s08.get("sessionGrants", [])), detail_s08
        # Verify denial feedback reached the model!
        assert "请不要调用 err_tool，改用安全方案" in str(server.calls[2][2]["messages"])

        # Turn 2 in same session: rich_tool runs WITHOUT prompting (0 approvals)!
        _, detail_s08_t2 = run_turn(
            [tool("mcp__K08_Demo__rich_tool"), "turn2 done"],
            sid=sid_s08,
            approvals=(),
            policy_override=ask_policy,
        )
        assert detail_s08_t2["summary"]["id"] == sid_s08

        # Revoke session grant -> Turn 3 MUST prompt again!
        grant_id = detail_s08["sessionGrants"][0]["id"]
        rev = rpc("RevokeSessionGrant", sessionId=sid_s08, grantId=grant_id)
        assert not rev.get("grants"), rev
        run_turn(
            [tool("mcp__K08_Demo__rich_tool"), "turn3 done"],
            sid=sid_s08,
            approvals=[("ALLOW_ONCE",)],
            policy_override=ask_policy,
        )
        print("S08 session grants, cross-turn reuse, revocation, feedback & ListPendingInterrupts passed")
    finally:
        mcp_srv.shutdown()
