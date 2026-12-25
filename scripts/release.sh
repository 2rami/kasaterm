#!/usr/bin/env bash
# Build a signed .app, wrap it in a drag-to-install .dmg, and (optionally)
# publish it as a GitHub release.
#
# ⚠ 정식 릴리스는 scripts/tag-release.sh (태그 push → CI release.yml 이 msi+dmg+
#   appcast 전부 자동). 이 스크립트는 CI 없이 로컬에서 굽는 수동 폴백이다.
#
# Usage:
#   scripts/release.sh v0.1.0            # build dist/kasaterm-v0.1.0.dmg only
#   scripts/release.sh v0.1.0 --publish  # also create the GitHub release
#
# The friend who downloads it must right-click → Open the first time
# (self-signed, so Gatekeeper shows "unidentified developer" once).
set -euo pipefail

VERSION="${1:?usage: release.sh <version> [--publish]  e.g. release.sh v0.1.0}"
PUBLISH=0
[[ "${2:-}" == "--publish" ]] && PUBLISH=1

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

if [[ "$PUBLISH" -eq 1 ]]; then
  : "${KASA_UPDATE_MANIFEST_ED25519:?manifest signing key is required for publishing}"
  : "${SPARKLE_ED_PRIVATE_KEY_V2:?update signing key is required for publishing}"
  [[ "$VERSION" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "invalid stable release tag" >&2; exit 1; }
  RELEASE_COMMIT="$(git rev-parse "refs/tags/$VERSION^{commit}")"
  if [[ "$RELEASE_COMMIT" != "$(git rev-parse HEAD)" ]]; then
    echo "check out the release tag before building" >&2
    exit 1
  fi
fi

# 1. Build + sign the release .app.
bash scripts/build-app.sh

APP="dist/kasaterm.app"
DMG="dist/kasaterm-$VERSION.dmg"

# 2. Stage a DMG layout: the app next to an /Applications symlink so the
#    user just drags one onto the other.
STAGE="$(mktemp -d)"
cp -R "$APP" "$STAGE/"
ln -s /Applications "$STAGE/Applications"
bash "$(dirname "$0")/dmg-layout.sh" "$STAGE"

# 3. Compressed DMG (볼륨 아이콘 + ULMO).
rm -f "$DMG"
bash "$(dirname "$0")/dmg-pack.sh" "$STAGE" "$DMG"
rm -rf "$STAGE"
echo "built $DMG ($(du -h "$DMG" | cut -f1))"

if [[ "$PUBLISH" -eq 0 ]]; then
  echo "dmg only — re-run with --publish to create the GitHub release"
  exit 0
fi

# 4. Publish. Needs the tag's commit pushed already.
APPCAST_DIR="$(mktemp -d "${TMPDIR:-/tmp}/kasaterm-feed.XXXXXX")"
trap 'if [[ "$APPCAST_DIR" == "${TMPDIR:-/tmp}/kasaterm-feed."* ]]; then rm -rf -- "${APPCAST_DIR:?}"; fi' EXIT

NOTES="$(cat <<EOF
kasaterm $VERSION — 한글 특화 GUI 터미널 + Claude 런처

## 설치
1. \`kasaterm-$VERSION.dmg\` 다운로드 → 열기
2. kasaterm을 Applications 폴더로 드래그
3. **처음 실행만**: Applications에서 kasaterm **우클릭 → 열기** → "열기" 확인
   (직접 만든 앱이라 macOS가 한 번 확인받아요. 이후엔 그냥 더블클릭)
4. 첫 실행 때 화면 녹화/접근 권한 물으면 허용

## 쓰는 법
앱 열면 바로 터미널. \`claude\` 치면 Claude Code 실행돼요.
EOF
)"

# 릴리스가 이미 있으면(예: Windows .msi 를 굽는 CI 가 태그 push 로 먼저 생성) dmg 만
# 첨부하고, 없으면 새로 만든다 — Windows .msi(CI) + mac .dmg(로컬)를 한 릴리스에 모은다.
REPO=2rami/kasaterm
if status="$(gh release view "$VERSION" --repo "$REPO" --json isDraft,isPrerelease --jq '.isDraft or .isPrerelease' 2>/dev/null)"; then
  [[ "$status" == false ]] || { echo "release is not stable" >&2; exit 1; }
  assets="$(gh release view "$VERSION" --repo "$REPO" --json assets --jq '.assets[].name')"
  name="kasaterm-$VERSION.dmg"
  if grep -Fxq "$name" <<<"$assets"; then
    gh release download "$VERSION" --repo "$REPO" -p "$name" -O "$APPCAST_DIR/$name"
    DMG="$APPCAST_DIR/$name"
  else
    gh release upload "$VERSION" "$DMG" --repo "$REPO"
  fi
else
  gh release create "$VERSION" "$DMG" --repo "$REPO" --verify-tag \
    --title "kasaterm $VERSION" \
    --notes "$NOTES"
fi
echo "published: $(gh release view "$VERSION" --repo "$REPO" --json url -q .url)"

# The CI publisher binds both public feeds to the uploaded bytes.
if [[ "$DMG" != "$APPCAST_DIR/"* ]]; then
  cp "$DMG" "$APPCAST_DIR/"
fi
printf '%s' "$SPARKLE_ED_PRIVATE_KEY_V2" | "$ROOT/vendor/Sparkle/bin/generate_appcast" --ed-key-file - \
  --download-url-prefix "https://github.com/2rami/kasaterm/releases/download/$VERSION/" \
  --link "https://github.com/2rami/kasaterm" \
  -o "$APPCAST_DIR/appcast.xml" \
  "$APPCAST_DIR"
FEED_ARGS=(--tag "$VERSION" --channel stable --commit "$RELEASE_COMMIT"
  --mac "$APPCAST_DIR/appcast.xml" --dmg "$DMG" --dmg-sha256 "$(shasum -a 256 "$DMG" | cut -d' ' -f1)")

# 6. Windows appcast — Windows CI(windows-release.yml)가 태그 push 시 릴리스에 올린
#    .msi 를 같은 EdDSA 키로 서명해 appcast-win.xml 을 만든다. 앱의 Windows 업데이터가
#    이 피드를 본다(win_sparkle.rs 의 STABLE_FEED). .msi 가 아직 릴리스에 없으면(Windows
#    CI 미완료) 건너뛰고 경고만 — CI 완료 후 release.sh 를 재실행하면 갱신된다.
MSI_NAME="kasaterm-$VERSION-windows-x86_64.msi"
MSI_TMP="$APPCAST_DIR/$MSI_NAME"
if gh release download "$VERSION" --repo "$REPO" -p "$MSI_NAME" -O "$MSI_TMP" 2>/dev/null && [[ -s "$MSI_TMP" ]]; then
  # sign_update 출력이 그대로 enclosure 속성: sparkle:edSignature="..." length="..."
  SIG_LINE="$(printf '%s' "$SPARKLE_ED_PRIVATE_KEY_V2" | "$ROOT/vendor/Sparkle/bin/sign_update" --ed-key-file - "$MSI_TMP")"
  VER="${VERSION#v}"
  cat > "$APPCAST_DIR/appcast-win.xml" <<XML
<?xml version="1.0" standalone="yes"?>
<rss xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle" version="2.0">
    <channel>
        <title>kasaterm (Windows)</title>
        <item>
            <title>$VER</title>
            <pubDate>$(date -R)</pubDate>
            <link>https://github.com/2rami/kasaterm</link>
            <sparkle:version>$VER</sparkle:version>
            <sparkle:shortVersionString>$VER</sparkle:shortVersionString>
            <sparkle:minimumSystemVersion>10.0</sparkle:minimumSystemVersion>
            <enclosure url="https://github.com/2rami/kasaterm/releases/download/$VERSION/$MSI_NAME"
                       sparkle:os="windows" type="application/octet-stream" $SIG_LINE />
        </item>
    </channel>
</rss>
XML
  FEED_ARGS+=(--windows "$APPCAST_DIR/appcast-win.xml" --msi "$MSI_TMP"
    --msi-sha256 "$(shasum -a 256 "$MSI_TMP" | cut -d' ' -f1)")
else
  echo "⚠ .msi 아직 릴리스에 없음 — Windows CI 완료 후 release.sh 재실행하면 appcast-win 갱신"
fi
python3 -m tools.release.feed_publish "${FEED_ARGS[@]}" --sign-manifest --deploy-pages
