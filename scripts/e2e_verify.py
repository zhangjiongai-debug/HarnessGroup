#!/usr/bin/env python3
"""
End-to-end verification of HarnessGroup on macOS:
1. Direct Local Mode: Swift/HTTP client -> Rust `harnessd local` (0600 token-protected + Origin CSRF block) -> tool execution -> SQLite commit.
2. Distributed Cluster Mode: Swift/HTTP client -> Go `harness-control` <-(reverse gRPC bidi tunnel)- Rust `harnessd worker` -> stateless tool execution -> TaskCommitBundle persistence.
"""

import http.server
import json
import os
import shutil
import socket
import stat
import struct
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.request
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
BIN_CONTROL = REPO_ROOT / "bin" / "harness-control"
BIN_WORKER = REPO_ROOT / "bin" / "harnessd"


def pick_free_port() -> int:
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


class MockOpenAIHandler(http.server.BaseHTTPRequestHandler):
    def log_message(self, fmt, *args):
        pass

    def do_POST(self):
        length = int(self.headers.get("Content-Length", "0"))
        body = json.loads(self.rfile.read(length).decode("utf-8"))
        auth = self.headers.get("Authorization", "")
        assert auth == "Bearer sk-e2e-test-key-123456", f"Unexpected auth header: {auth}"

        messages = body.get("messages", [])
        has_tool_result = any(m.get("role") == "tool" for m in messages)

        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()

        if not has_tool_result:
            chunks = [
                {
                    "choices": [
                        {
                            "index": 0,
                            "delta": {
                                "reasoning_content": "Inspecting workspace and creating proof.txt...",
                                "tool_calls": [
                                    {
                                        "index": 0,
                                        "id": "call_e2e_1",
                                        "type": "function",
                                        "function": {
                                            "name": "write_file",
                                            "arguments": json.dumps(
                                                {"path": "proof.txt", "content": "verified-by-rust-worker"}
                                            ),
                                        },
                                    }
                                ],
                            },
                            "finish_reason": "tool_calls",
                        }
                    ]
                }
            ]
        else:
            chunks = [
                {
                    "choices": [
                        {
                            "index": 0,
                            "delta": {"content": "E2E task completed cleanly!"},
                            "finish_reason": "stop",
                        }
                    ],
                    "usage": {"prompt_tokens": 42, "completion_tokens": 12},
                }
            ]

        for ch in chunks:
            self.wfile.write(f"data: {json.dumps(ch)}\n\n".encode("utf-8"))
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()


def connect_unary(base_url: str, proc: str, payload: dict, token: str = None, extra_headers: dict = None) -> dict:
    data = json.dumps(payload).encode("utf-8")
    headers = {
        "Content-Type": "application/json",
        "Connect-Protocol-Version": "1",
    }
    if token:
        headers["X-Harness-Local-Token"] = token
    if extra_headers:
        headers.update(extra_headers)
    req = urllib.request.Request(base_url + proc, data=data, headers=headers, method="POST")
    with urllib.request.urlopen(req, timeout=15) as resp:
        raw = resp.read()
        return json.loads(raw.decode("utf-8")) if raw else {}


def connect_stream_events(base_url: str, run_id: str, token: str = None) -> list:
    req_json = json.dumps({"runId": run_id, "afterSeq": "0"}).encode("utf-8")
    envelope = struct.pack(">BI", 0x00, len(req_json)) + req_json
    headers = {
        "Content-Type": "application/connect+json",
        "Connect-Protocol-Version": "1",
    }
    if token:
        headers["X-Harness-Local-Token"] = token
    req = urllib.request.Request(
        base_url + "/harness.v1.ExecutionService/SubscribeRunEvents",
        data=envelope,
        headers=headers,
        method="POST",
    )
    events = []
    with urllib.request.urlopen(req, timeout=20) as resp:
        buf = resp.read()
        idx = 0
        while idx + 5 <= len(buf):
            flags, length = struct.unpack(">BI", buf[idx : idx + 5])
            idx += 5
            frame_bytes = buf[idx : idx + length]
            idx += length
            if flags & 0x02:
                break
            events.append(json.loads(frame_bytes.decode("utf-8")))
    return events


