#!/bin/sh
# Builds the copy of the crates of Rune in third_party/rune: the files of the pinned revision with the patches of
# third_party/patches applied in the order of their names (RS-11, docs/decisions/0166).
#
#   scripts/update-third-party.sh          write the copy
#   scripts/update-third-party.sh --check  fail if the copy is not the archive with the patches, byte for byte
#   scripts/update-third-party.sh --diff   print what the copy has besides that, as the body of a patch
#
# third_party/archives.txt has a line for each copy: its name, the repository, the revision, the SHA-256 of what
# `git archive` makes of the paths, the paths. The revision is taken from the repositories Cargo has fetched for the
# build, or fetched. How to add a patch and how to move to another revision: third_party/README.md.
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
# The expected copy is in a, the directory of the repository is b: so the paths of a patch are written.
mkdir "$tmp/a"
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

# Sets `archive` to a file with the checksum: <name> <repository> <revision> <checksum> <paths…>.
find_archive() {
    name=$1 url=$2 revision=$3 checksum=$4
    shift 4
    archive=$downloads/$name-$checksum.tar
    if [ -f "$archive" ] && [ "$(sha256 "$archive")" = "$checksum" ]; then
        return
    fi
    source=
    for database in "${CARGO_HOME:-$HOME/.cargo}"/git/db/"$name"-*; do
        if git -C "$database" cat-file -e "$revision^{commit}" 2>/dev/null; then
            source=$database
            break
        fi
    done
    if [ -z "$source" ]; then
        source=$tmp/$name.git
        git init --quiet --bare "$source"
        git -C "$source" fetch --quiet --depth 1 "$url" "$revision" || fail "cannot fetch $revision of $url"
    fi
    git -C "$source" archive --format=tar --output="$tmp/$name.tar" "$revision" "$@" ||
        fail "$revision of $url does not have the paths"
    found=$(sha256 "$tmp/$name.tar")
    [ "$found" = "$checksum" ] || fail "the archive of $name has the checksum $found, third_party/archives.txt has $checksum"
    mkdir -p "$downloads"
    mv "$tmp/$name.tar" "$archive"
}

names=
while read -r name url revision checksum paths || [ -n "$name" ]; do
    # shellcheck disable=SC2086 # the paths are words
    find_archive "$name" "$url" "$revision" "$checksum" $paths
    mkdir "$tmp/a/$name"
    # Without the times of the archive: for Cargo the files would be older than the last build.
    tar -xmf "$archive" -C "$tmp/a/$name"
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
    fail "the copy is not the archive with the patches, see third_party/README.md"
fi
