# KASA Google 로그인 이전 계획

## 현재 상태

Google Cloud Console의 `momeowmo` 프로젝트(번호 `806910604268`)에서 웹 클라이언트 `kasaterm`과 두 운영 콜백을 확인했다. 프로젝트 브랜드는 `gws`이며 홈페이지·개인정보처리방침·이용약관 URL이 비어 있다. 인증 센터는 브랜드가 표시되지 않고 프로젝트에 민감 또는 제한 범위 검토가 필요하다고 보고한다. 프로젝트에 `gmail.readonly`가 등록되어 있고 다른 OAuth 클라이언트도 있다. 카사 관문의 실제 로그인 요청은 신원 범위만 사용한다. 두 운영 주소의 `/relay/oauth/providers`에서 Google·GitHub가 켜져 있고 공개 가입도 켜져 있다.

## 준비

1. 새 프로덕션 프로젝트를 결정된 운영 주체의 Google 조직 또는 계정에 만든다. 공개 사용자 가입을 위해 Audience는 External로 설정한다. 테스트는 운영과 분리하여 허용된 계정만 사용한다.
2. Google Auth Platform의 Branding에서 앱 이름을 KASA로 맞춘다. 앱 기능을 설명하는 홈페이지 `https://kasa.page/`, 최종 개인정보처리방침 `https://kasa.page/privacy/`, 최종 이용약관 `https://kasa.page/terms/`를 등록한다. 홈페이지의 문서 링크와 콘솔 URL을 일치시킨다. 공개 사용자 지원 메일과 별도의 개발자 알림 연락처를 등록한다. 사용자 지원 메일이 목록에 없으면 소유 계정 또는 관리 가능한 Google 그룹을 사용한다. 로고는 브랜드와 일치하는 정사각형 이미지로 준비한다. [모바일 KASA 아이콘](../../mobile/assets/icons/kasa.png)은 검토할 수 있는 기존 자산이다. Google은 120×120을 권장하며 Console이 안내하는 용량·형식을 따른다.
3. Authorized domains에 `kasa.page`와 `debimarlene.com`을 등록한다. 신규 프로젝트 Owner 또는 Editor인 계정으로 Search Console 속성 소유권을 확인한다. 검증이 필요하면 각 DNS 영역에 Search Console이 제시한 TXT를 추가하고 소유권을 확인한다.
4. 웹 서버인 관문용 Web application 클라이언트에 아래 HTTPS 콜백을 정확히 등록한다. 앱의 자체 URL 스킴·루프백 주소는 관문 이후 단계에 쓰인다. Google Data Access와 실제 인가 요청은 기본 OIDC 범위 `openid email profile`로 맞춘다.
   - `https://kasaterm.kasa.page/relay/oauth/google/callback`
   - `https://kasaterm.debimarlene.com/relay/oauth/google/callback`
5. 운영에 쓸 영구 공개 URL과 법률 검토를 마친 방침으로 브랜드 확인을 제출한다. 콘솔의 Publishing 및 Verification 상태와 지원 메일을 확인한다.

## 계정 연속성

[Google의 OpenID Connect 문서](https://developers.google.com/identity/openid-connect/openid-connect)는 `sub`가 Google 계정별로 고유하고 바뀌지 않는다고 명시한다. [Google Discovery](https://accounts.google.com/.well-known/openid-configuration)의 `subject_types_supported`는 `public`이다. OIDC 공개 식별자는 모든 클라이언트에 같은 값을 사용한다. [OpenID Connect Core §8](https://openid.net/specs/openid-connect-core-1_0.html#SubjectIDTypes)

관문은 Google 발급자·서명·`aud`·nonce·확인된 이메일을 검증한 뒤 저장된 `google:<sub>`로 내부 KASA 계정을 찾는다. `aud`는 새 클라이언트 ID에 맞게 바뀌며 기존 계정 키에 사용되지 않는다. 이메일 일치는 계정 결합의 근거가 아니다. 기존 기기 토큰은 관문의 계정·기기 장부에서 검증하므로 장부를 보존하면 클라이언트 교체로 토큰을 재발급할 필요가 없다. 처음 새 클라이언트로 로그인할 때 Google에서 추가 동의를 요청할 수 있다.

## 시험과 운영 교체

1. 기존 클라이언트에서 통제된 기존 KASA 시험 계정으로 기준 로그인에 성공한다. 테스트 프로젝트·관문에서 새 클라이언트의 서명된 토큰과 같은 Google 계정의 `sub` 일치 여부를 검사한다. ID 토큰 원문이나 `sub` 값은 로그에 출력하지 않고 일치 여부만 기록한다. 이전 운영 자격을 시험 환경에 옮기기 전에 안전한 검증 경로와 시험 계정을 확보한다.
2. 기존 연결을 담은 시험 장부에서 새 Google 로그인이 가입 선택으로 가지 않고 기존 KASA 계정 ID로 끝나는지 확인한다. PC·폰·런처의 정상 로그인, 기존 기기 토큰, 예전 주소의 확인 코드 경로, GitHub와 비밀번호 로그인을 함께 검사한다. 식별자나 계정이 달라지면 공용 가입이나 이메일 자동 결합을 이용해 해결하지 않는다.
3. 사용자 승인 뒤 현재 관문의 계정·기기·OAuth 저장본과 이전 Google 자격을 접근이 제한된 위치에 백업한다. 계정 저장소 작업 담당자와 교체 시각을 조율한다. 두 콜백을 확인하고 `KASA_OAUTH_GOOGLE_CLIENT_ID`와 `KASA_OAUTH_GOOGLE_CLIENT_SECRET`만 짝으로 교체한다. 관문을 재시작하면 진행 중인 로그인이나 관리 세션은 다시 시작해야 할 수 있다. 비밀은 서버 전용 보관 경로로 전달한다.
4. 두 운영 주소에서 기존 사용자, 등록 기기, Google 가입 선택·로그인, GitHub, 비밀번호 경로를 확인한다. 기존 사용자가 신규 가입으로 분류되거나 새 자격 교환에 실패하면 옛 Google 두 값을 함께 되돌리고 배포 전 기준 점검을 반복한다. 동시에 갱신된 계정 장부를 과거 백업으로 덮어쓰지 않는다. 확인 기간이 끝난 뒤에 별도 판단으로 옛 `kasaterm` 클라이언트를 폐기하며, 같은 프로젝트의 다른 클라이언트는 각각의 담당 흐름을 유지한다.

## 사람이 결정하거나 승인할 항목

- 새 프로젝트의 관리 계정. 운영 명의는 약관의 운영 주체(이라미)와 맞춘다. 공개 문의 메일은 `support@kasa.page` 이고, 콘솔의 사용자 지원 메일은 소유 계정이나 Google 그룹만 고를 수 있어 관리 계정 메일을 쓴다.
- 약관·개인정보처리방침은 2026-12-14 시행본이 게시돼 있다. 법률 검토를 받으면 결과를 반영한다.
- 콘솔이나 Search Console이 요구하는 계정 본인 확인 또는 조직 권한 승인(요구 시).
- 시험 결과 검토 후 운영 Google OAuth 자격 교체 승인.

[Google 브랜드 확인 요건](https://support.google.com/cloud/answer/13464321) · [Google Auth Platform 브랜딩 설정](https://support.google.com/cloud/answer/15549049) · [Google OAuth 2.0 정책](https://developers.google.com/identity/protocols/oauth2/policies) · [관문 배포 문서](../seoul-gateway.md)
