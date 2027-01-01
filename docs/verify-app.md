# 검증용 앱을 띄우고 거두는 법

프로젝트 지침(`CLAUDE.md`)의 「자율 테스트 우선」이 여기를 가리킨다. 검증용 앱을 띄우기 전에 읽어라.

## ⛔ 이 블록을 어기면 사용자 세션이 통째로 날아간다

2026-08-15 실측: 검증용 앱을 띄웠다가 `pkill -f "target/debug/kasaterm"` 으로 거뒀더니 **사용자 창의 pane 9개에서 claude 가 전부 종료**됐다(전부 "Resume this session with:" 를 남기고 셸로 돌아갔다). 원인은 둘 중 하나이고 **둘 다 아래 규칙 하나로 막힌다** — ①`pkill -f` 의 패턴이 의도보다 넓게 잡혔거나 ②새로 띄운 앱이 같은 `session.json` 을 읽어 **같은 세션 id 로 `claude --resume` 을 다시 열어** 먼저 열려 있던 쪽을 밀어냈거나. 사용자는 자기 창이 왜 비었는지 알 방법이 없다.

**띄울 때 — 세 개를 반드시 함께 준다.**

```bash
KASATERM_SESSION_FILE=/tmp/<네이름>-session.json \
KASATERM_SETTINGS_FILE=/tmp/<네이름>-settings.json \
KASATERM_WINDOW_FILE=/tmp/<네이름>-window.json \
KASATERM_AUTORESTORE=fresh \
KASATERM_STUDENTS_DIR=/tmp/<네이름>-students \
KASATERM_KASANET_KEY=/tmp/<네이름>-kasanet.key \
KASATERM_MACHINES='[]' \
KASATERM_AUTOQUIT_MS=120000 \
./target/debug/kasaterm > /tmp/<네이름>-app.log 2>&1 &
APP=$!                     # 거둘 때는 이 PID 만: kill $APP
```

- **`KASATERM_KASANET_KEY`** — 카사넷 기기 키. 본판 키(`~/.config/kasaterm/kasanet.key`)로 뜨면 다른 기기가 리그와 본판을
  한 기기로 본다. 빠뜨려도 위 격리 env 가 하나라도 걸려 있으면 이번 실행 전용 키로 뜨지만, 리그를 다시 띄워도 같은 id 여야
  하는 검증이면 이 줄로 고정해라. 카사넷을 아예 끄려면 `KASATERM_KASANET=off`.
- **리그 둘 사이 카사넷을 볼 때는 `KASATERM_KASANET_BIND=127.0.0.1:0` 도 걸어라.** 서명 안 된 디버그 앱이 `0.0.0.0` UDP 를
  열면 macOS 방화벽이 사람 화면에 묻기 창을 띄우고, 답하기 전까지 들어오는 UDP 를 막아 직통 대신 중계만 잡힌다
  (2026-09-29). 루프백에만 열면 창도 안 뜨고 직통이 선다. 루프백에 묶으면 공유기 UPnP 매핑·정리도 꺼진다 — 그것이 `0.0.0.0`
  UDP 를 열어 Windows 방화벽 창을 띄웠다(2026-11-16). 같은 Windows PC 의 리그 둘은 [screen-stream.md](screen-stream.md)
  「S3 리그」처럼 `127.0.0.2`·`127.0.0.3` 에 열고 `127.0.0.1` 고정 포트 중계를 앞에 둔다.
- **Windows 사람 PC 에서 리그 HTTP 를 `KASATERM_BIND=127.0.0.1` 로 띄우지 마라.** 사람 앱이 `0.0.0.0:8765` 를 쥐고 있어도
  Windows 는 더 좁은 주소 `127.0.0.1:8765` 를 다른 프로세스에 내준다 — 그러면 루프백으로 오는 거울·쪽지·앱 조작이 리그로 샌다
  (2026-11-19 집 PC 3분, 「target identity changed」). 방화벽 창도 피하려면 `KASATERM_BIND=127.0.0.2` 처럼 다른 루프백 주소를 준다.
  다만 다른 루프백 주소에 열면 칸의 API 주소(`ANTHROPIC_BASE_URL=http://127.0.0.1:<포트>/p/…`)와 PTY 쥐는 프로세스의 중계·곁 기록이
  `127.0.0.1` 로 부르므로 리그에 닿지 않고, 리그가 8765 를 잡았다면 사람 앱으로 간다. 그 길을 볼 때는 `KASATERM_BIND=127.0.0.1`
  에 `KASATERM_HTTP_PORT=0`(OS 가 고른 포트)을 함께 준다 — 사람 앱의 8765 와 겹치지 않고 루프백이라 방화벽 창도 안 뜬다.

- **`KASATERM_SESSION_FILE`·`KASATERM_SETTINGS_FILE` 은 선택이 아니다.** 안 걸면 검증용 앱이 사용자의 `~/.config/kasaterm/session.json` 을 읽고, **실행 중 5초마다 자기 상태로 덮어쓴다**. 설정 파일 쪽은 사용자가 손수 적은 계정 라벨을 하네스 값으로 덮은 전례가 있다. 실데이터가 있어야 화면이 성립하면 원본을 스크래치로 **복사**해 그걸 가리켜라 — 빈 파일을 가리키면 검증하려던 UI 자체가 안 뜬다.
- **`KASATERM_AUTORESTORE=fresh`** — 저장된 세션을 복원하지 않고 빈 창으로 뜬다. 사용자 pane 의 claude 세션과 같은 id 를 다툴 경로가 사라지고, 캡처가 복원 모달만 찍는 일도 없어진다.
- **`KASATERM_STUDENTS_DIR`** 로 그림 폴더를 격리한다 — 업로드·삭제를 검증하면서 사용자가 실제로 쓰는 `~/.config/kasaterm/students/` 를 건드리지 않는다.
- **`KASATERM_PET_DIR=/tmp/<검증>/pet`** 은 상태 피드(`board.json`·`overlay.json`·`inbox.jsonl`)와 읽는 앱의 `pet.pid` 자리를 가른다.
- **`KASATERM_WINDOW_FILE`** 도 빠뜨리지 마라. 안 걸면 검증용 앱이 자기 창 크기를 사용자의 `window.json` 에 적어 두고, 다음에 사람이 앱을 열 때 엉뚱한 크기로 뜬다(2026-08-31 실제로 덮었다 — 세션은 격리해 무사했는데 이 하나가 목록에 없었다).
- **`KASATERM_WINDOW_SIZE=<가로>,<세로>`** 도 건다. 앱은 이 값(또는 `_POS`)이 있어야 검증 실행으로 보고(`verification_run`)
  입력칸·첫 실행의 복사를 `KASATERM_TEST_COPY_PATH` 파일로 돌린다. 위 격리 env 만 걸면 리그의 복사가 사람 클립보드를 덮는다
  (2026-11-29 첫 실행 「설치 명령 복사」 시험에서 덮었다 — 되돌릴 수 없다).
- **`KASATERM_DEVICE_FILE=/tmp/<네이름>/device.json`** — 관문 계정 로그인 파일. 안 걸면 리그가 사용자의 `device.json` 을 읽어
  설정 「계정」이 사용자 계정으로 로그인된 화면으로 뜬다(2026-10-02). 로그인 전 화면을 보려면 반드시 건다.
- **`KASATERM_MACHINES='[]'`** — 사용자 명부(`machines.json`)를 안 읽게 한다. 안 걸면 리그가 명부의 기기마다 ssh 터널을 열고,
  저쪽에서 이쪽으로 오는 되돌아오는 길(`-R`)을 **사용자 앱과 같은 원격 포트**로 열어 다툰다(2026-09-29 실측: 한 기기는 거부됐지만
  다른 기기는 리그 쪽이 열렸다). 기기 칸(직통·빌드 다름)은 그래서 리그로 못 보고, 실기기에서 확인한다.
