#!/bin/sh
# Stage 0 measurements: startup, memory, input latency and opening a
# 100 000-line file without a language server, then memory and input latency
# with the TypeScript language server (rule AR-4). Builds the release binary,
# runs every scenario of the bench mode (src/bench.rs) and merges the results
# into OUT_DIR/summary.json and OUT_DIR/summary.md.
#
# Usage: bench.sh [OUT_DIR]
#   OUT_DIR defaults to target/bench/<timestamp> inside the crate.
#
# Environment:
#   WEBCYCLONE_FIXTURES   fixture cache (default: the one of fetch-fixtures.sh)
#   WEBCYCLONE_TS_LSP     another language server binary for the parts with a
#                         server (default: the one of fetch-ts-lsp.sh)
#   BENCH_QUICK=1         a short run that only checks the script itself
#   BENCH_ONLY="a b"      run only these parts:
#                         startup memory typing open memory-lsp typing-lsp
#
# The parts startup, memory, typing and open run with the language server
# switched off. memory-lsp and typing-lsp run with it:
#   memory-lsp   the application and the server process, idle, project loaded
#   typing-lsp   typing in a 5 000-line file of the project: twice without a
#                server (control, first and last), with the server running,
#                counting only keystrokes pressed while the completion menu
#                is open, and with the server stopped by kill -STOP
#
# The window must stay visible and active for the whole run (about twenty
# minutes): GPUI drops frame samples of a hidden window and limits an inactive
# one to 30 frames per second. A launch that was disturbed is repeated up to
# three times and is left out of the summary if it never succeeds. Run on
# mains power: in Low Power Mode macOS and GPUI both slow the frames down.

set -eu

here="$(cd "$(dirname "$0")" && pwd)"
crate="$(dirname "$here")"
fixtures="${WEBCYCLONE_FIXTURES:-$HOME/Library/Caches/webcyclone-stage0/fixtures}"
out="${1:-$crate/target/bench/$(date +%Y%m%d-%H%M%S)}"
bin="$crate/target/release/webcyclone-stage0"

if [ "${BENCH_QUICK:-0}" = "1" ]; then
    warm_runs=3; warmup_runs=1; cold_runs=1; memory_runs=1; keystrokes=100; open_runs=3
else
    warm_runs=30; warmup_runs=3; cold_runs=5; memory_runs=5; keystrokes=2000; open_runs=20
fi
max_attempts=3
only="${BENCH_ONLY:-startup memory typing open memory-lsp typing-lsp}"

# want PART: whether this part of the run was asked for.
want() {
    case " $only " in
        *" $1 "*) return 0 ;;
    esac
    return 1
}

project="$fixtures/typescript"
# A TypeScript file of about 5 000 lines (5 065) from the fixture project.
medium_file="src/compiler/transformers/es2015.ts"
big_file="$fixtures/big.ts"

echo "== fixtures"
sh "$here/fetch-fixtures.sh" "$fixtures"

# The language server of a launch: "off", or what WEBCYCLONE_TS_LSP said when
# the script was started (empty: the binary of fetch-ts-lsp.sh).
server="${WEBCYCLONE_TS_LSP:-}"
server_setting=off
server_version="not used"
if want memory-lsp || want typing-lsp; then
    if [ "$server" = "off" ]; then
        echo "error: WEBCYCLONE_TS_LSP=off, but the parts memory-lsp and typing-lsp need the server" >&2
        exit 2
    fi
    echo "== language server"
    if [ -z "$server" ]; then
        sh "$here/fetch-ts-lsp.sh"
        server_bin="$(sh "$here/fetch-ts-lsp.sh" --print-path)"
    else
        server_bin="$server"
    fi
    server_version="$("$server_bin" --version 2>&1 | head -n 1) ($server_bin)"
fi

echo "== release build"
(cd "$crate" && cargo build --release)

mkdir -p "$out/discarded" "$out/empty-project"
: > "$out/empty-project/empty.ts"
echo "== results go to $out"

