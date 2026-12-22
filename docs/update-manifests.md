# Kasa 업데이트 매니페스트

## 주소와 서명

앱마다 `https://update.kasa.page/<app>/stable.json`과 `preview.json`을 발행한다. 매니페스트는 앱과 채널 안에서 플랫폼별 최신 자산을 기록한다. macOS가 먼저 게시되고 Windows가 뒤따르는 동안 두 플랫폼의 버전은 달라도 된다.

외부 JSON에는 `key_id`, `payload`, `signature`가 들어간다. `payload`는 원본 UTF-8 JSON의 표준 padded Base64이고, `signature`는 그 바이트 전체에 대한 64바이트 Ed25519 서명이다. 클라이언트에 핀한 키로 서명을 검증한 뒤 페이로드의 스키마·앱·채널을 확인한다. 카사텀의 초기 키 ID는 `kasaterm-v1`이다. 앱마다 키를 따로 핀한다.

페이로드의 `schema`는 `kasa-update/1`이고 `app`, `channel`, `artifacts`를 갖는다. `artifacts`의 키는 `darwin-arm64`, `windows-amd64` 같은 플랫폼 ID다. 각 값에는 다음 항목을 넣는다.

| 항목 | 값 |
|---|---|
| `version`, `revision` | OS에 설치되는 버전 번호, 그 자산을 만든 Git 커밋 |
| `published_at` | 해당 플랫폼의 UTC 발행 시각(RFC 3339) |
| `file`, `url`, `size` | 파일 이름, HTTPS 다운로드 주소, 바이트 단위 크기 |
| `sha256`, `minimum_os` | 소문자 64자리 해시, 호환되는 최소 OS 버전 |
| `sparkle_ed25519` | Sparkle을 쓰는 앱의 자산 서명(Base64). OS 코드 서명도 설치 전에 기존 방식으로 검사한다. |

초기 카사텀 자산과 이후 자산은 기존 GitHub Releases에서 받는다. 매니페스트와 산출물의 SHA-256을 확인하고, 기존 Sparkle 서명과 macOS 코드 서명 검증을 유지한다. 해시가 달라질 수 있으므로 게시한 버전의 자산을 같은 이름으로 교체하지 않는다.

## 카사텀 발행

1. `.github/workflows/release.yml`은 DMG/MSI와 기존 Sparkle 서명을 검증한다. `tools.release.feed_publish`는 검증한 자산에서 서명된 매니페스트를 만들어 기존 Appcast와 공개 경로용 XML을 같은 커밋에 싣는다.
2. Pages의 기존 `/appcast*.xml` 주소는 예전 앱에서 계속 읽는다. `/kasaterm/<channel>/{macos,windows}.xml`과 `/kasaterm/<channel>.json`도 GitHub Pages에서 발행한다. `update.kasa.page`는 이 경로를 그대로 제공한다.
3. CI는 Pages가 게시한 바이트를 검사한다. preview macOS와 Windows 발행이 따로 돌아도 현재 발행 대상 플랫폼 항목만 바꾼다. 릴리스 파일과 기존 피드의 신원을 확인할 수 없으면 발행을 멈춘다.

최초 이관은 기존 공개 피드와 GitHub 릴리스 자산이 일치할 때 `python3 -m tools.release.update_manifest --bootstrap`으로 로컬에서 생성한다. 발행 비밀 `KASA_UPDATE_MANIFEST_ED25519`에는 전용 Ed25519 PEM을 등록한다. 같은 이름의 공개키는 검증자에 들어가며 개인키와 Sparkle 자산 서명 키는 각각 관리한다.

전환 전에 시작한 CI가 기존 preview 피드만 올린 경우 최신 main의 깨끗한 체크아웃에서 `python3 -m tools.release.update_manifest --sync-preview`로 카사텀 중앙 preview 피드를 맞춘다. 공개 릴리스와 산출물 신원을 대조한 뒤 이전보다 높은 버전만 로컬에 반영한다.

앱 안 업데이터는 채널과 상관없이 stable 피드를 보고, 기기마다 「업데이트 자동 받기」만 고른다([빠른 자동 업데이트](automatic-preview-updates.md) 「처음 한 번: 받는 기기」).
런처의 카사텀 채널 선택은 런처가 설치·갱신할 때만 쓴다.

> 바뀜(2026-12-17): 그 전에는 런처의 명시적인 카사텀 채널 선택이 다음에 앱을 시작할 때 앱 안 업데이터에도 적용됐다. preview에서 stable로
> 갈아타도 높은 버전이 이미 설치돼 있으면 stable이 따라올 때까지 그 버전을 사용했다. 자동 줄의 버전이 두 채널에 같은 파일로 나가면서 앱은 런처의 채널을 읽지 않는다.

다른 카사 앱은 기존 창구를 계속 제공하면서 앱별로 같은 스키마를 도입한다. 브라우저의 `/v1/` 경로는 기존 클라이언트용으로 제공한다. 카사펫은 현행 로컬 설치 항목이다.

## 정식 승격

자동 줄의 버전은 검증을 마친 뒤 같은 자산으로 stable 매니페스트와 두 종류의 Appcast 에도 실린다([빠른 자동 업데이트](automatic-preview-updates.md)
「정식 승격」). 승격 실행은 `stable.json` 을 같은 키로 다시 서명하고, preview 와 stable 의 플랫폼 항목은 같은 버전·같은 서명을 가리킨다.
Windows 가 뒤따르는 동안에는 macOS 항목만 앞서 있다. 이미 나간 preview 버전은 `promote.yml` 로 올린다.

> 바뀜(2026-12-17): 그 전에는 같은 태그의 macOS·Windows preview 자산을 각각 7일 이상, 실제로 쓴 기기 두 대 이상에서 크래시·설치 실패
> 없이 관측한 뒤 `tools.release.promotion_candidate` 로 후보를 판정하고 사람이 승인한 다음 게시하기로 했었다. 그 판정 도구는 걷었다.
