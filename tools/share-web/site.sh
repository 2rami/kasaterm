#!/bin/bash
# kasa.page 에 올릴 한 벌 — 홈페이지·약관(docs/legal)과 링크로 보기의 쪽(/v/). Cloudflare Pages 는 올린 것으로 통째로 바뀌므로 늘 같이 짓는다.
set -euo pipefail
cd "$(dirname "$0")/../.."
OUT="${1:?올릴 것을 지을 빈 폴더}"
[ ! -e "$OUT" ] || { echo "$OUT 이(가) 이미 있어요. 새 폴더를 주세요" >&2; exit 1; }
[ -f mobile/build/web/share_net/kasa_share_wasm_bg.wasm ] || { echo "먼저 tools/share-web/build.sh 로 구우세요" >&2; exit 1; }
python3 docs/legal/build-site.py "$OUT"
cp -R mobile/build/web "$OUT/v"
cp tools/share-web/_headers "$OUT/_headers"
big="$(find "$OUT" -type f -size +25M)"
[ -z "$big" ] || { echo "Cloudflare Pages 는 파일 하나가 25MB 를 넘으면 안 받아요: $big" >&2; exit 1; }
echo "$OUT · 파일 $(find "$OUT" -type f | wc -l | tr -d ' ')개 · $(du -sh "$OUT" | cut -f1)"
