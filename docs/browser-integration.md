# 브라우저 앱과 카사텀의 연결 경계

카사브라우저는 별도 Go 저장소 `kasabrowser-go`의 앱이다. 데스크톱은 MyGo UI와 CEF OSR,
폰은 그 저장소의 `mobile/`에 있는 Flutter·OS 웹뷰를 쓴다. 카사텀의 `kasa-browser` 크레이트는
기기 간 URL 전달과 폰 명령 중계를 맡는다. 브라우저 엔진·탭·프로필은 이 크레이트에 두지 않는다.

## 코드 소속

| 맡는 일 | 소속 |
|---|---|
| 데스크톱 탭·주소창·기록·북마크·다운로드·페이지 입력 | `kasabrowser-go`: `internal/browser`, `internal/shell`, `internal/osrengine`, `internal/osr` |
| 브라우저 명령과 로컬 연결 | `kasabrowser-go`: `cmd/kb`, `internal/control`, `internal/bridge` |
| 폰 브라우저 화면·탭·웹뷰·명령 실행 | `kasabrowser-go/mobile`: `lib/browser`, `lib/engine`, `lib/agent` |
| 선택한 기기로 URL 열기, 원본 기기의 localhost 연결 | `crates/kasa-browser/src/target.rs`, `route.rs` |
| 폰 브라우저 명령 대기열·결과 전달 | `crates/kasa-browser/src/phone.rs` |
| 폰 명령 HTTP 입구·소유자 검사 | `crates/kasa-http/src/http/phone_browser.rs` |
| 명령 RPC·CLI 계약 | `crates/kasa-socket`: `Backend::phone_browser`, RPC `phone.browser`, CLI `phone browser` |
| 계정·기기 명부·푸시·직통 연결 | `kasa-identity`, `kasa-device`, `kasa-net` |
| 계정 관문·기기별 라우팅 | `kasa-gateway` |
| 기존 Google Chrome 프로필 조작 | `kasachrome/`: MV3 확장·로컬 브리지·`kc`·`kj` |
| 터미널 안 문서·웹 미리보기와 URL 열기 연결 | `app/kasaterm/src/webpane.rs`, `pane_shims.rs` |

`kasa-browser`는 호스트 순위 9이며 `kasa-remote`(8)의 일반 포트 전달·연결 인증과
`kasa-device`(6)의 기기 명부·푸시를 사용한다. `kasa-http`(10)와 앱(12)이 이를 받는다.
GUI·CEF를 의존하지 않고, 낮은 층에서 브라우저 크레이트로 되돌아가는 의존도 없다.

## 사용 기준

브라우저 조작과 인증은 카사브라우저의 `kb`를 사용한다. 연결이 없거나 지원하지 않는 동작이면
카사브라우저의 실행·설치·지원 여부를 확인하며 Google Chrome·`kc`·`kj`로 자동 전환하지 않는다.
기존 Chrome 프로필·로그인·북마크는 가져오기 원본으로 보존한다.

| 하려는 일 | 도구 |
|---|---|
| 카사브라우저 데스크톱 탭 읽기·조작 | `kb tabs`, `kb inspect`, `kb command`; `kb --help`와 `kb commands`에서 실제 계약 확인 |
| 로그인 항목 선택·안전한 채우기 | `kb command`의 `login.list`·`login.fill`; 비밀 값을 출력하거나 자동 제출하지 않는다 |
| 카사브라우저 폰 앱에 일 맡기기 | `kb command`의 `phone.*`, 또는 `kasaterm-cli phone browser` |
| 사람이 보는 기기에 링크 열기 | `kasaterm-cli open <url>`; 카사텀이 도착 기기를 정하고 OS 브라우저로 연다 |

OS 기본 브라우저 설정과 에이전트가 조작할 브라우저 선택은 별개다.
`kasachrome_machine`은 URL 도착 기기에도 쓰이는 기존 설정 키이므로 이 정리에서 바꾸지 않았다.

## 원격 CLI 로그인

원격 칸에서 HTTP(S) 로그인 링크를 열면, 맥의 카사텀이 `redirect_uri`, `redirect_url`,
`callback`, `oauth_callback` 쿼리에서 루프백 콜백을 찾는다. 미러나 지정 브라우저 기기가
콜백 포트를 같은 번호로 연 뒤 로그인 링크 원문을 브라우저에 넘긴다. 콜백 포트가 이미
쓰이는 중이면 이유를 알리고 원래 링크를 연다. `kasaterm-cli net list`에는 이 포트가
`by: oauth`로 표시된다.

HTTP는 콜백 경로의 첫 GET 또는 POST 응답을 끝까지 돌려준 뒤 포트를 닫는다. HTTPS는
원본 서버까지 TLS를 유지하므로 첫 TLS 연결이 끝날 때 닫는다. 사용하지 않았거나 연결이
끝나지 않으면 3분 뒤 닫힌다. 원격 개발 서버 URL 자체를 여는 방법은
[카사넷 포트 공유](kasanet.md)를 따른다.

macOS 칸에서는 `open <URL>`이 이 경로를 쓴다. Linux `kasa-serve-web`의 새 웹·원격
셸에서는 `BROWSER`가 비설정일 때 카사텀 열기 도우미를 넣으며, 사용자가 지정한 값은
그대로 쓴다. Linux에서 카사텀 미러가 붙어 있으면 도우미가 그쪽에 링크를 보낸다.

