#!/usr/bin/env python3
"""Tool and panel workflow paths with a real worker and scripted model."""
import json
import time

from e2e_d01_d03 import run


def check(model, submit, board, sid):
    def last_tool_result():
        # A transient runtime reminder can follow the tool result.
        return next(m["content"] for m in reversed(model.requests[-1]["messages"])
                    if m["role"] == "tool")

    definition = {"name": "review", "description": "Review input",
                  "phases": [{"name": "first", "steps": [{"label": "draft", "prompt": "{{args.input}}"}]},
                             {"name": "second", "steps": [{"label": "final", "prompt": "check {{steps.draft}}"}]}],
                  "output": "result={{steps.final}}"}
    saved = board("save_workflow", definition=json.dumps(definition))
    assert saved["workflows"][0]["params"] == {"input": "required"}
    model.enqueue({"tool_calls": [("Workflow", {"name": "review", "args": {"input": "source"}})]},
                  {"text": "DRAFT"}, {"status": 503}, {"text": "failure noted"})
    submit("run review")
    failed = board("list_workflows")["history"][0]
    assert failed["status"] == "failed" and failed["calls"] == 2, failed
    assert failed["id"] in last_tool_result()
    assert not any(req.get("tools") for req in model.requests[1:3])
    assert model.requests[2]["messages"][-1]["content"] == "check DRAFT"
    model.enqueue({"tool_calls": [("Workflow", {"name": "review", "resume_from_run_id": failed["id"]})]},
                  {"text": "OK"}, {"text": "finished"})
    submit("resume review")
    assert "result=OK" in last_tool_result()
    job = board("list_workflows")["history"][0]
    assert job["cached"] == 1 and job["calls"] == 1 and job["input"] == 120 and job["output"] == 30, job
    model.enqueue({"text": "NEW"}, {"text": "NEW OK"})
    rid = board("run_workflow", resume_from_run_id=job["id"], args='{"input":"edited"}')["runId"]
    for _ in range(100):
        detail = board("get_workflow_run", id=rid)["detail"]
        if detail["status"] != "running":
            break
        time.sleep(.1)
    assert detail["result"] == "result=NEW OK" and detail["calls"] == 2, detail
    assert detail["steps"][0]["prompt"] == "edited"
    assert not board("delete_workflow", name="review")["workflows"]
    assert board("get_workflow_run", id=rid)["detail"]["result"] == "result=NEW OK"
    print("D06–D08 workflow tools, failure recovery, input changes and history passed")


if __name__ == "__main__":
    run(check, workflow=True)
