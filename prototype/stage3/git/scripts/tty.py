#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Runs a command with a controlling terminal of its own (a new pseudo terminal), as when WebCyclone is started
from a terminal, and kills it after SECONDS when it still waits. Prints what the command wrote to the terminal.

    python3 tty.py SECONDS command...

Exit code: the one of the command, or 124 when it was killed for waiting.
"""

import os
import pty
import select
import signal
import sys
import time


def main():
    seconds = float(sys.argv[1])
    command = sys.argv[2:]
    pid, fd = pty.fork()
    if pid == 0:
        # The child: pty.fork made a new session with the terminal as the controlling one.
        os.execvp(command[0], command)
    began = time.time()
    output = b""
    status = None
    while time.time() - began < seconds:
        ready, _, _ = select.select([fd], [], [], 0.1)
        if ready:
            try:
                data = os.read(fd, 4096)
            except OSError:
                data = b""
            output += data
        done, code = os.waitpid(pid, os.WNOHANG)
        if done:
            status = code
            break
    waited = time.time() - began
    if status is None:
        os.kill(pid, signal.SIGKILL)
        os.waitpid(pid, 0)
    text = output.decode("utf-8", "replace").replace("\r", "")
    for line in text.splitlines():
        if line.strip():
            print("tty> " + line)
    if status is None:
        print("still waiting after %.1f s: killed" % waited)
        sys.exit(124)
    print("ended after %.2f s" % waited)
    sys.exit(os.waitstatus_to_exitcode(status) if hasattr(os, "waitstatus_to_exitcode") else status >> 8)


if __name__ == "__main__":
    main()
