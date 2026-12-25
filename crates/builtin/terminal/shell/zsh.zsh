# WebCyclone: the marks of commands and the list of completions of the terminal (docs/decisions/0190).
#
# zsh reads this file in place of the .zshenv of the person: the terminal gives it the folder of this file as ZDOTDIR. The
# folder of the person is back before anything of theirs is read, and none of their files is changed.

if [[ -n ${WEBCYCLONE_ZDOTDIR-} ]]; then
  export ZDOTDIR=$WEBCYCLONE_ZDOTDIR
else
  unset ZDOTDIR
fi
unset WEBCYCLONE_ZDOTDIR
if [[ -r ${ZDOTDIR-$HOME}/.zshenv ]]; then
  builtin source ${ZDOTDIR-$HOME}/.zshenv
fi

if [[ -o interactive && -n ${WEBCYCLONE_SHELL-} ]]; then
  # What the terminal knows its own shell by: the programs that the shell runs do not get it.
  typeset -g __webcyclone_token=$WEBCYCLONE_SHELL
  typeset -g __webcyclone_word=
  typeset -ga __webcyclone_found

  # The text $1 as a field of a mark, in REPLY: no control character and none of the ones between the fields.
  __webcyclone_field() {
    emulate -L zsh
    setopt extended_glob
    local MATCH MBEGIN MEND
    REPLY=${${${1//\%/%25}//;/%3B}//,/%2C}
    REPLY=${REPLY//(#m)[[:cntrl:]]/%${(l:2::0:)$(([##16]#MATCH))}}
  }

  # The prompt with its marks: a prompt that is drawn again says so itself.
  __webcyclone_prompt() {
    local starts=$'%{\e]133;P\a%}' ends=$'%{\e]133;B\a\e]7747;'$__webcyclone_token$';B\a%}'
    [[ $PS1 == *$ends* ]] || PS1=$starts$PS1$ends
  }

  __webcyclone_precmd() {
    emulate -L zsh
    print -n '\e]133;A\a'
    if [[ ${precmd_functions[-1]} == __webcyclone_precmd ]]; then
      __webcyclone_prompt
      return
    fi
    # The hooks of the person that came after this one have the last word about the prompt: from the next time on this one
    # is the last, and the prompt of now gets its marks when it is drawn.
    precmd_functions=(${precmd_functions:#__webcyclone_precmd} __webcyclone_precmd)
    autoload -Uz add-zle-hook-widget && add-zle-hook-widget line-init __webcyclone_line
  }

  __webcyclone_line() {
    emulate -L zsh
    add-zle-hook-widget -d line-init __webcyclone_line
    __webcyclone_prompt
    zle reset-prompt
  }

  __webcyclone_preexec() {
    emulate -L zsh
    local REPLY
    __webcyclone_field ${1[1,4096]}
    print -rn -- $'\e]133;C;cmdline_url='$REPLY$'\a'
  }

  # The key that the terminal asks for the completions with: no keyboard has it. It is given to the keymaps when the files
  # of the person have been read.
  __webcyclone_keys() {
    emulate -L zsh
    precmd_functions=(${precmd_functions:#__webcyclone_keys})
    zmodload zsh/zle zsh/complete zsh/parameter 2>/dev/null || return
    zle -N __webcyclone-complete __webcyclone_complete
    zle -C __webcyclone-collect complete-word __webcyclone_collect
    local map
    for map in emacs viins vicmd; do
      bindkey -M $map '\e[7747~' __webcyclone-complete
    done
  }

  # Stands in the place of compadd while the completions are collected: the word that the line would get for each match,
  # its kind and what the shell says of it.
  __webcyclone_compadd() {
    local -A __own __before __hidden __after __described __in
    local -a __file __hits __titles __
    zparseopts -a __ -E P:=__before p:=__hidden S:=__after d:=__described W:=__in f=__file \
      O:=__own A:=__own D:=__own a k l q e Q n U C 1 2 o:: \
      i: s: I: J: V: x: X: r: R: F: M+: E:
    if (( $#__own )); then
      builtin compadd "$@"
      return
    fi
    (( $#__described )) && __titles=("${(@P)${(v)__described}}")
    builtin compadd -A __hits -D __titles "$@"
    local __at __title __kind __end __text REPLY
    local __start=$IPREFIX${(v)__before}${(v)__hidden} __folder=${(v)__in}
    [[ -n $__folder ]] || __folder=${(v)__hidden}
    for (( __at = 1; __at <= $#__hits && $#__webcyclone_found < 500; __at++ )); do
      __kind=w __end= __text=$__hits[__at]
      if (( $#__file )); then
        __kind=f
        [[ -d ${(Q)~__folder}${(Q)__text} ]] && __kind=d __end=/
      elif [[ $curcontext == *:-command-:* ]]; then
        __kind=c
      elif [[ ${(v)__after} == '=' ]]; then
        __end='='
      fi
      __title=${${__titles[__at]}#$__text}
      __title=${${__title##[[:space:]]#}#-- }
      __webcyclone_field $__start$__text$__end
      __text=$REPLY
      __webcyclone_field ${__title[1,200]}
      __webcyclone_found+=($__kind,$__text,$REPLY)
    done
    builtin compadd "$@"
  }

  # Runs the completion of the person, which puts nothing into the line and shows nothing.
  __webcyclone_collect() {
    setopt local_options extended_glob
    functions[compadd]=$functions[__webcyclone_compadd]
    {
      _main_complete
    } always {
      unfunction compadd
      compstate[insert]= compstate[list]=
      __webcyclone_word=$IPREFIX$PREFIX
    }
  }

  # The answer: the line before the cursor, the word that is completed, the matches of the shell and, with the kind `h`,
  # the last commands that begin as the line does. An empty line has only these, and the command mode of vi, where a word
  # is not typed, nothing.
  __webcyclone_complete() {
    __webcyclone_found=() __webcyclone_word=
    if [[ -n ${LBUFFER//[[:space:]]/} && $KEYMAP != vicmd ]]; then
      (( $+functions[_main_complete] )) || { autoload -Uz compinit && compinit -D -u }
      zle __webcyclone-collect 2>/dev/null
    fi
    emulate -L zsh
    local REPLY line word past
    local -a lines
    local -i event
    if [[ $KEYMAP != vicmd ]]; then
      for (( event = HISTCMD - 1; event > 0 && event > HISTCMD - 2000 && $#lines < 10; event-- )); do
        past=$history[$event]
        [[ $past == "$LBUFFER"* && $past != "$LBUFFER" && $past != *$'\n'* ]] || continue
        (( $lines[(Ie)$past] )) || lines+=("$past")
      done
    fi
    for past in "$lines[@]"; do
      __webcyclone_field $past
      __webcyclone_found+=(h,$REPLY,)
    done
    __webcyclone_field $__webcyclone_word
    word=$REPLY
    __webcyclone_field $LBUFFER
    line=$REPLY
    print -rn -- $'\e]7747;'$__webcyclone_token';C;'$line';'$word';'${(j:;:)__webcyclone_found}$'\a' >$TTY
  }

  precmd_functions=(__webcyclone_keys __webcyclone_precmd $precmd_functions)
  preexec_functions+=(__webcyclone_preexec)
fi
unset WEBCYCLONE_SHELL
