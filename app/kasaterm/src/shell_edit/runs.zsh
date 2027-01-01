# 끝난 명령을 「끝난 코드 · 셸 번호 · 폴더 · 명령」 한 줄로 남긴다 — `kasa-git` `shell_history.rs` 가 읽어 지금 폴더에서
# 쳤던 것부터 추천한다.
[[ -o interactive && -n $_kasaterm_runs_file ]] || return
_kasaterm_runs_start() {
  _kasaterm_run_line=''
  local line=${1:-$2}
  # HISTFILE 이 없으면 기록을 끈 셸이고, 빈칸으로 시작한 줄과 HISTORY_IGNORE 는 남기지 말라는 뜻이다.
  [[ -z $HISTFILE || -z $line || $line == [[:space:]]* || $line$PWD == *[[:cntrl:]]* || ${#line} -gt 1000 ]] && return 0
  [[ -n $HISTORY_IGNORE && $line == ${~HISTORY_IGNORE} ]] && return 0
  _kasaterm_run_line=$line
  _kasaterm_run_dir=$PWD
}
_kasaterm_runs_end() {
  local -i code=$?
  [[ -n $_kasaterm_run_line && -w $_kasaterm_runs_file ]] &&
    print -r -- "$code"$'\t'"$$"$'\t'"$_kasaterm_run_dir"$'\t'"$_kasaterm_run_line" >> "$_kasaterm_runs_file"
  _kasaterm_run_line=''
  return 0
}
autoload -Uz add-zsh-hook && add-zsh-hook preexec _kasaterm_runs_start && add-zsh-hook precmd _kasaterm_runs_end
