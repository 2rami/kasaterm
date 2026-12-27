# 업데이트 서명 열쇠

## 무엇이 무엇을 믿나

| 열쇠 | GitHub 비밀 | 공개키가 박힌 곳 | 쓰임 |
|---|---|---|---|
| 업데이트 열쇠(Sparkle EdDSA) | `SPARKLE_ED_PRIVATE_KEY_V2` | `scripts/build-app.sh` `SUPublicEDKey`, `crates/kasa-socket/src/app_update.rs`, `app/kasaterm-screen/src/install.rs` | dmg·MSI 와 맥 피드의 서명 |
| 매니페스트 열쇠 | `KASA_UPDATE_MANIFEST_ED25519_V2` | `tools/release/update_manifest.py` `PUBLIC_KEY`·`KEY_ID`, 카사런처 `src/manifest.zig` | `docs/kasaterm/v2/<채널>.json` |

카사런처는 업데이트 열쇠도 같은 파일에 박아 dmg·MSI 를 확인한다 — 두 열쇠를 바꾸면 런처도 새로 낸다. 업데이트 열쇠의 앞 세 곳은 같은 값이어야 하고 검사가
서로 대조한다. `kasaterm-screen` 의 값을 바꾸면 서비스 버전과 `source-hash.txt` 도 올린다 — 안 올리면
MSI 가 서비스를 갈아 끼우지 않아 예전 열쇠를 믿는 서비스가 새 버전을 거절한다.

- **Windows** 는 박힌 열쇠 하나만 본다. 앱이 받은 파일을, 화면 서비스가 설치할 바이트를 각각 확인한다.
- **맥** 의 Sparkle 은 열쇠가 달라도 Developer ID 팀이 같으면 새 버전을 받는다(열쇠를 잃었을 때를 위한 길이다). 그래서 앱은 피드 자체의 서명을
  요구한다 — `SURequireSignedFeed`, 그것이 요구하는 `SUVerifyUpdateBeforeExtraction`, 그리고 `SUSignedFeedFailureExpirationInterval` 0.
  마지막 값이 없으면 피드 서명이 20일 동안 계속 틀렸을 때 Sparkle 이 다시 Developer ID 만으로 받는다.
- 대신 열쇠를 잃으면 깔린 앱을 업데이트로 살릴 길이 없다. 개인키는 GitHub 비밀과 비밀번호 관리자 두 곳에 둔다.

## 열쇠를 바꾸는 법 — 이음 버전

깔린 앱은 제 안에 박힌 열쇠만 믿는다. 새 열쇠를 처음 싣는 **이음 버전**을 예전 열쇠로도 서명해 건넨다.

| 앱 | 읽는 주소 | 받는 것 |
|---|---|---|
| 이음 버전 전까지 | `/appcast*.xml`, `/kasaterm/<채널>/<플랫폼>.xml` | 이음 버전(예전 열쇠의 서명)에서 멈춘다 |
| 카사런처 ~0.1.7 | `/kasaterm/<채널>.json` | 이음 버전에서 멈춘다. 목록은 예전 매니페스트 열쇠, 파일은 예전 업데이트 열쇠의 서명이다 |
| 이음 버전부터, 새 카사런처 | `/kasaterm/v2/<채널>/<플랫폼>.xml`, `/kasaterm/v2/<채널>.json` | 최신 버전(새 열쇠의 서명) |

몇 버전을 건너뛴 앱도 예전 주소에서 이음 버전을 받고, 그 버전이 새 주소를 읽어 최신으로 온다. 예전 주소의 파일은 지우지 않는다 — 오래 꺼져 있던 기기의
유일한 길이다.

`tools.release.feed_publish` 가 플랫폼마다 정한다. 예전 주소에 나가 있는 버전이 아직 예전 열쇠를 싣고 있으면 이번 버전이 이음 버전이다: 예전 열쇠의 서명을
확인해 예전 주소에도 같은 커밋으로 싣는다. 이미 새 열쇠를 실은 버전이 나가 있으면 예전 주소는 건드리지 않는다. 다음은 아무것도 올리지 않고 멈춘다.

- 이음 버전에 예전 열쇠의 서명이 없거나 틀리다, 예전 매니페스트 열쇠가 없다 — 그대로 내면 깔린 앱과 런처가 업데이트를 못 받는다.
- 태그가 예전 열쇠를 싣고 있다.
- 새 열쇠의 서명이 태그에 박힌 공개키와 맞지 않는다. 맥 피드는 피드 자체의 서명도 본다 — 틀린 피드가 나가면 앱이 거절해 맥 업데이트가 멈춘다.

