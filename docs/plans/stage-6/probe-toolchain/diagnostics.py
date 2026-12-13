# -*- coding: utf-8 -*-
"""Reads the JSON lines of `rustc --error-format=json` or `cargo build --message-format=json` from stdin and prints
for each error and warning what an answer to the agent needs (AG-6): level, code, file, line, column, message,
label, help and the suggested replacement. Lines that are not JSON (cargo's own errors) are kept as text.

    rustc ... --error-format=json 2>&1 | python3 -I diagnostics.py
    cargo build --message-format=json ... 2>&1 | python3 -I diagnostics.py
"""
import json
import sys


def place(span):
    return {
        "file": span["file_name"],
        "line": span["line_start"],
        "column": span["column_start"],
        "end_line": span["line_end"],
        "end_column": span["column_end"],
    }


def simple(message):
    spans = message.get("spans") or []
    primary = next((s for s in spans if s.get("is_primary")), spans[0] if spans else None)
    # A span in a macro points at the macro call in the file of the plugin: the outermost expansion.
    if primary is not None:
        while primary.get("expansion") and primary["expansion"].get("span"):
            primary = primary["expansion"]["span"]
    helps = []
    for child in message.get("children") or []:
        replacements = [
            dict(place(s), replacement=s["suggested_replacement"])
            for s in child.get("spans") or []
            if s.get("suggested_replacement") is not None
        ]
        helps.append({"level": child["level"], "message": child["message"], "replacements": replacements})
    return {
        "level": message["level"],
        "code": (message.get("code") or {}).get("code"),
        "message": message["message"],
        "place": place(primary) if primary else None,
        "label": primary.get("label") if primary else None,
        "children": helps,
    }


for line in sys.stdin:
    line = line.rstrip("\n")
    try:
        value = json.loads(line)
    except ValueError:
        if line.strip():
            print(json.dumps({"text": line}, ensure_ascii=False))
        continue
    if "reason" in value:  # cargo
        if value["reason"] == "compiler-message":
            print(json.dumps(simple(value["message"]), ensure_ascii=False))
        elif value["reason"] == "build-finished":
            print(json.dumps({"build-finished": value.get("success")}))
    elif value.get("$message_type") == "diagnostic":  # rustc
        print(json.dumps(simple(value), ensure_ascii=False))
