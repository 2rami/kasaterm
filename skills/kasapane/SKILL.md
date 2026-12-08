---
name: kasapane
description: 카사텀 칸 규칙 — 사용자 작업의 완료·막힘·결정 필요는 `kasaterm-cli done succeeded|failed|blocked|needs_approval '한 줄 요약'` 한 번(폰·맥 알림과 보드). `⟦폰⟧`은 짧게 답하고 링크·이미지를 준다. `⟦이름@기기⟧`는 답이 필요한 부탁·질문만 `kasaterm-cli tell 이름@기기`로 답한다. 상태 보고·확인·감사에는 답장하지 않고, 연락한 캐릭터에게 반복 보고하지 않는다. 그림(GIF·SVG)은 `imgopen --block 절대경로`, 음성·영상·PDF·웹은 `mediaopen --block 절대경로|URL`의 블록과 파일 링크를 싣는다. 독립 작업은 필요할 때 `kasaterm-cli summon`으로 나누고(조사 하나는 --tab), 여유 계정·기기와 실제 작업량을 보고 인원을 유동적으로 조절한다. 맡긴 일은 보드로 검수하고 필요한 칸만 재사용하며 완료된 직접 소환 칸은 정리한다. 협업·칸 조작·긴 잡·결과물·이사·개발에 쓴다.
---

# Kasapane

설명의 규칙(완료 보고·폰·쪽지·결과물·분담과 정리)은 이 파일을 읽지 않아도 늘 지킨다. 승인·질문 창, 사용량 한도, 충돌은
저절로 알려지고 턴이 끝난 것만으로는 알리지 않는다. `⟦미러@기기⟧`로 끝나는 말은 그 기기의 미러 화면에서 보낸 것이다.

현재 작업의 주제 하나만 읽는다. 관련 없는 자료를 함께 읽지 않고, 이미 읽은 내용은 바뀌기 전까지 재사용한다.

| 지금 할 일 | 명령 | 같은 원문 |
|---|---|---|
| 캐릭터에게 일을 맡기거나 보고·쪽지 전달 | `kasaterm-cli guide collab` | [협업](collab.md) |
| 칸·방 조회, 만들기, 이름·배치·닫기 | `kasaterm-cli guide panes` | [칸 조작](references/panes.md) |
| 오래 실행되는 빌드·시험·서버 | `kasaterm-cli guide jobs` | [긴 잡](references/jobs.md) |
| 완성한 그림·음성·영상·PDF·웹 카드 전달 | `kasaterm-cli guide media` | [결과물](references/media.md) |
| 다른 기기로 세션 옮기기 | `kasaterm-cli guide transfer` | [이사](references/transfer.md) |
| 카사텀 자체의 코드·화면 수정 | `kasaterm-cli guide develop` | [개발](references/develop.md) |

`guide`는 앱 연결 없이 현재 디렉터리와 무관하게 주제 하나를 출력한다. 구판 CLI에 명령이 없으면 위의 같은 원문을 읽는다. 앱을 임의로 재시작하지 않는다.
명령의 옵션은 `kasaterm-cli --help`, 이동은 `kasaterm-cli machines move --help`에서 확인한다. 명령어 목록 전체를 미리 읽지 않는다.
