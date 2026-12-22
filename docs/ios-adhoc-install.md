# 폰·아이패드 설치 링크(Ad Hoc)

TestFlight 를 거치지 않고 KASATERM 폰 앱을 링크 하나로 넣는 길. 개인 팀의 TestFlight 설치가 애플 서버에서
막혔을 때(2026-10-01) 만들었다. 애플 규칙상 등록된 기기에만 깔리고, 등록은 링크를 연 기기가 스스로 한다.

## 사람이 보는 흐름

1. 링크(`https://kasaterm.debimarlene.com/relay/install/<token>/`)를 폰 Safari 에서 연다.
2. 처음인 기기: 「기기 등록」 → 「허용」 → 설정 앱 위쪽 「프로파일이 다운로드됨」 → 「설치」 한 번.
   폰이 고유번호를 보내면 관문이 개발자 계정에 등록하고 앱을 그 기기까지 넣어 다시 서명한다(보통 1분 안).
3. Safari 가 같은 링크의 진행 화면으로 돌아오고, 끝나면 「설치」.

이미 등록된 기기는 1 없이 바로 「설치」. 앱은 관리자 계정으로 로그인돼 있으면 새 버전이 올라왔을 때
알림 줄과 설정의 「앱 버전」 칸으로 알린다. 허브가 앞에 있는 동안 `/relay/install/latest?have=<가진 빌드>&wait=40` 에
늘 매달려 있고, 관문은 다른 빌드가 올라오는 순간(1초 안) 답한다 — 쓰는 중에도 곧바로 뜬다. `waits` 가 없는
옛 관문이면 30초마다 묻는다.

앱 안의 [설치]는 iOS 설치 확인 창이 닫혀 앱으로 돌아오는 순간 앱이 스스로 홈으로 비켜선다 — 앞에 떠 있는
앱은 iOS 가 갈아 끼우지 않아 홈으로 가야 설치가 시작된다(2026-10-06). 설치된 앱을 스스로 다시 켤 길은 없어 45초 뒤
「눌러서 열기」 알림을 남기고, 새 버전이 먼저 켜지면 그 알림을 거둔다. 비켜서기는 공개 API 가 없어 `suspend` 를 보낸다
(App Store 버전이 아니라 심사가 없다). 확인 창에서 「취소」를 눌렀는지는 앱이 알 수 없지만 묻지 않는다 — 3초 띠
(「앱을 닫아요 · 취소」)로 물었더니 앱이 꺼지기까지 느렸고(2026-11-18), 거기까지 온 사람은 [설치]를 이미 두 번 골랐다. 이 동작은
이 코드를 가진 버전에서 다음 버전으로 갈 때부터다(`AppDelegate.swift` `kasaterm/release`, `app_release.dart installRelease`).

10-07 실기에서 앱이 비켜서지 않았다. 「돌아온 순간」은 확인 창이 앱을 비활성으로 만들어야 잡히는데, 가상 아이폰에서는
itms-services 열기가 성공으로 답하고도 창도 비활성도 없었다 — 실기 확인 창도 그럴 수 있다. 그래서 설치 창을 연 뒤
2초 안에 비활성이 안 되면 [앱 닫기] 단추 띠(60초)를 남겨 사람이 한 번에 비켜서게 하고, 그 사이 확인 창이 늦게 떴다
돌아오면 띠를 걷고 곧바로 비켜선다. 열기가 실패로 답해도 멈추지 않는다. 비켜설 때는 뒤에서 더 사는 시간(`kasaterm/background`)을
놓아 바로 잠들게 하고, 1.2초 뒤에도 앞에 있으면(`suspend` 가 안 먹은 iOS) 사파리로 같은 버전 설치 화면을 연다.
`suspend` 는 iOS 26.5 가상 아이폰에서 홈으로 비켜섰다(10-07).

단계마다 설치 기록이 폰에 남는다(누른 곳·열기 답·앱 상태·띠·비켜서기·알림 권한·새 버전으로 켜진 때와 걸린 시간, 최근
120줄). 설정 「앱」 → 「지난 설치 기록」에서 복사하거나 데스크톱 클립보드로 보낸다. 같은 줄이 통합 로그에도 간다 —
폰을 맥에 붙이고 `log collect --device` 로 받은 뒤 `log show --predicate 'subsystem == "com.debimarlene.kasaterm" AND
category == "release"'`(installd·appstored 줄과 시각을 맞춰 볼 수 있다). 「앱 안 [설치]를 거치지 않음」으로 켜졌으면
사파리 링크로 깐 것이다 — 그 길은 앱이 이미 뒤에 있어 비켜설 일이 없다.

## 버전 올리기

```sh
mobile/tool/adhoc.sh          # 아카이브 → Ad Hoc ipa → 미니에서 재서명 → 링크 공개, build/ios/adhoc/install-link.md 에 링크
mobile/tool/adhoc.sh --show   # 링크를 사람이 보는 기기로도 띄운다
```

