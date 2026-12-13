# -*- coding: utf-8 -*-
"""The watchdog of a build (probe "cargo under the sandbox", stage 6, decision 0124, question 6): runs a command in a
process group of its own and stops the whole group — cargo, rustc, the linker, the build scripts — when it runs longer
than <seconds> or the resident memory of the group together is more than <MiB>. On macOS, without the rights of an
administrator: `ps` of the processes of the group, ten times a second.

    python3 -I watchdog.py <seconds> <MiB> <command>...

The last line: how it ended (`ok`, `exit N`, `time`, `memory`), after how long, the most memory of the group and the
most processes in it at once, and the processes of the group left after the end (none expected)."""
import os, signal, subprocess, sys, time

limit, megabytes = float(sys.argv[1]), int(sys.argv[2])
command = sys.argv[3:]


def group(pgid):
    """The processes of the group and their resident memory in KiB."""
    listed = subprocess.run(["/bin/ps", "-axo", "pid=,pgid=,rss="], capture_output=True, text=True).stdout
    found = []
    for line in listed.splitlines():
        parts = line.split()
        if len(parts) == 3 and int(parts[1]) == pgid:
            found.append((int(parts[0]), int(parts[2])))
    return found


started = time.time()
child = subprocess.Popen(command, start_new_session=True)
pgid = child.pid
peak, most, reason = 0, 0, None
while child.poll() is None:
    members = group(pgid)
    memory = sum(rss for _, rss in members)
    peak, most = max(peak, memory), max(most, len(members))
    if time.time() - started > limit:
        reason = "time"
    elif memory > megabytes * 1024:
        reason = "memory"
    if reason:
        os.killpg(pgid, signal.SIGKILL)
        child.wait()
        break
    time.sleep(0.1)
took = time.time() - started
time.sleep(0.3)
left = group(pgid)
ended = reason or ("ok" if child.returncode == 0 else "exit %d" % child.returncode)
print("watchdog: %s after %.1f s; the most memory of the group %d MiB, the most processes %d; left %d %s"
      % (ended, took, peak // 1024, most, len(left), [pid for pid, _ in left]), flush=True)
sys.exit(0 if ended == "ok" else 1)
