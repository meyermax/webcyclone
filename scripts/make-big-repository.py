#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""A repository for the measures of stage 3 (GIT-1, GIT-6, criterion 3): branches, merges, a long history.

    python3 scripts/make-big-repository.py OUT [--commits 50000] [--files 20000] [--seed 1] [--node-modules 0]

Moved from the probe of step 1 (prototype/stage3/git) by step 3, for the measures of step 11 (scripts/benchmark.sh)
and of the plugin git: `WEBCYCLONE_BIG_REPOSITORY=OUT cargo nextest run -p webcyclone-app --test builtin
--run-ignored only qa1_ --no-capture` (crates/app/tests/builtin/git/scale.rs).

Builds OUT with `git fast-import`, without the network, the same for the same arguments:

* the first commit adds FILES files of a TypeScript-like project under `src/`, a `.gitignore` and
  `src/core/long-history.ts`;
* then commits on `main` and on feature branches that start from `main` and are merged back with merge
  commits (two parents), until there are COMMITS commits in all; some branches stay unmerged; every
  2000th commit of `main` gets a tag, every other one annotated;
* `src/core/long-history.ts` changes in about one commit of `main` in four: the file with a long history
  for blame;
* 25 authors, some with Cyrillic names;
* after the import `main` is checked out; NODE_MODULES files are written into the ignored `node_modules/`.

