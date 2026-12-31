#!/bin/bash
# 집 컴퓨터 관문의 잠근 사본을 매일 다른 맥으로 가져온다. 백업하는 맥에서 돈다 — 관문 쪽에서 지난 사본을 지울 수 없게.
# 잠그는 일은 ctl snapshot 이 그 컴퓨터에서 한다. 이 맥에도 오가는 길에도 푼 자료는 없다.
set -euo pipefail
umask 077
home=${KASA_GATEWAY_HOME:-개인맥북}
cli=${KASATERM_CLI:-$HOME/Applications/kasaterm.app/Contents/MacOS/kasaterm-cli}
# launchd 에는 카사텀 칸의 환경이 없다. 못 붙으면 kasaterm-cli 가 명부의 ssh 주소로 돌린다.
export KASATERM_SOCKET_PATH=${KASATERM_SOCKET_PATH:-$HOME/.config/kasaterm/sessions/pty-holder-app.sock}
dir=${KASA_RELAY_BACKUP_DIR:-$HOME/.local/share/kasa-relay-backups}
mkdir -p -m 700 "$dir"; cd "$dir"
[ -O . ] && [ "$(/usr/bin/stat -f %Lp .)" = 700 ] || { echo "백업 폴더는 내 것이고 0700 이어야 한다" >&2; exit 1; }
tmp=$(mktemp "$PWD/.gateway-snapshot.XXXXXX"); trap 'rm -f "${tmp:?}"' EXIT
# 노트북은 놓친 일을 깨어나자마자 돌린다 — 네트워크가 돌아올 때까지 몇 번 더 해 본다.
n=1; until "$cli" sh "$home" -- sudo -n /usr/local/kasa-gateway/bin/ctl snapshot > "$tmp"; do [ $((n++)) -lt 5 ] || { echo "백업을 못 가져왔다" >&2; exit 1; }; sleep 60; done
[ "$(head -n 1 "$tmp")" = age-encryption.org/v1 ] && [ "$(wc -c < "$tmp")" -gt 100000 ] || { echo "잠근 사본이 아니다" >&2; exit 1; }
out="$PWD/gateway-$(date -u +%Y%m%dT%H%M%SZ).tar.age"; ln "$tmp" "$out"
find "$PWD" -maxdepth 1 -type f \( -name 'gateway-????????T??????Z.tar.age' -o -name 'relay-????????T??????Z.sqlite3.age' -o -name 'pre-sqlite-??????.tar.gz.age' \) -mtime +29 -delete
echo "백업 $out"
