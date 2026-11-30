#!/bin/sh
# Runs a command with a configuration of git of its own, for git and for gix alike: no system configuration,
# a global one of the probe, a home of the probe. Nothing of the owner's configuration reaches the probe.
#
#   sh scripts/isolated.sh <home dir> <command…>
set -eu
home=$1
shift
mkdir -p "$home"
home=$(cd "$home" && pwd -P)
cat > "$home/.gitconfig" <<'CONFIG'
[user]
	name = Probe
	email = probe@example.com
[init]
	defaultBranch = main
[commit]
	gpgsign = false
[tag]
	gpgsign = false
[advice]
	detachedHead = false
CONFIG
export HOME="$home"
export XDG_CONFIG_HOME="$home/.config"
export GIT_CONFIG_NOSYSTEM=1
export GIT_CONFIG_GLOBAL="$home/.gitconfig"
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_OBJECT_DIRECTORY GIT_COMMON_DIR
exec "$@"
