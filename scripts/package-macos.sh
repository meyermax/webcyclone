#!/bin/sh
# Makes a disk image with WebCyclone.app for other people: macOS, the architecture of this machine.
#
#   scripts/package-macos.sh              into target/dist
#   scripts/package-macos.sh DIRECTORY    into another directory
#
# The image holds the bundle that scripts/install-macos.sh makes, a link to /Applications to drag it to, and
# LICENSE, NOTICE and THIRD_PARTY_LICENSES.md (they are in the bundle too, QA-3). The last line it prints is
# the path of the image; the line before it, its SHA-256.
#
# The bundle is signed ad hoc and is not notarized (docs/decisions/0117): macOS does not open it by a double
# click after a download. The person allows it once in System Settings, Privacy & Security, "Open Anyway",
# or takes the mark of the download off: xattr -dr com.apple.quarantine /Applications/WebCyclone.app
set -eu
cd "$(dirname "$0")/.."

out=${1:-target/dist}
mkdir -p "$out"

staging=$(mktemp -d)
trap 'rm -rf "$staging"' EXIT
image=$staging/image
mkdir "$image"

# The paths of this machine stay out of the binary: the sources are named from the root of the repository
# and from the directories of cargo and rustup.
RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$PWD=webcyclone --remap-path-prefix=$HOME/.cargo=cargo --remap-path-prefix=$HOME/.rustup=rustup"
export RUSTFLAGS

sh scripts/install-macos.sh "$image" >&2
app=$image/WebCyclone.app
version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist")
case $(uname -m) in
    arm64) architecture=arm64 ;;
    x86_64) architecture=x64 ;;
    *) architecture=$(uname -m) ;;
esac

ln -s /Applications "$image/Applications"
cp LICENSE NOTICE THIRD_PARTY_LICENSES.md "$image/"

file=$out/WebCyclone-$version-macos-$architecture.dmg
rm -f "$file"
/usr/bin/hdiutil create -quiet -volname "WebCyclone $version" -srcfolder "$image" -fs HFS+ -format UDZO "$file" >&2
/usr/bin/hdiutil verify -quiet "$file" >&2
/usr/bin/shasum -a 256 "$file" | awk '{print $1}'
echo "$file"
