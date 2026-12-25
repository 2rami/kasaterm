# 나쵸 앱 창구

폰 앱(카사모바일)이 카사텀 허브를 거쳐 나쵸와 얘기하는 길과, 그 대화를 바탕화면 펫과 잇는 계약이다(2026-09-25).

> 바탕화면 펫은 2026-10-19 카사텀에서 떼어 냈다(`~/Desktop/momewomo/kasapet`). 아래 펫 쪽 계약은 그 앱이 이어받는다.

폰 앱(카사모바일)은 나쵸와 얘기하는 **주 창구**다. 디스코드·슬랙은 보조 창구로 남는다. 바탕화면 펫과
카사모바일은 같은 나쵸의 두 화면이라 대화 원장이 하나다.

```
폰 ── /u/<slug>/nacho/app/<rest> ──▶ 이 허브(kasa-device nacho_relay.rs) ── <url>/api/app/<rest> ──▶ 나쵸 askserve(:8792)
```

- **신원은 허브가 정한다.** 주인 주소(`owner`)로 온 요청만 받고, 폰이 보낸 헤더는 하나도 옮기지 않는다.
  허브가 `X-Kasa-User`(퍼센트 인코딩)·`X-Kasa-Owner: 1`·`X-Kasa-Machine`·`X-Nacho-Token`·
  `X-Journal-Request: 1` 을 새로 싣는다. 손님 주소·주소 없는 로컬 호출은 403, 경로에 `..` 이 끼면 404.
- **닫힘이 기본.** 넘길 곳은 펫 대리인과 같은 서술자 `~/.config/kasaterm/nacho-ask.json`(또는
  `NACHO_ASK_URL`), 키는 **앱 전용** `~/.config/nacho-app.key`(또는 `NACHO_APP_TOKEN_FILE`) — 펫 창구 키 `nacho-ask.key` 와 따로다(펫은 토큰을 안 싣는 버전이 있어 그 키를 만들면 펫이 끊긴다). 폰 허브와 나쵸가 같은 기계(미니)면 그 한 곳에만 둔다. 서술자가 없으면
  `nacho_unconfigured`, 키가 없으면 `nacho_key_missing` 으로 503. 나쵸 쪽도 키가 없으면 앱 창구를 닫는다.
- `m/<기계>/` 로 다른 기계를 거치지 않는다 — 그 길은 신원 헤더를 버린다. 폰이 붙은 허브가 서술자의
  나쵸로 **직접** 넘긴다(미니 허브는 `127.0.0.1:8792`, 맥북 허브는 메시 주소).

나쵸 쪽 계약(`nacho-neko/nacho/adapters/appserve.py` 머리말이 정본):

| 경로 | 뜻 |
|---|---|
| `GET events?tail=N` · `GET events?after=<seq>&limit=&wait=<초>` | 대화 원장. 순번(seq)으로 이어 받는다. 응답의 `next_after`(실제로 돌려준 마지막 순번)까지만 전진하고 `has_more` 면 곧바로 다시 묻는다 — 원장 끝(`head_seq`)으로 건너뛰면 한 페이지를 넘게 밀린 줄이 빠진다. `tail` 은 처음 붙을 때 최근 N 줄만(`truncated_before`), 그 뒤는 빠짐 없이 이어진다. `last_seq` 는 옛 이름으로 `next_after` 와 같다 |
| `POST messages {id, text, task?, rev?}` | 한 말. 같은 id·같은 내용은 처음 영수증, 내용이 다르면 409. `task` 가 있으면 그 일에 대한 방향 수정이고, 싣는 `rev` 가 지금 버전과 다르면 409(`stale_rev`) |
| `GET files/<seq>/<i>` | 답에 붙은 그림(원장에 적힌 경로만) |

- 접수 상태: `accepted → queued(앞 턴을 기다림) → running → answered | failed | refused | interrupted | restart`.
  도는 턴은 끊지 않는다. 나쵸가 다시 뜨면 돌던 턴은 `interrupted` 로 닫고 몰래 다시 돌리지 않는다.
- **펫과 이어 보기는 사람이 고른 펫 한 대만**(`GET pets` · `POST pets/link {conv}` — 나쵸에 다녀간 적이 있는
  펫만 고를 수 있다. 다른 펫을 고르면 앞 연결은 풀린다). 모든 바탕화면에 뿌리지 않는다.
  - `alive` 는 다녀간 자국(묻기 `/api/ask` 포함), `can_receive` 는 **우편함(`/api/pet/poll`)을 끌어간 적이
    있나**다. 묻기만 하는 이전 버전 펫은 떠 있어도 말풍선으로 못 받으므로 폰에 「말풍선 받기 확인 안 됨」으로
    보이고, 그 펫에 넣은 줄은 까닭(설치 버전 확인 필요)을 단 채 대기로 남는다. 2026-09-25 미니에 설치된
    펫(9/22 19:18 버전)은 `/api/pet/poll` 문자열이 없는 버전이다.
  - 연결된 펫은 폰과 **같은 대화 기록**(`kasaapp:owner`)으로 묻는다 — 같은 맥락이다. 그 요청의 「지금 대화
    상황」에는 펫 자리가 적힌다(`send_and_collect(place=…)`). 연결 안 된 펫은 제 대화(`kasapet:<기계>`)에
    남고, 폰과는 「다른 창구 최근 말」(crosstalk)로만 닿는다 — 두뇌는 같아도 맥락은 다르다.
  - 연결된 펫에서 오간 말은 원장에 `surface: "pet"` 로 옮겨 적힌다(보이기만, 턴은 펫에서 한 번).
  - 폰의 답은 연결된 펫 우편함(petbox, kind `app`, key `app:<답 순번>`)에 한 줄로 들어간다. 원장의 `deliver`
    줄이 `queued → delivered(펫의 ACK 영수증) | expired(받기 전에 사라짐) | no_target(연결 없음) | failed`
    를 적고, 폰은 답 아래에 그대로 보인다. 펫이 꺼져 있으면 켜질 때 받아 간다(하루 뒤 만료).
  - 펫 쪽 코드는 이번에 안 바꿨다. 지금 소스의 펫(`app/kasapet` postbox.rs·main.rs, 201a98de 이후)은 우편함의
    모든 줄을 말풍선으로 띄우고 ACK 를 돌려주지만, **그 버전이 설치돼 있어야** 한다. 설치된 펫의 버전은 따로
    확인해야 한다(맥북 펫은 이 폴링 버전의 배포가 보류된 적이 있다).
- 2026-10-01부터 펫은 나쵸에게 묻지 않는다 — 대화창·물음 입력줄을 걷었다. 펫이 나쵸에 거는 길은
  우편함(`/api/pet/poll`)과 먼저 거는 말(`/api/pet-chatter`, 장부 대리인)뿐이다. 그래서 펫의 `alive` 는
  우편함 들름으로만 남는다.
- 확인 버튼이 필요한 도구(머지·pane 입력·화면 조작)는 앱 턴에서 돌지 않는다 — 원장에 「기존 창구 확인
  필요」가 남는다.
