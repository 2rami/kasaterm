# KASA 공개 약관·개인정보처리방침

한국어 정본은 [이용약관](terms.ko.md)과 [개인정보처리방침](privacy.ko.md)이다. [영문 이용약관](terms.en.md)과 [영문 개인정보처리방침](privacy.en.md)을 함께 유지한다. 운영자 정보·문의처·보관 기한을 바꾸면 한·영 네 문서를 함께 고친다. 보관 기한은 관문 코드와 서버 설정([관문 문서](../seoul-gateway.md))에서 확인한 값이라, 보관·삭제 동작을 바꾸는 변경은 방침도 함께 고친다. 문의 메일 `support@kasa.page` 는 Cloudflare Email Routing(kasa.page 영역)이 운영자 메일로 넘긴다.

## 게시

Python 환경에 Python-Markdown이 필요하다. `tools/share-web/build.sh`로 링크로 보기의 쪽을 굽고 `tools/share-web/site.sh <새-출력-폴더>`로 홈페이지·약관과 `/v/`를 한 벌로 생성한다(배포가 사이트를 통째로 바꾸므로 `build-site.py`만 올리면 `/v/`가 사라진다). 출력 폴더의 내용만 ZIP으로 묶어 Cloudflare Pages의 KASA 공개 사이트에 프로덕션 배포한다. 루트와 `/terms/`, `/privacy/`, `/en/`, `/en/terms/`, `/en/privacy/`가 로그인 없이 HTTPS 200을 반환하고 언어 전환과 홈·문서 링크가 맞는지 검사한다.

홈페이지는 2rami.dev와 같은 옷(종이색 바탕, 하늘색 Anton 기운 글자, 라임 알약, 잉크 테두리)을 입는다. 첫 화면은 큰 KASA 글자 앞에 우산 두 아이, 그다음 영상 판, 앱 줄 목록(가운데 온 줄이 진해지고 배경이 그 앱 색으로 바뀐다), 런처 받기 띠, 바닥 순서다. 스타일은 [landing.css](landing.css), 스크롤 반응은 [landing.js](landing.js)에 있다. Anton, Inter와 Pretendard는 사이트에서 직접 제공한다.

## 그림

새로 그리지 않고 원본 캐릭터 그림만 쓴다. 첫 화면과 아이콘이 같은 화풍이어야 해서다.

- 첫 화면: `mobile/assets/original/umbrella-pair.png`를 [assets/kasa-pair.webp](assets/kasa-pair.webp)로 옮겼다. 공유 미리보기 [assets/og.png](assets/og.png)는 같은 그림과 KASA 글자로 만든다.
- 영상: [assets/film/](assets/film/)의 `kasa.mp4`(24초, 곡 포함)는 kasaframe으로 만든 본편이고, `kasa-loop.mp4`는 그 가운데 12.7초를 1280px로 줄인 무음 반복판, `kasa-poster.webp`는 엔드카드다. 반복판은 화면에 보일 때만 돌고(움직임 줄이기·데이터 절약 설정이면 포스터만), 단추를 누르면 본편으로 바꿔 소리와 함께 처음부터 튼다. 곡은 Pixabay의 Kawaii Friends(ckotty3, Pixabay Content License — 상업 이용 가능, 표기 의무 없음)다. mp4는 Git LFS로 둔다.
- 앱 아이콘: [assets/apps/](assets/apps/)는 각 앱의 원래 캐릭터 아이콘이다(`2rami/geono-hub`의 `public/kasa/apps/`와 같은 파일). 카사텀 모바일만 iOS 앱 아이콘(`mobile/ios/Runner/Assets.xcassets/AppIcon.appiconset/`)을 줄였다 — geono-hub 의 `kasaphone` 은 별개 앱(AI 대신 전화·문자)이다. 앱 목록과 한 줄 설명은 카사런처 카탈로그(`kasalauncher/catalog/catalog.json`)를 따른다. 공개 내려받기가 없는 카사펫은 넣지 않는다.

