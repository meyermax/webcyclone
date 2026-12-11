#!/bin/sh
# Downloads a release of WebCyclone from GitHub and installs WebCyclone.app: macOS on Apple Silicon.
#
#   curl -fsSL https://raw.githubusercontent.com/meyermax/webcyclone/main/scripts/get-macos.sh | sh
#   curl -fsSL … | sh -s -- DIRECTORY     into another directory
#
# Without a directory it installs into /Applications, or into ~/Applications when /Applications cannot be
# written. It asks for no administrator rights. What it reads from the environment:
#
#   WEBCYCLONE_VERSION=v0.1.0    that release; without it the newest one
#   WEBCYCLONE_IMAGE=FILE        a disk image that is on this machine already: nothing is downloaded
#   WEBCYCLONE_SHA256=…          the SHA-256 the image of WEBCYCLONE_IMAGE must have
#
# A downloaded image is compared with the SHA-256 GitHub names for the file of the release; an image that
# differs, or a release without that number, is not installed. The number comes from the same place as the
# file: it tells a broken download, not a release somebody replaced.
#
# The application is signed ad hoc and is not notarized (docs/decisions/0117, 0121). A file that curl
# downloads carries no mark of a download, so macOS opens the application installed by this script without
# the question it asks about one downloaded with a browser. The script switches nothing of the system off
# and takes no mark off any file.
#
# A WebCyclone that is installed in the directory is replaced; one that runs from there is not: the script
# says to quit it. Anything else named WebCyclone.app is left alone. The same checks without the network:
# crates/app/tests/policy/get_macos.rs.
set -eu

repository=meyermax/webcyclone
identifier=dev.webcyclone.app

say() {
    echo "get-macos.sh: $*" >&2
}

identifier_of() {
    /usr/libexec/PlistBuddy -c 'Print :CFBundleIdentifier' "$1/Contents/Info.plist" 2>/dev/null || true
}

