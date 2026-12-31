# 본진 — 곧장 안 이어지는 두 기기를 잇는 내 컴퓨터

두 기기는 평소 곧장 이어진다([kasanet.md](kasanet.md)). 양쪽 공유기나 통신사 망이 막아 안 될 때는 늘 켜 둔 내 컴퓨터 하나, 본진을 거쳐 간다.
남의 서버를 거치지 않고, 본진에는 밖에서 들어오는 문을 열 필요가 없다.

## 길

직통 → 국내 중계 → 본진 → 원래 길(데스크톱은 ssh, 폰은 관문). 국내 중계를 걷으면 본진이 그 자리를 맡는다.

```
회사 맥북 ──(카사넷 직통)── 본진 ──(카사넷 직통)── 맥미니
    └────────── 둘끼리 맺은 QUIC ──────────┘
```

- 본진은 `127.0.0.1` 에서만 듣는 iroh 중계를 하나 띄운다(`kasa_net::home::Stand`). 다른 기기는 본진까지 이미 선 카사넷 길 위에 그 중계로 가는 통로를 낸다
  (`home::Detour`, 포워드 번호 `home::PORT`). 두 기기는 그 중계 위에서 **서로의 기기 열쇠로 QUIC 을 새로 맺는다**. 본진에는 누가 누구와 얼마나
  주고받는지만 보이고 내용은 안 보인다.
- 엔드포인트를 따로 둔다. 본 엔드포인트의 중계 지도에 본진을 넣으면 가장 가까운 본진이 홈 중계가 되고, 본진에 못 닿는 기기는 구멍 뚫기 신호까지 잃는다.
- 본진 길은 곧장 안 이어진 지 2초 뒤에 걸고, 직통이 60초 버티면 놓는다(`Link::set_detour`). 상태는 `LinkState::Home`, `/machines` 의 `path` 는
  `kasanet-home`, 폰 FFI 는 `home` 이다. 직통이 돌아오면 흐르던 오래된 연결도 끊어 옮긴다 — 연결마다 어느 QUIC 에 실렸는지를 본다(`route.rs` `follow`).
- 본진 중계는 이 기기가 이미 믿는 기기(카사넷 허용 목록)만 받는다. 보기 전용 앱은 통로를 못 연다. 폰은 본진에 등록돼 있어야 하고, 본진이 폰에 내주는
  번호는 폰 입구와 중계 둘뿐이다.
- 중계는 본진까지 길이 섰는데 안 붙어 있으면 3초마다 새로 두드린다(`keep_attached`). 그냥 두면 한 번 못 붙은 중계는 20초 넘게 다시 재지 않는다 —
  본진 앱이 다시 켜질 때는 길이 먼저 서고 중계는 몇 초 뒤에 선다.

## 고르기

- 본진은 계정마다 하나. 관문 명단에 카사넷 id 로 적는다(`relay-roster.json` 의 `homes`). 같은 기기가 다시 로그인해도 그대로고, 끊으면 내려온다.
- `POST /relay/roster/home {id|null}`. 들어와 있는 컴퓨터만 될 수 있다. 동기화를 막아 둔 기기는 고르지도(403 `vouch_not_allowed`) 되지도(403 `home_not_allowed`)
  못한다. `GET /relay/roster` 의 `home` 이 그 id 다. 이 칸이 없는 옛 관문이면 앱은 본진 화면을 세우지 않는다.
- 관문은 가리킬 뿐이다. 기기는 서명을 따라 믿는 컴퓨터([device-join.md](device-join.md))가 아니면 거쳐 가지 않는다. 마지막 본진은 `device-home.json` 에 남겨
  관문이 안 닿아도 앱을 켜면 바로 쓴다.
- 고르는 것은 사람이 누르는 단추로만 된다. 소켓·CLI·HTTP 에는 길이 없다.

## 될 만한가 (`kasa_device::kasanet::fit`)

기기마다 스스로 재 `/version` 의 `kasanet.home {power, reach}` 에 싣는다.

| 칸 | 뜻 |
|---|---|
| `power` `always` | 전원에 꽂혀 있고 덮개로도 안 꺼진다(배터리 없는 컴퓨터, 또는 `pmset disablesleep 1`) |
| `lid`·`battery` | 덮으면 꺼지는 노트북 · 전원이 안 꽂힘. 배터리면 고를 수 없다 |
| `reach` `true` | 14일 안에 다른 망의 내 기기가 **실제로 곧장 들어왔다** |
| `false` | 이어져 있는데 1분 넘게 곧장은 안 서고, 들어온 적도 없다. 고를 수 없다 |
| `null` | 아직 볼 기회가 없었다 |

- 시험 삼아 문을 두드려 보지 않는다. 공유기가 두 겹이어도 구멍 뚫기로는 닿고, 두드려 본 결과는 그것을 말해 주지 않는다.
- 넷버드·테일스케일 주소(100.64/10)로 이어진 것은 밖에서 닿은 증거로 치지 않는다.
- 본진인 동안은 가만두어도 잠들지 않게 붙든다(맥 `caffeinate -s`, Windows `SetThreadExecutionState`). 덮개나 사람이 재우는 것은 막지 않는다.

## 화면

- 데스크톱 `app/kasaterm/src/home_base.rs`: 설정 「연결 기기」 맨 위의 본진 줄과 고르는 시트(Windows 는 줄 아래에 펼친다), 처음 한 번 권하는 위쪽 알림,
  새 컴퓨터를 허락하는 줄의 「이 기기를 본진으로」. 기기 줄은 「본진을 거쳐 연결됨」, 하단바는 「본진 거침」.
- 폰 `mobile/lib/screens/device_join.dart` `DeviceDetailScreen`: 기기를 누르면 이어진 길·「본진으로 쓰기」·「이 기기 끊기」.
- 폰은 곧장 안 이어지는 데스크톱이 3초 넘게 있을 때만 본진에 등록하고 길을 연다(`KasanetRouter._mindHome`). 늘 직통인 폰은 본진과 따로 이어 두지 않는다.

## 시험

- `cargo test -p kasa-net --features home --lib home` · `cargo test -p kasa-net-ffi` · `cargo test -p kasa-gateway --lib roster` ·
  `cargo test -p kasa-device --lib fit` · `flutter test test/kasanet_test.dart test/device_join_test.dart`
- 격리 앱 셋: 본진은 `KASATERM_KASANET_BIND=127.0.0.1:0,[::1]:0`, 한 대는 `127.0.0.1:0`, 다른 한 대는 `[::1]:0` 만 열면 둘은 곧장 못 만난다.
  `KASATERM_HOME_POWER=always|lid|battery` 가 전원을 흉내 내고 `KASATERM_HOME_RIG=<이름>|<초>` 가 본진을 고른다.
  2026-12-31 실측(같은 맥): 고른 뒤 7초 만에 서로 보이고 양쪽 `sh` 통과. 본진을 끄면 17초 뒤 끊김, 다시 켜면 저절로 이어진다.
