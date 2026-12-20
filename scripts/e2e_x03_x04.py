#!/usr/bin/env python3
"""Full-stack end-to-end verification for X03–X04 (and M07 tool switch interface)
using real Go Control Plane + real Rust Worker + REAL headless Google Chrome over CDP."""

import base64
import http.server
import json
import os
import shutil
import socket
import struct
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


def free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


class TestWebSite(http.server.ThreadingHTTPServer):
    allow_reuse_address = True

    def __init__(self, addr):
        super().__init__(addr, TestWebHandler)
        self.events = []
        self.lock = threading.Lock()


class TestWebHandler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        path = self.path.split("?")[0]
        if path == "/site-a":
            html = """<!doctype html>
<html><head><meta charset="utf-8"><title>Shop Demo A</title></head>
<body style="height:2200px;font-family:sans-serif;padding:24px;">
  <h1>HarnessGroup Demo Store</h1>
  <p id="status">READY_MARKER_A</p>
  <input id="search" name="q" type="text" placeholder="搜索商品" />
  <input id="pwd" name="password" type="password" placeholder="请输入密码" />
  <input id="otp" name="sms_code" type="text" placeholder="请输入短信验证码" />
  <button id="payBtn" onclick="document.getElementById('status').innerText='PAID_OK'; fetch('/paid');">提交订单</button>
  <button id="manualBtn" onclick="document.getElementById('status').innerText='USER_CLICKED_OK';">人工点击按钮</button>
  <a id="nextLink" href="/next">前往下一页</a>
  <div style="margin-top:1600px;">BOTTOM_SECTION</div>
</body></html>"""
            self._send_html(html)
        elif path == "/next":
            html = """<!doctype html>
<html><head><meta charset="utf-8"><title>Next Page</title></head>
<body><h1>NEXT_PAGE_MARKER</h1><a href="/site-a">返回首页</a></body></html>"""
            self._send_html(html)
        elif path == "/site-b":
            html = """<!doctype html>
<html><head><meta charset="utf-8"><title>Isolated Site B</title></head>
<body><h1>ISOLATED_SITE_B_ONLY</h1><button>按钮B</button></body></html>"""
            self._send_html(html)
        elif path == "/login":
            html = """<!doctype html>
<html><head><meta charset="utf-8"><title>Demo-欢迎登录</title></head>
<body><h1>LOGIN_WALL_PAGE</h1><input type="password" name="pwd" placeholder="密码" /></body></html>"""
            self._send_html(html)
        elif path == "/paid":
            with self.server.lock:
                self.server.events.append("paid")
            self.send_response(200)
            self.end_headers()
            self.wfile.write(b"ok")
        else:
            self.send_response(404)
            self.end_headers()

    def _send_html(self, html: str):
        data = html.encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


class ScriptedLlmServer(http.server.ThreadingHTTPServer):
    allow_reuse_address = True

    def __init__(self, addr):
        super().__init__(addr, ScriptedLlmHandler)
        self.handler_fn = None
        self.requests = []
        self.lock = threading.Lock()

    def set_handler(self, fn):
        with self.lock:
            self.handler_fn = fn
            self.requests.clear()

    def handle_req(self, body):
        with self.lock:
            idx = len(self.requests)
            self.requests.append(body)
            fn = self.handler_fn
        if fn is None:
            return {"text": "ok"}
        return fn(idx, body)


class ScriptedLlmHandler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        body = json.loads(self.rfile.read(length).decode("utf-8")) if length else {}
        spec = self.server.handle_req(body)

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


