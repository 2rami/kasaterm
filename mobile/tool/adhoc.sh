#!/usr/bin/env bash
# 등록된 기기에만 깔리는 Ad Hoc 버전 — TestFlight 없이 폰·아이패드에 설치 링크로 넣는다.
# 주소를 굽지 않는다(testflight.sh 와 같다). 서명은 testflight.sh 와 같은 API 키 자동 서명이다.
#
#   tool/adhoc.sh               아카이브 → Ad Hoc ipa → 관문에 올리고 설치 링크를 빌드 출력에 남긴다
#   tool/adhoc.sh --show        위에 더해 링크를 사람이 보는 기기(폰이면 폰)로 띄운다
#   tool/adhoc.sh --no-publish  ipa 까지만(build/ios/adhoc/)
#   tool/adhoc.sh --publish     이미 만든 ipa 를 다시 올린다
#
# 기기: asc.py devices 로 보고 asc.py device <UDID> <이름> 으로 더한다. 자동 서명이 내보낼 때 그때 등록된 기기
# 전부로 프로파일을 새로 받으므로, 기기를 더했으면 다시 구워야 그 기기에 깔린다.
#
# 올리기: 서울 관문(ssh 별칭 KASANET_RELAY_SSH, 기본 kasanet-relay)의 상태 폴더 relay-install/<token>/ 에 바로
# 놓고, 관문(gateway_install.rs)이 /relay/install/<token>/ 으로 내준다. token 은 버전마다 새로 뽑는 추측 불가
# 문자열이고 그 자체가 링크의 자격이다 — itms-services 는 인증 헤더를 못 싣는다. 지금 버전과 바로 앞 버전만 남긴다.
#
# 서명은 이 맥에서 내보낼 때 끝난다. 다른 맥을 거치면 서명이 멀쩡해도 그 사이 바뀌지 않았다고 말할 수 없어서
# (2026-12-25 미니 감염) 기본 길에서 재서명을 뺐다.
#
# KASA_INSTALL_HOST=<맥> 을 주면 옛 길이다 — 그 맥의 서명기(adhoc_sign.py, 올릴 때마다 asc.py 와 함께 부친다)가 링크로
# 새로 등록된 기기까지 든 프로파일로 다시 서명하고, 서울에는 gateway.sh sync-install 로 놓는다. 준비는 그 맥에서 한 번:
#   ~/.local/share/kasa-relay/adhoc/adhoc_sign.py setup
set -euo pipefail
cd "$(dirname "$0")/.."
mode=all show=0
for a in "$@"; do
  case "$a" in
    --no-publish) mode=build ;;
    --publish) mode=publish ;;
    --show) show=1 ;;
    *) echo "모르는 인자: $a" >&2; exit 2 ;;
  esac
