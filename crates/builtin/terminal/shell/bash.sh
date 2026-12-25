# WebCyclone: the marks of commands of the terminal (docs/decisions/0190).
#
# bash reads this file in place of the .bashrc of the person (--init-file). A tab of the terminal is a login shell, which
# reads no such file: this one reads what a login shell does, and none of the files of the person is changed.

if [ -r /etc/profile ]; then
  . /etc/profile
fi
for __webcyclone_file in ~/.bash_profile ~/.bash_login ~/.profile; do
  if [ -r "$__webcyclone_file" ]; then
    . "$__webcyclone_file"
    break
  fi
done
unset __webcyclone_file

if [ -n "${WEBCYCLONE_SHELL-}" ]; then
  __webcyclone_waits=
  __webcyclone_last=

  # The text $1 as a field of a mark, in REPLY.
  __webcyclone_field() {
    REPLY=${1//\%/%25}
    REPLY=${REPLY//;/%3B}
    REPLY=${REPLY//,/%2C}
    REPLY=${REPLY//$'\n'/%0A}
    REPLY=${REPLY//$'\t'/%09}
    REPLY=${REPLY//[[:cntrl:]]/ }
  }

  # The first of the commands of the prompt, and the last one, which has the prompt as the others left it. They keep the
  # code of the command before them, which the prompt may show.
  __webcyclone_starts() {
    local code=$?
    __webcyclone_waits=
    printf '\033]133;A\007'
    return "$code"
  }

  __webcyclone_ends() {
    local code=$?
    case $PS1 in
      *'133;B'*) ;;
      *) PS1='\[\033]133;P\007\]'$PS1'\[\033]133;B\007\]' ;;
    esac
    __webcyclone_last=$(HISTTIMEFORMAT= builtin history 1)
    __webcyclone_waits=1
    return "$code"
  }

  # Before every command: the first one after the prompt is what the person typed.
  __webcyclone_debug() {
    [ -n "$__webcyclone_waits" ] && [ -z "${COMP_LINE-}" ] || return 0
    case $1 in __webcyclone_*) return 0 ;; esac
    __webcyclone_waits=
    local line REPLY
    line=$(HISTTIMEFORMAT= builtin history 1)
    if [ -n "$line" ] && [ "$line" != "$__webcyclone_last" ]; then
      line=${line#"${line%%[![:space:]]*}"}
      line=${line#*[[:space:]]}
      line=${line#"${line%%[![:space:]]*}"}
    else
      # The history does not have it.
      line=$1
    fi
    __webcyclone_field "${line:0:4096}"
    printf '\033]133;C;cmdline_url=%s\007' "$REPLY"
  }

  # Another trap of the person stays, and the commands have no borders then.
  if [ -z "$(trap -p DEBUG)" ]; then
    case $(declare -p PROMPT_COMMAND 2>/dev/null) in
      'declare -a'*) PROMPT_COMMAND=(__webcyclone_starts "${PROMPT_COMMAND[@]}" __webcyclone_ends) ;;
      *) PROMPT_COMMAND="__webcyclone_starts${PROMPT_COMMAND:+
$PROMPT_COMMAND}
__webcyclone_ends" ;;
    esac
    trap '__webcyclone_debug "$BASH_COMMAND"' DEBUG
  fi
fi
unset WEBCYCLONE_SHELL
