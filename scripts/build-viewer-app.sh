#!/usr/bin/env bash
# Build the standalone Markdown viewer bundle without installing it or touching
# the main kasaterm app. The OpenHuman palette, icons and Galmuri fallback font
# are compiled into this same binary (`include_*` in gpu.rs). The official Noto
# Sans KR variable font is packaged for the Windows viewer path; keeping it in
# Resources here makes the standalone bundle's licensed assets self-describing.
set -euo pipefail

PROFILE=release
VERIFY_OPEN=0
for arg in "$@"; do
  case "$arg" in
    --debug) PROFILE=debug ;;
    --verify-open) VERIFY_OPEN=1 ;;
    *) echo "unknown arg: $arg" >&2; exit 2 ;;
  esac
done

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

ICON="$ROOT/assets/ViewerIcon.icns"
[[ -f "$ICON" ]] || { echo "error: assets/ViewerIcon.icns missing" >&2; exit 1; }
NOTO_FONT="$ROOT/app/kasaterm/assets/fonts/NotoSansKR-Variable.ttf"
NOTO_LICENSE="$ROOT/app/kasaterm/assets/fonts/OFL-NotoSansKR.txt"
[[ -f "$NOTO_FONT" ]] || { echo "error: Noto Sans KR font missing" >&2; exit 1; }
[[ -f "$NOTO_LICENSE" ]] || { echo "error: Noto Sans KR OFL missing" >&2; exit 1; }

VERSION="$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"(.*)".*/\1/')"
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
npm --prefix document-editor ci --no-audit --no-fund
npm --prefix document-editor run build
if [[ "$PROFILE" == release ]]; then
  cargo build --release -p kasaterm --bin kasaterm
  BINDIR="$TARGET_DIR/release"
else
  cargo build -p kasaterm --bin kasaterm
  BINDIR="$TARGET_DIR/debug"
fi

if [[ "$VERIFY_OPEN" == 1 ]]; then
  if [[ "$PROFILE" == release ]]; then
    cargo build --release -p kasaterm --example macos_open_probe
  else
    cargo build -p kasaterm --example macos_open_probe
  fi
  python3 scripts/test-macos-document-open.py "$BINDIR/examples/macos_open_probe"
fi

SOURCE_BIN="$BINDIR/kasaterm"
[[ -x "$SOURCE_BIN" ]] || { echo "error: built kasaterm binary missing" >&2; exit 1; }

APP="$ROOT/dist/KasaViewer.app"
STAGE="$ROOT/dist/.KasaViewer.app.$$.new"
cleanup() { rm -rf "$STAGE"; }
trap cleanup EXIT HUP INT TERM

rm -rf "$STAGE"
mkdir -p "$STAGE/Contents/MacOS" "$STAGE/Contents/Resources/fonts" \
  "$STAGE/Contents/Resources/licenses"
cp "$SOURCE_BIN" "$STAGE/Contents/MacOS/kasaterm-viewer"
cp "$ICON" "$STAGE/Contents/Resources/ViewerIcon.icns"
cp "$NOTO_FONT" "$STAGE/Contents/Resources/fonts/NotoSansKR-Variable.ttf"
cp "$NOTO_LICENSE" "$STAGE/Contents/Resources/licenses/OFL-NotoSansKR.txt"

cat > "$STAGE/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>KasaViewer</string>
    <key>CFBundleDisplayName</key>
    <string>카사뷰어</string>
    <key>CFBundleIdentifier</key>
    <string>com.kasa.kasaterm.viewer</string>
    <key>CFBundleVersion</key>
    <string>$VERSION</string>
    <key>CFBundleShortVersionString</key>
    <string>$VERSION</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleSignature</key>
    <string>????</string>
    <key>CFBundleExecutable</key>
    <string>kasaterm-viewer</string>
    <key>CFBundleIconFile</key>
    <string>ViewerIcon</string>
    <key>LSMinimumSystemVersion</key>
    <string>11.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSPrincipalClass</key>
    <string>NSApplication</string>
    <key>LSMultipleInstancesProhibited</key>
    <true/>
    <key>LSSupportsOpeningDocumentsInPlace</key>
    <true/>
    <key>NSDesktopFolderUsageDescription</key>
    <string>카사뷰어가 데스크톱의 Markdown 문서를 엽니다.</string>
    <key>NSDocumentsFolderUsageDescription</key>
    <string>카사뷰어가 문서 폴더의 Markdown 문서를 엽니다.</string>
    <key>NSDownloadsFolderUsageDescription</key>
    <string>카사뷰어가 다운로드한 Markdown 문서를 엽니다.</string>
    <key>UTImportedTypeDeclarations</key>
    <array>
      <dict>
        <key>UTTypeIdentifier</key>
        <string>net.daringfireball.markdown</string>
        <key>UTTypeDescription</key>
        <string>Markdown Document</string>
        <key>UTTypeConformsTo</key>
        <array><string>public.plain-text</string></array>
        <key>UTTypeTagSpecification</key>
        <dict>
          <key>public.filename-extension</key>
          <array>
            <string>md</string>
            <string>markdown</string>
            <string>mdown</string>
            <string>mkd</string>
          </array>
          <key>public.mime-type</key>
          <array><string>text/markdown</string><string>text/x-markdown</string></array>
        </dict>
      </dict>
    </array>
    <key>CFBundleDocumentTypes</key>
    <array>
      <dict>
        <key>CFBundleTypeName</key>
        <string>Markdown Document</string>
        <key>CFBundleTypeRole</key>
        <string>Viewer</string>
        <key>LSHandlerRank</key>
        <string>Alternate</string>
        <key>LSItemContentTypes</key>
        <array>
          <string>net.daringfireball.markdown</string>
        </array>
        <key>CFBundleTypeExtensions</key>
        <array>
          <string>md</string>
          <string>markdown</string>
          <string>mdown</string>
          <string>mkd</string>
        </array>
      </dict>
    </array>
