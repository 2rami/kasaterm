# 칸 claude 에 싣는 것

PC 앱이 칸의 claude 에 싣는 재료다. 앱 번들의 Resources(Windows 는 exe 옆)에 함께 들어간다. 경로는 번들 → 개발 실행의
`KASATERM_COLLAB_HOOKS_DIR` → 저장소 소스 순으로 찾는다. 사용자의 전역 Claude 설정은 바꾸지 않는다.

**훅은 쓰지 않는다**(2026-12-30). 상태 알리기, 막기, 덧붙이기는 `claude-mods/kasaterm-bridge` 가 앱에 묻는다. 계약은
[claude-mod-bridge.md](../../../docs/claude-mod-bridge.md) 다.

| 파일 | 하는 일 |
|---|---|
| `claude-mods/` | 칸마다 `--plugin-dir` 로 싣는 플러그인. 폴더를 더하면 모든 칸에 실린다 |
| `characters.json` | 기본 캐릭터 명단 |
| `kasaterm-agent-identity.py` | 칸이 뜰 때 캐릭터 정하기 |
| `kasaterm-tmux-swarm.py` | tmux 를 부르는 팀 기능을 칸 나누기로 잇기 |
| `kasacollab.py` | 이전 협업 CLI |

## 빈 파일

`kasaterm-*-guard.py`·`kasaterm-turn.sh` 처럼 아무 일도 하지 않는 파일은 훅을 빼기 전에 뜬 claude 의 몫이다. 칸의 셸은 앱을 업데이트해도
그대로 돌고, claude 는 뜰 때 받은 훅 경로를 끝까지 부른다. 파일이 없으면 그 칸에 턴마다 훅 오류가 뜬다. 그 claude 도 바뀐 플러그인은 바로
다시 싣는다. 2027-02 이 지나면 지운다.

## 시험

- 플러그인: `~/.local/bin/claude plugin test app/kasaterm/collab-hooks/claude-mods/kasaterm-bridge` (칸의 `claude` 는 옵션을 앞에 붙이는 래퍼라 진짜를 부른다)
- 막는 규칙: `cargo test -p kasa-socket claims pkill`, 답하는 창구: `cargo test -p kasa-http claude_hooks`
