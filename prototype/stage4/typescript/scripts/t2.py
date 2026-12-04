# -*- coding: utf-8 -*-
# T2: the TypeScript compiler (tsc 7.0.2, native) as a process per edit. Wall time of each run.
import os, statistics, subprocess, sys, time, shutil
tsc, gen, work = sys.argv[1], sys.argv[2], sys.argv[3]
runs = int(sys.argv[4]) if len(sys.argv) > 4 else 7

def timed(cmd, cwd):
    t = time.perf_counter()
    r = subprocess.run(cmd, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    return time.perf_counter() - t, r

def measure(label, cmd, cwd):
    timed(cmd, cwd)  # warm-up: the file cache and the first check of the security agents
    samples = []
    for _ in range(runs):
        d, r = timed(cmd, cwd)
        samples.append(d * 1000)
    out = r.stdout.decode()[:200].replace("\n", " | ")
    print(f"{label}\tmedian {statistics.median(samples):.1f} ms\tmax {max(samples):.1f} ms\texit {r.returncode}\t{out}")

measure("spawn /usr/bin/true", ["/usr/bin/true"], work)
measure("tsc --version", [tsc, "--version"], work)
for n in (100, 1000, 10000):
    d = os.path.join(work, f"p{n}")
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(d)
    shutil.copy(os.path.join(gen, f"gen-{n}.ts"), os.path.join(d, "main.ts"))
    common = ["--target", "esnext", "--module", "esnext", "--lib", "esnext", "--types", "", "--outDir", "out", "--skipLibCheck"]
    measure(f"{n} lines, tsc --noCheck", [tsc, "--noCheck", *common, "main.ts"], d)
    measure(f"{n} lines, tsc --noCheck --sourceMap", [tsc, "--noCheck", "--sourceMap", *common, "main.ts"], d)
    measure(f"{n} lines, tsc with type check", [tsc, "--strict", *common, "main.ts"], d)