- **`KASATERM_COLLAB_ROOT`** 로 네이티브 앱의 `session_characters.json`(세션↔학생 바인딩)·bind 마커·`agent-roster/` 조회를 가른다. 안 걸면 본판 폴더를 **읽고 병합해** 쓰므로 검증 세션의 학생이 항목으로 늘 뿐 사람의 바인딩을 지우지는 않지만, 같은 cwd 의 같은 pane 번호(`%2`)가 본판 세션에 결합해 글리프가 남의 것을 보는 일이 생긴다. **수동 학생 선택 파일과 원본 셸 훅의 쓰기까지 격리하는 설정은 아니다** — 아래 「학생·대화 픽스처」를 따른다.
- ⚠️ **`KASATERM_SOCKET_PATH` 를 띄울 때도 주고, `kasaterm-cli` 를 부를 때도 줘라.** CLI 는 `$KASATERM_SOCKET_PATH > $CMUX_SOCKET_PATH > /tmp/cmux.sock` 순으로 붙고 **포트는 안 본다** — 리그를 다른 포트로 띄웠어도 CLI 에 이 변수를 안 주면 그 명령이 **사용자 앱으로 간다**(2026-09-03 실측: `split right` 이 사용자 창에 pane 을 만들었고, `send` 가 도는 학생의 입력창에 글자를 밀어넣었다). 앱 부팅 줄과 CLI 호출 양쪽에 같은 경로를 걸어라:
  `export KASATERM_SOCKET_PATH=/tmp/<네이름>/rig.sock` 를 먼저 하고 그 셸에서 둘 다 부르는 것이 가장 안전하다.
  ⚠️ **Windows 는 이 경로의 마지막 조각만 named pipe 이름(`\\.\pipe\rig.sock`)으로 쓴다** — 폴더가 달라도 이름이 같으면
  옆 학생 리그와 한 파이프다. 이름이 이미 있으면 앱은 `kasaterm-<pid>.sock` 으로 물러나고, CLI 는 남의 리그에 붙는다
  (2026-10-23: `rig.sock` 으로 친 한 줄이 옆 리그 칸에 들어갔다). 이름에 자기 이름을 넣고(`win-migrate-a.sock`),
  `[System.IO.Directory]::GetFiles("\\.\pipe\")` 로 내 리그가 그 이름을 잡았는지 확인한다.
- Windows 리그의 설정 파일은 BOM 없이 써라 — Windows PowerShell 5.1 `Set-Content -Encoding utf8` 은 BOM 을 붙이고, 앱은
  그 파일을 못 읽어 기본값(셸·셰임)으로 뜬 뒤 덮어쓴다. `[IO.File]::WriteAllText` 를 쓴다.
- **칸 안에서 띄운 리그는 칸의 `KASATERM_*` 를 물려받는다.** 앱은 부팅 때 물려받은 `KASATERM_TMUX_SHIM_DIR` 을 지운다 — 예전엔 `shim_inject:false` 리그가 그 값을 그대로 들고 있다가 설정 저장 때 사용자 앱의 shim(claude 래퍼·codex 계정 파일·학생 셰임)을 리그의 가짜 계정 경로로 덮어, 그사이 뜬 학생이 로그아웃 상태로 떴다(2026-11-16). 이전 버전으로 리그를 띄울 때는 `env -u KASATERM_TMUX_SHIM_DIR` 를 붙인다.
- **칸 안에서 claude·codex 를 따로 띄워 화면을 재 볼 때(격리 tmux 등)는 `env -i` 로 칸 환경을 걷어라.** 물려받은
  `KASATERM_PANE_ID` 로 그 실행이 내 칸 이름으로 학생·대화를 묻는다. 앱은 칸 터미널 밖 실행에 자리를 주지 않고 앉은
  학생을 빌려 줄 뿐이지만(`agent_identity.rs`), 그 실행의 훅이 알리는 대화 번호는 여전히 내 칸으로 간다. 2026-10-14 에는
  tmux 표본 넷이 칸 자리를 차례로 받았다 놓아 그 칸 학생 이름표가 비고 미니맵이 로고로 떨어졌다. 칸 tty 를 따지는 판정은
  macOS 만이다. 예:
  `env -i HOME="$HOME" USER="$USER" PATH=… TERM=xterm-256color KASATERM_SOCKET_PATH=/tmp/<네이름>/none.sock tmux -L <소켓> -f /dev/null new-session -d '<명령>'`
- 디스크 경고 카드는 `KASATERM_DISK_FAKE_FREE_GIB=<GB>`(남은 공간을 속인다)로 그린다. 격리 실행은 빌드 산출물을 지우지 않는다 — 정리를 볼 때는 `KASATERM_DISK_ROOTS=<임시 폴더>` 로 그 안만 치우게 한다([disk-guard.md](disk-guard.md)).
- 격리한 두 앱 사이의 실제 보드 주소·조건부 닫기를 검증할 때만 보는 쪽에 `KASATERM_TEST_BOARD_REMOTE=1`을 더한다. `KASATERM_MACHINES`는 직접 띄운 원본 리그의 루프백 주소만 명시하며, 본판 명부나 기기를 쓰지 않는다. 기본 격리 실행은 원격 보드 수집을 계속 끈다.
- 실제 Claude CLI의 `--restricted`·`--settings`는 대화형 `/config` 저장 위치를 격리하지 않는다. 별도 설정 프로필을 검증한 경우에만 옵션을 변경하고, 기본 인증 프로필을 쓰는 출력 시험에서는 설정 선택창을 보기만 한다.
- **화면을 판정할 때 `kasaterm-cli capture <pane>` 을 믿지 마라 — 원본 글자판이다.** 지금 보이는 방의 칸이면 창 프레임을 잘라 주지만, 안 보이는 방의 칸이면 `capture_pane_offscreen` 이라 `t.cells` 를 그대로 찍어(응답에 `"offscreen":true`), 렌더러가 화면을 만들며 하는 일(스크롤백 당김·입력창 붙잡기 같은 재구성)이 **안 보인다**. 칸 안 그림(kitty·OSC 1337)은 거기도 그린다 — 예전엔 빠져서 학생 얼굴 자리가 빈칸으로 찍혀 「그 칸만 그림이 안 나온다」로 오판했다(2026-10-06). 렌더 변경을 눈으로 확인하려면 `kasaterm-cli capture --window <path>`(창 프레임) 이나 `KASATERM_AUTOCAPTURE_MS`/`_PATH` 를 써라. 2026-09-03 에 이걸 몰라 "코드가 안 돈다"고 한동안 오판했다(계측을 심어 보니 값은 맞게 돌고 있었다).
- **리그 창이 다른 창에 가려져 있으면 `peek`·`capture` 가 몇 초 전 화면을 준다.** 격자는 프레임이 돌 때 PTY 에서 옮겨지는데, 가려진 창은
  다음 입력이 올 때까지 프레임을 거의 안 돈다(2026-10-02: Claude Code 는 클릭에 18ms 만에 다시 그렸는데 1.5초 뒤 `peek` 은 옛 화면이었다).
  앱이 무엇을 받고 무엇을 그렸는지는 pane 명령 앞에 입출력을 적는 pty 중계를 끼워 보고, 화면 판정은 다음 입력 뒤에 한다.
- **앱 자체 배너·토스트는 없다.** 격리 리그의 알림 전달은 OS 창을 띄우지 않는다. `KASATERM_NOTIFICATION_PROBE=1`을 더하면 `/tmp` 아래로 격리한 `TMPDIR/notifications.jsonl`에 제목·본문·클릭 목적지를 기록한다. `KASATERM_AUTONOTIFY_MS`와 `KASATERM_AUTOTOAST`로 학생 알림과 조작 피드백의 전달을 확인한다. 실제 설치본의 OS 알림은 시스템 알림 권한이 필요하며, 거부됐을 때 다른 앱이나 자체 배너로 우회하지 않는다.
  Windows 는 검증 실행·격리 env·cargo `target` 폴더의 exe 가 같은 조용한 실행이다. 토스트를 검증할 때만
  `KASATERM_NOTIFY_TOAST=1` — 설치본과 갈린 리그 신원(`com.kasa.kasaterm.rig`, 꺼진 앱을 띄우는 `LocalServer32` 없음)으로 낸다.
  끝나면 `HKCU\Software\Classes\AppUserModelId\com.kasa.kasaterm.rig` 를 지운다. 클릭은 사람 화면의 토스트를 누르지 말고
  등록된 활성화기(`{d79515d3-0e66-43c1-b6a6-aff9f85d594d}`)를 COM 으로 만들어 `Activate(aumid, launch 인자)` 로 흉내 낸다.
- **`TMPDIR` 도 리그 폴더로.** 앱은 stderr 가 tty 가 아니면 `$TMPDIR/kasaterm-app.log` 로 돌린다 — 안 가르면 리그 로그가
  사용자 앱 로그에 섞이고, `> app.log` 로 받은 파일은 비어 있다(2026-09-25). 소켓 경로는 104바이트 한도라 스크래치 폴더
  깊숙이 두면 `path must be shorter than SUN_LEN` 으로 소켓 서버가 안 선다 — `/tmp/<네이름>/` 처럼 짧게.
  Windows 는 `TMP`·`TEMP` 를 바꿔도 Git Bash 의 `/tmp` 가 사용자 TEMP 에 고정이라, 리그 칸에서 claude 를 띄우면 묶기 훅
  표식 `/tmp/kasaterm-bound-_<칸 번호>` 가 본판 같은 번호 칸의 표식을 덮는다(2026-10-23). 리그 뒤 그 파일을 지워라.
