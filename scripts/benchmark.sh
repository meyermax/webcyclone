#!/bin/sh
# The headless benchmark of the window on Rune (QA-1, stage R, docs/decisions/0155): the release build with Rune's
# tooling plays scenes of the window on the project crates/app/tests/fixtures/sample without a window and without the
# screen, on the virtual clock, and Rune says what the frames cost. Each line of scripts/benchmark/*.txt is a number
# with its limit; the run fails on the first number beyond its limit, with a line that names it, what the run got and
# the limit. A station adds its own file (r1.txt, …): the name of the file is the code of the station.
#
#   scripts/benchmark.sh
#
# It runs once at a release: scripts/package-macos.sh makes no disk image when a number is beyond its limit. It is not a
# step of scripts/ci.sh (the word of the owner, docs/decisions/0172); a change of what a frame costs runs it by hand.
# Nothing else should run beside it: under a load the numbers are the scheduler's.
#
# A line of a file: `<scene> <number> <limit> [more flags of Rune]`, `#` starts a comment. The numbers:
#   first-frame       ms of the processor for the first frame
#   cpu-p95, cpu-p99  ms of the processor for a frame, of the frames after the first
#   animating-frames  frames something moved in: a window at rest draws none
#   input-to-list     ms of the clock from the mark `input` of the script of the line to the first frame that shows the
#                     row `palette-row-0` of a palette (the station R4, docs/decisions/0159): the last key typed to the
#                     frame with the list; the line gives `--script` and `--realtime`, the core answers on its threads
#   input-to-completion  the same to the first frame that shows the row `completion-item-0`: a letter typed into a document
#                     to the frame with the completion list (the station S1, docs/decisions/0162)
#   input-to-diff     the same to the first frame with a line of the code of a difference (the station S2,
#                     docs/decisions/0163): Show Diff pressed to the difference in sight
#   input-to-log      the same to the first frame with a commit of the log of the window Git (the station S5,
#                     docs/decisions/0167): its keys pressed to the first rows
# The flags of a line follow `--scene <scene> --frames 120`, such as `--script crates/app/tests/scenarios/x.json`.
# The numbers of one scene with the same flags are read from one run of the program.
#
# The scenes s2-* open a repository of git with a file of ten thousand lines and 500 changes in it, which
# scripts/benchmark/repository.sh makes for the run; the scenes s5-* one with a log of fifty thousand commits, which
# scripts/benchmark/log-repository.sh makes.
#
# What needs the screen — the start until the first frame on the screen, the memory with the graphics, the system
# material — is not measured here: it is the station R6's check in a real window.
set -eu
cd "$(dirname "$0")/.."

target=${CARGO_TARGET_DIR:-target}
cargo build --release --locked -p webcyclone-app --features tooling --bin webcyclone
binary=$target/release/webcyclone

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/config"
# Without the language server of TypeScript: the card that offers to download it springs in over a scene with a document,
# 61 frames in motion that are not the scene's.
printf '[lsp]\ntypescript-server = false\n' >"$tmp/config/settings.toml"

sh scripts/benchmark/repository.sh "$tmp/payments"
sh scripts/benchmark/log-repository.sh "$tmp/history"

