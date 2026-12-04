#!/bin/sh
# What each converter adds to a release binary and how long a clean build takes (question 1).
# Usage: sh scripts/size.sh <directory for the target directories>
set -eu
here=$(cd "$(dirname "$0")/.." && pwd)
out=${1:?directory for the target directories}
mkdir -p "$out"
for feature in none oxc-blank oxc swc; do
    target="$out/size-target-$feature"
    rm -rf "$target"
    load=$(uptime | sed 's/.*averages: //')
    start=$(date +%s)
    if [ "$feature" = none ]; then
        (cd "$here/size" && CARGO_TARGET_DIR="$target" cargo build --release --quiet)
    else
        (cd "$here/size" && CARGO_TARGET_DIR="$target" cargo build --release --quiet --features "$feature")
    fi
    end=$(date +%s)
    size=$(stat -f %z "$target/release/webcyclone-stage4-typescript-size")
    echo "$feature: clean release build $((end - start)) s, binary $size bytes, load before: $load"
done
