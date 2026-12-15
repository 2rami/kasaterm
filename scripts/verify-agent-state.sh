#!/bin/bash
# 격리 앱에서 훅 → 판정 → 보드/알림 전이를 실측한다. 사용자 앱과는 소켓·세션·설정·창 파일을
# 전부 따로 쓴다(CLAUDE.md 「검증용 앱을 띄우고 거두는 법」). 진짜 claude 대신 이름만 claude 인
# 잠자는 바이너리를 pane 에 띄워 하네스 판정만 빌린다 — 상태는 전부 `kasaterm-cli turn/attention/
# notify` 로 넣는다(훅이 하는 것과 같은 호출). OSC 7501 가짜만 Claude Code 실측 보고 바이트를 낸다.
# 판정은 `board --local --json`·`/term/panes` 와 `[state]` 로그로 본다.
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
D="${TMPDIR:-/tmp}/kasaterm-agent-state-rig"
rm -rf "${D:?}"; mkdir -p "$D/probe" "$D/students" "$D/tmp" "$D/collab" "$D/pet"
export KASATERM_SOCKET_PATH="$D/rig.sock"
BIN="${CARGO_TARGET_DIR:-$ROOT/target}/debug"
CLI="$BIN/kasaterm-cli"
APPBIN="$BIN/kasaterm"
[ -x "$CLI" ] && [ -x "$APPBIN" ] || { echo "먼저 cargo build -p kasaterm -p kasa-socket"; exit 2; }
printf 'fn main(){std::thread::sleep(std::time::Duration::from_secs(600));}' > "$D/probe/c.rs"
rustc -o "$D/probe/claude" "$D/probe/c.rs" >/dev/null 2>&1 || { echo "rustc 실패"; exit 2; }
# 화면 시나리오용 가짜들 — 이름은 전부 claude(하네스 판정은 프로세스 이름), 화면만 다르다.
mkdir -p "$D/approval" "$D/trouble" "$D/spin"
printf '%s' 'fn main(){println!("Do you want to proceed?");println!("❯ 1. Yes");println!("  2. No");std::thread::sleep(std::time::Duration::from_secs(600));}' > "$D/approval/c.rs"
printf '%s' 'fn main(){println!("API Error: Connection error.");std::thread::sleep(std::time::Duration::from_secs(600));}' > "$D/trouble/c.rs"
printf '%s' 'fn main(){use std::io::Write;for i in 0..1500u32{print!("\r✻ Thinking… ({}s · ↓ 1.2k tokens)",i/2);std::io::stdout().flush().ok();std::thread::sleep(std::time::Duration::from_millis(400));}}' > "$D/spin/c.rs"
# OSC 7501 가짜 — Claude Code 2.1.347 이 보낸 바이트를 줄 입력마다 그대로 낸다.
# b: 배경 셸을 연 턴이 닫힐 때(루트 working「1 shell still running」+ 작업 자식 기록, done 없음)
# e: 배경 셸이 끝남(자식 지움 + done) · w: 자식 없는 루트 working
mkdir -p "$D/bg"
cat > "$D/bg/c.rs" <<'RS'
use std::io::{BufRead, Write};
fn main() {
    let send = |body: &str| { print!("\x1b]7501;{body}\x07"); std::io::stdout().flush().ok(); };
    for line in std::io::stdin().lock().lines() {
        match line.unwrap_or_default().trim() {
            "b" => {
                send("state=working:app=claude-code");
                send("state=working:app=claude-code:id=bkz2hp1jb:title=UnVuIHNsZWVwIDkwIHRoZW4gZWNobyBiZ2RvbmUgaW4gYmFja2dyb3VuZA==");
                send("state=working:app=claude-code:msg=MSBzaGVsbCBzdGlsbCBydW5uaW5n");
            }
            "e" => { send("state=clear:id=bkz2hp1jb"); send("state=done:app=claude-code"); }
            "w" => send("state=working:app=claude-code"),
            _ => {}
        }
    }
}
RS
for k in approval trouble spin bg; do rustc -o "$D/$k/claude" "$D/$k/c.rs" >/dev/null 2>&1 || { echo "rustc $k 실패"; exit 2; }; done

