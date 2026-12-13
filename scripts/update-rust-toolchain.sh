#!/bin/sh
# Writes the data of the toolchain of Rust that the ports of plugins are built with (AG-13, docs/decisions/0127):
# crates/core/src/rust_toolchain/toolchain.toml and channel-rust.toml next to it, for the version of rust-toolchain.toml.
# Run it in the commit that changes rust-toolchain.toml.
#
#   scripts/update-rust-toolchain.sh [--from <directory>]
#
# It downloads the manifest of the channel of the version from static.rust-lang.org and its .sha256, compares them,
# keeps the lines of the three packages (rustc and cargo of aarch64-apple-darwin, rust-std of wasm32-wasip2), downloads
# each archive, compares its sha256 with the manifest, and writes its sha512, its size and what its files take when they
# are laid out by its manifest.in. The application then believes these sha512, not the server. `--from`: a directory
# that already has the manifest, its .sha256 and the archives (from an earlier run, or another machine): nothing is
# downloaded; what is there is compared all the same. The test of freshness compares the result with
# rust-toolchain.toml and channel-rust.toml without the network; this script is what compares with the server.
#
# The signatures (.asc) of the archives can be checked by hand with gpg and https://static.rust-lang.org/rust-key.gpg.ascii
# before the commit; the script does not need gpg.
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^channel = "\(.*\)"$/\1/p' rust-toolchain.toml)
[ -n "$version" ] || { echo "no channel in rust-toolchain.toml" >&2; exit 1; }
from=
case "$*" in
"") ;;
--from\ *) from=${2:?} ;;
*) echo "usage: $0 [--from <directory>]" >&2; exit 2 ;;
esac
work=$(mktemp -d "${TMPDIR:-/tmp}/webcyclone-rust-toolchain.XXXXXX")
trap 'rm -rf "$work"' EXIT
directory=${from:-$work}
manifest=$directory/channel-rust-$version.toml
fetch() {
    [ -n "$from" ] && return 0
    curl --disable --fail --silent --show-error --location --proto =https --tlsv1.2 --retry 2 -o "$2" "$1"
}
fetch "https://static.rust-lang.org/dist/channel-rust-$version.toml" "$manifest"
fetch "https://static.rust-lang.org/dist/channel-rust-$version.toml.sha256" "$manifest.sha256"
(cd "$directory" && shasum -a 256 -c "channel-rust-$version.toml.sha256" >/dev/null) || {
    echo "the sha256 of the manifest of $version differs" >&2
    exit 1
}
for url in $(python3 -I scripts/rust_toolchain.py urls "$manifest"); do
    archive=$directory/$(basename "$url")
    [ -f "$archive" ] || fetch "$url" "$archive"
done
python3 -I scripts/rust_toolchain.py write "$version" "$manifest" "$directory" crates/core/src/rust_toolchain
git diff --stat -- crates/core/src/rust_toolchain
