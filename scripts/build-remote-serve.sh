#!/usr/bin/env bash
# ssh 주소 접속(`kasaterm-cli machines connect ssh://…`)이 Linux 기기에 올릴 서버(kasa-serve-web, musl 정적)를 docker 로 굽는다.
# 릴리스에는 버전 태그마다 .github/workflows/kasa-serve-remote.yml 이 붙인다 — 이것은 아직 릴리스에 없는 버전(개발 중인 트리)을
# 시험할 때 쓴다. 굽는 자리는 이 저장소의 target/ 아래 하나라 target 을 지우면 같이 사라진다.
#
#   scripts/build-remote-serve.sh [--arch aarch64|x86_64] [--release]
#   KASATERM_REMOTE_SERVE_DIR="$PWD/target/remote-serve" kasaterm-cli machines connect ssh://user@host
#
# 이 기기와 다른 CPU(애플 실리콘에서 x86_64)는 docker 의 에뮬레이션으로 돌아 몇 배 느리다.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
ARCH="$(uname -m)"
PROFILE_FLAG=""
PROFILE_DIR="debug"
while [[ $# -gt 0 ]]; do
  case "$1" in
    --arch) ARCH="${2:?--arch 뒤에 aarch64 또는 x86_64}"; shift 2 ;;
    --release) PROFILE_FLAG="--release"; PROFILE_DIR="release"; shift ;;
    *) echo "모르는 인자: $1" >&2; exit 2 ;;
  esac
done
case "$ARCH" in
  arm64|aarch64) ARCH=aarch64; PLATFORM=linux/arm64 ;;
  x86_64|amd64) ARCH=x86_64; PLATFORM=linux/amd64 ;;
  *) echo "지원하지 않는 CPU: $ARCH" >&2; exit 2 ;;
esac
TRIPLE="$ARCH-unknown-linux-musl"
command -v docker >/dev/null || { echo "docker 가 없다(OrbStack·Docker Desktop)" >&2; exit 1; }

# 워크트리의 .git 은 본 저장소를 가리키는 파일이다 — 빌드 표식(git rev)을 읽게 그 자리를 같은 경로로 읽기 전용으로 붙인다.
GIT_COMMON="$(cd "$ROOT" && git rev-parse --path-format=absolute --git-common-dir 2>/dev/null || true)"
MOUNTS=(-v "$ROOT:$ROOT")
[[ -n "$GIT_COMMON" && "$GIT_COMMON" != "$ROOT/.git" ]] && MOUNTS+=(-v "$GIT_COMMON:$GIT_COMMON:ro")

docker run --rm --platform "$PLATFORM" "${MOUNTS[@]}" -w "$ROOT" \
  -e CARGO_TARGET_DIR="$ROOT/target/linux-$ARCH" \
  -e CARGO_HOME="$ROOT/target/linux-cargo-home" \
  -e CARGO_INCREMENTAL=0 \
  -e CARGO_PROFILE_DEV_DEBUG=0 \
  rust:1.98.1-alpine sh -euc "
    apk add --no-cache git musl-dev build-base perl cmake linux-headers >/dev/null
    git config --global --add safe.directory '*'
    cargo build $PROFILE_FLAG -p kasa-serve --bin kasa-serve-web
  "

OUT="$ROOT/target/remote-serve"
mkdir -p "$OUT"
cp "$ROOT/target/linux-$ARCH/$PROFILE_DIR/kasa-serve-web" "$OUT/kasa-serve-web-$TRIPLE"
echo "$OUT/kasa-serve-web-$TRIPLE"
