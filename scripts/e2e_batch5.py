#!/usr/bin/env python3
"""Verify that the live tool log address survives commit and a new run."""
import os
import re
import tempfile
from e2e_d01_d03 import run


def check(model, submit, _board, _sid):
    model.enqueue({"tool_calls": [("bash", {"command": "printf '%09000d\\nSPILL_END\\n' 1"})]},
                  {"text": "saved"})
    submit("produce a log")
    preview = next(m for m in model.requests[-1]["messages"] if m["role"] == "tool")
    match = re.search(r"Full output: (artifact://[0-9a-f-]{36})\n", preview["content"])
    assert match, preview["content"][:120]
    model.enqueue({"tool_calls": [("read_file", {"path": match[1], "offset": 2, "limit": 4})]},
                  {"text": "read"})
    submit("read the log")
    replayed = [m for m in model.requests[-1]["messages"] if m["role"] == "tool"]
    assert replayed[0] == preview
    assert "SPILL_END" in replayed[-1]["content"], replayed[-1]["content"][:120]
    print("63 matched preview, committed tool result and cross-run download")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as home:
        os.environ.update(HG_CACHE_63="1", HOME=home, HARNESS_DIAGNOSTICS="0")
        run(check)