KASATERM_SESSION_FILE="$D/session.json" \
KASATERM_SETTINGS_FILE="$D/settings.json" \
KASATERM_WINDOW_FILE="$D/window.json" \
KASATERM_AUTORESTORE=fresh \
KASATERM_STUDENTS_DIR="$D/students" \
KASATERM_AUTOQUIT_MS=180000 \
KASATERM_STATE_LOG=1 \
KASATERM_MACHINES='[]' \
KASATERM_KASANET=off \
KASATERM_COLLAB_ROOT="$D/collab" \
KASATERM_PET_DIR="$D/pet" \
KASATERM_DEVICE_FILE="$D/device.json" \
KASATERM_WINDOW_SIZE=1200,800 \
TMPDIR="$D/tmp/" \
"$APPBIN" > "$D/app.log" 2>&1 &
# 앱은 stderr 가 tty 가 아니면 `$TMPDIR/kasaterm-app.log` 로 돌린다 — [state] 줄은 거기 쌓인다.
STDERR_LOG="$D/tmp/kasaterm-app.log"; LOG_FROM=0
APP=$!
trap 'kill $APP 2>/dev/null; wait $APP 2>/dev/null' EXIT
for _ in $(seq 1 80); do [ -S "$KASATERM_SOCKET_PATH" ] && break; sleep 0.25; done
[ -S "$KASATERM_SOCKET_PATH" ] || { echo "소켓이 안 떴다"; tail -20 "$D/app.log"; exit 1; }
sleep 2
PANE="$("$CLI" where 2>/dev/null | grep -o '%[0-9]*' | head -n 1)"
[ -n "$PANE" ] || { echo "pane 을 못 찾았다"; "$CLI" where; exit 1; }
export KASATERM_PANE_ID="$PANE"
echo "pane=$PANE"
"$CLI" tell --raw "$PANE" "$D/probe/claude"$'\n' >/dev/null
sleep 3

