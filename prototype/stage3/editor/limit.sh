#!/bin/sh
# limit.sh SECONDS command... — runs a window of the probe and kills it by its PID (not by its name: parallel
# stations run binaries of the same name) if it has not quit by itself in SECONDS.
limit=$1; shift
"$@" &
pid=$!
waited=0
while kill -0 "$pid" 2>/dev/null; do
    if [ "$waited" -ge "$limit" ]; then
        echo "killing $pid after $limit s" >&2
        kill "$pid"; sleep 1; kill -9 "$pid" 2>/dev/null
        break
    fi
    sleep 1
    waited=$((waited + 1))
done
wait "$pid" 2>/dev/null