app_pid=""
cleanup() {
    if [ -n "$app_pid" ]; then
        kill "$app_pid" 2>/dev/null || true
    fi
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# Starts the application with the start mark the startup scenario counts
# from: CLOCK_UPTIME_RAW in nanoseconds, read immediately before exec.
# python3 replaces itself with the application, so the process id stays.
launcher='
import os, sys, time
os.environ["WEBCYCLONE_BENCH_T0_NS"] = str(time.clock_gettime_ns(time.CLOCK_UPTIME_RAW))
os.execv(sys.argv[1], sys.argv[1:])
'
launch() {
    WEBCYCLONE_TS_LSP="$server_setting" python3 -I -c "$launcher" "$bin" "$@"
}

# result_field FILE KEY...: one value of a result file, empty when absent.
result_field() {
    python3 -I -c '
import json, sys
try:
    value = json.load(open(sys.argv[1]))
    for key in sys.argv[2:]:
        value = value[key]
    print("" if value is None else value)
except Exception:
    pass
' "$@"
}

# reap_server FILE: the language server of a finished launch must be gone.
# The application resumes a server it stopped and ends it when it quits; a
# server that is still there (stopped ones cannot notice that their parent
# died) is killed here, so no launch leaves a process behind.
reap_server() {
    server_pid="$(result_field "$1" result lsp server_pid)"
    [ -n "$server_pid" ] || return 0
    waited=0
    while kill -0 "$server_pid" 2>/dev/null && [ "$waited" -lt 30 ]; do
        sleep 0.1
        waited=$((waited + 1))
    done
    if kill -0 "$server_pid" 2>/dev/null; then
        case "$(ps -o comm= -p "$server_pid" 2>/dev/null)" in
            *tsc)
                echo "   the language server $server_pid outlived its launch: killed" >&2
                kill -CONT "$server_pid" 2>/dev/null || true
                kill -KILL "$server_pid" 2>/dev/null || true
                ;;
        esac
    fi
}

# run OUT_FILE ARGS...: one measured launch. Exit code 3 means the window was
# hidden or inactive: the launch is repeated. Other failures are reported and
# the run goes on, so the summary shows what is missing.
run() {
    out_file="$1"
    shift
    attempt=1
    while :; do
        rm -f "$out_file"
        status=0
        launch "$@" --bench-out "$out_file" || status=$?
        if [ "$status" -eq 0 ]; then
            return 0
        fi
        if [ "$status" -eq 3 ] && [ "$attempt" -lt "$max_attempts" ]; then
            attempt=$((attempt + 1))
            echo "   disturbed (window hidden or inactive), attempt $attempt of $max_attempts"
            continue
        fi
        echo "   FAILED with exit code $status: $out_file" >&2
        return 0
    done
}

# ---- conditions ------------------------------------------------------------

if sudo -n true 2>/dev/null; then
    sudo_available=1
    cold_note="measured after sudo purge"
else
    sudo_available=0
    cold_note="not measured: sudo needs a password, so the file cache could not be purged"
fi

