# 키체인 비밀 읽기 승인

학생이 비밀(토큰·암호·API 키)을 요청하면 그 맥 앞의 사람이 Touch ID로 허락하고, 앱이 로그인 키체인에서 승인된 항목만 꺼낸다.

폰 Face ID로 허락하던 길은 걷었다(2026-12-25). 비밀번호·패스키는 카사브라우저가 1Password로 채우게 됐고, 폰으로 온 요청은
2026-12-16이 마지막이었다. 폰 열쇠 등록·믿기·관문 서명 확인도 함께 없앴다. 키체인에 남은 `kasaterm.1password` 항목은
더 읽지 않는다.

```
학생 칸  kasaterm-cli secret read <서비스>[#계정]            (secret run -e NAME=<서비스>[#계정] -- 명령 도 같다)
  → CLI 가 참조를 keychain://<서비스>[#계정] 꼴로 바꿔 앱 소켓 op.secret 에 — 연결을 붙든 채 기다린다
  → 앱: 참조 모양과 사람이 맥 앞에 있는지를 보고 Touch ID 창에 학생과 항목을 보인다
  → 앱이 키체인에서 꺼내 소켓으로 요청한 프로세스에만(read: stdout, run: 자식 환경)
```

## 승인 창

- 그 맥의 키보드나 마우스를 최근 3분 안에 쓴 때만 띄운다. 빈 자리에는 띄우지 않고 `nobody_here`로 거절한다.
- 한 번에 한 요청만 보인다. 성공한 인증은 그 요청에만 쓴다. KASA 계정 로그인이 없어도 된다.
- 2분 동안 응답이 없으면 창을 닫고 `expired`, 「취소」는 `cancelled`다.
- 시스템 창에 항목 이름이 다 들어가지 않는 요청은 잘라 보이지 않고 `too_many_items`로 거절한다. 못 본 항목을 허락하게 두지 않는다.
- Touch ID가 없는 기기(맥 미니·Windows)와 원격으로 쓰는 맥에서는 `touch_id_missing`이나 `nobody_here`로 거절한다.

## 키체인 항목 고르기

- 참조는 `keychain://<서비스>[#계정]`. 계정은 마지막 `#` 뒤다. CLI 에서는 `서비스` · `서비스#계정` 만 쳐도 된다.
- 앱은 먼저 일반 암호(`kSecClassGenericPassword`, 서비스=`서비스`)를, 없으면 인터넷 암호(서버=`서비스`)를 찾는다.
  계정을 안 주면 그 서비스의 첫 항목이다. `security add-generic-password -s 서비스 -a 계정 -w` 로 넣은 것이 그대로 읽힌다.
- **처음 꺼내는 항목은 키체인 접근 허용 창이 한 번 더 뜬다**(항목을 만든 앱이 kasaterm 이 아니면). 「항상 허용」을 눌러야 다음부터
  창 없이 나온다. Touch ID 승인과 별개라 이 창에서 거절하면 `keychain_denied` 다. 「항상 허용」은 앱 서명에 묶이므로 같은 서명의
  업데이트 버전은 다시 묻지 않는다.
- 값은 글자(UTF-8)만 넘긴다. 아니면 `not_text`.

## 지키는 것

- **학생은 키체인에 직접 손대지 않는다.** 학생 프로세스가 `security find-generic-password -w` 로 읽으려 하면 macOS 가
  그 맥에 허용 창을 띄운다. 소켓·`kasaterm-cli` 에는 키체인 쓰기·목록 동작이 없다. 값은 대화·로그·레포·감사 줄 어디에도 안 적는다.
- **범위는 「이 맥 키체인의 아무 항목」이다**(2026-10-19 결정). 금고 같은 울타리가 없으니 승인 창의 항목 이름을 사람이 보고
  판단한다. 참조는 16개·256자까지, 제어 문자 없이.
- **요청마다 한 번.** 인증은 요청 전용 컨텍스트로 하고 다시 쓰지 않는다. 연달아 읽기는 `secret run -e A=… -e B=…` 한 요청에 참조 여럿으로.
- **요청한 칸이 살아 있을 때만.** 승인 전후로 요청한 프로세스를 다시 보고, 사라졌으면 값을 꺼내지 않는다.
- **감사.** `~/.config/kasaterm/op-audit.jsonl`(0600, 2MB 에서 한 번 돌림): 시각·요청 id·학생·칸·폴더·참조·결과(꺼냄/거부 이유). 값 없음.

소켓 방법 `op.secret`·CLI 별칭 `op`·모듈 `op_approval`·감사 파일 이름의 `op` 는 1Password 로 읽던 때의 이름이다.

## CLI

| 명령 | 하는 일 |
|---|---|
| `kasaterm-cli secret read <서비스>[#계정]` | 승인되면 값을 표준 출력으로(끝 줄바꿈 없음). 터미널에 바로 찍히면 거절(`--reveal` 로만) |
| `kasaterm-cli secret run -e NAME=<서비스>[#계정] [-e …] -- <명령…>` | 승인 한 번으로 여러 참조. 값은 자식 환경으로만 가고, 자식 출력에 그 값이 나오면 `<concealed>` 로 가린다 |

`op` 는 `secret` 의 별칭이다. `op://…` 참조는 「1Password 는 걷었어요」로 거절한다.

거절 코드: `bad_ref` · `touch_id_denied` · `touch_id_missing` · `nobody_here` · `too_many_items` · `approval_busy` · `expired` ·
`cancelled` · `not_found`(그 키체인 항목 없음) · `keychain_denied`(접근 허용 창에서 거절) · `not_text`.

카사크롬 로그인 채우기(`kasachrome/README.md` 「로그인 채우기」)가 `secret read web:<host>[#계정]` 을 부르고 stderr 마지막 줄 끝의
`(코드)` 로 거절 사유를 가른다(`kasachrome/mcp/login.mjs`). 이 꼴을 바꾸면 그쪽도 맞춘다.

## 시험

- 맥(`cargo test -p kasa-device op_approval`): 참조 모양, 시스템 응답별 결정, 창에 다 못 싣는 요청의 거절.
- CLI(`cargo test -p kasa-socket keychain_refs`): 짧은 꼴 → `keychain://`, `op://` 거절.
- 격리 실행은 사람의 키체인도 Touch ID 도 부르지 않고 `isolated_run` 으로 거절한다. Touch ID 와 접근 허용 창은 사람이 실기에서 확인한다.

## 자리

| 자리 | 파일 |
|---|---|
| 참조·키체인 꺼내기·감사 | `crates/kasa-device/src/op_approval.rs` |
| Touch ID 창 | `crates/kasa-device/src/op_approval/touch_id.rs` |
| 소켓 `op.secret`(칸·폴더를 소켓 상대 pid 에서) | `app/kasaterm/src/socket.rs` · `crates/kasa-socket/src/server.rs`(`peer_pid`) |
| CLI | `crates/kasa-socket/src/cli.rs`(`secret read|run`, 별칭 `op`) |
