# 마지막으로 본 대화

폰은 대화를 통째로 저장하지 않는다. 대화마다 **마지막으로 본 화면 하나**(끝 512K 글자)만 두고, 나머지는 그때그때 원본 기기에서 받는다.

2026-12-30 까지는 허브의 대화를 모두 처음부터 받아 폰과 계정에 저장했다. 긴 대화는 저장 한도를 넘어 받고 버리기를 되풀이했고(앱이 떠 있는
내내 초당 1MB), 계정 보관함은 가득 차 새 대화가 하나도 안 올라갔다. 오래된 대화는 남기지 않기로 하고 걷었다 — 원본도 Claude Code 가
기본값으로 30일 뒤에 지우므로, 그보다 오래된 대화는 어디에도 없다.

## 흐름

- 대화를 열면 지난번 화면을 바로 보이고(「마지막으로 본 화면 · 시각 · 새 대화를 받는 중」) 원본의 첫 답(`/transcript-raw` offset 0,
  꼬리 512KB)이 오면 통째로 바꾼다. 지난번 자리에서 이어 받지 않는다 — 한참 만에 열면 그 사이 쌓인 것이 다 온다.
- 위로 올리면 `GET /conversation-archive?page=1&before=<n>` 으로 앞 쪽을 한 쪽(원본 8 MiB)씩 받아 붙인다. 폰에 남기지 않는다. 쪽을 모르는
  이전 버전 데스크톱이면 업데이트하라고 말한다.
- 화면을 남기는 때는 셋이다: 원본의 첫 답이 왔을 때, 대화를 닫을 때, 앱이 뒤로 갈 때. 그 뒤로 바뀐 것이 없으면 다시 쓰지 않는다.
- 스스로 받는 것은 **알림이 온 칸의 첫 화면** 하나뿐이다(`LastScreens.fetch`, 20초 안). 허브에 있다는 까닭만으로 받지 않는다.
- 기기에 닿지 않으면 그 화면을 읽기 전용으로 연다 — 끊긴 허브의 캐릭터, 계정 시트와 설정 「앱 일반」의 「마지막으로 본 대화」. 연 적 없는
  대화는 없다고 말한다. 그림은 원본에 물어야 해서 장수만 적는다.

## 파일

Application Support 의 `last-screens/<연결 해시>/<surface key 해시>.jsonl`. 첫 줄은 목록에 쓰는 머리(이름·제목·폴더·시각), 둘째 줄은 조각이다.
조각마다 보관 형식인지 표식이 붙는다 — 원본 꼬리와 앞 쪽은 펴는 법이 다르다. 임시 파일에 쓰고 이름을 바꾼다. 읽을 수 없는 파일은 없는
셈 친다. 한 연결의 합이 64 MiB 를 넘으면 오래 안 본 것부터 지운다. 연결이 다르면(계정·주소) 섞이지 않고, 로그아웃하면 읽던 화면이 닫힌다.

## 예전 저장본

통째로 저장하던 앱이 남긴 `offline-conversations/` 는 그대로 둔다. 원본이 지워져 그것밖에 없는 대화가 있을 수 있어서다. 「마지막으로 본 대화」
맨 아래에 개수와 크기, 원본을 못 찾은 대화 수(`findGone` — 그 기기의 `~/.claude/projects`·`~/.codex/sessions` 파일 이름과 맞춰 본다)를
보이고, 사람이 비우기를 고르면 대화마다 마지막 화면만 옮긴 뒤 폴더를 지운다. 하나라도 못 옮기면 지우지 않는다.
모든 폰이 비우고 나면 `old_saves*.dart` 와 이 절을 지운다.

## 계정 보관함

데스크톱은 더 올리지 않는다. 관문의 `/relay/conversations*` 와 저장소(`kasa_remote::conversation_archive`)는 남아 있다 — 업데이트하지 않은
폰과 데스크톱이 없는 길에 오류로 되풀이해 묻지 않게 하려는 것이다. 있던 기록은 2026-12-30 에 비웠다. 계정 폴더의 `archive.prefs` 가 없으면 관문은 꺼진 것으로 보고
올리기를 거절하므로, 업데이트하지 않은 데스크톱도 다시 채우지 않는다. 데스크톱의 `GET /conversation-archive?offset=`(처음부터 이어 받기)도 옛 폰 앱 때문에 남아 있다.

기록 한 줄은 `Backend::transcript_archive*` 가 정리해서 준다. 사람 말과 답변은 자르지 않고, 도구 입력·결과는 2 KiB, 생각은 4 KiB, Edit diff 는
80줄까지다. 그림은 자리(`source: {at, n}`)로 남고 `GET /transcript-picture` 로 하나씩 받는다. 답이 16KB 를 넘고 받는 쪽이 gzip 을 받으면 줄여
보낸다(5~6배).

## 검증

`flutter test test/last_screen_test.dart test/conversation_older_test.dart test/hub_offline_test.dart` — 여는 순간과 바뀜, 원본이 없을 때, 알림,
파일 재개방·한도·계정 분리, 예전 저장본 세기와 비우기.

`integration_test/offline_hub_test.dart` 는 전용 iOS 시뮬레이터에서 두 번 돈다. 첫 실행은 루프백 가짜 계정에 붙어 산 허브와 대화 첫 화면을 실제
Application Support 에 남기고, 앱을 끈 뒤 **재설치 없이** 다시 켜면 서버 없이 지난 허브가 서고 끊긴 캐릭터가 마지막 화면으로 열리는지 본다.
처음 만든 worktree 는 `mobile/tool/kasanet.sh` 뒤 `mobile/ios` 에서 `pod install --deployment` 를 실행한다.
`flutter drive --keep-app-running --driver test_driver/integration_test.dart --target integration_test/offline_hub_test.dart` 뒤 전용 기기의 앱을
종료·재실행하고 `--use-existing-app=<VM service URL>` 로 두 번째 driver 를 붙인다. 사용자 폰·계정·세션은 쓰지 않는다.