</dict>
</plist>
PLIST

plutil -lint "$STAGE/Contents/Info.plist" >/dev/null

SIGN_ID="${KASATERM_SIGN_ID:-}"
SIGN_KEYCHAIN="${KASATERM_SIGN_KEYCHAIN:-}"
HARDENED="${KASATERM_SIGN_HARDENED:-0}"
IDENTITY_ARGS=(-p codesigning)
if [[ -n "$SIGN_KEYCHAIN" ]]; then
  [[ -f "$SIGN_KEYCHAIN" ]] || { echo "error: signing keychain does not exist: $SIGN_KEYCHAIN" >&2; exit 1; }
  IDENTITY_ARGS+=("$SIGN_KEYCHAIN")
fi
# A requested identity must reach codesign unchanged; falling back would
# replace an installed Developer ID app with an unrelated signing identity.
if [[ -n "$SIGN_ID" ]]; then
  SIGN="$SIGN_ID"
  SIGN_MSG="signed with '$SIGN_ID'"
elif security find-identity "${IDENTITY_ARGS[@]}" 2>/dev/null | grep -Fq -- "kasaterm-dev"; then
  SIGN="kasaterm-dev"
  SIGN_MSG="signed with 'kasaterm-dev'"
else
  SIGN="-"
  SIGN_MSG="signed ad-hoc"
fi
SIGN_ARGS=(--force --sign "$SIGN")
[[ -n "$SIGN_KEYCHAIN" ]] && SIGN_ARGS+=(--keychain "$SIGN_KEYCHAIN")
if [[ "$HARDENED" == "1" ]]; then
  APPLE_IDENTITY=$(security find-identity -v "${IDENTITY_ARGS[@]}" 2>/dev/null | grep -F -- "$SIGN" | head -1 || true)
  [[ "$SIGN" != "-" && "$APPLE_IDENTITY" == *'"Developer ID Application: '* ]] || {
    echo "error: KASATERM_SIGN_HARDENED=1 needs a Developer ID Application identity" >&2; exit 1; }
  SIGN_ARGS+=(--options runtime --timestamp --entitlements "$ROOT/scripts/kasaterm.entitlements")
  # Compilation may outlast the unlocked interval; only the explicitly
  # supplied helper may reopen the keychain, immediately before signing.
  if [[ -n "${KASATERM_SIGN_UNLOCK:-}" ]]; then
    [[ -x "$KASATERM_SIGN_UNLOCK" ]] || { echo "error: KASATERM_SIGN_UNLOCK is not executable" >&2; exit 1; }
    "$KASATERM_SIGN_UNLOCK" || { echo "error: KASATERM_SIGN_UNLOCK failed" >&2; exit 1; }
  fi
else
  SIGN_ARGS+=(--timestamp=none)
fi
codesign "${SIGN_ARGS[@]}" "$STAGE"
codesign --verify --strict --verbose=2 "$STAGE"

[[ "$(plutil -extract CFBundleIdentifier raw -o - "$STAGE/Contents/Info.plist")" == \
  com.kasa.kasaterm.viewer ]] || { echo "error: viewer bundle id mismatch" >&2; exit 1; }
[[ "$(plutil -extract CFBundleExecutable raw -o - "$STAGE/Contents/Info.plist")" == \
  kasaterm-viewer ]] || { echo "error: viewer executable mismatch" >&2; exit 1; }
[[ "$(plutil -extract CFBundleIconFile raw -o - "$STAGE/Contents/Info.plist")" == \
  ViewerIcon ]] || { echo "error: viewer icon reference mismatch" >&2; exit 1; }
[[ -s "$STAGE/Contents/Resources/ViewerIcon.icns" ]] || \
  { echo "error: viewer icon payload missing" >&2; exit 1; }
[[ -s "$STAGE/Contents/Resources/fonts/NotoSansKR-Variable.ttf" ]] || \
  { echo "error: viewer Noto Sans KR payload missing" >&2; exit 1; }
[[ -s "$STAGE/Contents/Resources/licenses/OFL-NotoSansKR.txt" ]] || \
  { echo "error: viewer Noto Sans KR license missing" >&2; exit 1; }
for forbidden in \
  "$STAGE/Contents/MacOS/kasaterm-cli" \
  "$STAGE/Contents/MacOS/kasa-serve-web" \
  "$STAGE/Contents/Frameworks" \
  "$STAGE/Contents/Resources/Sparkle.framework" \
  "$STAGE/Contents/Resources/workspace-ui" \
  "$STAGE/Contents/Resources/build-root"; do
  [[ ! -e "$forbidden" ]] || { echo "error: viewer contains $(basename "$forbidden")" >&2; exit 1; }
done

rm -rf "$APP"
mv "$STAGE" "$APP"
trap - EXIT HUP INT TERM
touch "$APP"

echo "built $APP ($PROFILE, $SIGN_MSG)"