- **Windows Git Bash 의 `$!` 는 MSYS pid 다 — `kill $APP` 은 kasaterm.exe 를 못 끈다**(2026-10-23 실측: 「killed」라 찍혔는데
  리그 셋이 계속 살아 있었다). `cat /proc/$!/winpid` 로 Windows PID 를 받아 그 PID 하나만 `taskkill /PID <pid> /F`
  (MSYS_NO_PATHCONV=1)로 끈다. 격리 env 는 띄우는 스크립트 안에서만 걸리니, 다시 띄울 때도 반드시 그 스크립트로 —
  밖에서 실행 파일만 다시 띄우면 사용자 설정·세션·기기 신원으로 뜬다.
- **포트는 지정하지 마라.** 8765 가 사용자 앱 것이므로 새 앱은 알아서 다른 포트를 고른다. 그 번호는 로그에서 읽어라:
  `P=$(grep -o "HTTP on 127.0.0.1:[0-9]*" /tmp/<네이름>-app.log | tail -1 | grep -o "[0-9]*$")`
  - **Windows 에서 사용자 앱이 원격 접속(`remote.json`)으로 `0.0.0.0:8765` 에 열려 있으면 리그도 `KASATERM_BIND=0.0.0.0` 으로 띄워라.**
    리그가 `127.0.0.1` 로 열면 Windows 가 같은 8765 를 더 좁은 주소로 또 내줘 사용자 칸의 훅·tell 이 리그로 샌다(2026-11-03
    리그가 「HTTP on 127.0.0.1:8765」로 떴다). 리그는 `remote.json` 을 격리하지 않으니 env 로 정한다. 새 exe 경로는 방화벽
    「Windows 보안」 창을 한 번 띄울 수 있다. 로그의 포트가 8765 면 그 리그를 바로 거둔다.
- **색을 검증한다면 `NO_COLOR` 를 먼저 걷어내라.** claude code 의 셸 도구는 이 변수를 켜 두는데, 거기서 앱을 띄우면 앱을 거쳐 **pane 의 셸까지** 물려간다. 그러면 셸이 스스로 색을 끄고(PowerShell 7 은 `$PSStyle.OutputRendering` 이 `PlainText` 로 내려간다) 화면이 죄다 흑백으로 나온다 — 렌더러는 멀쩡한데 없는 버그를 쫓게 된다(2026-08-31 실제로 한 번 속았다). 의심되면 pane 안에서 `$PSStyle.OutputRendering` 과 `$env:NO_COLOR` 를 찍어 봐라: `Host` 와 빈 값이면 정상이다. claude 마커(`CLAUDE_MARKER_ENV`)와 달리 앱이 지워 주지 않는다 — 사용자가 일부러 켰을 수도 있는 값이라 터미널이 함부로 뺏으면 안 된다.

- **PTY 쥐는 프로세스는 사용자 앱에선 늘 켜져 있지만 검증 실행에선 기본이 꺼짐이다.** `KASATERM_PTY_HOLDER=1` 로 켠 리그는
  앱 밖에 프로세스를 하나 더 띄운다([pty-holder.md](pty-holder.md)).
  앱을 거둬도 그 프로세스와 셸은 남는다. 리그 폴더의 `pty-holder.pid` 에 적힌 PID 가 명령줄에 `--pty-holder` 와 리그 폴더를
  함께 가진 것을 확인한 뒤 그 PID 하나만 끈다. 셸이 없으면 1분 뒤 스스로 끝난다. Windows 는 그 프로세스가 리그 폴더의
  `holder\<버전>\kasaterm.exe` 복사본으로 돌고, 버전 전환 뒤엔 이전 버전이 자기 셸이 끝날 때까지 남는다(`list` 의 `holder_pid`). 버전 전환는 리비전이 다른 두 실행 파일을
  같은 리그 폴더로 번갈아 띄워 본다 — 같은 커밋을 두 번 구우면 버전 표식(`<버전>+<git 리비전>`)이 같아 갈아타지 않는다. 실행 파일을
  다른 폴더로 옮겨 띄우면 그 옆에 `kasaterm-cli` 도 함께 둔다. 없으면 칸 shim 에 CLI 가 안 깔려 PATH 의 설치본(이전 버전)이 잡힌다.
  claude 칸은 `shim_inject: false` 리그에서 본다 — 리그 칸의 협업 훅이 사람의 표식 파일을 건드리지 않는다. 붙은 칸의 API 연결은
  쥐는 프로세스의 중계로 간다([pty-holder.md](pty-holder.md) 「API 연결」). 앱 재시작 사이 스트림을 볼 때는 리그에
  `KASATERM_PROXY_UPSTREAM=http://127.0.0.1:<포트>`(루프백만 받는다)로 가짜 상류를 주고, claude 대신 같은 모양의 요청을 보내는
  시험 클라이언트를 쓴다 — claude 를 붙이면 사람의 실제 토큰이 가짜 서버로 간다. 격리 실행의 `gateway.log` 는
  `KASATERM_SETTINGS_FILE` 곁에 쌓인다.
- **쥐는 프로세스의 속도는 release 로, 직접 칸과 번갈아 잰다**(측정 틀은 [pty-holder.md](pty-holder.md) 「성능」). 두 가지에 속았다.
  ①키 에코를 4ms 간격으로 폴링하면 1ms 안쪽 차이가 통째로 4ms 로 보인다(0.6ms 와 1.0ms 가 0.6ms 와 5.8ms 로 찍혔다) — 0.2ms 로
  폴링하거나 고정 셸이 되돌림에 시각을 찍게 한다. ②버전이 다른 두 워크트리를 **같은 `CARGO_TARGET_DIR`** 로 번갈아 구우면 cargo 가
  다른 워크트리 소스로 만든 산출물을 신선하다고 보고 그대로 쓴다(지문이 워크트리 경로를 안 가른다 — 고친 함수가 없다는 컴파일
  오류로 드러났다). 기준 버전은 따로 된 target 에 굽는다.
- **`kasaterm` 실행 파일은 모르는 인자를 무시하고 앱으로 뜬다.** `--version` 같은 것을 격리 env 없이 쳐 보면 사람의 설정·세션으로
  앱이 통째로 떠 저장본을 복원하고(2026-12-14: 11초 동안 칸 21개를 복원), 꺼질 때 `window.json` 을 덮는다. 버전 확인은
  `strings <실행 파일> | grep <리비전>` 이나 리그의 `pty-holder.log`(`build …`)로 한다.

**거둘 때 — `pkill`·`killall` 을 쓰지 마라. 이름으로 죽이는 명령 자체가 금지다.** 위에서 잡아 둔 `$APP` 만 `kill` 하거나, `KASATERM_AUTOQUIT_MS` 로 스스로 끝나게 둬라. `tmux -C` 와 `/tmp/tmux-501` 도 공유물이라 같은 규칙이다.

**그래도 사용자 세션이 죽었다면 — 되살릴 수 있다.** 대화는 안 잃는다. `~/.config/kasaterm/session.json` 에 pane 마다 `session_id`·`model`·`effort` 가 남아 있으니, 그대로 재조립해 pane 에 다시 보내면 컨텍스트까지 그대로 이어진다(실측으로 9개 복구):

```bash
# session.json 의 leaf 를 훑어 pane 별로 한 줄씩 만든 뒤(내 pane 은 제외),
kasaterm-cli tell --raw "%N" "claude --resume <sid> --model '<model>' --effort '<effort>'"$'\n'
```

보내기 전에 `kasaterm-cli peek "%N"` 으로 그 pane 이 셸 프롬프트인지 확인해라 — claude 가 살아 있는 pane 에 보내면 그건 입력창에 글자를 밀어넣는 짓이 된다.

`/tmp/tmux-501` 을 지워야 할 만큼 상태가 꼬였다면, 지우기 전에 다른 pane 이 쓰는 중인지 `kasaterm-cli board` 로 먼저 확인해라.

