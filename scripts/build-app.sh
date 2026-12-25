#!/usr/bin/env bash
# Build a macOS .app bundle around the kasaterm binary.
#
# Output: dist/kasaterm.app/Contents/{Info.plist, MacOS/kasaterm,
#                                     Resources/{AppIcon.icns, Assets.car}}
#
# Usage:
#   scripts/build-app.sh            # release build, dist/kasaterm.app
#   scripts/build-app.sh --debug    # debug build (faster, larger)
#   scripts/build-app.sh --install  # also copy into ~/Applications
#   scripts/build-app.sh --force    # 다른 pane 이 코드를 만지는 중이어도 강행

set -euo pipefail

PROFILE="release"
INSTALL=0
FORCE=0
for arg in "$@"; do
  case "$arg" in
    --debug)   PROFILE="debug" ;;
    --install) INSTALL=1 ;;
    --force)   FORCE=1 ;;
    *) echo "unknown arg: $arg" >&2; exit 2 ;;
  esac
done

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

# 굽기는 워킹트리를 **통째로** 담는다 — 여러 pane 이 한 워킹트리를 공유하므로,
# 남이 Rust 를 고치는 중에 구우면 그 반쯤 만든 기능이 함께 들어가고 운이 나쁘면
# 컴파일조차 안 된다(2026-08-11 지시: "다른애들이 수정하면 안굽게하자").
# board 를 못 읽으면(앱이 꺼짐·CLI 없음) 조용히 통과한다 — 이 가드가 사람이
# 직접 굽는 길까지 막아서는 안 된다.
#
# 판정의 정본은 **워킹트리**다. board 의 `changed_files` 는 transcript 누적이라
# 커밋한 뒤에도 남아서, 그것만 보면 오늘 그 파일을 만진 pane 이 하나라도 있으면
# 영영 못 굽는다(2026-08-11 실측: 카제가 커밋을 끝내 워킹트리가 깨끗한데도 계속
# 막혔다). 미커밋 Rust 가 없으면 물어볼 것도 없이 통과하고, 있을 때만 board 로
# "그게 누구 것인지" 를 묻는다 — 파일이 안 겹치는 작업끼리 서로 기다리지 않는다.
if [[ $FORCE -eq 0 ]] && command -v kasaterm-cli >/dev/null 2>&1; then
  DIRTY="$(git status --porcelain -- '*.rs' 2>/dev/null | sed -e 's/^...//' -e 's/.* -> //')"
  BUSY=""
  if [[ -n "$DIRTY" ]]; then
  BUSY="$(kasaterm-cli board 2>/dev/null | ROOT="$ROOT" DIRTY="$DIRTY" python3 -c '
import json, os, sys
try:
    board = (json.load(sys.stdin).get("result") or {}).get("board") or []
except Exception:
    sys.exit(0)
root = os.environ["ROOT"].rstrip("/") + "/"
me = os.environ.get("KASATERM_PANE_ID", "")
dirty = {l.strip().strip("\"") for l in os.environ.get("DIRTY", "").splitlines() if l.strip()}
for r in board:
    if r.get("surface_id") == me or r.get("status") != "working":
        continue
    # 이 레포의 Rust 중 **아직 커밋 안 된 것**만. board 에는 다른 레포 pane 도 실린다.
    hits = [f for f in (r.get("changed_files") or [])
            if f.startswith(root) and f.endswith(".rs") and f[len(root):] in dirty]
    if hits:
        sid = str(r.get("surface_id") or "?")
        who = str(r.get("character") or sid)
        names = ", ".join(os.path.basename(f) for f in hits[:3])
        print("  " + who + " (" + sid + "): " + names)
' || true)"
  fi
  if [[ -n "$BUSY" ]]; then
    echo "[build-app] 다른 pane 이 이 레포의 Rust 를 고치는 중이라 굽지 않는다:" >&2
    echo "$BUSY" >&2
    echo "" >&2
    echo "  구우면 그쪽 미완성이 함께 들어간다. 끝나길 기다리거나 --force." >&2
    exit 1
  fi
fi

if [[ ! -f assets/AppIcon.icns || ! -f assets/AppIcon.car ]]; then
  echo "error: assets/AppIcon.icns or assets/AppIcon.car missing — run scripts/build-icon.sh" >&2
  exit 1
fi

# 버전 = workspace Cargo.toml 단일 소스. Sparkle 은 CFBundleVersion 증가로 새 버전을
# 판정하므로 Info.plist 버전을 여기서 동적 주입한다(예전엔 0.1.0 하드코딩).
VERSION="$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"(.*)".*/\1/')"

# Sparkle.framework — vendor 에 없으면 release tarball 받아 추출(캐시, .gitignore).
SPARKLE_VER="2.9.3"
SPARKLE_FW="vendor/Sparkle/Sparkle.framework"
if [[ ! -d "$SPARKLE_FW" ]]; then
  echo "[build-app] Sparkle $SPARKLE_VER 받는 중..."
  mkdir -p vendor/Sparkle
  gh release download "$SPARKLE_VER" --repo sparkle-project/Sparkle -p "Sparkle-$SPARKLE_VER.tar.xz" -D vendor --clobber
  tar -xJf "vendor/Sparkle-$SPARKLE_VER.tar.xz" -C vendor/Sparkle/
fi