BENCH_DATE="$(date '+%Y-%m-%d %H:%M:%S %z')" \
BENCH_GIT="$(cd "$crate" && git rev-parse --short HEAD 2>/dev/null || echo unknown)" \
BENCH_GIT_DIRTY="$(cd "$crate" && git status --porcelain 2>/dev/null | wc -l | tr -d ' ')" \
BENCH_MACHINE="$(sysctl -n hw.model 2>/dev/null || echo unknown), $(sysctl -n machdep.cpu.brand_string 2>/dev/null || echo unknown)" \
BENCH_OS="$(sw_vers -productName 2>/dev/null) $(sw_vers -productVersion 2>/dev/null) ($(sw_vers -buildVersion 2>/dev/null))" \
BENCH_POWER="$(pmset -g batt 2>/dev/null | head -n 1 | sed "s/^Now drawing from '\(.*\)'$/\1/")" \
BENCH_POWERMODE="$(pmset -g 2>/dev/null | awk '/powermode/ { print $2 }')" \
BENCH_DISPLAY="$(system_profiler SPDisplaysDataType 2>/dev/null | awk -F': ' '/Display Type|Resolution/ { printf "%s; ", $2 }')" \
BENCH_RUSTC="$(cd "$crate" && rustc --version)" \
BENCH_COLD="$cold_note" \
BENCH_SERVER="$server_version" \
BENCH_COUNTS="parts: $only; warm launches $warm_runs, memory launches $memory_runs, keystrokes $keystrokes, open runs $open_runs" \
python3 -I -c '
import json, os, sys
env = os.environ
json.dump({
    "date": env["BENCH_DATE"],
    "git_commit": env["BENCH_GIT"],
    "git_uncommitted_files": int(env["BENCH_GIT_DIRTY"] or 0),
    "machine": env["BENCH_MACHINE"],
    "os": env["BENCH_OS"],
    "display": env["BENCH_DISPLAY"].strip("; "),
    "power_source": env["BENCH_POWER"],
    "pmset_powermode": env["BENCH_POWERMODE"] + " (0 automatic, 1 low power, 2 high power)",
    "rustc": env["BENCH_RUSTC"],
    "build": "cargo build --release, default profile: opt-level 3, no LTO, codegen-units 16",
    "features": "tree-sitter highlighting, gpui profiler compiled in, runtime_shaders, LSP client",
    "window": "1440x900 points, built-in display",
    "cold_start": env["BENCH_COLD"],
    "language_server": env["BENCH_SERVER"],
    "counts": env["BENCH_COUNTS"],
}, open(sys.argv[1], "w"), indent=2, ensure_ascii=False)
' "$out/env.json"

# ---- 1. startup ------------------------------------------------------------

if want startup; then
    echo "== startup: $warmup_runs warm-up and $warm_runs warm launches"
    i=1
    while [ "$i" -le "$warmup_runs" ]; do
        run "$out/discarded/startup-warmup-$i.json" "$project" "$medium_file" \
            --bench-scenario startup --bench-label startup-warmup
        i=$((i + 1))
    done
    i=1
    while [ "$i" -le "$warm_runs" ]; do
        run "$out/startup-warm-$(printf '%02d' "$i").json" "$project" "$medium_file" \
            --bench-scenario startup --bench-label startup-warm
        i=$((i + 1))
    done

    if [ "$sudo_available" -eq 1 ]; then
        echo "== startup: $cold_runs launches after sudo purge"
        i=1
        while [ "$i" -le "$cold_runs" ]; do
            sudo -n purge
            run "$out/startup-cold-$(printf '%02d' "$i").json" "$project" "$medium_file" \
                --bench-scenario startup --bench-label startup-cold
            i=$((i + 1))
        done
    else
        echo "== startup after purge: $cold_note"
    fi
fi

# ---- 2. memory -------------------------------------------------------------