1. **빌드/실행** — `cargo run -p kasaterm > /tmp/kasaterm-run.log 2>&1 &` (백그라운드)
2. **누르기** — `KASATERM_AUTOCLICKS="x,y;x,y"`(논리 좌표) · `_MS`(첫 클릭, 기본 6000) · `_GAP_MS`(사이, 기본 1200). `text:<글>` 항목은
   pane 격자에서 그 글자를 찾아 사람 손처럼 옮겨(호버) 누르고 90ms 뒤에 뗀다 — 창 배율이 실행마다 달라 px 를 미리 못 정하는 TUI 단추용
   (`KASATERM_AUTOCLICKS="text:학생 현황 ];text:메모 ]"`). `native:<글>` 은 같은 자리를 macOS 에서 **AppKit NSEvent 로 winit 뷰에**
   넘긴다 — winit 이 누름·뗌마다 먼저 내는 CursorMoved(칸이 안 바뀐 이동이라 앱은 끌기 `32` 로 알리지 않는다)와 수정키 갱신까지 사람 손과
   같고, 창 서버를 안 거쳐 사람 화면의 초점은 안 뺏는다. `x,y`·`text:` 는 `window_event` 를 직접 불러 그 단계를 건너뛴다.
   `opt:<글>`·`shift:<글>`·`cmd:<글>` 은 그 수정키를 쥔 `native:`, `drag:<글>><글>` 은 앞 글에서 눌러 뒷 글까지 끌고 뗀다(뒷 글이
   `top`·`bottom` 이면 대화 칸 본문 밖으로 끌어 0.9초 쥔다). 대화로 보는 칸은 원본 격자가 아니라 그 보기가 그린 격자에서 찾는다.
   글 대신 `@x,y`(논리 좌표)를 쓰면 그 자리에서 잡거나 놓는다(사이드바 방 카드에 놓기). `native:@x,y` 도 같아서, 올려야 생기는
   단추(파일트리 폴더 줄의 「셸을 이 폴더로」)를 사람 손처럼 옮겨 누른다. `handle:%N` 은 그 칸의 ⋮ 손잡이라
   머리 없는 칸을 통째로 끈다(`drag:handle:%1>@700,600`). `room:<번호>`는 이 기기 방 카드의 이름 줄, `device:<라벨>`은
   사이드바 기기 머리, `move:move`·`move:cancel`은 기기 간 이사 확인 카드 단추다. `row:%N`은 사이드바 목록의 그 칸 줄,
   `tab:%N`·`before:%N`은 그 탭 알약의 가운데·앞쪽, `header:%N`은 탭 옆 빈 머리(칸 통째 끌기),
   `edge:%N:<left|right|up|down|center>`는 그 칸 본문의 그 방향 자리, `middle`은 방 본문 한가운데다(칸을 통째로 끄는 동안엔
   남은 칸이 벌어져 자리를 채우므로, 합치기 과녁은 끌기 전 배치의 `edge:…:center`가 아니라 이것이다). 거울 칸은 **원본 번호**로 고른다 — 이쪽 번호는
   실행마다 다르고 원본 번호와 겹친다. `KASATERM_AUTOCLICKS_DRAG_MS=<ms>`면 `drag:`가 그동안 커서를 틱마다 옮기고
   닿은 뒤 0.6초 쥐었다 뗀다(녹화가 손의 움직임을 담는다).
   `hover:@x,y`는 누르지 않고 같은 AppKit 경로로 커서만 옮긴다. 툴팁 지연은 `KASATERM_AUTOCAPTURE_MS`에
   진입 뒤 500ms 전후의 시각을 쉼표로 지정해 비교한다.
   `resize:1183,681`은 격리 창의 논리 너비와 높이를 바꿔 운영체제의 창 크기 이벤트를 검증한다.
   `focus:main`은 OS 키 창을 바꾸지 않고 리그의 본창에 포커스 이벤트를 주입한다. 마우스를 따라 칸 초점이 이동하는지 볼 때 먼저 건다.
   `right:@x,y`는 winit 커서 이동·오른쪽 누름·뗌을 바로 넣어 우클릭 메뉴를 연다 — `mouseEventWithType:`로 만든 오른쪽 누름은
   버튼 번호가 0이라 winit이 왼쪽 클릭으로 읽고, AppKit 이동은 다음 틱에 와 누름이 옛 커서 자리에 떨어졌다(2026-12-16 기기 머리가 메뉴 대신 접혔다). 방 이름 변경 등 메뉴 진입은 실제 창 캡처에서 잰 좌표로 검사한다.
   `right:<이름>`(`right:row:%0`·`right:device:맥북`)은 위 이름 자리를 우클릭한다. 리그마다 배율(2.0·2.5)이 달라 캡처에서 잰 좌표가
   다음 실행에 어긋날 수 있으니 이름 자리를 먼저 쓴다. 맥 메뉴는 NSMenu 라 열린 메뉴는 `KASATERM_MACUI_CAPTURE_MENU_MS`로 찍고,
   항목은 `KASATERM_MACUI_MENU_PICK`으로 고른다(design.md B 「메뉴·툴팁」). 문서 창 「더 보기」는 `KASATERM_TEST_AUXE2E=more`
   (`KASATERM_TEST_AUXCAP_DIR`·`KASATERM_TEST_AUXDOC1`·`_DOC2` 함께)가 문서를 열고 그 단추를 누른다.
   **키**는 `KASATERM_AUTOKEYS="9000:text:hello;9500:alt+left;10000:cmd+c"`(앱 시작 기준 ms, `shift`·`ctrl`·`alt`·`cmd` +
   `left`·`right`·`up`·`down`·`home`·`end`·`backspace`·`enter`·`esc`·글자) — 같은 AppKit 길로 `forward_key` 까지 탄다.
   `drop:<경로>|<경로>` 는 파일을 놓은 것과 같은 `drop_file` 길이다(Finder 끌기 세션은 아니다). `cmd+v` 는 검증 실행에서
   `KASATERM_TEST_PASTE_FILES`(줄바꿈으로 나눈 경로)를 Finder 에서 복사한 파일로 읽는다 — 다른 기기 칸 올리기는
   [remote-file-drop.md](remote-file-drop.md) 「검증」.
   `tell --raw` 는 PTY 에 바로 써서 키 처리를 못 본다. 입력칸 ⌘C·⌘V 는 검증 실행에서 사람 클립보드 대신
   `KASATERM_TEST_COPY_PATH` 파일에 쓰고 `KASATERM_TEST_PASTE_TEXT` 를 붙인다(`lineedit::SystemClip`). ⚠️ 한가한 리그는 프레임을 드물게 돌아 예약 시각이 몇 초씩 밀리고 뒤
   걸음끼리 한 틱에 몰린다 — 옆에서 `kasaterm-cli peek` 을 0.25초마다 불러 깨워 두고, 걸음 사이를 넉넉히(수 초) 띄워라.
   ⚠️ `text:`·`native:` 의 px 는 클릭 판정 함수(`px_to_pane_cell`)로 거꾸로 구한 것이라 **그린 자리와 판정 자리가 어긋나는 버그는
   원리상 못 잡는다** — 그건 캡처에서 글자 위치를 재서 `x,y` 로 눌러 확인한다. 그리고 **사람이 누르는 배치를 그대로 세워라**:
   좁은 리그에선 Claude Code 옆 창이 아래에 붙어 단추가 pane 위쪽에 안 오니, pane 위 34px 를 헤더로 잡아먹던 판정(2026-10-06)이
   통과로 보였다 — 칸 폭 115 이상이면 오른쪽에 붙는다(`KASATERM_WINDOW_SIZE=2300,900` 두 칸). 팝오버·묶음 알약을
   연 채로 `kasaterm-cli capture --window` 로 찍는다. 좌표는 창의 논리 크기(물리 폭 ÷ 로그의 `scale=`) 기준이다 — 캡처 PNG 는 줄여 저장되니 비율로 옮긴다.
3. **스크린샷** — `KASATERM_AUTOCAPTURE_MS=8000` 로 N초 후 자동 캡처. 기본 경로 `$TMPDIR/kasaterm.png` (`KASATERM_AUTOCAPTURE_PATH` 로 변경). **판정은 `Read` 로 직접 본다** — 먼저 `sips -s format jpeg -s formatOptions 60 -Z 1200 <png> --out <jpg>` 로 줄여서 연다. 이미지는 대화에 박혀 매 요청마다 다시 전송되고 빼는 수단이 없다(2026-09-05: 한 세션에 47장 8.5MB 가 쌓여 32MB 벽에 걸렸다) — 볼 것을 정한 뒤 한 장씩. macOS `screencapture` 는 권한 막혀 안 됨 — 무조건 자체 캡처.
4. **자동 입력** — `KASATERM_AUTOSEND="claude" KASATERM_AUTOSEND_MS=6000`. send_bytes 직접 주입이라 **IME 조합 경로는 재현 못 함** — 한글 조합 버그는 사용자가 직접 타이핑해야 함 (`KASATERM_IME_DEBUG=1` 로 키 코드포인트 로깅).
5. **체감(스크롤·입력 지연)은 반드시 release** — `cargo run --release -p kasaterm`. 디버그 빌드는 원래 버벅임(debug=느림, release/.app=빠름). 디버그로 "느리다" 판단 금지.
6. **시각 확인** — 스크린샷 본 후 어색한 부분 직접 짚어내고 수정. "어때보여요?" 묻지 말고 너의 판단으로 다음 액션.