done
out=build/ios/adhoc
# 관문 기계 자신에서 돌면(서명 준비가 여기 있으면) ssh 없이 바로 쓰고, 아카이브도 서명 없이 해 둔 뒤 여기서 서명한다.
if [ -z "${KASA_INSTALL_HOST:-}" ] && [ -f "$HOME/.config/kasaterm/asc/adhoc/cert.json" ]; then host=local; else host=${KASA_INSTALL_HOST:-seoul}; fi
origin=${KASA_INSTALL_ORIGIN:-https://kasaterm.kasa.page}
remote=.config/kasaterm/relay-install

if [ "$mode" != publish ] && [ "$host" = local ]; then
  KASA_ARCHIVE_UNSIGNED=1
  . tool/ios-archive.sh
  rm -rf "$out" && mkdir -p "$out/x/Payload"
  ditto "$arch/Products/Applications/Runner.app" "$out/x/Payload/Runner.app"
  (cd "$out/x" && zip -qry ../kasaterm.ipa Payload)
  rm -rf "$out/x"
elif [ "$mode" != publish ]; then
  . tool/ios-archive.sh
  opts=$(mktemp -t export.XXXX.plist)
  trap 'rm -f "$opts"' EXIT
  cat > "$opts" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>method</key><string>release-testing</string>
  <key>teamID</key><string>$team</string>
  <key>signingStyle</key><string>automatic</string>
  <key>thinning</key><string>&lt;none&gt;</string>
  <key>manageAppVersionAndBuildNumber</key><false/>
</dict></plist>
PLIST
  rm -rf "$out"
  xcodebuild -exportArchive -archivePath "$arch" -exportOptionsPlist "$opts" -exportPath "$out" "${api_auth[@]}" \
    | tail -3
  ipa=$(ls "$out"/*.ipa)
  mv "$ipa" "$out/kasaterm.ipa"
fi
if [ "$mode" != publish ]; then
  info=$arch/Products/Applications/Runner.app/Info.plist
  python3 - "$info" "$out/meta.json" <<'PY'
import json, pathlib, plistlib, sys, time
p = plistlib.load(open(sys.argv[1], "rb"))
# 확장의 버전 번호가 비면 iOS 가 설치를 말없이 거절하고, 폰은 같은 버전을 계속 「설치하세요」라 띄운다(2026-12-12 공유 확장).
for ext in sorted(pathlib.Path(sys.argv[1]).parent.glob("PlugIns/*.appex")):
    e = plistlib.load(open(ext / "Info.plist", "rb"))
    for key in ("CFBundleVersion", "CFBundleShortVersionString"):
        if e.get(key) != p[key]:
            sys.exit(f"{ext.name} 의 {key} 가 {e.get(key)!r} — 앱({p[key]})과 같아야 설치된다")
json.dump({"bundle_id": p["CFBundleIdentifier"], "version": p["CFBundleShortVersionString"],
           "build": p["CFBundleVersion"], "title": p.get("CFBundleDisplayName") or p["CFBundleName"],
           "uploaded": int(time.time())}, open(sys.argv[2], "w"))
PY
  # 서명 없이 아카이브하면 앱이 바라는 권한이 버전에 안 남는다 — 관문 기계의 재서명이 프로파일과 함께 읽는다.
  cp ios/Runner/Runner.entitlements "$out/entitlements.plist"
  echo "ipa — $out/kasaterm.ipa ($(du -h "$out/kasaterm.ipa" | cut -f1))"
fi
[ "$mode" = build ] && exit 0

[ -f "$out/kasaterm.ipa" ] && [ -f "$out/meta.json" ] || { echo "올릴 ipa 가 없다 — 먼저 tool/adhoc.sh --no-publish" >&2; exit 1; }
token=$(python3 -c 'import secrets; print(secrets.token_urlsafe(24))')
up=".up-$token"
if [ "$host" = seoul ]; then
  python3 tool/adhoc_seoul.py "$out" "$token"
else
tooldir=.local/share/kasa-relay/adhoc
# 원격 기본 셸(zsh)은 빈 글롭에서 멈추므로 bash 로 돈다. 경로는 관문 기계의 홈 기준.
on_host() { if [ "$host" = local ]; then (cd "$HOME" && bash -s -- "$@"); else ssh -o ConnectTimeout=10 "$host" bash -s -- "$@"; fi; }
put() { local dest=$1; shift; if [ "$host" = local ]; then cp "$@" "$HOME/$dest/"; else scp -q "$@" "$host:$dest/"; fi; }
on_host "$remote/$up" "$tooldir" "$remote" <<'SH'
mkdir -p "$1" "$2" && chmod 700 "$3"
SH
put "$remote/$up" "$out/kasaterm.ipa" "$out/meta.json" $( [ -f "$out/entitlements.plist" ] && echo "$out/entitlements.plist" )
put "$tooldir" tool/asc.py tool/adhoc_sign.py
# 버전 바꾸기는 디렉터리 이름 바꾸기 → latest 갈아 끼우기 순이라, 관문은 반쯤 올라간 버전을 보지 않는다.
on_host "$remote" "$up" "$token" "$tooldir" <<'SH'
set -euo pipefail
shopt -s nullglob dotglob
signer=$HOME/$4/adhoc_sign.py
chmod +x "$signer"
cd "$1"
if [ -f "$HOME/.config/kasaterm/asc/adhoc/cert.json" ]; then
  "$signer" resign "$PWD/$2"
else
  echo "관문 기계에 서명 준비가 없어 이 맥의 서명 그대로 올린다 — 링크 자동 등록 기기는 못 깐다" >&2
fi
mv "$2" "$3"
prev=$(cat latest 2>/dev/null || true)
printf %s "$3" > latest.tmp && mv latest.tmp latest
# 같은 창구에 다른 앱 버전(나쵸 앱 — 포인터 latest-<번들>)도 있다. 이 앱 번들의 이전 버전만 지운다.
bundle_of() { sed -n 's/.*"bundle_id": *"\([^"]*\)".*/\1/p' "$1/meta.json" 2>/dev/null; }
mine=$(bundle_of "$3")
for d in */; do
  d=${d%/}
  [ "$d" = "$3" ] || [ "$d" = "$prev" ] || [ "$(bundle_of "$d")" != "$mine" ] || rm -rf -- "$d"
done
SH
fi

# 설치 링크와 새 버전 알림은 서울 관문이 내준다(docs/seoul-gateway.md). 다른 맥에서 서명했으면 그 버전을 서울로 옮긴다.
# 맨 위에서 이미 mobile/ 로 들어왔다 — `$0` 이 상대 경로면 여기서 다시 따라가면 어긋난다.
seoul_sync="$(cd .. && pwd)/tools/kasa-gateway-seoul/gateway.sh"
if [ "$host" = local ]; then
  # 관문 기계(미니)엔 서울 관리 ssh 가 없다 — 설치 링크는 되지만 폰의 새 버전 알림은 서울이 버전을 받아야 뜬다.
  echo "주의: 서울 관문에는 아직 이 버전이 없다 — 서울 관리 별칭(kasanet-relay)이 있는 기계에서 tools/kasa-gateway-seoul/gateway.sh sync-install" >&2
elif [ "$host" != seoul ] && [ -x "$seoul_sync" ]; then
  KASA_MINI_SSH="$host" "$seoul_sync" sync-install >/dev/null \
    || echo "주의: 서울 관문에 버전을 못 놓았다 — tools/kasa-gateway-seoul/gateway.sh sync-install" >&2
fi

url=$origin/relay/install/$token/
code=$(curl -s -o /dev/null -w '%{http_code}' "${url}manifest.plist")
[ "$code" = 200 ] || echo "주의: 관문이 manifest 를 $code 로 답했다 — 관문이 설치 창구를 아는 버전인지 봐 달라" >&2
build=$(python3 -c 'import json,sys; m=json.load(open(sys.argv[1])); print(m["version"], m["build"])' "$out/meta.json")
echo "$url" > "$out/link"
echo "올렸다 — $build"
echo "설치 링크: $url"

cat > "$out/install-link.md" <<MD
# KASATERM $build

등록된 폰·아이패드의 Safari 에서 열고 설치한다.

$url
MD
if [ "$show" = 1 ] && command -v kasaterm-cli >/dev/null; then
  kasaterm-cli open "$url"
fi

exit 0
