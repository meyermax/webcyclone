#!/bin/sh
# Installs a Rust toolchain without rustup, the way the application would (toolchain probe, stage 6, method B):
# reads the channel manifest, downloads the .tar.gz of each component over https, compares its sha256 with the
# manifest, unpacks it and moves the files that its manifest.in lists into one sysroot. The archives have no
# links, so the unpacking of the downloads service (docs/decisions/0025) takes them as they are.
#
#   install-direct.sh <version> <prefix> <download dir> <component>...
#
# component: rustc, cargo, rust-std, rust-std:wasm32-wasip2 (host aarch64-apple-darwin unless named).
# Archives already in <download dir> with the right sha256 are not downloaded again.
set -eu
version=$1 prefix=$2 downloads=$3
shift 3
host=aarch64-apple-darwin
mkdir -p "$downloads" "$prefix"
manifest=$downloads/channel-rust-$version.toml
if [ ! -f "$manifest" ]; then
    curl --disable --fail -sS --proto =https --tlsv1.2 -o "$manifest" "https://static.rust-lang.org/dist/channel-rust-$version.toml"
    curl --disable --fail -sS --proto =https --tlsv1.2 -o "$manifest.sha256" "https://static.rust-lang.org/dist/channel-rust-$version.toml.sha256"
    (cd "$downloads" && shasum -a 256 -c "$(basename "$manifest").sha256" >/dev/null)
fi
# The url and the hash of [pkg.<package>.target.<target>] of the manifest.
field() {
    awk -v section="[pkg.$1.target.$2]" -v key="$3" '
        $0 == section { inside = 1; next }
        /^\[/ { inside = 0 }
        inside && $1 == key { gsub(/"/, "", $3); print $3; exit }' "$manifest"
}
staging=$prefix.staging
rm -rf "$staging"
mkdir -p "$staging"
for component in "$@"; do
    package=${component%%:*}
    target=$host
    case $component in *:*) target=${component#*:} ;; esac
    url=$(field "$package" "$target" url)
    hash=$(field "$package" "$target" hash)
    [ -n "$url" ] || { echo "no $package for $target in $manifest" >&2; exit 1; }
    archive=$downloads/$(basename "$url")
    if [ ! -f "$archive" ] || [ "$(shasum -a 256 "$archive" | cut -d' ' -f1)" != "$hash" ]; then
        # Resumes a download that broke off: the server answers ranges.
        curl --disable --fail -sS --proto =https --tlsv1.2 --retry 2 -C - -o "$archive" "$url"
    fi
    [ "$(shasum -a 256 "$archive" | cut -d' ' -f1)" = "$hash" ] || { echo "sha256 of $archive differs" >&2; exit 1; }
    tar -xzf "$archive" -C "$staging"
    top=$staging/$(basename "$url" .tar.gz)
    for name in $(cat "$top/components"); do
        sed -n 's/^file://p' "$top/$name/manifest.in" | while read -r file; do
            mkdir -p "$(dirname "$prefix/$file")"
            mv "$top/$name/$file" "$prefix/$file"
        done
    done
done
rm -rf "$staging"
