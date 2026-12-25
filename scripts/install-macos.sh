#!/bin/sh
# Builds the release binary and installs WebCyclone.app for use on this machine.
#
#   scripts/install-macos.sh              into /Applications
#   scripts/install-macos.sh DIRECTORY    into another directory, e.g. ~/Applications
#
# The bundle is signed ad hoc and is not notarized. Its icon is made of crates/app/assets/app-icon.png. The
# license texts travel in it, in Contents/Resources: LICENSE, NOTICE, THIRD_PARTY_LICENSES.md and every list of
# licenses NOTICE names, at the paths NOTICE names them by (QA-3, docs/decisions/0018, 0117). A disk image for
# other people is made of this bundle by scripts/package-macos.sh.
#
# The executable of the bundle is the binary itself (UI-8, docs/decisions/0040). Started from Finder or the
# Dock without a directory, it shows the window without a project, with Open Project… and Recent Projects.
# The bundle says that it opens directories (public.folder, as an alternative to Finder, never the default
# one): `open -a WebCyclone <directory>`, a directory dropped on its icon in the Dock and "Open With" open a
# project in the application that runs, or start it with that project. From a terminal, as before:
#
#   open -a WebCyclone /path/to/project
#   /Applications/WebCyclone.app/Contents/MacOS/webcyclone-bin /path/to/project
#
# The binary keeps the name webcyclone-bin inside the bundle, so that the command above still works.
#
# For a check beside the installed application, another identifier and name (the system tells applications
# apart by the identifier):
#
#   WEBCYCLONE_BUNDLE_ID=dev.webcyclone.check WEBCYCLONE_BUNDLE_NAME=WebCycloneCheck \
#       scripts/install-macos.sh /some/directory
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

identifier=${WEBCYCLONE_BUNDLE_ID:-dev.webcyclone.app}
name=${WEBCYCLONE_BUNDLE_NAME:-WebCyclone}

staging=$(mktemp -d)
trap 'rm -rf "$staging"' EXIT
bundle=$staging/$name.app
mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources"
cp "$binary" "$bundle/Contents/MacOS/webcyclone-bin"
chmod 755 "$bundle/Contents/MacOS/webcyclone-bin"

# The icon: every size macOS asks for, made of the one picture of 1024 (crates/app/assets/README.md).
iconset=$staging/WebCyclone.iconset
mkdir "$iconset"
for size in 16 32 128 256 512; do
    /usr/bin/sips -z "$size" "$size" crates/app/assets/app-icon.png \
        --out "$iconset/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    /usr/bin/sips -z "$double" "$double" crates/app/assets/app-icon.png \
        --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
/usr/bin/iconutil --convert icns --output "$bundle/Contents/Resources/WebCyclone.icns" "$iconset"

# The license texts (QA-3): crates/app/tests/policy/licenses.rs compares this line with NOTICE.
licenses="LICENSE NOTICE THIRD_PARTY_LICENSES.md crates/plugin_typescript/module/THIRD_PARTY_LICENSES.md crates/plugin_host/engine/THIRD_PARTY_LICENSES.md"
for file in $licenses; do
    mkdir -p "$bundle/Contents/Resources/$(dirname "$file")"
    cp "$file" "$bundle/Contents/Resources/$file"
done

cat >"$bundle/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>$name</string>
    <key>CFBundleDisplayName</key>
    <string>$name</string>
    <key>CFBundleIdentifier</key>
    <string>$identifier</string>
    <key>CFBundleExecutable</key>
    <string>webcyclone-bin</string>
    <key>CFBundleIconFile</key>
    <string>WebCyclone</string>
    <key>CFBundleDocumentTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeName</key>
            <string>Folder</string>
            <key>CFBundleTypeRole</key>
            <string>Editor</string>
            <key>LSHandlerRank</key>
            <string>Alternate</string>
            <key>LSItemContentTypes</key>
            <array>
                <string>public.folder</string>
            </array>
        </dict>
        <dict>
            <key>CFBundleTypeName</key>
            <string>File</string>
            <key>CFBundleTypeRole</key>
            <string>Editor</string>
            <key>LSHandlerRank</key>
            <string>Alternate</string>
            <key>LSItemContentTypes</key>
            <array>
                <string>public.text</string>
                <string>public.source-code</string>
                <string>public.script</string>
                <string>public.data</string>
            </array>
        </dict>
    </array>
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

app=$destination/$name.app
if [ -e "$app" ]; then
    rm -rf "$app"
fi
cp -R "$bundle" "$app"
echo "installed $app: $name $version ($commit), $identifier"
