# 원격 승인 — 관문의 승인 창구

> **2026-11-13 바뀜** — 학생의 **도구 권한 요청은 관문에 올리지 않는다.** 한 승인에 폰 알림이 두 통(칸의 승인 대기 알림 +
> 관문 원격 승인) 오던 것을 하나로 줄였다(「겹치는거 지우고 하나씩만 남겨야돼」). 도구 승인은 칸의 승인 대기 알림 하나로 오고,
> 고르기는 그 칸(데스크톱 엔진 창·폰 대화 보기·폰 종 목록의 고를 것)에서 한다 — 폰은 mod 요청 id 로 바로 답한다
> (`/term/mod-decide`, [claude-mod-bridge.md](claude-mod-bridge.md) 「권한 요청」). 다른 맥에 뜨던 원격 승인 알림·시트도 함께 걷었다.
> **2026-12-25 바뀜** — 이 창구를 쓰던 마지막 요청인 키체인 비밀(폰 Face ID 서명)도 걷었다. 비밀은 그 맥의 Touch ID 로만 허락한다
> ([secret-touchid-approval.md](secret-touchid-approval.md)). 푸시 토큰·알림 창구는 계속 쓴다.
> **2026-12-31 바뀜** — 데스크톱이 요청을 다시 올린다. 학생의 도구 권한이 아니라, 사람이 자리에 없을 때 이 기기의 프로그램이
> 묻는 일이다: `kasaterm-cli phone approve`(아래 「프로그램이 묻기」). 관문과 폰은 그대로다.

| 자리 | 파일 |
|---|---|
| 관문 창구·푸시 | `crates/kasa-gateway/src/gateway_approvals.rs` |
| 표시 칸·비밀 가리기·지문 | `crates/kasa-identity/src/approval_text.rs` |
| 데스크톱이 묻기 | `crates/kasa-device/src/phone_approval.rs` · RPC `phone.approve` |
| 폰 | `mobile/lib/approvals.dart` · `mobile/lib/screens/approval_screen.dart` · `mobile/lib/push.dart` |

## 관문 창구

전부 `Authorization: Bearer <기기 토큰>`. 계정은 토큰이 정한다 — 본문은 계정·기기를 말하지 못한다.

| 창구 | 누가 | 하는 일 |
|---|---|---|
| `POST /relay/approvals` | 데스크톱 기기만 | 요청 열기 `{student, pane, cwd, tool, input, truncated?, ttl?}`. 관문이 한 번 더 가려 칸으로 펴고, 기기 이름은 **자기 기록**에서 붙인다 |
| `GET /relay/approvals?since=&wait=` | 계정 기기 | 열린 요청 + 닫힌 지 2분 안 된 것. `since` 가 지금 버전과 같으면 바뀔 때까지 최대 25초 붙든다 |
| `GET /relay/approvals/{id}?wait=` | 계정 기기 | 한 건. 닫히거나 만료될 때까지 붙든다(요청한 기기의 다리가 쓴다) |
| `POST /relay/approvals/{id}/decide` | 계정 기기 + `x-kasa-approver` | `{decision: allow\|deny, digest}`. 첫 결정 하나만 받는다 |
| `POST /relay/approvals/{id}/cancel` | 요청한 기기만 | `{reason: local\|gone\|timeout}` — 자리에서 답했거나 칸이 사라졌을 때 |
| `POST /relay/approvals/approver` | 계정 기기 | 이 관문 실행 동안 그 앱 화면의 승인 열쇠(43자) 해시를 맡긴다 |
| `POST·DELETE /relay/approvals/push` | 폰 | APNs 토큰 맡기기·거두기(기기 하나에 토큰 하나) |
| `GET /relay/approvals/audit?limit=` | 계정 기기 | 감사 줄, 최근 것부터 |
| `POST /relay/push/alert` | 데스크톱 기기만 | 이 기계 학생의 끝냄·대기·막힘·쪽지 `{title, body, pane, kind, collapse?, sender?, url?, face?}` 를 계정 폰들에 쏜다(`gateway_push_alert.rs`). 기계는 관문 기록의 `~<machine_id>`, 종류는 폰을 울리는 것만(`done`·`waiting:permission`·`waiting:question`·`waiting:blocked`·쪽지), 기기당 분당 30통. `face` 는 학생 얼굴 PNG 의 sha256 — 이 계정이 맡긴 그림이면 payload `avatar` 에 받는 주소를 싣고, 모르면 아무 데도 안 쏘고 409 `face_unknown`. 답 `{ok, phones, face}` — 토큰이 있는 계정 폰 수, 얼굴을 실었나. payload 의 `aps` 는 `mutable-content`(얼굴·소리를 고르는 알림 확장)와 `content-available`(뒤에 있는 앱을 깨워 그 칸 대화를 미리 받기, offline-conversations.md) |
| `PUT /relay/push/face/<sha256>` | 데스크톱 기기만 | 학생 얼굴 PNG(64KB·256px 이하, 실제로 풀려야 함, 몸통 해시가 주소와 같아야 함)를 계정별로 맡긴다. 계정마다 64장·2MB, 30일 안 쓰인 것은 지우고 넘치면 오래 안 쓰인 것부터. 올리기는 기기당 분당 30번(알림과 따로 센다) |
| `GET /relay/push/face/<id>.png` | 인증 없음 | 맡긴 얼굴. `<id>` 는 그림마다 관문이 뽑은 128비트 난수라 주소가 곧 자격이다(알림 확장은 열쇠고리를 못 봐 인증 없이 받아야 한다). 내용 해시를 주소로 쓰지 않는 까닭: 번들 학생 얼굴처럼 누구나 가진 그림은 해시를 넣어 보는 것만으로 어느 계정이 그 학생을 쓰는지 떠볼 수 있다 |

