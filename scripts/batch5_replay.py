#!/usr/bin/env python3
"""Compare captured mock requests in separate processes. Does not use provider credentials."""
import hashlib
import json
import os
import re
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FLAGS = "09 17 32 33 34 35 37 38 63 64 64_FREEZE 65 66_PLAN 66_BATCH".split()


def digest(value):
    return hashlib.sha256(json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode()).hexdigest()


def capture(directory, flags):
    directory.mkdir()
    env = dict(os.environ, HG_REPLAY_DIR=str(directory), HARNESS_DIAGNOSTICS="0")
    env.update({"HG_CACHE_" + name: str(int(name in flags)) for name in FLAGS})
    result = subprocess.run(["cargo", "test", "--workspace", "batch5"], cwd=ROOT / "worker",
                            env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    if result.returncode:
        raise RuntimeError(result.stdout)
    data = {}
    for path in directory.glob("*.json"):
        raw = path.read_text()
        # The temp root is real. Only the per-test run UUID varies across processes.
        data[path.stem] = json.loads(re.sub(r"scratch-[0-9a-f-]{36}", "scratch-FIXTURE", raw))
    assert len(data) == 5
    return data


def compare(baseline, candidate, flags):
    for model, old in baseline.items():
        new = candidate[model]
        assert len(old) == len(new) == 2
        for a, b in zip(old, new):
            if "65" in flags and model in ("gemini-4-neon", "gpt-5"):
                assert "Workspace directory:" in str(a["input"][-1])
                a = dict(a, input=a["input"][:-1])
            assert digest(a) == digest(b), (model, flags, "unexpected wire body change")
        if len(flags) == len(FLAGS):
            key = "messages" if "messages" in new[0] else "input"
            hashes = [[digest(item) for item in body[key]] for body in new]
            common = sum(1 for i in range(len(hashes[0])) if hashes[0][:i+1] == hashes[1][:i+1])
            print(model, "requests=2", "tools_sha256=" + digest(new[0]["tools"]),
                  f"raw_item_prefix={common}/{len(hashes[0])}")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        base = capture(Path(tmp) / "baseline", [])
        for group in [[name] for name in FLAGS] + [FLAGS]:
            compare(base, capture(Path(tmp) / "-".join(group), group), group)
            print("PASS", ",".join(group))
