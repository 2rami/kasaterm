# Lua — init.lua 와 `kasaterm-cli do`

카사텀은 Lua 5.4 를 앱 안에 싣는다. 쓰는 곳은 둘이다.

- **설정 파일 `init.lua`** — 단축키를 묶고(`kasa.bind`), 설정 값을 정하고(`kasa.set`), 칸에서 일어난 일에 반응한다(`kasa.on`).
  앱이 뜰 때와 `kasaterm-cli config reload` 때 불러온다.
- **스크립트 `kasaterm-cli do`** — 파일이나 한 줄 코드를 위에서 아래로 한 번 돌린다. `kasa.on` 손잡이나 타이머가 남아 있으면
  그동안 산다.

설정 파일은 없어도 된다. 바꾸고 싶은 것이 생기면 그때 만든다.

코드: 런타임은 `crates/kasa-lua`(`program.rs` Lua 상태와 `kasa` 표, `prelude.lua` 래퍼, `lib.rs` 설정 스레드·스크립트),
앱 쪽은 `app/kasaterm/src/lua_config.rs`(키 가로채기·설정 반영·소켓 창구), CLI 는 `crates/kasa-socket/src/cli/lua.rs`.

## 파일 자리

설정 폴더(`settings.json` 이 있는 폴더)의 `init.lua` 다.

| 기기 | 자리 |
|---|---|
| macOS·Linux | `~/.config/kasaterm/init.lua` |
| Windows | `%USERPROFILE%\.config\kasaterm\init.lua` |

`KASATERM_SETTINGS_FILE` 로 설정 파일을 옮긴 격리 앱은 그 옆의 `init.lua` 를 읽는다. 다른 파일로 나누려면 같은 폴더에 두고
`require("keys")`(→ `keys.lua`), `require("rooms.work")`(→ `rooms/work.lua`)로 부른다.

## 빠른 예

```lua
-- ~/.config/kasaterm/init.lua
kasa.bind("cmd+shift+\\", "pane.split", { direction = "down" })
kasa.set("cursor.shape", "bar")
```

```sh
kasaterm-cli config reload
# ~/.config/kasaterm/init.lua: 단축키 1 · 설정 1 · 손잡이 0
```

파일을 고쳐도 저절로 다시 읽지 않는다. `config reload` 로 부르거나, 키에 `config.reload` 동작을 묶는다.

## 오류

- `kasa.bind`·`kasa.set` 을 잘못 부르면 그 줄만 건너뛰고 나머지는 불러온다. 오류는 `init.lua:2: kasa.bind: …` 처럼
  파일과 줄 번호를 달고 토스트·앱 로그·`config reload` 출력에 나온다.
- 문법 오류처럼 파일 자체가 못 돌면 **앞에 불러온 설정을 그대로 둔다**(단축키·설정·손잡이 모두). 앱이 뜰 때 깨져 있었으면
  아무것도 묶지 않은 채로 뜬다. `config reload` 는 오류가 하나라도 있으면 1 로 끝난다.
- 모르는 설정 키는 오류가 아니라 경고다. 같은 파일을 이전 버전과 새 버전이 같이 쓸 수 있다.
- 손잡이·묶은 함수·타이머 안의 오류는 그 한 번만 실패하고 앱 로그(`[init.lua] …`)에 남는다. 묶은 함수 오류는 토스트로도 뜬다.

## 시간·메모리 상한

Lua 는 GUI 스레드가 아닌 전용 스레드에서 돈다. 키를 눌러도 GUI 는 Lua 를 기다리지 않으므로 Lua 가 멈춰도 화면은 안 멈춘다.
그래도 무한 고리가 Lua 스레드를 붙들지 못하게 상한을 둔다.

| 무엇 | 상한 |
|---|---|
| init.lua 불러오기 | 3초 |
| 묶은 함수·`kasa.on` 손잡이·타이머 한 번 | 3초 |
| `do` 스크립트의 맨 위 코드 | 30초 |
| Lua 상태 하나의 메모리 | 64MB |

`kasa.call`·`kasa.cli` 로 앱이나 CLI 를 기다린 시간은 세지 않는다. 상한을 넘은 오류는 `pcall` 로 잡아도 다시 던져진다.

## 보안

- Lua 는 사람 권한으로 돈다. 그래서 읽는 파일을 좁힌다: `require` 는 설정 폴더 안의 `.lua` 만 읽고(`..`·심볼릭 링크로 밖을
  가리키면 거절), `io`·`dofile`·`loadfile`·`os.execute`·`os.remove`·`os.getenv` 등은 없다. `load` 는 글 코드만 받는다.
  프로그램을 돌리려면 `kasa.pane.launch`(칸에서) 나 `kasa.cli`(kasaterm-cli) 를 쓴다.
