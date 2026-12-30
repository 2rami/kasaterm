#!/bin/bash
# 링크로 보기의 폰 화면을 굽는다(docs/share-link.md) — 카사넷 조각(wasm)과 폰 앱의 웹 버전. 결과는 mobile/build/web.
set -euo pipefail
cd "$(dirname "$0")/../.."
need() { command -v "$1" >/dev/null || { echo "$1 이 필요해요: $2" >&2; exit 1; }; }
V=$(awk '/^name = "wasm-bindgen"$/{getline; gsub(/version = |"/,""); print; exit}' mobile/share_wasm/Cargo.lock)
need flutter "https://docs.flutter.dev"
need wasm-bindgen "cargo install wasm-bindgen-cli --version $V --locked"
[ "$(wasm-bindgen --version | awk '{print $2}')" = "$V" ] || { echo "wasm-bindgen $V 이어야 해요" >&2; exit 1; }
T="$(mktemp -d)"; trap 'rm -r "${T:?}"' EXIT
# ring 의 C 를 wasm 으로 굽는다. 애플 clang 에는 wasm 이 없어 zig 의 clang 을 쓴다. 다른 clang 은 KASA_WASM_CC 로 준다.
if [ -n "${KASA_WASM_CC:-}" ]; then export CC_wasm32_unknown_unknown="$KASA_WASM_CC"
elif ! clang --print-targets 2>/dev/null | grep -q wasm32; then
  need zig "brew install zig"
  printf '#!/bin/bash\na=(); for x in "$@"; do [ "$x" = --target=wasm32-unknown-unknown ] || a+=("$x"); done\nexec zig cc -target wasm32-freestanding "${a[@]}"\n' > "$T/cc"
  printf '#!/bin/bash\nexec zig ar "$@"\n' > "$T/ar"; chmod +x "$T/cc" "$T/ar"
  export CC_wasm32_unknown_unknown="$T/cc" AR_wasm32_unknown_unknown="$T/ar"
fi
export CARGO_TARGET_DIR="${KASA_SHARE_TARGET:-$PWD/mobile/share_wasm/target}" RUSTFLAGS='--cfg getrandom_backend="wasm_js"'
cargo build --manifest-path mobile/share_wasm/Cargo.toml --target wasm32-unknown-unknown --release --locked
wasm-bindgen --target web --no-typescript --out-dir mobile/web/share_net "$CARGO_TARGET_DIR/wasm32-unknown-unknown/release/kasa_share_wasm.wasm"
(cd mobile && flutter build web --release --base-href "${1:-/v/}" --no-wasm-dry-run --no-web-resources-cdn)
python3 tools/share-web/trim.py mobile/build/web "$CARGO_TARGET_DIR/fallback-fonts"