row() {
  # `board --local` 은 board_service 가 주기적으로 긁는 스냅샷이라 몇 초 늦을 수 있다 —
  # 그래서 기대값이 뜰 때까지 폴링한다(아래 expect).
  "$CLI" board --local --json 2>/dev/null | python3 -c '
import sys, json
want = sys.argv[1]
def walk(v):
    if isinstance(v, dict):
        a = v.get("address")
        if v.get("surface_id") == want or (isinstance(a, dict) and a.get("surface_id") == want):
            return v
        for x in v.values():
            r = walk(x)
            if r: return r
    elif isinstance(v, list):
        for x in v:
            r = walk(x)
            if r: return r
try:
    r = walk(json.load(sys.stdin))
except Exception as e:
    print("parse-error", e); sys.exit(0)
if not r:
    print("no-row"); sys.exit(0)
print(r.get("status"), "|", r.get("status_reason"), "|", r.get("attention_kind"), "|", r.get("waiting_for"))
' "$PANE"
}
FAIL=0
# expect <라벨> <기대 status> <기대 reason 조각(빈칸이면 무시)> <명령...>
expect() {
  local label="$1" want="$2" why="$3"; shift 3
  "$@" >/dev/null 2>&1 || echo "  (CLI 실패: $*)"
  # 반영까지 걸린 시간(ms) — 관측이 신호로 깨는지가 곧 이 숫자다(2026-09-18 「보드가 느리네」).
  local t0=$(python3 -c 'import time; print(int(time.time()*1000))') got="" ok=0
  local seen=""
  for _ in $(seq 1 80); do
    got="$(row)"
    case "$got" in
      "$want | "*"$why"*) ok=1; break ;;
    esac
    # 기대값이 오기 전에 보드가 보여 준 중간값 — 느린 단계의 원인이 여기 찍힌다.
    case "$seen" in *"$got"*) ;; *) seen="$seen
      ⋯ $(python3 -c 'import time; print(int(time.time()*1000)%100000)') $got" ;; esac
    sleep 0.1
  done
  [ -n "$seen" ] && [ "$ok" = 1 ] && printf '%s\n' "$seen"
  local dt=$(( $(python3 -c 'import time; print(int(time.time()*1000))') - t0 ))
  if [ "$ok" = 1 ]; then
    printf 'OK   %-28s %5sms → %s\n' "$label" "$dt" "$got"
  else
    FAIL=$((FAIL + 1))
    printf 'FAIL %-28s      → %s (기대 %s / %s)\n' "$label" "$got" "$want" "$why"
  fi
}
expect "fake claude(엔터 브리지)" working "enter bridge" true
# 브리지(4초)가 끝나길 기다린다 — 안 그러면 뒤 단계의 훅 신호와 브리지가 섞여 반영 시간이
# 브리지 만료 시각에 끌려간다(2026-09-18 실측: turn end 1.1초·reset 0.6초가 그것이었다).
sleep 1.5
expect "turn start (bypass)" working "hook turn open" "$CLI" turn start --permission-mode bypassPermissions
expect "attention permission" waiting "hook attention" "$CLI" attention --kind permission "Bash 승인"
expect "turn end" idle "turn closed" "$CLI" turn end
expect "turn start" working "hook turn open" "$CLI" turn start
expect "compact_start" working "precompact" "$CLI" turn compact_start
expect "compact_end" working "hook turn open" "$CLI" turn compact_end
expect "notify (Stop drain)" idle "turn closed" "$CLI" notify "✓ 완료" "작업을 마쳤어"
expect "turn start" working "hook turn open" "$CLI" turn start
expect "attention idle(턴 열림→무시)" working "hook turn open" "$CLI" attention --kind idle "60초 방치"
expect "turn reset" unknown "" "$CLI" turn reset
# ── 화면이 둘째 눈 — 훅 없이 화면만으로, 그리고 훅과 어긋날 때 ──
ctrlc() { "$CLI" tell --raw "$PANE" $'\x03' >/dev/null 2>&1; }
launch() { "$CLI" tell --raw "$PANE" "clear; $1"$'\n' >/dev/null 2>&1; }
# 셸 pane 은 보드 계약상 「unknown / live place」다(학생이 아니다) — 판정의 Idle(shell) 은 GUI 용.
expect "Ctrl-C → 셸" unknown "live place" ctrlc
expect "승인 위젯만(훅 없음)" waiting "screen approval" launch "$D/approval/claude"
expect "Ctrl-C → 셸" unknown "live place" ctrlc
expect "끊김 문구만(훅 없음)" idle "screen trouble" launch "$D/trouble/claude"
expect "Ctrl-C → 셸" unknown "live place" ctrlc
expect "스피너+박동만(훅 없음)" working "screen spinner" launch "$D/spin/claude"
expect "turn end 인데 화면은 돈다" working "screen spinner" "$CLI" turn end
expect "Ctrl-C → 셸" unknown "live place" ctrlc
# ── OSC 7501: 턴이 끝나고 배경 작업만 남은 칸은 쉬는 중 + 점선 ──
line() { "$CLI" tell --raw "$PANE" "$1"$'\n' >/dev/null 2>&1; sleep 0.3; }
bg_turn_closes() { line b; "$CLI" turn end; }
bg_ends() { line e; }
root_only_closes() { line w; "$CLI" turn end; }
# 칸 response_end.background — 칸 윤곽·배치도·목록 줄의 점선이 읽는 값.
dashed() {
  curl -s -m 3 "http://127.0.0.1:$(cat "$D/rig.mcp_port" 2>/dev/null)/term/panes" | python3 -c '
import sys, json
want = sys.argv[1]
d = json.load(sys.stdin)
rows = d.get("panes", d) if isinstance(d, dict) else d
print(next((str((r.get("response_end") or {}).get("background")) for r in rows if r.get("id") == want), "no-row"))
' "$PANE"
}
expect_dashed() {
  local label="$1" want="$2" got=""
  for _ in $(seq 1 30); do got="$(dashed)"; [ "$got" = "$want" ] && break; sleep 0.1; done
  if [ "$got" = "$want" ]; then printf 'OK   %-28s → background=%s\n' "$label" "$got"
  else FAIL=$((FAIL + 1)); printf 'FAIL %-28s → background=%s (기대 %s)\n' "$label" "$got" "$want"; fi
}
expect "7501 가짜 claude" working "enter bridge" launch "$D/bg/claude"
# 칸의 응답 종료 증거(response_end)는 대화 출처가 있어야 실린다 — 닫힌 턴 한 줄짜리 합성 기록을 묶는다.
# 기록에는 배경 작업이 없으니 점선은 7501 자식 기록만으로 서야 한다.
mkdir -p "$D/tx"; TX="$D/tx/7501f00d-0000-4000-8000-000000000001.jsonl"
printf '%s\n' '{"type":"assistant","message":{"stop_reason":"end_turn","content":[{"type":"text","text":"STARTED"}]}}' > "$TX"
"$CLI" bind-transcript "$TX" >/dev/null 2>&1 || echo "  (CLI 실패: bind-transcript)"
sleep 4.5
expect "turn start" working "hook turn open" "$CLI" turn start
expect "배경 셸 남기고 턴 닫힘" idle "osc7501 background" bg_turn_closes
expect_dashed "  점선" True
expect "배경 둔 채 새 턴" working "osc7501 working" "$CLI" turn start
expect "새 턴 닫힘" idle "osc7501 background" "$CLI" turn end
expect "배경 셸 끝·done" idle "osc7501 done" bg_ends
expect_dashed "  점선 걷힘" False
expect "자식 없는 루트 working" working "osc7501 working" root_only_closes
expect "Ctrl-C → 셸" unknown "live place" ctrlc
echo "실패 $FAIL 건"
echo "--- [state] 전이 로그(이 실행분) ---"
tail -n +"$((LOG_FROM + 1))" "$STDERR_LOG" 2>/dev/null | grep -E '^\[state\]' || echo "(전이 로그 없음)"
