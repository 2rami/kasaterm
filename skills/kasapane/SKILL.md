---
name: kasapane
description: 카사텀 칸 규칙 — 소환된 캐릭터도 사용자에게 직접 질문하고 완료 보고한다. 완료·막힘·결정 필요는 `kasaterm-cli done succeeded|failed|blocked|needs_approval '한 줄 요약'` 한 번. 일이 바뀌면 칸 이름도 바꾼다(`rename-window %N`). `⟦폰⟧·⟦태블릿⟧`엔 링크·이미지로 짧게 답한다. ⟦이름@기기⟧는 답이 필요한 부탁·질문만 `kasaterm-cli tell 이름@기기`로 답한다. 상태 보고·확인·감사에는 답장하지 않고 중계시키지도 않는다. 그림(캡처·GIF·SVG)은 `imgopen --block 절대경로`, 음성·영상·PDF·웹은 `mediaopen --block 경로|URL`의 블록과 링크를 낸다. 사용자 메모는 `kasaterm-cli memo`로 읽고 쓴다. 받은 일은 직접 한다. 시켰거나 독립 갈래가 여럿일 때만 `kasaterm-cli summon`으로 한 겹 나누고(조사 --tab) 소환된 칸은 다시 소환하지 않는다. 소환자는 보드로 검수하고 완료된 직접 소환 칸은 정리한다.
---

# Kasapane

설명의 규칙(완료 보고·폰·쪽지·결과물·분담과 정리)은 이 파일을 읽지 않아도 늘 지킨다. 칸 이름은 미니맵·보드가 지금 무슨 일인지
보여 주는 자리다. 사용자의 새 요청이 앞 일과 다른 일이면 그 턴 처음에 `kasaterm-cli rename-window $KASATERM_PANE_ID '지금 일'`
(열 자 안팎 업무명)로 자기 칸 이름을 바꾼다. 같은 일을 이어 가는 동안은 바꾸지 않는다. 승인·질문 창, 사용량 한도, 충돌은
저절로 알려지고 턴이 끝난 것만으로는 알리지 않는다. `⟦미러@기기⟧`로 끝나는 말은 그 기기의 미러 화면에서 보낸 것이다.

현재 작업의 주제 하나만 읽는다. 관련 없는 자료를 함께 읽지 않고, 이미 읽은 내용은 바뀌기 전까지 재사용한다.

| 지금 할 일 | 명령 | 같은 원문 |
|---|---|---|
| 캐릭터에게 일을 맡기거나 보고·쪽지 전달 | `kasaterm-cli guide collab` | [협업](collab.md) |
| 칸·방 조회, 만들기, 이름·배치·닫기 | `kasaterm-cli guide panes` | [칸 조작](references/panes.md) |
| 오래 실행되는 빌드·시험·서버 | `kasaterm-cli guide jobs` | [긴 잡](references/jobs.md) |
| 보여 줄 그림·캡처·음성·영상·PDF·웹 카드 전달 | `kasaterm-cli guide media` | [결과물](references/media.md) |
| 다른 기기로 세션 옮기기 | `kasaterm-cli guide transfer` | [이사](references/transfer.md) |
| 폰·다른 컴퓨터를 카사텀에 추가 | `kasaterm-cli guide devices` | [기기 추가](references/devices.md) |
| 카사텀 자체의 코드·화면 수정 | `kasaterm-cli guide develop` | [개발](references/develop.md) |
| 사람 대신 init.lua 고치기·Lua 스크립트 | `kasaterm-cli guide lua` | [Lua](references/lua.md) |

`guide`는 앱 연결 없이 현재 디렉터리와 무관하게 주제 하나를 출력한다. 이전 버전 CLI에 명령이 없으면 위의 같은 원문을 읽는다. 앱을 임의로 재시작하지 않는다.
명령의 옵션은 `kasaterm-cli --help`, 이동은 `kasaterm-cli machines move --help`에서 확인한다. 명령어 목록 전체를 미리 읽지 않는다.