## 현행 코드의 근거

서울 관문은 계정·기기·OAuth 신원·프로필 데이터를 `relay.sqlite3`로 옮겼다. 기존 JSON과 아바타 폴더는 이전 입력과 복구용 형식이다. 운영 중인 SQLite 스냅샷은 매일 서울에서 암호화해 백업 맥북으로 보내고 30일간 보관한다. 계정 전체의 보유 및 탈퇴 후 파기 기한은 별도로 확정해야 한다. [관문 운영 문서](../seoul-gateway.md#계정-저장소-sqlite-전환)

| 데이터와 처리 | 소스 및 저장 위치 |
| --- | --- |
| 아이디·솔트와 비밀번호 해시, 가입 시각, OAuth 연결 및 표시 정보 | [relay_auth.rs](../../crates/kasa-identity/src/relay_auth.rs), [oauth_accounts.rs](../../crates/kasa-identity/src/oauth_accounts.rs), [relay_db.rs](../../crates/kasa-identity/src/relay_db.rs). `relay.sqlite3` |
| 기기 토큰 해시·기기 정보·에이전트 계정 목록, KasaNet 노드 ID | [gateway.rs](../../crates/kasa-gateway/src/gateway.rs), [gateway_kasanet.rs](../../crates/kasa-gateway/src/gateway_kasanet.rs). `relay.sqlite3`, `relay-kasanet-ids.json` |
| 닉네임·아바타, 운영 집계 | [gateway_profile.rs](../../crates/kasa-gateway/src/gateway_profile.rs), [gateway_admin.rs](../../crates/kasa-gateway/src/gateway_admin.rs). `relay.sqlite3`, `relay-usage.json` |
| GitHub App 연결, 승인 대기 및 감사 기록 | [connections.rs](../../crates/kasa-identity/src/connections.rs), [account-connections.md](../account-connections.md). `connections/`의 계정별 봉인 파일과 `audit.jsonl` |
| 계정 공통 설정, 암호화한 웹 로그인·브라우저 동기화, 별도 에이전트 로그인 동기화 | [gateway.rs](../../crates/kasa-gateway/src/gateway.rs), [gateway_login_vault.rs](../../crates/kasa-gateway/src/gateway_login_vault.rs), [gateway_agent_chains.rs](../../crates/kasa-gateway/src/gateway_agent_chains.rs). `account-sync/`, `login-vault/`, `browser-sync/`, `agent-chains/` |
| 선택한 대화 보관·복원, 공유 방, 작업 도우미 | [gateway_conversations.rs](../../crates/kasa-gateway/src/gateway_conversations.rs), [gateway_shared_rooms.rs](../../crates/kasa-gateway/src/gateway_shared_rooms.rs), [gateway_workspace.rs](../../crates/kasa-gateway/src/gateway_workspace.rs). `conversation-archives/`, `shared-rooms/`, `workspace-assistant/` |
| APNs·승인·알림 얼굴 캐시, Ad Hoc 설치 | [gateway_push_alert.rs](../../crates/kasa-gateway/src/gateway_push_alert.rs), [gateway_approvals.rs](../../crates/kasa-gateway/src/gateway_approvals.rs), [gateway_install/enroll.rs](../../crates/kasa-gateway/src/gateway_install/enroll.rs). `relay-push.json`, `relay-approval-keys.json`, `relay-approvals-audit.jsonl`, `relay-push-faces.json` 및 `relay-push-faces/`, `relay-install/` |
| 런처 기기별 앱 상태·업데이트 요청, 진단·피드백 | [gateway_launcher.rs](../../crates/kasa-gateway/src/gateway_launcher.rs)의 메모리 상태 및 [feedback.rs](../../crates/kasa-gateway/src/feedback.rs)의 조건부 Discord 전달 |

탈퇴가 배포되면 저장 항목과 파기 절차를 다시 대조한다. 로그 회전, 백업 회전과 인증 만료는 각각 해당 항목에 적용된다.