예전 비밀 `SPARKLE_ED_PRIVATE_KEY`·`KASA_UPDATE_MANIFEST_ED25519` 는 네 피드(맥·Windows 의 preview·stable)가 모두 이음 버전을 가리키고 기기가 모두 그 버전
이상이 된 뒤 지운다. 없어도 다음 버전은 그대로 나간다.

### 순서

1. 새 열쇠 둘을 만들어 비밀번호 관리자와 `*_V2` 비밀에 넣는다. 값은 표준 입력으로만 넘긴다.
2. 위 표의 공개키를 모두 바꾸고 화면 서비스 버전을 올린다.
3. 새 매니페스트 열쇠로 `python3 -m tools.release.update_manifest --bootstrap` 을 한 번 돌려 `docs/kasaterm/v2` 를 만든다. 예전 주소의 마지막 항목에서 시작한다.
4. 함께 커밋해 main 에 올리고, 배포를 등록하기 **전에** controller 소스를 그 커밋으로 옮긴다([controller 소스 갱신](automatic-preview-updates.md)).
   예전 코드가 계획하면 예전 주소를 보며 새 열쇠로 확인하다 태그를 올린 뒤에 멈춘다. 먼저 등록돼 계획된 커밋이 있으면 `replan` 으로 거둔다 — 예전 열쇠를
   실은 태그는 게시가 거절된다. 그다음 평소처럼 배포한다. 그 버전이 이음 버전이다. preview 와 stable 에 함께 나가야 예전 주소 둘이 다 이음 버전에 닿는다.
5. 이음 버전이 맥과 Windows 모두 `v2` 의 `stable.json`·`preview.json` 에 나간 뒤, 새 공개키와 `v2` 주소를 넣은 카사런처를 낸다. 3번이 만든 첫 목록은
   예전 열쇠로 서명한 파일을 가리켜, 런처가 먼저 나가면 새로 까는 사람이 막힌다. Windows 런처는 스스로 바꾸지 않는다.

다음에 또 바꿀 때는 `v3` 주소와 `*_V3` 비밀을 만들고 `LEGACY_*`(`tools/release/common.py`)를 그때의 열쇠와 주소로 바꾼다. 주소를 새로 파지 않으면
몇 버전 뒤처진 앱이 이음 버전을 못 만난다.

## KasaDesk

열쇠가 따로다(비밀은 `2rami/kasadesk` 의 `KASADESK_UPDATE_ED25519`). 공개키는 KasaDesk `src/update.rs` 와 카사텀 `app/kasaterm/src/screen_stream/desk.rs`
두 곳에 있다 — 카사텀은 「화면 보기」에서 KasaDesk 가 없으면 그 피드의 파일을 받아 깐다. 카사런처는 GitHub 릴리스의 sha256 과 서명 팀만 보니 상관없다.

이음 버전도 같은 방식이다: 예전 주소 `/kasadesk/appcast*.xml` 은 새 열쇠를 처음 실은 버전에서 멈추고 그 버전부터 `/kasadesk/v2/` 를 읽는다. **KasaDesk 가
먼저, 카사텀이 나중이다.** `v2` 피드가 없을 때 새 카사텀이 나가면 KasaDesk 설치가 실패한다. 반대로 카사텀이 늦는 것은 괜찮다 — 이전 카사텀은 예전
주소에서 이음 버전을 깔고, 깔린 KasaDesk 가 스스로 최신으로 온다.

## 시험

- `python3 -m unittest tools.release.tests.test_feed_publish` — 이음 버전, 그다음 버전에서 멈춤, 서명이 없을 때의 거절.
- 맥: 시험 열쇠로 만든 앱·dmg·피드를 Sparkle 로 직접 갈아 끼운다. 예전 앱 → 이음 → 다음 버전이 되는 것과, 예전 열쇠의 피드·서명 없는 피드·바꿔치기한
  dmg 가 거절되는 것을 본다. 세 설정을 뺀 앱이 같은 가짜를 **받는** 것까지 봐야 시험이 맞게 짜인 것이다.
- Windows: 시험 열쇠로 네 버전을 구워 깨끗한 Windows 에 깔고, `update.kasa.page` 를 로컬 HTTPS 서버로 돌려 앱이 스스로 올라오는지 본다.
