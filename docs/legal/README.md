# KASA 공개 약관·개인정보처리방침

한국어 정본은 [이용약관](terms.ko.md)과 [개인정보처리방침](privacy.ko.md)이다. [영문 이용약관](terms.en.md)과 [영문 개인정보처리방침](privacy.en.md)을 함께 유지한다. 문서에 표시한 빈칸은 운영자 결정과 법률 검토 뒤 채운다.

## 게시

Python 환경에 Python-Markdown이 필요하다. `python3 docs/legal/build-site.py <출력-폴더>`로 정적 파일을 생성한다. 출력 폴더의 내용만 ZIP으로 묶어 Cloudflare Pages의 KASA 공개 사이트에 프로덕션 배포한다. 루트와 `/terms/`, `/privacy/`, `/en/`, `/en/terms/`, `/en/privacy/`가 로그인 없이 HTTPS 200을 반환하고 언어 전환과 홈·문서 링크가 맞는지 검사한다.

홈페이지는 [2rami.dev 자기소개](https://2rami.dev/whoami)의 어두운 바탕, 민트색 터미널 프롬프트, 타이포그래피를 참조한다. 카사텀 화면은 2rami.dev 포트폴리오에서, 모바일 화면은 검증용 이미지 `mobile/test/goldens/hub_minimap.png`에서, 런처 화면은 격리된 앱 실행에서 가져왔다. Inter와 Pretendard는 사이트에서 직접 제공한다.

## 메인 일러스트레이션

내장 ImageGen으로 `mobile/assets/original/umbrella-pair.png`를 캐릭터 정체성 참고로 사용했다. 게시용 이미지는 [assets/hero-rain.webp](assets/hero-rain.webp)다.

```text
Use case: illustration-story. Create a new wide editorial hero illustration for the KASA product site, with the supplied original mascot pair as an identity reference. The exact same two KASA mascots must be immediately recognizable: Tsuyu on the left has ice-blue long side ponytails, straight bangs, two lavender bows, blue eyes, a white sailor dress with pale blue bow and dark mary janes. Ame on the right has pale warm-blonde twin buns, yellow bows, amber eyes, a matching white sailor dress with a pale yellow bow and dark mary janes. They share their single familiar umbrella, half ice blue on the left and half pale lemon on the right, with a simple charcoal handle. Use the same cute, small, round-faced chibi proportions and clear inked silhouettes as the reference. Reimagine their poses naturally, standing side by side under the umbrella, with slightly different expressions but matched facial drawing, line weight and finish. A calm midnight rain scene: near-black charcoal background, quiet teal light reflecting on black wet pavement, very sparse rain and reflected ripples, restrained hints of aqua and amber, subtle film grain. Foreground characters brightly legible and crisply painted with editorial-quality cel shading and restrained soft highlights. Treat the night setting as breathing room, no buildings, excessive glow or scenery. Wide horizontal composition around 3:2, centered pair at human focal scale, umbrella apex, feet and subtle reflection completely inside the image, with generous safe margins on every edge for mobile adaptation. No typography, lettering, symbols, logos, frames, other characters or props. This is an illustration to sit inside a charcoal terminal-themed homepage; make the backdrop dark and the reference mascot identities exact.
```

## 현행 코드의 근거

서울 관문은 계정·기기·OAuth 신원·프로필 데이터를 `relay.sqlite3`로 옮겼다. 기존 JSON과 아바타 폴더는 이전 입력과 복구용 형식이다. 운영 중인 SQLite 스냅샷은 매일 미니에 전송하면서 암호화하고 30일간 보관한다. 계정 전체의 보유 및 탈퇴 후 파기 기한은 별도로 확정해야 한다. [관문 운영 문서](../seoul-gateway.md#계정-저장소-sqlite-전환)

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