# Build the binaries. Besides kasaterm we bundle kasaterm-cli so a pane can
# drive siblings via the socket (install_pane_shims stages it on the pane PATH).
npm --prefix document-editor ci --no-audit --no-fund
npm --prefix document-editor run build
# Direct builds also start from existing lockfiles; resolve before recording
# source evidence so version bumps cannot change a proof input mid-build.
cargo metadata --format-version 1 >/dev/null
BUILD_PROVENANCE_STATE="$(mktemp /tmp/kasaterm-build-proof.XXXXXX)"
if ! python3 "$ROOT/tools/request_journal/build_manifest.py" begin --project "$ROOT" --profile "$PROFILE" --output "$BUILD_PROVENANCE_STATE"; then
  echo "[build-app] source provenance unavailable; this build will not claim a source commit" >&2
fi
# 릴리스 도구(tools/release)는 격리 target(CARGO_TARGET_DIR)으로 굽는다 — 바이너리는 cargo 가 실제로 쓴 자리에서 가져온다.
TARGET_DIR="${CARGO_TARGET_DIR:-target}"
if [[ -n "${KASATERM_PREBUILT_BINDIR:-}" ]]; then
  # 릴리스 도구가 다른 맥에서 같은 버전 커밋·Cargo.lock 으로 구워 해시까지 맞춰 받아 온 바이너리(tools/release/build_hosts.py).
  [[ "$PROFILE" == "release" ]] || { echo "error: KASATERM_PREBUILT_BINDIR 는 release 굽기에만 쓴다" >&2; exit 1; }
  for bin in kasaterm kasaterm-cli kasa-acp kasaterm-screen; do
    [[ -x "$KASATERM_PREBUILT_BINDIR/$bin" ]] || { echo "error: 미리 구운 $bin 이 없다 ($KASATERM_PREBUILT_BINDIR)" >&2; exit 1; }
  done
  BINDIR="$KASATERM_PREBUILT_BINDIR"
elif [[ "$PROFILE" == "release" ]]; then
  cargo build --locked --release -p kasaterm -p kasa-socket -p kasa-gateway -p kasa-device -p kasa-serve -p kasa-acp -p kasaterm-screen --bins
  BINDIR="$TARGET_DIR/release"
else
  cargo build --locked -p kasaterm -p kasa-socket -p kasa-gateway -p kasa-device -p kasa-serve -p kasa-acp -p kasaterm-screen --bins
  BINDIR="$TARGET_DIR/debug"
fi

APP="dist/kasaterm.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

cp "$BINDIR/kasaterm" "$APP/Contents/MacOS/kasaterm"
cp "$BINDIR/kasaterm-cli" "$APP/Contents/MacOS/kasaterm-cli"
# 디스패처의 ACP 학생 runner — 칸 PATH 에 없어 디스패처가 본판 옆 절대 경로로 부른다(docs/acp.md).
cp "$BINDIR/kasa-acp" "$APP/Contents/MacOS/kasa-acp"
cp assets/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
# macOS 26 reads the adaptive icon (CFBundleIconName) from the asset catalog; older systems fall back to the icns.
cp assets/AppIcon.car "$APP/Contents/Resources/Assets.car"
# 화면 서비스 도우미(docs/screen-service-split.md 「macOS」) — 번들 안 LoginItems 의 작은 앱. 앱이 SMAppService 로 등록하면
# launchd 가 띄워, 화면 기록·손쉬운 사용 권한이 앱이 아니라 이 번들(com.kasa.kasaterm.screen)에 붙는다. 버전은 서비스 버전이다 —
# 번들을 갈아 끼워도 버전이 같으면 돌던 도우미는 그대로 두고, 바뀌면 보는 사람이 없을 때 도우미가 스스로 갈아탄다.
SCREEN_VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' app/kasaterm-screen/Cargo.toml | head -1)"
[[ -n "$SCREEN_VERSION" ]] || { echo "error: screen service version missing in app/kasaterm-screen/Cargo.toml" >&2; exit 1; }
SCREEN_HELPER="$APP/Contents/Library/LoginItems/KasatermScreen.app"
mkdir -p "$SCREEN_HELPER/Contents/MacOS" "$APP/Contents/Library/LaunchAgents"
cp "$BINDIR/kasaterm-screen" "$SCREEN_HELPER/Contents/MacOS/kasaterm-screen"
cat > "$SCREEN_HELPER/Contents/Info.plist" <<SCREENPLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleIdentifier</key>
    <string>com.kasa.kasaterm.screen</string>
    <key>CFBundleName</key>
    <string>KasatermScreen</string>
    <key>CFBundleDisplayName</key>
    <string>kasaterm 화면 서비스</string>
    <key>CFBundleExecutable</key>
    <string>kasaterm-screen</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$SCREEN_VERSION</string>
    <key>CFBundleVersion</key>
    <string>$SCREEN_VERSION</string>
    <key>LSMinimumSystemVersion</key>
    <string>13.0</string>
    <key>LSUIElement</key>
    <true/>
</dict>
</plist>
SCREENPLIST
cat > "$APP/Contents/Library/LaunchAgents/com.kasa.kasaterm.screen.plist" <<'SCREENAGENT'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>com.kasa.kasaterm.screen</string>
    <key>BundleProgram</key>
    <string>Contents/Library/LoginItems/KasatermScreen.app/Contents/MacOS/kasaterm-screen</string>
    <key>ProgramArguments</key>
    <array>
        <string>kasaterm-screen</string>
        <string>--launch-agent</string>
    </array>
    <key>AssociatedBundleIdentifiers</key>
    <array>
        <string>com.kasa.kasaterm</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <true/>
    <key>LimitLoadToSessionType</key>
    <string>Aqua</string>
    <key>ProcessType</key>
    <string>Interactive</string>
