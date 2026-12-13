#!/bin/sh
# Times of cargo-build.sh (probe "cargo under the sandbox", stage 6): for each variant and mode, cold builds in new
# copies and builds after an edit of the plugin (its src/ copied again) in the last one.
#
#   cargo-timing.sh <toolchain> <set> <plugin src> <builds dir> <cold> <again> <variant>...
set -eu
here=$(cd "$(dirname "$0")" && pwd)
toolchain=$1 set=$2 source=$3 builds=$4 cold=$5 again=$6
shift 6
for variant in "$@"; do
    for mode in none sandbox; do
        number=0
        while [ "$number" -lt "$cold" ]; do
            number=$((number + 1))
            dir=$builds/timing-$variant-$mode-$number-$$
            printf 'cold   '
            sh "$here/cargo-build.sh" "$variant" "$source" "$dir" "$mode" "$toolchain" "$set"
        done
        number=0
        while [ "$number" -lt "$again" ]; do
            number=$((number + 1))
            printf 'edited '
            sh "$here/cargo-build.sh" "$variant" "$source" "$dir" "$mode" "$toolchain" "$set"
        done
    done
done