def wait_run(base_url: str, run_id: str, timeout: float = 45.0) -> dict:
    deadline = time.time() + timeout
    while time.time() < deadline:
        rec = connect_unary(base_url, "/harness.v1.ExecutionService/GetRun", {"runId": run_id}).get("run", {})
        st = rec.get("status", "")
        if st in (
            "RUN_STATUS_COMPLETED",
            "RUN_STATUS_FAILED",
            "RUN_STATUS_CANCELLED",
            "RUN_STATUS_PAUSED",
            "RUN_STATUS_FAILED_WORKER_LOST",
        ):
            return rec
        time.sleep(0.15)
    raise TimeoutError(f"run {run_id} did not finish within {timeout}s")


def last_tool_result(req_body: dict) -> str:
    for msg in reversed(req_body.get("messages", [])):
        if msg.get("role") == "tool":
            c = msg.get("content", "")
            if isinstance(c, str):
                return c
            if isinstance(c, list):
                return "\n".join(p.get("text", "") for p in c if isinstance(p, dict))
    return ""


def find_ref(snapshot_text: str, marker: str) -> int:
    for line in snapshot_text.splitlines():
        if line.startswith("[") and marker in line:
            end = line.find("]")
            if end > 1:
                return int(line[1:end])
    raise AssertionError(f"could not find ref for {marker!r} in:\n{snapshot_text}")


def subscribe_browser_frames(base_url: str, session_id: str, out_events: list, stop_ev: threading.Event):
    req_bytes = json.dumps({"sessionId": session_id}).encode("utf-8")
    enveloped = struct.pack(">BI", 0x00, len(req_bytes)) + req_bytes
    req = urllib.request.Request(
        f"{base_url}/harness.v1.ExecutionService/SubscribeBrowser",
        data=enveloped,
        headers={
            "Content-Type": "application/connect+json",
            "Connect-Protocol-Version": "1",
        },
        method="POST",
    )
    try:
        with urllib.request.urlopen(req, timeout=30) as resp:
            buf = bytearray()
            while not stop_ev.is_set():
                chunk = resp.read(4096)
                if not chunk:
                    break
                buf.extend(chunk)
                while len(buf) >= 5:
                    flags, length = struct.unpack(">BI", bytes(buf[:5]))
                    if len(buf) < 5 + length:
                        break
                    payload = bytes(buf[5 : 5 + length])
                    del buf[: 5 + length]
                    if flags & 0x02:
                        return
                    ev = json.loads(payload.decode("utf-8"))
                    out_events.append(ev)
    except Exception:
        pass


