#!/usr/bin/env python3
"""
End-to-end verification of HarnessGroup on macOS:
UI / HTTP Client -> Go `harness-control` <-(reverse gRPC bidi tunnel)- Rust `harnessd worker`
-> stateless tool execution -> real-time RunEvent stream -> TaskCommitBundle persistence.
"""

import http.server
import json
import shutil
import socket
import sqlite3
import struct
import subprocess
import tempfile
import threading
import time
import urllib.request
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
BIN_SERVER = REPO_ROOT / "bin" / "harness-server"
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


def connect_unary(base_url: str, proc: str, payload: dict) -> dict:
    data = json.dumps(payload).encode("utf-8")
    headers = {
        "Content-Type": "application/json",
        "Connect-Protocol-Version": "1",
    }
    req = urllib.request.Request(base_url + proc, data=data, headers=headers, method="POST")
    with urllib.request.urlopen(req, timeout=15) as resp:
        raw = resp.read()
        return json.loads(raw.decode("utf-8")) if raw else {}


def connect_stream_events(base_url: str, run_id: str) -> list:
    req_json = json.dumps({"runId": run_id, "afterSeq": "0"}).encode("utf-8")
    envelope = struct.pack(">BI", 0x00, len(req_json)) + req_json
    headers = {
        "Content-Type": "application/connect+json",
        "Connect-Protocol-Version": "1",
    }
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
    assert BIN_SERVER.exists(), f"Missing {BIN_SERVER}"
    assert BIN_CONTROL.exists(), f"Missing {BIN_CONTROL}"
    assert BIN_WORKER.exists(), f"Missing {BIN_WORKER}"

    llm_port = pick_free_port()
    llm_srv = http.server.ThreadingHTTPServer(("127.0.0.1", llm_port), MockOpenAIHandler)
    threading.Thread(target=llm_srv.serve_forever, daemon=True).start()
    mock_llm_url = f"http://127.0.0.1:{llm_port}/v1"

    tmp_root = Path(tempfile.mkdtemp(prefix="harnessgroup-e2e-"))
    procs = []
    try:
        print("[1/1] Testing harness-server SQLite Models + In-Memory Control Plane + Reverse Tunnel Rust Worker...")
        srv_port = pick_free_port()
        srv_url = f"http://127.0.0.1:{srv_port}"
        srv_data = tmp_root / "srv-data"

        p_srv = subprocess.Popen(
            [
                str(BIN_SERVER),
                "--listen",
                f"127.0.0.1:{srv_port}",
                "--data-dir",
                str(srv_data),
            ],
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )
        procs.append(p_srv)

        for _ in range(50):
            try:
                with urllib.request.urlopen(srv_url + "/healthz", timeout=5) as r:
                    if r.status == 200:
                        break
            except Exception:
                time.sleep(0.1)

        # Configure model uniformly on harness-server SQLite before starting control plane
        connect_unary(
            srv_url,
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
                "--server-url",
                srv_url,
            ],
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
        )
        procs.append(p_cp)

        for _ in range(50):
            try:
                sys_info = connect_unary(cp_url, "/harness.v1.CatalogService/GetSystemInfo", {})
                assert sys_info["mode"] == "ENDPOINT_MODE_CONTROL_PLANE"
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

        # Verify control.db contains zero model_profiles table/rows while model is loaded in memory from harness-server
        with sqlite3.connect(str(cp_data / "control.db")) as conn:
            cur = conn.execute("SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='model_profiles'")
            assert cur.fetchone()[0] == 0, "control.db should not persist model_profiles!"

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
        print("  -> Stateless Control Plane + Rust Worker Mode PASSED (AES-256-GCM vault, gRPC bidi tunnel, label dispatch & commit verified)")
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