# memory LABEL RUNS ARGS...: launches that hold after writing the result, so
# that vmmap and footprint can look at the live process.
memory() {
    label="$1"
    runs="$2"
    shift 2
    i=1
    while [ "$i" -le "$runs" ]; do
        out_file="$out/$label-$(printf '%02d' "$i").json"
        rm -f "$out_file"
        # Started directly, not through launch(): a function in the
        # background runs in a subshell, and $! would be the subshell.
        WEBCYCLONE_TS_LSP="$server_setting" python3 -I -c "$launcher" "$bin" "$@" \
            --bench-scenario memory --bench-label "$label" \
            --bench-hold-ms 120000 --bench-out "$out_file" &
        app_pid=$!
        waited=0
        while [ ! -s "$out_file" ] && [ "$waited" -lt 600 ] && kill -0 "$app_pid" 2>/dev/null; do
            sleep 0.1
            waited=$((waited + 1))
        done
        if [ -s "$out_file" ] && ! kill -0 "$app_pid" 2>/dev/null; then
            echo "   the launch ended before vmmap could look at it (disturbed): $out_file" >&2
        elif [ -s "$out_file" ] && [ "$(basename "$(ps -o comm= -p "$app_pid")")" != "webcyclone-stage0" ]; then
            echo "   FAILED: process $app_pid is not the application" >&2
        elif [ -s "$out_file" ]; then
            vmmap --summary "$app_pid" > "$out/vmmap-$label.txt" 2>&1 || true
            footprint -p "$app_pid" > "$out/footprint-$label.txt" 2>&1 || true
            # With a language server: the same two looks at its process.
            server_pid="$(result_field "$out_file" result lsp server_pid)"
            if [ -n "$server_pid" ]; then
                vmmap --summary "$server_pid" > "$out/vmmap-$label-server.txt" 2>&1 || true
                footprint -p "$server_pid" > "$out/footprint-$label-server.txt" 2>&1 || true
            fi
        else
            echo "   FAILED: no result from the memory launch: $out_file" >&2
        fi
        kill "$app_pid" 2>/dev/null || true
        wait "$app_pid" 2>/dev/null || true
        app_pid=""
        reap_server "$out_file"
        i=$((i + 1))
    done
}

if want memory; then
    echo "== memory: $memory_runs launches with the project and one file, 1 with big.ts"
    memory memory "$memory_runs" "$project" "$medium_file"
    memory memory-big 1 "$fixtures" "$big_file"
fi

# ---- 3. input latency ------------------------------------------------------

if want typing; then
    echo "== typing: $keystrokes keystrokes in an empty file, a 5 000-line file and big.ts"
    run "$out/typing-empty.json" "$out/empty-project" empty.ts \
        --bench-scenario typing --bench-label typing-empty --bench-keystrokes "$keystrokes"
    run "$out/typing-medium.json" "$project" "$medium_file" \
        --bench-scenario typing --bench-label typing-medium --bench-keystrokes "$keystrokes" \
        --bench-line 2500
    run "$out/typing-big.json" "$fixtures" "$big_file" \
        --bench-scenario typing --bench-label typing-big --bench-keystrokes "$keystrokes" \
        --bench-line 54500
fi

# ---- 4. opening the big file -----------------------------------------------

if want open; then
    echo "== open: big.ts $open_runs times"
    run "$out/open-big.json" "$fixtures" \
        --bench-scenario open --bench-label open-big --bench-file "$big_file" \
        --bench-runs "$open_runs"
fi

# ---- 5. memory with the language server ------------------------------------

if want memory-lsp; then
    echo "== memory with the language server: $memory_runs launches"
    server_setting="$server"
    memory memory-lsp "$memory_runs" "$project" "$medium_file" --bench-lsp running
    server_setting=off
fi

# ---- 6. input latency with the language server (AR-4) ----------------------

# typing_medium LABEL ARGS...: the typing scenario in the 5 000-line file.
typing_medium() {
    label="$1"
    shift
    run "$out/$label.json" "$project" "$medium_file" \
        --bench-scenario typing --bench-label "$label" --bench-keystrokes "$keystrokes" \
        --bench-line 2500 "$@"
    reap_server "$out/$label.json"
}

if want typing-lsp; then
    echo "== typing with the language server: $keystrokes keystrokes per launch;" \
        "control, running, menu open, stopped (kill -STOP), control"
    typing_medium typing-nolsp-a
    server_setting="$server"
    typing_medium typing-lsp --bench-lsp running
    typing_medium typing-lsp-popup --bench-lsp popup
    typing_medium typing-lsp-stopped --bench-lsp stopped
    server_setting=off
    typing_medium typing-nolsp-b
fi

# ---- summary ---------------------------------------------------------------

echo "== summary"
"$bin" --bench-summarize "$out"
echo
echo "summary: $out/summary.json"
echo "table:   $out/summary.md"