</dict>
</plist>
SCREENAGENT
mkdir -p "$APP/Contents/Resources/licenses"
cp crates/kasa-gridview/assets/fonts/OFL-D2Coding.txt "$APP/Contents/Resources/licenses/OFL-D2Coding.txt"
# 협업 훅 정본 — claude PATH shim 이 --settings 로 가리키는 스크립트들
# (locate_collab_hooks_dir 의 번들 경로). install-hooks.sh 배포 불필요.
cp -R app/kasaterm/collab-hooks "$APP/Contents/Resources/collab-hooks"
rm -rf "$APP/Contents/Resources/collab-hooks/__pycache__"
# 시험 파일은 사람 기기에 갈 일이 없다(Windows 설치 버전 package.ps1 과 같은 기준).
rm -f "${APP:?}"/Contents/Resources/collab-hooks/test_*.py
find "${APP:?}/Contents/Resources/collab-hooks/claude-mods" -mindepth 2 -maxdepth 2 -type d -name tests -exec rm -rf {} +
# 자기설치가 볼 「새로 구운 번들」 자리 — 구운 워킹트리가 아니라 **본 레포**의 dist 다.
# 남의 미커밋 변경을 빼려고 임시 워크트리에서 구워도 설치본은 늘 본 레포 dist 를
# 본다(main.rs install_pending_paths 가 이 표를 컴파일 경로보다 먼저 읽는다).
MAIN_ROOT="$(cd "$(git rev-parse --git-common-dir)/.." && pwd)"
printf '%s' "$MAIN_ROOT" > "$APP/Contents/Resources/build-root"

# Sparkle.framework → Contents/Frameworks (ditto 로 symlink·권한 보존). 자동 업데이트용.
# macos_sparkle.rs 가 런타임에 Versions/B/Sparkle 를 dlopen 한다.
mkdir -p "$APP/Contents/Frameworks"
ditto "$SPARKLE_FW" "$APP/Contents/Frameworks/Sparkle.framework"

# 쿠모(god 모드) UI 정적 번들 → Resources/workspace-ui. node/npm 없으면 경고+skip
# (solo 전용 사용자는 영향 0 — god 모드일 때만 이 웹뷰를 띄운다). lock 있으면
# 재현 빌드(npm ci), 없으면 npm install 폴백.
if command -v npm >/dev/null 2>&1; then
  echo "[build-app] workspace-ui 번들 중..."
  if ( cd web/workspace-ui && { [ -f package-lock.json ] && npm ci --silent || npm install --silent --no-audit --no-fund; } && npm run build >/dev/null 2>&1 ); then
    rm -rf "$APP/Contents/Resources/workspace-ui"
    cp -R web/workspace-ui/dist "$APP/Contents/Resources/workspace-ui"
    echo "[build-app] workspace-ui → Resources/workspace-ui"
  else
    # 여기서 멈춘다. 경고로 넘기면 **웹 UI 가 통째로 빠진 앱**이 나오는데(설정 창·
    # 쿠모 화면이 아예 안 뜬다) 굽기는 성공처럼 보인다 — 2026-08-25 에 타입 오류
    # 한 줄로 그런 번들이 나왔고, 구운 사람이 아니라 **다음에 앱을 켠 사람**이 발견했다.
    # npm 이 아예 없는 환경은 위 분기에서 이미 skip 하므로, 여기 오는 것은 코드가
    # 깨진 경우뿐이다.
    echo "[build-app] ✖ workspace-ui 빌드 실패 — 굽기를 멈춘다(반쪽 번들을 만들지 않는다)"
    echo "[build-app]   아래는 타입체크 결과다:"
    ( cd web/workspace-ui && npx tsc --noEmit 2>&1 | head -20 ) || true
    exit 1
  fi
else
  echo "[build-app] ⚠ npm 없음 — workspace-ui 번들 skip(god 모드 UI 제외)"
fi

