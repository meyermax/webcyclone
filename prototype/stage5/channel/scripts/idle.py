# -*- coding: utf-8 -*-
# The cost at rest of the server of the control API next to GPUI (question 3 of the probe, lesson of
# docs/decisions/0066). Starts the GPUI host of the probe twice — without the server and with it — and counts, from
# outside, the context switches (CSW of top: every wake of a thread is one) and the processor time over 60 s: first
# with no connection, then with one connection that says nothing. Then measures a call through the main thread of
# GPUI and a quit with a call in flight. Run: python3 -I scripts/idle.py <webcyclone-probe-gpui> [seconds]
import json, os, re, socket, statistics, subprocess, sys, tempfile, time

host = sys.argv[1]
seconds = int(sys.argv[2]) if len(sys.argv) > 2 else 60

def start(*args):
    data = tempfile.mkdtemp() + "/data"
    process = subprocess.Popen([host, "--data-dir", data, *args], stdout=subprocess.PIPE, text=True)
    line = process.stdout.readline().strip()
    return process, line.removeprefix("listening ")

def sample(pids):
    args = ["top", "-l", "1", "-stats", "pid,time,csw,threads"]
    for pid in pids:
        args += ["-pid", str(pid)]
    out = subprocess.run(args, capture_output=True, text=True).stdout
    found = {}
    for line in out.splitlines():
        parts = line.split()
        if parts and parts[0].isdigit() and int(parts[0]) in pids:
            minutes, rest = parts[1].split(":")
            found[int(parts[0])] = (int(minutes) * 60 + float(rest), int(parts[2].rstrip("+")), parts[3])
    return found

def window(label, pids, names):
    before = sample(pids)
    time.sleep(seconds)
    after = sample(pids)
    for pid in pids:
        cpu = after[pid][0] - before[pid][0]
        csw = after[pid][1] - before[pid][1]
        print(f"{label:<34} {names[pid]:<22} cpu {cpu:6.2f} s   switches {csw:6d}   threads {after[pid][2]}", flush=True)

bare, _ = start("--no-server")
served, path = start()
names = {bare.pid: "GPUI without server", served.pid: "GPUI with server"}
time.sleep(int(os.environ.get("SETTLE", "3")))
window(f"{seconds} s, no connection", [bare.pid, served.pid], names)
silent = socket.socket(socket.AF_UNIX)
silent.connect(path)
time.sleep(1)
window(f"{seconds} s, one silent connection", [bare.pid, served.pid], names)
silent.close()
time.sleep(1)
window(f"{seconds} s, no connection again", [bare.pid, served.pid], names)

def call(conn, reader, n, method, params):
    conn.sendall((json.dumps({"jsonrpc": "2.0", "id": n, "method": method, "params": params}) + "\n").encode())
    return json.loads(reader.readline())

conn = socket.socket(socket.AF_UNIX)
conn.connect(path)
reader = conn.makefile("r")
for method in ["plugins.list", "app.info", "docs.get"]:
    times = []
    for n in range(300):
        began = time.perf_counter()
        answer = call(conn, reader, n, method, {})
        times.append((time.perf_counter() - began) * 1000)
        assert "result" in answer, answer
    times.sort()
    print(f"{method:<14} through {'the main thread of GPUI' if method == 'plugins.list' else 'the thread of the server'}: "
          f"median {statistics.median(times):.3f} ms, p99 {times[int(len(times) * 0.99)]:.3f} ms, max {times[-1]:.3f} ms", flush=True)
for process in (bare, served):
    process.kill()
    process.wait()

# Quitting with a call in flight: GPUI quits after 1.5 s, the call waits 10 s.
quitting, path = start("--quit-after-ms", "1500")
conn = socket.socket(socket.AF_UNIX)
conn.connect(path)
reader = conn.makefile("r")
began = time.perf_counter()
conn.sendall(b'{"jsonrpc":"2.0","id":1,"method":"probe.wait","params":{"ms":10000}}\n')
answer = reader.readline()
code = json.loads(answer)["error"]["data"]["code"] if answer else "(closed)"
end = reader.readline()
print(f"quit with a call in flight: answer {code} after {time.perf_counter() - began:.2f} s, then "
      f"{'the end of the connection' if end == '' else end!r}; socket left: {os.path.exists(path)}", flush=True)
quitting.wait(timeout=10)
print("exit code of the quitting process:", quitting.returncode)
