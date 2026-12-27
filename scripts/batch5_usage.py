#!/usr/bin/env python3
"""Read one Worker JSONL stream. Never sum usage_recorded or cross-layer copies."""
import argparse
from collections import Counter, defaultdict
import json
from pathlib import Path
from urllib.parse import urlsplit


def summarize(path):
    calls, ws = {}, Counter()
    ignored = 0
    with path.open() as source:
        for line in source:
            try:
                row = json.loads(line)
            except ValueError:
                continue
            key = row.get("call_id")
            if not key:
                continue
            if row.get("decision") == "ws_response_create":
                ws[key] += 1
            if row.get("event") not in ("model_response", "model_error") or key in calls:
                continue
            host = urlsplit((row.get("request") or {}).get("request_url") or "").hostname
            if host in ("127.0.0.1", "localhost", "::1") or row["model"].startswith("mock"):
                ignored += 1
                continue
            calls[key] = row
    groups = defaultdict(Counter)
    seen, started = set(), set()
    for key, row in calls.items():
        provider = row["provider"]
        raw = row.get("usage_raw") or {}
        category = row["call_kind"].split(":")[0]
        if category == "manual_compaction_run":
            category = "compaction"
        n = row.get("input_tokens")
        band = "unknown" if n is None else "<8k" if n < 8000 else "8k-32k" if n < 32000 else "32k+"
        # Older subagent traces set round=0 for the entire task. Group those
        # by the first recorded invocation of each child within its parent run.
        sequence = (row.get("run_id"), row["call_kind"])
        phase = "first" if (sequence not in started if category == "subagent" else row["round"] <= 1) else "later"
        started.add(sequence)
        group = groups[category, row["model"], band, phase]
        attempts = row.get("http_attempts", 0) + ws[key]
        group["attempts"] += attempts
        group["extra"] += max(attempts - 1, 0)
        if row["event"] == "model_error":
            group["errors"] += 1
            continue
        rid = row.get("response_id") or key
        if (provider, rid) in seen:
            continue
        seen.add((provider, rid))
        group["responses"] += 1
        group["input"] += n or 0
        group["output"] += row.get("output_tokens") or 0
        if provider in ("chatgpt", "openai_responses"):
            details = raw.get("input_tokens_details") or {}
            read, write = details.get("cached_tokens"), details.get("cache_write_tokens")
            image = details.get("image_tokens")
        elif provider == "gemini":
            read, write = raw.get("total_cached_tokens"), None
            modes = raw.get("input_tokens_by_modality")
            image = sum(x["tokens"] for x in modes if x["modality"].lower() == "image") if modes else None
        elif provider == "anthropic":
            read, write = raw.get("cache_read_input_tokens"), raw.get("cache_creation_input_tokens")
            image = None
        else:
            read, write, image = (raw.get("prompt_tokens_details") or {}).get("cached_tokens"), None, None
        for name, value in [("read", read), ("write", write), ("image", image)]:
            if value is None:
                group[name + "_missing"] += 1
            else:
                group[name] += value
        # Only calculate when the provider reports an inclusive total and a read count.
        if provider in ("chatgpt", "openai_responses", "gemini") and read is not None and n is not None and 0 <= read <= n:
            group["uncached"] += n - read
        else:
            group["uncached_missing"] += 1
    return groups, ignored


def show(groups, ignored):
    print(f"Excluded local/mock records: {ignored}")
    print("| category / model / input / phase | responses | attempts | extra | errors | input | output | read | write | uncached | image | missing read |")
    print("|---|" + "---:|" * 11)
    def emit(key, row):
        n = row["responses"]
        values = [row[k] for k in ("responses", "attempts", "extra", "errors", "input", "output")]
        for name in ("read", "write", "uncached", "image"):
            missing = row[name + "_missing"]
            values.append("—" if missing == n else f'{row[name]:,} ({n-missing}/{n})' if missing else row[name])
        values.append(f'{row["read_missing"]/n:.1%}' if n else "—")
        print("|", " / ".join(key), "|", " | ".join(f"{v:,}" if isinstance(v, int) else v for v in values), "|")
    for key in sorted(groups):
        emit(key, groups[key])
    for kind in sorted({k[0] for k in groups}):
        emit([kind], sum((row for k, row in groups.items() if k[0] == kind), Counter()))
    emit(["total"], sum(groups.values(), Counter()))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    show(*summarize(parser.parse_args().log))