# Minimal Info.plist. Bundle id namespaced under the project root so
# Launchpad / Spotlight key the icon to this binary specifically.
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>kasaterm</string>
    <key>NSUserActivityTypes</key>
    <array>
      <string>INSendMessageIntent</string>
    </array>
    <key>CFBundleDisplayName</key>
    <string>kasaterm</string>
    <key>CFBundleIdentifier</key>
    <string>com.kasa.kasaterm</string>
    <key>CFBundleVersion</key>
    <string>$VERSION</string>
    <key>CFBundleShortVersionString</key>
    <string>$VERSION</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleExecutable</key>
    <string>kasaterm</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundleIconName</key>
    <string>AppIcon</string>
    <key>LSMinimumSystemVersion</key>
    <string>11.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSPrincipalClass</key>
    <string>NSApplication</string>
    <!-- 이게 없으면 macOS 가 Desktop/Documents/Downloads 접근 시 재승인 프롬프트를
         띄우지 못해 조용히 EPERM 으로 막는다(자식 셸의 ls/git/brew 가 cwd 를 못 읽음). -->
    <key>NSDesktopFolderUsageDescription</key>
    <string>kasaterm 이 데스크톱의 파일에 접근해 명령을 실행하고 프로젝트를 엽니다.</string>
    <key>NSDocumentsFolderUsageDescription</key>
    <string>kasaterm 이 문서 폴더의 파일에 접근해 명령을 실행하고 프로젝트를 엽니다.</string>
    <key>NSDownloadsFolderUsageDescription</key>
    <string>kasaterm 이 다운로드 폴더의 파일에 접근해 명령을 실행하고 프로젝트를 엽니다.</string>
    <!-- 이게 없으면 pane 안의 녹음 도구가 조용히 실패한다(2026-08-18 실측: sox 는
         정상 크기의 무음 wav, ffmpeg avfoundation 은 SIGABRT). 권한 팝업도 안 뜨고
         시스템 설정 마이크 목록에 앱이 아예 안 나타나 사용자가 켤 방법조차 없다. -->
    <key>NSMicrophoneUsageDescription</key>
    <string>kasaterm 이 회의 녹음과 음성 입력을 위해 마이크를 사용합니다. 칸에서 실행한 녹음 도구도 이 권한을 씁니다.</string>
    <!-- 칸 안 프로그램의 개인정보 접근은 TCC 가 kasaterm 에게 묻는다. 문구(와 hardened runtime 권한)가 없으면
         팝업 없이 거절되거나 프로세스가 죽고, 시스템 설정 목록에도 안 떠서 사람이 켤 방법이 없다. -->
    <key>NSAppleEventsUsageDescription</key>
    <string>kasaterm 칸에서 실행한 프로그램(osascript 등)이 다른 앱을 조종하려 합니다. kasaterm 이 스스로 보내는 명령은 아닙니다.</string>
    <key>NSCameraUsageDescription</key>
    <string>kasaterm 칸에서 실행한 프로그램이 카메라를 쓰려 합니다. kasaterm 자체는 카메라를 쓰지 않습니다.</string>
    <key>NSAudioCaptureUsageDescription</key>
    <string>kasaterm 칸에서 실행한 프로그램이 이 Mac 의 소리를 녹음하려 합니다.</string>
    <key>NSLocationUsageDescription</key>
    <string>kasaterm 칸에서 실행한 프로그램이 현재 위치를 알려 합니다. kasaterm 자체는 위치를 기록하지 않습니다.</string>
    <key>NSLocationWhenInUseUsageDescription</key>
    <string>kasaterm 칸에서 실행한 프로그램이 현재 위치를 알려 합니다. kasaterm 자체는 위치를 기록하지 않습니다.</string>
    <key>NSContactsUsageDescription</key>
    <string>kasaterm 칸에서 실행한 프로그램이 연락처를 읽으려 합니다.</string>
    <key>NSCalendarsUsageDescription</key>
    <string>kasaterm 칸에서 실행한 프로그램이 캘린더를 읽으려 합니다.</string>
    <key>NSCalendarsFullAccessUsageDescription</key>
    <string>kasaterm 칸에서 실행한 프로그램이 캘린더를 읽고 바꾸려 합니다.</string>
    <key>NSCalendarsWriteOnlyAccessUsageDescription</key>
    <string>kasaterm 칸에서 실행한 프로그램이 캘린더에 일정을 더하려 합니다.</string>
    <key>NSRemindersUsageDescription</key>
    <string>kasaterm 칸에서 실행한 프로그램이 미리 알림을 읽으려 합니다.</string>
    <key>NSRemindersFullAccessUsageDescription</key>
    <string>kasaterm 칸에서 실행한 프로그램이 미리 알림을 읽고 바꾸려 합니다.</string>
    <key>NSPhotoLibraryUsageDescription</key>
    <string>kasaterm 칸에서 실행한 프로그램이 사진 보관함을 쓰려 합니다.</string>
    <key>NSBluetoothAlwaysUsageDescription</key>
    <string>kasaterm 칸에서 실행한 프로그램이 블루투스를 쓰려 합니다.</string>
    <key>NSLocalNetworkUsageDescription</key>
    <string>kasaterm 이 같은 네트워크의 내 기기를 찾고 잇는 데 씁니다. 칸에서 실행한 프로그램도 이 권한으로 로컬 기기에 붙습니다.</string>
    <key>NSRequiresAquaSystemAppearance</key>
    <false/>
    <key>SUFeedURL</key>
    <string>https://2rami.github.io/kasaterm/kasaterm/v2/stable/macos.xml</string>
    <key>SUPublicEDKey</key>
    <string>fAsuzPdlDwfTuNd+tzsWbwpO3w7fOfN0aqtZsc3+Sb8=</string>
    <!-- 이 셋이 없으면 Sparkle 은 다른 열쇠로 서명한 버전도 Developer ID 가 같으면 깐다(docs/update-keys.md). -->
    <key>SURequireSignedFeed</key>
    <true/>
    <key>SUVerifyUpdateBeforeExtraction</key>
    <true/>
    <key>SUSignedFeedFailureExpirationInterval</key>
    <integer>0</integer>
    <key>SUEnableAutomaticChecks</key>
    <true/>
    <key>SUAutomaticallyUpdate</key>
    <false/>
    <key>SUScheduledCheckInterval</key>
    <integer>86400</integer>
    <key>UTImportedTypeDeclarations</key>
    <array>
      <dict>
        <key>UTTypeIdentifier</key>
        <string>com.kasa.tsx</string>
        <key>UTTypeDescription</key>
        <string>TypeScript JSX File</string>
        <key>UTTypeConformsTo</key>
        <array>
          <string>public.source-code</string>
          <string>public.text</string>
        </array>
        <key>UTTypeTagSpecification</key>
        <dict>
          <key>public.filename-extension</key>
          <array>
            <string>tsx</string>
          </array>
        </dict>
      </dict>
      <dict>
        <key>UTTypeIdentifier</key>
        <string>com.kasa.jsx</string>
        <key>UTTypeDescription</key>
        <string>JSX File</string>
        <key>UTTypeConformsTo</key>
        <array>
          <string>public.source-code</string>
          <string>public.text</string>
        </array>
        <key>UTTypeTagSpecification</key>
        <dict>
          <key>public.filename-extension</key>
          <array>
            <string>jsx</string>
          </array>
        </dict>
      </dict>
      <dict>
        <key>UTTypeIdentifier</key>
        <string>com.kasa.rust</string>
        <key>UTTypeDescription</key>
        <string>Rust Source File</string>
        <key>UTTypeConformsTo</key>
        <array>
          <string>public.source-code</string>
          <string>public.text</string>
        </array>
        <key>UTTypeTagSpecification</key>
        <dict>
          <key>public.filename-extension</key>
          <array>
            <string>rs</string>
          </array>
        </dict>
      </dict>
      <dict>
        <key>UTTypeIdentifier</key>
        <string>com.kasa.go</string>
        <key>UTTypeDescription</key>
        <string>Go Source File</string>
        <key>UTTypeConformsTo</key>
        <array>
          <string>public.source-code</string>
          <string>public.text</string>
        </array>
        <key>UTTypeTagSpecification</key>
        <dict>
          <key>public.filename-extension</key>
          <array>
            <string>go</string>
          </array>
        </dict>
      </dict>
      <dict>
        <key>UTTypeIdentifier</key>
        <string>com.kasa.toml</string>
        <key>UTTypeDescription</key>
        <string>TOML File</string>
        <key>UTTypeConformsTo</key>
        <array>
          <string>public.source-code</string>
          <string>public.text</string>
        </array>
        <key>UTTypeTagSpecification</key>
        <dict>
          <key>public.filename-extension</key>
          <array>
            <string>toml</string>
          </array>
        </dict>
      </dict>
    </array>
    <key>CFBundleDocumentTypes</key>
    <array>
      <dict>
        <key>CFBundleTypeName</key>
        <string>Markdown Document</string>
        <key>CFBundleTypeRole</key>
        <string>Editor</string>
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
      <dict>
        <key>CFBundleTypeName</key>
        <string>Source Code</string>
        <key>CFBundleTypeRole</key>
        <string>Editor</string>
        <key>LSHandlerRank</key>
        <string>Default</string>
        <key>CFBundleTypeExtensions</key>
        <array>
          <string>ts</string>
          <string>tsx</string>
          <string>js</string>
          <string>jsx</string>
          <string>mjs</string>
          <string>cjs</string>
          <string>json</string>
          <string>json5</string>
          <string>jsonc</string>
          <string>py</string>
          <string>pyi</string>
          <string>rb</string>
          <string>go</string>
          <string>rs</string>
          <string>c</string>
          <string>h</string>
          <string>cpp</string>
          <string>cc</string>
          <string>cxx</string>
          <string>hpp</string>
          <string>hxx</string>
          <string>cs</string>
          <string>java</string>
          <string>kt</string>
          <string>swift</string>
          <string>scala</string>
          <string>lua</string>
          <string>php</string>
          <string>pl</string>
          <string>sh</string>
          <string>bash</string>
          <string>zsh</string>
          <string>fish</string>
          <string>ps1</string>
          <string>css</string>
          <string>scss</string>
          <string>sass</string>
          <string>less</string>
          <string>html</string>
          <string>htm</string>
          <string>xml</string>
          <string>svg</string>
          <string>vue</string>
          <string>svelte</string>
          <string>yaml</string>
          <string>yml</string>
          <string>toml</string>
          <string>ini</string>
          <string>conf</string>
          <string>env</string>
          <string>txt</string>
          <string>log</string>
          <string>csv</string>
          <string>tsv</string>
          <string>sql</string>
          <string>graphql</string>
          <string>gql</string>
          <string>proto</string>
          <string>dart</string>
          <string>ex</string>
          <string>exs</string>
          <string>erl</string>
          <string>hs</string>
          <string>clj</string>
          <string>cljs</string>
          <string>vim</string>
          <string>dockerfile</string>
          <string>gitignore</string>
          <string>makefile</string>
          <string>cmake</string>
        </array>
      </dict>
    </array>
