# 공유방

계정 간 초대·읽기 공유·독립 포크였다. 2026-12-21 PC·모바일의 공유방 화면과 게시·포크 실행을 걷었다.
한 번도 쓰이지 않았고 화면 디자인을 다시 정한 뒤 새로 짓는다. 되살릴 때는 커밋 「공유방 제거」를 되돌린다.

관문 쪽(`/relay/shared-rooms`와 `shared-rooms/` 저장소)은 남겼다. 이미 저장된 방이 있을 수 있고,
계정 삭제가 그 자료를 함께 지우는 길이 이 코드에 있다. 관문을 걷으려면 저장 자료 처리부터 정한다.

프로토콜 DTO 정본은 `crates/kasa-socket/src/shared_rooms.rs`, 저장소는 `crates/kasa-remote/src/shared_rooms/store`,
ACL과 HTTP는 `crates/kasa-gateway/src/gateway_shared_rooms.rs`다.

## 관문 계약

기존 네이버 클라우드 `kasa-relay`에 `/relay/shared-rooms`를 추가한다. 인증은 기존 `AccountAccess`를 쓰며
계정은 Bearer 자격에서 정한다. 계정의 고정 키를 ACL에 쓰고 표시명·이메일을 권한 키로 쓰지 않는다.
방과 포크 자료는 `--state` 옆 `shared-rooms/`에 저장한다. 기존 relay-state와 개인 대화 보관은 유지한다.

| 요청 | 역할 |
|---|---|
| `GET /relay/shared-rooms` | 내가 소유·참여한 방 |
| `POST /relay/shared-rooms` | `{title, allow_fork, request_id?}`으로 생성, 같은 요청 재시도는 같은 방 |
| `GET /relay/shared-rooms/{room}` | 방·멤버·게시 대화 목록 |
| `PATCH /relay/shared-rooms/{room}` | 소유자의 제목·포크 허용 변경 |
| `DELETE /relay/shared-rooms/{room}` | 소유자의 공유 종료 |
| `POST /relay/shared-rooms/{room}/invites` | 만료 있는 초대 코드 발급 |
| `DELETE /relay/shared-rooms/{room}/invites/{invite}` | 초대 폐기 |
| `POST /relay/shared-room-invites/accept` | `{token}`을 현재 계정으로 수락 |
| `DELETE /relay/shared-rooms/{room}/members/{account}` | 소유자의 참여자 제외 또는 본인의 나가기 |
| `POST /relay/shared-rooms/{room}/sessions` | 게시 대화 메타 생성 |
| `DELETE /relay/shared-rooms/{room}/sessions/{session}` | 원본 작업을 유지한 채 게시 종료 |
| `POST /relay/shared-rooms/{room}/sessions/{session}/append` | 게시 기기의 대화 증분 업로드 |
| `GET /relay/shared-rooms/{room}/sessions/{session}/content` | 세대·끝 위치를 고정한 읽기 |
| `POST /relay/shared-rooms/{room}/sessions/{session}/checkpoints` | 소유자의 불변 포크 자료 게시 |
| `POST /relay/shared-rooms/{room}/sessions/{session}/fork` | 허용된 checkpoint를 수신자 소유 사본으로 고정 |
| `GET /relay/shared-forks/{fork}` | 수신자만 내려받는 포크 자료 |
| `GET /relay/shared-forks` | 수신자 소유 사본 목록, 방 삭제·탈퇴 후에도 유지 |
| `DELETE /relay/shared-forks/{fork}` | 수신자의 관문 사본 삭제 |

목록은 revision/갱신 시각을 포함하고 클라이언트가 짧게 폴링한다. 같은 세대의 본문은
offset/end로 이어 읽는다. 초기 버전에서 입력·resize를 전달하는 WebSocket은 제공하지 않는다.

메타 생성은 `{source_key,title,harness}`다. 게시 계정과 기기는 인증에서 가져오며 desktop만 게시한다.
본문 업로드는 기존 대화 보관의 `{expected_revision,generation,from,next,reset,raw,caught_up}` 형태를 따른다.
세대·revision·UTF-8 행 경계를 확인하고, 본문 fsync 뒤 manifest를 원자 교체한다. 비멤버는 404,
역할 위반은 403, 세대·revision 충돌은 409다. 읽기·쓰기 완료 직전에 자격 폐기와 최신 멤버십을 다시 검사한다.

checkpoint 게시는 `{expected_generation, expected_revision, checkpoint}`로 현재 본문 세대에 결속한다.
원본 재설정 전에 준비한 자료가 새 세대의 포크 자료로 올라가지 않게 한다.

## 포크 자료

화면용 archive는 native 재개 파일이 아니다. 포크에는 별도로 고정한 자료와 명시적인 형식을 쓴다.

```text
ForkCheckpointV1
  format_version: 1
  native: {harness, parent_session_id, boundary_id, boundary_label, native_version, jsonl, sha256}
  captured_at_ms
  display_raw
  project?: {repo_url?, commit?, captured_at_ms, patch?, files[]}
  files[]: {path, bytes_base64, sha256}
  omissions[]
```

native 자료에는 인증 파일·계정 슬롯·기기 자격·원본의 권한 우회 옵션을 넣지 않는다. 원본의 비공개
실행 지침이나 숨겨진 추론을 초대 상대에게 노출하는 형식으로 만들지 않는다. 지원하지 않는 native
형식이나 완전하게 고정하지 못한 경계는 포크 가능으로 표시하지 않는다. 표시용 archive를 native로
설치하거나 같은 세션 ID를 목적지에 덮어쓰지 않는다.

`POST .../fork`는 `{checkpoint_id,request_id}`를 받는다. 같은 수신자·request_id의 재시도는 같은 사본을 돌려준다.
완료된 수신자 사본은 이후 원본의 추가 대화·삭제와 독립적이다. 다른 수신자는 서로 다른 사본을 받는다.
수신자의 실제 child_session_id와 원본 방·대화·checkpoint의 관계를 로컬에 보존한다.
