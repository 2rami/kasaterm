# 칸 이벤트 흐름과 기다리기

`kasaterm-cli events`·`wait`·`launch --wait` 의 계약. 학생이 옆 칸 명령의 끝을 `peek` 반복으로 긁던 자리를 대신한다.
본체는 `crates/kasa-pty/src/events.rs`(허브·물음 답), CLI 는 `crates/kasa-socket/src/cli/pane_wait.rs` 다.

## 이벤트

칸의 읽기 스레드가 그 자리에서 낸다. 번호(`seq`)는 앱 프로세스 하나에서 1부터 오르고, 최근 2048개만 들고 있다.

| kind | 필드 | 나는 때 |
|---|---|---|
| `pane.command_finished` | `block`, `exit_code`(없으면 `null`), `duration_ms`, `tui` | 셸 통합 OSC 133 `D`. `D` 없이 다음 `C` 가 오면 `exit_code:null` |
| `pane.exited` | — | 칸의 셸이 끝남(EOF). 거울 칸은 원본 세션이 정말 끝났을 때 |
| `pane.cwd_changed` | `cwd` | OSC 9;9 로 알린 폴더가 바뀜(칸의 zsh·PowerShell 통합이 프롬프트마다 알린다) |
| `pane.notification` | `title`, `body`(각 300자까지) | OSC 777 알림 |

모든 이벤트에 `seq`·`at_ms`·`pane`(칸 id)·`instance` 가 붙는다. 칸 번호(`%N`)는 비면 다시 쓰이므로 `instance`(세션마다 다른
번호)로 같은 칸인지 가른다 — 닫힌 칸이 되살리기 목록에서 늦게 내는 `pane.exited` 가 같은 번호의 새 칸을 끝내지 않게.
명령 원문·출력은 싣지 않는다. 필요하면 블록 id 로 따로 읽는다(`/term/blocks`).

새 종류는 `What` 에 변형 하나와 내는 자리 한 줄이다. 학생 상태 보고(OSC 7501)는 `agent.state_changed` 로 같은 식으로 붙인다 —
읽기 스레드 밖에서는 `lookup_session(id)` 의 `event_source()` 로 낸다.

## 물음 — `pane.events`·`collab.events`

```json
{"pane": "%3", "since": 41, "wait_ms": 15000, "text": "ready on"}
```

- `pane` 을 빼면 이 기기의 모든 칸. `since` 를 빼면 지금부터(지난 이벤트 없이 상태와 `last` 만).
- `since` 뒤 이벤트가 생기거나, 칸이 사라지거나, `text` 정규식이 뜨거나, `wait_ms`(소켓 최대 30초)가 지나면 답한다.
- `text` 는 칸 하나에만 건다. 셸 통합 칸은 도는 명령의 출력(블록)만 보고, 도는 게 없으면 새 명령이 시작되기를 기다린다 —
  지난번 실행이 화면에 남긴 「ready」에 속지 않게. 통합 없는 셸과 전체 화면 프로그램은 화면을 본다.

답:

```json
{"epoch": 1765700000000, "last": 42, "reset": false, "events": [ … ],
 "pane": {"id": "%3", "exists": true, "instance": 7, "integration": true, "mirror": false, "shell": "zsh",
          "alt_screen": false, "job": true, "block": {"id": 5, "running": true, "exit_code": null, "duration_ms": null, "tui": false}},
 "text": {"line": "ready on http://localhost:3000"}}
```

- 다음 물음은 `since: last`. 상태(`pane`)와 이벤트가 같은 번호로 이어져 그 사이에 빠지는 일이 없다.
- `reset:true` 는 `since` 가 이 프로세스 번호보다 앞섰거나(앱이 다시 떴다) 그 사이 이벤트가 밀려났다는 뜻이다. `epoch` 가
  바뀌면 앱이 다시 뜬 것이다.
- `integration` 은 OSC 133 표지를 본 적이 있다는 뜻이다. 없으면 종료 코드를 모르고 `job`(셸 아래 프로세스가 있나)으로만
  판정한다. 거울 칸처럼 프로세스 표를 못 보면 `job:null`.

다른 기기 칸은 보드 주소로 `collab.events {address, since, wait_ms, text}` / `GET /collab/events?params=…` 를 묻는다.
`peek` 와 같은 길(검증된 직통 → 명부 base → 관문 우회)이고, 그 기기가 칸 열쇠·신원을 다시 확인한 뒤 제 이벤트로 답한다.
관문 우회가 답 머리를 20초까지만 기다려 한 번에 10초까지만 기다린다. 이 기기의 거울 칸은 원본 바이트를 같은 읽기
스레드가 다시 읽으므로 거울 칸 id 로 이 기기에서 받는다(`pane.mirror:true`).

## CLI

| 명령 | 하는 일 |
|---|---|
| `events [--pane <칸>] [--since N] [--once] [--json]` | 끊을 때까지 한 줄씩 흘린다. `--once` 는 한 번 답하고 `last` 를 찍는다 |
| `wait <칸> [--for 30m] [--text '<정규식>'] [--json]` | 지금 도는 명령의 끝, 또는 글이 뜨기를 기다린다 |
| `launch <칸> --wait [--for 30m] [--json] [--] '<명령>'` | 띄우기 전 마지막 블록 번호를 적고, 그 뒤 블록의 `D` 를 기다린다 |

`<칸>` 은 `%N`(이 기기), `%N@기계`·`이름@기계`·`--address JSON`(보드 주소)이다. `launch` 의 `--` 뒤는 글 그대로 명령이다.

끝 코드는 `board --wait` 와 같다: 0 성공 · 1 실패 · 3 시간 초과 · 4 사라짐. 명령 자체의 종료 코드는 `--json` 의
`exit_code` 다. `--json` 답은 `{pane, outcome, exit_code, exit_known, block, duration_ms, line}` 하나다.

- 셸 통합(칸의 zsh)이 없는 셸(bash·fish·PowerShell·cmd)은 「셸 아래 프로세스가 사라짐」으로 끝을 판정하고
  `exit_known:false` 로 종료 코드를 모른다고 밝힌다. 그 판정마저 못 하는 칸(통합 없는 거울)은 `--wait` 를 거절한다.
- `wait` 를 부를 때 도는 명령이 없으면 1.5초 동안 막 시작하는 명령을 더 본다 — `tell --raw … --enter` 바로 뒤에 불러도 놓치지 않게.
- 전체 화면 프로그램(`tui`)이 도는 칸은 그 프로그램이 끝날 때까지 기다린다고 알린다. 학생 칸의 일 끝은 `board --wait` 다.
- `wait --text` 는 기다리던 명령이 글 없이 끝나면 1(실패)로 끝낸다.
- 갓 세운 zsh 칸은 첫 프롬프트 전이라 통합 표지가 없다. `launch --wait` 는 그 표지를 3초까지 기다렸다 띄운다.