</dict>
</plist>
PLIST

# Sign with a stable self-signed identity when one exists, so macOS keeps
# TCC permissions (screen recording / automation) across rebuilds instead
# of re-prompting every time. Ad-hoc (`-`) changes the code hash on every
# build, which macOS treats as a brand-new app. Create the identity once:
#   Keychain Access → Certificate Assistant → Create a Certificate
#   Name: kasaterm-dev, Type: Self-Signed Root, Certificate Type: Code Signing
# CI(release.yml)는 Secrets 의 kasaterm-ci 인증서를 임포트하고 이 env 로 지정한다.
# 애플 발급 인증서가 키체인에 있으면 그것부터 쓴다 — 자체 서명 번들은 알림센터 등록이
# 「Notifications are not allowed」로 거절된다(2026-08-21 조사: 남은 변수는 TeamIdentifier
# 하나). 개발자 계정을 결제하면 Xcode 가 「Apple Development」를 넣어 두고, 배포용
# 「Developer ID Application」이 있으면 그게 먼저다. KASATERM_SIGN_ID 로
# 명시하면 그대로 이긴다. 인증서를 바꾸면 화면 녹화 같은 권한을 한 번 다시 묻는다.
SIGN_ID="${KASATERM_SIGN_ID:-}"
APPLE_SIGN=""
SIGN_KEYCHAIN="${KASATERM_SIGN_KEYCHAIN:-$HOME/.config/kasaterm/signing/development.keychain-db}"
# 로그인 키체인에 애플 발급 인증서가 있으면 그쪽이 먼저다 — 개발 키체인(자체 서명)은
# 알림센터를 못 켠다. 단 그 키가 codesign 에 열려 있어야 한다(`security
# set-key-partition-list -S apple-tool:,apple:,codesign: -s`) — 안 열려 있으면 암호창에서
# 굽기가 멈추므로 여기서는 열린 키만 고른다(2026-09-14: 자체 서명으로 내려갔던 이유).
LOGIN_KEYCHAIN="$HOME/Library/Keychains/login.keychain-db"
if [[ -z "${KASATERM_SIGN_KEYCHAIN:-}" && -f "$LOGIN_KEYCHAIN" ]] \
   && security find-identity -v -p codesigning "$LOGIN_KEYCHAIN" 2>/dev/null | grep -qE '"(Developer ID Application|Apple Development): ' \
   && python3 "$ROOT/scripts/signing-keychain.py" --probe "$LOGIN_KEYCHAIN" 2>/dev/null; then
  SIGN_KEYCHAIN="$LOGIN_KEYCHAIN"
