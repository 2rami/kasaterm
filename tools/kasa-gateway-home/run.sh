#!/bin/bash
# launchd 에는 EnvironmentFile 이 없다 — 설정 파일을 읽어 관문을 띄운다. 셸로 source 하지 않는다: 값에 든 $ 나 백틱이 돌아가면 안 된다.
set -euo pipefail
[ ! -e "${KASA_GATEWAY_BASE:-/usr/local/kasa-gateway}/returned" ] || { echo "자료를 서울로 되돌렸다 — 둘이 켜지면 Claude·Codex 가 로그아웃된다" >&2; sleep 30; exit 1; }
base=${KASA_GATEWAY_BASE:-/usr/local/kasa-gateway}
state=${KASA_GATEWAY_STATE:-/var/db/kasa-gateway}
[ -f "$state/relay.sqlite3" ] || { echo "관문 자료가 없다 — 빈 관문을 띄우면 앱들이 로그인을 버린다. 옮긴 뒤에 켠다" >&2; sleep 30; exit 1; }
for file in "$base"/etc/env "$base"/etc/account-features.env "$base"/etc/feedback.env; do
  [ -f "$file" ] || continue
  while IFS= read -r line || [ -n "$line" ]; do
    # 관문이 쓰는 이름만. DYLD_·PATH 같은 것이 섞이면 이 사용자로 남의 코드가 돈다.
    [[ "$line" =~ ^(KASA(TERM)?_[A-Z0-9_]+)=(.*)$ ]] || continue
    name=${BASH_REMATCH[1]} value=${BASH_REMATCH[3]}
    # systemd 처럼 값을 통째로 감싼 따옴표만 벗긴다.
    if [[ "$value" =~ ^\"(.*)\"$ || "$value" =~ ^\'(.*)\'$ ]]; then value=${BASH_REMATCH[1]}; fi
    # 옮겨 온 설정이 가리키던 자리를 이 컴퓨터의 자리로.
    export "$name=${value//\/etc\/kasa-relay\//$base/etc/}"
  done < "$file"
done
# 이 컴퓨터에 두지 않는 것: 서명기·모르는 말 보조(node).
unset KASA_INSTALL_SIGNER KASA_JEV_CLIENT KASA_JEV_NODE
export HOME=$state
export KASA_RELAY_DATABASE=$state/relay.sqlite3
export KASA_RELAY_LOGIN_VAULT=closed
export KASA_RELAY_JOIN_APPROVAL=on
export KASA_RELAY_DEVICE_SOURCES=$base/etc/device-sources.json
export KASA_RELAY_SYNC_DENY=$base/etc/sync-deny.json
for need in "$KASA_RELAY_DEVICE_SOURCES" "$KASA_RELAY_SYNC_DENY"; do
  [ -s "$need" ] || { echo "$need 가 없다 — 막아 둔 기기가 풀리므로 켜지 않는다" >&2; sleep 30; exit 1; }
done
cd "$state"
exec "$base/bin/kasa-relay" --bind 127.0.0.1 --port "${KASA_GATEWAY_PORT:-8790}" --state "$state/relay-state.json"
