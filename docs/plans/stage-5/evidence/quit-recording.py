# -*- coding: utf-8 -*-
"""A recording of a plugin calls that runs when the application quits (review A of stage 5, finding O4;
docs/decisions/0101): the real process of the example `control`, its own WEBCYCLONE_CONFIG_DIR in a temporary
directory, the global plugin `acme.counter`.

    python3 docs/plans/stage-5/evidence/quit-recording.py <scratch directory> [rounds]

Each round, for each way out: start the example, wait for `listening`, `webcyclone ctl recording.start`, three
`commands.execute`, `recording.list`; then end the process — the end of its standard input (`cx.quit()`, the way
of Quit) or SIGTERM — and look into `recordings/` of the plugin: the file must be there, JSON of the format
`webcyclone-recording/1` with `activate` and three calls, and nothing else in the folder. Prints one line a run and
the times the processes took to end. The binaries are the ones of `cargo build -p webcyclone-app --example control
--bin webcyclone` in the target of the work copy.
"""

import json
import os
import shutil
import signal
import subprocess
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))))
TARGET = os.environ.get("CARGO_TARGET_DIR", os.path.join(ROOT, "target"))
EXAMPLE = os.path.join(TARGET, "debug", "examples", "control")
CTL = os.path.join(TARGET, "debug", "webcyclone")

MANIFEST = """id = "acme.counter"
name-key = "name"
version = "0.2.0"
api-version = "0.4.0"
implementation = "ts"

[[command]]
id = "acme.counter.go"
title-key = "go"

[[notification]]
id = "acme.counter.counted"
severity = "information"
text-key = "counted"
"""

STRINGS = 'name = "Acme Counter"\ngo = "Count"\ncounted = "Counted %{count}"\n'

MAIN = """import { notifications, type Plugin } from "webcyclone:plugin";
let count = 0;
export default { commandHandler: { run(): void {
  count += 1;
  notifications.show("acme.counter.counted", [{ name: "count", value: String(count) }]);
} } } satisfies Plugin;
"""


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as file:
        file.write(text)


def ctl(config, method, params):
    # A list of arguments, never a string with spaces: `webcyclone ctl` with its own WEBCYCLONE_CONFIG_DIR only.
    env = dict(os.environ, WEBCYCLONE_CONFIG_DIR=config)
    done = subprocess.run([CTL, "ctl", method, "--json", json.dumps(params)], env=env, capture_output=True,
                          text=True, timeout=60)
    if done.returncode != 0:
        raise RuntimeError(f"{method}: {done.returncode} {done.stdout} {done.stderr}")
    return json.loads(done.stdout)


def run(scratch, way, number):
    work = os.path.join(scratch, f"{way}-{number}")
    shutil.rmtree(work, ignore_errors=True)
    config = os.path.join(work, "config")
    plugin = os.path.join(config, "plugins", "acme.counter")
    write(os.path.join(plugin, "plugin.toml"), MANIFEST)
    write(os.path.join(plugin, "strings", "en.toml"), STRINGS)
    write(os.path.join(plugin, "src", "main.ts"), MAIN)
    env = dict(os.environ, WEBCYCLONE_CONFIG_DIR=config)
    process = subprocess.Popen([EXAMPLE, work, "120"], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                               stderr=subprocess.DEVNULL, text=True)
    try:
        line = process.stdout.readline()
        if not line.startswith("listening"):
            raise RuntimeError(f"the example said {line!r}")
        name = f"at-quit-{way}"
        # The first call of a fresh example waits for the engine module, compiled without a cache in a debug build:
        # on a busy machine longer than the 5 s of a command. Warm up first; the recording starts after.
        deadline = time.time() + 120
        while True:
            try:
                ctl(config, "commands.execute", {"command": "acme.counter.go"})
                break
            except RuntimeError:
                if time.time() > deadline:
                    raise
                time.sleep(0.5)
        ctl(config, "recording.start", {"plugin": "acme.counter", "name": name})
        for _ in range(3):
            ctl(config, "commands.execute", {"command": "acme.counter.go"})
        listed = ctl(config, "recording.list", {"plugin": "acme.counter"})
        calls = [recording["calls"] for recording in listed["recordings"]]
        began = time.time()
        if way == "stdin":
            process.stdin.close()
        else:
            os.kill(process.pid, signal.SIGTERM)
        code = process.wait(timeout=60)
        took = time.time() - began
    finally:
        if process.poll() is None:
            os.kill(process.pid, signal.SIGKILL)
            process.wait()
    folder = os.path.join(plugin, "recordings")
    left = sorted(os.listdir(folder)) if os.path.isdir(folder) else []
    file = os.path.join(folder, f"{name}.json")
    kept = None
    if os.path.isfile(file):
        with open(file, encoding="utf-8") as opened:
            recording = json.load(opened)
        kept = (recording["format"], [call["call"] for call in recording["calls"]])
    good = (kept is not None and kept[0] == "webcyclone-recording/1"
            and kept[1] == ["activate"] + ["command-handler.run"] * 3 and left == [f"{name}.json"])
    print(f"{way} {number}: listed while recorded {calls}, exit {code} in {took:.2f} s, folder {left}, "
          f"{'kept' if good else 'NOT KEPT'} {kept}", flush=True)
    shutil.rmtree(work, ignore_errors=True)
    return good, took


def main():
    scratch = sys.argv[1]
    rounds = int(sys.argv[2]) if len(sys.argv) > 2 else 1
    os.makedirs(scratch, exist_ok=True)
    results = {"stdin": [], "sigterm": []}
    for number in range(rounds):
        for way in results:
            results[way].append(run(scratch, way, number))
    for way, runs in results.items():
        kept = sum(1 for good, _ in runs if good)
        times = sorted(took for _, took in runs)
        print(f"{way}: kept {kept} of {len(runs)}, exit took {times[0]:.2f}..{times[-1]:.2f} s")
    sys.exit(0 if all(good for runs in results.values() for good, _ in runs) else 1)


if __name__ == "__main__":
    main()
