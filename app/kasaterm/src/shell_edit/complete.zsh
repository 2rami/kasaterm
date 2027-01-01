# Tab 완성 목록. 앱이 Tab 대신 `\e[9002~<번호>\e[201~`(이어 치는 동안 다시 물을 때는 `<번호>;list`)를 보내면 zsh 의 완성을 그대로 돌리되, 후보를 화면에 찍지 않고
# 앱에 넘긴다. 고른 것은 `\e[9003~<후보 번호>;<그 뒤로 더 친 글 hex>\e[201~` 로 돌아오고, 그 후보를 만든 compadd 를 같은
# 인자로 다시 불러 넣는다. 그래서 따옴표·끝의 빈칸·폴더의 `/` 가 zsh 가 넣던 것과 같다.
[[ -o interactive && -o zle ]] || return
(( $+functions[_main_complete] )) || return
(( $+functions[_kasaterm_complete] )) && return
zmodload zsh/zutil 2>/dev/null || return
typeset -g KASATERM_COMPLETE_MAX=600

_kasaterm_complete_compadd() {
  local -a _kt_args=("$@")
  local -i _kt_at=${_kt_args[(ie)-o]}
  # `-o nosort` 처럼 띄어 쓴 값은 zparseopts 가 후보로 읽는다.
  if (( _kt_at < $# )) && [[ ${_kt_args[_kt_at+1]} == (match|nosort|numeric|reverse)(|,*) ]]; then
    _kt_args[_kt_at,_kt_at+1]="-o${_kt_args[_kt_at+1]}"
  fi
  local -A _kt_shown _kt_hidden _kt_names_of _kt_dir
  local -a _kt_keep _kt_store _kt_file _kt_order _kt_drop
  () {
    zparseopts -a _kt_keep P:=_kt_shown p:=_kt_hidden d:=_kt_names_of W:=_kt_dir O:=_kt_store A:=_kt_store D:=_kt_store \
      f=_kt_file V:=_kt_order o::=_kt_order i: S: s: I: r: R: F: M+: q e Q n U C \
      J:=_kt_drop X+:=_kt_drop x:=_kt_drop E:=_kt_drop a=_kt_drop l=_kt_drop k=_kt_drop 1=_kt_drop 2=_kt_drop
  } "${_kt_args[@]}"
  if (( $#_kt_store )); then builtin compadd "$@"; return; fi
  local -a _kt_words _kt_names
  (( $#_kt_names_of )) && _kt_names=("${(@P)${(v)_kt_names_of}}")
  builtin compadd -A _kt_words -D _kt_names "$@"
  local -i _kt_ret=$? _kt_i
  (( $#_kt_words )) || return $_kt_ret
  _kt_keep+=("${(@kv)_kt_shown}" "${(@kv)_kt_hidden}" "${(@kv)_kt_dir}" $_kt_file)
  _kt_keep=("$PREFIX" "$SUFFIX" "$IPREFIX" "$ISUFFIX" "${_kt_keep[@]}")
  _kasaterm_complete_ctx+=("${(j: :)${(@qq)_kt_keep}}")
  local _kt_word _kt_name _kt_about _kt_kind _kt_root='' _kt_part=$PREFIX
  if (( $#_kt_file )); then
    _kt_part=${PREFIX##*/}
    _kt_root=${(Q)${(v)_kt_dir}}
    _kt_root=${~_kt_root}
  fi
  local _kt_sorted=s
  [[ -n ${_kt_order[(r)(-V*|*nosort*)]} ]] && _kt_sorted=
  for (( _kt_i=1; _kt_i<=$#_kt_words; ++_kt_i )); do
    _kt_word=${_kt_words[_kt_i]} _kt_name=${_kt_names[_kt_i]} _kt_about='' _kt_kind=''
    [[ -z $_kt_word || -n ${_kasaterm_complete_seen[$_kt_word]} ]] && continue
    _kasaterm_complete_seen[$_kt_word]=1
    [[ $_kt_name == *' -- '* ]] && _kt_about=${_kt_name#* -- }
    if (( $#_kt_file )); then
      _kt_kind=f
      [[ -d $_kt_root${(Q)_kt_word} ]] && _kt_kind=d
    fi
    _kasaterm_complete_hits+=("$_kt_word")
    _kasaterm_complete_of+=($#_kasaterm_complete_ctx)
    (( $#_kasaterm_complete_hits <= KASATERM_COMPLETE_MAX )) && _kasaterm_complete_rows+=(
      "$#_kasaterm_complete_hits"$'\x1f'"${(Q)_kt_part}"$'\x1f'"$_kt_kind"$'\x1f'"$_kt_sorted"$'\x1f'"${(v)_kt_shown}${(Q)_kt_word}"$'\x1f'"$_kt_about"
    )
  done
  # 완성 함수들은 후보 수가 늘었는지로 찾았는지를 가린다 — 서로 다른 가짜 후보 하나를 센다.
  builtin compadd -U -- "$#_kasaterm_complete_ctx"
  return 0
}

_kasaterm_complete_gather() {
  functions[compadd]=$functions[_kasaterm_complete_compadd]
  { COLUMNS=500 _main_complete "$@" } always { unfunction compadd }
  compstate[insert]=''
  compstate[list]=''
}

_kasaterm_complete_apply() {
  local -a saved=("${(@Q)${(z)${_kasaterm_complete_ctx[_kasaterm_complete_of[_kasaterm_complete_choice]]}}}")
  PREFIX=$saved[1] SUFFIX=$saved[2] IPREFIX=$saved[3] ISUFFIX=$saved[4]
  builtin compadd "${(@)saved[5,-1]}" -Q -- "${_kasaterm_complete_hits[_kasaterm_complete_choice]}"
  compstate[list]=''
  compstate[insert]=1
  [[ $RBUFFER == ' '* ]] || compstate[insert]+=' '
}

_kasaterm_complete_send() {
  local encoded
  _kasaterm_complete_rows=("$_kasaterm_complete_base" "${(@)_kasaterm_complete_rows}")
  encoded=$(print -rn -- "${(pj:\x1e:)${(@)_kasaterm_complete_rows}}" | command base64)
  printf '\e]777;kasaterm;complete;%s;%d;%s\a' "$1" "$#_kasaterm_complete_hits" "${encoded//$'\n'/}"
}

_kasaterm_complete() {
  local ticket
  zle .bracketed-paste ticket || return 0
  [[ $ticket == <->(|';list') ]] || return 0
  local tab=${${(z)"$(bindkey -M "$KEYMAP" '^I')"}[2]} word=${LBUFFER##*[[:space:]]}
  # 사람이 Tab 에 걸어 둔 것(fzf 등)과 풀어 쓸 글(별표·변수·지난 명령)은 zsh 가 하던 대로 둔다.
  if [[ $tab != (expand-or-complete|complete-word|menu-complete|menu-expand-or-complete|expand-or-complete-prefix) ||
        -z ${LBUFFER//[[:space:]]/} || $RBUFFER == [^[:space:]]* || $CONTEXT != start || $word == *[\*\?\[\$\`\!]* ]]; then
    zle "$tab"
    return
  fi
  typeset -ga _kasaterm_complete_hits=() _kasaterm_complete_of=() _kasaterm_complete_ctx=() _kasaterm_complete_rows=()
  typeset -gA _kasaterm_complete_seen=()
  typeset -g _kasaterm_complete_base=$LBUFFER
  typeset -gi _kasaterm_complete_choice=1
  zle _kasaterm-complete-gather
  if (( $#_kasaterm_complete_hits == 1 )) && [[ $ticket != *list ]]; then
    zle _kasaterm-complete-apply
    _kasaterm_complete_rows=()
    _kasaterm_complete_hits=()
  fi
  _kasaterm_complete_send "${ticket%;list}"
}

_kasaterm_complete_pick() {
  local packet
  zle .bracketed-paste packet || return 0
  local pick=${packet%%;*}
  [[ $packet == *';'* && $pick == <1-> ]] && (( pick <= $#_kasaterm_complete_hits )) || return 0
  _kasaterm_editor_unhex "${packet#*;}" || return 0
  # 화면이 한 박자 늦을 수 있다 — 목록을 받은 뒤의 글이 앱이 본 것과 다르면 아무것도 바꾸지 않는다.
  [[ $LBUFFER == "$_kasaterm_complete_base$REPLY" ]] || return 0
  LBUFFER=$_kasaterm_complete_base
  _kasaterm_complete_choice=$pick
  zle _kasaterm-complete-apply
  _kasaterm_complete_hits=()
}

zle -C _kasaterm-complete-gather complete-word _kasaterm_complete_gather
zle -C _kasaterm-complete-apply complete-word _kasaterm_complete_apply
# 편집 표식과 같은 때 알린다 — 앱이 다시 켜져도 살아 있는 셸이 목록을 줄 줄 안다는 것을 다음 그리기에서 안다.
_kasaterm_complete_ready() { printf '\e]777;kasaterm;complete;ready\a' }
autoload -Uz add-zle-hook-widget
add-zle-hook-widget line-init _kasaterm_complete_ready
add-zle-hook-widget line-pre-redraw _kasaterm_complete_ready

zle -N _kasaterm-complete _kasaterm_complete
zle -N _kasaterm-complete-pick _kasaterm_complete_pick
() {
  local map
  for map in emacs viins; do
    bindkey -M "$map" $'\e[9002~' _kasaterm-complete
    bindkey -M "$map" $'\e[9003~' _kasaterm-complete-pick
  done
}
