#!/bin/sh
# Builds the release binary and installs WebCyclone.app for use on this machine.
#
#   scripts/install-macos.sh              into /Applications
#   scripts/install-macos.sh DIRECTORY    into another directory, e.g. ~/Applications
#
# It is a local build, not a distribution: the bundle is signed ad hoc, is not notarized and has no icon
# of its own. Do not hand the bundle to other people before the license texts of the dependencies and
# the NOTICE travel with it (docs/decisions/0018).
#
# The application has no command that asks for a project yet, and Finder starts an application with no
# arguments. So the executable of the bundle is a small launcher: started without a directory it asks
# for one with the folder chooser of the system and gives it to the binary. From a terminal:
#
#   open -a WebCyclone --args /path/to/project
#   /Applications/WebCyclone.app/Contents/MacOS/webcyclone-bin /path/to/project
#
# The binary is named webcyclone-bin inside the bundle: the disk of macOS does not tell WebCyclone from
# webcyclone, so the launcher and the binary cannot have the same name.
set -eu
cd "$(dirname "$0")/.."

destination=${1:-/Applications}
if [ ! -d "$destination" ]; then
    echo "install-macos.sh: there is no directory $destination" >&2
    exit 2
fi

cargo build --release --locked -p webcyclone-app --bin webcyclone
binary=${CARGO_TARGET_DIR:-target}/release/webcyclone
version=$("$binary" --version | awk '{print $2}')
commit=$(git rev-parse --short HEAD 2>/dev/null || echo unknown)

staging=$(mktemp -d)
trap 'rm -rf "$staging"' EXIT
bundle=$staging/WebCyclone.app
mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources"
cp "$binary" "$bundle/Contents/MacOS/webcyclone-bin"

cat >"$bundle/Contents/MacOS/WebCyclone" <<'LAUNCHER'
#!/bin/sh
# The launcher of the bundle: gives the binary a project directory, asking for one when there is none.
here=$(cd "$(dirname "$0")" && pwd)
# Older systems pass a process serial number as the first argument.
case "${1:-}" in -psn_*) shift ;; esac
if [ "$#" -gt 0 ]; then
    exec "$here/webcyclone-bin" "$@"
fi
project=$(/usr/bin/osascript -e 'POSIX path of (choose folder with prompt "Choose the project directory to open in WebCyclone")' 2>/dev/null) || exit 0
exec "$here/webcyclone-bin" "$project"
LAUNCHER
chmod 755 "$bundle/Contents/MacOS/WebCyclone" "$bundle/Contents/MacOS/webcyclone-bin"

cat >"$bundle/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>WebCyclone</string>
    <key>CFBundleDisplayName</key>
    <string>WebCyclone</string>
    <key>CFBundleIdentifier</key>
    <string>dev.webcyclone.app</string>
    <key>CFBundleExecutable</key>
    <string>WebCyclone</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$version</string>
    <key>CFBundleVersion</key>
    <string>$version ($commit)</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>LSMinimumSystemVersion</key>
    <string>13.0</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.developer-tools</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSPrincipalClass</key>
    <string>NSApplication</string>
</dict>
</plist>
PLIST

/usr/bin/codesign --force --deep --sign - "$bundle" 2>&1

app=$destination/WebCyclone.app
if [ -e "$app" ]; then
    rm -rf "$app"
fi
cp -R "$bundle" "$app"
echo "installed $app: WebCyclone $version ($commit)"