## 셸 편집·미리보기·미니맵 회귀

- Windows 셸 선택판은 위 격리 환경에 `KASATERM_AUTOSHELLMENU_MS=2500`을 더해 연다.
  `KASATERM_AUTOSHELLMENU_TARGET=window|tab|split`은 실제 새 방·탭·분할 요청 경로를 사용한다.
  방향키·Enter·Esc를 창 이벤트로 보내 선택·취소와 입력 누출을 대조하고, 기존 셸 유지와 `session.json`의
  탭별 `shell` 값을 확인한다. 좁은 창에서도 표시한 행만 클릭 영역을 갖는지 캡처한다.
  셸만 담은 격리 저장본의 재시작 검사는 `KASATERM_SERVER_RESTORE_TEST=1`과 `KASATERM_AUTORESTORE=restore`를 함께 준다.
  일반 검증 실행은 저장본을 읽지 않으며, 이 옵션도 에이전트 대화가 들어 있는 저장본은 받지 않는다.

- `python3 app/kasaterm/src/shell_edit/tests/zle.py`는 실제 zsh PTY로 줄 이동·선택 삭제·붙여넣기·클립보드·되돌리기와 낡은 좌표 보호를 확인한다. 사용자 rc·기록 파일을 사용하지 않는다.
- `python3 app/kasaterm/src/shell_edit/tests/complete.py`는 실제 zsh 로 Tab 완성 목록을 주고받고, `complete_native.py`는 실제 창에서 AppKit 키로 목록을 고르며 장면을 찍고, `mirror.py`는 앱 둘을 띄워 거울 칸에서 같은 것을 한다. 흐린 글자의 기록은 리그 폴더의 `shell-runs.tsv`에 미리 적어 둔다.
- macOS의 `python3 app/kasaterm/src/shell_edit/tests/native.py`는 AppKit 키·마우스로 같은 조작을 검증한다. `--user-prompt`는 실제 프롬프트 설정도 확인한다. 입력 내용과 클립보드·세션·소켓·캡처는 실행별 임시 폴더에 둔다.
- `python3 app/kasaterm/src/preview_frame/tests/native.py`는 그림(경로 ⌘클릭)·영상(카드 크게 보기)을 열고 초기 크기·제목줄 이동·모서리 조절·닫기(그림은 닫기 단추, 영상은 바깥 누름)를 검사한다. 그림은 어느 배율(1~2.5)에서도 85% 맞춤으로 열리게 2560px 픽스처를 쓴다 — 작은 그림은 제 픽셀 크기 창이라 배율마다 크기가 달라진다. 카드는 `KASATERM_TEST_CARDS_SHOWN=1` 로 펼쳐 둔다. `KASATERM_TEST_PREVIEW_FRAME_REPORT`는 격리 실행에서만 현재 미리보기의 위치·크기·재생 세대를 기록한다.
- `python3 app/kasaterm/src/sidebar_map/tests/native.py`는 번들 그림을 별도 폴더에 복사하고 방 높이·숨김 리그를 돌린다. 작은 프사 캐시가 다시 확대되지 않는지와 제목 영역은 실제 캡처도 확인한다.
- 네이티브 리그의 바이너리는 기본 `target/debug/kasaterm`이며 `CARGO_TARGET_DIR`를 지정하면 그 경로를 사용한다. 큰 글꼴 변경과 GPU 캡처는 디버그 빌드에서 오래 걸릴 수 있으므로 다음 조작과 충분히 간격을 두고, 마지막 캡처 이후에는 새 조작을 예약하지 않는다.

## 설정·첫 실행 화면 캡처

- `KASATERM_AUTOSETTINGS=<칸>`(appearance·general·claude…)과 `KASATERM_AUTOSETTINGS_MS=1500`으로 별도 설정 창을 연다.
  이 조합에서 `KASATERM_AUTOCAPTURE_MS`와 `KASATERM_AUTOCAPTURE_PATH`는 설정 창의 GPU 프레임을 찍는다. 작업 창을 찍으려면
  `KASATERM_AUTOCAPTURE_MAIN=1`을 추가하거나 격리 소켓에서 `surface.capture`를 부른다. macOS 신호등은 OS 창 캡처에서 확인한다.
  설정 창의 위치와 크기는 격리한 `KASATERM_WINDOW_FILE`의 `settings_window`에 저장된다. 격리 HTTP 소켓의
  `POST /settings/action`에 `{"action":"open-settings","id":"appearance"}`를 보낼 수도 있다. `open-character-settings`는 캐릭터 페이지를 연다.
- 묻는 칸은 `KASATERM_SIDEBAR_FIXTURE=1` 과 `KASATERM_AUTOWAIT="%2:blocked"` 에 `KASATERM_AUTOWAIT_ASK="글|초"` 를 더해 세운다. 기기 색은 격리 `settings.json` 의 `device_colors`·`device_tint*` 로 정한다.
- `KASATERM_AUTOSETTINGS_ACTION=automatic-update-toggle` 은 「앱 일반」의 「업데이트 자동 받기」 줄을 클릭 판정 자리 가운데에서 누른다.
  리그 `settings.json` 에서 `automatic_update_on_quit` 가 바뀌고 `update_channel` 이 지워졌는지 본다.
- 접힌 묶음은
  `KASATERM_AUTOSETTINGS_DISCLOSE=appearance,…`, 내림은 `KASATERM_AUTOSETTINGS_SCROLL=<px>`, 칸마다 쪽을 넘기며 다 찍는 것은
  `KASATERM_AUTOSETTINGS_TOUR=<폴더>` 다.
- `_SCROLL` 은 처음 잰 길이로 한 번만 잘린다 — `_DISCLOSE` 로 펼친 아래쪽까지는 못 간다. 투어는 칸마다 12쪽에서 멈춘다.
  긴 쪽 끝까지 봐야 하면 리그 `settings.json` 에 `{"ui_zoom": 0.6}` 을 미리 넣고 투어를 돌린다. 터미널 글자·커서는 `terminal`,
  창 투명도·칸은 `window` 쪽이다(2026-12-16).
- 첫 실행 안내는 작업 창의 오른쪽 패널에 그린다. `KASATERM_FORCE_ONBOARDING=show` 에 `KASATERM_AUTOONBOARDING_STEP=<묶음 번호>`(0 캐릭터 · 1 외형 · 2 에이전트 · 3 터미널 ·
  4 자주 쓰는 단축키)로 그 묶음을 펼치고, `KASATERM_AUTOONBOARDING_DETAILS=1` 이면 그 묶음의 접힌 줄(가져오기·터미널 글꼴)까지 연다.
- 가져오기 줄은 사람의 실제 Terminal·iTerm2 설정을 읽기만 한다. Ghostty 는 `XDG_CONFIG_HOME=<리그>/xdg` 아래 `ghostty/config`
  픽스처로 보인다 — 사람의 Application Support 설정도 함께 읽히니 화면에 그 값이 섞일 수 있다.

## 학생·대화 픽스처

**리그에서 학생 얼굴을 붙이려고 `/repersona`·`kasaterm-cli repersona`·학생 이름 런처를 호출하지 마라.**
2026-10-16 검증에서 `/repersona?sid=<검증 UUID>`가 본판 `~/.config/kasaterm/manual_characters.json`에
검증 UUID를 추가했다. `character.rs::manual_pick_path`는 HOME 아래 경로를 직접 쓰며
`KASATERM_COLLAB_ROOT`·`KASATERM_STUDENTS_DIR`·`KASATERM_SETTINGS_FILE`을 읽지 않는다.
세션·소켓·협업 루트가 전부 격리됐어도 이 쓰기는 본판으로 간다. `sid`만 빼도 안전하지 않다 —
GUI의 `repersona_pane`이 그 칸의 기존 sid를 수동 선택으로 기록한다. 학생 이름 런처도 내부에서 `/repersona`를 부른다.

