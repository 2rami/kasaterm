# KASA 공개 약관·개인정보처리방침

한국어 정본은 [이용약관](terms.ko.md)과 [개인정보처리방침](privacy.ko.md)이다. [영문 이용약관](terms.en.md)과 [영문 개인정보처리방침](privacy.en.md)을 함께 유지한다. 문서에 표시한 빈칸은 운영자 결정과 법률 검토 뒤 채운다.

## 게시

Python 환경에 Python-Markdown이 필요하다. `python3 docs/legal/build-site.py <출력-폴더>`로 정적 파일을 생성한다. 출력 폴더의 내용만 ZIP으로 묶어 Cloudflare Pages의 KASA 공개 사이트에 프로덕션 배포한다. 루트와 `/terms/`, `/privacy/`, `/en/`, `/en/terms/`, `/en/privacy/`가 로그인 없이 HTTPS 200을 반환하고 언어 전환과 홈·문서 링크가 맞는지 검사한다.

홈페이지는 [2rami.dev 루트](https://2rami.dev/)의 종이색 바탕, 큰 청색 글자, 스크롤로 커지는 카드와 앱 목록을 사용한다. 원본은 `2rami/geono-hub`의 `src/styles/landing.css`, `src/client/Opening.tsx`, `src/client/Words.tsx`다. 카사 사이트는 공통 장면 스타일을 [landing.css](landing.css)에 가져오고, 스크롤 연출을 [landing.js](landing.js)에서 실행한다. 카사텀 화면은 2rami.dev 포트폴리오에서, 모바일 화면은 검증용 이미지 `mobile/test/goldens/hub_minimap.png`에서, 런처 화면은 격리된 앱 실행에서 가져왔다. Anton, Inter와 Pretendard는 사이트에서 직접 제공한다.

## 메인 일러스트레이션

내장 ImageGen으로 `mobile/assets/original/umbrella-pair.png`를 캐릭터 정체성 참고로 사용했다. 게시용 이미지는 [assets/hero-rain.webp](assets/hero-rain.webp)다.

```text
Use case: illustration-story. Create a new wide editorial hero illustration for the KASA product site, with the supplied original mascot pair as an identity reference. The exact same two KASA mascots must be immediately recognizable: Tsuyu on the left has ice-blue long side ponytails, straight bangs, two lavender bows, blue eyes, a white sailor dress with pale blue bow and dark mary janes. Ame on the right has pale warm-blonde twin buns, yellow bows, amber eyes, a matching white sailor dress with a pale yellow bow and dark mary janes. They share their single familiar umbrella, half ice blue on the left and half pale lemon on the right, with a simple charcoal handle. Use the same cute, small, round-faced chibi proportions and clear inked silhouettes as the reference. Reimagine their poses naturally, standing side by side under the umbrella, with slightly different expressions but matched facial drawing, line weight and finish. A calm midnight rain scene: near-black charcoal background, quiet teal light reflecting on black wet pavement, very sparse rain and reflected ripples, restrained hints of aqua and amber, subtle film grain. Foreground characters brightly legible and crisply painted with editorial-quality cel shading and restrained soft highlights. Treat the night setting as breathing room, no buildings, excessive glow or scenery. Wide horizontal composition around 3:2, centered pair at human focal scale, umbrella apex, feet and subtle reflection completely inside the image, with generous safe margins on every edge for mobile adaptation. No typography, lettering, symbols, logos, frames, other characters or props. This is an illustration to sit inside a charcoal terminal-themed homepage; make the backdrop dark and the reference mascot identities exact.
```

## 웹 앱 아이콘

각 제품의 원래 아이콘을 편집 대상으로, 메인 그림을 화풍 참고로 사용해 내장 ImageGen으로 [카사텀](assets/terminal-painted.webp), [카사 모바일](assets/mobile-painted.webp), [카사런처](assets/launcher-painted.webp) 웹 아이콘을 만들었다. 카사텀 원본은 채택된 KasaTerm 제품 아이콘, 모바일 원본은 `mobile/ios/Runner/Assets.xcassets/AppIcon.appiconset/`, 런처 원본은 `kasalauncher/brand/launcher-icon.png`다.

```text
Use case: style-transfer. Image 1 is the exact existing KASA app icon to edit; its visual identity, characters, composition, camera crop, and all props are the source of truth. Image 2 is the KASA rainy-night main illustration, serving ONLY as a reference for the brushwork, inking, cel shading, organic edge texture, and rendering finish. Apply only those finish qualities from image 2 onto image 1. Preserve every identity and every facial expression from image 1, its character count, hair silhouettes and hair colors, outfits, ornaments, body poses, focal scale, hand gestures, composition, crop and framing, umbrella shape and color split, and every existing prop. Do not use the hero's cast, facial expression, poses, composition, rainy night background, palette, or stage lighting as content. Preserve the original icon's background colors and its square outline/corner transparency from image 1. The result must read like the same icon with slightly more polished hand-inked linework, subtle cel highlights and shadows, and fine rendering texture. Keep the small-icon readability, no lettering, no watermarks.

Image 1 shows only Tsuyu, winking one eye, long pale-blue hair and lavender bow clips, holding her original umbrella handle with both hands. Preserve her winking face and mouth, the blue/yellow umbrella cropped by the upper/right edge, and the existing raised white rounded-square tile with transparent outside corners. Do not add a phone, screen, cursor or other object.
Image 1 shows only Tsuyu, winking one eye, long pale-blue hair and lavender bow clips, holding the original umbrella handle and with the small blue phone/chat badge present on the lower right. Preserve all of those, including the phone badge in its exact original location and the existing white background and edge crop.
Image 1 has exactly four original characters in a 2-by-2 arrangement under the same umbrella. Top-left blue-haired Tsuyu, top-right blonde twin-bun Ame, bottom-left silver-haired winking Shirayuki, and bottom-right green-haired Shizuku with her green cap and magnifying glass. Preserve all four and their exact positions, expressions, outfits, poses, props, framing and relative sizes. Preserve the light-blue rainy rounded app tile and its original transparent outside corners.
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
