# -*- coding: utf-8 -*-
# The time from the start of a process to its answer (question 5 of the probe): `<binary> --version`, or with
# `mcp` the first answer of `<binary> ctl mcp` to one request, or with `ctl` `<binary> ctl <args>`.
# Run: python3 -I scripts/startup.py <runs> version|mcp|ctl <binary> [args…]
import json, statistics, subprocess, sys, time

runs, kind, binary, extra = int(sys.argv[1]), sys.argv[2], sys.argv[3], sys.argv[4:]
times = []
for _ in range(runs):
    began = time.perf_counter()
    if kind == "version":
        subprocess.run([binary, "--version"], capture_output=True, check=True)
    elif kind == "ctl":
        subprocess.run([binary, "ctl", *extra], capture_output=True, check=True)
    else:
        process = subprocess.Popen([binary, *extra, "ctl", "mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        meta = {"io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientInfo": {"name": "t", "version": "0"}, "io.modelcontextprotocol/clientCapabilities": {}}
        process.stdin.write(json.dumps({"jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {"_meta": meta}}) + "\n")
        process.stdin.flush()
        line = process.stdout.readline()
        assert '"id":1' in line, line
    times.append((time.perf_counter() - began) * 1000)
    if kind == "mcp":
        process.stdin.close()
        process.wait()
first, rest = times[0], sorted(times[1:])
print(f"{kind}: first {first:.1f} ms, then median {statistics.median(rest):.1f} ms, max {rest[-1]:.1f} ms over {len(rest)}")