가짜 하네스의 이름·그림·대화 상태는 다음 경로로 맞춘다. 실제 사용자 UUID나 프로세스는 빌리지 않는다.

1. 위 격리 부팅 환경을 유지하고 그림은 리그의 `KASATERM_STUDENTS_DIR`에 복사한다. 가짜 하네스를 **리그 칸 안에서** 실행하고
   그 자식의 실제 PID와 새 검증 UUID를 기록한다.
2. 그 리그 소켓에 짝인 `.mcp_port`에서 읽은 포트로 `POST /agent-identity`를 보낸다.
   쿼리는 `surface=<리그 칸>`, `sid=<새 검증 UUID>`, `character=<픽스처 학생>`, `pid=<가짜 하네스 PID>`다.
   **`resumed=1`은 넣지 않는다.** 다른 기기에서 이어 열 학생을 찾는 분기는 수동 선택 표식을 기록할 수 있다.
   새 대화 경로의 `prepare_agent_identity`는 수동 선택 표식을 쓰지 않고, 세션 바인딩을 격리 협업 루트에 쓴다.
   새 루트의 바인딩 위치는 `<KASATERM_COLLAB_ROOT>/sessions/session_characters.json`이다.
3. 화면 외에 보드·미러의 대화 신원도 필요하면 같은 UUID의 합성 transcript를 리그 폴더에 만들고,
   **같은 리그 소켓·협업 루트·칸 id를 준 CLI**로 `kasaterm-cli bind-transcript <합성 transcript 경로>`를 직접 부른다.
   Codex 파일명은 `rollout-<시각>-<검증 UUID>.jsonl` 형식이다. `/repersona`로 보완하지 않는다.
4. 응답 이름과 `/term/panes`의 신원을 확인하고, 검증 전후 본판 `manual_characters.json`이 바뀌지 않았는지 확인한다.
   이름이 안 보이면 원본의 바인딩·하네스 판정을 먼저 조사한다. 미러에 따로 학생을 재배정하지 않는다.

일반 `claude`·`codex` 래퍼의 정체성 요청도 `/agent-identity`를 쓴다. 칸 명부(`agent-roster/`)와 파일 잡기(`claims.json`)는
`KASATERM_COLLAB_ROOT` 아래에 쓴다.

## 배경 방 배치 동기화 리그

사용량의 개별 셸 종료는 격리 부팅에 `KASATERM_AUTOUSAGE_LIFECYCLE=1`을 더한다. 실제 셸을 새로 만들어
숨긴 기본 탭·보조 탭 각각의 종료와 복원, 문서를 함께 보관한 칸의 「열기」, 마지막 탭의 명시 종료를 확인한다.
`[usage-lifecycle] PASS case=0..3` 네 줄이 모두 필요하다. 세션 Arc를 붙든 채 실행이 끝나는지와 옛 EOF가
되살린 셸을 지우지 않는지도 대조한다. 사용량 상세 화면은 `KASATERM_AUTOPOPOVER=usage-cpu-owned`로
이 리그 소유 셸만 펼칠 수 있다. `devices`는 합쳐진 기기·업데이트 판을 연다.

배경 방 분할은 위 격리 부팅에 `KASATERM_AUTOWINDOWS=1 KASATERM_AUTOWINDOWS_MS=1000
KASATERM_AUTOFOREIGNSPLIT_MS=4000`을 더해 검사한다. `KASATERM_AUTOFOREIGNSPLIT=fleet`은 두 칸 일괄 배치다.
`[autoforeignsplit] PASS`는 트리뿐 아니라 공개 pane 소속·방 배치·변경 알림과 기존 방 초점·줌 보존을 확인한다.
원본 방을 전환하기 전에 `/term/panes`·`/windows`와 실제 미러 목록도 대조한다. 방을 한 번 열면 publication 누락이 가려진다.
미러 리그는 `KASATERM_MACHINES`에 직접 띄운 원본의 루프백 주소만 넣고,
`KASATERM_TEST_MIRROR_LABEL=<원본 이름> KASATERM_TEST_MIRROR_PANE=<배경 방 칸> KASATERM_TEST_MIRROR_ROOM=1`로
방 전체를 연다. 기기 목록 수집을 위해 사이드바를 켜 둔다(`sidebar_visible=false`로 부팅했다면
`KASATERM_AUTOTOGGLE_SIDEBAR_MS=500`). `KASATERM_TEST_MIRROR_ROOM`을 빼면 기존 단일 칸 미러 검증이다.

같은 원본 칸을 여러 방에서 비추는 구성원 동기는 `KASATERM_TEST_MIRROR_EXTRA_PANE=<다른 원본 방의 기준 칸>`으로
두 번째 보기 방도 연다. 원본에서 첫 방의 칸 하나를 두 번째 방으로 옮긴 뒤, 도착 방에 새 거울이 생겨도 출발 방의
옛 거울은 5초 유예 뒤 사라지는지 확인한다. 원본 칸·대화와 도착 방의 거울은 살아 있어야 한다.

미러 닫기는 위 리그에 `KASATERM_TEST_MIRROR_CLOSE_MS=4500`, `KASATERM_TEST_MIRROR_CLOSE_KIND=tab|pane|session|remote-room|remote-pane`을 더한다.
카사텀 확인 카드는 `KASATERM_TEST_MD_SCRIPT`의 `cap:<경로>`로 찍고, `pick:cancel` 또는 `pick:close`로 결정한다.
`reopen:`은 되살리기 경로를 실행한다. 원본 첫 탭·다중 탭 칸·방 전체, 취소·원본 완료 응답·신원 변경 거절,
혼합 로컬/미러 칸과 대기 중 새 탭 추가, 유예 시간 전후 되살리기를 모두 확인한다. 본판 세션으로 닫기·되살리기를 시험하지 않는다.
일반 셸은 `surface.close_idle_checked`로 원본에서 재검사한 뒤 확인 없이 닫힌다. 빈 셸·마지막 탭, 실행 중인 명령·셸 내장 명령,
바쁜 형제 탭이 섞인 칸·방, 오래된 주소·이전 버전 원본을 대조한다. 자동 검사 오류 뒤의 「다시 시도」도 일반 셸 검사로 돌아가야 한다.
`python3 app/kasaterm/src/mirror_close/tests/native.py`는 격리한 두 앱에서 이 경로를 확인한다. `second-cell` 사례는 다른 기기의 방을 둘째 칸으로 열 때 초점이 그 칸에 가는지도 본다. `--case idle-pane`처럼 한 사례만 고를 수 있고, `CARGO_TARGET_DIR`로 검증 바이너리 위치를 지정한다.

Claude·코덱스 거울의 기본 보기와 원본 크기 잡기는 `python3 app/kasaterm/src/mirror_render/tests/native.py`가 원본 하나(크기를
적는 가짜 Codex)와 보기 앱으로 확인한다. `default`는 풀스크린으로 열려 원본을 잡고 그려서 보기로 놓았다 다시 잡는지, `pair`·`same`은
보기 앱 둘이 번갈아 잡지 않고 이긴 쪽을 닫으면 원본이 제 크기로 돌아오는지, `wheel`은 대체 화면 앱에 휠이 닿는지 본다. 판정은 원본
PTY 가 받은 크기 기록으로 한다. `reclaim`(풀스크린 Codex 거울)·`reclaim-shell`(따로 띄운 zsh 원본의 셸 거울)은 크기가 다른 보기 앱
둘이 원본 크기를 주고받는다: 진 쪽의 「다른 기기 크기」 표시, 창 초점·창 위 포인터·표시 누르기·잠깨기로 되찾기, 다른 쪽이 방금
만졌을 때 포인터가 기다리는지, 포인터로 되찾은 것을 곧 빼앗기면 그 포인터가 다시 안 뺏는지, 아무도 안 만지는 동안 크기가
안 움직이는지, 표시가 깜빡이지 않는지 본다. 보기 앱은 `KASATERM_TEST_MIRROR_RECLAIM_DIR`(검증 실행에서만)의 `cmds` 새 줄
(`focus`·`blur`·`wake`·`hover <x비율> <y비율>`·`click-badge`)을 실행하고 거울의 크기·쥔 크기·표시를 `report.jsonl` 에 0.15초마다
적는다 — 리그는 시계가 아니라 이 보고를 보고 다음 걸음을 넣는다. 포인터·누름은 AppKit NSEvent 로 winit 뷰에 넣어 사람 화면의
초점을 안 뺏는다. 캡처는 `reclaim-1-a-lost`(진 쪽 표시)부터 `reclaim-4-a-badge-click`까지 남는다.