- 설정을 바꾸는 길(`config.reload`)과 스크립트를 돌리는 길(`lua.run`·`lua.poll`·`lua.stop`)은 이 기기의 로컬 소켓에만 있다.
  HTTP 창구·카사넷·거울 칸으로는 부를 수 없다 — 다른 기기가 보낸 것으로 이 기기 설정을 바꾸거나 코드를 돌리지 못한다.
- `kasa.call` 안에서는 `lua.*`·`config.*` 를 부를 수 없다(Lua 스레드가 자기 자신을 기다리게 된다).
- init.lua 를 불러오는 동안(파일 맨 위)에는 `kasa.call`·`kasa.cli` 가 `nil, 이유` 를 돌려준다. 앱 조작은 묶은 함수·손잡이·
  타이머 안에서 한다.

## 단축키 — `kasa.bind(키, 동작 | 함수, 옵션)`

```lua
kasa.bind("cmd+shift+d", "pane.split", { direction = "down" })   -- 이름 붙은 앱 동작
kasa.bind("cmd+k", function(ctx) kasa.toast("지금 칸 " .. ctx.pane) end, { desc = "칸 번호" })
```

- **키 글자**: 수식 키를 `+` 로 잇고 마지막에 키. 수식은 `cmd`(`command`·`super`·`win`), `ctrl`, `alt`(`opt`·`option`),
  `shift`, 그리고 `mod` — 그 기기의 앱 단축키 수식(맥 ⌘, Windows·Linux Ctrl+Shift)이다. 한 파일을 여러 기기가 같이 쓸 때 쓴다.
  키는 `a`~`z`, `0`~`9`, `f1`~`f20`, `left`·`right`·`up`·`down`, `enter`·`tab`·`space`·`escape`·`backspace`·`delete`·
  `home`·`end`·`pageup`·`pagedown`, 그리고 `,` `.` `/` `;` `'` `[` `]` `\` `-` `=` `` ` ``. `+` 키는 `=` 로 적는다.
- 글자·이동 키는 `cmd`·`ctrl`·`alt` 중 하나와 함께만 묶는다(그 키를 칠 수 없게 되는 것을 막는다). `f1`~`f20` 은 홀로 묶을 수 있다.
- 묶은 키는 앱의 기본 단축키보다 먼저다. 기본 키(예: ⌘D)에 다른 것을 묶으면 기본 동작은 그 키에서 빠진다.
  키는 물리 자리로 본다(한글 자판이어도 `cmd+d` 는 ㅇ 자리).
- 아이콘 툴팁은 같은 표를 읽는다. 「좌우로 나누기」를 다른 키에 묶으면 툴팁이 그 키를 보여 주고, 기본 키를 다른 것에 쓰면
  툴팁에서 키가 빠진다.
- 웹 칸(브라우저)이 키를 쥐고 있을 때와 설정 방에서 글을 입력하는 중에는 먹지 않는다. 키를 누르고 있어도 한 번만 돈다.
- 함수는 `fn(ctx)` 로 불린다. `ctx.pane` 은 키를 누른 순간 초점이 있던 칸(`"%3"`), `ctx.key` 는 묶은 키 글자.
- `kasa.bind` 는 init.lua 를 불러오는 동안에만 쓴다. 같은 키를 두 번 묶으면 뒤의 것이 이긴다.

### 이름 붙은 동작

같은 동작이 메뉴 막대와 설정 「단축키」에도 있다. 설정에서 고친 키보다 init.lua 가 묶은 키가 먼저다.

