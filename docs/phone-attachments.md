# 폰에서 붙여 보내기 — 사진·파일·다른 앱의 공유

폰 학생 화면의 입력줄은 사진과 파일을 붙여 학생에게 보낸다. 다른 앱의 「공유」로 카사텀을 고르면 받을 학생을 고른 뒤
그 학생의 입력줄에 붙은 채로 열린다.

## 사진

`POST /paste-image?surface=%N`(본문은 PNG) — 데스크톱이 클립보드에 그림을 올리고 그 칸에 붙여넣기 키를 보낸다. 학생
입력상자에 `[Image #N]` 자리표가 든다. 폰은 미리보기만 따로 들고 있다(대화 보기는 상자가 안 보인다).

붙인 사진 하나를 빼면 상자를 통째로 비우고(`^E^U`) 남은 것을 다시 붙인다 — 상자의 자리표 하나만 골라 지울 길이 없다.
대화 보기의 글은 폰 입력칸에 있으니 상자에는 자리표뿐이다. 지우기는 소켓, 붙이기는 HTTP 라 순서가 보장되지 않아 둘
사이를 150ms 띄운다.

## 파일

`POST /attach-file?name=<이름>`(본문은 파일 바이트, 64 MB까지) — 그 기계의
`~/.config/kasaterm/attachments/<받은 시각>/<이름>` 에 두고 `{"ok":true,"path":…}` 를 돌려준다. 학생은 파일을 경로로
읽으니 폰은 그 경로를 상자에 넣는다. 이름의 빈칸·따옴표·`$`·경로 글자는 `_` 로 바꾼다 — 상자에서 경로가 두 낱말로
쪼개지지 않게. 받을 때마다 새 폴더라 같은 이름이 앞 파일을 덮지 않고, 14일 지난 폴더는 다음에 받을 때 치운다.
다른 기계의 칸이면 `/m/<기계>/attach-file` 로 그 기계가 받는다(기계 넘김 본문 상한 64 MB).
데스크톱 거울 칸에 놓은 파일과 `kasaterm-cli cp` 는 같은 주소에 `upload=` 를 붙인 조각 올리기로 `attachments/panes/` 에
둔다 — [remote-file-drop.md](remote-file-drop.md). 그 폴더는 14일 치우기에서 빼고 제 규칙(칸마다 2GB)으로 치운다.

옛 데스크톱은 이 주소가 없어 404 — 폰은 「컴퓨터 카사텀을 업데이트해 주세요」로 알린다.

## 다른 앱의 공유

iOS 공유 확장(`mobile/ios/ShareExtension`, 번들 `com.debimarlene.kasaterm.ShareExtension`)이 받은 사진·파일·글을
본 앱에 넘긴다. 둘은 앱 그룹 `group.com.debimarlene.kasaterm`(2026-12-12 개발자 사이트에서 만들고 두 앱 ID 에 붙였다 —
App Store Connect API 키로는 못 만든다, `/v1/appGroups` 가 없다)을 같이 쓴다. 확장은 그룹 폴더 `share/<id>/` 에 파일을
기억에 올리지 않고 그대로 복사하고 `manifest.json`(`id`, `files[{name, file, image}]`, `text`)을 남긴 뒤
`kasaterm://open?share=<id>` 로 본 앱을 연다. 파일 하나는 컴퓨터가 받는 한도와 같은 60 MB까지다.

확장에서 앱을 여는 공식 길은 없어 응답 사슬의 `UIApplication` 을 찾아 `openURL:options:completionHandler:` 를 셀렉터로
부른다 — 플러터 빌드가 확장에 `APPLICATION_EXTENSION_API_ONLY=YES` 를 강제해 직접 부를 수 없고, 옛 `openURL:` 은
iOS 18 에서 없어졌다. **사슬에서 그 셀렉터에 답하는 첫 객체를 고르면 안 된다**: 앱 객체 앞에 장면(`UIWindowScene`)이 서는데
이름이 같은 `open` 의 둘째 값이 사전이 아니라 옵션 객체라, 사전을 주면 확장이 그 자리에서 죽고 사람에게는 「눌러도 아무 일이 없다」로
보인다(2026-12-30, iOS 26.5·27.2.1). 앱 객체로 못 열면 장면으로 한 번 더 열고, 그래도 안 열리면 「카사텀을 열면 이어서 보낼 수 있어요」라고
알린다. 넘긴 묶음은 남아 있어서 본 앱이 켜지거나 앞에 올 때 10분 안의 것을 스스로 꺼내 간다(`pendingShare`). Ad Hoc 버전에는 문제가 없지만 앱스토어 심사에서는 걸릴 수 있다 — 그때는 공유창 안에서 학생을 고르고
보내기까지 끝내야 한다(앱 그룹은 이미 있으니 연결 정보를 그룹으로 나누면 된다).

본 앱은 그 묶음을 앱 임시 폴더로 옮겨 가고(`AppDelegate` `kasaterm/attach` `takeShared`, 하루 넘은 다른 묶음은 지운다)
받을 칸을 고르게 한 뒤(`share_target.dart` — 방 화면과 같은 기기 줄과 미니맵이고, 받을 입력상자가 없는 셸·거울 칸은 흐리게 두고 눌리지 않는다. 여기서 바꾼 기기는
방 화면에 남지 않는다) 그 칸의 대화 보기를 붙인 채로 연다. 그림은 사진처럼, 나머지는 파일처럼
붙고 글은 입력칸에 든다.

서명: Ad Hoc 재서명(`adhoc_sign.py`)은 `PlugIns/*.appex` 마다 그 번들의 프로파일을 받으므로 확장 번들 ID 만 등록해
두면 된다(`asc.py bundle-id com.debimarlene.kasaterm.ShareExtension`, 2026-12-12 등록). 권한은 프로파일에서 고르고
(앱 그룹은 프로파일에 실제 그룹 이름으로 실린다), 앱 ID 에 능력을 새로 켜 프로파일에 그 권한이 없으면 새로 받는다. 맥미니의 수동 서명 아카이브
(`ios-archive.sh` 의 `KASA_PROFILE_*`)는 확장용 개발 프로파일 이름이 아직 없다 — 그 길로 구우려면 하나 더 만든다. 2026-12-12 두 앱 ID 에 앱 그룹을 켜면서 그 앱 ID 를 담은 수동 서명용(개발·앱스토어)
프로파일도 애플 쪽에서 무효가 됐다 — 그 길로 구울 땐 앱 그룹을 담아 다시 받는다.

버전 번호: 확장 타깃도 구성마다 `baseConfigurationReference` 로 `Flutter/Generated.xcconfig` 를 물어야 한다. 빠지면
`FLUTTER_BUILD_NUMBER` 가 비어 확장 Info.plist 에서 `CFBundleVersion`·`CFBundleShortVersionString` 이 사라지고, iOS 는
설치를 말없이 거절해 폰이 같은 버전을 계속 「설치하세요」라 띄운다(2612121534·2612121742 가 그랬다). `adhoc.sh` 가 올리기 전에
확장마다 두 값이 앱과 같은지 본다.