def main():
    cp_bin = ROOT / "bin" / "harness-control"
    wk_bin = ROOT / "bin" / "harnessd"
    assert cp_bin.exists() and wk_bin.exists(), "Build control and worker first (make control worker)"

    web_port = free_port()
    llm_port = free_port()
    cp_port = free_port()
    web_url = f"http://127.0.0.1:{web_port}"
    llm_url = f"http://127.0.0.1:{llm_port}/v1"
    cp_url = f"http://127.0.0.1:{cp_port}"

    web = TestWebSite(("127.0.0.1", web_port))
    llm = ScriptedLlmServer(("127.0.0.1", llm_port))
    threading.Thread(target=web.serve_forever, daemon=True).start()
    threading.Thread(target=llm.serve_forever, daemon=True).start()

    tmp = Path(tempfile.mkdtemp(prefix="hg-e2e-x03-x04-"))
    cp_proc = None
    wk_proc = None
    try:
        cp_proc = subprocess.Popen(
            [str(cp_bin), "--listen", f"127.0.0.1:{cp_port}", "--data-dir", str(tmp / "cp-data"), "--public-url", cp_url],
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )
        # Wait for /healthz
        for _ in range(50):
            try:
                with urllib.request.urlopen(f"{cp_url}/healthz", timeout=1) as r:
                    if r.status == 200:
                        break
            except Exception:
                time.sleep(0.1)

        wk_env = os.environ.copy()
        wk_env["HARNESS_BROWSER_PROFILE_DIR"] = str(tmp / "chrome-profile")
        wk_proc = subprocess.Popen(
            [str(wk_bin), "worker", "--control-url", cp_url, "--worker-id", "worker-browser-e2e"],
            env=wk_env,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )

        # Wait for worker registration and verify browserCapabilities reported.
        worker_info = None
        for _ in range(50):
            workers = connect_unary(cp_url, "/harness.v1.ClusterAdminService/ListWorkers", {}).get("workers", [])
            if workers and workers[0].get("online"):
                worker_info = workers[0]
                break
            time.sleep(0.15)
        assert worker_info is not None, "worker did not connect"
        br_caps = worker_info.get("browserCapabilities", {})
        assert br_caps.get("available") is True, f"expected Chrome/Chromium detected on worker, got {br_caps}"
        print(f"[1/6] Worker registered with browser capability: {br_caps.get('executableName')}")

        # Register vision-capable mock model profile (gpt-4o so browser_screenshot attaches real JPEG).
        prof = connect_unary(
            cp_url,
            "/harness.v1.CatalogService/UpsertModelProfile",
            {
                "profile": {
                    "id": "m-vision",
                    "name": "Mock Vision",
                    "kind": "PROVIDER_KIND_OPENAI_COMPATIBLE",
                    "baseUrl": llm_url,
                    "model": "gpt-4o",
                    "stream": True,
                    "isDefault": True,
                },
                "apiKey": "sk-test",
            },
        )["profile"]

        # Create two sessions for isolation tests.
        sess_a = connect_unary(cp_url, "/harness.v1.CatalogService/CreateSession", {"projectId": "default", "title": "Session A"})["session"]["summary"]["id"]
        sess_b = connect_unary(cp_url, "/harness.v1.CatalogService/CreateSession", {"projectId": "default", "title": "Session B"})["session"]["summary"]["id"]

        # ------------------------------------------------------------------
        # Test 1 (M07): browser_enabled=false hides all browser_* tools & blocks direct call
        # ------------------------------------------------------------------
        saw_disabled_tools = {}
        def script_disabled(idx, body):
            tool_names = [t["function"]["name"] for t in body.get("tools", [])]
            if idx == 0:
                saw_disabled_tools["names"] = tool_names
                # Hallucinate a browser_navigate call even though it was not advertised!
                return {"tool_calls": [{"id": "c_dis", "name": "browser_navigate", "arguments": {"url": f"{web_url}/site-a"}}]}
            saw_disabled_tools["err"] = last_tool_result(body)
            return {"text": "blocked as expected"}

        llm.set_handler(script_disabled)
        r_dis = connect_unary(
            cp_url,
            "/harness.v1.ExecutionService/SubmitTurn",
            {
                "projectId": "default",
                "sessionId": sess_a,
                "userInput": {"role": "user", "blocks": [{"text": "open browser"}]},
                "mainModelProfileId": prof["id"],
                "policyOverride": {
                    "permissionMode": "PERMISSION_MODE_AUTO_APPROVE",
                    "toolFeatures": {"browserEnabled": False},
                },
                "policyOverrideFields": ["tool_features.browser_enabled"],
            },
        )["runId"]
        rec = wait_run(cp_url, r_dis)
        assert rec["status"] == "RUN_STATUS_COMPLETED", rec
        assert not any(n.startswith("browser_") for n in saw_disabled_tools["names"]), saw_disabled_tools["names"]
        assert "启用 AI 浏览器" in saw_disabled_tools["err"], saw_disabled_tools["err"]
        print("[2/6] M07 tool switch verified: browser_* hidden and dispatch-gated when disabled")

        # ------------------------------------------------------------------
        # Test 2 (X03 + X04): All 11 browser tools, real JPEG screenshot, live screencast,
        # sensitive fields blocked, payment confirmation (deny + approve), handoff + user input
        # ------------------------------------------------------------------
        stream_events = []
        stop_stream = threading.Event()
        stream_thread = threading.Thread(
            target=subscribe_browser_frames,
            args=(cp_url, sess_a, stream_events, stop_stream),
            daemon=True,
        )
        stream_thread.start()
        time.sleep(0.25)

        state = {"refs": {}, "saw_screenshot_image": False, "pwd_err": "", "otp_err": "", "pay_deny_err": "", "handoff_out": "", "after_handoff_snap": ""}

        def script_full_browser(idx, body):
            if idx == 0:
                tool_names = [t["function"]["name"] for t in body.get("tools", [])]
                expected_11 = {
                    "browser_navigate", "browser_snapshot", "browser_click", "browser_type",
                    "browser_scroll", "browser_press_key", "browser_screenshot", "browser_wait",
                    "browser_back", "browser_handoff", "browser_close",
                }
                assert expected_11.issubset(set(tool_names)), f"missing browser tools: {expected_11 - set(tool_names)}"
                return {"tool_calls": [{"id": "t0", "name": "browser_navigate", "arguments": {"url": f"{web_url}/site-a"}}]}
            if idx == 1:
                assert "Shop Demo A" in last_tool_result(body), last_tool_result(body)
                return {"tool_calls": [{"id": "t1", "name": "browser_snapshot", "arguments": {}}]}
            if idx == 2:
                snap = last_tool_result(body)
                state["refs"]["search"] = find_ref(snap, "搜索商品")
                state["refs"]["pwd"] = find_ref(snap, "密码")
                state["refs"]["otp"] = find_ref(snap, "短信验证码")
                state["refs"]["pay"] = find_ref(snap, "提交订单")
                state["refs"]["next"] = find_ref(snap, "前往下一页")
                # Try typing into normal search field
                return {"tool_calls": [{"id": "t2", "name": "browser_type", "arguments": {"ref": state["refs"]["search"], "text": "MacBook"}}]}
            if idx == 3:
                assert "输入 7 个字符" in last_tool_result(body), last_tool_result(body)
                # Try typing into password field (MUST BE BLOCKED)
                return {"tool_calls": [{"id": "t3", "name": "browser_type", "arguments": {"ref": state["refs"]["pwd"], "text": "hunter2"}}]}
            if idx == 4:
                state["pwd_err"] = last_tool_result(body)
                # Try typing into captcha/验证码 field (MUST BE BLOCKED)
                return {"tool_calls": [{"id": "t4", "name": "browser_type", "arguments": {"ref": state["refs"]["otp"], "text": "123456"}}]}
            if idx == 5:
                state["otp_err"] = last_tool_result(body)
                # Scroll down
                return {"tool_calls": [{"id": "t5", "name": "browser_scroll", "arguments": {"direction": "down", "amount": 400}}]}
            if idx == 6:
                assert "已向下滚动" in last_tool_result(body), last_tool_result(body)
                # Press key Home + take screenshot
                return {"tool_calls": [
                    {"id": "t6a", "name": "browser_press_key", "arguments": {"key": "Home"}},
                    {"id": "t6b", "name": "browser_screenshot", "arguments": {}},
                ]}
            if idx == 7:
                # Verify real JPEG image block was attached to the LLM request!
                for msg in body.get("messages", []):
                    c = msg.get("content")
                    if isinstance(c, list):
                        for part in c:
                            if isinstance(part, dict) and part.get("type") == "image_url":
                                url_val = part.get("image_url", {}).get("url", "")
                                if url_val.startswith("data:image/jpeg;base64,") and len(url_val) > 500:
                                    state["saw_screenshot_image"] = True
                return {"tool_calls": [{"id": "t7", "name": "browser_wait", "arguments": {"seconds": 3, "text": "READY_MARKER_A"}}]}
            if idx == 8:
                assert "已出现文字「READY_MARKER_A」" in last_tool_result(body), last_tool_result(body)
                # Re-snapshot after scroll/press_key
                return {"tool_calls": [{"id": "t8", "name": "browser_snapshot", "arguments": {}}]}
            if idx == 9:
                snap = last_tool_result(body)
                state["refs"]["pay"] = find_ref(snap, "提交订单")
                state["refs"]["next"] = find_ref(snap, "前往下一页")
                # Click payment button -> triggers payment approval even under AUTO_APPROVE (will be DENIED first)
                return {"tool_calls": [{"id": "t9", "name": "browser_click", "arguments": {"ref": state["refs"]["pay"]}}]}
            if idx == 10:
                state["pay_deny_err"] = last_tool_result(body)
                # Click payment button again -> will be APPROVED once
                return {"tool_calls": [{"id": "t10", "name": "browser_click", "arguments": {"ref": state["refs"]["pay"]}}]}
            if idx == 11:
                assert "已点击" in last_tool_result(body), last_tool_result(body)
                # Re-snapshot then click normal link to /next
                return {"tool_calls": [{"id": "t11", "name": "browser_snapshot", "arguments": {}}]}
            if idx == 12:
                snap = last_tool_result(body)
                assert "PAID_OK" in snap, snap
                next_ref = find_ref(snap, "前往下一页")
                return {"tool_calls": [{"id": "t12", "name": "browser_click", "arguments": {"ref": next_ref}}]}
            if idx == 13:
                assert "/next" in last_tool_result(body), last_tool_result(body)
                # Go back
                return {"tool_calls": [{"id": "t13", "name": "browser_back", "arguments": {}}]}
            if idx == 14:
                assert "/site-a" in last_tool_result(body), last_tool_result(body)
                # Handoff to user!
                return {"tool_calls": [{"id": "t14", "name": "browser_handoff", "arguments": {"reason": "请手动点击人工按钮并交还给 AI"}}]}
            if idx == 15:
                state["handoff_out"] = last_tool_result(body)
                return {"tool_calls": [{"id": "t15", "name": "browser_snapshot", "arguments": {}}]}
            if idx == 16:
                state["after_handoff_snap"] = last_tool_result(body)
                return {"text": "all browser actions verified"}
            return {"text": "done"}

        llm.set_handler(script_full_browser)
        run_a = connect_unary(
            cp_url,
            "/harness.v1.ExecutionService/SubmitTurn",
            {
                "projectId": "default",
                "sessionId": sess_a,
                "userInput": {"role": "user", "blocks": [{"text": "test browser"}]},
                "mainModelProfileId": prof["id"],
                "policyOverride": {
                    "permissionMode": "PERMISSION_MODE_AUTO_APPROVE",
                    "toolFeatures": {"browserEnabled": True},
                },
            },
        )["runId"]

        # Coordinate interrupts for payment deny -> payment approve -> handoff user input & return
        pay_count = 0
        handoff_handled = False
        handled_ids = set()
        deadline = time.time() + 60.0
        while time.time() < deadline:
            rec = connect_unary(cp_url, "/harness.v1.ExecutionService/GetRun", {"runId": run_a}).get("run", {})
            if rec.get("status") in ("RUN_STATUS_COMPLETED", "RUN_STATUS_FAILED", "RUN_STATUS_CANCELLED", "RUN_STATUS_PAUSED"):
                break
            pending = connect_unary(cp_url, "/harness.v1.ExecutionService/ListPendingInterrupts", {}).get("interrupts", [])
            for intr in pending:
                iid = intr["interruptId"]
                if iid in handled_ids:
                    continue
                handled_ids.add(iid)
                if intr.get("toolName") == "browser_click":
                    pay_count += 1
                    dec = "INTERRUPT_DECISION_DENY" if pay_count == 1 else "INTERRUPT_DECISION_ALLOW_ONCE"
                    connect_unary(
                        cp_url,
                        "/harness.v1.ExecutionService/ResolveInterrupt",
                        {"resolution": {"interruptId": iid, "runId": run_a, "decision": dec}},
                    )
                elif intr.get("kind") == "INTERRUPT_KIND_BROWSER_TAKEOVER" or intr.get("toolName") == "browser_handoff":
                    handoff_handled = True
                    # Verify controller is USER and forward user input (reload/navigate or key/click) via Control Plane!
                    br_st = connect_unary(cp_url, "/harness.v1.ExecutionService/GetBrowserState", {"sessionId": sess_a})["state"]
                    assert br_st.get("controller") == "BROWSER_CONTROLLER_USER", br_st
                    # Navigate via user input during takeover so snapshot after handoff visibly changes!
                    connect_unary(
                        cp_url,
                        "/harness.v1.ExecutionService/SendBrowserInput",
                        {
                            "sessionId": sess_a,
                            "input": {"kind": "BROWSER_INPUT_KIND_NAVIGATE", "text": f"{web_url}/next"},
                        },
                    )
                    time.sleep(0.8)
                    # Hand control back to AI!
                    connect_unary(
                        cp_url,
                        "/harness.v1.ExecutionService/SetBrowserController",
                        {"sessionId": sess_a, "controller": "BROWSER_CONTROLLER_AI"},
                    )
            time.sleep(0.15)

        rec = wait_run(cp_url, run_a)
        stop_stream.set()
        stream_thread.join(timeout=2)

        assert rec["status"] == "RUN_STATUS_COMPLETED", f"run_a failed: {rec}"
        assert "密码/银行卡/验证码" in state["pwd_err"], state["pwd_err"]
        assert "密码/银行卡/验证码" in state["otp_err"], state["otp_err"]
        assert "支付/下单" in state["pay_deny_err"], state["pay_deny_err"]
        assert pay_count == 2, f"expected 2 payment prompts, got {pay_count}"
        assert len(web.events) == 1, f"expected payment executed exactly once, got {web.events}"
        assert state["saw_screenshot_image"], "browser_screenshot did not attach real JPEG to vision LLM request"
        assert handoff_handled, "handoff takeover was not triggered"
        assert "交还控制" in state["handoff_out"] and "browser_snapshot" in state["handoff_out"], state["handoff_out"]
        assert "NEXT_PAGE_MARKER" in state["after_handoff_snap"], state["after_handoff_snap"]

        jpeg_frames = [e for e in stream_events if e.get("jpegFrame")]
        assert len(jpeg_frames) >= 1, f"expected live JPEG screencast frames over SubscribeBrowser, got {len(stream_events)} events"
        first_jpeg = base64.b64decode(jpeg_frames[0]["jpegFrame"])
        assert first_jpeg[:3] == b"\xff\xd8\xff", "screencast frame is not valid JPEG"
        print(f"[3/6] All 11 browser tools + screenshot + sensitive/payment guards + handoff passed! ({len(jpeg_frames)} live JPEG frames received)")

        # ------------------------------------------------------------------
        # Test 3 (X03): Multi-session isolation (Session B opens /site-b & closes; Session A stays on /next)
        # ------------------------------------------------------------------
        iso_out = {}
        def script_session_b(idx, body):
            if idx == 0:
                return {"tool_calls": [{"id": "b0", "name": "browser_navigate", "arguments": {"url": f"{web_url}/site-b"}}]}
            if idx == 1:
                return {"tool_calls": [{"id": "b1", "name": "browser_snapshot", "arguments": {}}]}
            if idx == 2:
                iso_out["snap_b"] = last_tool_result(body)
                return {"tool_calls": [{"id": "b2", "name": "browser_close", "arguments": {}}]}
            return {"text": "session B closed"}

        llm.set_handler(script_session_b)
        run_b = connect_unary(
            cp_url,
            "/harness.v1.ExecutionService/SubmitTurn",
            {
                "projectId": "default",
                "sessionId": sess_b,
                "userInput": {"role": "user", "blocks": [{"text": "open site B"}]},
                "mainModelProfileId": prof["id"],
                "policyOverride": {
                    "permissionMode": "PERMISSION_MODE_AUTO_APPROVE",
                    "toolFeatures": {"browserEnabled": True},
                },
            },
        )["runId"]
        assert wait_run(cp_url, run_b)["status"] == "RUN_STATUS_COMPLETED"
        assert "ISOLATED_SITE_B_ONLY" in iso_out["snap_b"]
        assert "NEXT_PAGE_MARKER" not in iso_out["snap_b"]
        print("[4/6] Session B opened /site-b and closed its own tab")

        # Verify Session A's tab is STILL alive and still on /next!
        def script_session_a_still_alive(idx, body):
            if idx == 0:
                return {"tool_calls": [{"id": "a_chk", "name": "browser_snapshot", "arguments": {}}]}
            if idx == 1:
                iso_out["snap_a_after_b_close"] = last_tool_result(body)
                return {"tool_calls": [{"id": "a_cls", "name": "browser_close", "arguments": {}}]}
            return {"text": "session A verified and closed"}

        llm.set_handler(script_session_a_still_alive)
        run_a2 = connect_unary(
            cp_url,
            "/harness.v1.ExecutionService/SubmitTurn",
            {
                "projectId": "default",
                "sessionId": sess_a,
                "userInput": {"role": "user", "blocks": [{"text": "check tab A"}]},
                "mainModelProfileId": prof["id"],
                "policyOverride": {
                    "permissionMode": "PERMISSION_MODE_AUTO_APPROVE",
                    "toolFeatures": {"browserEnabled": True},
                },
            },
        )["runId"]
        assert wait_run(cp_url, run_a2)["status"] == "RUN_STATUS_COMPLETED"
        assert "NEXT_PAGE_MARKER" in iso_out["snap_a_after_b_close"], iso_out["snap_a_after_b_close"]
        assert "ISOLATED_SITE_B_ONLY" not in iso_out["snap_a_after_b_close"]
        st_a = connect_unary(cp_url, "/harness.v1.ExecutionService/GetBrowserState", {"sessionId": sess_a})["state"]
        assert not st_a.get("active", False), f"expected session A tab closed, got {st_a}"
        print("[5/6] Multi-session isolation verified: Session B close did not affect Session A")

        # ------------------------------------------------------------------
        # Test 4 (X04): Login wall detection flag (`loginPage=true`)
        # ------------------------------------------------------------------
        def script_login_wall(idx, body):
            if idx == 0:
                return {"tool_calls": [{"id": "l0", "name": "browser_navigate", "arguments": {"url": f"{web_url}/login"}}]}
            if idx == 1:
                iso_out["login_nav"] = last_tool_result(body)
                return {"tool_calls": [{"id": "l1", "name": "browser_close", "arguments": {}}]}
            return {"text": "done"}

        llm.set_handler(script_login_wall)
        run_login = connect_unary(
            cp_url,
            "/harness.v1.ExecutionService/SubmitTurn",
            {
                "projectId": "default",
                "sessionId": sess_b,
                "userInput": {"role": "user", "blocks": [{"text": "open login"}]},
                "mainModelProfileId": prof["id"],
                "policyOverride": {
                    "permissionMode": "PERMISSION_MODE_AUTO_APPROVE",
                    "toolFeatures": {"browserEnabled": True},
                },
            },
        )["runId"]
        assert wait_run(cp_url, run_login)["status"] == "RUN_STATUS_COMPLETED"
        assert "browser_handoff" in iso_out["login_nav"], iso_out["login_nav"]
        print("[6/6] Login wall warning verified!")
        print("\nALL X03–X04 + M07 FULL-STACK REAL-CHROME E2E CHECKS PASSED!")
    finally:
        for proc in (wk_proc, cp_proc):
            if proc is not None and proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    proc.kill()
        web.shutdown()
        llm.shutdown()
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    main()