| 동작 | 옵션 | 하는 일(기본 키) |
|---|---|---|
| `pane.split` | `direction` = `right`(기본)·`down` | 지금 칸 나누기(⌘D · ⇧⌘D) |
| `pane.reopen` | | 닫은 칸 되살리기(⇧⌘T) |
| `pane.next` · `pane.previous` | | 다음·앞 칸으로(⌘] · ⌘[) |
| `pane.focus` | `direction` = `left`·`right`·`up`·`down` | 그쪽 칸으로(⌥⌘방향) |
| `pane.swap` | `direction` | 그쪽 칸과 자리 바꾸기(⇧⌥⌘방향) |
| `tab.close` | | 탭 닫기(⌘W) |
| `room.new` | | 새 방(⌘T) |
| `room.goto` | `index` = 1~9 | N번째 방(⌘N) |
| `settings.toggle` | | 설정 열기·닫기(⌘,) |
| `renderer.refresh` | | 화면 새로고침(⇧⌘R) |
| `config.reload` | | init.lua 다시 불러오기 |
| `room.next` · `room.previous` · `room.rename` · `room.close` | | 다음·앞 방, 이름 바꾸기, 닫기 |
| `tab.new` · `tab.next` · `tab.previous` | | 새 탭(⌥⌘T), 다음·앞 탭(⌃⇥ · ⌃⇧⇥) |
| `pane.split.auto` · `pane.zoom` · `pane.balance` · `pane.close` | | 알맞은 쪽으로 나누기(⌘↩), 확대(⇧⌘↩), 크기 고르게, 닫기(⌥⌘W) |
| `palette.places` · `palette.commands` | | 방과 칸으로 가기(⌘P), 명령 찾기(⇧⌘P) |
| `find.open` · `find.next` · `find.previous` | | 찾기(⌘F), 다음·이전 찾기(⌘G · ⇧⌘G) |
| `pane.float` · `float.minimize_all` · `float.restore_all` | | 떠 있는 창으로 떼기(⌥⌘↩), 모두 접기(⌥⇧⌘↩), 모두 펴기 |
| `view.sidebar` · `view.activity` · `view.info` · `view.files` | | 사이드바(⌘/)·활동 보기(⌘.)·정보 칼럼·파일 트리 여닫기 |
| `window.fullscreen` · `memory.open` · `quick.toggle` · `app.toggle` | | 전체 화면(⌃⌘F), 메모리(⇧⌘M), 빠른 터미널, 앱 보이기·숨기기(뒤의 둘은 키를 정하면 어디서나 듣는다) |
| `memo.new` · `memo.front` · `memo.close_all` | | 새 메모(키를 정하면 어디서나 듣는다), 메모 모두 앞으로, 모두 닫기(맥) |

## 설정 — `kasa.set(키, 값)`

설정 화면의 같은 항목과 같은 길로 들어간다(값 검사·저장·뒤처리가 같다). init.lua 를 불러올 때마다 다시 넣고, 이미 같은 값이면
건드리지 않는다. 정한 값은 설정 화면 그 쪽 맨 위에 「init.lua에서 정함 — 커서 모양 bar · …」 로 보인다. 설정 화면에서 바꿔도
init.lua 를 다시 불러오면 init.lua 값으로 돌아간다. 줄을 지우면 마지막 값이 그대로 남는다(되돌리려면 화면에서 바꾼다).

| 키 | 값 |
|---|---|
| `theme` | 테마 키(`system`·프리셋·`custom:<slug>`) |
| `theme.accent` | 강조색 이름이나 `#rrggbb` |
| `theme.shape` | `rounded`·`sharp`·`pixel` |
| `theme.min_contrast` | `Off`·`Low`·`Default`·`High` |
| `font.ui` | `terminal`·`system`·설치 글꼴 이름 |
| `cursor.shape` | `block`·`bar`·`underline`·`frame`·`brackets`·`twin-rails`·`topline`·`corner-marks` |
| `cursor.thickness` | 커서 두께 px |
| `mouse.cursor` | `arrow`·`ibeam` |
| `tabs.position` | `side`(왼쪽 사이드바)·`right`(오른쪽 사이드바)·`top` |
| `pane.header` | `bar`·`handle` |
| `cwd` | `last`·`home`·폴더 경로 |
| `shell` | `""`(시스템 기본)·`/bin/zsh`·`/bin/bash`·셸 경로 |
| `editor.autosave_ms` | `0`·`1000`·`3000`·`10000` |
| `file_open.mode` | `builtin`·`app`·`terminal` |
| `agent.preferred` | `claude`·`codex` |
| `summon.mix` | `true`·`false` |
| `lid_away` | `true`·`false`(맥) |
| `lid_away.minutes` | `10`·`30`·`60`(맥) |

## 이벤트 — `kasa.on(이름, fn)`

```lua
kasa.on("pane.command_finished", function(ev)
  if ev.exit_code ~= 0 then kasa.toast(ev.pane .. " 실패 " .. ev.exit_code) end
end)
```