fi
IDENTITY_ARGS=(-p codesigning)
if [[ -f "$SIGN_KEYCHAIN" ]]; then
  # 비밀번호 파일이 곁에 있을 때만 푼다 — 로그인 키체인처럼 이미 열려 있는 것을
  # 가리키면 풀 게 없다. 그리고 codesign 에 `--keychain` 을 **꼭** 넘겨야 한다:
  # 같은 인증서가 여러 키체인에 있으면 검색 목록 첫 것(개발 키체인)의 키를 잡는데,
  # 그게 잠겨 있으면 알 수 없는 키체인 암호를 묻는 창에서 굽기가 영원히 멈춘다
  # (2026-09-14 실측 — 개발 키체인 비밀번호 파일이 키체인과 안 맞아 6분 멈춤).
  if [[ -f "$(dirname "$SIGN_KEYCHAIN")/keychain-password" ]]; then
    python3 "$ROOT/scripts/signing-keychain.py" "$SIGN_KEYCHAIN"
  fi
  IDENTITY_ARGS+=("$SIGN_KEYCHAIN")
fi
# 애플 인증서는 **개인 팀**(KASATERM_SIGN_TEAM, 기본 L366799VND) 것만 쓴다. 회사 맥북 로그인 키체인에는
# 회사 팀(8MYW6TGL4B)의 Developer ID·Apple Development 가 함께 있어서, 「첫 줄」을 고르던 옛 방식은
# 목록 순서에 따라 개인 앱을 회사 인증서로 서명할 수 있었다(2026-09-28). 이름의 괄호 안 값은 팀이
# 아닐 수 있어(Apple Development 는 사람 id) 인증서의 OU 로 가른다.
SIGN_TEAM="${KASATERM_SIGN_TEAM:-L366799VND}"
identity_team() {
  local cert
  if [[ -f "$SIGN_KEYCHAIN" ]]; then
    cert=$(security find-certificate -c "$1" -p "$SIGN_KEYCHAIN" 2>/dev/null)
  else
    cert=$(security find-certificate -c "$1" -p 2>/dev/null)
  fi
  echo "$cert" | openssl x509 -noout -subject 2>/dev/null | sed -nE 's/.*OU *= *([A-Z0-9]+).*/\1/p'
}
if [[ -z "$SIGN_ID" ]]; then
  for kind in "Developer ID Application" "Apple Development"; do
    while IFS= read -r line; do
      name=$(echo "$line" | sed -E 's/^[^"]*"([^"]*)".*$/\1/')
      if [[ "$(identity_team "$name")" == "$SIGN_TEAM" ]]; then
        SIGN_ID=$(echo "$line" | awk '{print $2}')
        APPLE_SIGN="$name"
        break 2
      fi
    done < <(security find-identity -v "${IDENTITY_ARGS[@]}" 2>/dev/null | grep "\"$kind: " || true)
  done
  SIGN_ID="${SIGN_ID:-kasaterm-dev}"
