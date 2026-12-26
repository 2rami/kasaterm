#!/usr/bin/env bash
# 관문(kasa-relay)을 서울 서버(네이버 클라우드, 국내 중계와 같은 기계)에서 돌린다 — 이 맥에서 ssh 로. docs/seoul-gateway.md.
#
#   gateway.sh build      kasa-relay 를 리눅스(x86_64)용으로 굽는다 — 도커 rust 이미지 안 교차 컴파일, 결과는 ./out/kasa-relay.
#                         서버(1GB)에서 직접 굽지 않는다(관문과 의존 크레이트를 함께 구우면 메모리가 모자란다).
#   gateway.sh install <kasa-relay 리눅스 바이너리> <caddy 리눅스 바이너리>
#                         nginx(443 SNI)·Caddy(TLS)·관문 systemd 를 올린다. 관문은 아직 안 켠다.
#   gateway.sh env        미니 launchd plist 의 관문 환경을 /etc/kasa-relay/env 로 옮긴다(값은 화면·로그에 안 나온다).
#   gateway.sh state      미니 관문 상태(계정·기기·봉인 저장소·설치 버전)를 서울로 복사한다. 관문이 꺼진 채로 부른다.
#   gateway.sh sync-install   미니 relay-install/ 만 서울로 — 폰 새 버전을 올린 뒤(latest·관리 화면이 서울에서 그것을 본다).
#   gateway.sh upgrade <kasa-relay 리눅스 바이너리>   관문만 갈아 끼우고 다시 켠다(업링크가 몇 초 끊겼다 다시 붙는다).
#   gateway.sh edge       Caddyfile·sites·nginx 설정만 올리고 Caddy 를 다시 켠다(admin off 라 재시작 — 관문 연결이 몇 초 끊긴다).
#   gateway.sh allow <이름>…   역터널 웹 주소의 인증서 발급을 허가한다(재시작 없음). DNS 를 이 서버로 돌리는 그때 부른다.
#   gateway.sh status
#
# 서울 서버는 ssh 별칭 `kasanet-relay`, 미니는 `nacho-neko`(KASANET_RELAY_SSH·KASA_MINI_SSH 로 바꾼다).
set -euo pipefail

SEOUL="${KASANET_RELAY_SSH:-kasanet-relay}"
MINI="${KASA_MINI_SSH:-nacho-neko}"
HERE="$(cd "$(dirname "$0")" && pwd)"
STATE=/var/lib/kasa-relay
MINI_CFG='$HOME/.config/kasaterm'
# 관문이 --state 옆에서 읽고 쓰는 것 전부. mobile-users.json·relay.json·relay-token 은 데스크톱 쪽이라 뺀다.
STATE_ITEMS="relay-state.json relay-accounts.json relay-oauth-identities.json relay-profiles.json relay-avatars relay-usage.json account-sync conversation-archives shared-rooms workspace-assistant connections relay-install login-vault browser-sync"

seoul() { ssh -o BatchMode=yes "$SEOUL" "$@"; }
mini() { ssh -o BatchMode=yes "$MINI" "$@"; }

fix_owner() {
  # 봉인 저장소·account-sync 는 소유자·0700/0600 이 아니면 열기를 거부한다.
  seoul "sudo chown -R kasa-relay:kasa-relay $STATE && sudo find $STATE -type d -exec chmod 700 {} + && sudo find $STATE -type f -exec chmod 600 {} +"
}

