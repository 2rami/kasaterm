#!/usr/bin/env bash
# 스테이징 폴더(dmg-layout.sh 를 거친 것)를 배포 dmg 로 묶는다 — 볼륨 아이콘을 붙이고 LZMA(ULMO)로 줄인다.
# `hdiutil create -srcfolder` 는 폴더 루트의 속성을 볼륨에 옮기지 않아서, 쓰기 이미지를 열어 볼륨 루트에 「사용자 아이콘」
# 표시를 세운 뒤 읽기 전용으로 바꾼다. 미리보기 발행기는 같은 일을 tools/release/macsign.py dmg_commands 로 한다.
set -euo pipefail
stage="${1:?스테이징 폴더}"
dmg="${2:?만들 dmg}"
work="$(mktemp -d "${TMPDIR:-/tmp}/kasaterm-dmg.XXXXXX")"
trap 'hdiutil detach -quiet -force "${work:?}/mnt" 2>/dev/null || true; rm -rf -- "${work:?}"' EXIT
hdiutil create -quiet -volname kasaterm -srcfolder "$stage" -ov -format UDRW "$work/rw.dmg"
if [[ -f "$stage/.VolumeIcon.icns" ]]; then
  hdiutil attach -quiet -readwrite -nobrowse -noautoopen -noverify -mountpoint "$work/mnt" "$work/rw.dmg"
  xattr -wx com.apple.FinderInfo 0000000000000000040000000000000000000000000000000000000000000000 "$work/mnt"
  hdiutil detach -quiet -force "$work/mnt"
fi
hdiutil convert "$work/rw.dmg" -quiet -format ULMO -ov -o "$dmg"
