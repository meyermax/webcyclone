# -*- coding: utf-8 -*-
"""A history with long-lived branches: main and develop get a commit a day each for 200 days, develop is merged
into main every 7 days, and feature branches of 2-6 commits spread over days start from develop and are merged
back. Commits a day apart: the gaps Bek uses to cut branches into blocks (3 days, 4 hours after 20 commits)."""
import os, random, subprocess, sys

out = sys.argv[1]
rng = random.Random(7)
env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
subprocess.run(["git", "init", "-q", "-b", "main", out], check=True, env=env)
p = subprocess.Popen(["git", "-C", out, "fast-import", "--quiet"], stdin=subprocess.PIPE, env=env)
w = p.stdin.write
mark = 0
clock = 1_700_000_000


def commit(ref, parents, path, text, t):
    global mark
    mark += 1
    w(f"commit {ref}\nmark :{mark}\n".encode())
    w(f"author A <a@example.com> {t} +0000\ncommitter A <a@example.com> {t} +0000\n".encode())
    msg = f"{ref.split('/')[-1]} {mark}\n".encode()
    w(b"data %d\n" % len(msg) + msg)
    if parents:
        w(f"from :{parents[0]}\n".encode())
        for o in parents[1:]:
            w(f"merge :{o}\n".encode())
    data = text.encode()
    w(f"M 100644 inline {path}\n".encode() + b"data %d\n" % len(data) + data + b"\n\n")
    return mark


main = commit("refs/heads/main", [], "main.txt", "0\n", clock)
develop = commit("refs/heads/develop", [main], "develop.txt", "0\n", clock + 60)
features = []
n = 0
for day in range(200):
    t = clock + day * 86400
    main = commit("refs/heads/main", [main], "main.txt", f"{day}\n", t + 3600)
    develop = commit("refs/heads/develop", [develop], "develop.txt", f"{day}\n", t + 7200)
    if rng.random() < 0.3:
        n += 1
        features.append([f"refs/heads/feature/{n}", develop, rng.randint(2, 6)])
    for f in list(features):
        if f[2] > 0 and rng.random() < 0.6:
            f[1] = commit(f[0], [f[1]], f"f{f[0][-3:]}.txt", f"{day}\n", t + 10800 + rng.randint(0, 3600))
            f[2] -= 1
        elif f[2] <= 0:
            develop = commit("refs/heads/develop", [develop, f[1]], "develop.txt", f"merge {day}\n", t + 20000)
            features.remove(f)
    if day % 7 == 6:
        main = commit("refs/heads/main", [main, develop], "main.txt", f"merge {day}\n", t + 30000)
w(b"done\n") if False else None
p.stdin.close()
p.wait()
subprocess.run(["git", "-C", out, "checkout", "-q", "-f", "main"], check=True, env=env)
print(out, mark, "commits")
