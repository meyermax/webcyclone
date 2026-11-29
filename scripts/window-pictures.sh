#!/bin/sh
# Pictures of the real window for the reports, in both themes: every scenario of
# crates/app/examples/window_pictures, or the ones named. The application starts as `webcyclone` does,
# with the icons (`gpui_application` and `launch`).
#
#   sh scripts/window-pictures.sh [scenario ...]
#
# The pictures go to docs/plans/stage-2/evidence, or to $PICTURES. Each line PICTURE says whether it is
# the window on the screen or, with the screen off, the frame of the renderer.
#
# Needs the screen for pictures of the window and the package of the language server that the tests
# downloaded (target/tmp/lsp-downloads, `cargo nextest run -p webcyclone-app --test lsp acceptance`).
# The window takes the focus for a few seconds a scenario.
set -eu
cd "$(dirname "$0")/.."

out=${PICTURES:-docs/plans/stage-2/evidence}
scenarios=${*:-languages language-server search settings}
typescript=
for package in target/tmp/lsp-downloads/typescript-*-7.0.2.tgz-*/package; do
    [ -d "$package" ] && typescript=$(cd "$package" && pwd)
done
if [ -z "$typescript" ]; then
    echo "no package of the language server in target/tmp/lsp-downloads: run the tests of crates/app/tests/lsp first" >&2
    exit 1
fi
mkdir -p "$out"
out=$(cd "$out" && pwd)
cargo build --locked -q -p webcyclone-app --example window_pictures

for scenario in $scenarios; do
    source=crates/app/examples/window_pictures/$scenario
    for theme in light dark; do
        work=$(mktemp -d)
        cp -R "$source/project" "$work/project"
        mkdir "$work/config"
        printf '[ui]\ntheme = "themes.%s"\n' "$theme" >"$work/config/settings.toml"
        echo "== $scenario, $theme"
        # A scenario may start in a directory of its project (`start`) and have a second run of the same
        # user, started without a directory as from Finder (`script-2.txt`, REL-3).
        start=$work/project
        [ -f "$source/start" ] && start=$work/project/$(cat "$source/start")
        for run in 1 2; do
            script=$source/script.txt
            if [ "$run" = 2 ]; then
                [ -f "$source/script-2.txt" ] || break
                script=$source/script-2.txt
                start=-
                echo "== $scenario, $theme, the next start"
            fi
            WINDOW_PICTURES_SUFFIX="-$theme" WEBCYCLONE_TYPESCRIPT="$typescript" \
                cargo run --locked -q -p webcyclone-app --example window_pictures -- \
                "$script" "$start" "$work/config" "$out" >"$work/log"
            grep -v '^STEP ' "$work/log"
            # The size of the window in points, as the other pictures of the reports.
            grep '^PICTURE ' "$work/log" | while read -r _ file _; do
                sips --resampleWidth 1440 "$file" >/dev/null
            done
        done
        rm -rf "$work"
    done
done
