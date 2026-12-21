#!/usr/bin/env python3
"""Scheduled tools, dispatch and history through a real Worker and a simulated LLM."""
import time

from e2e_d01_d03 import run


def check(model, submit, board, sid):
    model.enqueue({"tool_calls": [("schedule_cron", {"cron": "0 9 1 1 *", "prompt": "fresh"})]},
                  {"tool_calls": [("list_crons", {})]}, {"text": "CREATOR_CONTEXT"})
    submit("create a rule")
    rule = board("list_crons")["rules"][0]
    assert rule["id"] in str(model.requests[-1]["messages"][-1])
    assert rule["mode"] == "isolated" and rule["durable"] and rule["recurring"]
    for mode in ("isolated", "session"):
        if mode == "session":
            rule = board("schedule_cron", cron="0 9 1 1 *", mode=mode, session=sid,
                         model="main", prompt="bound", durable=False)["rules"][-1]
        model.enqueue({"text": "RESULT_" + mode})
        job = board("run_cron", id=rule["id"])["runs"][0]
        assert (job["session"] == sid) == (mode == "session")
        for _ in range(150):
            job = board("list_crons")["runs"][0]
            if job["done"]:
                break
            time.sleep(.1)
        assert job["status"] == "COMPLETED" and job["summary"] == "RESULT_" + mode, job
        assert job["input"] == 120 and job["output"] == 30, job
        assert ("CREATOR_CONTEXT" in str(model.requests[-1]["messages"])) == (mode == "session")
        model.enqueue({"tool_calls": [("cancel_cron", {"id": rule["id"]})]}, {"text": "deleted"})
        submit("delete the rule")
        snapshot = board("list_crons")
        assert not snapshot["rules"] and snapshot["runs"][0]["id"] == job["id"]
    print("D04/D05 tools, execution modes, history and token usage passed")


if __name__ == "__main__":
    run(check)
