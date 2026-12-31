#!/bin/bash
# 관문을 서울에서 집 컴퓨터로 옮긴다. 사람이 때를 정한 뒤에만 돌린다. 운영하는 맥에서: move.sh check|go|back [--dry]
#
# 지킬 것: 관문 둘이 같은 자료로 동시에 켜져 있으면 안 된다(Claude·Codex 갱신 토큰이 어긋나 로그아웃된다). 그래서 서울을 끄고 못 뜨게 막은 뒤에
# 복사하고, 되돌릴 때는 옛 사본이 아니라 집에서 쓰던 자료를 가져간다. 빈 관문을 진짜 주소에 물리지 않는다(앱이 로그인을 버린다).
set -euo pipefail
home=${KASA_GATEWAY_HOME:?집 컴퓨터의 카사텀 기기 이름}
dns=${KASA_GATEWAY_DNS:?통로 뒤를 집·서울로 돌리는 명령(move·back·--apply 를 받는다)}
seoul=${KASANET_RELAY_SSH:-kasanet-relay}
origin=${KASA_GATEWAY_ORIGIN:-https://kasaterm.kasa.page}
# 북마크 보관소를 가져갈지(keep) 새 열쇠로 다시 시작할지(fresh). 되돌리기 어려워 기본값을 두지 않는다.
bookmarks=${KASA_GATEWAY_BOOKMARKS:-}
dry=0; [ "${2:-}" != --dry ] || dry=1
state=/var/lib/kasa-relay

say() { printf '%s %s\n' "$(date +%T)" "$*"; }
ctl() { if [ $dry = 1 ]; then say "[보기] 집: ctl $*"; else kasaterm-cli sh "$home" -- sudo -n /usr/local/kasa-gateway/bin/ctl "$@"; fi; }
there() { if [ $dry = 1 ]; then say "[보기] 서울: $1"; else ssh -o ConnectTimeout=10 "$seoul" "set -euo pipefail; $1"; fi; }
code() { curl -s -o /dev/null -m 5 -w '%{http_code}' "$1" || true; }
outside() { for _ in $(seq 1 60); do [ "$(code "$origin/relay/login-vault")" = 503 ] && [ "$(code "$origin/relay/health")" = 200 ] && return 0; sleep 2; done; return 1; }

# 켜 둔 채 할 수 있는 준비 — 설정과 돌아갈 열쇠, 잰 결과.
check() {
  kasaterm-cli sh "$home" -- sudo -n /usr/local/kasa-gateway/bin/ctl status
  kasaterm-cli sh "$home" -- "pmset -g | grep -E 'SleepDisabled|^ sleep'; pmset -g batt | head -1; df -h /System/Volumes/Data | tail -1"
  there "sudo -n sha256sum /usr/local/bin/kasa-relay | cut -c1-16; sudo -n du -sh --exclude=relay-install --exclude=login-vault --exclude=conversation-archives $state"
  # 돌아갈 열쇠가 설치할 때 놓은 것과 같은 짝인지.
  there "sudo -n age-keygen -y /etc/kasa-relay-return.key"; kasaterm-cli sh "$home" -- cat /usr/local/kasa-gateway/etc.return
  if [ $dry = 0 ]; then ssh "$seoul" 'sudo -n tar -c -C /etc/kasa-relay --exclude="*.bak-*" --exclude="oauth-domain-backup-*" .' | ctl settings; else ctl settings </dev/null; fi
}

go() {
  case "$bookmarks" in keep) skip= ;; fresh) skip='--exclude=./browser-sync' ;; *) echo "KASA_GATEWAY_BOOKMARKS=keep|fresh 를 정한다" >&2; exit 1 ;; esac
  say "서울 관문을 끈다"
  # 유닛 파일이 있어 mask 는 안 된다. 표식 파일이 있으면 재부팅해도 안 뜨게 한다.
  there 'printf "[Unit]\nConditionPathExists=!/etc/kasa-relay/moved\n" | sudo -n tee /etc/systemd/system/kasa-relay.service.d/moved.conf >/dev/null; sudo -n touch /etc/kasa-relay/moved; sudo -n systemctl daemon-reload; sudo -n systemctl stop kasa-relay; ! systemctl is-active --quiet kasa-relay'
  trap 'say "멈췄다 — 서울은 꺼진 채다. 집 관문이 켜지기 전이면: 서울에서 sudo rm /etc/kasa-relay/moved && sudo systemctl start kasa-relay, 통로는 $dns back --apply"' ERR
  # 통로를 새로 올리는 데 십몇 초가 든다. 서울이 이미 꺼졌으니 복사와 함께 돌린다.
  say "통로를 집으로 돌린다"; if [ $dry = 1 ]; then $dns move; turned=; else $dns move --apply & turned=$!; fi
  say "자료를 옮긴다"
  if [ $dry = 1 ]; then ctl import </dev/null
  else ssh "$seoul" "sudo -n tar -c -C $state --exclude=./login-vault --exclude=./conversation-archives --exclude=./relay-install $skip --exclude='*.relay-lock' ." | ctl import; fi
  ctl start </dev/null; ctl tunnel-on </dev/null
  if [ $dry = 0 ]; then wait "$turned"; outside && say "밖에서 답한다" || { say "밖에서 아직 안 답한다"; false; }; fi
  trap - ERR
  say "설치 폴더를 옮긴다"; if [ $dry = 0 ]; then ssh "$seoul" "sudo -n tar -c -C $state/relay-install ." | ctl add-installs; fi
  ctl seal </dev/null; ctl log 30 </dev/null
}

# 집에서 쓰던 자료를 서울로 가져가 켠다.
back() {
  say "집 관문을 끈다"; ctl stop </dev/null; ctl tunnel-off </dev/null
  if [ $dry = 0 ]; then
    kasaterm-cli sh "$home" -- sudo -n /usr/local/kasa-gateway/bin/ctl export | ssh "$seoul" "set -euo pipefail; t=\$(sudo -n mktemp -d $state.back.XXXXXX); sudo -n age -d -i /etc/kasa-relay-return.key | sudo -n tar -x -C \"\$t\"; sudo -n test -f \"\$t/relay.sqlite3\"
      for keep in login-vault conversation-archives; do [ -e \"\$t/\$keep\" ] || sudo -n cp -a $state/\$keep \"\$t/\" 2>/dev/null || true; done
      sudo -n chown -R kasa-relay:kasa-relay \"\$t\"; sudo -n chmod 700 \"\$t\"; sudo -n mv $state $state.before-\$(date +%Y%m%d-%H%M%S); sudo -n mv \"\$t\" $state
      sudo -n rm -f /etc/kasa-relay/moved; sudo -n systemctl start kasa-relay; sleep 2; systemctl is-active kasa-relay"
    $dns back --apply; outside && say "서울이 답한다"
  else say "[보기] 자료를 잠가 서울로(집은 다시 안 켜진다) → 서울 켜기"; $dns back; fi
}

case "${1:-}" in check|go|back) "$1" ;; *) sed -n 2,3p "$0"; exit 1 ;; esac
