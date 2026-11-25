#!/bin/sh
# Builds the copies of third-party crates in third_party: the archive of crates.io with the patches of
# third_party/patches applied in the order of their names (QA-3, docs/decisions/0020).
#
#   scripts/update-third-party.sh          write the copies
#   scripts/update-third-party.sh --check  fail if a copy is not the archive with the patches, byte for byte
#   scripts/update-third-party.sh --diff   print what the copies have besides that, as the body of a patch
#
# third_party/archives.txt has a line for each copy: the crate, its version, the SHA-256 of the archive. The
# archive is taken from the cache of Cargo or downloaded; Cargo itself does not download a patched crate.
# How to add a patch and how to move to another version: third_party/README.md.
set -eu
cd "$(dirname "$0")/.."

case "$*" in
"" | --check | --diff) mode=${1-} ;;
*)
    echo "usage: $0 [--check | --diff]" >&2
    exit 2
    ;;
esac

root=$(pwd -P)
downloads=target/third-party
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
tmp=$(cd "$tmp" && pwd -P)
# The expected copies are in a, the directory of the repository is b: so the paths of a patch are written.
mkdir "$tmp/a" "$tmp/unpacked"
ln -s "$root/third_party" "$tmp/b"

# git only works on files here: no repository around them and no settings of the user.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_PREFIX
export GIT_CEILING_DIRECTORIES="$tmp" GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1

fail() {
    echo "update-third-party.sh: $*" >&2
    exit 1
}

sha256() {
    if command -v sha256sum >/dev/null; then
        sha256sum <"$1"
    else
        shasum -a 256 <"$1"
    fi | cut -d ' ' -f 1
}

# Sets `archive` to a file with the checksum.
find_archive() {
    file=$1-$2.crate
    for archive in "${CARGO_HOME:-$HOME/.cargo}"/registry/cache/*/"$file" "$downloads/$file"; do
        if [ -f "$archive" ] && [ "$(sha256 "$archive")" = "$3" ]; then
            return
        fi
    done
    curl --fail --silent --show-error --location --proto =https --output "$tmp/$file" \
        "https://static.crates.io/crates/$1/$file" || fail "cannot download $file"
    found=$(sha256 "$tmp/$file")
    [ "$found" = "$3" ] || fail "$file has the checksum $found, third_party/archives.txt has $3"
    mkdir -p "$downloads"
    mv "$tmp/$file" "$downloads/$file"
    archive=$downloads/$file
}

names=
while read -r name version checksum || [ -n "$name" ]; do
    find_archive "$name" "$version" "$checksum"
    # Without the times of the archive: for Cargo the files would be older than the last build.
    tar -xzmf "$archive" -C "$tmp/unpacked"
    mv "$tmp/unpacked/$name-$version" "$tmp/a/$name"
    names="$names $name"
done <third_party/archives.txt

for patch in third_party/patches/*.patch; do
    [ -e "$patch" ] || continue
    # The one that is being written: `--diff >>` its file.
    if [ "$mode" = --diff ] && ! grep -q '^diff --git ' "$patch"; then
        continue
    fi
    (cd "$tmp/a" && git apply --whitespace=nowarn "$root/$patch") || fail "$patch does not apply"
done

# What the copy of the repository has besides the expected one.
changes() {
    (cd "$tmp" && git diff --no-index --no-prefix --no-renames --binary "a/$1" "b/$1") || true
}

same() {
    diff -rq -x .DS_Store "$tmp/a/$1" "third_party/$1" >"$tmp/differences" 2>&1
}

different=no
for name in $names; do
    case $mode in
    --diff) changes "$name" ;;
    --check)
        if ! same "$name"; then
            sed -e "s|$tmp/a/|the archive with the patches: |g" "$tmp/differences" >&2
            different=yes
        fi
        ;;
    *)
        if same "$name"; then
            continue
        fi
        if [ -e "third_party/$name" ]; then
            mkdir -p "$downloads"
            changes "$name" >"$downloads/replaced-$name.patch"
            echo "what third_party/$name had besides the patches is in $downloads/replaced-$name.patch"
            rm -rf "third_party/$name"
        fi
        cp -R "$tmp/a/$name" "third_party/$name"
        ;;
    esac
done
if [ "$different" = yes ]; then
    fail "the copies are not the archives with the patches, see third_party/README.md"
fi