# The whole script is one function called by its last line: a download of the script that broke off in the
# middle runs nothing.
main() {
    if [ "$(/usr/bin/uname -s)" != Darwin ]; then
        say "this script installs the application for macOS; this system is $(/usr/bin/uname -s)"
        exit 2
    fi
    # Asked of the machine, not of the shell: a shell under Rosetta says x86_64.
    if [ "$(/usr/sbin/sysctl -n hw.optional.arm64 2>/dev/null || true)" != 1 ]; then
        say "the releases are built for Apple Silicon only; this Mac has an Intel processor"
        exit 2
    fi

    if [ $# -ge 1 ]; then
        destination=$1
        if [ ! -d "$destination" ]; then
            say "there is no directory $destination"
            exit 2
        fi
    elif [ -w /Applications ]; then
        destination=/Applications
    else
        destination=$HOME/Applications
        /bin/mkdir -p "$destination"
    fi
    if [ ! -w "$destination" ]; then
        say "the directory $destination cannot be written"
        exit 2
    fi
    app=$destination/WebCyclone.app

    if [ -e "$app" ] || [ -L "$app" ]; then
        if [ -L "$app" ] || [ "$(identifier_of "$app")" != "$identifier" ]; then
            say "$app is not WebCyclone: it is left alone, nothing is installed"
            exit 1
        fi
        if /usr/bin/pgrep -f "$app/Contents/MacOS/" >/dev/null 2>&1; then
            say "WebCyclone runs from $app: quit it and run this again"
            exit 1
        fi
    fi

    work=$(/usr/bin/mktemp -d)
    mount=$work/mount
    mounted=no
    staged=
    # Whatever happens, the image is not left mounted and nothing half copied stays in the directory.
    trap '
        [ "$mounted" = yes ] && /usr/bin/hdiutil detach -quiet "$mount" >/dev/null 2>&1
        [ -n "$staged" ] && /bin/rm -rf "$staged"
        /bin/rm -rf "$work"
    ' EXIT
    trap 'exit 130' INT TERM HUP

    if [ -n "${WEBCYCLONE_IMAGE:-}" ]; then
        image=$WEBCYCLONE_IMAGE
        expected=${WEBCYCLONE_SHA256:-}
        if [ ! -f "$image" ]; then
            say "there is no file $image"
            exit 2
        fi
    else
        case ${WEBCYCLONE_VERSION:-} in
            '') release=latest ;;
            *[!A-Za-z0-9._-]*)
                say "WEBCYCLONE_VERSION is the name of a release, such as v0.1.0"
                exit 2
                ;;
            *) release=tags/$WEBCYCLONE_VERSION ;;
        esac
        description=$work/release.json
        if ! fetch "https://api.github.com/repos/$repository/releases/$release" "$description" 1048576; then
            say "GitHub does not tell about the release ${WEBCYCLONE_VERSION:-(the newest)} of $repository"
            exit 1
        fi
        # The file of this architecture among the files of the release, and the SHA-256 GitHub names for it.
        url=
        expected=
        number=0
        while name=$(/usr/bin/plutil -extract "assets.$number.name" raw -o - "$description" 2>/dev/null); do
            case $name in
                WebCyclone-*-macos-arm64.dmg)
                    url=$(/usr/bin/plutil -extract "assets.$number.browser_download_url" raw -o - "$description")
                    digest=$(/usr/bin/plutil -extract "assets.$number.digest" raw -o - "$description" 2>/dev/null || true)
                    case $digest in
                        sha256:*) expected=${digest#sha256:} ;;
                    esac
                    break
                    ;;
            esac
            number=$((number + 1))
        done
        tag=$(/usr/bin/plutil -extract tag_name raw -o - "$description" 2>/dev/null || true)
        case $url in
            "https://github.com/$repository/releases/download/"*) ;;
            *)
                say "the release $tag has no disk image for Apple Silicon"
                exit 1
                ;;
        esac
        if [ -z "$expected" ]; then
            say "GitHub names no SHA-256 for the image of the release $tag: it is not installed"
            exit 1
        fi
        image=$work/WebCyclone.dmg
        say "downloading WebCyclone $tag"
        if ! fetch "$url" "$image" 1073741824; then
            say "the download of $url failed"
            exit 1
        fi
    fi

    if [ -n "$expected" ]; then
        actual=$(/usr/bin/shasum -a 256 "$image" | /usr/bin/awk '{print $1}')
        if [ "$actual" != "$expected" ]; then
            say "the image is not the one of the release: its SHA-256 is $actual, not $expected; it is not installed"
            exit 1
        fi
    fi

    /bin/mkdir "$mount"
    if ! /usr/bin/hdiutil attach -quiet -nobrowse -readonly -mountpoint "$mount" "$image" >/dev/null; then
        say "the disk image cannot be opened"
        exit 1
    fi
    mounted=yes
    source=$mount/WebCyclone.app
    if [ "$(identifier_of "$source")" != "$identifier" ]; then
        say "the disk image holds no WebCyclone.app: nothing is installed"
        exit 1
    fi
    version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$source/Contents/Info.plist" 2>/dev/null || echo '?')

    # Copied beside its place first: the application that was there is replaced only by a whole one.
    staged=$destination/.WebCyclone.app.$$
    /usr/bin/ditto "$source" "$staged"
    if [ -e "$app" ]; then
        /bin/rm -rf "$app"
    fi
    /bin/mv "$staged" "$app"
    staged=

    echo "installed $app: WebCyclone $version"
    echo "open it from the Applications of Finder, or: open -a \"$app\""
}

# https only, also after a redirect; no more than the bytes named; the progress when a person watches.
fetch() {
    if [ -t 2 ] && [ "$3" -gt 1048576 ]; then
        progress=--progress-bar
    else
        progress=--silent
    fi
    /usr/bin/curl --proto '=https' --proto-redir '=https' --tlsv1.2 --fail --location --show-error \
        "$progress" --connect-timeout 30 --max-filesize "$3" \
        --header 'Accept: application/vnd.github+json' --output "$2" "$1"
}

main "$@"
