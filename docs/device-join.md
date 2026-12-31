# 로그인으로 기기 추가 — 허락과 기기 명단

새 기기는 앱을 깔고 같은 계정으로 로그인한 뒤, 쓰던 기기에서 「허락」을 누르면 들어온다. 컴퓨터끼리도 주소를 적지 않고 이어진다.
QR·주소로 잇는 길은 그대로 남는다.

## 왜

- 전에는 로그인만 하면 그 계정의 모든 컴퓨터에 들어갔다. 비밀번호나 연결한 구글·깃허브 계정이 새면 셸까지 열린다.
- 컴퓨터끼리는 로그인으로 끝나지 않아 ssh 주소를 한 번 적어야 했다([kasanet.md](kasanet.md) 「배우기」).

## 두 겹

| 겹 | 어디서 지키나 | 무엇을 막나 |
|---|---|---|
| 기다림 | 관문(`gateway_roster.rs`) | 허락 전의 토큰은 어느 길로도 못 간다 — 업링크·기기로 넘기기·설정과 로그인 동기화 모두 503 `approval_pending`. 401·403 이면 깔린 앱이 로그인을 버린다 |
| 서명한 명단 | 각 컴퓨터(`kasa_net::trust`·`kasa_device::roster`) | 카사넷 허용 목록에 드는 컴퓨터는 이미 믿는 기기의 서명이 있어야 한다. 관문이 뚫려도 거짓 기기를 끼워 넣지 못한다 |

### 관문

- 켜기: 환경 `KASA_RELAY_JOIN_APPROVAL=on`. 끄면 예전처럼 로그인만으로 들어오고, 명단 창구는 그대로 답해 컴퓨터끼리 잇기는 된다.
- 묻지 않는 것: 계정의 첫 기기, 같은 기계의 다시 로그인으로 그 계정에 다른 기기가 없을 때, 전에 허락한 카사넷 열쇠를 증명한 기기.
- 증명: 기기가 `kasa/device-join/1`·계정·관문이 준 기기 id 에 서명해 `POST /relay/roster/node` 로 주소와 함께 낸다. 기기 id 가 로그인마다 달라 다시 쓸 수 없다.
- 끊으면 그 열쇠도 잊는다 — 다시 오면 허락부터 받는다. 스스로 로그아웃한 기기는 열쇠를 기억해 다시 묻지 않는다.
- 쓰던 기기를 다 잃었을 때: 기다린 지 7일이 지나고 그동안 쓰던 기기가 한 대도 관문에 안 나타났으면 들어온다. 그때 옛 기기는 모두 로그아웃된다.
- 동기화를 막아 둔 기기(`KASA_RELAY_SYNC_DENY`, [browser-sync.md](browser-sync.md))는 남을 들이지도 명단에 서명하지도 못한다(403 `vouch_not_allowed`).
- 관문을 예전 버전으로 되돌릴 때는 기다리는 기기부터 거절한다. 예전 버전은 기다림을 몰라 그대로 들인다. 자료는 되돌리지 않고 실행 파일만 바꾼다.
- 기다리는 로그인은 계정마다 다섯까지다. 넘으면 오래된 것부터 로그아웃한다.
- 기다리는 기기가 서면 3초 뒤(열쇠를 증명할 틈) 컴퓨터에는 업링크로 `{"t":"roster"}`, 폰에는 알림을 보낸다.

| 창구 | 답 |
|---|---|
| `GET /relay/roster` | 들어온 기기: `state: member`, 기기들(`waiting`·`node`), 서명한 줄. 기다리는 기기: `state: waiting`, 물어본 기기 이름 |
| `POST /relay/roster/node` `{node, proof}` | 이 기기의 카사넷 주소 |
| `POST /relay/roster/devices/{id}` `{allow, statement?}` | 허락·거절·끊기 |
| `POST /relay/roster/statements` `{statements}` | 묻지 않고 서명한 줄(아래) |
| `POST /relay/roster/home` `{id}` | 본진 고르기([home-base.md](home-base.md)) |