이벤트는 앱의 칸 이벤트 원천(`pane.events`, `docs/pane-events.md`)을 그대로 받는다. `ev` 는 `{seq, at_ms, pane, instance, kind, …}`
이고 이름은 `kind` 다. `"*"` 는 모든 이벤트. 첫 버전 이름: `pane.command_finished{block, exit_code, duration_ms, tui}`
(`exit_code` 는 모르면 nil — zsh 통합이 없는 셸), `pane.exited`, `pane.cwd_changed{cwd}`, `pane.notification{title, body}`.
`%N` 은 다시 쓰이므로 같은 칸인지는 `instance` 로 가른다. 손잡이는 파일을 불러오는 동안(맨 위)에만 단다. 이벤트 원천이 없는
옛 앱에서는 손잡이가 불리지 않고 로그에 한 번 알린다.

## 타이머

- `kasa.after(초, fn)` — 한 번. `kasa.timer(초, fn)` — 반복(0.05초 이상).
- 둘 다 `{id, cancel}` 을 돌려준다: `local t = kasa.after(5, f); t:cancel()`.

## 앱 부르기

### `kasa.call(메서드, 인자)`

`kasaterm-cli` 가 쓰는 소켓 메서드 디스패처를 그대로 부른다. 답 표 하나, 실패면 `nil, "이유"`(오류를 던지지 않는다).
메서드 목록은 `kasaterm-cli` 의 `system.capabilities` 와 `crates/kasa-socket/src/methods.rs` 다.

```lua
local r, err = kasa.call("surface.list", {})
```

### `kasa.cli(인자…)`

함께 실린 `kasaterm-cli` 를 이 앱 소켓으로 돌린다. 주소 풀기(`%3@기기`·`이름@기기`)처럼 CLI 쪽에서 하는 일은 이 길로.
`{ok, code, stdout, stderr, result}` 를 돌려준다(`result` 는 CLI 가 찍은 소켓 답의 result). 2분이 넘으면 끊는다.

```lua
kasa.cli("board", "--all")
kasa.cli({ "peek", "%3@nachoneko", "40" })
```

### 래퍼

모두 `kasa.call`·`kasa.cli` 한 번이고, 실패는 `nil, "이유"` 다. 칸은 `"%3"` 같은 이 기기 칸 id 다.

| 래퍼 | 메서드 | 답 |
|---|---|---|
| `kasa.pane.list()` | `surface.list` | 칸 목록 |
| `kasa.pane.split{pane, direction, focus}` | `surface.split` | 새 칸 id, 답 전체 |
| `kasa.pane.send(pane, text)` | `surface.send_text` | 글을 그대로 넣는다(끝에 `"\r"` 이면 Enter) |
| `kasa.pane.key(pane, key)` | `surface.send_key` | `enter`·`ctrl+c` 같은 키 |
| `kasa.pane.launch(pane, command, {cwd})` | `surface.launch` | 그 칸 셸 문법으로 명령을 지어 친다 |
| `kasa.pane.peek(pane, lines)` | `surface.peek` | 화면 글자 |
| `kasa.pane.capture(pane, path)` | `surface.capture` | 칸 스크린샷 경로 |
| `kasa.pane.focus(pane)` | `surface.focus` | |
| `kasa.pane.rename(pane, title)` | `surface.rename` | |
| `kasa.pane.close(pane)` | `surface.close` | |
| `kasa.room.list()` | `window.list` | 방 목록 |
| `kasa.room.new{machine, cwd}` | `window.new` · `kasaterm-cli window-new --on` | 기기를 주면 그 기기 자신의 새 방 |
| `kasa.room.switch(n)` | `window.switch` | 1 부터 센다 |
| `kasa.room.rename(pane, title)` | `window.rename` | 그 칸이 든 방 이름 |
| `kasa.summon{brief, beside, new_room, name, cwd, tab, machine}` | `kasaterm-cli summon` | 학생 소환 |
| `kasa.tell(to, text)` | `kasaterm-cli tell` | 영수증 |

이름은 공개 계약이다. 바꿀 때는 옛 이름을 별칭으로 한동안 남기고 이 표에 적는다. 래퍼가 부르는 메서드가 디스패처에 있는지,
래퍼·동작·설정 키가 이 문서에 다 실렸는지는 `crates/kasa-lua` 와 앱 시험이 확인한다.

### 그 밖

- `kasa.toast(글)` — 앱 토스트.
- `print(…)`·`kasa.log(…)` — init.lua 에선 앱 로그(`[init.lua] …`), 스크립트에선 `do` 를 친 터미널.
- `kasa.json.encode(값)`·`kasa.json.decode(글)`.
- `kasa.os` — `macos`·`windows`·`linux`.
- 스크립트에서만: `kasa.args`(인자 표), `kasa.machine`(`--machine`), `kasa.here`(`do` 를 친 칸), `kasa.stop(코드)`.