거울 방 탭 끌기는 `python3 app/kasaterm/src/pane_tabs/tests/native.py`가 같은 두 앱 구성으로 확인한다. 탭 꺼내기·첫 탭·제 칸 옆·
칸을 탭으로 합치기(탭 하나·여럿)·탭 순서·원본 멈춤을 보기 창에서 진짜 끌기로 하고, 판정은 보기 창이 아니라 원본의 `/term/panes`
(`tab_of`·`rect`)로 한다. `--frames`는 끌기를 4초로 늘려 걸음마다 보기 창을 `frames/`에 찍는다 — 디버그 버전은 한 장 찍을 때 메인 스레드를
1초쯤 잡아 촘촘히 찍으면 끄는 장면이 빠진다.

## 기기 간 드래그 이사 리그

위 격리 환경의 앱 둘을 루프백 기기로 연결하고 `KASATERM_SHELL=/bin/zsh`로 시작한다. 가짜 Claude·Codex는 위 학생 픽스처 규약을 지키고, `surface.turn`의 `end`와 실제 입력창(Claude 보더·❯, Codex 명시 배경·›, bracketed paste·입력 커서)을 출력한다. SID 바인딩만 먼저 알리고 입력창은 늦게 그리는 경우도 만든다. 이 지연 중에는 `/transfer/launch`·이사 결과가 성공하면 안 된다.

`/transfer/spawn`이 돌려준 `SessionIdentity`와 `input_revision`으로 `/transfer/launch`를 부른다. 빈 셸, 예약 후 초안 입력, 세대 교체, CLI 시작 직후 종료, 늦은 입력창을 확인한다. 전체 이사는 종료 시 마지막 JSONL 행을 flush하는 픽스처로 검사한다. 출발·도착 SID·방, 파일 마지막 행, 이사하지 않은 형제 탭의 동일성과 생존을 대조한다. 첫 탭·보조 탭 각각 이동과 도착 재개 중 출발 칸 닫기를 포함한다. 실제 CLI 재개 시간과 가짜 하네스 시간은 별도로 기록한다.

Windows 끼리(같은 PC 두 리그)는 `KASATERM_MACHINE_ID` 를 리그마다 다르게 주고, 출발 리그 명부(`KASATERM_MACHINES`)에 도착 리그의 루프백 주소와 `roots` 를 적는다. 도착 폴더는 이미 신뢰한 폴더의 하위로 고른다(새 폴더면 claude 가 신뢰 확인 창에서 멈춘다). 리그 셰임 폴더(`<리그 TEMP>\kasaterm-shim-<pid>\claude.cmd`)를 `--setting-sources project --strict-mcp-config --tools ""` 로 진짜 claude 를 부르는 래퍼로 덮으면 원본 훅·사용자 플러그인 없이 재개 줄이 그 래퍼를 탄다. 셰임 훅이 하던 신원 알리기·기록 묶기는 위 픽스처 2·3번(`/agent-identity`, `bind-transcript`)으로 대신한다. 훅이 없어도 끝난 턴의 기록을 묶으면 상태는 「쉼」이 된다(2026-10-23 꼬리 창 수정 뒤).

훅까지 재야 하면 래퍼에 `--settings <리그 셰임>\claude-hooks-settings.json` 을 더한다(사용자 설정은 여전히 `--setting-sources project` 로 뺀다). 이때 훅은 리그 밖에도 쓴다: agent-roster 는 홈(`~/.config/kasaterm/agent-roster/<cwd 이름>.json`)에, 묶기 표식은 Git sh 의 `/tmp`(리그 TEMP 가 아니라 **사용자 TEMP**)에 칸 번호 이름(`kasaterm-bound-_0`)으로 남아 같은 번호의 사용자 칸 표식을 덮는다. cwd 는 사용자 칸이 안 쓰는 리그 전용 폴더(신뢰한 폴더 하위, 예: worktree 의 `target\rigcwd`)로 하고, 끝나면 그 roster 파일과 내 대화 경로가 든 표식만 지운다.

`python3 app/kasaterm/src/drag_transfer/tests/native.py`는 방째 옮기기를 맥 리그 둘로 검사한다. `room`은 방 카드 이름 줄을
다른 기기 머리에 끌어 확인 카드의 「옮기기」를 누르고(`KASATERM_AUTOCLICKS`의 `drag:room:<번호>>device:<라벨>`·`native:move:move`),
`separate`는 같은 방의 두 대화를 CLI로 하나씩 옮긴다. 둘 다 도착 방 하나·방 이름·칸 이름·남은 빈 셸을 대조한다. 앱마다
`HOME`을 리그 폴더로 바꿔 대화 파일 자리까지 가르고, 가짜 Claude는 `/agent-identity`로 자리를 받은 뒤 `report-cwd`·`turn end`를
부른다(자리 없이 보낸 대화 번호는 셸 칸이라며 버린다).

대화 운반이 홈의 정본 경로를 요구하면 **이번 리그에서 만든 새 UUID 파일만** 만들고 정리한다. 사용자 세션을 복사해 이사시키거나 같은 UUID로 띄우지 않는다. 실제 Claude 측정은 `--safe-mode --restricted --strict-mcp-config --tools ""`로 훅·도구를 끈 새 대화로 하며, 별도 리그 소켓으로 바인딩한다. 원본 셸 훅·학생 이름 런처는 실행하지 않는다.

## KasaLite(터미널 고정 버전) 리그

`scripts/build-lite-app.sh` 가 굽는 `dist/KasaLite.app` 은 같은 바이너리를 `kasaterm-lite` 로 이름만 바꾼 것이다. 부팅에서
`apply_lite_env`(main.rs)가 위 격리 env 를 **전부 스스로** 건다 — 뿌리는 `KASATERM_LITE_ROOT`, 없으면 `~/.config/kasaterm-lite`.
그래서 리그는 뿌리 하나만 주면 된다:

```bash
KASATERM_LITE_ROOT=/tmp/<네이름>-lite KASATERM_NO_FOCUS=1 dist/KasaLite.app/Contents/MacOS/kasaterm-lite \
  > /tmp/<네이름>-lite.log 2>&1 &
APP=$!
export KASATERM_SOCKET_PATH=/tmp/<네이름>-lite/lite.sock     # CLI 도 같은 소켓으로
```

- 본판 pane 안에서 띄워도 된다 — `apply_lite_env` 가 `KASATERM_SOCKET_PATH`·`KASATERM_TMUX_SHIM_DIR` 상속을 **조건 없이** 덮는다.
- lite 는 HTTP 서버(8765)·자기설치·마커 청소·온보딩·계정 복구를 타지 않는다. 사후에 `~/.config/kasaterm/` 해시가 그대로인지,
  `$TMPDIR/kasaterm-selfinstall.log` 가 안 생겼는지로 확인한다. 로그는 `$TMPDIR/kasaterm-lite-app.log`.
- shim 은 최소(rc 셋 + `kasaterm-cli`)라 pane 에서 `which claude` 가 **진짜** claude 여야 하고 `which kasaterm-cli` 는
  `$TMPDIR/kasaterm-lite-shim-<pid>/` 여야 한다.

## 업데이트 리그(Sparkle 실제 흐름)

새 버전 줄·위쪽 알림·다시 켜기를 바꿨으면 실제 Sparkle 로 돌려 본다. `scripts/update-rig.py` 가 설치본을 뼈대로 격리 번들
두 버전(0.0.1·0.0.2, 번들 id `com.kasa.kasaterm.updaterig`, 시험 EdDSA 키)과 그 키로 서명한 로컬 피드를 만든다. 앱은
`KASATERM_UPDATE_RIG_FEED`(루프백만)가 있으면 설치 위치 검사 없이 Sparkle 을 켜고 그 피드를 본다.

```bash
python3 scripts/update-rig.py --root /tmp/<네이름>-up --binary target/debug/kasaterm   # port·피드 주소를 찍는다
(cd /tmp/<네이름>-up/serve && python3 -m http.server <port> --bind 127.0.0.1 > ../http.log 2>&1 &)
cd /tmp/<네이름>-up && source rig.env && export KASATERM_UPDATE_RIG_SHOTS=$PWD/shots KASATERM_UPDATE_RIG_PRESS_MS=3000 \
  KASATERM_AUTOSEND="sleep 600" KASATERM_AUTOQUIT_MS=60000 && mkdir -p shots
app/kasaterm-rig.app/Contents/MacOS/kasaterm > run.out 2>&1 &
APP=$!
```