상태는 `--state` 옆 `relay-roster.json`(0600)에 둔다.

### 서명한 명단

- 줄 하나는 「누가(열쇠) 언제 누구를 들였다/끊었다」다. 계정·종류·기계 id·이름까지 서명에 든다.
- 믿음은 이 기기 자신에서 시작해 서명을 따라 퍼진다. 새 기기는 자신을 들인 기기를 처음 한 번 뿌리로 삼는다. 나중에 온 줄이 뿌리를 바꾸지 못한다.
- 끊긴 기기의 서명은 끊긴 때까지만 통한다. 날짜를 앞당겨 써도 처음 보는 줄이면 버린다.
- 묻지 않고 서명하는 컴퓨터: 이미 ssh 로 잇던 것, 이 기기를 들인 것. 그 밖에 같은 계정에 있으나 안 이어진 컴퓨터는 설정에 「허락」 줄로 선다.
- 파일은 카사넷 열쇠 옆 `device-trust.json`(명단)·`device-peers.json`(마지막 주소). 관문이 안 닿아도 앱을 켜면 지난 주소로 먼저 잇는다.

**막지 못하는 것**: 관문이 뚫린 상태에서 처음 들어오는 기기는 거짓 뿌리를 받을 수 있다. 이미 들어와 있던 기기에는 닿지 못한다.

## 컴퓨터가 서는 자리

- 믿는 컴퓨터는 `machines::set_account_machines` 로 기기 목록에 든다. 명부 파일에는 적지 않는다. 명부에 이미 있는 기기면 새 줄을 세우지 않고 그 길에
  주소만 알려 준다 — ssh 가 안 닿아도 이어진다.
- `base` 는 기기 id 에서 뽑은 루프백 주소다. 그 포트를 듣는 것은 없고 카사넷 입구(`Route::direct_only`)만 쓴다. 직통이나 국내 중계가 안 서면 끊김이다.
- 끊으면 `kasanet::cut` 이 허용 목록에서 빼고 붙어 있던 연결을 닫는다. ssh 로 다시 배워도 들이지 않는다.

## 화면

- 허락은 사람이 누르는 단추로만 된다. 소켓·CLI·HTTP 에는 길이 없다 — 이 기기에서 도는 에이전트가 기기를 들일 수 있으면 허락이 아니다.
- 데스크톱 `app/kasaterm/src/join.rs`: 위쪽 알림(거절·허락, ×는 나중에)과 설정 「연결 기기」의 줄. 폰 `mobile/lib/device_roster.dart`·`screens/device_join.dart`:
  기다리는 화면, 위쪽 띠, 설정 「연결 기기」.
- 옛 버전 앱: 기다리는 동안 「연결할 데스크톱을 기다리고 있어요」로 보이고, 허락하면 그대로 들어온다. 주소를 안 알리므로 컴퓨터끼리는 이어지지 않는다.

## 시험

- `cargo test -p kasa-net trust` · `cargo test -p kasa-gateway --lib roster` · `cargo test -p kasa-device --lib roster` · `flutter test test/device_join_test.dart`
- 격리 앱 둘과 로컬 관문: 앱마다 `KASATERM_DEVICE_FILE`·`KASATERM_KASANET_KEY`·`KASATERM_MACHINE_ID`·`KASATERM_SELF_LABEL` 을 따로 주고
  `KASATERM_KASANET_BIND=127.0.0.1:0`, `KASATERM_GATEWAY=http://127.0.0.1:<포트>`. 로그인은 소켓 `relay.account {op: login}`.
  `KASATERM_JOIN_RIG_BUTTON=허락|거절` 이 알림 단추를, `KASATERM_JOIN_RIG_CUT=<이름>|<초>` 가 끊기를 누른다.
  2026-12-31 실측: 허락부터 서로 보이기까지 5.3초, 양쪽 `sh` 통과, 끊자 바로 못 들어옴, 거절하면 로그아웃.