failed=0
for file in scripts/benchmark/*.txt; do
    while read -r scene number limit flags; do
        case "$scene" in "" | "#"*) continue ;; esac
        # Rune's report: the lines that start with `rune:`; the trace of the frames for the numbers of the input.
        run=$tmp/$(printf '%s %s' "$scene" "$flags" | cksum | cut -d' ' -f1)
        trace=
        case "$number" in input-to-*)
            run=$run-traced
            trace="--trace $run.jsonl"
            ;;
        esac
        project=crates/app/tests/fixtures/sample
        case "$scene" in s2-*) project=$tmp/payments ;; s5-*) project=$tmp/history ;; esac
        # shellcheck disable=SC2086 # the flags are words
        [ -e "$run" ] || WEBCYCLONE_CONFIG_DIR="$tmp/config" HOME="$tmp/config" "$binary" "$project" \
            -- --scene "$scene" --frames 120 $flags $trace 2>&1 | grep '^rune:' >"$run" || {
            echo "$file: $scene: the program did not run" >&2
            exit 1
        }
        report=$(cat "$run")
        case "$number" in
        first-frame) got=$(echo "$report" | sed -n 's/.*first frame \([0-9.]*\) ms.*/\1/p') ;;
        cpu-p95) got=$(echo "$report" | sed -n 's/.*frame cpu mean [0-9.]* ms p50 [0-9.]* p95 \([0-9.]*\).*/\1/p') ;;
        cpu-p99) got=$(echo "$report" | sed -n 's/.*frame cpu p99 \([0-9.]*\) ms.*/\1/p') ;;
        animating-frames) got=$(echo "$report" | sed -n 's/.*animating frames \([0-9]*\).*/\1/p') ;;
        input-to-list | input-to-completion | input-to-diff | input-to-log)
            case "$number" in
            input-to-list) shown='/palette-row-0"' ;;
            input-to-completion) shown='/completion-item-0"' ;;
            input-to-diff) shown='/diff-code-[a-z]*/line-[0-9]*"' ;;
            input-to-log) shown='/git-log-commit-0"' ;;
            esac
            script=$(echo "$flags" | sed -n 's/.*--script \([^ ]*\).*/\1/p')
            mark=$(sed -n 's/.*"t": *\([0-9.]*\), *"type": *"mark", *"name": *"input".*/\1/p' "$script")
            # A frame of the trace starts with its time in ms; a row is named in the frame it first appears in.
            got=$(grep "$shown" "$run.jsonl" | sed -n 's/^{"t":\([0-9.]*\),.*/\1/p' |
                awk -v mark="$mark" '$1 >= mark * 1000 { printf "%.1f\n", $1 - mark * 1000; exit }')
            ;;
        *)
            echo "$file: unknown number $number" >&2
            exit 1
            ;;
        esac
        if [ -z "$got" ]; then
            echo "$file: $scene: Rune did not say $number:" >&2
            echo "$report" >&2
            exit 1
        fi
        if awk -v got="$got" -v limit="$limit" 'BEGIN { exit !(got > limit) }'; then
            printf 'BEYOND  %-28s %-18s %10s  limit %s\n' "$scene" "$number" "$got" "$limit"
            failed=1
        else
            printf 'ok      %-28s %-18s %10s  limit %s\n' "$scene" "$number" "$got" "$limit"
        fi
    done <"$file"
done
# The number of the terminal (station R5, docs/decisions/0160): a program writes ten thousand lines at once, the time
# until the frame that shows the last of them and the slowest frame on the way, by a headless test of the view in
# release; the limits (1 s, 16.7 ms) are the test's.
if terminal=$(cargo test --release --locked -p webcyclone-app --test terminal ar4_ru7_ten_thousand_lines_reach_the_frame \
    -- --nocapture 2>&1); then
    echo "$terminal" | sed -n 's/^r5: \(.*\)/ok      r5 terminal: \1/p'
else
    echo "$terminal" | tail -20 >&2
    echo "BEYOND  r5 terminal: ten thousand lines to the frame, see above"
    failed=1
fi
# The number of the agents (station S4, docs/decisions/0165): the frame in which an agent's `window.elements` reads the
# elements of a full window, by a headless test in release; the limit (8.3 ms, half a frame at 60 fps) is the test's.
if agents=$(cargo test --release --locked -p webcyclone-app --test agents \
    ar4_rs4_reading_a_full_window_takes_a_part_of_a_frame -- --nocapture 2>&1); then
    echo "$agents" | sed -n 's/^s4: \(.*\)/ok      s4 agents: \1/p'
else
    echo "$agents" | tail -20 >&2
    echo "BEYOND  s4 agents: the elements of a full window, see above"
    failed=1
fi
if [ "$failed" = 1 ]; then
    echo "benchmark.sh: a number is beyond its limit, see BEYOND above" >&2
    exit 1
fi