- **캡처** — `KASATERM_UPDATE_RIG_SHOTS` 면 단계가 넘어갈 때마다 앱 프레임을 `NNN-card.png` 로 남긴다(맥 위쪽 알림은 AppKit 이라 안 찍힌다 — 아래)
  (진행 값만 바뀌면 같은 단계다).
- **누르기** — `KASATERM_UPDATE_RIG_PRESS_MS` 면 단계가 그만큼 그대로일 때 카드의 주 단추를 누른다(받기 → 다시 켜기). `KASATERM_UPDATE_RIG_BUTTON=받기`
  처럼 이름을 주면 그 단추만 누르고 다른 단계는 기다린다 — 받기만 누르고 `AUTOQUIT` 종료로 끝내면 Sparkle 이 끌 때 설치해 다시 켜지 않고
  받기·확인·설치를 본다(2026-11-18: 0.0.1 → 0.0.2). `KASATERM_AUTOSEND="sleep 600"` 으로 일하는 창을 만들면 준비된 카드가 끊길 일을 보인다.
- **판정** — `[update-rig] 카드 … 누름` 로그, `http.log` 의 appcast·dmg 요청, `app/kasaterm-rig.app` 의 `CFBundleVersion` 이 0.0.2 로 바뀌었는지,
  다시 켜졌다면 부모가 launchd(ppid 1)인 새 프로세스.
- **받아 둔 사이 더 새 버전** — `scripts/update-rig.py … --later` 는 0.0.3 도 굽는다. 0.0.2 를 받은 뒤 `serve/appcast-later.xml` 을 `appcast.xml` 로 덮으면
  리그는 3초마다 피드를 다시 봐 0.0.3 으로 갈아탄다. 판정은 앱 로그의 `[sparkle] 0.0.2 대신 더 새 버전 0.0.3` 과 `AUTOQUIT` 뒤의 `CFBundleVersion`(0.0.3).
- 업데이터 없이 흐름만 볼 때는 dev 빌드에 `KASATERM_FAKE_UPDATE=<버전>` 을 준다 — 켠 뒤 한 번 찾음이 서고(`KASATERM_FAKE_UPDATE_QUIET=1` 이면
  안 세운다, `latest` 면 최신으로 답한다), 단추마다 받는 중(2초) → 준비됨 → 설치 중 → 바뀌었어요로 넘어간다. 가짜 피드도 리그 설정의
  자동 받기를 따른다(값이 없으면 켬이라 찾자마자 받는다 — 묻는 길을 보려면 리그 `settings.json` 에 `"automatic_update_on_quit": false`).
  `KASATERM_UPDATE_RIG_PRESS_MS` 는 위쪽 알림의 주 단추를, `KASATERM_UPDATE_ROW_PRESS="1500:check,4000:download,9000:idle"` 은 설정
  「앱 일반」 새 버전 줄의 그 단추(check·download·later·skip·cancel·relaunch·idle·stop·close)를 그린 자리 가운데로 누른다.
- **저절로 다시 켜기 판정** — 검증 실행에서만 듣는 손잡이로 사람 화면을 안 건드리고 조건마다 본다: `KASATERM_SIGHT_PROBE=hidden|shown`(창이
  안 보임·보임), `KASATERM_LID_PROBE=<파일>`(내용 `closed` 덮개·`asleep` 화면 잠), `KASATERM_HANDS_OFF_PROBE=<초>`(이 맥을 안 만진 시간, 없으면 0). 일하는 창은
  `KASATERM_AUTOSEND="sleep 600"`, 학생은 이름이 `claude` 인 잠자는 바이너리를 `tell --raw` 로 띄우고 `KASATERM_PANE_ID` 로 `turn start`·
  `attention --kind permission`(「학생·대화 픽스처」). 안 쓴 지 5분을 기다리지 않으려면 `KASATERM_HANDS_OFF_PROBE=300` 을 준다(`hidden` 만 주면 실제로 5분 뒤에 켠다). 다른 기기에서
  치는 것은 그 칸의 `/term/ws` 에 바이너리 프레임을 보내 흉내 낸다. 판정은 앱 로그의 `[update] 손을 뗀 지 오래라 다시 켜기`(창이 안 보일 때는 「창이 안 보인 지 오래라」). 2026-12-17 결과: 안 보임 → 켬,
  보임·덮개·화면 잠·전체 화면·도는 명령·일하는 학생·승인 기다리는 학생 → 기다림(일·전체 화면이면 알림이 묻는다), 덮개를 열거나 학생이 끝나면 곧 켬.
- 맥 위쪽 알림은 AppKit 뷰라 `KASATERM_AUTOCAPTURE` 의 GPU 프레임에 안 찍힌다 — 창 서버 캡처(`KASATERM_MACUI_CAPTURE_MS`, 「공통 바탕」)나
  ScreenCaptureKit 창 녹화로 본다.
- ⚠️ **다시 켜는 길은 사람 화면에 OS 창을 띄울 수 있다.** 다시 켜진 리그는 LaunchServices 가 띄워 TCC 책임자가 리그
  자신이다. 셸이 `~/Desktop` 같은 보호 폴더에서 뜨면 「kasaterm-rig 의 데스크톱 접근」 창이 뜨고, 리그는 굽을 때마다
  ad-hoc 서명이 바뀌어 매번 다시 묻는다(2026-10-02 세 번 띄웠다). 리그 설정에 `default_cwd` 를 박아 두었지만, 같은 경로에
  다시 구운 번들은 LaunchServices 가 옛 Info.plist 를 기억해 `LSEnvironment` 가 어긋날 수 있다. 다시 켜기까지 볼 일이
  아니면 [나중에] 길로 끝내라.
- 다시 켜진 리그의 `TMPDIR` 은 LaunchServices 가 사용자 값으로 덮는다 — 그 로그는 본판 `$TMPDIR/kasaterm-app.log` 에
  이어 붙는다(이어쓰기라 본판 기록은 안 깨진다). 리그 `AUTOQUIT` 으로 오래 남지 않게 한다.
## 사이드바 폭 검증

위 격리 부팅 환경을 모두 유지한 release 앱에 다음 옵션을 더한다. `KASATERM_WINDOW_SIZE` 검증 모드는 저장된 창 UI 폭을 읽지 않으므로, 폭 변경은 아래 하네스가 실제 경계 드래그 이벤트로 수행한다.

```bash
KASATERM_WINDOW_SIZE=1600,1000 \
KASATERM_AUTOSPLIT=hhhhh KASATERM_AUTOSPLIT_MS=1000 \
KASATERM_SIDEBAR_FIXTURE=1 \
KASATERM_SIDEBAR_SAMPLE_MS=3500 \
KASATERM_AUTOSIDEBAR_DIR=/tmp/<네이름>/sidebar-shots
```

- 모두 펼치기·접고 펴기 각각 140→240→360→520→140px로 끌고, 첫 칸을 실제 클릭한다. 6.5초부터 시작해 약 21초에 끝나므로 `KASATERM_AUTOQUIT_MS`는 30000 이상으로 준다.
- 단계별 PNG와 JSON의 실제 폭·행/지도/별도창 사각형·스크롤 범위·`hits_within_width`·`clicked_expected_pane`을 확인한다. PNG는 위 규칙대로 줄여 한 장씩 본다.
- `KASATERM_AUTOSIDEBAR_EXTRAS=1`이면 검증 앱의 마지막 칸 하나를 보관하고 둘을 별도창으로 떼어 같은 사이클을 반복한다. 실제 사용자 세션에는 적용하지 않는다.
- 학생·원격 기기는 표시용 픽스처다. 실기기 연결 성공이나 원격 실행 성공의 증거로 쓰지 않는다.

## 에이전트 앱 조작

`CARGO_TARGET_DIR=<검증 타깃> python3 app/kasaterm/src/app_control/tests/native.py`는 사용자 데이터와 다른 세션·설정·기기·소켓에서 셸 두 개만 복원한다. CLI inspect/restore, HTTP 대상 불일치, 오래된 revision, 자동 복원과 저장본 누락 실패, 개발 실행의 재시작 거부를 검사하고 전후 창 캡처를 남긴다. `KASATERM_TEST_CONTROL_RESTORE`는 기존 `KASATERM_SERVER_RESTORE_TEST`의 완전 격리 조건에서만 부팅된 작업을 만든다. 설치본 종료·LaunchServices 재기동은 이 리그에서 하지 않으며 기존 `app_restart`의 가짜 앱 도우미 시험으로 검사한다.
