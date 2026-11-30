#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Question 5 and the contract: does a signal to git alone end what git started (ssh, a remote helper, a hook)?

    python3 orphans.py

git is started the way the service `processes` of the core starts a program, then killed the way it kills one
(SIGKILL to the process only); `ssh` is `sleep 30` through GIT_SSH_COMMAND, so nothing goes to the network.
Then the same with a process group of its own, killed as a group.
"""

import os
import signal
import subprocess
import time

ENV = dict(os.environ, GIT_SSH_COMMAND="sleep 30 #", GIT_TERMINAL_PROMPT="0")
COMMAND = ["git", "ls-remote", "ssh://git@127.0.0.1/repo.git"]


def children(pid):
    out = subprocess.run(["pgrep", "-P", str(pid)], capture_output=True, text=True).stdout.split()
    return [int(x) for x in out]


def alive(pids):
    return [p for p in pids if subprocess.run(["kill", "-0", str(p)], capture_output=True).returncode == 0]


def run(group):
    extra = {"preexec_fn": os.setpgrp} if group else {}
    git = subprocess.Popen(COMMAND, env=ENV, stdout=subprocess.PIPE, stderr=subprocess.PIPE, **extra)
    time.sleep(1.0)
    started = children(git.pid)
    if group:
        os.killpg(git.pid, signal.SIGKILL)
    else:
        os.kill(git.pid, signal.SIGKILL)
    git.wait()
    time.sleep(0.5)
    left = alive(started)
    how = "own process group, killed as a group" if group else "SIGKILL to git only (as the core does)"
    print(f"{how}: git {git.pid} had started {started}; still running after it: {left}")
    for pid in left:
        line = subprocess.run(["ps", "-o", "pid,ppid,command", "-p", str(pid)], capture_output=True, text=True)
        print("  " + line.stdout.strip().splitlines()[-1])
        os.kill(pid, signal.SIGKILL)


run(group=False)
run(group=True)