fi
# No -v: a self-signed cert is valid-but-untrusted (CSSMERR_TP_NOT_TRUSTED),
# which -v filters out. codesign still signs with it, and TCC keys
# permissions off the signing identity, so untrusted is fine for local use.
if security find-identity "${IDENTITY_ARGS[@]}" 2>/dev/null | grep -q "$SIGN_ID"; then
  SIGN="$SIGN_ID"
  # 명시한 Apple 인증서도 자동 선택과 같은 공식 알림 경로를 쓴다.
  if [[ -z "$APPLE_SIGN" ]]; then
    line=$(security find-identity -v "${IDENTITY_ARGS[@]}" 2>/dev/null | grep -F -- "$SIGN_ID" | head -1 || true)
    case "$line" in
      *'"Developer ID Application: '*|*'"Apple Development: '*|*'"Apple Distribution: '*)
        APPLE_SIGN=$(echo "$line" | sed -E 's/^[^"]*"([^"]*)".*$/\1/') ;;
    esac
  fi
  if [[ -n "$APPLE_SIGN" && "$(identity_team "$APPLE_SIGN")" != "$SIGN_TEAM" ]]; then
    echo "error: '$APPLE_SIGN' 는 팀 $SIGN_TEAM 인증서가 아니다 — 다른 팀(회사) 인증서로 이 앱을 서명하지 않는다" >&2
    exit 1
  fi
  if [[ -n "$APPLE_SIGN" ]]; then
    SIGN_MSG="signed with '$APPLE_SIGN' — 알림센터를 쓴다"
  else
    SIGN_MSG="signed with '$SIGN_ID' — TCC permissions persist across rebuilds"
  fi
else
  SIGN="-"  # ad-hoc
  SIGN_MSG="signed ad-hoc — create a '$SIGN_ID' code-signing cert to stop the permission re-prompts"
fi
SIGN_ARGS=(--force --sign "$SIGN")
if [[ -f "$SIGN_KEYCHAIN" ]]; then
  SIGN_ARGS+=(--keychain "$SIGN_KEYCHAIN")
fi
# 공증 가능한 릴리스 서명(KASATERM_SIGN_HARDENED=1) — 애플 공증은 번들 안 모든 Mach-O 가 Developer ID·hardened runtime·
# 보안 타임스탬프로 서명돼야 받는다. 평소 굽기(자기설치·TCC 유지)는 그대로 두고, 릴리스 도구(tools/release)만 켠다.
# 이 모드에서는 서명 실패를 삼키지 않는다 — 한 조각이라도 빠지면 공증에서 통째로 거절된다.
HARDENED="${KASATERM_SIGN_HARDENED:-0}"
if [[ "$HARDENED" == "1" ]]; then
  [[ "$APPLE_SIGN" == "Developer ID Application: "* ]] || {
    echo "error: KASATERM_SIGN_HARDENED=1 needs a Developer ID Application identity (got '${APPLE_SIGN:-$SIGN}')" >&2; exit 1; }
  SIGN_ARGS+=(--options runtime --timestamp)
  # 릴리스 도구가 맡길 때만(KASATERM_SIGN_UNLOCK=실행 파일) 서명 바로 앞에서 열쇠고리를 푼다 — 긴 컴파일 동안
  # 다시 잠기면 codesign 이 화면 암호창에서 멈춘다. 풀기는 그 파일이 하고, 이 스크립트는 암호를 모른다.
  if [[ -n "${KASATERM_SIGN_UNLOCK:-}" ]]; then
    "$KASATERM_SIGN_UNLOCK" || { echo "error: KASATERM_SIGN_UNLOCK ($KASATERM_SIGN_UNLOCK) failed" >&2; exit 1; }
  fi
fi
sign_part() {
  if [[ "$HARDENED" == "1" ]]; then
    codesign "${SIGN_ARGS[@]}" "$1" || { echo "error: signing '$1' failed" >&2; exit 1; }
  else
    codesign "${SIGN_ARGS[@]}" "$1" 2>/dev/null || true
  fi
}
# Sparkle.framework 는 nested(XPC·Updater·Autoupdate·dylib)부터 → framework → 마지막
# app 순으로 서명한다. `--deep` 한 방은 nested XPC 의 서명 일관성을 보장 못 해 실행 시
# XPC 로드가 실패하고 자동 업데이트가 깨질 수 있다(안쪽→바깥쪽이 정석).
FW="$APP/Contents/Frameworks/Sparkle.framework"
if [[ -d "$FW" ]]; then
  for nested in \
    "$FW/Versions/B/XPCServices/Downloader.xpc" \
    "$FW/Versions/B/XPCServices/Installer.xpc" \
    "$FW/Versions/B/Updater.app" \
    "$FW/Versions/B/Autoupdate"; do
    [[ -e "$nested" ]] && sign_part "$nested"
  done
  sign_part "$FW"