폰은 첫 버전에서 기존 쪽지·알림으로 제공자 링크를 연다. 로그인 완료에 루프백 콜백이
필요하면 브라우저 기기를 맥으로 선택한다. 폰에서 지원하려면 링크와 함께 원본 기기와
콜백 포트를 보내고, 앱 안 브라우저를 열기 전 [기존 포트 공유](kasanet.md#p5-보여-주기-폰-대상-2026-09-29)를
같은 포트로 세워야 한다. 제공자 URL은 그대로 보내고, 콜백 응답이나 만료 시 입구를 닫는다.

## 설정의 자리

카사텀 설정에는 계정·기기 단위로 켜고 고르는 것만 둔다. 브라우저 안의 일은 카사브라우저 설정에 둔다.

| 항목 | 자리 | 비고 |
|---|---|---|
| 학생이 보여 주려고 연 페이지를 열 기기(`kasachrome_machine`, 폰 포함) | 카사텀: 하단바 「브라우저」(Windows), 폰 「연결 기기 → 브라우저 기기」 | 예전 「브라우저 도구 · 크롬이 있는 기기」. 학생 도구는 각 기기의 `kb` 라 크롬 다리 고르기는 뺐다 |
| 폰에서 데스크톱 localhost 열기 | 카사텀 폰: 「연결 기기 → 개발 서버 열기」 | 카사텀 연결 기능 |
| 로그인 정보 사용 승인 | 그 맥에서 1Password 나 Touch ID 로 승인 | 카사텀에 켜고 고를 것은 없다 |
| 계정 슬롯의 격리 로그인 | 카사텀: 「계정」 슬롯의 방패 단추 | 카사브라우저 `--secret-open=<주소>` 로 새 시크릿 공간에 연다(맥은 `open -n -a … --args`). 카사브라우저가 없을 때만 슬롯 몫 Chrome 프로필로 연다 |
| 로그인 금고·북마크·탭 동기화 상태와 확인 | 카사브라우저 설정 「동기화」 | 카사텀은 뒤에서 맞추고 `sync.state.put` 으로 상태를 넘기며, 확인은 `POST /browser-sync/ask` 가 띄우는 시트에서만 한다 |
| 비밀번호와 패스키, 팝업을 허용한 사이트, 자동 업데이트 | 카사브라우저 설정 | 카사텀에 같은 항목을 두지 않는다 |

구현에는 기존 `kasachrome/` 도구, Chrome 전용 기기 연결, 카사브라우저가 없을 때 쓰는 격리 재인증의 Chrome 실행 경로가 남아 있다.
이들은 현재 사용 기준과 구분하며, Chrome 지원 폐기 때 함께 이행할 대상이다.
브라우저 엔진인 CEF/Chromium과 Chrome 데이터 가져오기는 Google Chrome 앱 조작과 구분한다.

## 폰 연결 계약

```text
kb phone.* → kasaterm-cli phone browser → RPC phone.browser
                                         ↓
                              kasa-browser::phone 대기열
                                         ↕
                 kasa-http /phone/browser/next · /phone/browser/result
                                         ↕ 계정 관문 또는 직통
                       카사브라우저 mobile/lib/agent → 웹뷰
```

실제 `kb` 호출은 `kb command '{"name":"phone.text"}'`처럼 이름 있는 명령을 사용한다.
사람 손이 필요한 로그인은 `kb phone-login {"url", "tabId"?}`가 `phone browser login <요청 JSON>`으로 맡긴다.
폰은 사람이 로그인을 마치고 「보내기」를 누를 때만 그 사이트 쿠키를 kb의 요청별 X25519 열쇠로 봉해 올린다.
그래서 이 대기열, 관문, CLI 출력에는 암호문만 지나간다. login은 사람을 기다리므로 RPC 시간 한도가 15분이고, 명령은
부른 쪽이 기다리는 동안 대기열에 남는다. 흐름과 봉투는 kasabrowser-go `docs/phone-login.md`가 정본이다.
폰이 `GET /phone/browser/next?wait=25`로 명령을 받아 실행한 뒤
`POST /phone/browser/result?id=...`에 JSON 또는 PNG를 올린다. 경로·RPC 이름·CLI 인자와
기존 푸시 분류 `phone-web`은 유지한다. 옛 `/phone/web/*`와 `phone web`은 복구하지 않는다.
주인이 아닌 폰은 거절한다. 브라우저가 열려 있지 않을 때 알림은 현재 카사텀 폰 앱으로 간다.

사람이 기기 앞에 없을 때의 1Password 로그인은 `kb login {"tabId", "approve": true}`가 `phone approve`(RPC `phone.approve`)로
묻는다. 폰·태블릿의 승인 화면은 카사텀 폰 앱의 것이고, 허락 뒤 단추를 누르는 일은 브라우저가 한다([remote-approval.md](remote-approval.md)).

카사텀 폰 앱의 링크 보기·설치·계정 화면은 계속 카사텀 소속이다. 별도 브라우저 앱의 탭 상태나
프로필을 그 화면에 복제하지 않는다. 브라우저 자체 푸시와 데스크톱 탭의 폰 실시간 조작은 별도 구현 과제다.
[예전 Chrome 거울 설계](chrome-mirror.md)는 미구현 제안이며 현재 기능의 계약이 아니다.

## 변경 검증

- `cargo test -p kasa-browser -p kasa-device -p kasa-remote -p kasa-http`
- `cargo test -p kasa-socket`, `cargo test -p kasaterm --bin kasaterm`
- `cargo clippy --all-targets`, `python3 scripts/check-workspace.py`
- 브라우저 저장소의 연결 변경: `go test ./internal/kasaterm ./internal/browser ./internal/control ./cmd/kb`

카사텀 연결 변경은 카사텀 preview 절차로 낸다. 카사브라우저 엔진·UI 변경은 그 저장소의
격리 빌드·검증·설치 절차를 따른다. 사용자 브라우저·로그인 프로필을 재시작하거나 교체해서 검증하지 않는다.