거절 코드: `desktop_only` · `already_closed`(409, 지금 상태 동봉) · `expired`(410) · `digest_mismatch` ·
`truncated_cannot_allow` · `approver_required` · `not_origin` · `too_many_pending`(계정당 열린 요청 32).
알림 창구는 `bad_kind` · `bad_text` · `bad_url` · `bad_face` · `face_unknown`(409) · `machine_required` · `rate_limited`(429),
얼굴 창구는 `bad_face` · `face_mismatch` · `face_too_large`(413) · `storage_unavailable`(503).
알림 몸통은 모르는 키를 거절한다. 그래서 데스크톱은 새 필드에 막히면 알림을 잃지 않게 한 번 더 보낸다 — 옛 관문이 `face` 든 몸통을
거절하면(400 `bad_request`) 얼굴 없이(한 시간 동안은 얼굴을 싣지 않는다), `waiting:blocked` 를 모르면(`bad_kind`) `done` 으로.
409·400 은 아무 폰에도 안 쏜 답이라 다시 보내도 두 번 울리지 않는다.

## 프로그램이 묻기

```bash
kasaterm-cli phone approve '1Password 로그인' --show 사이트=accounts.example.com --show 계정=alice --from 카사브라우저
```

계정의 폰·태블릿에 승인 화면을 띄우고 사람이 고를 때까지 기다려 `{"state": "allowed" | "denied" | "expired" | "cancelled", "by"}` 를
찍는다. `--show` 의 이름과 값은 승인 화면에 그대로 나온다. 허락은 답일 뿐이고 그 뒤의 일은 부른 쪽이 한다. 부른 쪽은 허락을
받은 뒤에도 사람이 본 것과 지금 하려는 일이 같은지 다시 본다. 관문이 준 지문과 답의 지문이 다르면 허락으로 치지 않는다.

지금 쓰는 곳은 카사브라우저의 `kb login {"tabId", "approve": true}` 하나다. 1Password 확장이 페이지에 내놓은 로그인(패스키 포함)을
사람이 허락하면 브라우저가 확장의 단추를 누른다(kasabrowser-go `docs/onepassword.md`). 잠긴 1Password 를 풀지는 못한다.

## 지키는 것

- **계정 주인 기기만.** 기기 토큰으로만 열리고 다른 계정의 요청은 보이지도 결정되지도 않는다. 폐기한 기기의 토큰은 바로
  막히고, 그 폰에는 푸시도 안 간다(보낼 때마다 기기 기록을 다시 본다).
- **일회용·2분.** 요청 id 는 관문이 만든 128비트 난수. 첫 결정이 이기고 나머지는 「어디서 닫혔나」를 받는다. 2분이 지나면
  원격 결정을 받지 않는다 — 칸에는 엔진 창이 남아 있다.
- **보인 것 그대로.** 관문이 칸·기기·학생·만료를 묶은 지문을 만들고, 결정은 그 지문을 실어 와야 받는다. 요청한 기기의 다리는
  올릴 때 받은 지문과 결정의 지문이 다르면 결정을 버린다. 원문이 상한(칸 48KB·요청 64KB)을 넘어 잘린 요청은 **허락할 수
  없다**(거절만) — 안 보인 꼬리를 허락하게 두지 않는다.