fi
# kasaterm-cli 는 별도 실행 바이너리 — app 서명(--deep 제거)이 안 덮으므로 개별 서명.
sign_part "$APP/Contents/MacOS/kasaterm-cli"
sign_part "$APP/Contents/MacOS/kasa-acp"
# 화면 도우미는 따로 서명한 안쪽 앱이다 — 앱 서명보다 먼저(안쪽 → 바깥쪽). 번들 id 가 TCC 의 열쇠라 바꾸지 않는다.
sign_part "$SCREEN_HELPER"
APP_SIGN_ARGS=("${SIGN_ARGS[@]}")
# hardened runtime 은 마이크(음성 입력)·osascript 자동화를 권한 항목 없이는 막는다 — 번들 본체에만 싣는다.
APP_ENTITLEMENTS="-"
[[ "$HARDENED" == "1" ]] && APP_ENTITLEMENTS="$ROOT/scripts/kasaterm.entitlements"
# 대화 알림(배너 큰 아이콘이 학생 얼굴)은 제한 권한이다. 알림 내용은 대화로 바뀌어도 권한이 없으면 시스템이
# 앱 아이콘으로 그리고(2026-11-12 같은 시험 앱을 권한 유무로만 갈라 실측), 그 권한을 허락하는 프로파일 없이
# 싣으면 실행 순간 죽는다. 그래서 Developer ID 프로파일이 팀·번들 id·서명 인증서까지 맞을 때만 둘을 함께 넣는다.
# 프로파일은 App ID 에 Communication Notifications 를 켠 뒤 MAC_APP_DIRECT 로 받아 아래 경로에 둔다.
MAC_PROFILE="${KASATERM_MAC_PROFILE:-$HOME/.config/kasaterm/signing/kasaterm-developer-id.provisionprofile}"
if [[ "$APPLE_SIGN" == "Developer ID Application: "* ]]; then
  SIGN_SHA1=$(security find-identity -v "${IDENTITY_ARGS[@]}" 2>/dev/null | grep -F -- "$SIGN_ID" | head -1 | awk '{print $2}' || true)
  PROVISION_ENTITLEMENTS="dist/kasaterm.entitlements.plist"
  if python3 "$ROOT/scripts/mac-provision.py" "$MAC_PROFILE" "$APP" "$SIGN_TEAM" "${SIGN_SHA1:-none}" \
       "$APP_ENTITLEMENTS" "$PROVISION_ENTITLEMENTS"; then
    cp "$MAC_PROFILE" "$APP/Contents/embedded.provisionprofile"
    APP_ENTITLEMENTS="$PROVISION_ENTITLEMENTS"
    echo "embedded Developer ID profile — 대화 알림 권한을 싣는다"
  fi
fi
[[ "$APP_ENTITLEMENTS" != "-" ]] && APP_SIGN_ARGS+=(--entitlements "$APP_ENTITLEMENTS")
if ! codesign "${APP_SIGN_ARGS[@]}" "$APP"; then
  echo "error: signing '$APP' failed — no installable bundle produced" >&2
  exit 1
fi
if ! codesign --verify --strict "$APP"; then
  echo "error: signature verification failed — no installable bundle produced" >&2
  exit 1
fi
echo "$SIGN_MSG"

# Bust the icon cache so the new .icns shows immediately in Finder /
# Dock instead of waiting for macOS to notice on its own.
touch "$APP"

# The proof stays outside the signed bundle; codesign verification, not this
# script's exit status, decides whether a ready manifest may be published.
python3 "$ROOT/tools/request_journal/build_manifest.py" finish --snapshot "$BUILD_PROVENANCE_STATE" \
  --bundle "$APP" --output "dist/kasaterm.build.json" \
  || echo "[build-app] no verified ready-build manifest for this bundle" >&2

echo "built $APP ($PROFILE)"

if [[ "$INSTALL" -eq 1 ]]; then
  mkdir -p "$HOME/Applications"
  # 원자 스왑 — rm -rf 후 cp 는 복사되는 수 초간 번들 경로가 비어, 그 창에
  # 실행 중인 pane 의 hook(Resources/collab-hooks/*)이 돌면 exit 127
  # ("Stop hook failed, no stderr" 실측). 옆에 다 복사해 두고 mv 두 번으로 교체.
  rm -rf "$HOME/Applications/kasaterm.app.new" "$HOME/Applications/kasaterm.app.old"
  cp -R "$APP" "$HOME/Applications/kasaterm.app.new"
  if [[ -d "$HOME/Applications/kasaterm.app" ]]; then
    mv "$HOME/Applications/kasaterm.app" "$HOME/Applications/kasaterm.app.old"
  fi
  mv "$HOME/Applications/kasaterm.app.new" "$HOME/Applications/kasaterm.app"
  rm -rf "$HOME/Applications/kasaterm.app.old"
  touch "$HOME/Applications/kasaterm.app"
  echo "installed to ~/Applications/kasaterm.app"
  # LaunchServices 에 .md 문서 타입(CFBundleDocumentTypes)을 재등록 — 안 하면
  # 더블클릭이 캐시된 옛 핸들러로 가서 kasaterm 이 "다음으로 열기" 후보에 안 뜬다.
  LSREGISTER="/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"
  [[ -x "$LSREGISTER" ]] && "$LSREGISTER" -f "$HOME/Applications/kasaterm.app" \
    && echo "re-registered with LaunchServices (.md handler)"
fi

# 구운 뒤 디스크 지키기 한 바퀴 — 디스크가 0 이 되자 카사텀이 죽었다(2026-11-13, docs/disk-guard.md). 이 레포를 기억해
# 앱의 정기 정리도 이 레포의 target·mobile 빌드 결과를 보게 하고, 다시 만들 수 있는 빌드 산출물 중 30분 넘게 안 쓰고
# 아무도 열지 않은 것을 상한(설정 disk_build_cap_gib, 기본 15GB) 밑으로 줄인다. 뒤에서 돌아 이 굽기를 늦추지 않는다.
# 릴리스 도구는 격리 target(CARGO_TARGET_DIR)으로 굽고 제 정리가 따로 있어 건너뛴다. 끄려면 KASATERM_PRUNE_BUILDS=0
# 이나 설정 disk_auto_prune=false.
if [[ -z "${CARGO_TARGET_DIR:-}" && "${KASATERM_PRUNE_BUILDS:-1}" != "0" && -x "$BINDIR/kasaterm-cli" ]]; then
  nohup "$BINDIR/kasaterm-cli" disk prune --after-build --repo "$ROOT" >/dev/null 2>&1 &
fi
