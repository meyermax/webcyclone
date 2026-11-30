#!/bin/sh
# The application ends without closing its terminals: `exit` (process::exit) and `kill -9` from outside.
# Prints `ps` of the shell, its background job, its foreground job and the application 300 ms later.
# Usage, from prototype/stage3/pty: PROBE_ROOT=<scratch dir> sh scripts/abandon.sh
set -u
probe=${PROBE:-./target/release/examples/probe}
for backend in native portable; do
    for mode in exit kill9; do
        out=$PROBE_ROOT/abandon-$backend-$mode.txt
        : > "$out"
        if [ "$mode" = exit ]; then
            "$probe" abandon "$backend" exit > "$out"
        else
            "$probe" abandon "$backend" wait > "$out" &
            app=$!
            i=0
            while ! grep -q '^PIDS' "$out" && [ $i -lt 100 ]; do sleep 0.1; i=$((i + 1)); done
            kill -9 "$app"
            wait "$app" 2>/dev/null
        fi
        set -- $(grep '^PIDS' "$out" | cut -d' ' -f2-)
        shell=$1 bg=$2 fg=$3 app=$4
        sleep 0.3
        echo "$backend $mode: application $app, shell $shell, background $bg, foreground $fg; 300 ms later:"
        ps -o pid,ppid,pgid,stat,command -p "$shell,$bg,$fg,$app" | sed 's/^/  /'
        sleep 0.7
        echo "  1 s later: $(ps -o pid= -p "$shell,$bg,$fg,$app" | wc -l | tr -d ' ') of them left"
        # Nothing of the probe stays behind: its own processes, by number.
        for pid in $shell $bg $fg; do kill -9 "$pid" 2>/dev/null || true; done
    done
done