- **비밀은 가린다.** `approval_text::mask` 가 이름에 TOKEN·SECRET·PASSWORD·API_KEY 따위가 든 값, `--password`·`--token`
  깃발 값, `Authorization: Bearer …`, 공급자 머리(`sk-`·`ghp_`·`xoxb-`·`AKIA` …)가 붙은 토큰, JWT, URL 비밀번호, 개인키
  블록을 `••••••` 로 바꾼다. 나머지 글자는 한 글자도 바꾸지 않는다. 데스크톱이 가린 뒤 관문이 한 번 더 가린다. 관문은 요청을
  메모리에만 둔다.
- **결정은 사람이 누른 화면에서만.** 결정 창구는 승인 열쇠를 요구한다. 데스크톱에는 결정 동작이 없다.
- **허락은 폰 주인만.** 폰은 「허락」을 보내기 전에 Face ID·Touch ID(안 되면 폰 암호)로 주인인지 본다(`mobile/lib/owner_check.dart`,
  `AppDelegate.swift` `kasaterm/owner_check`). 확인을 그만두면 아무것도 보내지 않고 요청은 그대로 열려 있다. 거절은 묻지 않는다. 폰 안의
  확인이라 관문은 알지 못한다. 폰에 암호가 없으면 물어볼 것이 없어 지난다.
- **감사.** 관문 `relay-approvals-audit.jsonl`(0600, 2MB 에서 한 번 돌림) — 요청·허락·거절·만료·닫힘마다 시각·계정·요청 id·
  도구·가린 첫 줄 160자·지문·요청한 기기·결정한 기기(id·이름·종류)·출처 IP. 브로커도 자기 감사 줄을 남긴다.

## 알림

- **폰**: 관문이 계정 폰들에 APNs 로 직접 보낸다(열쇠는 관문 기계의 `~/.config/kasaterm/apns/key.json` 또는
  `KASATERM_APNS_KEY_ID`·`_TEAM_ID`·`_KEY_PATH`). 알림 `apns-collapse-id` 는 요청 id — 다른 곳에서 닫히면 같은 자리를 소리·배너
  없이(`interruption-level: passive`) 「처리됨」으로 갈아 끼운다. 토큰 환경이 틀리면(개발 서명 버전·
  시뮬레이터) 반대쪽에 한 번 더 보내고 맞는 쪽으로 고쳐 적는다. 앱이 앞에 있으면 시스템 배너 대신 앱의 위쪽 띠가 선다.
  알림을 누르면 승인 화면 — 기기·학생·도구, 폴더, 입력 칸 전부(고정폭, 고를 수 있음), 남은 시간, [거절]·[허락].
  그 학생의 대화 보기를 보고 있으면 띠 대신 대화 안 카드에서 바로 답한다([conversation-asks.md](conversation-asks.md)).

## 검증 리그

로컬 관문(`kasa-relay --port <p> --state <폴더>/relay-state.json`)에 시험 계정을 만들고, 리그 앱마다 그 관문으로 로그인한
기기 파일을 준다. 격리 실행은 사람 계정으로 떨어지지 않게 막혀 있어 기기 파일을 **직접** 줘야 원격 승인이 켜진다.

```bash
KASATERM_DEVICE_FILE=/tmp/<리그>/device.json   # {relay, account, device_id, token}
KASATERM_GATEWAY=http://127.0.0.1:<p>          # 리그도 업링크를 시험 관문으로
```

폰은 가상 아이폰에서 「고급 설정 → 계정 서버 주소」를
`http://127.0.0.1:<p>` 로 두고 로그인한다(시뮬레이터 자판이 한글이면 `xcrun simctl pbcopy` 로 붙여 넣는다). 시뮬레이터도
APNs 샌드박스 토큰을 받아 실제 푸시가 온다.

## 운영 관문에 올릴 때

관문 바이너리 교체(`tools/kasa-gateway-seoul/gateway.sh build` → `upgrade`)에 더해 **APNs 열쇠를 서울 관문에 둬야** 폰
알림이 간다. 열쇠 없이도 창구·화면은 돈다(폰이 앱을 열면 띠가 선다). 열쇠는 `/etc/kasa-relay/apns/AuthKey_<id>.p8`
(소유 `kasa-relay`, 0600), `/etc/kasa-relay/env` 에 `KASATERM_APNS_KEY_ID`·`KASATERM_APNS_TEAM_ID`·`KASATERM_APNS_KEY_PATH`.
열쇠 파일을 다른 기계로 옮기는 일이라 관문 교체와 함께 사람 승인 뒤에 한다([seoul-gateway.md](seoul-gateway.md)).
