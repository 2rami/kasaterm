#!/bin/bash
# 집 컴퓨터에 관문 자리를 한 번 만든다. 그 컴퓨터 앞에서 사람이 `sudo bash setup.sh` 로 돌린다. 켜지는 것은 아직 없다.
# - 로그인할 수 없는 사용자 _kasagate 를 만들어, 이 맥에서 도는 다른 프로그램이 관문 자료를 읽지 못하게 가둔다.
# - 관문을 다루는 명령 하나(ctl)만 비밀번호 없이 부를 수 있게 한다. 다른 sudo 와, 설정·자료를 다시 여는 ctl unseal 은 비밀번호를 묻는다.
set -euo pipefail
[ "$(id -u)" = 0 ] || { echo "sudo bash setup.sh 로 돌려 주세요" >&2; exit 1; }
human=${SUDO_USER:?sudo 로 돌려 주세요}
here=$(cd "$(dirname "$0")" && pwd)
base=/usr/local/kasa-gateway state=/var/db/kasa-gateway who=_kasagate
for f in kasa-relay cloudflared age run.sh ctl page.kasa.gateway.plist page.kasa.gateway-tunnel.plist recipients.txt return.txt; do
  [ -s "$here/$f" ] || { echo "$f 가 없다" >&2; exit 1; }
done
if ! dscl . -read /Users/$who >/dev/null 2>&1; then
  id=400; while dscl . -list /Users UniqueID | awk '{print $2}' | grep -qx $id || dscl . -list /Groups PrimaryGroupID | awk '{print $2}' | grep -qx $id; do id=$((id+1)); done
  dscl . -create /Groups/$who; dscl . -create /Groups/$who PrimaryGroupID $id; dscl . -create /Groups/$who Password '*'
  dscl . -create /Users/$who; dscl . -create /Users/$who UniqueID $id; dscl . -create /Users/$who PrimaryGroupID $id
  dscl . -create /Users/$who UserShell /usr/bin/false; dscl . -create /Users/$who NFSHomeDirectory $state
  dscl . -create /Users/$who RealName "KASA Gateway"; dscl . -create /Users/$who Password '*'; dscl . -create /Users/$who IsHidden 1
fi
install -d -o root -g wheel -m 755 /usr/local $base $base/bin
install -d -o root -g $who -m 750 $base/etc
install -d -o $who -g $who -m 700 $state
install -d -o $who -g $who -m 750 /Library/Logs/kasa-gateway
for f in kasa-relay cloudflared age run.sh ctl; do install -o root -g wheel -m 755 "$here/$f" $base/bin/$f; done
# 놓은 뒤에 본다 — 놓기 전에 보면 그 사이 바꿔치기한 것이 들어올 수 있다.
codesign --verify --strict -R='identifier "page.kasa.gateway" and anchor apple generic and certificate leaf[subject.OU] = "L366799VND"' $base/bin/kasa-relay \
  || { rm $base/bin/kasa-relay; echo "관문 실행 파일의 서명이 맞지 않다" >&2; exit 1; }
xattr -c $base/bin/* 2>/dev/null || true
install -o root -g wheel -m 644 "$here/recipients.txt" $base/etc.recipients
install -o root -g wheel -m 644 "$here/return.txt" $base/etc.return
[ -f $state/relay.sqlite3 ] || touch $base/open
for f in page.kasa.gateway.plist page.kasa.gateway-tunnel.plist; do install -o root -g wheel -m 644 "$here/$f" /Library/LaunchDaemons/$f; plutil -lint -s /Library/LaunchDaemons/$f; done
# 자료가 오기 전에는 컴퓨터를 다시 켜도 뜨지 않게. ctl start 가 켤 때 푼다.
for job in page.kasa.gateway page.kasa.gateway-tunnel; do launchctl print system/$job >/dev/null 2>&1 || launchctl disable system/$job; done
rule=$(mktemp); printf '%s ALL=(root) NOPASSWD: %s\n%s ALL=(root) PASSWD: %s unseal\n' "$human" $base/bin/ctl "$human" $base/bin/ctl > "$rule"; visudo -cqf "$rule"
install -o root -g wheel -m 440 "$rule" /etc/sudoers.d/kasa-gateway; rm "$rule"
$base/bin/ctl status
echo "자리가 준비됐어요. 관문은 아직 켜지지 않았어요."