Prints what it built and how long it took. Needs git 2.30 or later and python 3.8 or later.
"""

import argparse
import os
import random
import shutil
import subprocess
import sys
import time

AUTHORS = [
    ("Alice Martin", "alice@example.com"),
    ("Bob Stone", "bob@example.com"),
    ("Carol White", "carol@example.com"),
    ("Dmitry Orlov", "dmitry@example.com"),
    ("Елена Смирнова", "elena@example.com"),
    ("Frank Moore", "frank@example.com"),
    ("Grace Lee", "grace@example.com"),
    ("Hiro Tanaka", "hiro@example.com"),
    ("Иван Петров", "ivan@example.com"),
    ("Julia Roberts", "julia@example.com"),
    ("Karl Weber", "karl@example.com"),
    ("Lena Fischer", "lena@example.com"),
    ("Mike Brown", "mike@example.com"),
    ("Nina Kowalski", "nina@example.com"),
    ("Олег Сидоров", "oleg@example.com"),
    ("Paul Durand", "paul@example.com"),
    ("Qi Zhang", "qi@example.com"),
    ("Rosa Garcia", "rosa@example.com"),
    ("Sven Larsen", "sven@example.com"),
    ("Tom Clark", "tom@example.com"),
    ("Ulla Berg", "ulla@example.com"),
    ("Victor Hugo", "victor@example.com"),
    ("Wanda Nowak", "wanda@example.com"),
    ("Xavier Dupont", "xavier@example.com"),
    ("Yuki Sato", "yuki@example.com"),
]

LONG = "src/core/long-history.ts"
WORDS = "value item count index node state cache entry token range buffer layout parser handler".split()


def file_text(rng, path, lines=None):
    name = os.path.splitext(os.path.basename(path))[0].replace("-", "_")
    out = [f"// {path}", "", f"export function {name}(input: number): number {{"]
    for i in range(lines if lines is not None else rng.randint(10, 40)):
        out.append(line_text(rng, i))
    out += ["  return input;", "}", ""]
    return out


def line_text(rng, i):
    a, b = rng.choice(WORDS), rng.choice(WORDS)
    return f"  const {a}{i} = {b}.{rng.choice(WORDS)}({rng.randint(0, 9999)});"


def edit(rng, lines, inserts):
    """Changes a few lines of `lines` in place, inserts up to `inserts` new ones."""
    body = range(3, max(4, len(lines) - 3))
    for _ in range(rng.randint(1, 2)):
        i = rng.choice(body)
        lines[i] = line_text(rng, rng.randint(0, 99999))
    for _ in range(rng.randint(0, inserts)):
        lines.insert(rng.choice(body), line_text(rng, rng.randint(0, 99999)))
    if len(lines) > 60 and rng.random() < 0.1:
        del lines[rng.choice(body)]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("out")
    parser.add_argument("--commits", type=int, default=50000)
    parser.add_argument("--files", type=int, default=20000)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--node-modules", type=int, default=0)
    args = parser.parse_args()

    began = time.time()
    rng = random.Random(args.seed)
    out = os.path.abspath(args.out)
    if os.path.exists(out):
        sys.exit(f"{out} exists")
    env = dict(os.environ)
    # The repository must not depend on the configuration of whoever builds it.
    env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull, LC_ALL="C")
    subprocess.run(["git", "init", "-q", "-b", "main", out], check=True, env=env)
    for key, value in [("user.name", "Builder"), ("user.email", "builder@example.com")]:
        subprocess.run(["git", "-C", out, "config", key, value], check=True, env=env)

    importer = subprocess.Popen(
        ["git", "-C", out, "fast-import", "--quiet", "--done"], stdin=subprocess.PIPE, env=env
    )
    stream = importer.stdin

    def data(text):
        raw = text.encode("utf-8")
        stream.write(b"data %d\n" % len(raw))
        stream.write(raw)
        stream.write(b"\n")

    paths = []
    dirs = max(1, args.files // 100)
    for d in range(dirs):
        for f in range(args.files // dirs):
            paths.append(f"src/pkg{d:03d}/module-{f:03d}.ts")
    texts = {path: file_text(rng, path) for path in paths}
    long_text = file_text(rng, LONG, 200)

    clock = 1_600_000_000
    mark = 0
    commits = 0
    tags = 0
    main_tip = None
    main_commits = 0
    # name -> {"tip": mark, "files": {path: lines}, "commits": n}
    features = {}
    finished = []
    feature_number = 0
    locked = set()

    def commit(ref, parents, changes, message):
        nonlocal mark, commits, clock
        mark += 1
        commits += 1
        clock += rng.randint(30, 3600)
        name, email = rng.choice(AUTHORS)
        # Some branches were written earlier than they are committed: author and committer dates differ.
        authored = clock - rng.choice([0, 0, 0, rng.randint(0, 86400 * 3)])
        stream.write(f"commit {ref}\nmark :{mark}\n".encode())
        stream.write(f"author {name} <{email}> {authored} +0300\n".encode("utf-8"))
        stream.write(f"committer {name} <{email}> {clock} +0300\n".encode("utf-8"))
        data(message)
        if parents:
            stream.write(f"from :{parents[0]}\n".encode())
            for other in parents[1:]:
                stream.write(f"merge :{other}\n".encode())
        # One version of a path per commit: the last one.
        for path, lines in dict(changes).items():
            stream.write(f"M 100644 inline {path}\n".encode())
            data("\n".join(lines))
        stream.write(b"\n")
        return mark

    first = [(path, texts[path]) for path in paths]
    first.append((LONG, long_text))
    first.append((".gitignore", ["node_modules/", "dist/", "*.log", ""]))
    first.append(("README.md", ["# Generated repository", "", "For the measures of stage 3.", ""]))
    main_tip = commit("refs/heads/main", [], first, "Initial import\n")
    main_commits = 1

    while commits < args.commits:
        roll = rng.random()
        left = args.commits - commits
        if roll < 0.05 and len(features) < 8 and left > 50:
            feature_number += 1
            name = f"feature/{feature_number:04d}-{rng.choice(WORDS)}"
            features[name] = {"tip": main_tip, "files": {}, "commits": 0}
            continue
        if roll < 0.10 and features:
            name = rng.choice(sorted(features))
            feature = features[name]
            if feature["commits"] == 0:
                continue
            del features[name]
            changes = sorted(feature["files"].items())
            for path, lines in changes:
                texts[path] = lines
                locked.discard(path)
            main_tip = commit(
                "refs/heads/main", [main_tip, feature["tip"]], changes, f"Merge branch '{name}'\n"
            )
            main_commits += 1
            # A few merged branches are kept.
            if rng.random() < 0.15:
                finished.append((name, feature["tip"]))
        elif roll < 0.55 and features:
            name = rng.choice(sorted(features))
            feature = features[name]
            changes = []
            for _ in range(rng.randint(1, 4)):
                path = rng.choice(paths)
                if path in locked and path not in feature["files"]:
                    continue
                lines = list(feature["files"].get(path, texts[path]))
                edit(rng, lines, 2)
                feature["files"][path] = lines
                locked.add(path)
                changes.append((path, lines))
            if not changes:
                continue
            feature["tip"] = commit(
                f"refs/heads/{name}",
                [feature["tip"]],
                changes,
                f"{rng.choice(WORDS).title()} the {rng.choice(WORDS)} of {name.split('/')[1]}\n",
            )
            feature["commits"] += 1
        else:
            changes = []
            for _ in range(rng.randint(1, 3)):
                path = rng.choice(paths)
                if path in locked:
                    continue
                edit(rng, texts[path], 2)
                changes.append((path, list(texts[path])))
            if rng.random() < 0.25:
                edit(rng, long_text, 1)
                changes.append((LONG, list(long_text)))
            if not changes:
                continue
            main_tip = commit(
                "refs/heads/main",
                [main_tip],
                changes,
                f"{rng.choice(WORDS).title()} {rng.choice(WORDS)} handling\n\nDetails of change {commits + 1}.\n",
            )
            main_commits += 1
            if main_commits % 2000 == 0:
                tags += 1
                tag = f"v1.{tags}.0"
                if tags % 2:
                    stream.write(f"tag {tag}\nfrom :{main_tip}\n".encode())
                    stream.write(f"tagger Builder <builder@example.com> {clock} +0300\n".encode())
                    data(f"Release {tag}\n")
                else:
                    stream.write(f"reset refs/tags/{tag}\nfrom :{main_tip}\n\n".encode())

    for name, tip in finished:
        stream.write(f"reset refs/heads/{name}\nfrom :{tip}\n\n".encode())
    for name, feature in sorted(features.items()):
        stream.write(f"reset refs/heads/{name}\nfrom :{feature['tip']}\n\n".encode())
    stream.write(b"done\n")
    stream.close()
    if importer.wait() != 0:
        sys.exit("git fast-import failed")
    imported = time.time()

    # fast-import keeps a branch for every name it committed to: the merged ones go, but for a few.
    kept = {f"refs/heads/{name}" for name, _ in finished} | {f"refs/heads/{name}" for name in features}
    names = subprocess.run(
        ["git", "-C", out, "for-each-ref", "--format=%(refname)", "refs/heads/feature"],
        capture_output=True, check=True, env=env, text=True,
    ).stdout.split()
    gone = "".join(f"delete {name}\n" for name in names if name not in kept)
    subprocess.run(["git", "-C", out, "update-ref", "--stdin"], input=gone, text=True, check=True, env=env)
    subprocess.run(["git", "-C", out, "checkout", "-q", "-f", "main"], check=True, env=env)
    if args.node_modules:
        root = os.path.join(out, "node_modules")
        for i in range(args.node_modules):
            package = os.path.join(root, f"package-{i // 50:04d}", "lib")
            os.makedirs(package, exist_ok=True)
            with open(os.path.join(package, f"file-{i % 50:02d}.js"), "w") as f:
                f.write(f"module.exports = {i};\n")
    done = time.time()

    branches = subprocess.run(
        ["git", "-C", out, "for-each-ref", "--format=x", "refs/heads"], capture_output=True, check=True, env=env
    ).stdout.count(b"\n")
    print(
        f"{out}: {commits} commits ({main_commits} on main), {len(paths) + 3} files, {branches} branches, "
        f"{tags} tags, {LONG} has {len(long_text)} lines; node_modules: {args.node_modules} files"
    )
    print(f"import {imported - began:.1f} s, checkout and node_modules {done - imported:.1f} s")


if __name__ == "__main__":
    main()