관문 기계(서명 준비가 있는 기계)에서 돌리면 ssh 없이 그 자리에서 올리고, 개발 인증서 없이 서명 없는 아카이브를 그 기계의 배포 인증서로 한 번에 서명한다(권한은 프로파일에서 고르되 `keychain-access-groups` 는 뺀다 — 넣으면 폰에 저장된 로그인을 못 읽는다). 버전마다 token 이 새로 나오고 지금 버전과 바로 앞 버전만 남는다. 기기 손 등록은 `mobile/tool/asc.py device <UDID> <이름>`.

## 다른 앱도 같은 창구 — 나쵸 앱

나쵸 폰 앱(`com.nachoneko.chat`, 나쵸 레포 `app/iosApp/adhoc.sh`)도 같은 창구·서명기·기기 등록을 쓴다. 버전 폴더 꼴은 같고
(`relay-install/<token>/{kasaterm.ipa, meta.json}` — 파일 이름은 관문이 아는 하나라 그대로), 앱마다 포인터만 다르다:
카사텀 앱은 `latest`, 다른 앱은 `latest-<번들 id>`. 관문의 `/relay/install/latest`(폰 새 버전 알림·관리 화면)는 `latest` 만 보고,
나쵸 앱은 나쵸 서버 `GET /api/app/release` 가 제 포인터를 읽어 알린다. 이전 버전 지우기는 **같은 번들의 버전만** 지운다(`adhoc.sh`·
나쵸 `adhoc.sh` 둘 다) — 다른 앱의 지금 버전을 지우지 않는다. 새 번들은 서명 전에 한 번 `tool/asc.py bundle-id <번들> <이름>` 으로
App ID 를 등록한다(`com.nachoneko.chat` 은 10-07 등록). 서울 동기화(`gateway.sh sync-install`)는 폴더째 옮기니 다른 앱 버전도 따라간다.

## 어디서 무엇이 도나

| 자리 | 하는 일 |
|---|---|
| `mobile/tool/adhoc.sh` (이 맥) | 아카이브·내보내기, ipa·`meta.json` 을 미니 `~/.config/kasaterm/relay-install/.up-<token>/` 로, 서명기 파일도 함께 부친다 |
| `mobile/tool/adhoc_sign.py` (미니) | ASC 기기 등록, 기기 전부를 든 Ad Hoc 프로파일 재발급, ipa 재서명, 기기 수 `devices.json`, 등록 프로파일 서명 |
| `crates/kasa-gateway/src/gateway_install.rs` (관문) | 설치 페이지·manifest·ipa·`/relay/install/latest`, 관리 화면 칸. 2026-10-02 부터 관문은 서울, 설치 창구는 미니의 설치 전용 관문(서울이 역터널로 넘김) — `latest`·관리 화면만 서울이라 `adhoc.sh` 가 버전을 서울에도 놓는다(`docs/seoul-gateway.md`) |
| `crates/kasa-gateway/src/gateway_install/enroll.rs` (관문) | UDID 받는 Profile Service, 일회용 challenge, 작업 실행·기록 |

서명 키는 미니의 전용 키체인 `~/Library/Keychains/ios-adhoc.keychain-db` 에만 있다(암호 파일
`~/.config/kasaterm/asc/ios-adhoc.pw`). 관문은 서명기에 버전 경로·UDID·이름만 넘긴다.

## 관문 설정

launchd plist `EnvironmentVariables`:

- `KASA_INSTALL_SIGNER` = `/Users/<사용자>/.local/share/kasa-relay/adhoc/adhoc_sign.py` — 없으면 자동 등록 단계를 감춘다.
- `KASA_INSTALL_DAILY_CAP` — 하루 새 기기 등록 상한(기본 10). 애플 한도는 기종마다 멤버십 한 해 100대이고
  해지한 기기도 갱신 전까지 센다. 바닥나면 한 해를 못 쓰므로 낮게 둔다.

env 를 바꾸면 `kickstart` 로는 안 먹는다 — `launchctl bootout` 뒤 `bootstrap`.

미니 준비(한 번): `~/.local/share/kasa-relay/adhoc/adhoc_sign.py setup` — Apple Distribution 인증서를 API 로
받아 전용 키체인에 넣고 사용자 검색 목록에 올린다. codesign 은 `--keychain` 을 줘도 검색 목록에 없는 키체인에서는
신원을 못 찾는다(10-01 실측).

## 남용 막기와 기록

- 링크 token(버전마다 32자)이 있어야 등록 프로파일이 나오고, challenge 는 그 token 에 묶인 30분 일회용이다.
- IP 마다 10분에 10번, 새 기기 등록은 하루 상한까지.
- 폰이 보낸 CMS 서명은 검증하지 않는다 — 위 제한이 막고, 값은 꼴 검사 뒤 서명기 인자로만 간다.
- 모든 시도는 `relay-install/registrations.jsonl`(때·결과·기종·이름·UDID·IP)에 남고, 관리 화면
  (`/relay/admin`)이 기종별 기기 수·올해 남은 자리·최근 등록 20건을 보인다(UDID 는 끝 6자만).