case "${1:-}" in
  build)
    repo="$(cd "$HERE/../.." && pwd)"
    mkdir -p "$HERE/out"
    # 맥 폴더를 target 으로 쓰면 rlib 를 못 찾는 깨짐이 났다 — target·레지스트리는 도커 볼륨에 둔다.
    docker run --rm -v "$repo:/src:ro" -v kasa-gateway-target:/target -v kasa-gateway-cargo:/usr/local/cargo/registry \
      -v "$HERE/out:/out" -w /src -e CARGO_TARGET_DIR=/target \
      -e CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=x86_64-linux-gnu-gcc \
      -e CC_x86_64_unknown_linux_gnu=x86_64-linux-gnu-gcc -e AR_x86_64_unknown_linux_gnu=x86_64-linux-gnu-ar \
      rust:1.95-bookworm bash -c 'apt-get update -qq >/dev/null && apt-get install -y -qq gcc-x86-64-linux-gnu libc6-dev-amd64-cross >/dev/null &&
        rustup target add x86_64-unknown-linux-gnu >/dev/null 2>&1 &&
        cargo build --release -p kasa-gateway --bin kasa-relay --target x86_64-unknown-linux-gnu &&
        cp /target/x86_64-unknown-linux-gnu/release/kasa-relay /out/'
    ls -la "$HERE/out/kasa-relay"
    ;;
  upgrade)
    relay_bin="${2:?kasa-relay 리눅스 바이너리 경로}"
    scp -q "$relay_bin" "$SEOUL:/tmp/kasa-relay.new"
    scp -q "$HERE/kasa-relay.service" "$SEOUL:/tmp/kasa-relay.service"
    # 바이너리와 서비스 파일을 같이 올린다 — 서비스 파일의 env·쓰기 자리(계정 기기 중계 허용 파일)가 새 버전과 짝이다.
    seoul 'set -e
      bak=/usr/local/bin/kasa-relay.bak-$(date +%Y%m%d-%H%M%S)
      sudo cp -a /usr/local/bin/kasa-relay "$bak" && echo "백업 $bak"
      sudo install -d -m 0755 -o kasa-relay -g kasa-relay /var/lib/kasanet-accounts
      sudo install -m 0755 /tmp/kasa-relay.new /usr/local/bin/kasa-relay
      sudo install -m 0644 /tmp/kasa-relay.service /etc/systemd/system/kasa-relay.service
      rm -f /tmp/kasa-relay.new /tmp/kasa-relay.service
      sudo systemctl daemon-reload
      sudo systemctl restart kasa-relay && sleep 2 && systemctl is-active kasa-relay'
    ;;
  install)
    relay_bin="${2:?kasa-relay 리눅스 바이너리 경로}"
    caddy_bin="${3:?caddy 리눅스 바이너리 경로}"
    contact="${KASA_EDGE_CONTACT:-$(git -C "$HERE" config user.email)}"
    scp -q "$relay_bin" "$SEOUL:/tmp/kasa-relay"
    scp -q "$caddy_bin" "$SEOUL:/tmp/caddy"
    COPYFILE_DISABLE=1 tar -C "$HERE" -cf - nginx-sni.conf Caddyfile sites kasa-edge.service kasa-relay.service | seoul 'rm -rf /tmp/kasa-gw && mkdir /tmp/kasa-gw && tar -C /tmp/kasa-gw -xf -'
    seoul "set -e
      id -u kasa-relay >/dev/null 2>&1 || sudo useradd --system --home $STATE --shell /usr/sbin/nologin kasa-relay
      id -u kasa-edge >/dev/null 2>&1 || sudo useradd --system --home /var/lib/kasa-edge --shell /usr/sbin/nologin kasa-edge
      sudo install -d -m 0700 -o kasa-relay -g kasa-relay $STATE
      sudo install -d -m 0700 -o kasa-edge -g kasa-edge /var/lib/kasa-edge
      sudo install -d -m 0750 -o root -g kasa-relay /etc/kasa-relay
      sudo install -d -m 0755 /etc/kasa-edge /etc/kasa-edge/sites /etc/nginx/stream.d /opt/kasa-relay/jev
      sudo install -m 0755 /tmp/kasa-relay /usr/local/bin/kasa-relay
      sudo install -m 0755 /tmp/caddy /usr/local/bin/caddy
      sudo install -m 0644 /tmp/kasa-gw/nginx-sni.conf /etc/nginx/stream.d/kasa-sni.conf
      grep -q '^include /etc/nginx/stream.d/' /etc/nginx/nginx.conf || echo 'include /etc/nginx/stream.d/*.conf;' | sudo tee -a /etc/nginx/nginx.conf >/dev/null
      sudo install -m 0644 /tmp/kasa-gw/Caddyfile /etc/kasa-edge/Caddyfile
      for f in /tmp/kasa-gw/sites/*.caddy; do sudo install -m 0644 \$f /etc/kasa-edge/sites/; done
      echo 'KASA_EDGE_CONTACT=$contact' | sudo tee /etc/kasa-edge/env >/dev/null
      sudo install -m 0644 /tmp/kasa-gw/kasa-edge.service /tmp/kasa-gw/kasa-relay.service /etc/systemd/system/
      rm -rf /tmp/kasa-gw /tmp/kasa-relay /tmp/caddy
      sudo systemctl daemon-reload
      sudo nginx -t -q
      sudo systemctl enable --now nginx kasa-edge >/dev/null 2>&1
      sudo systemctl reload nginx
      sudo systemctl restart kasa-edge
      systemctl is-active nginx kasa-edge"
    ;;
  env)
    # 서명기는 macOS 키체인이라 서울에선 안 쓴다(설치 링크 등록은 미니 관문이 그대로 맡는다). Jev·피드백은 경로만 바꾼다.
    mini 'python3 - <<EOF
import json, os, plistlib
env = plistlib.load(open(os.path.expanduser("~/Library/LaunchAgents/com.geono.kasa-relay.plist"), "rb"))["EnvironmentVariables"]
drop = {"HOME", "PATH", "KASA_INSTALL_SIGNER", "KASA_INSTALL_DAILY_CAP"}
paths = {"KASA_JEV_NODE": "/usr/bin/node", "KASA_JEV_CLIENT": "/opt/kasa-relay/jev/client.mjs",
         "KASATERM_FEEDBACK_ENV_FILE": "/etc/kasa-relay/feedback.env"}
for k, v in sorted(env.items()):
    if k in drop:
        continue
    v = paths.get(k, v)
    print(k + "=" + json.dumps(v))
EOF' | seoul 'sudo tee /etc/kasa-relay/env >/dev/null && sudo chown root:kasa-relay /etc/kasa-relay/env && sudo chmod 640 /etc/kasa-relay/env'
    mini 'cat "$HOME/.config/kasaterm/feedback.env"' | seoul 'sudo tee /etc/kasa-relay/feedback.env >/dev/null && sudo chown root:kasa-relay /etc/kasa-relay/feedback.env && sudo chmod 640 /etc/kasa-relay/feedback.env'
    mini 'cat "$HOME/.local/share/kasa-relay/jev/client.mjs"' | seoul 'sudo tee /opt/kasa-relay/jev/client.mjs >/dev/null && sudo chmod 644 /opt/kasa-relay/jev/client.mjs'
    seoul 'sudo sed "s/=.*//" /etc/kasa-relay/env | tr "\n" " "; echo'
    ;;
  state)
    if seoul 'systemctl is-active -q kasa-relay'; then
      echo "서울 관문이 켜져 있다 — 끄고 부른다(sudo systemctl stop kasa-relay)" >&2
      exit 1
    fi
    mini "cd $MINI_CFG && tar -cf - \$(ls -d $STATE_ITEMS 2>/dev/null)" | seoul "sudo tar -C $STATE -xf - --no-same-owner"
    fix_owner
    seoul "sudo ls -la $STATE | awk '{print \$1, \$9}' | tail -n +2"
    ;;
  sync-install)
    # 폰 앱은 서울에 바로 올라온다(mobile/tool/adhoc.sh). 미니의 옛 사본이 그 버전과 「지금 버전」 표시를 지우지 않게 합친다.
    new="${STATE:?}/relay-install.new"
    seoul "sudo rm -rf '${new:?}' && sudo mkdir '$new'"
    mini "cd $MINI_CFG && tar -cf - relay-install" | seoul "sudo tar -C '$new' -xf - --no-same-owner"
    seoul "sudo python3 - '$STATE/relay-install' '$new/relay-install'" < "$HERE/merge-install.py"
    seoul "sudo rm -rf '${STATE:?}/relay-install' && sudo mv '$new/relay-install' '$STATE/relay-install' && sudo rmdir '$new'"
    fix_owner
    seoul "sudo python3 -c 'import json; t=open(\"$STATE/relay-install/latest\").read().strip(); m=json.load(open(\"$STATE/relay-install/\"+t+\"/meta.json\")); print(\"서울에 놓은 버전:\", m[\"version\"], m[\"build\"])'"
    ;;
  edge)
    COPYFILE_DISABLE=1 tar -C "$HERE" -cf - nginx-sni.conf nginx-http.conf Caddyfile sites | seoul 'rm -rf /tmp/kasa-gw && mkdir /tmp/kasa-gw && tar -C /tmp/kasa-gw -xf -'
    seoul "set -e
      sudo env \$(sudo cat /etc/kasa-edge/env) XDG_DATA_HOME=/tmp/kasa-gw-validate XDG_CONFIG_HOME=/tmp/kasa-gw-validate \
        /usr/local/bin/caddy validate --config /tmp/kasa-gw/Caddyfile --adapter caddyfile >/dev/null 2>/tmp/kasa-gw-validate.log \
        || { cat /tmp/kasa-gw-validate.log; exit 1; }
      sudo rm -rf /tmp/kasa-gw-validate /tmp/kasa-gw-validate.log
      bak=/etc/kasa-edge.bak-\$(date +%Y%m%d-%H%M%S)
      sudo cp -a /etc/kasa-edge \$bak && echo "백업 \$bak"
      sudo install -d -m 0755 /etc/kasa-edge/on-demand
      sudo install -m 0644 /tmp/kasa-gw/nginx-sni.conf /etc/nginx/stream.d/kasa-sni.conf
      sudo install -m 0644 /tmp/kasa-gw/nginx-http.conf /etc/nginx/conf.d/kasa-http.conf
      sudo install -m 0644 /tmp/kasa-gw/Caddyfile /etc/kasa-edge/Caddyfile
      for f in /tmp/kasa-gw/sites/*.caddy; do sudo install -m 0644 \$f /etc/kasa-edge/sites/; done
      rm -rf /tmp/kasa-gw
      sudo nginx -t -q && sudo systemctl reload nginx
      sudo systemctl restart kasa-edge && sleep 2 && systemctl is-active nginx kasa-edge"
    ;;
  allow)
    shift
    [ $# -gt 0 ] || { echo "허가할 이름을 준다" >&2; exit 1; }
    for name in "$@"; do
      case "$name" in *[!a-z0-9.-]*|'') echo "이름이 이상하다: $name" >&2; exit 1 ;; esac
    done
    seoul "sudo install -d -m 0755 /etc/kasa-edge/on-demand && cd /etc/kasa-edge/on-demand && sudo touch $* && ls"
    ;;
  status)
    seoul 'systemctl is-active nginx kasa-edge kasa-relay kasanet-relay; free -m | sed -n 2,3p; sudo journalctl -u kasa-relay -u kasa-edge -n 15 --no-pager -o cat'
    ;;
  *)
    sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'
    exit 1
    ;;
esac
