#!/bin/bash
# 관문이 다른 컴퓨터로 옮겨 간 뒤, 계정으로 로그인한 기기의 카사넷 id 를 1분마다 받아 중계 접근 확인(access.py)이 읽는 파일에 놓는다.
# 못 받으면 있던 목록을 그대로 둔다 — 관문이 잠깐 꺼졌다고 붙어 있던 기기까지 중계에서 내쫓지 않게.
set -euo pipefail
: "${KASANET_ACCOUNTS_URL:?}" "${KASA_RELAY_KASANET_KEY:?}"
dir=/var/lib/kasanet-accounts
new=$(mktemp "$dir/.pull.XXXXXX"); trap 'rm -f "${new:?}"' EXIT
printf 'header = "Authorization: Bearer %s"\n' "$KASA_RELAY_KASANET_KEY" | curl -fsS -m 20 --max-filesize 65536 -K - -o "$new" "$KASANET_ACCOUNTS_URL"
grep -qvE '^(#.*|[0-9a-f]{64})$' "$new" && { echo "목록이 아닌 것이 왔다" >&2; exit 1; }
cmp -s "$new" "$dir/allowlist" || { chmod 644 "$new"; mv "$new" "$dir/allowlist"; echo "바꿈 $(grep -c '^[0-9a-f]' "$dir/allowlist" || true)개"; }