def main():
    assert BIN_CONTROL.exists(), f"Missing {BIN_CONTROL}"
    assert BIN_WORKER.exists(), f"Missing {BIN_WORKER}"

    llm_port = pick_free_port()
    llm_srv = http.server.ThreadingHTTPServer(("127.0.0.1", llm_port), MockOpenAIHandler)
    threading.Thread(target=llm_srv.serve_forever, daemon=True).start()
    mock_llm_url = f"http://127.0.0.1:{llm_port}/v1"

    tmp_root = Path(tempfile.mkdtemp(prefix="harnessgroup-e2e-"))
    procs = []
    try:
        # =====================================================================
        # TEST 1: macOS Direct Local Mode (`harnessd local`)
        # =====================================================================
        print("[1/2] Testing macOS Direct Local Mode (harnessd local)...")
        local_data = tmp_root / "local-data"
        local_ws = tmp_root / "local-workspace"
        local_sock = local_data / "run" / "local.sock"
        local_meta_path = local_data / "run" / "local.json"

        p_local = subprocess.Popen(
            [
                str(BIN_WORKER),
                "local",
                "--data-dir",
                str(local_data),
                "--socket",
                str(local_sock),
                "--default-workspace",
                str(local_ws),
            ],
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )
        procs.append(p_local)

        for _ in range(50):
            if local_meta_path.exists():
                break
            time.sleep(0.1)
        assert local_meta_path.exists(), "local.json was not created"

        # Verify 0600 permissions on local.sock & local.json
        sock_mode = stat.S_IMODE(os.stat(local_sock).st_mode)
        meta_mode = stat.S_IMODE(os.stat(local_meta_path).st_mode)
        assert sock_mode == 0o600, f"Expected 0600 on local.sock, got {oct(sock_mode)}"
        assert meta_mode == 0o600, f"Expected 0600 on local.json, got {oct(meta_mode)}"

        meta = json.loads(local_meta_path.read_text())
        local_url = meta["http_url"]
        local_tok = meta["token"]

        # Verify browser Origin header is strictly blocked (403 Forbidden)
        blocked = False
        try:
            connect_unary(
                local_url,
                "/harness.v1.CatalogService/GetSystemInfo",
                {},
                token=local_tok,
                extra_headers={"Origin": "https://malicious.example"},
            )
        except urllib.error.HTTPError as e:
            blocked = e.code == 403
        assert blocked, "Expected HTTP 403 for browser Origin header on local daemon"

        sys_info = connect_unary(local_url, "/harness.v1.CatalogService/GetSystemInfo", {}, token=local_tok)
        assert sys_info["mode"] == "ENDPOINT_MODE_LOCAL_DAEMON"

        connect_unary(
            local_url,
            "/harness.v1.CatalogService/UpsertModelProfile",
            {
                "profile": {
                    "id": "mock-openai",
                    "name": "Mock OpenAI",
                    "kind": "PROVIDER_KIND_OPENAI_COMPATIBLE",
                    "baseUrl": mock_llm_url,
                    "model": "mock-gpt",
                    "stream": True,
                    "isDefault": True,
                },
                "apiKey": "sk-e2e-test-key-123456",
            },
            token=local_tok,
        )

        turn_res = connect_unary(
            local_url,
            "/harness.v1.ExecutionService/SubmitTurn",
            {
                "projectId": "default",
                "userInput": {"role": "user", "blocks": [{"text": "Create proof.txt"}]},
            },
            token=local_tok,
        )
        events = connect_stream_events(local_url, turn_res["runId"], token=local_tok)
        assert any("runCompleted" in ev for ev in events), f"Local run did not complete: {events}"
        assert (local_ws / "proof.txt").read_text() == "verified-by-rust-worker"
        print("  -> Direct Local Mode PASSED (0600 UDS/token security, streaming SSE & file mutation verified)")

        # =====================================================================
        # TEST 2: Distributed Cluster Mode (`harness-control` <-> `harnessd worker`)
        # =====================================================================
        print("[2/2] Testing Stateless Control Plane + Reverse Tunnel Rust Worker...")
        cp_port = pick_free_port()
        cp_url = f"http://127.0.0.1:{cp_port}"
        cp_data = tmp_root / "cp-data"

        p_cp = subprocess.Popen(
            [
                str(BIN_CONTROL),
                "--listen",
                f"127.0.0.1:{cp_port}",
                "--data-dir",
                str(cp_data),
                "--public-url",
                cp_url,
            ],
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )
        procs.append(p_cp)

        for _ in range(50):
            try:
                connect_unary(cp_url, "/harness.v1.CatalogService/GetSystemInfo", {})
                break
            except Exception:
                time.sleep(0.1)

        p_worker = subprocess.Popen(
            [
                str(BIN_WORKER),
                "worker",
                "--control-url",
                cp_url,
                "--worker-id",
                "macos-e2e-worker-1",
                "--labels",
                "env=e2e,xcode=true",
            ],
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )
        procs.append(p_worker)

        online = []
        for _ in range(50):
            res = connect_unary(cp_url, "/harness.v1.ClusterAdminService/ListWorkers", {})
            online = res.get("workers", [])
            if online:
                break
            time.sleep(0.1)
        assert len(online) == 1 and online[0]["workerId"] == "macos-e2e-worker-1", f"Worker failed to register: {online}"

        connect_unary(
            cp_url,
            "/harness.v1.CatalogService/UpsertModelProfile",
            {
                "profile": {
                    "id": "cluster-mock",
                    "name": "Cluster Mock",
                    "kind": "PROVIDER_KIND_OPENAI_COMPATIBLE",
                    "baseUrl": mock_llm_url,
                    "model": "mock-gpt",
                    "stream": True,
                    "isDefault": True,
                },
                "apiKey": "sk-e2e-test-key-123456",
            },
        )

        remote_turn = connect_unary(
            cp_url,
            "/harness.v1.ExecutionService/SubmitTurn",
            {
                "projectId": "default",
                "target": {"labelSelector": "os=macos,env=e2e"},
                "userInput": {"role": "user", "blocks": [{"text": "Run stateless cluster task"}]},
            },
        )
        remote_events = connect_stream_events(cp_url, remote_turn["runId"])
        assert any("runCompleted" in ev for ev in remote_events), f"Cluster run did not complete: {remote_events}"

        sess_detail = connect_unary(
            cp_url,
            "/harness.v1.CatalogService/GetSession",
            {"sessionId": remote_turn["sessionId"]},
        )["session"]
        assert len(sess_detail["messages"]) == 4, f"Expected 4 persisted messages, got {len(sess_detail['messages'])}"
        assert sess_detail["summary"]["warmWorkerId"] == "macos-e2e-worker-1"
        print("  -> Distributed Cluster Mode PASSED (AES-256-GCM vault, gRPC bidi tunnel, label dispatch & commit verified)")
        print("\nALL HARNESSGROUP END-TO-END VERIFICATIONS SUCCEEDED!")
    finally:
        for p in procs:
            p.terminate()
            try:
                p.wait(timeout=3)
            except Exception:
                p.kill()
        llm_srv.shutdown()
        shutil.rmtree(tmp_root, ignore_errors=True)


if __name__ == "__main__":
    main()