## 스크립트 — `kasaterm-cli do`

```sh
kasaterm-cli do ./layout.lua                    # 파일
kasaterm-cli do -e 'return kasa.pane.list()'    # 한 줄
kasaterm-cli do - < layout.lua                  # 표준입력
kasaterm-cli do greet.lua name=rex n=2          # 인자 → kasa.args (n 은 수, true·false 는 참거짓)
kasaterm-cli do greet.lua --args '{"name":"true"}'   # JSON 인자(@파일 도 된다)
kasaterm-cli do watch.lua --for 10m             # 손잡이가 남아 있어도 10분 뒤 끝
kasaterm-cli do rooms.lua --machine nachoneko   # kasa.machine — room.new·summon 의 기본 기기
```

- 스크립트는 앱 안에서 돈다(같은 런타임·같은 제약). CLI 는 넘기고, 끝날 때까지 출력을 물어 와 찍는다.
- 돌려준 값은 JSON 한 줄로 찍는다(`--json` 이면 들여 쓴다). 오류면 `오류: …` 를 찍고 1, `kasa.stop(n)` 이면 n 으로 끝난다.
- `kasa.on` 손잡이나 타이머가 남아 있으면 그동안 산다. Ctrl-C 로 CLI 를 끝내면 앱이 15초 안에 그 스크립트를 거둔다.
- `kasa.bind`·`kasa.set` 은 스크립트에서 아무 일도 하지 않는다(설정은 init.lua 만 바꾼다).
- `--machine` 은 스크립트를 그 기기로 보내지 않는다. 스크립트는 이 기기에서 돌고, `kasa.room.new`·`kasa.summon` 이 그 기기를
  기본으로 쓴다. 다른 기기 칸은 `kasa.tell("%3@기기", …)`·`kasa.cli("peek", "%3@기기")` 로 닿는다.

## 예시

### ⌘D = 오른쪽으로 나누고 테스트 돌리기

```lua
kasa.bind("cmd+d", function(ctx)
  local new = kasa.pane.split{ pane = ctx.pane, direction = "right" }
  if new then kasa.pane.launch(new, "cargo test") end
end, { desc = "나누고 테스트" })
```

### 칸 명령이 실패하면 Claude 칸에 보내기

```lua
-- init.lua: 늘 켜 둔다. 받을 칸은 이름@기기나 %N.
local helper = "시오"
kasa.on("pane.command_finished", function(ev)
  if ev.exit_code and ev.exit_code ~= 0 and not ev.tui then
    local screen = kasa.pane.peek(ev.pane, 40) or ""
    kasa.tell(helper, ev.pane .. " 에서 명령이 " .. ev.exit_code .. " 로 끝났다. 화면:\n" .. screen)
  end
end)
```

### 방 배치 스크립트

```lua
-- work.lua: kasaterm-cli do work.lua dir=~/src/app
local dir = kasa.args.dir or "."
local left = kasa.here
local right = kasa.pane.split{ pane = left, direction = "right" }
local bottom = kasa.pane.split{ pane = right, direction = "down" }
kasa.pane.launch(left, "nvim .", { cwd = dir })
kasa.pane.launch(right, "npm run dev", { cwd = dir })
kasa.pane.launch(bottom, "git status", { cwd = dir })
kasa.room.rename(left, "app")
return { left = left, right = right, bottom = bottom }
```

### 빌드가 끝나면 알리고 끝내기

```lua
-- kasaterm-cli do notify.lua pane=%4 --for 30m
local want = kasa.args.pane
kasa.on("pane.command_finished", function(ev)
  if ev.pane == want then
    kasa.toast(want .. " 끝 · 종료 코드 " .. tostring(ev.exit_code))
    kasa.stop(ev.exit_code or 0)
  end
end)
print(want .. " 을 기다린다")
```

### 설정과 키를 한 파일로 여러 기기에

```lua
kasa.set("tabs.position", "side")
kasa.set("cursor.shape", "bar")
kasa.bind("mod+r", "config.reload")
kasa.bind("mod+1", "room.goto", { index = 1 })
if kasa.os == "macos" then
  kasa.set("lid_away", true)
end
require("keys")   -- 같은 폴더의 keys.lua
```

## 학생이 사람 대신 init.lua 를 고칠 때

`skills/kasapane` 의 「Lua 설정」 절이 정본이다: 고치기 전에 파일을 읽고, 바꾼 줄만 고치고, `config reload` 로 오류가 없는지
확인하고, 무엇을 바꿨는지 사람에게 말한다.
