# 디자인 정본 — 색·모양·치수와 그 뒤의 규칙

화면을 만들거나 고치기 전에 읽어라. 이 문서는 합의한 디자인의 기록이며 이전 모양을 고정하는 제약이 아니다. 사용자가 전면 개편을 요청하면 기존 값부터 재검토하고, 비교·검증한 새 기준을 문서와 공통 코드에 함께 반영한다.
공유 토큰을 바꿀 때는 그리기·레이아웃·클릭 영역을 함께 맞춘다. 선택 전의 시안 값은 기본값으로 승격하지 않는다.

이 문서가 생긴 이유: 설정 화면은 HTML 목업에서 옮겨 왔는데 **그 목업이 레포에 없다.**
치수와 규칙이 `native_settings.rs` 주석 13군데에 파편으로만 남아, 새 화면을 만들 때
참고할 정본이 없었다. 아래는 그 파편과 `theme.rs` 의 토큰을 한자리에 모은 것이다.

> 값은 현재 체크아웃에서 재확인할 것. 이 문서는 정본이지만 코드가 최종이다.

---

## A · Cloud OS — 채택 및 정렬 보정

사용자는 A를 선택했고 고정 좌표·글자보다 큰 버튼·정렬 문제의 보정을 요청했다. 아래 비교 값은 시안 기록이다. 실제 공통 UI는 A의 표면과 여백을 따르되 조작부를 글자에 맞춰 다듬는다.

| 기준 | A · Cloud OS | B · Precision | C · Playroom |
|---|---|---|---|
| 기본 바탕 / 패널 | #EAF0F8 / #FFFFFF | #161A20 / #20262E | #F6EFF8 / #FFFCFF |
| 글자 / 보조글 | #24344D / #667790 | #E8EEF5 / #9BAAB8 | #493850 / #806989 |
| 강조색 | #2F6FD4 | #65CABB | #A35485 |
| 버튼 / 행 | 36 / 58 | 28 / 42 | 40 / 64 |
| 판 모서리 / 버튼 모서리 | 20 / 12 | 6 / 4 | 26 / 18 |
| 간격 / 본문 글자 | 24 / 13 | 14 / 12 | 24 / 14 |
| 탐색 | 208px 떠 있는 탐색 판 | 184px 고정 도구 목록 | 78px 얼굴·아이콘 레일 |

아래는 선택 전 비교 시안의 기록이며 공유폴더 샘플은 제품 화면에서 제거됐다. 비교 화면은 같은 설정·작업 공간·공유 폴더 샘플을 사용했다. 720px 미만은 탐색을 상단 세 버튼으로 합치고 내용은 세로로 흐른다. 설정 본문 780px 미만은 작업 미리보기를 아래로, 공유 화면 680px 미만은 파일 미리보기를 아래로 옮긴다. 각 화면은 독립 스크롤하고 잘린 클릭 영역은 받지 않는다. 작업 화면의 Info는 300px, 터미널은 최소 260px이고 아래 18px 간격·60px 작업 요약과 바닥 16px를 남긴다.

비교 시안은 54px 앱 머리, 18px/0px/20px 바깥 여백을 사용한다. 제목 28px(B는 22px), 설정 묶음 제목 16px(B는 14px), 아이콘 18px, 화면 안 입력칸과 선택칸은 각 안의 버튼 높이를 따른다. 판 그림자는 A는 얇은 두 겹, B는 없음, C는 강조색의 낮은 농도로 구분한다. 배경 블러를 구현했다고 표현하지 않는다.

### 실제 앱의 공통 배치 계약

- 일반 조작부는 32px·글자 13px·좌우 여백 12px, 좁은 도구 모음은 최대 26px·글자 12px·좌우 여백 10px다. 주어진 칸보다 크게 그리지 않는다. 행은 기본 48px이며 긴 설명은 실제 줄 수만큼 늘어난다.
- 동작 버튼의 너비는 실제 글꼴의 글자 영역과 전진 폭 중 넓은 값 + 좌우 여백으로 결정한다. 선택 탭·분할 선택처럼 폭을 공유해야 하는 부품만 할당된 칸을 채운다. 버튼 묶음은 측정한 너비로 8px 간격을 두고 부족하면 다음 줄로 내린다.
- 버튼의 글자는 글리프 bearing·높이로 잰 실제 그려지는 영역을 기준으로 가운데에 둔다. 그리기와 클릭·키보드 포커스는 같은 사각형을 쓴다. 소수 배율에서는 장치 픽셀에 맞춰 정렬한다.
- 기본 둥근 모양은 조작부 6px·패널 10px다. 설정은 208px 탐색 영역과 본문이 틈 없이 이어지고, 사이에 1px 구분선을 둔다. 본문 안쪽 여백은 24px다. 외형 본문은 최대 1100px, 780px 이상에서 설정과 실제 작업 미리보기를 나란히 둔다. 작업 미리보기는 높이 224px 안에 각 영역을 6px 안 여백·5px 간격으로 놓고 색 선택 버튼도 내용 너비로 흐른다.
- 팔레트·강조색은 현재 사용자 색을 공통 표면에 적용한다. 그림자는 별도 흐림 패스 없이 낮은 농도의 둥근 사각형으로 만든다.

### 터미널 카드

- 단일 칸과 분할 칸은 각각 `radius_md` 패널 반경과 1px `border` 테두리를 쓴다. 타이틀바·창 가장자리·좌우 열·하단 상태줄과 카드 사이, 분할 카드끼리의 간격은 모두 6 논리 px다. 틈과 둥근 모서리 밖에는 `titlebar_bg`가 이어진다.
- 바뀜(2026-12-17): 맥은 틈과 모서리 밖이 시스템 재질 위 `titlebar_bg` 0.85 다 → B 절 「창 크롬·사이드바 재질」.
- 분할 경계의 양쪽에서 간격의 절반을 덜고, 카드 사각형을 장치 픽셀에 맞춘다. 경계 드래그는 그 사이의 틈을 잡는다. 가장자리 카드에는 셀 단위로 나누고 남은 폭과 높이도 포함한다.
- 34px 칸 머리와 본문을 카드 테두리 안에 둔다. 본문 여백은 사용자 설정을 따르며, 셀과 내장 보기가 둥근 모서리 안에 들어갈 만큼 여백을 확보한다. 본문 사각형은 그리기·클릭 좌표·PTY 행과 열 계산에 함께 쓴다.
- 확대 칸은 단일 카드와 같은 외곽 및 여백을 사용한다. 초점과 활동 테두리는 카드 모서리를 따라간다.

### 데스크톱 아이콘 툴팁

- 아이콘 단추가 쓰는 클릭 사각형에 커서를 500ms 올려 두면 `draw_hover_tip`으로 이름을 표시한다. 단축키가 있는 동작은 이름 뒤에 같은 키 처리 정의에서 얻은 표기를 붙인다. macOS는 `⌘`·`⌥`·`⇧`, Windows는 `Ctrl`·`Alt`·`Shift`를 쓴다.
- 단추를 옮겨 가리키면 대기를 다시 시작한다. 툴팁은 한 번에 하나를 칼럼 위에 얹는다. 단추 밖으로 나가거나 다른 조작부가 그 자리를 덮으면 접힌다. 아래 공간이 모자라면 단추 위에 띄우고 창 가장자리에 4px를 남긴다.
- 사이드바에서 단추를 가리키면 단추 이름을 보여 준다. 디스크 경고와 기기 이름·상태를 가리키면 기존 설명과 연결 기록이 표시된다. 세로 스크롤로 잘린 단추는 보이는 부분만 툴팁을 받는다.
- 바뀜(2026-12-17): 맥은 그리는 툴팁 대신 시스템 툴팁 → B 절 「메뉴·툴팁」.

### 좌우 사이드바 열고 닫기

- 좌우 모두 타이틀바의 같은 크기 토글 하나로 여닫는다. 클릭 영역은 26×26px, 아이콘은 `ICON_SIZE` 16px이며 열렸을 때와 호버의 색·배경을 공유한다.
- 좌측의 패널·파일트리, 우측의 설정·패널 단추는 각각 4px 간격의 한 묶음이다. 열린 패널 안쪽 경계에서 8px 안에 묶음 전체를 둬 경계선이 단추 사이를 가르지 않는다. 좁은 좌측 패널에 신호등과 묶음이 함께 들어가지 않으면 묶음 전체를 본문 쪽으로 옮긴다. 닫힌 패널은 창 가장자리에서 신호등·Windows 창 조작부를 피한다. 그리는 자리와 클릭 판정은 같은 사각형을 쓴다.
- 680px 미만에서 우측이 본문 전체를 덮으면 토글은 타이틀바 우측에 남는다. 좌측 파일트리 버튼도 저장된 펼침 값이 아닌 실제 사이드바 폭을 따라 배치한다. 신호등·좌측 버튼과 겹치지 않으며 닫은 뒤 터미널 폭을 유지한다.
- 바뀜(2026-12-17): 맥은 이 절의 단추 치수·묶음·자리 규칙 대신 AppKit 통합 툴바를 쓴다 → B 절 「창 크롬·사이드바 재질」. Windows 는 그대로다.
- 좌측 사이드바를 여닫을 때의 움직임은 아래 「사이드바 움직임」 절을 따른다.
- 창 오른쪽 열은 없다(2026-12-24 「그거 그냥 다 없애자」). 지금 보는 칸·내 프롬프트·결과물·Git 을 보여 주던 Info 와 여는 단추·메뉴를 걷었다. 폰의 칸 정보 시트는 그대로다.
- 열린 우측 사이드바는 `side_panel_bg`가 본문부터 타이틀바까지 이어진다. 좌측과 같이 안쪽 경계에 1px 구조선을 두고,
  우측 열 자체는 창 끝까지 이어진다. 터미널 카드는 열의 안쪽 경계에서 6px 떨어진다. 닫히면 그 자리의 타이틀바는 `titlebar_bg`로 돌아간다.


## B · 맥은 AppKit 부품, 움직임은 공용 토큰 (2026-12-17)

사용자가 정했다: 맥의 UI 는 macOS 의 진짜 부품(AppKit)으로 바꾸고, Windows 는 지금 그리는 모양을 그대로 둔다.
앱 전체의 움직임은 다른 터미널(Rex 1.0.1)에서 잰 시간·곡선에 맞추고, 이 움직임은 Windows 도 같이 쓴다.
비교에는 숫자만 쓴다. 그 앱의 그림·코드·문구는 저장소에 옮기지 않는다.

- 터미널 칸의 글자·커서·스크롤은 지금처럼 wgpu 로 그린다. 그 둘레의 메뉴·팝오버·확인·제목줄·설정 창을 맥에서 AppKit 으로 옮긴다.
  옮긴 부품은 `cfg(target_os = "macos")` 안에만 있다. Windows 는 그리는 길·치수·색을 바꾸지 않는다.
- AppKit 부품의 모양은 시스템을 따른다. 팔레트 밝기에 따라 창의 NSAppearance(aqua·darkAqua)를 정하고, 강조색은 부품의 tint 로 준다.
  사용자 팔레트의 다른 색으로 메뉴·폼을 칠하지 않는다.
- 움직임의 길이·곡선은 `motion.rs` 의 토큰 한곳에서만 가져온다. 화면마다 숫자를 따로 두지 않는다.
  AppKit 부품의 등장·사라짐은 시스템 것을 그대로 쓴다.
- 동작 줄이기(macOS 「동작 줄이기」·Windows 「애니메이션 효과」 끔·`KASATERM_REDUCE_MOTION=1`)이면 모든 움직임이 바로 선다.
  깜빡이 점·테두리 숨쉬기·스피너 빛처럼 계속 도는 것도 멈춘 그림으로 선다.

### 실측 (Rex 1.0.1, 60fps 창 녹화, 움직임 설정 기본값)

| 움직임 | 잰 값 | 맞춘 곡선 |
|---|---|---|
| 칸 나누기 — 새 칸이 밀려 들어온다 | 약 190ms 에 끝난다 | 임계감쇠 스프링, response 0.19초 |
| 칸 닫기 — 남은 칸이 빈자리를 메운다 | 약 230ms | 스프링 0.18초 |
| 칸 확대·되돌리기 | 약 200ms | 스프링 0.18초 |
| 초점 칸 바꾸기 | 1~2프레임 | 바로 바뀐다 |
| 사이드바 줄 넣기 — 아래 줄이 줄 높이만큼 비킨 뒤 새 줄이 떠오른다 | 약 300ms, 새 줄은 시작 뒤 약 130ms 부터 60ms 동안 떠오른다 | 스프링 0.27초 |
| 사이드바 줄 빼기 — 빠지는 줄이 60ms 동안 흐려지고 아래 줄이 올라온다 | 약 300ms | 스프링 0.28초 |
| 사이드바 여닫기 | 약 250ms 에 1px 안 | 「사이드바 움직임」 280ms 5제곱 ease-out |
| 상태 글자 교차 페이드(설정 업데이트 카드) — 제자리에서 바뀐다, 밀리지 않는다 | 들어갈 때 50% 100ms·90% 250ms, 돌아올 때 50% 150ms·90% 330ms | 스프링 0.37초·0.55초 |
| 업데이트 배지 바뀜(아이콘 오른쪽 아래 동그라미) | 바쁜 쪽으로 갈 때 약 100ms, 거의 선형. 돌아올 때는 글자와 같다 | 100ms 선형 · 스프링 0.55초 |
| 확인 중 바퀴살 | 8살, 한 살 넘어가는 데 약 0.1초(한 바퀴 0.8초), 머리가 가장 밝고 한 살마다 약 0.11 씩 흐려진다 | 시계로 도는 48장 |

임계감쇠 스프링은 `1-(1+ωt)e^(-ωt)`, `ω = 2π/response` 다. response 의 약 1.18배가 지나면 99.5% 에 이른다.

### 공통 바탕 (`macos_ui/`)

- **얹기** — `host::main_view(&Window)` 가 본창의 NSWindow 와 winit 이 그리는 NSView 를 준다. winit 뷰는 `isFlipped` 라 좌상단이 원점이고,
  논리 px 가 그대로 뷰 좌표다. 앱 좌표(`cursor_px`·그리기 사각형, 논리 px ÷ ui_zoom)는 `App::mac_view_point`·`mac_view_rect` 로 바꾼다.
  서브뷰는 `host::attach`·`detach`.
- **이벤트 다리** — 타깃-액션·델리게이트는 AppKit 이 부르는 자리에 `&mut App` 이 없고 winit 처리기 안일 수도 있어 직접 처리하지 않는다.
  `bus::target(Owner, tag)` 가 액션(`bus::action()` = `kasaFire:`)·`popoverDidClose:`·`windowWillClose:` 를 받아 `UserEvent::MacUi` 로
  루프를 깨우고, `App::mac_ui_event` 가 `Owner` 로 갈라 각 부품 처리 함수로 넘긴다. 타깃이 아닌 자리(completion 블록)는 `bus::post`.
  AppKit 은 타깃·델리게이트를 약하게 쥐므로 부품이 타깃을 들고 있어야 한다.
- **실행 루프를 세우지 않는다** — 안쪽 실행 루프를 도는 AppKit 호출(`popUpMenu…`·`runModal`)을 winit 처리기 안에서 부르면 winit 이
  처리기를 쥔 채라 끝날 때까지 출력·다시 그리기가 선다(2026-12-17 실측: 메뉴가 1.84초 열린 동안 0틱). 처리기 밖으로 넘긴다 —
  메뉴는 `performSelector:afterDelay:0` 으로 실행 루프 꼭대기에서 열고(열린 동안 0.6~1.3초에 93~214틱, 출력이 계속 흐른다),
  확인은 `runModal` 대신 시트(`beginSheetModalForWindow`)를 쓴다.
- **초점** — 얹은 컨트롤(입력칸 등)을 누르면 first responder 가 그쪽으로 가고, 그 뷰를 거둬도 winit 뷰로 안 돌아와 창 자신이 남는다
  (실측: 키가 터미널에 안 간다). 부품을 닫을 때 `focus::restore` 로 winit 뷰를 되돌린다 — 그러면 winit 의 NSTextInputContext 가
  다시 잡혀 한글 입력기도 터미널로 돌아온다. 띄운 메뉴는 first responder 를 바꾸지 않는다. 조합 중에 부품으로 초점이 갔을 때
  조합 글자가 어떻게 되는지는 실제 입력기로 확인하지 못했다(합성 키는 입력기를 거치지 않는다). 주 메뉴에는 새 단축키를 걸지 않는다 —
  주 메뉴 키는 터미널 키보다 먼저 가로챈다(편집 메뉴 복사·붙여넣기 기록).
- **색** — 밝기는 `theme::window_theme()` 하나를 따른다. 본창은 winit `set_theme` 이 aqua·darkAqua 를 걸고(팔레트 밝기가 바뀌면
  `poll_claude_retheme` 이 다시 건다), 그 위 뷰·팝오버는 창 모습을 물려받는다. 따로 뜨는 창·메뉴는 `look::apply_window`·
  `look::appearance()`, 강조색은 `look::accent()` 를 tint(`contentTintColor`·`bezelColor`)로만 준다. OS 밝기를 따로 묻지 않는다.
- **검증 캡처** — GPU 캡처에는 AppKit 부품이 안 찍힌다. 검증 실행에서 `KASATERM_MACUI_CAPTURE_MS=<시작 기준 ms,…>`·
  `KASATERM_MACUI_CAPTURE_DIR=<폴더>` 를 주면 이 프로세스의 화면 위 창 전부(메뉴·팝오버 창 포함)를 `screencapture -l` 로 창마다 찍고
  창 서버 자리대로 한 장(`macui-<ms>.png`)에 겹친다. 따로 도는 스레드라 루프가 서도 찍힌다. `KASATERM_MACUI_CAPTURE_MENU_MS=250` 이면
  메뉴가 열릴 때마다 그만큼 뒤에 `macui-menu-<번호>.png`. 리그 앱은 앞 앱이 아니어서 사람이 다른 앱을 만지면 띄운 메뉴가 곧 닫힌다
  (0.6~1.9초) — 연 뒤 300ms 안에 찍는다.

### 메뉴·툴팁

- **메뉴는 NSMenu** — 맥에서 앱 메뉴는 그리지 않고 NSMenu 로 연다: 칸 ⋮·칸 머리 우클릭, 사이드바 줄·방 우클릭, 다른 기기 방·칸 메뉴,
  기기 메뉴, 파일트리 우클릭, 클립보드 줄 메뉴, 문서 창 「더 보기」. Windows 는 지금 그리는 메뉴 그대로다.
- **여는 길은 하나** — 메뉴를 여는 자리(우클릭·⋮·⋯)는 플랫폼 공통 그대로 열림 상태를 세운다. 맥에서는 그리기 직전
  `App::mac_promote_menus` 가 그 상태를 거둬 같은 항목으로 NSMenu 를 연다. 그래서 그리는 메뉴가 맥에서 한 프레임도 안 그려지고
  열림 판정(`layer::popup_open`)도 서지 않는다. 문서 창 「더 보기」는 muda 대신 같은 바탕(`open_native_menu_on`)을 쓴다 — muda 는
  처리기 안에서 열어 실행 루프를 세운다.
- **항목은 그리는 쪽과 같은 함수** — 항목 목록(`handle_menu_items`·`row_menu_items`·`room_menu_items`·`pane_menu_items`·
  `machine_menu_items`·`ft_menu_items`)과 고른 뒤 할 일(`run_handle_menu_action`·
  `run_sidebar_menu_action`·`run_room_menu_action`·`run_pane_menu_item`·`machines_col_act`·`run_ft_menu_action`·
  `copy_clip`·`remove_clip`)을 그리는 메뉴와 NSMenu 가 같이 쓴다. 한쪽만 고치지 않는다.
- **모양 대응** — 아이콘은 SF Symbols(`app_menus::symbol` 이 lucide 이름을 바꾼다), 단축키는 키 등가물(⇧⌘D 등, 메뉴가 연 동안만
  쓰인다), 켬 상태는 체크, 위험 동작(파일 휴지통 삭제)은 `systemRed` 글, 누를 수 없는 줄은 흐린 항목, 구분선은 그리는 메뉴와 같은 자리.
  흐린 머리줄(기기 이름·방 이름)은 쓸 수 없는 항목.
- **칸 ⋮ 메뉴의 「캐릭터·기기 바꾸기」**(`info.rs persona_menu`) — 캐릭터 바꾸기(테마 → 캐릭터)와 다른 기기로 보내기·데려오기. 맥은 ⋮ 메뉴 끝에 바로 이어
  붙고 테마가 하위 메뉴가 된다(「‹ 뒤로」 줄·캐릭터 얼굴은 없다). Windows 는 `users` 단추가 같은 자리에 목록을 연다. 이 앱이 셸을 쥔 탭에만 있다.
- **자리** — 메뉴의 왼쪽 위가 누른 자리(⋮·우클릭 커서, ⋯)다.
  화면 끝은 AppKit 이 피한다.
- **툴팁은 시스템 툴팁** — 맥에서 아이콘 툴팁(`icon_tip` 자리)과 글만 오는 툴팁(디스크 카드·사이드바 줄·기기 연결 기록)은 그리지 않는다.
  창을 그린 뒤 `macos_ui::tooltip::sync` 가 그 프레임의 자리를 winit 뷰의 툴팁 사각형(`addToolTipRect`)으로 건다. 묶음이 바뀔 때만
  다시 건다 — 매번 걸면 AppKit 이 머문 시간을 처음부터 재서 안 뜬다. 글만 온 툴팁은 처음 뜬 커서 둘레(80×40)에 고정한다. 대기·모양·
  자리는 AppKit 몫이다. 그리던 툴팁처럼 앱이 앞에 없어도 뜨게 둔다(`allowsToolTipsWhenApplicationIsInactive`). 칸 안 LSP 호버 설명은
  툴팁이 아니라 본문 미리보기라 그대로 그린다.
- **검증** — 리그 메뉴는 `KASATERM_MACUI_CAPTURE_MENU_MS` 로 찍는다. `KASATERM_MACUI_MENU_PICK="1:좌우로 나누기;2:캐릭터 바꾸기>…"` 는
  열린 차례의 메뉴에서 그 항목을(`>` 로 하위 메뉴) 골라 사람이 고른 것과 같은 길을 탄다(`_MS`, 기본 250). 툴팁은 AppKit 이 진짜 커서
  자리로 띄워 합성 이벤트로는 안 뜬다 — 사람 손으로 확인한다.

### 팝오버·확인

맥은 떠 있는 판과 확인을 AppKit 으로 띄운다(`macos_ui/popover*.rs`). 상태 모델(`confirm_close`·`tab_list`·`account_menu`·
`statusbar.popover`·`restore_prompt`·`git.commit_modal_open`·계정 전환·학생 교체·옮기기 확인)은 Windows 와 같고, 매 차례(`about_to_wait`)
그 모델에서 바라는 부품을 지어 떠 있는 것과 맞춘다. 누른 것은 `bus` 로 돌아와 Windows 의 그리는 판이 부르던 같은 함수(`*_pick`·
`tab_list_choose`·`bar_pop_act`)를 탄다. 모델이 다른 길(소켓·폰·단축키)로 먼저 닫히면 부품을 결정 없이 걷는다.

- **어느 부품** — 그 단추·칸에 붙는 것은 NSPopover(화살이 그 자리를 가리킨다), 가리킬 자리가 없는 확인과 고를 것·쓸 것이 많은 확인(복원
  고르기·git 커밋)은 본창 NSPanel 시트다. 확인은 말풍선과 시트가 같은 내용(`popover_confirm::content_of`)을 쓴다. NSAlert 는 macOS 26 에서
  단추 그림을 글 위에 겹쳐 그리고 색도 안 칠해 걷었다(2026-12-22).
  - NSPopover: 닫기 확인(탭·칸·방 머리, 별도 터미널 창은 그 창 탭), 칸 머리 「+N」 탭 목록, 하단바 계정 메뉴, 하단바 칸 팝오버.
  - NSPanel 시트: 앱 종료처럼 가운데 카드였던 닫기 확인, 계정 전환, 학생 교체, 옮기기, 복원 고르기, git 커밋. 설정에서 부른 계정 전환과 연결 기기 제거는 설정 창에 붙는다.
- **내용은 한 벌** — 화면마다 `popover::Content`(제목·글·줄·단추 줄·고르는 칸·스위치·구분선·진행 막대·입력칸·그림)를 짓는다.
  줄(`Row`)은 표(캐릭터 얼굴 20 · 하네스 로고 16 강조색 · 프로그램 아이콘 16 글자색, 칸 머리 탭 표와 같은 차례)·이름·흐린 상태·
  둘째 줄·작은 글 줄·오른쪽 글·단추·체크 상자·「›」를 가진다. 줄은 높이 28(둘째 줄이 있으면 42), 판 안쪽 여백 14, 줄 묶음 좌우 6 을
  더 써서 마우스를 올린 판(시스템 `quaternaryLabelColor`, 모서리 6)이 글자 밖까지 깔린다. 글은 시스템 글꼴 13(제목 굵게)·보조 11,
  색은 시스템 글자색과 `systemRed`·`systemGreen`·`systemOrange`, 기본 단추는 시스템 강조색이다 — 팔레트 색으로 칠하지 않는다.
  판 폭은 가장 긴 줄에 맞추되 화면마다의 하한·상한(닫기 확인 248~420, 탭 목록 200~320), 줄이 많으면 `max_h` 에서 줄 묶음만 굴린다.
  내용이 바뀌면(사용량 숫자, 닫는 중) 같은 판을 그 자리에서 다시 짓고 굴러 있던 자리·쓰던 글을 잇는다 — 닫았다 열지 않아 깜빡이지 않는다.
- **닫기·키** — 시스템 것을 쓴다. 팝오버는 바깥을 누르면 닫히고(transient, 닫는 중처럼 결정을 기다리는 판은 안 닫힘) 그 누름은
  winit 쪽에서도 지금처럼 삼킨다. 모델에서 띄운 판은 키 창을 가져가지 않는다(2026-12-17 실측: 앱을 앞으로 올려도 키는 본창으로
  갔다) — 그래서 키는 본창의 Windows 와 같은 처리가 받는다: Return 은 기본 단추(닫기 확인은 처음에 취소), Esc 는 취소, ←→·Tab 은
  닫기 확인의 단추 포커스를 옮기고, 다른 키는 삼켜 터미널로 새지 않는다. 판이 키 창이 아니라 시스템은 기본 단추를 회색으로 그리고
  (macOS 26 은 `bezelColor` 도 안 칠한다) 포커스 테도 없다 — 그래서 Return 이 누를 단추(포커스를 받은 단추, `keyEquivalent` Return)에
  강조색 2pt 테(모서리 8)를 직접 두른다(`popover::Button.focus`). 판 안을 눌러 판이 키 창이 되면 Esc 는 뿌리 뷰가 받아 닫고(NSPopover 는 Esc 로 스스로 닫지 않았다),
  Return 은 기본 단추(`keyEquivalent`)가 받는다.
  시트의 Esc 도 뿌리 뷰가 받아 취소로 보낸다. 앱이 뒤에 있는 동안 시스템은 채운 단추를 회색으로 그린다.
  닫힌 뒤 `focus::restore` 로 winit 뷰를 되돌린다.
  시트의 단추로 앱을 끄면(「앱 종료」·「저장 안 함」) 400ms 뒤에 루프를 세운다(`quit_after_confirm`). 누른 그 턴에 세우면 시트 창이
  걷히는 도중에 `NSApp stop` 이 끼어 그 창이 한 번 더 놓인다 — NSAlert 시트에서 끌 때마다 앱이 죽었다(0.2.340~0.2.361).
  앱 종료 확인은 앱 밖 프로세스가 쥔 셸을 세지 않는다 — 앱을 꺼도 그 셸은 그대로 돈다.
- **붙는 쪽** — 칸 머리·탭에 붙는 판은 아래(`Edge::Below`), 하단바 칩·사이드바 아래 줄 아이콘에 붙는 판은 위(`Edge::Above`). 자리가 없으면 시스템이 뒤집는다.
  판이 열린 동안 뿌리 뷰는 그대로 두고 안쪽 내용만 갈아 끼운다 — 뿌리를 갈면 NSPopover 가 크기를 잃고 5×4pt 로 쪼그라들었다.
- **움직임** — 등장·사라짐은 시스템 것(NSPopover `animates` — 자리에서 커지며 약 120ms, 시트 내려옴)을 그대로 쓴다. `motion.rs` 토큰을 쓰지 않는다.
- **줄 누름 접근성** — 누를 수 있는 줄은 VoiceOver·UI 스크립팅에 단추 하나(`AXButton`, 이름 = 줄 이름)로 보인다.
- **검증** — `KASATERM_TEST_SHEET_PRESS=<단추 이름>`(확인 시트가 뜬 1.5초 뒤 그 단추를 누른 것으로 친다 —
  `KASATERM_TEST_CONFIRM_MS`·`AUTOSEND="sleep 600"`·`NSZombieEnabled=YES` 와 「앱 종료」면 끌 때 죽던 길을 본다),
  `KASATERM_MAC_CONFIRM_REARM=tab|window`(확인이 걷히면 1.5초 뒤 지금 칸 닫기·앱 종료를 다시 묻는다, `[mac-confirm]` 줄)와
  `KASATERM_MAC_POPOVER_RIG=tablist`(「+N」 이 서면 탭 목록을 세 번까지 연다, `[mac-popover]` 줄). 복원 시트는 저장본을 둔 세션 파일과
  `KASATERM_AUTORESTORE` 를 `fresh`·`restore` 밖의 값으로 띄우면 선다(`KASATERM_SERVER_RESTORE_TEST=1 KASATERM_RESTORE_PICKER_FACES=1` 이면 얼굴). 리그 앱은 앞 앱이 아니라 합성 마우스가
  닿지 않는다 — 단추·줄은 System Events 의 `AXPress`, 키는 `CGEventPostToPid` 로 넣는다. 화면은 창 서버로 찍는다(`KASATERM_MACUI_CAPTURE_*`).

### 창 크롬·사이드바 재질

맥 본창의 제목 띠는 항목 없는 AppKit 통합 툴바(`macos_ui/toolbar.rs`), 칸 밖 바탕은 시스템 재질(`macos_ui/material.rs`)이다.
Windows 는 지금 그리는 띠·단추·색 그대로다(여닫는 단추의 켜진 모양만 같이 바뀌었다).

- **띠 배치(Rex 맥 앱과 같은 줄)** — 따로 서던 툴바 단추 줄과 가운데 제목(세션 알약·경로)은 걷었다. 맨 윗줄 칸들의 머리(탭 줄)가
  신호등과 같은 줄에 앉는다: 칸 영역 위 끝을 `crate::pane_top()` 으로 올려 칸 머리 가운데가 띠 가운데(신호등 중심)와 맞는다.
  위가 띠에 닿는 칸(`layout::band_leaves`)은 머리를 늘 세운다 — 머리를 숨기면 본문 첫 줄이 신호등 밑으로 들어간다. 아래 줄 칸은 예전 그대로.
  사이드바 맨 윗줄(신호등 오른쪽 고정 자리)에 사이드바 접기 `panel-left`·파일 트리 `folder-tree`가 선다.
  여닫는 단추의 열림은 네모 바탕이 아니라 그림으로 말한다 — 열리면 밝고 판 자리가 채워지고, 닫히면 흐리다. 바탕은 마우스를 올린 자리만 쓴다.
  사이드바를 접어도 접기·파일 트리 단추는 같은 자리이고, 띠에 앉은 첫 칸 머리가 그만큼(+ 주의 점 자리 18) 비켜 탭을 세운다.
  설정 톱니는
  사이드바 맨 아래 줄에 있다(⌘, 와 앱 메뉴는 그대로, 「사이드바 이름 줄과 메뉴」). 탭을 위에 둔 배치와 KasaLite 는 칸 머리를 띠에 앉히지 않고
  예전 띠(앱이 그리는 사이드바·설정 단추)를 쓴다(`crate::rex_band()` 가 거짓).
- **오른쪽 사이드바** — 설정 「창과 칸 · 사이드바 위치」의 「오른쪽」(`tab_position: "right"`)은 사이드바를 창 오른쪽에 세운다:
  칸 묶음 | 파일 트리 | 사이드바. 접기·파일 트리 단추도 창 오른쪽 위로 따라간다(2026-12-25 「사이드바 위치 옮기면 버튼도 오른쪽으로」, 접어도 같은 자리). 맨 오른쪽이 접기(`panel-right`), 그 왼쪽이 파일 트리다. 접으면 오른쪽 끝 칸 머리가 그 자리를 비운다(`band_reserves`). 안쪽 실선·폭 끌기·여닫는 미끄러짐은 좌우를
  뒤집은 같은 규칙이고, 칸 배치도 팝업은 사이드바 왼편에 뜬다. 첫 실행 안내가 떠 있는 동안은 왼쪽에 둔다.
  기둥 자리는 `chrome.rs` 의 `tab_strip_x`·`file_tree_col_x`·`column_seams`·`pane_margins` 만 정한다 — `x < 사이드바 폭` 으로 재지 않고
  `over_tab_strip`·`over_file_tree` 로 묻는다.
- **띠 높이** — 실측 52pt. 신호등 중심은 x=26·49·72, y=26 으로 시스템이 정한다(Rex 실측 25·48·71·25).
  `crate::title_h()` = 띠 pt ÷ `ui_zoom` 이다. 앱 단위가 논리 px ÷ `ui_zoom` 이라 상수로 두면 배율 1.25 에서 칸이 13pt 내려가고, 0.8 아래에서는
  칸 머리가 띠 밑으로 들어가 눌리지 않는다. 띠는 장면마다 `contentLayoutRect` 로 다시 잰다. 전체 화면은 띠가 숨어 0 으로 재지므로
  창 모습의 높이를 지켜 사이드바 맨 윗줄이 들썩이지 않게 한다. Windows 는 36.
- **창 끌기는 앱만 시작한다** — macOS 는 제목 띠를 스스로 끌기 자리로 보고, 띠에 앉은 탭을 끌면 탭과 창이 함께 움직였다(2026-12-22). winit 뷰가
  `mouseDownCanMoveWindow` 에 아니라고 답하게 해 막고(`toolbar.rs keep_window_still`), 창을 옮길 자리는 앱이 `drag_window` 로 연다.
- **끌기·두 번 눌러 확대** — 신호등 오른쪽 띠 전체를 얇은 뷰(`Passthrough`)가 winit 뷰로 돌려보낸다. 띠에 그린 단추·탭·「+」는 앱이 받고,
  띠에 앉은 칸 머리도 아래 줄처럼 끌면 칸이 옮겨진다. 창은 사이드바 맨 위 띠(신호등 줄의 빈 자리)를 끌어 옮기고, 띠 머리의 빈 자리를
  두 번 누르면 창이 커진다. 머리 빈 자리를 창 띠로 두던 때(Rex 방식)는 칸을 옮기려다 창이 통째로 움직였다(2026-12-22 거노 결정으로 바꿈).
  사이드바가 숨었거나 탭이 위에 있으면 창을 옮길 자리가 머리뿐이라 그때만 빈 자리가 창 띠다(`titlebar_drag_pending`) — 칸은 탭 알약으로 옮긴다.
- **검증 리그** — 리그는 저장된 창 UI 를 읽지 않으므로 사이드바를 연 모습은 `KASATERM_AUTODECKTIP=1` 로 띄운다. 리그 창은 뒤에서 떠서
  `fullscreen: true` 창 파일로도 전체 화면이 되지 않는다 — 전체 화면 모습은 띠 높이를 지키는 위 규칙으로 갈음하고, 실제 전체 화면은 사람 앱에서 본다.
- **재질** — NSVisualEffectView(material sidebar, behindWindow, 늘 활성 모습)를 winit 뷰 아래 형제로 창 프레임 뷰 안에 깐다. winit 뷰 안에 넣으면 마우스를
  가로채고 wgpu 의 Metal 하위 층과 순서를 다툰다. wgpu 층은 투명 합성(CAMetalLayer opaque NO)으로 바꾸고 투명하게 지운다. 창은 불투명 그대로 둬도 재질이 비친다.
- **팔레트 빛깔** — 칸 밖을 비우면 시스템 회색이 되어 팔레트 색이 사라진다. 사이드바(`panel_bg`)·띠와 틈(`titlebar_bg`) 바탕을
  반투명(`window_glass::MATERIAL_TINT`)으로 재질 위에 얹어 빛깔은 지키고 뒤만 살짝 비치게 한다. 0.78·0.88 을 dark·catppuccin-latte·
  사용자 지정 자주색에서 견줘 셋 다 팔레트 색으로 읽혀 가운데를 골랐다. Rex 도 사이드바가 회색이 아니라 터미널 바탕의 푸른 빛을 0.84배 어둡게 한 색이다.
  바탕 칠은 사이드바 자리를 빼고 칠한다 — 같은 반투명 색이 겹치면 그 자리만 짙어진다.
- 바뀜(2026-12-22): 설정 「창 바탕」에서 유리(기본)와 불투명을 고른다. 유리일 때 「테마 색으로 물들이기」(기본 켜짐)를 끄면 얹는 색의 불투명도가
  더 내려가 재질이 그대로 보인다.
- 바뀜(2026-12-25 「사이드바 유리 눌러도 아무것도 안 바뀌어」): 얹는 색을 0.85/0.35 에서 0.55/0.15 로 낮췄다. 0.85 는 팔레트 색을 지키려고 고른 값이었는데, 불투명과 나란히 두면 구분되지 않아
  고르기가 고장 난 것처럼 보였다. 고르는 것은 고른 티가 나야 한다.
- **칸 카드** — 카드와 그 안 글자, 사이드바와 카드 사이의 파일트리 칼럼은 불투명 그대로다. 같은 자리에서 재질을 끄고 켠 창 캡처가 카드 안에서 픽셀 단위로 같다(한글 포함).
  카드 틈은 A 「터미널 카드」의 6 을 그대로 둔다(Rex 는 위·오른쪽·아래 8) — 칸 사이 틈·Windows 와 한 값이고 재질 위에서도 카드가 떠 보이기에 충분하다.
- **칸도 비치게** — 칸 바탕을 옅게 칠해 같은 유리가 칸 안까지 비친다(`window_glass::pane_ground`, `window_glass.transparency`). 글자·그림은 그대로다. 표면을 바꾸지 않아 앱을 다시 열 필요가 없고,
  뒤는 늘 흐리다. 「불투명·유리·투명」 셋이던 때는 투명이 유리와 무엇이 다른지 이름으로 알 수 없었고(2026-12-28 「유리랑 투명 둘다 있는게 뭔가 이상한데」), 투명은 뒤가 선명하게 비쳐 글을 읽기 어려웠다.
  흐림 세기·뒤 밝기도 함께 걷었다. 예전에 투명을 고른 창은 그 정도 그대로 칸까지 비치는 유리가 된다. 별도 터미널 창과 빠른 터미널은 창 자체가 비치고 뒤를 시스템이 흐린다.
- **Windows 의 유리**(2026-12-27 「리퀴드 글래스 어디감」, `desktop_glass.rs`) — 같은 「유리」를 고를 수 있고, 시스템 재질 대신 앱이 바탕화면을 받아 흐린 그림을 창 맨 밑에 깐다. 바탕화면 셸을
  explorer 아닌 것으로 바꾼 세션에서는 DWM 의 Acrylic·Mica 가 뒤를 흐리지 않고 단색으로 칠해, 「뒤를 흐리게」를 켜면 유리가 아니라 색판이 됐다. 셸 창(`GetShellWindow`)을
  `PrintWindow` 로 받아 1/8 로 줄이고 상자 흐림 세 번(반경 5)·채도 1.3 을 거친다. 창이 앞에 올 때 2초에 한 번까지 다시 받고, 창을 옮기면 밑그림도 그 자리로 옮긴다. 비치는 것은
  늘 바탕화면이다 — 창 뒤에 다른 창이 있어도 그렇다(Mica 와 같다). 시스템 재질처럼 밝기를 눌러 주지 않으므로 팔레트 색을 더 짙게 얹는다(물들일 때 75%, 아니면 62%).
  표면은 불투명이라 앱을 다시 열지 않아도 바뀐다. 처음 값은 불투명이다.
- **투명도 줄이기** — macOS 「투명도 줄이기」나 `KASATERM_REDUCE_TRANSPARENCY=1` 이면 재질을 숨기고 팔레트 색을 불투명으로 칠한다(Windows 와 같은 그림).
  초점이 바뀔 때(`refresh_main_glass`) 다시 읽는다. 창이 뒤로 가도 재질은 그대로다 — 시스템 기본은 평평한 색으로 바뀌는데, 설정 창에서 고르는 동안 본창이 늘 뒤에 있어 고른 것이 안 보였다.
- **사이드바 여닫기** — 재질은 창 전체에 고정이고 미끄러지는 것은 wgpu 쪽 사이드바 칠(`sidebar_paint_w`)뿐이라 「사이드바 움직임」과 따로 맞출 것이 없다.
- **비용** — release 연속 출력 20초 두 번: 앱 프레임 p50 0.61~0.66ms·gpu 단계 0.24~0.26ms·앱 CPU 6.5~6.8% 로 재질을 끄고 켠 것이 같다.
  WindowServer 몫은 같은 조건 반복에서도 25~45%로 흔들려 가르지 못했다.
- **검증** — `screencapture -l`·ScreenCaptureKit 창 단위 캡처는 NSVisualEffectView 의 뒤 흐림을 못 담아 평평한 색으로 찍는다(순정 AppKit 창도 같은 값).
  뒤 흐림은 줄무늬 창을 리그 창 바로 아래 두고, 두 창 위를 다른 창이 덮지 않을 때만 디스플레이째 찍어 본다. 리그 창은 앞 앱이 아니라 `toggleFullScreen:` 이 먹지 않아
  전체 화면은 리그로 확인하지 못했다 — 띠를 장면마다 `contentLayoutRect` 로 다시 재는 것에 기댄다.
  NSGlassEffectView 는 창 전체를 한 판 유리로 만들어 가장자리 굴절이 세서 바탕으로 쓰지 않았다.
- **도구 막대 숨기기**(`band.rs`, 맥 본창만) — 설정 「창과 칸 · 도구 막대」(`toolbar_mode`): 항상·마우스를 올릴 때·숨김. 숨기면 신호등도 숨고 사이드바
  목록·칸이 창 위 끝까지 올라가며, 맨 윗줄 칸 머리는 띠에 앉지 않고 아래 줄처럼 「칸 머리」 설정을 따른다. 띠가 서 있는 동안에는 맨 윗줄 머리가 늘 서 있어야 해서 그 설정을 감춘다 — 골라도 아무것도 안 바뀌던 줄이었다(2026-12-25). 「마우스를 올릴 때」는 커서가 띠가 설 자리의
  위 끝 5 안에 닿으면 띠만 내용 위에 떠서 나타나고(`Layer::Band`) 10 넘게 벗어나면 숨는다 — 내용 자리는 그대로라 칸 크기가 안 바뀐다. 떠 있는 자리는 탭을
  위에 둔 배치면 창 너비, 아니면 신호등·단추 묶음과 사이드바 맨 윗줄이다. 보기 메뉴 「도구 막대」(`view.toolbar`)는 설정과 반대로 뒤집는다 — 숨긴 띠는
  다시 부를 때까지 펴 두고(이때는 내용이 내려간다) 늘 보이던 띠는 숨긴다. 그리는 곳·누름을 가르는 곳은 `title_h()`(숨으면 0)·`band_y()`, 내용이 설
  자리는 `layout_top()` 을 읽는다. Windows 는 창 단추가 띠에 있어 늘 보인다.
- **아직** — 작업 창(`auxterm`)·설정 창의 제목 띠는 예전 36 그대로다.

### 설정 창 (`macos_ui/settings.rs` · `macos_ui/settings/`)

맥 설정 창은 시스템 설정·Rex 설정처럼 왼쪽 사이드바(검색 칸 + 색 아이콘 쪽 목록)와 오른쪽 둥근 묶음 폼이다. Windows 는 지금 wgpu 설정 그대로다.

- **얹는 법.** winit 은 창의 contentView 를 늘 제 뷰로 바꿔 읽는다(winit 0.30 `view()` 의 강제 변환) — winit 뷰를 본문 자리로 옮기면 그 뒤 모든
  창 호출이 엉뚱한 뷰를 winit 뷰로 읽는다. 그래서 winit 뷰는 그대로 두고 그 위에 통과 뷰 → `NSSplitViewController`(사이드바 항목 + 본문 항목)를 덮는다.
  통과 뷰·분할 뷰·본문 칸은 빈 자리를 누르면 `hitTest:` 가 nil 이라 winit 뷰가 받는다. 분할 뷰 컨트롤러는 분할 뷰와 칸마다 감싸개를 한 겹씩 두므로
  바로 아래 감싸개까지 흘린다 — 안 흘리면 wgpu 쪽 본문 클릭을 감싸개가 먹었다.
- **사이드바.** 사이드바 항목은 폭 220pt 고정, 접지 않는다(macOS 26 에서 떠 있는 유리 판으로 선다). 위에 `NSSearchField`(safe area 위 +6, 좌우 10),
  그 아래 source list `NSTableView`. 쪽 줄은 30pt — 20pt 색 판(모서리 5) 위 흰 SF Symbol(11pt semibold)과 13pt 이름. 묶음 사이에는 고를 수 없는 8pt 빈 줄.
  차례·묶음·검색은 wgpu 옆 목록과 같은 `SettingsCat::nav`·`opens_group`·`matching_categories` 를 쓴다. 검색 중엔 틈 없이 맞는 쪽만,
  없으면 「검색 결과 없음」. Enter 는 첫 결과를 연다. 고른 줄은 시스템 선택 모양이다(사용자 강조색으로 칠하지 않는다).
- **색 판.** wgpu 옆 목록의 색 갈래를 시스템 색으로 옮겼다 — 앱 일반 gearshape.fill·회색, 연결 기기 laptopcomputer.and.iphone·보라, 창과 칸 rectangle.split.2x1.fill·청록,
  외형 umbrella.fill·남색, 터미널 apple.terminal.fill·초록, 코딩 에이전트 chevron.left.forwardslash.chevron.right·주황, 캐릭터 face.smiling.inverse·분홍,
  계정 person.text.rectangle.fill·파랑, 알림 bell.badge.fill·노랑, 피드백 exclamationmark.bubble.fill·빨강(날씨 cloud.rain.fill, 앱 하단바·테마는 검색에서만).
- **제목줄.** `NSToolbar`(unified) — 사이드바 추적 나눔선 뒤에 뒤로·앞으로(navigational chevron)와 창 제목(= 쪽 이름). 뒤로·앞으로는 이 창이 연 쪽의 기록이고,
  뒤로·앞으로로 옮긴 걸음은 다시 적지 않는다. 옛 32pt 끌기 자리는 쓰지 않는다(제목줄이 창을 끈다).
- **본문.** AppKit 폼이 있는 쪽은 본문 칸 위 `NSScrollView` 폼이다 — 제목줄 아래에서 시작하고 내용은 유리 제목줄 밑으로 스크롤한다.
  아직 없는 쪽은 wgpu 페인터가 본문 자리(사이드바 오른쪽·제목줄 아래, `Shell::body`)만 그린다. 그때 옆 목록·「설정」 머리·검색 칸·쪽 제목은 그리지 않고,
  바탕(`settings_body`)은 창 전체에 깔아 유리 사이드바·제목줄 뒤로 비친다. 본문 열은 좌우 24, 위 8.
- **폼 모양.** 묶음 머리 13 굵게, 묶음 판 `NSBox`(모서리 10, 글자색 5% 채움 — 밝기 테마를 따라 뒤집힌다), 행 최소 40pt·좌우 12·위아래 9, 행 사이 구분선은 좌우 12 들임.
  묶음 사이 20, 머리와 판 8, 맨 위 12·맨 아래 24. 이름 13, 설명 11 `secondaryLabelColor` — 설명은 부품 앞 16 까지 다 써서 접는다.
  쌓기 뷰(`NSStackView`)는 남는 폭을 이름 앞에 주고 행을 판보다 넓혀 부품이 판 밖으로 밀렸다 — 행·묶음은 제약을 직접 건다(`form::Column`).
- **글보다 그림.** 설정에 설명 글이 너무 많다는 지적(2026-12-25)으로 줄마다 붙던 회색 설명을 걷었다. 이름만으로 모자란 설명은 이름 옆 ⓘ(`Row::info`·`Group::info`)에 접어 두고,
  누르면 말풍선으로 선다. `hint`·`footer` 에는 늘 보여야 하는 것만 적는다 — 지금 상태, 주소, 오류, 못 쓰는 까닭. 생김새를 고르는 줄은 이름 대신 88×56 그림을 늘어놓는다
  (`Control::Sketches`, 그림은 `native_settings/sketches.rs` 가 지금 테마 색으로 그리고 wgpu 줄 `sketches::row` 와 같은 픽셀을 쓴다). 넷까지 한 줄, 다섯·여섯은 셋씩 두 줄이다.
- **부품.** 켬·끔 `NSSwitch`(가장 작은 크기. 켜진 것 밑에 강조색을 깐다 — 창이 뒤에 있으면 시스템이 켜짐과 꺼짐을 같은 회색으로 그린다) · 목록 `NSPopUpButton`(테두리 없는 값+화살표) · 둘·셋 고르기 `NSSegmentedControl` · 차례 값 `NSStepper`+값 이름 ·
  범위 `NSSlider`(놓을 때 한 번 적용, 오른쪽에 값) · 글 `NSTextField` · 그림 고르기 96pt 타일(고른 것은 시스템 강조색 2pt 테) ·
  알림 카드 줄(40pt 그림 + 오른쪽 아래 20pt 동그라미, 굵은 제목·설명 줄, 오른쪽 `NSButton` 들 — 마지막이 주 단추).
- **새 버전 줄.** 「앱 일반」 맨 위는 wgpu 줄·오른쪽 아래 카드·하단바와 같은 `update_card::settings_content` 를 알림 카드 줄로 그린다.
  동그라미 안은 `update_card::glyph_name` 의 그림(최신 체크·찾음 아래 화살표·준비됨 돌림 화살표·못 함 느낌표)을 템플릿으로 흰색에 칠하고,
  판은 최신 초록·주의 주황·그 밖 시스템 강조색이다. 확인 중·설치 중 바퀴와 받는 중 차는 원은 시스템 `NSProgressIndicator` 라 저절로 돈다.
  확인 중엔 단추가 꺼지고 그 왼쪽에 작은 바퀴가 선다. 제목·표시 종류·단추가 바뀌면 그 줄만 다시 세워 투명에서 나타난다 —
  바쁜 쪽으로 갈 때 `motion::RESPONSE_ENTER`, 돌아올 때 `RESPONSE_SETTLE` 동안. 설명 글·차는 정도만 바뀌면 움직임 없이 바꾼다. 누름은 `SettingsAction::Update`.
- **글 칸은 시스템 IME 다.** 글이 바뀔 때마다 그 입력의 버퍼(`field_buffer`)에 통째로 올리고(단추는 글 칸 초점을 안 가져가서, 떠날 때만 올리면
  「저장」이 빈 글로 돌았다), Enter·칸 떠나기에서 wgpu 칸을 놓을 때와 같은 마무리(이름·성격 flush, 로그인 코드 제출)를 한다(`native_settings_set_field`).
  글 칸을 여는 동작(「직접 지정」·「이름 바꾸기」) 뒤에는 그 자리에서 칸을 놓지 않는다 — 놓기의 마무리가 편집 상태를 거둬 AppKit 글 칸이 서기도 전에 사라졌다.
  글 칸이 키를 받는 동안 ⌘W·⌘, 닫기와 ⌘F 검색은 창의 로컬 키 감시가 받는다(그 키는 winit 뷰가 아니라 필드 편집기로 간다).
  ⌘C·⌘V 는 앱 메뉴의 자체 항목이라 글 칸이 받는 중이면 `copy:`·`paste:` 로 그 칸에 넘긴다(`App::settings_native_edit`).
- **이벤트.** 부품마다 `bus::target(Owner::Settings, tag)` — tag 는 `(세운 차례 << 24) | 자리`라 다시 세운 뒤 늦게 온 옛 부품의 누름을 새 부품으로 착각하지 않는다.
  사이드바 고르기·검색·Enter·뒤로·앞으로·닫기는 맨 위 비트를 켠 tag 로 같은 bus 를 탄다. 처리는 `App::mac_settings_event`.
- **끄기.** `KASATERM_SETTINGS_APPKIT=0` 이면 옛 wgpu 설정 창 그대로 뜬다(전후 비교·되돌리기).

#### 쪽 선언 틀 (나머지 쪽을 옮길 때)

쪽 하나는 값 묶음이다 — `Page { note, groups }`, `Group { title, rows }`, `Row { label, hint, control }`, `Control` 하나. 그리기·부품 잇기·값 되돌리기는 틀이 한다.

1. 쪽마다 새 파일 `native_settings/<쪽>_appkit.rs` 에 `#[cfg(target_os = "macos")] pub(super) fn appkit_page(s: &Snapshot) -> Page` 를 둔다
   (`use super::*;` 로 그 쪽 wgpu 그리기와 같은 `Snapshot`·도우미를 읽는다). 값은 wgpu 쪽과 같은 `Snapshot` 에서 읽고, 동작은 wgpu 가 쓰던
   같은 `SettingsAction` 을 넣는다 — 저장·적용은 둘 다 `native_settings_apply` 한 길이다. 여럿이 나눠 옮겨도 파일이 겹치지 않는다.
2. `native_settings.rs` 에는 `#[cfg(target_os = "macos")] mod <쪽>_appkit;` 한 줄과 `native_settings::appkit_page` 의 match 한 줄만 더한다.
   그 줄이 있으면 그 쪽은 AppKit 폼, 없으면 껍데기 안 wgpu 다. 틀(`macos_ui/settings/form.rs`·`Control`)은 설정 창 담당만 고친다 — 부품이 더 필요하면 그쪽에 말한다.
3. 부품 고르기(모델은 `macos_ui/settings/page.rs`): wgpu `toggle_row`·`toggle_row_hint` → `Control::Switch { on, toggle }`(toggle 은 지금 값을 뒤집는 동작),
   `choice_row`(내림 목록) → `Control::Popup(Vec<Choice>)`, `seg_row` → `Control::Segmented`, `ordered_stepper_row` → `Control::Stepper`,
   `range_row` → `Control::Slider { min, max, value, unit, action: Ramp(|v| …) }`, `text_field` → `Control::Field { field, value, placeholder }`,
   그림 칩 → `Control::Tiles(Vec<(Choice, Art)>)`(`Art` 는 열쇠와 그 열쇠로 PNG·SVG 바이트를 굽는 함수 — 열쇠가 같으면 다시 굽지 않는다),
   그림·제목·단추가 한 줄인 카드 → `Control::Notice`, 단추(하나 또는 여럿) → `Control::Buttons(vec![Button::new(이름, 동작)])`
   (`.primary()` 창의 기본 단추 — 강조색에 Enter 로도 눌린다(macOS 26 은 bezelColor 를 칠하지 않는다), `.destructive()` 위험 단추, `.enabled(false)` 끔, `.symbol("trash")` SF Symbol 그림 단추 — 이름은 툴팁. 지우는 휴지통은 `.destructive()` 를 함께 걸어 그림이 `systemRed` 다.
   설정 동작이 아닌 클릭 대상은 `Button::target(이름, Target::Category(…)·Paste(…)·AccountUsage(…))` — wgpu 클릭과 같은 처리.
   행 오른쪽에 8 간격, 이름·설명 없는 행이면 왼쪽부터. 리그는 `press:<단추 이름>`).
   여러 칸을 따로 켜는 나눔 → `Control::Toggles(Vec<Choice>)`(누른 칸의 동작 하나), 비밀번호 → `Control::Secret`(가림 글을 값으로 넘기면
   사람이 안 고친 칸은 버퍼에 다시 쓰지 않는다), 여러 줄 글 → `Control::Area { field, value, lines }`, 값을 고르지 않는 동작 목록 →
   `Control::Menu { title, items: Vec<Button> }`, 색 → `Control::Color { rgb, set: Paint(|rgb| …), reset: Option<Button> }`(NSColorWell),
   사용량 막대 → `Control::Meters(Vec<Meter>)`, 큰 그림 → `Control::Picture { art, height }`, wgpu 가 그릴 자리 → `Control::Canvas { id, height }`
   (`native_settings::paint_canvas` 의 match 에 그 id 한 줄 — 지금 `terminal-sample`·`cursor-preview`, 그리기는 제 자리 안으로 잘린다).
   wgpu `dropdown_row(DropdownId)` → `Control::Dropdown(dropdown_items(s, &id))`(고를 것이 클릭 대상 — 날씨 상태처럼 화면만 바꾸는 것도),
   한 행에 부품 여럿(보이기·색·순서) → `Control::Inline(vec![…])`, 색 입력에 바로 쓰는 색 → `Control::ColorField { rgb, field }`(팔레트 칸처럼
   동작을 함수 하나로 못 적는 색), 강조색 동그라미 줄 → `Control::Swatches`, 목록 없는 ± 값(배율·글자 크기·바람) → `Control::Nudge { value, down, up }`.
   전폭 부품(Area·Meters·Picture·Canvas, 칸이 다섯 넘는 Segmented·Toggles)은 행 이름 아래에 선다.
   행 앞 그림 `Row::icon(RowArt::new(그림, 크기).round().template())`, 빨간 설명 `Row::warn()`, 판 아래 글 `Group::footer(…)`·`footer_error(…)`
   (행이 없는 묶음도 제목·아래 글은 선다).
   `Choice::new(이름, 골랐나, 동작)` 은 wgpu 의 `(이름, 골랐나, 동작)` 셋과 같다.
4. 이름·설명은 한국어 원문을 넣는다 — 틀이 `native_strings::text` 로 옮긴다.

```rust
#[cfg(target_os = "macos")]
pub(super) fn appkit_page(s: &Snapshot) -> crate::macos_ui::settings::Page {
    use crate::macos_ui::settings::{Choice, Control, Group, Page, Row};
    let group = Group::new(Some("편집과 스크롤"))
        .row(Row::new("파일 트리 기본으로 열기", "", Some(Control::Switch { on: s.file_tree_default, toggle: SettingsAction::ToggleFileTree })))
        .row(Row::new("언어", "", Some(Control::Popup(vec![
            Choice::new("한국어", s.language == "ko", SettingsAction::UiLanguage("ko")),
            Choice::new("English", s.language == "en", SettingsAction::UiLanguage("en")),
        ]))));
    Page { note: None, groups: vec![group] }
}
```

- 프레임마다 쪽 값을 새로 만들어 틀에 준다. 이름·설명·부품 종류·고를 것 이름이 같으면(같은 모양) 부품의 값만 옮긴다 — 열린 목록·쓰던 글 칸이 안 날아간다.
  행이 늘고 줄면 통째로 다시 세우고 보던 스크롤 자리를 지킨다. 「직접 지정」처럼 wgpu 글 칸에 초점을 주는 동작은 같은 입력의 AppKit 글 칸으로 초점을 옮긴다.
- 미리보기·색 고르기·끌어 놓기 같은 그림 부품은 아직 틀에 없다. 그런 쪽은 그 부분을 AppKit 으로 옮길 부품을 먼저 `Control` 에 더하거나, 쪽을 wgpu 로 둔다.

#### 검증

- `KASATERM_AUTOSETTINGS_APPKIT="press:<행>;pick:<행>=<고를 것>;type:<행>=<글>;slide:<행>=<값>;color:<행>=<색>;panel:<색>;select:<칸 키>;search:<글>;submit;back;forward;find;key:cmd+w|cmd+,|cmd+f|esc;hit:<x>,<y>;open:<행>;close:<행>;shot:<png>;close;reopen:<칸 키>"`
  — 설정이 열린 뒤 1.2초마다 한 걸음을 사람이 누른 것과 같은 target/action 길로 움직이고 `[autosettings-appkit] <번호> <걸음> ok|miss · … 창 열림|닫힘` 을 남긴다.
  `hit` 은 NSWindow 가 그 자리 마우스를 보낼 뷰의 사슬을 찍는다(wgpu 쪽 본문은 `WinitView`, 사이드바는 `NSTableView`, 폼은 그 부품이어야 한다).
- `KASATERM_AUTOSETTINGS_TOUR` 와 AUTOCAPTURE 는 껍데기가 있으면 창 서버로 찍는다(GPU 프레임에는 AppKit 부품이 없다). 투어는 AppKit 폼도 한 화면씩 내린다.
  `KASATERM_AUTOSETTINGS_ACTION=automatic-update-toggle` 은 AppKit 스위치를 누른다.
- 2026-12-17 실측: 「앱 일반」 부품 열둘(스위치 셋·목록 셋·나눔 고르기·그림 타일·글 칸 둘·차례 값·막대)을 걸음으로 누르면 리그 `settings.json` 의
  `automatic_update_on_quit`·`show_window_on_launch`·`app_icon_location`·`app_icon`·`language`·`default_cwd`·`file_open_mode`·`file_open_cmd`·`file_tree_default`·
  `editor_autosave_ms`·`wheel_pixel_gain` 이 wgpu 길과 같은 키·값으로 바뀐다. 새 버전 줄은 `KASATERM_FAKE_UPDATE=0.2.999`(자동 받기 끔)에서
  찾음 → 「받기」 → 받는 중(차는 원·「취소」) → 준비됨(돌림 화살표·「나중에·쉴 때 다시 켜기·다시 켜기」)으로 넘어가는 것을 찍었다. 폼의 팝업 메뉴를 연 채로도 다음 걸음이 돌아
  (메뉴 창 캡처로 열린 것 확인) AppKit 부품이 여는 메뉴는 이벤트 루프를 세우지 않는다. 닫기·다시 열기 네 번에 오류가 없었다.
- 「창과 칸」(`native_settings/window_panes_appkit.rs`): 부품 스물(막대 셋·스위치 일곱·목록 다섯·차례 값 다섯)을 걸음으로 누르면 `window_glass`·`pane_padding_x/y`·
  `pane_header`·`pane_focus_highlight`·`pane_focus_color`·`pane_focus_palette_index`·`pane_focus_opacity`·`pane_inactive_dim`·`pane_autobalance`·`pane_focus_follows_mouse`·
  `last_tab_action`·`closed_pane_grace_secs`·`tab_position`·`tab_icons_color`·`tabs_fill` 이 wgpu 길과 같은 키·값으로 바뀐다. 지금 값이 차례 값의 차례에 없으면(손으로 고친 값) 그 자리에 끼워 보인다.
- `KASATERM_AUTOSETTINGS_PARTS=1` 이면 「앱 일반」 끝에 모든 부품을 한 묶음(「부품 시험」)으로 세운다 — 동작은 리그 설정에만 닿는다.
  걸음 `pick:여러 개 켜기=파일 트리` · `type:여러 줄 글=…` · `pick:동작 목록=…` · `color:선택 글자색=#ff8800` · `press:팔레트 기본` · `press:테마 관리`.
- 「터미널」(`native_settings/terminal_appkit.rs`): wgpu 가 접어 두던 「고급 터미널 글꼴」은 늘 펼친 묶음이고, 글꼴 견본은 `Canvas("terminal-sample")` 다.
  커서 깜빡임 미리보기는 「커서 모양」 아래 `Canvas("cursor-preview")` 로 wgpu 와 같은 그리기(`paint_cursor_preview`)·같은 깜빡임 시계를 쓴다. 걸음 서른하나(차례 값 셋·스위치 열·나눔 넷·목록 넷·동작 목록 셋·막대·글 칸 둘·색 둘·단추)로 누르면
  `font_size`·`line_height`·`letter_spacing`·`terminal_ligatures`·`font_render_styles`·`bold_bright_ansi`·`font_synthetic_*`·`font_fallbacks`(넣기·순서)·`cursor_*`·
  `selection_*`·`copy_*`·`option_as_alt`·`clipboard_read`·`external_links`·`trusted_link_schemes`·`default_shell` 이 wgpu 길과 같은 키·값으로 바뀐다.
  「터미널 글꼴」 목록은 리그에서 고를 이름을 몰라 누르지 못했다(같은 팝업 길). 터미널 글꼴이 저장돼 있지 않으면 목록 맨 위에 「시스템 기본」을 골라 둔 채로 보인다 — 되돌리는 동작이 없어 다시 골라도 아무것도 안 한다.
- 「알림」(`notifications_appkit.rs`): 에이전트 상태별 줄은 칸마다 따로 켜는 `Toggles`. 부품 열하나(스위치 다섯·막대·여러 개 켜기 넷)를 걸음으로 누르면
  `notifications` 의 `desktop`·`badge`·`sound`·`volume`·`program`·`include_idle`·`working`·`waiting`·`error`·`done` 이 wgpu 길과 같은 값으로 바뀐다.
- 「피드백」(`feedback_appkit.rs`): 본문은 `Area`, 보낸 결과는 묶음 아래 글(오류면 빨강). 「보내기」는 시험 막이가 없어 내용이 있으면 실제 서버로 가고
  사본을 사람 홈에 쓴다 — 리그는 빈 본문으로만 눌러 「무엇이 불편했는지 적어 주세요」를 보고, 본문 걸음 뒤 `feedback_draft` 를 본다.
- 「연결 기기」(`devices_appkit.rs`): 묶음은 내 기기 · 기기 추가 · 디스크 셋이다. 기기는 목록에 **한 번만** 나온다 — 기기 색 판 위의 아이콘(28, `device_art.rs`)·이름·상태·「편집」.
  「편집」을 누르면 그 줄 바로 아래에 예시 그림·이름·색·아이콘·날씨·주소가 이름과 같은 선(`Row::inset`)으로 펼쳐지고, 한 번에 한 대만 열린다.
  > 바뀜(2026-12-28): 그 전에는 이 기기·다른 기기·기기 아이콘·기기 배경 묶음에 같은 기기가 되풀이됐고, 색은 「민트」 같은 이름의 내림 목록이라 고르기 전에는 무슨 색인지 몰랐다.
  색은 동그라미(`Swatches`), 아이콘은 그림 나눔(`Control::Glyphs`)이다. 자동으로 정해진 것도 고른 것으로 보이고, 사람이 고른 때만 「자동」(색)·「자동으로 되돌리기」(아이콘)가 선다.
  예시(300×96)는 그 색이 번진 사이드바와 창 바탕을 진짜와 같은 계산(`theme::device_grounds`)으로 그린다. 이름 칸은 하나다 — 명령에서 쓰는 연결 이름은 새로 더할 때만 적고, 「주소 바꾸기」는 주소만 고친다.
  제거는 휴지통을 누르면 **설정 창의 확인 시트**로 묻는다(`popover_confirm.rs` `Which::Machine`, Windows 는 같은 확인 카드) — Return 은 취소다.
  「편집」 끝에는 「다른 기기가 돌린 명령」이 선다(`shell_runs.rs`). 평소에는 마지막 하나만 설명 자리에 적고 「모두 보기」로 여덟 줄까지 편다 — 명령이 이름 자리, 「시오 · 회사 맥북 · 20:28 · 끝남」이 설명 자리이고 실패만 설명이 빨갛다. 그 기기가 카사셸을 모르면 자리도 없다.
  지운 기기는 설정·사이드바·하단바에서 바로 빠진다. 「기기 추가」는 칸 셋이다(`Control::Cards`, `phone_setup::ways`) — iPhone·iPad 는 설정 창 시트로 QR 두 장을 차례로 보이고(앱 받기 → 이 기기에 연결, `phone_setup.rs`),
  「주소로 연결」은 이름·주소 폼을 바로 아래에 연다. 로그인해 있으면 칸 대신 세 걸음(깔기 → 로그인 → 허락)이 서고 같은 단추 셋은 그 아래 한 줄로 간다(`phone_setup::steps`).
  허락을 기다리는 기기는 맨 위 「새 기기」 묶음에 거절·허락과 함께 서고, 계정으로 이어진 기기는 「편집」 안에서 끊는다. 끊기는 그 줄이 제자리에서 한 번 더 묻는다([device-join.md](device-join.md)).
  Mac·Windows 는 설치 페이지를 연다. 설치 QR 은 열 때마다 관문에서 지금 설치 페이지를 받는다(`kasa_device::phone_app`). 바깥 연결은 기본이 켜짐이라 스위치를 두지 않고, 꺼져 있을 때만
  두 번째 장에 「바깥 연결 켜기」가 선다. 리그는 `KASATERM_AUTOSETTINGS_ACTION=phone-install`(주소는 `KASATERM_APP_INSTALL_URL`)·`phone-connect`(켜진 모양만, 진짜 터널은 안 연다)·`phone-connect-off`.
  리그(`KASATERM_TEST_SETTINGS_DEVICES=1`, 명부는 `KASATERM_MACHINES`+`KASATERM_MACHINES_FILE` 로 격리)에서 이름 바꾸기 → 글 → 다른 단추를 누르면 `device_names` 에 저장되고,
  추가(이름·주소 글 → 「저장」)·제거가 명부 파일에, 디스크 값이 `disk_warn_free_gib`·`disk_build_cap_gib`·`disk_auto_prune` 에 wgpu 길과 같게 적힌다.
- 「코딩 에이전트」(`native_settings/agents_appkit.rs`)·「계정」(`device_account::appkit_page`)·「캐릭터」「캐릭터 테마」(`native_settings/characters_appkit.rs`):
  wgpu 에서 줄·카드 전체를 눌러 고르던 것은 단추로 옮겼다 — 계정 줄은 「전환」, 테마 줄은 「사용」. 계정 줄의 위아래·별명·제거, 테마 줄의 보기·이름·폴더·삭제는 SF Symbol 그림 단추다.
  한도는 줄 아래 막대(`Meters`), 「모델별 사용량」 펼치기·로그인 코드 「붙여넣기」·「테마 관리」는 wgpu 와 같은 `Target` 을 누른다. 「캐릭터」는 맨 위에서 기본(우산)과
  캐릭터 모드를 그림으로 고르고(외형과 말투를 함께 바꾼다), 캐릭터 모드면 얼굴 격자가 선다 — 얼굴을 누르면 고치고 모서리 체크로 쓸지 고른다(`Control::Roster`, 2026-12-25). 얼굴은 wgpu 와 같은 차례(테마 그림 → 앱에 실린 그림)로 찾는다(`settings_media::face_bytes`). 캐릭터 한 명을 고치는 화면은 모션 그림 칸·움직이는 미리보기·끌어 놓기가 있어
  wgpu 로 둔다(`students_page` 가 `None`). KASA 비밀번호 칸은 `Secret` 에 가림 글을 넘긴다 — 원문은 화면 값에 없다.
  2026-12-18 실측: 「코딩 에이전트」 걸음 열셋으로 `preferred_agent`·`summon_mix`·`agent_permission_claude/codex`·`agent_statusline_model`·`program_resume`·`claude_account_autoswitch(_pct)`·
  `claude_accounts`(차례·별명)가 wgpu 길과 같은 키·값으로 바뀐다(리그 `settings.json` 에 `claude_accounts` 둘을 미리 넣는다). 「캐릭터」는 `character_user_name`·`claude_persona`.
  「계정」은 `KASATERM_AUTOSETTINGS_ACTION=device-profile`·`device-choice`·`device-oauth`(로그인 전)로 찍는다.
  `KASATERM_LOGIN_PASTE_PROBE=need_code` 에 `press:붙여넣기` 면 코드가 AppKit 글 칸에 들어가고 터미널에는 안 간다.
- 「외형」(`native_settings/appearance_appkit.rs`): 테마(화면 밝기, 지금 밝기의 카드 한 줄, 다른 밝기의 테마 이름 메뉴), 강조색 동그라미·직접 고르기, 모서리,
  - **테마 줄** — 프리셋과 내 테마를 밝기로 나눠(`Palette::is_light`) 지금 쓰는 밝기 것만 카드로 늘어놓고, 시스템을 따를 때는 다른 밝기 것도 그 아래 색 카드로 늘어놓는다(2026-12-25 「색을 보여줘야지」 — 이름 메뉴이던 때는 무슨 색인지 알 수 없었다). 고르면 그 밝기 자리(`theme_system_light`·
    `theme_system_dark`)에 두고, 시스템을 따르는 중이 아니면 바로 입는다(`SettingsAction::PickTheme`). 시스템 따라가기는 꺼지지 않는다.
    줄을 세울 때 고른 카드가 보이게 밀어 둔다. 「테마 파일 가져오기」(`theme_import.rs`)는 Ghostty 테마 파일과 iTerm `.itermcolors` 를 읽어
    새 내 테마로 더하고 그 밝기 자리에 고른다. 바탕·글자·기본 16색이 다 있어야 받는다. 공개 배합(Nord·Dracula 등, MIT)은 `theme::scheme` 한 줄로 더한다.
  화면 글꼴·배율·대비, 접힌 「세부 색 고치기」(기본색·ANSI 열여섯 칸·색 공간). 작업 표시(`weather_page`)와 앱 하단바(`statusbar_page`, 항목마다 보이기·색·순서)는 같은 파일의 다른 쪽이다.
  다른 쪽으로 바뀌면 맨 위부터, 같은 쪽을 다시 세우면 보던 자리를 문서 안으로 잘라 지킨다.
- AppKit 폼 쪽: 앱 일반·창과 칸·터미널·외형·작업 표시·앱 하단바·연결 기기·알림·피드백·코딩 에이전트·계정·캐릭터(목록)·캐릭터 테마. 껍데기 안 wgpu 쪽: 캐릭터 한 명 고치기.

### 움직임 토큰 (`motion.rs`)

움직임의 길이·곡선은 아래 토큰에서만 가져온다. 스프링은 위 「실측」의 임계감쇠 꼴이고(`motion::spring`), 99.5% 에 닿으면(`spring_done`) 끝 값으로 내려 앉혀 반 픽셀이 떨지 않게 한다.

| 토큰 | 값 | 쓰는 곳 |
|---|---|---|
| `RESPONSE_PANE_SPLIT` | 스프링 0.19초 | 칸 나누기 |
| `RESPONSE_PANE` | 스프링 0.18초 | 칸 닫기·확대·되돌리기 |
| `RESPONSE_ROW` | 스프링 0.27초 | 사이드바 줄·배치도 칸·방 카드 높이(`Glide`). 빼기 실측 0.28 과 하나로 둔다 |
| `ROW_FADE_DELAY` · `ROW_FADE` | 130ms 뒤 60ms | 새 칸이 떠오름 |
| `RESPONSE_ENTER` · `RESPONSE_SETTLE` | 스프링 0.37·0.55초 | 새 버전 카드 상태 글자의 들어감·돌아옴 |
| `SLIDE` | 280ms 5제곱 ease-out | 사이드바 여닫기(「사이드바 움직임」) |
| `NOTIFY_FLASH` · `ACCOUNT_FLASH` | 1.8초 · 0.9초 선형 | 끝난 칸 테두리 번쩍 · 계정 칩 반짝 |
| `THEME_REVEAL` | 460ms 3제곱 ease-in-out | 테마 전환 — 새 화면이 누른 자리에서 번짐 |
| `STUDENT_ENTRANCE` | 1.35초 | 칸에 학생 배너가 걸어 들어옴 |

- 칸 움직임(`pane_motion.rs`)은 나누기·닫기 경로마다 부르지 않는다. 장면과 PTY 크기 맞추기가 자리 잡힌 칸 묶음을 볼 때마다
  지난 모양과 견주어, 칸이 늘기만 했으면 나누기, 줄기만 했으면 닫기, 확대 칸이 바뀌었으면 확대·되돌리기로 정한다.
  방·칸 묶음 넓이가 바뀌었거나(방 전환·창 크기·사이드바) 칸 수가 그대로인 변화(가르는 선 끌기)는 바로 선다.
- 칸은 지난 장면에 그린 자리에서 새 자리로 간다. 새로 보이는 칸은 기준 칸(나눈 칸·확대 칸)의 새 자리 → 옛 자리 사상으로 옮겨
  기준 칸의 옛 자리 안으로 자른 곳에서 시작한다 — 그래서 기준 칸의 먼 끝에서 밀려 들어오고, 칸끼리 겹치지 않는다.
  확대로 가려지는 칸은 같은 사상을 거꾸로 타고 밖으로 밀려 나간다. 닫힌 칸은 바로 빠지고 남은 칸이 메운다.
  카드보다 넓은 격자는 렌더가 원래 셀 단위로 자르므로(`cols_now = min(카드, PTY)`) 밀려 드는 칸의 글자는 카드와 함께 드러난다.
- 격자는 한 번만 맞춘다. 줄어드는 칸은 시작에서, 늘어나는 칸은 끝에서(`settle_pane_motion`). 움직이는 동안 PTY 크기는 옛 자리와
  새 자리 중 작은 쪽이다. 움직임은 첫 장면을 그린 때 시작한다 — 닫기·나누기 뒤 앱이 잠깐 멈춰도 끝난 셈 치지 않는다.
  장면이 1초 넘게 안 오면(가려진 창) 끝난 셈 치고 격자를 맞춘다.
- 사이드바: 방 높이와 칸은 `RESPONSE_ROW` 로 비키고 메운다. 새 칸은 자리가 거의 난 뒤(`ROW_FADE_DELAY`) 떠오른다.
- 그리기 게이트는 움직임이 도는 동안 장면을 넘긴다(`motion_running`) — `chrome_dirty` 를 안 세우는 가라앉음도 계단으로 안 보이게.
- 동작 줄이기(`motion::reduced()`, 2초마다 OS 값을 다시 읽는다): 칸·줄·사이드바 움직임이 바로 서고, 깜빡이 점은 켜진 채,
  칸 테두리 숨쉬기는 멈춘 진하기, 스피너 빛은 학생 색, 학생 배너는 처음부터 제자리, 완료·계정 반짝임과 테마 걷힘은 없다,
  커서 미끄러짐은 바로 선다(커서 길이 90ms 는 `kasa-gridview` 안에 있어 앱이 끄기만 한다).
  커서 깜빡임·복사 번쩍은 각자 설정을 따른다. 마크다운 노치 스크롤 관성은 손을 그대로 따르는 스크롤이라 둔다 —
  macOS 동작 줄이기도 스크롤 관성은 끄지 않는다.
- 깜빡이 점·배치도 칸의 숨(내 차례 1초·끝남 2초)·스피너 빛(2초)의 박자는 신호의 뜻(급함)이라 그리는 자리에 두고, 동작 줄이기만 여기서 따른다.

검증(2026-12-17, release, 60fps 창 녹화 → `fit.py` 곡선 맞춤):

| 움직임 | Rex | 우리 앱 |
|---|---|---|
| 칸 나누기 | 스프링 0.19초 | 0.195초 |
| 칸 닫기 | 0.18초 | 0.185초 |
| 확대 · 되돌리기 | 0.18초 | 0.185초 · 0.170초 |
| 사이드바 줄 넣기 | 0.27초, 새 줄 130ms 뒤 60ms | 0.270초, 새 줄 약 110ms 뒤 약 55ms |
| 사이드바 줄 빼기 | 0.28초, 60ms 흐림 | 0.290초, 약 55ms 흐림 |

- 리그는 `KASATERM_SOCKET_PATH` 를 걸고 `kasaterm-cli split right %0`·`close %N`, 확대는 `KASATERM_AUTOZOOMPROBE_MS`, 되돌리기는
  `KASATERM_AUTOCLICKS="native:@<탭 자리>;native:@<탭 자리>"`(GAP 150ms 두 번 누름)로 낸다.
- 소켓으로만 움직이면 `frame_pace` 가 사람 손이 없는 배경 그림으로 보고 30장으로 그린다(정책). 60장 곡선은 `KASATERM_AUTOKEYS`(⌘D·⌘W)나
  `native:` 누름처럼 사람 손 경로로 잰다. 한가한 리그는 예약이 몇 초 밀리므로 녹화를 넉넉히 잡는다.
- `KASATERM_REDUCE_MOTION=1` 이면 같은 조작이 한 장에 바뀐다.

---

### 문서 창과 메모리

- 일반 문서 창의 옵션 메뉴에서 **메모리 열기**를 누르면 볼트 창 하나를 연다. macOS의 보기 메뉴와 `⇧⌘M`, Windows의 문서 창 `Ctrl+Shift+M`에서도 같은 창을 연다.
- 메모리 창은 폴더 트리와 검색 결과를 본문 옆에 둔다. 검색 결과에 요약이 오면 파일명 아래 최대 두 줄을 표시한다. 제목이나 결과를 선택하면 로컬 파일을 열고, 문서에 남은 편집은 저장·취소·버리기 선택을 받는다.
- 기본 메모리 위치는 홈의 `내 드라이브/MEMORY` 또는 `memory-vault`다. 이 볼트만 루프백의 vaultvec와 등록된 기기 포워딩을 쓴다. 포트가 닿지 않으면 파일명 검색을 제공한다. 저장은 기존 로컬 편집 경로를 쓴다.

## 1. 색 — `theme.rs`

색은 **직접 쓰지 않는다.** 전부 `theme::` 함수를 거친다. 테마를 갈면 같이 따라가야 하기 때문이다.

`Palette` 한 벌이 화면 전체를 덮는다:

| 갈래 | 필드 |
|---|---|
| 바탕 | `bg` `fg` `surface` `surface_hover` `surface_active` |
| 선 | `border` |
| 글자 | `text` `text_dim` `text_mute` |
| 뜻 | `success` `danger` |
| 코드 | `syn_keyword` `syn_string` `syn_number` `syn_comment` `syn_function` `syn_type` |
| 터미널 | `ansi[16]` |

- 프리셋은 `THEME_PRESETS`(System·Light/Dark/Light/Catppuccin/Gruvbox/Tokyo Night/Sky/Amber CRT/나초네코),
  강조색은 `ACCENT_PRESETS`. 사용자 정의 테마는 `custom_*` 계열로 같은 `Palette` 를 채운다.
- **`Palette` 에 없는데 `theme::` 에는 있는 것들이 있다.** `panel_bg()` 는 `sidebar_bg`를 읽고,
  `accent()` 는 팔레트가 아니라 `ACCENT_PRESETS` 에서 따로 온다. 자리마다 배경이
  달라 고정 토큰을 못 쓰는 것들(판 위에 올라온 버튼의 채움 등)은 `base` 를 받아 계산한다.
  **함수가 있으면 함수를 써라** — 필드 목록에 없다고 새로 만들지 마라.
- 반투명이 필요하면 `theme::with_alpha(theme::border(), 140)` 처럼 **기존 색에 알파를 얹어라.**
  새 회색을 만들지 마라 — 라이트 테마에서 혼자 안 따라간다.
- 작업 창의 투명도는 창 지우기 색과 칸의 기본 바탕에만 적용한다. 글자·테두리·조작부와 프로그램이 직접 지정한 배경색은
  제 색을 쓴다. 겹치는 창과 칸 바탕은 알파를 한 번만 합성한다. 분리한 터미널 창에도 같은 설정을 적용한다. 문서·설정·미리보기
  창은 읽기 표면을 유지한다.
- 기본값 0%는 기존 불투명 표면으로 그린다. 흐림은 켰을 때만 OS 합성기에 맡긴다. 앱 렌더 루프에는 화면 전체 블러·화면 캡처·
  추가 렌더 패스를 두지 않는다. macOS의 손쉬운 사용에서 투명도 줄이기를 켜면 불투명 표면을 쓴다.
  macOS는 winit 0.30도 사용하는 WindowServer 사설 API를 동적으로 찾아 흐림 반경만 조절한다.
  AppKit 재질의 색조 없이 흐린 뒤가 보이게 하기 위해서다. 호출이 실패하면 흐림 반경을 0으로 되돌려 맑은 투명도를 유지한다.
  Windows는 시작 시 투명도가 0%보다 크면 DirectComposition 표면을 쓰고, 흐림은 지원되는 Windows 11에서 DWM의 Acrylic을 쓴다.
  Acrylic을 사용할 수 없으면 맑은 투명도로, DirectComposition을 사용할 수 없으면 불투명 표면으로 돌아간다.

## 2. 모양 — `theme.rs` 의 `Shape`

| 필드 | 뜻 |
|---|---|
| `radius_sm` `radius_md` | 모서리 두 단계 |
| `border_w` | 구조선 두께 |
| `shadow_offset` | 흐림 없는 그림자 거리(0 = 없음). 누르면 줄어드는 그 어긋남이 「물체」로 읽힌다 |
| `roundness` | 원·알약이 네모로 굽는 정도(1 = 정원, 0 = 정사각). **반지름과 별개다** — 6px 점과 200px 판이 같이 굽으면 안 된다 |
| `pixel_chrome` | 글자·아이콘을 도트 에셋으로. 중간값이 없어 별도 축이 아니라 여기 얹었다 |

프리셋 셋: `rounded`(6/10, 패널에 낮은 농도의 그림자) · `sharp`(2/3) · `pixel`(0/0, 선 2px, 그림자 3px, 도트).
둥근 채움·테두리는 한 GPU 인스턴스의 거리 함수로 그린다. 반경은 장치 픽셀의 0.5px, 선 두께는 0.25px 단위로 전달하고 1px 가장자리만 보간한다. 작은 사각형으로 모서리를 조립하지 않는다.
원·알약은 `circle_rect` / `pill_rect` 를 거쳐라. `radius_sm` 으로 원을 그리지 마라.

## 3. 치수

### 설정 화면 (정돈된 기준 — 새 화면은 이걸 따라라)

| 이름 | 값 | 자리 |
|---|---|---|
| `HEADER_H` | 60 | 페이지 이름이 앉는 머리 칸. 본문은 그 아래 14px 에서 시작 |
| `ROW_H` | 48 | 설명 길이에 따라 늘어나는 설정 행 |
| `CTL_H` | 32 | 조작 부품 높이(버튼·입력칸·스테퍼) |
| `CONTENT_MAX_W` | 800 | 읽기 열 상한 |
| 묶음 제목 | 위 30 · 아래 24 (합 54) | `section_title` 뒤에 `*y += 54.0` |
| 열 좌우 여백 | 24 (좁은 창 16) | 상단 탐색에서는 12 |

- 설정은 작업 방의 배치를 유지한 채 별도 OS 창 하나에서 연다. 기본 880×640, 최소 600×420이며 마지막 크기와 위치를 기억한다.
  작업 창의 설정 진입점은 열려 있는 창을 앞으로 가져온다. 설정 창에서는 ⌘,·⌘W(Windows는 Ctrl+Shift+,·Ctrl+Shift+W)와 입력 중이 아닐 때의 Esc로 닫는다.
- macOS는 투명 제목줄과 전체 크기 내용을 써서 신호등을 옆 목록 판 위에 놓는다. 제목줄에 32pt를 확보하고 아래에 「설정」 머리글과 높이 32px의 검색칸을 둔다.
  > 바뀜(2026-12-17): 맥은 AppKit 사이드바(검색 칸·쪽 목록)와 제목줄(뒤로·앞으로·쪽 이름)이 대신하고, wgpu 는 본문만 그린다 → B 절 「설정 창」. 아래 wgpu 옆 목록·검색 규칙은 Windows 와 `KASATERM_SETTINGS_APPKIT=0` 의 것이다.
  Windows는 OS 제목줄을 사용한다. 옆 목록은 검색칸 아래에서 창 하단 여백 12px까지 쓴다.
- 검색은 설정 페이지 이름·관련 낱말을 함께 찾는다. 검색 중 묶음 머리는 생략하고 결과 없음·지우기를 제공한다. Cmd/Ctrl+F로 진입하고 Enter로 첫 결과를 연다.
- 일반 텍스트 편집 중에는 하단에 편집 상태와 내용 너비의 32px 완료·취소 버튼을 둔다. 버튼은 폭이 부족하면 줄바꿈한다. 로그인·기기 연결 폼은 각자의 명시적인 제출 버튼을 사용한다.
  > 바뀜(2026-12-17): 맥 AppKit 폼 쪽의 글 칸은 시스템 IME 의 `NSTextField` 라 자체 한글 조합·완료·취소 줄 없이 Enter·칸 떠나기에서 저장한다 → B 절 「설정 창」. 아직 wgpu 인 쪽은 그대로다.
- 연결 기기는 내 기기 → 기기 추가 → 디스크의 순서다. 기기 행은 52px로 색 판·이름·상태·「편집」을 두고, 편집은 그 행 아래에 펼친다(→ B 절 「연결 기기」).
- 기기 추가(이름·주소)와 주소 바꾸기는 입력칸을 세로로 배치한 초안이며 저장 전에는 명부를 쓰지 않는다. 오류는 폼 안에 남기고 삭제는 확인창에서 대상 이름을 확인한 뒤 실행한다.
- 편집의 이름은 화면 표시 이름이다. 명령에서 쓰는 연결 이름은 기기를 더할 때 정한다. 검색과 연결 초안은 계정 동기화를 막지 않으며, 연결 저장 시 편집 전 항목과 대조해 다른 기기 항목을 덮지 않는다.
- 공통 버튼의 강조·위험 글자는 설정 바탕과 최소 4.5:1, 키보드 포커스 테두리는 최소 3:1로 보정한다. 표면·색 선택은 아래 OS 스타일 규칙을 따른다.
- 설정의 모든 칸은 같은 판(`settings_canvas`·`settings_nav`·`settings_body`·`settings_card`)을 쓴다. 2026-11-24부터 외형·날씨만 남색으로 기운 판을 써서,
  옆 목록을 오갈 때마다 탐색과 본문 바탕색이 함께 바뀌었다(2026-12-01 걷음).
- 설정 패널 폭이 600px 미만이면 탐색은 상단 3~4열로 재배치하고 짧은 메뉴 이름을 쓴다. 기기 폼 폭 420px 미만에서는 라벨 20px → 입력 32px → 간격 8px로 쌓아 라벨을 자르지 않는다.
- 32px 행·4px 간격과 묶음 제목 24px가 전부 들어가지 않으면 묶음 제목을 접고 작은 조작 26px 행·2px 간격으로 줄인다.
- 검색칸을 포함한 낮은 창에서 간격만 2px로 줄이면 모두 보이는 경우에는 그렇게 배치하며, 행 높이는 26px를 유지한다.
- 그래도 높이가 모자라면 탐색 목록만 독립 스크롤한다. 그리기와 클릭 영역을 같은 탐색 뷰포트로 잘라 본문과 겹치지 않게 한다.
- 일반 안내문은 테두리 없는 `plain_hint`를 공유한다. 10.5pt·줄높이 18px로 전체 문장을 감싸며 고정 높이·말줄임을 쓰지 않는다.
- 옆 목록은 Rex 설정의 차례를 따라 [앱 일반·연결 기기] [창과 칸·외형·작업 표시·(앱 하단바)] [터미널·코딩 에이전트·캐릭터·계정·알림·단축키] [피드백] 네 묶음이다.
  묶음 이름 머리 없이 묶음 사이 14px 틈으로만 가른다. 설정을 처음 열면 앱 일반이 뜬다(`SettingsCat::NAV` 첫 칸). 맥·Windows 가 같은 차례다(lite 는 외형 하나).
  > 바뀜(2026-12-17): 그 전에는 화면(외형·터미널·창과 칸), 에이전트(코딩 에이전트·캐릭터), 계정·기기(계정·연결 기기), 앱(앱 일반·알림·피드백) 차례에
  > 묶음마다 이름 머리를 달았고, 설정을 열면 외형이 먼저 떴다.
  화면은 Rex 의 Interface·Terminal 갈래처럼 세 쪽이다(2026-12-16) — 외형 한 쪽에 색·글자·커서·창·칸이 모두 쌓여 투어가 열두 쪽을 넘었고,
  찾던 줄까지 한참 내려가야 했다. **외형**은 색과 앱의 모습(테마·강조색·모서리·화면 글꼴과 배율·대비),
  **터미널**은 칸 안 글자와 입력(글자·합자·커서·텍스트 선택·키보드·터미널 권한·셸), **창과 칸**은 사이드바 자리·창 투명도·칸 모양·나누기와 초점·탭이다.
  옛 `Shell` 바로가기는 터미널 쪽을 연다.
  **외형**은 테마 → 강조색과 모서리 → 글꼴과 배율 → 접힌 「세부 색 고치기」 차례다(2026-12-25 「설정화면도 싹 한번 봐줘야돼 외형쪽 정리해야돼」). 테마 카드는 지금 쓰는 밝기 것만 늘어놓고
  다른 밝기의 테마는 시스템을 따를 때만 그 아래 카드로 고른다. 그 전에는 테마 두 줄·날씨·앱 하단바·색 열아홉 칸·기기 아이콘이 한 쪽에 있어, 자주 쓰는 글꼴과 배율이 맨 끝에 있었다.
  **작업 표시**(`SettingsCat::Weather`)는 비 · 프로세스바 · 끔과 세기만 먼저 보이고 나머지는 「자세히 맞추기」 뒤에 있다. 같은 것을 켜는 줄이 셋(작업 중 표시·날씨 켜기·날씨 표현)이던 것을 하나로 줄였다.
  **앱 하단바**는 하단바가 있는 배치에서만 선다(`SettingsCat::nav`). 본창의 세로 사이드바에는 그 줄이 없어, 높이를 바꿔도 아무 일이 없는 쪽이었다. 그 배치의 사용량은 「창과 칸 · 사이드바 메뉴」에서
  고른다. 기기 아이콘은 「연결 기기」로 옮겼다. 예시 화면은 없다 — 설정이 제 창으로 나온 뒤로는
  뒤에 선 작업 창이 고르는 대로 바로 바뀌어 그것이 미리보기다(2026-12-23, 그 전에는 맨 위에 셸을 여닫는 칸이 있었다).
  색 견본 또는 색 고르기로 강조색 편집을 연다. 데스크톱의 세부 색에서는 화면·pane·ANSI 색을 각각 바꿀 수 있다.
  폰은 외형이 화면을 다 덮으므로 맨 위에 미리보기를 두고, 연결된 데스크톱에서 시험용 pane을 열어 명령을 보낸다. 높이가 충분하면 고정하고
  작으면 함께 스크롤한다. 넓은 데스크톱에서는 내용 열을 최대 1120 논리 px로 넓힌다.
  「창과 칸」 쪽 「창 바탕」은 불투명과 유리 둘이다. 유리를 고르면 「테마 색으로 물들이기」와 「칸도 비치게」(0~80%, 처음 0)가 나오고, 칸이 비치면 「다른 앱을 쓸 때는 칸을 불투명하게」가 선다.
- 「창과 칸」 쪽은 맨 위 「사이드바」(위치 왼쪽·오른쪽·위에 탭으로), 「움직임과 트랙패드」(`animation_style` 빠르게·부드럽게(길이 1.7배)·끔 — 끔은
  자리를 옮기는 움직임만 멈추고 도는 표시는 OS 동작 줄이기를 따른다, 핀치 글자 크기 0.1 계단), 창 바탕, 그 아래 「칸 모양」(밀도·가로/세로 여백·칸 머리·초점 표시·흐리기), 「나누기와 초점」(칸 자동 배치·마우스 초점·
  마지막 탭·닫은 칸 다시 열 수 있는 시간), 「탭」(아이콘 색·줄 채우기), 「떠 있는 창」(접은 알약이 설 구석 `floating_corner`) 카드다. 앱 안 알림이 뜨는 자리 여섯 곳은 「알림」에 있다(`notice_position`, 맥만).
  「편안」은 기존 6×0px, 「촘촘」은 2×0px다. 두 축은 0~32 논리 px로 직접 조절한다.
  PTY 크기, 셀·커서 렌더, 이미지·문서 배치, 입력 좌표와 별도 터미널 창은 같은 여백을 사용한다.
- 「마우스를 올릴 때」는 34px 머리 자리를 유지해 호버가 PTY 행 수를 바꾸지 않게 한다.
  「숨김」은 일반 단일 탭의 머리와 손잡이를 숨긴다. 여러 탭과 웹·문서·이미지의 조작은 머리에 둔다.
  기본 「칸을 나눴을 때」는 나뉘지 않은 칸에 점 세 개 손잡이만 두고, 둘 이상으로 나뉜 방에서는 칸마다 머리를 세운다(아래 「칸 머리 탭 띠」). 2026-12-27 까지는
  이름이 「점 세 개」라, 나뉜 방에서 골라도 점은 안 보이고 「항상」과 똑같았다.
  칸마다 직접 고른 머리 설정도 우선한다. 지금 칸의 정지 테두리는 자동(학생 칸은 학생 색, 그 밖은 강조색), 강조색, ANSI 팔레트, 터미널 글자색과 농도를 고를 수 있다.
  초점 없는 칸의 흐림은 글리프·링크 밑줄에 적용한다. 작업 진행과 주의 신호는 각자의 색과 동작을 쓴다.
- 초점 추적은 본창의 보이는 칸에서만 작동하며 버튼을 누르는 동안, 확인창·메뉴·설정이 입력을 받을 때, 글자 조합 중에는 멈춘다.
  마지막 탭에서 「방 남기기」는 같은 방에 새 셸을 둔다. 「방 닫기」는 다른 사용자 방으로 이동하고, 마지막 사용자 방에는 새 셸을 둔다.
  다시 열 수 있는 시간은 닫는 순간 정한다. 그동안 단축키로 되살릴 수 있고, 살아 있는 PTY는 그 시각까지 유지한다.
  0초는 일반 닫기의 단축키 복원을 끈다.
- 탭 줄 채우기는 상단 방 탭과 칸 안 탭이 남는 폭을 나눠 쓴다. 탭 도형과 클릭 영역은 함께 넓어지고, 창 단추·넘친 탭 단추·새 탭 자리는 미리 뺀다.
  아래·오른쪽 탭 줄과 자동 숨김에는 창 조작부, 드래그, 키보드 탐색, 좁은 폭의 규칙이 함께 필요하다.
  칸 안 탭은 탭마다 그 탭의 캐릭터 얼굴·하네스 로고·프로그램 아이콘을 단다(아래 「칸 머리 탭 띠」). 「탭에 보일 아이콘」(`tab_icons` 0~5, 기본 1)이 0 이면 탭이 이름만 남고, 위에 선 방 탭은
  그 방 칸들의 표를 배치 차례대로 이만큼까지 세운다(이름 56 은 남기고 들어가는 만큼, `App::room_tab_marks`). 칸 안 탭은 늘 하나까지다. 「탭 아이콘에 색
  사용」(`tab_icons_color`: 항상·초점 칸만·지금 탭만·안 씀, 예전 켬·끔도 읽는다)은 아이콘의 색만 고른다.
- 터미널 쪽 「글자」 카드의 고급 터미널 글꼴에 「합자」를 둔다. `terminal_ligatures`의 기본값은 꺼짐이다.
  JetBrains Mono·Fira Code에서 연산자 모양을 이어 보고 싶을 때 켤 수 있다. 기존 설정의 글자 모양과 큰 출력의
  프레임 비용은 기본값에서 유지한다. 합자는 고정된 셀 폭 안에서만 그린다. 커서·선택 경계·색과 스타일 변화에서 끊는다.
- 메뉴마다 고유한 아이콘을 쓴다. 외형은 우산, 날씨는 파문 위의 빗방울, 계정은 신분증이다.
  데스크톱과 폰은 `mobile/assets/icons/settings/`의 SVG를 함께 쓴다.
- 데스크톱 옆 목록의 아이콘은 메뉴마다 색이 다른 판(22px, 모서리 `radius_sm`) 위에 흰 그림(14px)으로 앉는다 — 이름을 읽기 전에
  자리를 찾는다. 색은 지금 팔레트의 ANSI 색에서 온다(`theme::settings_tile`): 외형 파랑·자주 사이, 코딩 에이전트 빨강·노랑 사이(주황),
  터미널 초록, 창과 칸 청록, 캐릭터 빨강·자주 사이(분홍), 계정 파랑, 연결 기기 자주, 알림 노랑, 피드백 빨강, 앱 일반 회색. 흰 그림과 3:1 이 안 되면 판만 어둡게 보정한다.
  고른 줄은 무채색 판(`surface_active`)과 굵은 글자로만 가른다 — 강조색 테를 두르면 색 판 옆에서 두 색이 다퉜다.
- 옆 목록은 본문 바탕 위에 뜬 판이다(안쪽 6px, 모서리 `radius_md`×1.2, `border` 35% 테). 경계선 한 줄로 가르던 때보다 묶음 카드와 같은 말로 읽힌다.
- 「계정」은 Apple·Google·GitHub 로그인만 잇는다(2026-12-25 「로그인만 되게 하고 다른 기능 다 빼고」). 로그인 전에는 줄마다 「로그인」, 로그인 뒤에는 이어진 줄에 메일·아이디와 초록 체크, 아니면 「연결」이다.
  닉네임·사진·아이디·비밀번호를 바꾸는 곳은 폰이다. 아이디로만 쓰던 계정은 처음 보는 로그인에서 「기존 계정에 연결」로 비밀번호를 한 번 확인해 잇는다. 그 밖에 그 계정이 하는 「기기끼리 맞추기」(묶음마다 스위치, [계정 설정 동기화](account-settings-sync.md))를 둔다. 비밀번호·북마크·탭 동기화는 카사브라우저 설정 「동기화」에 있다 — 비밀 승인·로그인 동기화·북마크·탭·일 권한이 한 페이지에 길게 쌓여 무엇을 하는 곳인지 헷갈렸다(2026-11-18). Claude·Codex 로그인·한도 자동 전환·계정 차례는 「코딩 에이전트」에 있다 — 한 페이지에 섞여 있어 KASA 계정과 헷갈렸다(2026-11-16). 그 아래는 기본 에이전트·소환할 때 섞어 부르기(설명 붙은 토글)·권한 기본값·에이전트 상태줄이다. 모델·생각 깊이·추가 인자·협업 연결 넣기 칸은 걷었다(모델은 학생별 고르기와 Claude 자체 설정을 따른다). 맨 아래 「재시작 때 다시 켤 프로그램」은 규칙 다섯(SSH 접속·편집기·로그 따라보기·개발 서버·스스로 알리는 프로그램)의 설명 붙은 토글이고 기본은 모두 꺼짐이다. 설명 끝에 지금의 폴더 제한·뺄 플래그를 잇는다(값은 `settings.json`, [program-resume.md](program-resume.md)).
- 터미널 쪽 「터미널 권한」에는 클립보드 읽기(OSC 52)와 다른 앱을 여는 링크를 둔다. 둘 다 기본값은 「묻기」다.
  클립보드를 읽을 수 있는 곳은 초점 있는 칸이다. 묻기·거절도 빈 OSC 52 답을 즉시 보낸다. 묻기에서 허용하면 같은 PTY의
  15초 안 첫 재시도에만 응답한다. OSC 52 쓰기·일반 붙여넣기와 웹·파일 링크는 기존 길을 따른다. PTY를 별도 프로세스가 보관하는 실험 모드에서는 읽기 질의에 빈 답을 보낸다.
  외부 앱을 여는 링크는 실제 주소를 시트에 보여 주고, 「이 종류는 항상 열기」는 스킴을 기억한다. 「목록 지우기」로 기억을 걷는다.
- 차례를 바꾸는 목록(하단바 항목·계정 줄)은 28px 위·아래 화살표(`move_button`)를 쓴다. 끝에 닿은 쪽은 흐리게만 그리고 누를 수 없다.
  옆 목록 묶음은 둘째 묶음부터 위에 14px 틈을 둔다. 묶음 안은 자주 여는 것이 위다. 시작 자리는 `NAV_GROUPS` 한 곳이다.
  > 바뀜(2026-12-17): 묶음 머리(24px, 둘째부터 위 12px, 글자는 제 첫 행 20px 위)를 걷었다 → 위 옆 목록 차례 줄.
- 칩·카드 묶음 위 이름(`row_label`)은 위 10·글 20 — 바로 위 행 밑줄에 글자를 붙이지 않는다.
- 페이지 안 묶음 머리는 전부 `section_title`(12 굵게 `text`)이다. 사설 머리를 따로 만들지 않는다.
- 묶음 머리 아래 행은 한 장의 **묶음 카드**에 올린다(`settings_card`, 모서리 `radius_md`×1.2). 카드는 글자 열보다 12px(상단 탐색 8px)
  바깥으로 나가 행 글자와 머리 글자가 한 세로선에 서고, 위아래는 첫 행 윗변·끝 행 밑변에 맞춘다(행 안 여백이 카드 안쪽이 된다 —
  6px 를 더 두니 바로 뒤에 붙는 단추를 카드가 덮었다). 행 밑줄은 카드 안 행 사이에만 긋는다.
  머리 없이 시작하는 행(앱 일반의 판 줄, 외형의 모서리 형태)도 한 장에 올린다.
  행이 하나도 없는 묶음(미리보기·견본·칩만 있는 곳)은 카드를 그리지 않는다. 카드 크기는 행을 다 그려야 알아서
  `reserve_chrome` 으로 자리만 먼저 잡고 닫을 때 채운다 — 중간에 끼워 넣으면 클립·아이콘 워터마크가 어긋난다.
  2026-09-10 「카드 다 제거하고 플랫하게」로 걷었던 것을 Rex 설정과 나란히 본 뒤(2026-12-15 「설정색이나 그런거 비슷하게 가져오자」) 되살렸다.
- 고를 것이 열 개를 넘는 목록(글꼴·팔레트 슬롯)은 칩을 깔지 말고 선택 상자(`dropdown_row`)로 한 줄에 둔다.
- 「앱 일반」에는 업데이트·앱 시작·앱 아이콘·언어·파일·편집 설정을 둔다. 셸·키보드·터미널 권한은 터미널 쪽으로 옮겼다(2026-12-16).
- 「앱 일반」 맨 위 카드는 두 줄이다. 첫 줄은 업데이트 줄(아래 「새 버전」 — 앱 아이콘과 그 동그라미, 지금 상태·버전·마지막 확인, 「지금 확인」 등 그 단계의
  단추)이고, 둘째 줄은 「업데이트 자동 받기」 토글(`toggle_row_hint`)이다. 토글은 **기본 켬**이다 — 사람이 끈 기기(`automatic_update_on_quit:false`)만
  끈다. 설명 한 줄이 켜면 하는 일(10분마다 확인해 스스로 받고, 맥은 5분 동안 안 쓰면 다시 켠다)을 말한다. 누르면
  `automatic_update_on_quit`를 쓰고 `update_channel`을 지운다. 켜기는 다음 앱 실행부터, 끄기는 현재 실행의 자동 받기·다시 켜기도 바로 멈춘다.
  > 바뀜(2026-12-17, 둘째): 첫 줄은 「kasaterm 버전 · 업데이트 확인」 버전 줄이었고 토글은 값이 없으면 꺼짐이었다. 다른 터미널(Rex 1.0.1) 설정
  > General 의 Software Update 카드처럼 바꾸고 기본을 켬으로 돌렸다(사용자 결정).
  > 바뀜(2026-12-17): 그 전에는 「업데이트 채널(안정 버전 | 미리보기)」 줄이 있고 자동 받기는 미리보기에서만 켤 수 있었으며, 카사런처가 채널을 정하면 현재 채널만 보였다.
  > 자동 줄의 버전이 preview 와 정식에 같은 파일로 나가면서 채널이 가르는 것이 확인 주기와 자동 받기뿐이 되어 토글 하나로 합쳤다.
- 「앱 시작」은 「로그인할 때 열기」와 「켤 때 창 띄우기」를 둔다. 로그인 항목은 macOS 13 이상 서명 앱과 Windows 설치 버전에서 제어하며, 개발 빌드에는 그 조건을 표시한다.
  창 띄우기는 기본으로 켠다. 끄면 창을 숨긴 채 작업 환경을 시작하며, 앱 아이콘에서 창을 다시 연다.
- 「앱 아이콘」은 원본과 같은 구도로 따로 그린 그림 타일을 쓴다(2026-12-17 바뀜 — 전에는 원본에 색 필터를 씌웠다): 기본·어두운·밤·비·비 오는 밤·눈·벚꽃·노을·우비·겨울옷·여름·후드티·잠옷·단색·강조색. 그림은 `assets/AppIcon-variants/` 의 512px JPEG, 모양은 원본 아이콘의 알파를 쓴다. 강조색 타일은 한 가지 파랑으로 칠을 나눠 그린 그림을 강조색 색상으로 돌린다(밝기는 그대로, 채도는 강조색만큼). 새 그림도 원본과 같은 구도·둥근 네모 크기로 그려야 알파가 맞는다. 선택은 실행 중 아이콘에 바로 반영한다.
  macOS에서는 Dock과 메뉴 막대·Dock만·메뉴 막대만을 고를 수 있다. 카사런처가 실행 중이면 런처가 메뉴 막대 아이콘을 대신한다.
- 터미널 쪽 「커서」는 모양 견본과 실제 깜빡임 미리보기를 함께 둔다. 깜빡임은 끔·느리게(800ms)·보통(530ms)·빠르게(300ms)·직접 지정(100–3000ms)이다. 간격은 켜짐과 꺼짐 각각의 길이다. 선 굵기는 블록 외의 모양에 적용한다. 모서리 둥글게와 짧은 좌우 이동 애니메이션을 켤 수 있다. 「고른 커서 모양 항상 쓰기」가 켜진 기본값에서는 설정한 모양을 쓴다. 끄면 프로그램의 DECSCUSR 모양을 따르고, 요청이 없거나 프로그램이 기본값으로 되돌리면 설정에서 고른 모양을 쓴다.
- 커서 아래 「텍스트 선택」에서 글자색과 바탕색을 각각 팔레트 기본이나 직접 고른 색으로 설정한다. 기본색은 보는 쪽의 터미널 글자색과 팔레트의 활성 표면색이다. 선택 띠는 글자 아래에 그리며 각 행의 모서리를 둥글게 설정할 수 있다. 선택을 마치면 기본으로 복사한다. 자동 복사를 꺼도 복사 단축키를 쓸 수 있다. 「복사할 때 반짝이기」를 켜면 복사한 터미널 선택을 짧게 밝힌다.
- macOS 「터미널 → 키보드」에서 왼쪽·오른쪽 Option을 각각 또는 둘 다 Alt(Meta)로 보낼 수 있다. 기본은 안 함이다. 지정한 Option과 문자 키를 누르면 ESC 뒤에 해당 문자를 보내며, 한글 입력 중에는 문자 키의 영문 대응을 쓴다. Option 화살표·단어 삭제·줄바꿈 같은 기존 편집 키와 한글 조합은 평소 동작을 유지한다.
- 터미널 쪽 「글자」 카드의 터미널 글꼴·크기 줄 아래에 터미널 바탕·글자색의 견본 두 줄(헷갈리는 `0O 1lI`와 한글)을 터미널 격자 글꼴로 그린다.
  위 미리보기는 셸을 열어야 글자가 보여, 글꼴을 고르는 자리에서 바로 비교하게 했다. 견본 크기는 11~18px로 묶는다.
- 견본 다음에 줄 높이(%), 글자 간격(px)을 둔다. 견본은 터미널과 같은 셀 치수로 그린다. 줄 높이 100%와 글자 간격 0px는
  글꼴의 기본 격자다. 변경한 격자 치수는 PTY 크기, 거울의 배율과 좌표, 인라인 그림, IME 조합과 마우스 셀 판정에 함께 쓴다.
- 「고급 터미널 글꼴」 펼침에 설치 글꼴의 스타일, 가변 글꼴 굵기, 굵게·기울임 표시, 밝은 ANSI 색, 합성 스타일,
  순서대로 찾는 대체 글꼴을 둔다. 대체 글꼴은 각 행에서 올리거나 내리거나 뺀다.
- 「세부 색 · 기본색과 ANSI」에서 테마의 확장 ANSI를 사용하거나 앱이 지정한 RGB·확장 전경색을 테마에 맞출 수 있다.
  커스텀 테마의 `ansi` 배열은 16–255도 받는다. 테마에 없는 번호는 xterm 색을 쓰고, 전경 강제 옵션은 매핑 뒤 최소 대비를 적용한다.
- 「캐릭터」 페이지에서 캐릭터가 부를 이름을 설정한다. 빈칸이면 테마 기본 호칭을 사용하고, 말투는 새로 시작하는 에이전트에 적용된다. 앱이 영어면 기본 캐릭터는 영어 말투(`crates/kasa-characters/personas.en.json`)로 뜨고 기본 호칭은 쓰지 않는다. 사람이 고친 말투와 가져온 테마의 말투는 쓴 그대로다. 테마는 현재 이름과 「테마 관리」 단추를 표시하고, 테마 고르기는 「캐릭터 테마」 페이지 카드에서 한다(첫 실행 화면은 칩).

### 결과 파일 접근

- PC Info와 모바일 허브에 별도 공유폴더 목록을 두지 않는다. 설정의 공유폴더 관리도 제거한다.
- 결과물은 작업한 프로젝트·출력 폴더에 저장하고 대화에 파일 링크를 남긴다. 사진은 인라인 표시 블록으로 보여 준다. 공유폴더에 복사하는 절차를 기본 지침으로 요구하지 않는다.
- 기존 파일과 기기 간 전송 저장소는 유지한다. 폴더 목록을 사용자 기본 동선으로 되살리지 않는다.

### 그림·영상 미리보기 창 (`preview_frame.rs`)

- 그림·PDF·음성·영상 크게 보기는 한 틀(`preview_frame/sheet.rs`)이다: 뒤를 `bg` 170 알파로 덮고, 판 모서리 12px(채우면 8px)·`edge_on` 70 알파 테, 위 44px 머리(이름 13 굵게 · 창 채우기 `maximize`/`minimize` · 닫기 `x`), 가운데 거의 검정 무대, 아래 56px 조작 줄. 무대는 그 비율대로 앱 창 85% 안에 맞춰 열되 그림은 화면에 올린 픽셀 크기(레티나는 둘이 한 점)보다 키우지 않고, 폭은 최소 480px. 무대를 350ms 안에 두 번 누르거나 F면 창 채우기, 판 둘레 8px 밖을 누르면 닫기, Esc 닫기. 초점 테는 Tab 을 쓴 뒤에만 그리고 그때만 Enter·Space 가 초점 단추를 누른다. 작은 창에서는 가용 영역에 맞춘다.
- 제목줄의 빈 곳을 끌어 이동하고, 테두리·모서리를 끌어 크기를 조절한다. 닫기와 조작 단추는 이동 영역에서 제외한다. 모서리에 크기 조절 표시를 둔다.
- 이동·크기 조절은 앱 안에 머물며, 부모 창이 작아지면 위치와 크기를 다시 맞춘다. 끄는 동안 Esc나 포커스 상실로 취소하면 시작 위치로 돌아간다.
- 그림의 줌·팬과 영상의 플레이어·음량은 유지한다. 그림 본문에서 끄는 것은 이미지 팬이며, 휠·핀치는 그림 영역 안에서 확대·축소한다.
- 미리보기가 열린 동안 키·IME·클릭은 뒤 터미널에 전달하지 않는다.

### 화면 칸 (`screen_stream/pane.rs`)

- 다른 기기 화면을 연 칸의 앞 탭으로 둔다(웹 칸과 같다). 탭 제목은 `화면 · <기기 이름>`, 아이콘은 `monitor`.
- 장은 칸 본문 안에 비율을 지켜 가운데 그린다(남는 자리는 칸 바탕). 장이 오기 전·끊긴 뒤에는 본문 가운데에 13px
  `text_mute` 상태 글(붙는 중·받는 중·권한 없음·끊김 까닭) 한 줄.
- 장이 흐르면 본문 오른쪽 위 6px 안쪽에 `새 장 fps · 화면→풀림 지연 · 직통|중계` 를 11px 흰 글자, 검정 150 알파·모서리 4px 바탕으로 얹고,
  그 왼쪽 6px 에 같은 높이(20px)의 「조작」 단추를 둔다. 켜면 「조작 중」, 바탕은 강조색이고 장 둘레에 강조색 2px 테를 두른다.
- 그 기기가 소리를 보내는 판이면 오른쪽 위 알약 줄의 맨 왼쪽(배율 알약, 없으면 「키」·「조작」 왼쪽 6px)에 같은 모양의 「소리」 알약.
  누르면 「소리 끔」(글자 흰 150 알파)으로 바뀌어 이쪽 틀기를 멈추고 그 기기에도 그만 보내라고 알린다. 끈 기기는 앱이 떠 있는 동안 기억한다.
  소리를 받는 동안 그 기기 스피커는 꺼지고(소리는 이쪽에서만 난다) 「소리 끔」·칸 닫기·그 기기 앱 끄기로 되켜진다.
- 조작 중에 조합 중인 한글은 장 왼쪽 아래 6px 안쪽에 13px 흰 글자·검정 150 알파 바탕·밑줄로, 조작을 못 넣는 까닭은 본문 아래 가운데에 11px 로 띄운다.
- 화면 탭이 앞이면 키·붙여넣기는 조작 중일 때만 그 기기로 가고, 아니면 어디에도 보내지 않는다(같은 칸 다른 탭 셸로 새지 않게).
- 기기 화면은 화면 칸으로만 연다(웹 칸 없음). 못 붙으면(그 기기가 이전 버전·카사넷 직통이 아님) 칸 가운데 상태 글에 까닭을 띄우고,
  보이는 동안 연결이 닫히면 3초 뒤 다시 붙는다.
- ⋮ 메뉴 「별도 창으로」가 화면 탭을 별도 OS 창으로 꺼낸다(연결은 이어진다). 창 머리는 별도 터미널 창과 같다 — 높이 36px(맥)·30px,
  왼쪽 6px 에 12px `text_mute` 「화면 · <기기>」, 오른쪽 6px 에 26px `undo-2` 「칸으로」 단추(누르면 지금 칸의 탭으로 되돌린다).
  본문은 머리 아래 6px 안쪽에 칸과 같은 그림. 창을 닫거나 ⌘W(윈도우 Ctrl+Shift+W)면 보기를 닫는다.

### 인라인 음성·영상

- 음성·영상은 `mediaopen --block FILE`의 `[[km:…]]` 표시 블록을 본문에 그대로 넣는다. 음성은 4행, 영상은 12행을 예약한다. 결과물의 파일 링크는 블록 밖에 남긴다. 등록 캐시는 원본 이동에 영향을 받지 않도록 파일 내용을 **만든 날부터 30일** 보관한다(결과 그림도 같다, `docs/inline-media.md` 「보관」).
- 카드 모양(`inline_media/card.rs`, 2026-12-21 「첨부」형으로 바꿈): 최대 560px 폭, `surface` 바탕·모서리 10px·`edge_on` 60 알파 1px 테. 영상·PDF·웹은 위에 안쪽 6px·모서리 6px 무대를 두고 포스터를 비율대로 앉힌다(영상 무대는 거의 검정, PDF·웹은 `surface`·`bg` 반반). 멈춘 영상 무대 가운데 검정 140 알파 46px 재생 원, 오른쪽 아래 8px 안쪽에 길이(PDF 는 쪽 수) 알약 — 검정 150 알파·모서리 5px·11px 굵은 흰 글. 아래 52px 이름 줄: 음성·영상은 왼쪽 10px 에 강조색 36px 둥근 재생 단추(`play-fill`·`pause-fill`), PDF·웹·파일은 28px 종류 아이콘 칸(`surface_hover`·모서리 7px, PDF·웹은 누르면 연다). 그 오른쪽에 이름 13 굵게·둘째 줄 11 흐림. 화면에 보인 카드 부분만 클릭할 수 있고 4px 초과 드래그는 텍스트 선택에 남긴다. 대화 보기에서는 카드와 클릭 영역이 스크롤바용 마지막 한 칸 앞에서 끝난다.
- 가린 카드(`card_eye`)는 44px 머리 띠 하나 — 같은 바탕·테에 28px 종류 아이콘 칸(그림 `image`·영상 `film`·음성 `audio-lines`·PDF `file-text`·웹 `globe`), 이름 13 굵게와 「영상 · 0:12」 같은 둘째 줄 11 흐림, 오른쪽 끝 눈 단추. 보이는 카드의 눈 단추는 그림·포스터 위면 검정 115 알파 동그란 유리 단추(흰 16px 아이콘), 포스터 없는 낮은 카드면 이름 줄 오른쪽 끝의 테 없는 아이콘 단추다.
- 카드 아래 줄 오른쪽에 32px 아이콘 단추 — 끝에서부터 저장(`download`)·크게 보기(`maximize`)·소리(`volume-2`·`volume-x`).
  사이 8px, 이름 줄이 72px 아래로 줄면 크게 보기·저장 순서로 빼고 소리 단추를 우선 남긴다. 저장하는 동안 저장 단추는 흐리고 길이 뒤에 「저장하는 중…」.
- PC 카드의 소리 아이콘에 마우스를 올리면 그 왼쪽으로 최대 160px의 볼륨 막대와 0~100%가 펼쳐진다. 평소에는 아이콘만 보인다.
  펼친 동안 이름 영역을 줄이고, 막대·아이콘 사이로 이동하거나 드래그하는 동안 유지한다. 영역을 벗어나면 접는다.
  재생 전에도 조절할 수 있고 아이콘 클릭은 음소거다. 막대 조작은 재생·탐색·텍스트 선택을 시작하지 않는다.
  음량·음소거는 카드·큰 미리보기 사이에 공유하고 다시 켜도 유지한다. 음소거를 풀면 마지막 0 초과 음량으로 돌아간다.
- 카드(재생 단추나 몸통)를 누르면 **그 카드 안에서** 재생한다. 영상은 무대에 프레임을, 무대 아랫변 12px 위 좌우 10px 안쪽에 탐색 막대(3px,
  흰 90 알파 바탕·`accent` 진행, 누름 높이 15, 가리키면 흰 10px 손잡이)를 그리고 둘째 줄은 「0:03 / 0:08」(준비 중·재생 완료·실패를 뒤에). 음성 막대는 카드 아랫변 9px 위 이름 폭만큼, `border` 바탕. 다시 누르면 일시정지,
  막대를 누르거나 끌면 그 자리로. 카드 재생은 한 번에 하나 — 다른 카드를 누르면 앞의 것은 거둔다. 키는 터미널로 가고 카드는 키를
  받지 않는다. 영상은 카드가 화면을 벗어나거나 창이 초점을 잃으면 멈추고, 음성은 계속 들린다. 방을 바꾸거나 창을 닫으면 거둔다.
- 크게 보기는 아래 미리보기를 연다. 카드에서 돌던 재생이면 받은 구간·위치·소리를 그대로 옮겨 이어 틀고, 닫으면 카드로 돌려준다.
- 저장은 원본 파일 전체를 다운로드 폴더(`~/Downloads`, 같은 이름이 있으면 「 (1)」)에 받고 Finder 에서 그 파일을 보여 준 뒤
  「다운로드 폴더에 저장했어요」 알림. 다른 기기 카드는 그 기기의 인증된 구간 API 로 받는다. 받은 내용이 등록 sha256 과 다르면 파일을 남기지 않는다.
- 크게 보기(`media_preview/sheet.rs`, 2026-12-21 바꿈): 예전 창은 앱의 1/4 로 열려 영상이 절반 남짓만 차지하고 그 위를 글 단추·볼륨 줄이 덮었으며, 영상을 눌러도 안 멈추고 바깥을 눌러도 안 닫히고 닫기 단추에 늘 초점 테가 있어 Enter 가 닫기였다.
  영상은 그 비율로 앱 창의 85% 안에 맞춰 열고(폭 최소 480px), 음성은 560×220px. 뒤는 `bg` 170 알파로 덮고 창은 모서리 12px(채우면 8px).
  위 44px 머리: 이름 13 굵게, 오른쪽에 창 채우기(`maximize`·`minimize`, 「창 채우기 (F)」)·닫기(`x`). 가운데 거의 검정 무대에 프레임·포스터를 비율대로, 음성은 강조색 큰 원에 `audio-lines`.
  멈춰 있으면 무대 가운데 64px 재생 원. 실패면 까닭과 「다시 시도」, 버퍼링이면 알약.
  아래 56px 한 줄: 강조색 36px 재생 단추 · 지금 시각 · 탐색 막대(가리키면 손잡이와 그 자리 시각) · 전체 길이 · 소리 단추 · 72px 볼륨 막대.
  영상을 누르면 재생·일시정지, 350ms 안에 두 번 누르면(또는 F) 창 채우기 — 채운 동안은 이동·크기 조절이 없고 풀면 앞 자리로 돌아간다. 창 둘레 8px 밖을 누르면 닫는다.
  Space 재생/정지, 좌우 5초, 위아래 볼륨 5%, Esc 닫기. 초점 테는 Tab 을 쓴 뒤에만 그리고 그때만 Enter 가 초점 단추를 누른다.
- 본문을 그리는 것만으로 재생하거나 별도 앱·탭을 열지 않는다. 카드를 누르면 플레이어를 열고 필요한 구간부터 스트리밍한다. 전체 파일을 다 받는 진행률 대신 초기 준비·재생 중 버퍼링과 실패·다시 시도를 표시한다. 닫기·방 전환·창 종료 때 디코더와 구간 요청을 함께 끊는다. 미러는 원본 기기의 인증된 구간 API를 루프백 Range 창구로 연결한다. 원본은 등록 내용 검증을 파일 정체별로 재사용하며, 클라이언트가 새 전체 사본을 만들지 않는다. 파일은 최대 1GiB, 스트리밍 조각은 512KiB이며 기존 일반 파일 링크의 32MiB 제한과 독립이다.
- 폰 대화도 같은 블록을 카드로 표시한다. 카드는 폭에 맞추고 터치 영역은 최소 44px다. 플레이어는 실제 네이티브 미디어 재생을 사용하며 나가거나 앱이 배경으로 가면 멈춘다. 복귀할 때 연결이 사라졌으면 같은 원본·위치로 다시 열며, 재생 중·일시정지·끝 상태를 보존한다. 위치 복구 중 시계는 저장한 위치를 보이고 준비 표시와 함께 조작을 잠시 막는다. 지원하지 않는 코덱·끊긴 기기는 오류와 재시도를 보인다.
- 폰 카드 바탕은 말풍선 위 `text` 6%, 모서리 12px다. 영상 포스터는 비율 9:16~2.4:1·높이 최대 360px, 가운데 검정 55%의 재생 원 56px(아이콘 32px), 아래 파일명·길이 행은 최소 52px다. 음성은 68px 한 줄에 강조 재생 원 44px(아이콘 26px), 간격 12px, 이름 15pt·보조 13pt를 둔다. 카드를 누르면 전체 받기 단계 없이 플레이어를 열고 필요한 구간을 요청한다.
- 폰 저장 단추(`download` 20, 누름 44, `onSurfaceVariant`)는 PC 카드의 저장 자리를 따른다 — 영상·PDF 카드는 아래 파일명 줄 오른쪽 끝(안쪽 4px, 그 줄 세로 가운데), 음성·파일 카드는 오른쪽 위 눈 단추 왼쪽 4px(카드 세로 가운데)다. 이름은 단추(음성은 단추와 눈) 앞에서 줄인다. 웹 카드는 저장할 파일이 없어 단추가 없다. 단추는 카드 몸통의 누름·VoiceOver 묶음 밖 층에 둔다. 받는 동안 단추는 받은 비율의 고리(20, 굵기 2.5)가 되고 둘째 줄 뒤에 「저장하는 중 42%」, 공유 시트가 떠 있는 동안은 도는 고리와 「저장할 곳 고르는 중」이다. 받는 중 다시 누르면 멈춘다. 끝나면 「사진 앱에 저장했어요」·「파일 앱에 저장했어요」, 실패하면 「저장하지 못했어요 · <까닭>」 알림.
- 폰 플레이어는 전체 화면이며 영상은 검정, 음성은 테마 바탕을 쓴다. 위 56px 줄에 닫기 44px와 오른쪽 끝 저장 44px(카드와 같은 진행), 아래에 재생 44px·시간 13pt(52px 칸)·탐색 막대를 둔다. 음성 표시는 강조색 18%의 96px 원과 파일명 16pt다. 재생 실패 시 같은 자리에서 다시 시도할 수 있고 QuickLook은 이미 있는 완성 캐시 파일에만 제공한다.

### 첫 실행 (실제 첫 칸 + 오른쪽 안내 패널)

- 주인공은 **실제 첫 칸**이다. 미리보기·마법사 카드로 설정 화면처럼 시작하면 온보딩으로 읽히지 않았고(2026-11-29), 첫 목표는
  그 칸에서 Claude·Codex 를 켜는 것이다. 첫 칸을 띄운 뒤 작업 창 오른쪽 기둥 자리에 안내 패널(380px,
  `native_onboarding::PANEL_W`)을 둔다. 첫 칸은 그 폭만큼 줄어 가려지지 않는다(`chrome_wants` 가 기둥 폭으로 잡는다).
- 패널: 머리(제목 15 굵게 · 안내 두 줄 11 흐림) → 묶음 다섯 → 바닥(「나중에」 · 「완료」). 묶음은 ① 에이전트 실행 → ② 외형 →
  ③ 캐릭터 → ④ 터미널 → ⑤ 자주 쓰는 단축키, 한 번에 하나만 펼친다. 처음 펼친 것은 에이전트 실행이다.
  묶음 이름은 설정 옆 목록과 같은 말을 쓴다(「모양」이던 때 설정의 「외형」과 다른 곳처럼 읽혔다). 머리 줄은 56px: 번호 원 22(끝나면 강조색 체크) ·
  이름 13 굵게 · 지금 값 11 흐림 · 펼침 표시. 에이전트는 칸에서 돌거나 로그인됐으면, 나머지는 한 번 펼쳐 보고 접으면 체크다.
- 에이전트 줄: 설치되지 않았으면 「설치」 — 공식 설치 명령(Windows 는 어느 셸에서든 도는 `powershell -Command "irm https://claude.ai/install.ps1 | iex"`,
  Codex 는 npm)을 **실제 칸에 쳐서** 돌린다. 도는 동안 「왼쪽 칸에서 설치하고 있어요」, 3초마다 10분까지 설치됐나 다시 본다. 공식 설치는
  `~/.local/bin`(Windows `%USERPROFILE%\.local\bin`)에 놓고 PATH 를 사람에게 맡기므로 그 자리를 직접 본다. 설치되면 「실행」 —
  `claude`·`codex` 를 실제 칸에 친다. 칸에서 돌면 「왼쪽 칸에서 실행 중이에요」와 체크. 로그인은 처음 실행할 때 에이전트가 직접 안내한다.
  칸의 claude 래퍼도 PATH 에 없으면 그 자리를 쓴다.
- 외형: 「팔레트」 대표 넷(좁으면 두 줄) · 설정과 같은 둥근 강조색 견본 · 다른 팔레트·모서리 · 접힌 줄 「쓰던 터미널 설정 가져오기」.
  가져오기는 맥에서 Terminal·iTerm2·Ghostty(테마 파일 → `$XDG_CONFIG_HOME/ghostty` → Application Support 차례), Windows 에서
  Windows Terminal 이다. 깔려 있지 않은 터미널은 줄을 세우지 않는다.
  고르면 왼쪽 실제 칸이 바로 바뀐다. 캐릭터: 설정 「캐릭터」와 같은 차례(부를 이름 → 외형·페르소나 → 얼굴이 든 테마 카드).
  터미널: 셸 · 글자 크기 · 커서 · 셸 경로 · 접힌 줄 「터미널 글꼴」. 글꼴은 이 묶음에서만 고른다.
- 입력: 패널 안 클릭·휠은 패널이, 그 밖은 실제 칸이 받는다. 키·IME 는 패널의 입력칸이나 선택 상자를 쓰는 동안만 패널이 받고, 나머지는
  실제 칸으로 간다 — 칸을 눌러 바로 쳐도 된다. 칸 밖을 누르면 패널 입력칸은 확정되고 초점이 빠진다.
- 패널이 떠 있는 동안 창 제목(제목줄 가운데·OS 창 제목)은 「kasaterm 시작하기」와 sparkles 아이콘이다. 「완료」·「나중에」로 닫으면
  패널 폭만큼 칸이 다시 넓어지고 셸에 새 크기를 알린다.
- 설정 그림 캐시가 첫 실행 직후 비었으면 캐릭터 얼굴은 앱에 실린 그림으로 그린다.
- 「터미널」의 셸 경로 칸은 설정과 같은 공통 입력칸이다. Windows 셸 목록에 있는 경로는 칸에 다시 적지 않는다.
- 「자주 쓰는 단축키」: 34px 줄마다 이름(칸 머리 단추 툴팁과 같은 말) 왼쪽, 키 알약(11.5 · 높이 24) 오른쪽 — 좌우로 나누기 · 위아래로 나누기 ·
  새 방 · 닫은 칸 다시 열기 · 탭 닫기 · 설정 열기. 「알아 둘 키」로 쓰던 때는 무엇을 알라는 건지 바로 안 읽혔다(2026-12-16). 키는 `Shortcut::label` 이라 init.lua 로 바꾼 키가 그대로 보인다.
  시스템 권한을 묻는 쪽은 두지 않는다 — 알림은 앱이 켜질 때 묻고, 카메라·위치 같은 권한은 칸 안 프로그램이 쓸 때 macOS 가 묻는다.

### 작업현황 판 (보드 방 첫 탭)

- 사람용 판이다. 에이전트용 관측(「관측」 탭·`kasaterm-cli board`)과의 경계는 [boards.md](boards.md).

- 작업현황과 나쵸 대화는 같은 네이티브 방이다. 기존 대화 입구는 나쵸 대화를 고른다. 스케줄·대상 격자는 이 방에 두지 않으며 저장된 예약과 백엔드 실행은 변경하지 않는다.
- 머리 높이 44에 작업현황·나쵸·도구, 새로고침·닫기를 둔다. 관측·에이전트·소스 컨트롤·이사는 도구를 명시적으로 펼쳤을 때만 추가 40px 행에 나타난다.
- 순서: 장부 상태 → 프로젝트 필터 → 내 답변 필요 → 진행 중 → 결과 → 선택한 작업 상세. 기본 화면에 모든 기기·세션 명부를 펼치지 않는다.
- 좌우 여백은 판 폭 760 이상에서 28, 그 미만 20px 한 번뿐이다(`paint` 의 `content_x`). 본문(`hub_layout`)은 그 칸을
  그대로 받아 머리글 「작업현황」과 같은 왼쪽 줄에서 시작한다 — 여백을 또 빼면 600px 판에서 카드 폭이 406 → 366 으로 준다.
- 머리글 아래는 상태 한 줄(11 흐림, 「진행 N · 계정 기록」)과 그 오른쪽 테두리 단추(새 프로젝트·연결 설정, 26, 사이 6)다.
  한 줄에 안 들어가면 단추를 다음 줄 왼쪽으로 내린다. 큰 「프로젝트」 제목은 두지 않는다 — 판 이름과 겹친다. 그 아래 프로젝트 칩.
- 본문 폭 960 이상은 작업과 대화를 나란히 둔다. 간격 24, 대화 폭은 본문의 36%를 340~420px로 제한하고 작업 읽기 열은 최대 800px다. 더 좁으면 작업현황·나쵸 탭으로 바꾸며 입력 초안은 유지한다.
- 작업 목록과 대화는 각각 스크롤한다. 작업 상세·검사 근거는 선택한 작업 아래에 표시한다.
- 카드 안쪽 여백 10, 카드 사이 6. 제목은 12(답 줄은 13) **보통 굵기** — 긴 한글 문장을 굵게 그리면
  글자마다 굵기가 갈려 보인다. 굵게는 묶음 제목·기기 탭에만.
- 완료 줄기는 「성공 확인」(success)·「끝남 · 검증 안 됨」(text_dim)·「실패」(danger)·「접음」(text_mute)을 가른다.
- 꺼 둔 동작(승인)은 흐린 테두리 단추로 자리를 지키고 이유를 옆에, 안 들어가면 다음 줄에 적는다.
- 카드 한 줄 설명은 아는 칸만 싣는다. 「미확인」은 상세의 맡음·연결 줄이 말한다.

### 나쵸 대화

- 대화 머리는 40px, 작업 문맥이 있으면 40px를 더 쓴다. 입력 영역은 하단 최소 126px에 고정한다(이름18·입력40·안내18·버튼26·간격). 오류·연결 안내가 길면 한 줄당 18px씩 높여 문장을 자르지 않는다.
- 메시지 안쪽 여백은 10px, 메시지 간격 6px, 본문12pt·보조10.5pt·줄높이18px다. 말이 길어져도 입력·전송 버튼은 대화 스크롤에 밀리지 않는다.
- 색·버튼·포커스는 기존 공통 부품을 사용한다. 진행을 흐리게 만드는 장식 애니메이션은 넣지 않는다.
- 나쵸의 대화 원장과 접수 영수증만 사실로 표시한다. 연결 실패·아직 접수 미확인·전송 중·답변 완료를 구분하고, 불확실한 재전송은 같은 메시지 id와 본문으로만 한다.
- 작업 선택은 문맥 지정이지 전송·승인이 아니다. 전송 버튼을 누르기 전에는 사용자 메시지를 보내지 않는다. 인증되지 않은 기기의 읽기 권한을 대화 쓰기 권한으로 확장하지 않는다.

### 작업 탭 (오른쪽 열 「작업」)

> PC 쪽은 ba25d286 에서, 폰(카사모바일) 쪽은 나쵸 분리 때 지웠다. 나쵸 앱으로 옮길 때의 기록으로만 남긴다.

- Git·Info·세션·MCP 와 같은 오른쪽 열의 다섯째 탭. 새 창틀을 만들지 않는다.
- 맨 위 모드 단추 둘(정리·조율), 조작 높이 26, 폭은 열의 반(최대 120), 사이 6. 고른 것은 강조색 테두리·글자.
  못 누를 때(나쵸 키 없음·옛 나쵸·쓰는 중)는 흐린 테두리로 자리를 지키고 까닭을 아래 보조글로 적는다.
- 모드 설명은 나쵸 기능 안내의 `summary`(11)와 `effects`(10.5 흐림, 「· 」 줄)를 그대로 싣는다 — 폰·PC 가 같은 말을 쓴다.
  「모드를 바꿔도 권한이 늘거나 도는 일이 멈추지 않아요」는 늘 붙는다.
- 정리: 「지금 창 · 이름 · 상태」 머리줄(보통 굵기) 아래 현재 작업·변경·다음 일·막힘·검증 다섯 칸. 모르는 칸은 모른다고 적는다.
- 조율: 사람 차례(최대 6)·진행(4)·검증(3)·완료(3), 한 줄 40 + 간격 4. 넘치면 「외 N개」와 「작업판 크게 보기」.
- 권한 표는 두 모드 모두 맨 아래. 목록은 자르지 않는다(가려진 줄은 「없다」로 읽힌다). 무제한 모드는 세우지 않는다.

### 창 닫기와 트레이 (`tray.rs`)

- 창의 닫기 단추(빨간 단추)는 앱을 끄지 않고 숨긴다 — 학생 세션은 계속 돈다(2026-11-19 「x하면 트레이로, 거기서 종료해야
  꺼지게, 클로드앱처럼」). 맥은 ⌘H 와 같은 앱 숨김이라 Dock 아이콘·⌘Tab 으로 돌아온다.
- 메뉴 막대에 터미널 창 본뜨기 아이콘. 메뉴는 상태 줄(「백그라운드에서 셸 N개 실행 중」)과 버전·「카사텀 열기」·「업데이트 확인…」·
  「설정…」·카사펫 칸·「종료」이고 묶음마다 구분선이 선다. 셸 수는 앱을 꺼도 도는 셸만 세며 2초마다 맞춘다. 「종료」와 ⌘Q 만 끈다 — 도는
  일이 있으면 창을 다시 보이고 그 안에서 묻는다(예전 닫기와 같은 확인). 알림을 누르면 숨긴 창도 앞으로 온다.
- 카사펫 칸(맥, `tray/pet.rs`): 바탕화면 펫은 Dock·⌘Tab 에 뜨지 않아 이 칸이 그 앱의 메뉴다(2026-11-27 「카사펫 카사텀
  트레이에 합쳐줘, 거기서 설정 같은 거 할 수 있게」). 「카사펫 켜기/끄기」·「카사펫 보이기」(체크)·「카사펫 크기」(작게 1.6·
  보통 2.4·크게 3.4)·「카사펫 말소리」(끄기 0·작게 0.4·보통 1). 펫이 꺼져 있으면 켜기만 누를 수 있다. 켜기·끄기·숨기기는
  `NSRunningApplication` 으로, 크기·말소리는 분산 알림 `com.kasa.kasapet.control`(userInfo `zoom`·`volume`)로 보내고, 체크는
  펫의 설정(`com.kasa.kasapet` 의 `zoom`·`volume`)을 2초마다 읽어 가장 가까운 값에 맞춘다(휠로 키운 크기도).
- Windows 는 닫기가 창을 숨기고(작업 표시줄에서도 빠진다) 알림 영역 아이콘이 남는다 — 왼쪽 누름은 열기, 오른쪽 누름은 메뉴.
  바로가기를 다시 누르면 새 프로세스가 숨은 본창(창 속성 `kasaterm.main`)을 찾아 보이고 앞으로 올린 뒤 아무것도 쓰지 않고
  물러난다 — 그대로 두면 같은 세션을 쓰는 앱이 둘이 된다. 문서를 들고 온 실행은 예전처럼 문서를 넘긴다(`doc_forward`).
- 격리 검증 실행·lite 는 트레이를 세우지 않는다(`KASATERM_TEST_TRAY=1` 이면 세운다).
- **카사런처가 돌면 아이콘을 런처에 맡긴다**(카사 아이콘이 둘 서지 않게). 2초마다 런처를 보고(맥 번들 `com.kasa.launcher`,
  Windows 런처 판 창 클래스 `KasaLauncherPanel`) 돌면 아이콘을 내리고, 꺼지면 다시 세운다. 맥은 런처 메뉴의 첫 줄이
  「● 실행 중 · 셸 N개」를 보이고 펼치면 도는 세션이 캐릭터의 몸짓과 상태로 서서 누르면 그 칸으로 가며, 다른 기기의 세션은 기기
  아이콘이 붙은 줄 아래에 있다. 열기·설정·끝내기도 거기 있다. Windows 는 런처 판의
  카사텀 줄 아래 띠와 … 메뉴다. 앱이 꺼졌어도 셸이 돌면 「앱은 꺼졌고 셸 N개는 계속 실행 중」이라 한다 — 런처가 셸을 쥐는 프로세스에 직접
  물어서다. 그래서 **다음은 런처(레포 `kasalauncher` 의 `src/kasaterm.zig`·`macos/Sources/Sessions.swift`)와의 약속이다**: `pty_holder` 의
  제어 통로 이름과 `list` 응답의 `id`·`alive`, `GET /board` 의 `surface_id`·`title`·`character`·`cwd`·`status`·`attention_kind`·`machine`·
  `busy_secs`·`background`·`subagents`·`finished_at_ms`, `GET /machines` 의 `label`·`online` 과 `panes` 의 같은 이름들(거기에
  `id`·`name`·`slug`·`harness`·`mirror_of`·`closed`), `GET /settings/characters` 의 `roster`, `GET /character-sprite-status`·
  `/character-sprite`, `settings.json` 의 `device_icons`·`character_appearance`, `POST /focus?surface=`, `/settings/action` 의 `open-settings`, `session.json` 칸의 `held`·`pane_id`·`title`·`character`·`was_agent`. 바꾸면
  런처도 같이 고친다. 카사펫 칸은 런처 메뉴에 있다(맥).
  「카사텀 끝내기」는 트레이 「종료」와 같은 길(`QuitFromLauncher` → `quit_app`)로 간다 — 맥은 분산 알림
  `com.kasa.kasaterm.quit`, Windows 는 숨은 창 `kasaterm-session-end` 에 등록 메시지 `kasaterm.quit`. 트레이로 숨는 본 앱만
  듣는다(검증 실행·lite 는 무시). 소켓 `app` 동작에 끄기가 없는 것(에이전트가 사람 앱을 끄지 못하게)은 그대로다.

### 데스크톱 알림

- 완료·권한·질문·오류·조작 안내는 OS 알림만 사용한다. 앱 위 토스트와 별도 배너 창은 만들지 않는다. 새 버전만 예외로 창 위쪽 가운데 알림이다(아래 「새 버전」) — 사람이 받기·다시 켜기를 골라야 할 때만 서는 결정 화면이라 OS 알림이 아니고, 업데이터의 OS 창을 대신한다. 시작할 때 잠깐 뜨던 버전 글자도 없애며 버전은 하단바에서 확인한다. OS에서 알림을 껐거나 배달이 실패해도 자체 배너로 되살리지 않는다.
- 「알림」은 이 기기의 시스템 알림·Dock(Windows 작업표시줄) 배지·소리와 음량을 제어한다. 일하는 중·기다림/막힘·오류·끝남은
  각 채널을 따로 켜고 끈다. 기본값은 일을 시작할 때는 조용히, 오류는 배지만, 승인·질문·끝남에는 세 채널 모두다.
  일을 시작한 사건은 데스크톱에만 적용한다. OSC 9/777은 프로그램 알림 스위치를 따르며 쉬는 칸 포함을 끌 수 있다.
  프로그램이 보내는 OSC 9 전용 경로·진행률 보고는 알림으로 읽지 않는다. 폰 푸시·종 목록·읽음 동기화는 기존 판정을 그대로 따른다.
- 알림 클릭은 원래 칸과 세션을 확인한 뒤 그 칸으로 이동한다.
- 알림을 누르거나 초점이 있는 창에서 그 세션 화면을 열면 원본 기기의 읽음 기록을 갱신한다. 다른 기기에서 보면 미러가,
  폰에서 대화 보기·터미널을 열거나 종 목록에서 알림을 누르면 폰이 원본에 기록한다. 칸 번호가 재사용될 수 있어 칸의 고유 키와 세션 ID를 함께 확인한다.
- 보고·질문·승인 알림은 원본 데스크톱만 OS 알림으로 낸다. 다른 기기는 원본의 읽지 않음을 표시하고 읽음을 받아 미니맵·작업표시줄을 갱신한다.
  원본은 읽은 알림 ID만 맥 알림센터와 Windows 알림센터에서 걷는다. 미니맵의 작업 상태는 세션의 실제 상태를 따르며,
  읽음 처리 뒤에도 승인은 확인 창에서 결정한다.
- 격리 실행은 OS 알림도 내지 않는다. `KASATERM_NOTIFICATION_PROBE=1`은 전송 대상·문구를 격리 폴더의 `notifications.jsonl`에 기록한다.
- 기기 알림은 디스크 하나다 — 남은 공간이 경고·위험 문턱을 **새로** 넘을 때 맥 알림과 폰 푸시가 같은 말을 한 번 한다(제목
  「<기기> 디스크 4.5GB 남음」, 본문은 지운 빌드 산출물과 큰 곳). 규칙은 [disk-guard.md](disk-guard.md) 「지켜보기」.

### 알림 말

- 제목은 「학생 이름: 그 칸의 세션 이름」(칸 머리의 제목, 예: 「나기: 폰 대화 복사」) — 같은 학생이 여러 칸에서 일하면 이름만으론
  어느 일인지 몰랐다. 칸 제목이 비었거나 이름과 같거나 하네스 기본 제목(「Claude Code」)이면 이름만, 다른 기기 칸이면 뒤에
  「(기기)」. 맥 알림·폰(대화 알림의 보낸 사람 자리) 모두 같은 규칙이고(`ring::title`), 본문은 그 학생이 선생님께 하는 말이다.
  상태 낱말·기호(「응답 완료」·
  「⚠ 권한 필요」)를 제목에 박지 않는다 — 대화 알림(맥·아이폰)은 제목 자리에 보낸 사람을 그려 원래 제목을 버려서 상태가 사라졌고,
  이름과 상태만 오는 알림은 열어 봐야 알았다. 대화 알림은 displayName 에 알림 제목을 그대로 주고, 같은 학생끼리 묶는 것은
  handle(`kasaterm:<학생>`)이 한다.
- 끝남: 그 학생이 마지막에 선생님께 한 답 글(마지막 assistant 글)의 첫머리. 학생은 페르소나 말투로 「선생님, …했어요」라고
  쓰니 그것이 곧 사람에게 하는 말이다. 답 글을 못 찾으면 「선생님, 다 끝났어요.」. 판에 남기는 메모체 요약을 본문으로 쓰니
  알림이 메모처럼 왔다(2026-11-13 「알림이 나한테 하는 말처럼 안 와」).
- 첫머리는 첫 문장이다. 그것이 인사·추임새뿐이면(호칭·기호를 빼고 여섯 자 이하 — 「네, 확인했어요!」·「솔비 왔어요~」) 알맹이가
  나올 때까지 다음 문장까지, 세 문장·140자 안(`ring::spoken`). 줄이 바뀌면 문장도 바뀐다. 코드 덩이·표·머리글·마크다운 표시·
  목록 기호·괄호 속 메모를 걷고, 경로는 마지막 이름, 주소는 호스트만 남긴다.
- 승인: 무엇을 하려는지가 드러나게 — 「선생님, 「cargo test」 실행해도 될까요?」. 재료는 열린 승인 요청(연결 모듈)의 도구·입력 →
  기록 꼬리의 결과 없는 도구 호출 → 대기 이유의 도구 이름 순이다. 명령은 첫 줄 60자, 파일은 이름만, 웹은 호스트만 말한다.
- 질문: 물음이 든 첫 문장 — 「선생님, ○○?」.

### 출처 꼬리표 — 세션이 어디서 온 말인지 안다 (`kasa_socket::tell` `origin_tag`·`mark_sender_machine`)

사람이 이 기기 밖에서 보낸 말과 다른 기기 학생의 말에 글자 꼬리표를 붙인다(2026-11-13 「꼬리표로 하자」). 글에 실리므로
Claude·Codex 가 똑같이 읽는다 — 메시지마다 문맥을 다는 훅은 Codex 가 훅마다 사람 승인을 저장해야 하고 카사텀은 칸마다 Codex
설정을 새로 지어 그 승인이 늘 사라져서 쓰지 않는다. 뜻은 칸마다 싣는 kasapane 스킬의 설명(`skills/kasapane/SKILL.md`)이 알린다.

| 누가 | 꼬리표 | 붙이는 곳 |
|---|---|---|
| 사람, 폰 대화 보기·종 답 칸 | 글 끝 ` ⟦폰⟧` | `/term/chat-send` 의 `from: phone` |
| 사람, 폰 터미널에서 친 Enter | 글 끝 ` ⟦폰⟧` | `/term/ws?from=phone` |
| 사람, 아이패드 대화 보기·터미널 | 글 끝 ` ⟦태블릿⟧` | 위 두 길의 `from: tablet`(`pad` 도 받는다) |
| 사람, 다른 기기 미러에서 친 Enter | 글 끝 ` ⟦미러@그 기기⟧` | 미러 연결 `/term/ws?from=<기기 이름>` |
| 다른 기기 학생의 tell | 글 머리 `⟦이름@그 기기⟧` | 보내는 앱이 다른 기기로 넘길 때(`tell_service`) |

- 사람 쪽은 글 **끝**이다. 미러·폰 터미널은 키를 한 자씩 그대로 넘겨 원본이 쓴 글 앞으로 갈 수 없다 — 원본이 Enter 한 키가 온 순간
  꼬리표를 먼저 쳐 넣고 120ms 뒤 Enter 를 넘긴다(`enter_tag`). Codex는 자동 꼬리표를 명시적 bracketed paste로 넣어
  빠른 글자 묶음이 Enter를 줄바꿈으로 삼키지 않게 한다. 원본이 붙여넣기 모드를 켜지 않았으면 250ms 뒤 Enter를 넘기며,
  마지막 키가 바로 앞서 들어온 Codex의 Enter도 그 간격을 확보한 뒤 입력창을 판독한다. 입력창에 쓰던 글이 있고 커서가 그 끝일 때만이다
  (`tell_delivery::composer_has_draft`) — 승인·고르기·이어 하기 창, 빈 입력창, `/`·`!`·`#` 명령에 글자를 치면 메뉴를 고르거나
  명령 인자가 된다. 같은 기기 키보드는 붙이지 않는다.
- Claude·Codex 가 도는 칸에만 붙인다. 폰 셸 칸의 명령 보내기·명령 묶음 칩도 `/term/chat-send` 로 가지만 셸에 붙이면 명령 인자가
  되므로(`ls ⟦폰⟧`) 원본이 칸의 하네스를 확인하고(`Backend::pane_runs_agent`) 아니면 글만 넣는다.
- 카사모바일은 같은 앱이 폰·아이패드에 깔리므로 기기 화면(창이 아니라 디스플레이)의 짧은 변 600·긴 변 1000 으로 갈라 `from` 을
  고른다(`device_shape.dart originFrom`) — 스플릿 뷰 창은 폰만큼 좁아진다. 옛 앱은 아이패드에서도 `phone` 이라 「⟦폰⟧」이 붙는다.
- 학생 쪽은 같은 기기면 지금처럼 `⟦이름⟧` 만 — 기기는 다른 기기로 갈 때만 더한다. 얼굴·색(터미널 tell 줄·대화 보기)은 `@` 앞 이름으로 찾는다.
- 꼬리표는 사람 말풍선에 그대로 보인다 — 어디서 보낸 말인지 사람에게도 남는다.

### 폰 푸시 알림 (`kasa-device` `push.rs` · `mobile/ios/NotificationService`)

- 원본 기기에서 그 세션 화면에 이미 초점이 있으면 기록을 읽음으로 남긴다. 같은 화면이 열려 있는데 맥과 폰을 울리면 이미 확인한
  알림이 다시 쌓이므로, 데스크톱과 폰의 발송 여부를 원본의 같은 판정에서 정한다. 격리 실행은 발송과 읽음 처리를 알림 탐침에 기록한다.
- 보낸 알림에는 원본 기기와 종 목록의 알림 ID를 싣는다. 같은 보고나 질문은 한 항목으로 기록하고, 같은 알림의 재전송에는 같은
  `apns-collapse-id`를 사용한다. 각 기기는 읽음 기록으로 전달된 ID만 지우므로 뒤에 온 다른 알림을 함께 걷지 않는다.
- 원본이 읽음을 기록하면 관문이 조용한 푸시로 폰에 알린다. iOS가 앱을 깨우면 읽은 푸시를 알림센터에서 걷고 배지를 갱신한다.
  iOS가 백그라운드 푸시를 미루거나 앱을 강제 종료한 경우에는 폰 앱을 다시 열 때 원본 기록과 대조한다.
  원본이 꺼져 있으면 연결이 돌아온 뒤 대조한다.
  [Apple의 백그라운드 알림 동작](https://developer.apple.com/documentation/usernotifications/pushing-background-updates-to-your-app).
- 종류는 `done` · `waiting:permission` · `waiting:question` · `waiting:blocked`(막힘). 소리는 둘뿐이다 — 알림 확장이 `waiting*` 에
  고를 것 소리(상승 3음 `kasa-wait.caf`), `done` 에 끝냄 소리(2음 `kasa-done.caf`)를 고르고, 그 밖(학생이 「이 폰」으로 연 페이지
  `note:link`·카사브라우저 깨우기)은 소리 없이 띄운다. 카사브라우저 깨우기는 「카사브라우저 앱을 열어 주세요」이고, 로그인 부탁
  (`kb phone-login`)이면 「에이전트가 폰에서 <사이트> 로그인을 부탁했어요」로 사이트를 밝힌다 — 그 부탁은 앞 깨우기의 1분 사이 두기에 묻히지 않는다. 옛 관문이 막힘 종류를 거절하면 같은 알림 ID를 `done` 종류로 다시 제출한다.
- 세션의 보고와 사람이 답해야 하는 요청은 원본 기기의 종 목록에 남긴다(`kasa_students::notes`, 아래 「학생 쪽지」).
  디스크 경고는 시스템 푸시로 전달한다.
- 아이콘 자리에 보낸 학생 얼굴(대화 알림). 이 기기에 맡긴 폰은 `<서버>/term/avatar/<slug>.png`, 계정 폰은 관문이 맡아 둔 그림
  (`/relay/push/face/<id>.png`)을 받는다. 알림 확장은 인증 없이 받아야 하는데 계정 경로는 기기 토큰이 있어야 열리고, 폰 앱 번들에는
  학생 그림을 넣지 않기 때문이다. 데스크톱은 사용자가 바꾼 얼굴 포함 96px PNG 의 해시만 먼저 싣고, 관문이 모르면 그때 그림을 올린다
  ([remote-approval.md](remote-approval.md)).

### OS 알림·배지 (Windows · `win_notify.rs`)

- 데스크톱 알림은 알림센터 토스트 한 장이다. OS의 알림 허용 상태를 따른다. 토스트: 첫 줄 제목, 둘째 줄 설명, 학생 얼굴은 앱 아이콘 자리에 둥글게
  (`appLogoOverride`·`hint-crop="circle"`). 누르면 본창이 앞으로 오고, 세션이 같을 때만 그 칸으로 간다(맥과 같은 검사).
- 작업표시줄 배지: 안 읽은 칸 수를 단추 겹침 아이콘으로. 작은 아이콘 칸(96dpi 16px, 화면 배율대로) 꽉 찬 원, 채움 `danger`,
  글자 흰색 Segoe UI 굵게 — 한 글자는 칸 높이의 74%, 두 글자는 62%. 칠해진 글자 상자로 가운데를 맞춘다(글꼴 칸 높이로 맞추면
  숫자가 아래로 처진다). 10 이상은 「9+」, 0 이면 거둔다.

### 창 닫기 확인

바뀜(2026-12-22): 가운데 확인(맥 시트)과 Windows 확인 카드·말풍선·문서 저장 카드도 글 대신 아이콘 단추다. 아이콘과 바탕은 두 플랫폼이 한 표(`confirm_card::Face`)를
쓴다 — 취소 `undo-2` 파랑 · 닫기 `x` 빨강 · 앱 종료 `power` 빨강 · 저장 안 함 `trash-2` 빨강 · 저장 `save` · 다시 시도와 다시 띄우기 `rotate-cw` · 계정 전환
`arrow-left-right` · 옮기기 `arrow-right`. 이어붙일 대화가 없는 전환·다시 띄우기는 빨강이다. 바탕이 없는 것은 주 동작 단추(강조색)다. Windows 의 빨강은 `danger`,
파랑은 팔레트 `ansi[4]` 를 흰 그림이 읽히는 밝기(3:1)까지 진하게 한 색이고, 이름은 툴팁에 남는다(카드가 떠 있어도 그 단추의 툴팁만 선다).

바뀜(2026-12-22 「닫기를 빨간버튼으로 취소를 파란버튼으로」): 닫기·앱 종료·저장 안 함은 빨강, 취소는 파랑으로 단추 전체를 채운다(`popover::Fill`, 시스템 `systemRed`·`systemBlue`).
맥은 바탕을 레이어에 직접 칠하고 그림에 흰색을 입힌다 — `bezelColor` 는 앞에 있는 키 창에서만 칠해지고 `contentTintColor` 는 macOS 26 부터 무시된다. 채운 단추의 포커스 테는 강조색 대신 글자색이다. 다시 시도·저장은 시스템 색 그대로다.

바뀜(2026-12-17): 맥은 말풍선을 그 자리에 붙는 NSPopover, 가운데 카드를 본창 시트로 띄운다. 뒤를 덮는 검정(10%·스크림)이 없고 화살이 닫을 자리를 가리킨다. 키는 Return 이 기본 단추(처음은 지금처럼 취소, 저장 확인은 저장), Esc 가 취소다. ←→·Tab 은 포커스를 옮기고 그 단추에 강조색 테가 선다(2026-12-21, 처음엔 포커스 테가 안 보여 옮기기를 막았었다). 단추는 글 대신 아이콘(취소 `arrow.uturn.backward` · 닫기 `xmark` · 앱 종료 `power` · 저장 `square.and.arrow.down` · 저장 안 함 `trash` · 다시 시도 `arrow.clockwise`, 이름은 툴팁·VoiceOver, `mirror_close::button_face`, 2026-12-21)·멈추는 탭 줄과 순서·줄 누르면 그 탭으로·「외 N개」·다시 묻지 않기 없음은 그대로 → B 절 「팝오버·확인」.

실행 중인 작업, 미저장 편집, 방 전체나 원본 기기에 영향을 주는 닫기는 카사텀 창 안의 확인 카드에서 결정한다.
별도 터미널 탭의 확인 카드는 그 탭을 열어 둔 창에 뜬다. 작업 중 확인의 Enter·Esc는 취소다.

앱 안 확인 카드(칸 닫기·문서 저장·기기 간 이사·학생 교체·계정 전환)는 한 모양이다(`confirm_card.rs`). 스크림 위 `surface_active` 판에
제목 15·설명 13 `text_dim`(문서 저장 실패는 `danger`), 안쪽 여백 24, 표 줄 r개·설명 n줄이면 높이 122+26r+20n(마지막 줄과 단추 사이 14)이다.
폭은 글과 단추에 맞추고 창 양쪽 24px 안으로 제한한다. 단추는 `native_controls::face_button` 폭 72·높이 32·사이 8을 카드 판을 바탕으로 둔 설정 층에서 그린다 — 모양(알약형)과
바탕 없는 단추의 색은 설정 창의 주 동작 단추를 따른다. Enter 가 누르는 단추에 포커스 테를 두른다(색을 채운 단추는 글자색 테).

닫기 확인은 닫으려는 자리에 붙는 말풍선이다. 사이드바에서 방을 닫으면 방 머리(위 52px) 밑, 탭·칸 닫기는 칸 머리의 그 탭 밑에 꼬리 7px 로 붙는다.
탭이 하나라 칸 머리가 없으면 그 칸 윗변 가운데, 칸이 안 보이면 사이드바의 그 칸 줄, 방이 접혔으면 방 머리다. 칸에서 Cmd+W 를 눌러 마지막 칸이라
방째 닫게 될 때도 사이드바가 아니라 그 칸에 붙는다. 별도 터미널 창은 그 창 탭 띠의 탭에 붙는다. 밑에 자리가 없으면 위로 붙고,
앱 종료처럼 가리킬 자리가 없으면 가운데 카드다.
말풍선은 같은 순서를 작게 — 여백 14, 제목 13 굵게, 표·설명 12, 표 줄 24, 단추 26 이 판 폭을 똑같이 나누고, 폭 248~420 이다. 뒤는 닫으려는 자리만 남기고
검정 10% 로 옅게 덮는다(무엇을 닫는지 보이게). 바깥을 누르면 취소이고 그 누름은 뒤로 새지 않는다. ←→ 로 단추 포커스를 옮기고(끝에서 멈춘다)
Tab·Shift+Tab 은 돌아가며 옮긴다. Enter 는 포커스 테가 있는 단추를 누르고, 처음 포커스는 취소(저장 확인은 저장)다.

닫으면 멈추는 탭은 한 줄씩 보인다: 탭 표(얼굴 20·로고·아이콘 16 을 폭 20 칸 가운데) + 이름(`text`) + 상태(`text_dim`) + `chevron-right` 12.
이름은 학생 이름, 없으면 하네스 이름, 없으면 프로그램 이름이다. 상태와 순서는 사람 차례가 먼저 — 답을 기다리는 중 → 아직 일하는 중 → 아직 안 본
답이 있어요 → 실행 중. 넷까지 보이고 넘치면 셋째 줄 뒤에 「외 N개」를 단다. 줄에 올리면 `surface_hover` 판, 누르면 닫지 않고 그 탭으로 간다.
거울 칸·다른 기기 칸도 같은 창이다 — 원본이 `surface.close_idle_checked` 답에 실어 주는 `reasons` 를 같은 줄로 세우고, 그 아래 「<기기>에서도 닫혀요」 한 줄만 더한다.
줄을 누르면 거울이 있으면 그 탭, 없으면 그 방을 연다. 다른 기기 칸·방은 사이드바의 그 칸·방 머리에 붙는다. `reasons` 를 안 싣는 이전 버전 원본이나 여러 기기에
걸친 방은 거울이 아는 상태로 줄을 세운다. 원본의 답을 기다리는 0.4초는 「닫는 중이에요」를 띄우지 않는다 — 물음이 두 번 뜨는 것처럼 번쩍였다
(`mirror_close.rs`, 2026-12-23 「미러링창은 왜 닫기 알림창이 달라」).
닫기 단추는 무엇을 닫는지 이름으로 말한다 — 「칸 닫기」·「탭 닫기」·「방 닫기」·「앱 종료」. 「다시 묻지 않기」는 두지 않는다 — 실수로 닫은 칸은
되살리기 유예(`closed_pane_grace`)가 받는다. 사람이 닫는 방 닫기(사이드바·확인 카드·소켓·폰)도 칸마다 같은 유예 기록을 남기고 방 배치·이름을
함께 묶는다 — 그중 하나를 되살리면(⌘⇧T·되살리기 목록·폰 「되돌리기」) 같은 방의 칸을 다 모아 그 방을 제자리에 다시 세운다
(`session/closed_rooms.rs`, 2026-12-17). 이사·빈 셸 정리처럼 칸이 다른 데로 갔거나 기록이 따로 있는 방 닫기는 예전처럼 바로 놓는다.
사람이 닫는 탭 닫기(⌘W·탭 ×·확인 카드·소켓·폰)도 그 탭을 숨긴 칸으로 떼어 같은 유예 기록을 남기고, 되살리면 원래 칸이 남아 있는 한
칸 옆이 아니라 그 칸의 그 자리 탭으로 돌아온다(`session/closed_tabs.rs`). 셸 없는 탭(미리보기·웹)·거울 탭은 예전대로다.
평소 칸 닫기와 종료된 칸의 자동 정리는 조용히 처리하고 되살리기 기록을 남긴다.

### 결정 시트 (Windows · `win_sheet.rs`)

맥 `NSAlert` 시트 자리(금고 확인·터미널 권한). 본창에 붙은 소유 창이고 열린 동안 본창을 막는다. 앱은 계속 그린다.

- 창 폭 600(안쪽 560 = 맥 원문 칸 폭), 여백 20. 바탕 `panel_bg`, 바탕이 어두우면 DWM 어두운 제목줄, Windows 11 은
  제목줄 색도 `panel_bg`·글 `text`.
- 제목 15 굵게 `text`, 아래 6, 안내 13 `text_dim`(줄바꿈), 아래 14. 글꼴은 시스템 대화 글꼴(한국어 Windows 는 맑은 고딕).
- 원문 칸(PR 본문만): 폭 560, 높이는 원문에 맞추되 48~260, 바탕 `surface`, 글 `text` 고정폭 D2Coding 13(앱 격자 글꼴을 이 프로세스에만 올린다),
  1px 테두리 `edge_on(panel_bg)`, 안쪽 여백 좌우 8·위아래 6, 읽기 전용·고르기·복사(Ctrl+A·Ctrl+C), 길면 칸 안에서 스크롤.
  어두운 바탕이면 스크롤바도 어두운 판(`DarkMode_Explorer`).
- 단추 높이 32, 최소 폭 88(글 + 36), 글 13 굵게, 사이 8, 위 18, 아래 20, 모서리 `radius_sm`. 오른쪽 끝이 주 동작
  (PR 만들기·믿기: `danger` 채움·흰 글, 올리면 흰색 12% 섞기, 누르면 검정 15%), 그 왼쪽이 기본 동작(나중에·취소: `surface_active`
  `raised_on` 테두리 단추, 테두리 `edge_on`), 셋째 단추(버리기)는 그 왼쪽에 같은 테두리 단추. 꺼진 주 동작은 `text_mute` 25%
  섞은 판에 `text_mute` 글. 초점은 `accent` 2px 고리.
- 키: Enter 는 늘 기본 동작(나중에·취소) — 터미널에서 치던 Enter 가 새도 승인이 나가지 않는다. Esc·닫기는 결정 없이 닫는다
  (PR 요청은 「나중에」와 같다). Tab·Shift+Tab 은 원문 칸 → 주 동작(켜졌을 때) → 기본 동작 → 셋째 단추를 돈다. 처음 초점은 기본 동작이다.

### 에이전트 알림 판정

사람을 부르는 것은 두 가지다 — **고를 것**(승인 기다림 · 질문 기다림)과 **끝남**(2026-11-13 「진짜 완료알림이나 진짜 내가
선택해야하는거만」). 둘 다 앱이 스스로 안다. 승인·질문은 칸의 연결 mod 가 알리고, 끝남은 아래 「정말 다 끝남」 중 **사람이 그 칸에
직접 시킨 말 뒤의 첫 끝**이다. 그 칸을 보고 있으면 울리지 않는다. 전에는 세션이 `kasaterm-cli done` 으로 보고한 끝만 울렸는데,
깜빡하고 안 부른 끝은 알림이 없었다(2026-12-30 「done 걷어내줘」). 옛 지침으로 뜬 세션이 부르는 `done` 은 받아만 준다.

- **시킨 말**은 그 칸 기록에서 사람이 넣은 마지막 말이다(`transcript::asked` — Claude 의 `origin.kind = "human"`, Codex 의
  사용자 메시지 중 `⟦이름⟧` 머리가 없는 것). 다른 칸의 쪽지·소환 브리프·완료 통보로 선 턴의 끝은 칸 반짝임·읽지 않음만 세운다 —
  그 결과는 시킨 칸이 보드(`finished`·`board --wait`)에서 본다. 한 번 울린 말은 다시 울리지 않는다.
- **막힘**은 따로 가르지 않는다. 알림 글이 학생의 마지막 답 첫머리라 「다 했어요」인지 「이것 좀 정해 주세요」인지 그 글이 말한다.
  지침(`skills/kasapane/SKILL.md`)이 마지막 답을 결과부터 쓰게 한다.
- 저절로 안 풀리는 오류·한도·세션 팅김은 기본값에서 칸 반짝임·읽지 않음만 세우고 알리지 않는다(2026-11-19 「학생이 직접
  보내는 것만, 오류 같은 알림 말고」 — 하루 125건 중 12건이 「오류로 턴이 끝남」·「API Error 502」였다).
- 글 없는 질문 기다림(「답 기다림」)은 기록의 질문 글보다 먼저 서서 같은 질문이 두 번 울렸다 — 8초 붙들었다가 글 있는 질문이 오면
  그쪽 하나만 울린다(`chrome.rs flush_held_question`).
- 데스크톱 OS 알림과 폰 푸시가 같은 판정과 같은 말을 쓴다(`kasa_agents::ring`). 이 기기 칸의 판정 사건에서 폰·데스크톱 발송이
  갈라지며 데스크톱의 설정은 그 기기에서 적용한다. 까닭: 턴이 끝날 때마다 울리니 백그라운드 작업을 기다리며 턴을 몇 번이고
  끝내는 학생 때문에 정작 봐야 할 승인·완료가 묻혔고, 데스크톱과 폰이 서로 다른 규칙이라 한쪽에만 오는 알림이 생겼다
  (2026-11-13 「내가 봐야 할 것만 알림 받고 싶고」).
- 「정말 다 끝남」은 정상 종료(Claude 연결 모듈의 `answer`, Claude 기록의 `end_turn`, Codex 기록의 `task_complete`)가 현재 세션에
  속하고, 그 칸에 도는 백그라운드 셸·하위 에이전트(백그라운드로 띄운 것 포함)·모니터가 없고, 마지막 턴이 스스로 깨어날 예약
  (`ScheduleWakeup`·`CronCreate`)을 걸지 않았고, 오류·미답 질문이 없는 채로 **5초** 유지될 때다(`ring::SETTLE`). 응답 하나의
  끝이지 프로젝트 전체의 성공 판정이 아니다.
- 남은 일(백그라운드·질문·예약)이 있는 동안 끝은 기다렸다가 다 걷힌 순간 한 번 울린다. 그 사이 다음 턴이 서면(통보로 깸) 그 턴의
  끝 하나만 울린다. 오류 난 끝은 버린다.
- 잔걸음은 하나로 묶는다. 일하는 중에 종료 열쇠가 없어지면(Stop 훅이 이었거나 다음 턴이 섰다) 앞의 끝은 마지막 끝이 아니고,
  5초 안에 다시 끝나면 마지막 끝만 울린다. 조용해진 뒤 옛 열쇠가 다시 보여도 새 끝이 아니다.
- 모니터의 사건 통보(`<event>`)는 모니터의 끝이 아니다. board 감시·학생 기다리기 모니터는 작업으로 치지 않는다.
- 스스로 깨어날 예약은 하네스 기록의 마지막 턴에서만 본다 — 깨어나면 새 턴이 서므로, 예전 턴의 예약까지 보면 예약을 다 쓴 뒤의
  진짜 끝을 못 울린다. 카사텀 예약(`schedule`)은 사람이 건 알림이라 보지 않는다.
- 저절로 안 풀리는 오류는 칸에만 보인다(반짝임·읽지 않음). 하네스가 스스로 다시 시도하는 오류는 120초 붙들었다가 그대로면
  표시하고, 한도·잔액처럼 사람이 손써야 풀리는 것은 바로 표시한다. 오류의 데스크톱 알림·소리는 설정에서 켤 수 있다.
- 팅김: 일하거나 사람을 기다리던 하네스가 사라져 셸만 남으면(`agent_state::resolve` 의 shell) 같은 칸 표시를 세운다
  (`agent_transitions` `CRASHED`). 쉬던 칸을 끝낸 것(`/exit`·Ctrl-C 두 번은 쉬는 중을 거친다)은 사람이 끝낸 것이라 표시도 없다.
- 출력이 조용해짐, 압축 종료, 사용자 중단, 한도 종료, Stop 훅 호출만으로는 완료를 알리지 않는다.
  다시 시작한 앱의 과거 종료나 종료 근거를 보내지 않는 원격 기기의 `idle`도 완료로 추측하지 않는다.
- 관찰 단위는 바깥 칸이 아닌 실제 PTY·세션이다. 탭 전환으로 다른 탭의 상태·이름·읽음 처리가 섞이지 않는다.
- Codex 질문은 `request_user_input`의 미응답 호출, `request_user_input_async`의 접수 확인과 실제 답변을 구분한다.
  비동기 접수(`accepted`)는 답변이 아니며, 질문 ID별로 한 번 알린다. 작업을 계속하는 비동기 질문은 작업 상태를 강제로 멈추지 않는다.
- 셸의 OSC 알림(`to ..` 예약 등)은 데스크톱에 전달한다. 턴과 승인 대기의 상태는 이어진다.
- 다른 기기 칸의 끝남은 원본이 `/term/panes` 행에 싣는 `response_end`(같은 판정 스냅샷의 세션 신원·정상 종료 열쇠·쉼·
  오류·백그라운드·미답 질문·스스로 깨어날 예약·사람이 시킨 말의 열쇠 `asked`)로만 판정한다. 받는 기기는 기기 경로·surface_key·세션 신원별로 원격 관찰자 하나에서 같은 규칙(첫 관측·지난 종료·세션 교체 무음)을
  적용하고, 유지 확인도 캐시 재사용이 아니라 새로 읽은 표본으로 한다. 이 기기에 맡긴 폰으로 가는 다른 기기 칸 알림(`push_loop`)도
  같은 규칙이다.
  끊겨 낡은 캐시와 이 필드를 모르는 이전 버전 원본은 증거가 없어 무음이다 — 원본과 보는 기기 둘 다 새 버전이어야 뜬다.
- 원격 완료는 그 칸을 비추는 거울이 있으면 거울 칸에 로컬과 같은 반짝임·만세·읽지 않음을, 없으면 원격 목록의 읽지 않음을
  세운다. 열린 거울과 원격 목록은 같은 관찰자를 써서 한 응답에 알림은 한 번이다. 다른 기기 방을 열면 그 방의 깜빡임이 멈추고,
  읽지 않음은 원본 신원에 남기고 거울에도 표시하여, 읽기 전에 거울을 닫아도 사라지지 않는다. 본기기처럼 그 칸을 보는 순간
  함께 걷히고 새 완료는 다시 깜빡인다. 목록 줄도 완료는 `accent` 2초, 승인 대기는 `attention` 1초로 구분한다.

### 하단바 계정 메뉴

- 폭 324px, 계정당 46px. 첫 줄에는 계정 이름과 사용 중 표시, 둘째 줄에는 로그인 상태와 5시간·주간 사용률을 표시한다. 보이는 계정이 많아지면 목록만 스크롤한다. 모델별 한도와 초기화 시간은 코딩 에이전트 설정에서 확인한다.
- 설정에는 Claude 로그인 만료일과 재로그인 필요 여부를 사용량과 구분해 표시한다. 만료일이 확인되지 않은 경우도 문구를 남긴다.
- 초기화권은 목록 아래에 고정한다. 맨 아래 한 줄에서 설정과 버전 번호를 각각 누를 수 있다. 버전 번호는 이 기기의 업데이터를 확인하고, 업데이터가 없는 버전은 까닭을 알리고 릴리스 페이지를 연다.

### 새 버전 — 설정 줄·위쪽 알림·하단바 (`update_card.rs` · 맥 `macos_ui/notice.rs`)

다른 터미널(Rex 1.0.1)의 업데이트 흐름에 맞췄다(2026-12-17). 설정 General 카드는 55fps 로 재었고, 그 앱의 그림·코드·문구는 옮기지 않는다.
기본은 저절로다 — 뒤에서 받아 두고, 창이 하나도 안 보일 때 다시 켜서 갈아 끼운다. 사람에게는 눌러야 할 때만 묻는다.

- 세 자리가 같은 단계(`Stage`)와 같은 말(`content`)·같은 동그라미를 쓴다.
  - **설정 「앱 일반」 맨 위 줄**(`settings_content`·`paint_row`, 높이 64) — 늘 선다. 앱 아이콘 32 · 제목 13.5 굵게 · 설명 11.5 `text_dim`
    (주의면 첫 줄 `attention`) · 오른쪽 단추(`CTL_H`). 아무 일이 없으면 「최신 버전이에요 · v0.2.x · 3분 전 확인」, 손수 구운 버전은 동그라미 없이
    「손수 구운 버전이에요」. 확인하는 동안 「지금 확인」은 흐려지고 그 왼쪽에 16pt 바퀴살이 돈다.
    맥 AppKit 설정 창은 같은 `settings_content` 를 알림 카드 줄(아이콘 40·시스템 진행 표시·시스템 단추)로 그린다 → B 절 「설정 창」 「새 버전 줄」.
  - **창 위쪽 가운데 알림**(`notice_content`) — 제목줄 아래 8, 폭 최대 540·높이 54 알약. 아이콘 26 · 제목 13 굵게 · 설명 한 줄 11.5 ·
    단추(작게) · ×. 사람이 눌러야 할 때만 선다: 자동 받기를 끈 기기의 찾음·준비됨, 자리를 비웠는데
    끊길 일 때문에 못 켰을 때(무엇이 끊기는지 이름을 싣는다), 다시 켜기가 안 끝남·실패([다시 시도]로 확인부터 다시 — 릴리스 페이지로 내보내지 않는다), 바뀌었어요(6초). 계정 메뉴·앱 메뉴(OS 메뉴 막대)의 「업데이트 확인」과
    알림의 단추로 시작한 흐름은 결과까지 알림이 말한다(쉴 때를 기다리던 준비된 버전, 전에 숨긴 알림도 다시 선다) — 빠른 확인은 「찾는 중」을 번쩍이지 않고 결과를 바로 보인다. 「나중에」「닫기」는
    ×와 위로 밀기가 한다(그 단계 동안 숨는다, 찾은 판이면 「나중에」). 맥은 AppKit 부품(재질 popover·테 `separatorColor`·시스템 단추·
    시스템 진행 표시·SF Symbol), Windows 는 같은 배치를 wgpu 로 그린다.
  - **하단바 「기기 · 업데이트」** — 확인·받는 중이면 상태 점 자리에 같은 동그라미가 돌거나 차고(칩 글자색), 판의 「이 기기」 아래는 설정과
    같은 줄(단추는 주 단추 하나)이다.
- 동그라미(배지): 앱 아이콘 오른쪽 아래, 지름은 아이콘의 절반, 아래 판 색 1.5 테로 오려 낸 듯. 최신·바뀜 초록 체크, 확인·설치 중 바퀴살
  (바탕보다 조금 밝은 무채색 원 위, 8살 0.8초 한 바퀴), 받는 중·푸는 중 물이 차오르는 물방울(수면이 단계마다 일렁인다, `raindrop`. 끝을 모르면 바퀴살), 새 버전 있음
  강조색 아래 화살표, 준비됨 강조색 돌림 화살표, 못 함 주의색 느낌표.
- 움직임(위 「실측」 표): 제목·설명·단추는 제자리에서 교차한다 — 바쁜 쪽으로 갈 때 스프링 0.37초, 가라앉을 때 0.55초. 배지는 바쁜 쪽으로
  갈 때만 100ms 로 먼저 바뀐다. 받은 양처럼 같은 단계 안의 숫자는 교차 없이 고쳐 쓴다. 알림은 위에서 내려오며 떠오르고(0.37) 위로 밀려
  올라가며 흐려진다(0.55). Rex 의 위쪽 알림은 재지 못했다(⌘W 로 닫은 탭에 알림이 안 떴다) — 같은 토큰을 쓴다. 동작 줄이기면 모두 바로
  서고 바퀴살은 멈춘 한 장이다.
- 키보드로는 누를 수 없다. 타자 중 Return 이 「다시 켜기」를 누르면 앱이 꺼진다.
- 다시 켜기: 준비된 버전은 「다시 켜기」와(맥) 「쉴 때 다시 켜기」를 낸다. 끊길 일(앱이 직접 쥔 셸에서 일하거나 사람을 기다리는 학생·도는 명령,
  저장 안 한 문서 — 앱 밖 프로세스가 쥔 셸과 다른 기기 칸의 거울은 다시 켜도 그대로라 세지 않는다)이 있으면 2초마다 다시 재어 첫 줄에 이름을 싣고 단추가 「그래도 다시 켜기」다. 「쉴 때」를 고르면 알림이 숨고
  설정 줄이 「쉴 때 v… 으로 다시 켜요 · 기다리는 일」을 말한다. 저절로 다시 켜기의 조건은 [automatic-preview-updates.md](automatic-preview-updates.md)
  「처음 한 번: 받는 기기」.
- Windows 도 화면 서비스가 설치를 맡아 주면 맥과 같다. 깔린 뒤 다시 켜기만 남으면 알림이 「새 버전 v… 다시 켜기 대기 중 · 설치는 끝났어요. 다시 켜면 바뀌어요.」다. 서비스가 못 맡으면 저절로 다시 켜지
  않고, 준비되면 알림이 「다시 켜기 뒤 관리자 확인을 누르면 바뀌어요」라고 묻는다.
> 바뀜(2026-12-17): 그 전에는 오른쪽 아래 「새 버전 카드」(폭 360, 복원 카드 위 층)가 찾음·받는 중(진행 막대)·준비됨·바뀌었어요를 모두 세웠다.
> Rex 처럼 「준비됐어요」 같은 카드가 저절로 뜨지 않게 하라는 지시로 걷고, 위쪽 알림은 사람이 눌러야 할 때만 세운다.

### 링크로 보기 (`share.rs` · `statusbar/share.rs` · 폰 `screens/share_page.dart` · [share-link.md](share-link.md))

- **허락 알림** — 새 버전 알림과 같은 위쪽 알림이다. 제목은 「폰에 뜬 숫자가 47 맞나요?」, 설명은 「아이폰 · 사파리 · 이 컴퓨터 전부」, 단추는
  거절·보기만·답하기까지. 숫자를 제목에 두어 맞춰 보지 않고 누르는 것을 줄인다. ×는 거절이다. 다른 앱을 보고 있으면 OS 알림이 부른다.
- **칸 표시** — 보여 주는 칸의 본문 오른쪽 위에 알약 하나. 보는 중이면 주의색 점과 「폰에서 보는 중」, 링크만 열려 있으면 흐린 점과 「링크 열림」.
  칸 머리를 숨겨 두었어도 보이게 본문 위에 두고, 찾기 띠가 서면 그 아래로 내려간다.
- **판** — 표시를 누르면 그 자리에 하단바 판과 같은 부품으로 선다. 폰 이름, 「보는 중 · 이 칸만 · 52분 남음」, 스위치 둘(답하기, 셸 입력·승인), 닫기.
  허락하기 전에는 스위치 대신 알림과 같은 단추 셋이다.
- **폰** — 앱의 허브와 칸 화면 그대로다. 못 하는 단추는 흐리게 두지 않고 세우지 않는다. 칸 닫기 자리에 「보기만」 알약이, 입력줄 자리에 「답하려면
  컴퓨터에서 켜 주세요」가 선다. 기다리는 동안은 숫자만 크게 두고, 끝난 뒤에는 까닭(닫힘·다른 폰·거절·못 닿음)과 할 일을 두 줄로 말한다.

### 새 기기 허락 (`join.rs` · 폰 `screens/device_join.dart` · [device-join.md](device-join.md))

- **알림** — 링크로 보기의 허락과 같은 위쪽 알림이다. 제목은 「「거실 PC」 기기가 들어오려고 해요」, 설명은 「컴퓨터 · 내가 로그인한 기기면 허락해 주세요」, 단추는 거절·허락.
  ×는 거절이 아니라 나중에다 — 답은 설정 「연결 기기」에 남는다. 폰이 링크 허락을 기다리면 그 물음이 먼저다.
- **폰** — 기다리는 동안은 손 그림 판, 「허락을 기다려요」, 누구에게 물었는지 한 줄. 켜진 컴퓨터가 없으면 「회사 맥북에서 카사텀을 켜 주세요」로 바뀐다.
  들이는 쪽은 승인 요청과 같은 위쪽 띠(`TopBanner`)를 누르면 확인 창이 뜬다.

### 본진 (`home_base.rs` · 폰 `DeviceDetailScreen` · [home-base.md](home-base.md))

- **설정 「연결 기기」** — 본진 묶음이 「내 기기」 위에 선다. 고른 컴퓨터의 색 판·이름, 「늘 켜짐 · 밖에서 닿음」, 「바꾸기…」. 못 쓰게 된 본진(꺼짐·안 닿음)만 설명이 빨갛다.
  컴퓨터가 한 대뿐이거나 관문이 본진을 모르면 묶음도 없다.
- **고르는 시트** — 하나만 고르는 동그라미 줄(`popover::Row::radio`)에 기기 아이콘·이름·형편을 적고, 가장 나은 하나에 「추천」을 단다. 못 고르는 줄은 까닭만 주의색으로 남긴다.
  아래에 「본진은 전해 주기만 해요. 화면 내용은 못 봐요」, 단추는 나중에(또는 취소·본진 안 쓰기)·다시 재기·본진으로 하기. Windows 는 줄 아래에 펼친다.
- **기기 줄** — 본진에는 상태 뒤에 「· 본진」, 본진을 거쳐 온 기기는 「본진을 거쳐 연결됨」. 하단바와 기기 판은 「본진 거침 12ms」.
- **알림** — 컴퓨터가 둘 넘게 이어졌는데 본진이 없으면 한 번만 「본진을 골라 볼까요?」. ×도 「괜찮아요」와 같다. 폰의 답·새 기기 허락이 먼저다.
- **폰** — 기기를 누르면 그 기기 페이지가 열린다: 이어진 길, 「본진으로 쓰기」 스위치(못 쓰면 까닭), 「이 기기 끊기」.

### 입력칸 키 (`lineedit.rs`)

- 앱의 한 줄·여러 줄 입력칸(방 이름 · git 커밋 · 파일트리 검색·이름 · 웹 주소·찾기 · MCP 추가 · 설정 칸)은 같은 편집기를 쓴다.
  키는 macOS 표준 그대로다. 다른 OS 는 ⌘ 자리를 Ctrl 이 맡고 낱말 이동도 Ctrl+←→ 다.
  - ⌥←→ 낱말, ⌘←→·Home·End·⌃A·⌃E 줄 처음·끝, ⌃B·⌃F 한 글자. ⇧ 를 더하면 고른다. 고른 채 ←→ 는 그 끝으로 접는다.
  - ⌫ 한 글자, ⌥⌫ 낱말, ⌘⌫ 줄 처음까지, ⌦·⌃D 앞으로, ⌥⌦ 낱말, ⌃K 줄 끝까지. 고른 것이 있으면 그것만 지운다.
  - ⌘A 전부, ⌘C·⌘X 고른 글, ⌘V 붙이기(한 줄 칸은 줄바꿈을 빈칸으로 접고 꼬리 줄바꿈은 버린다), ⌘Z·⇧⌘Z 되돌리기·다시.
    이어 친 글자는 한 번에 물린다. 설정 칸의 ⌘Z 는 지금처럼 칸을 연 때 값으로 돌린다.
  - 고른 채 치면 바꿔 쓴다. 편집기가 모르는 ⌘·⌃ 조합은 칸이 삼킨다(셸로 새지 않게).
- 방 이름은 Finder 처럼 이름 전체를, 파일 이름은 확장자 앞까지 고른 채 연다.
- 방 이름 편집은 로컬·원격·상단 탭 모두 같은 입력칸이다. 글자 위치 클릭·드래그 선택·Shift 클릭을 지원하며,
  I-beam과 얇게 깜빡이는 캐럿을 쓴다. 긴 이름은 말줄임 대신 커서 위치로 가로 스크롤한다.
  Enter·바깥 클릭은 확정, Esc는 취소한다. 조합 중 바깥 클릭도 현재 커서·선택 자리에 한글을 확정하고 원래 클릭을 이어 처리한다.
- 한글을 조합하는 동안 ⌫는 마지막 입력 한 번만 되돌린다. 복합 모음은 `되 → 도`, 겹받침은 `맑 → 말`로 줄인다.
  한 키로 입력한 `ㅐ·ㅔ·ㅒ·ㅖ`와 Shift 쌍자음은 한 번에 지운다. 조합이 비었을 때만 본문 지우기로 넘긴다.
- Claude·Codex 터미널 입력칸의 조합 글자는 화면 사본에 삽입해 뒤 문장을 밀어낸다. 줄 끝은 넓은 글자를 나누지 않고 접으며,
  아래 테두리·상태줄은 유지한다. 조합 중인 글자만 밑줄로 구분하고, 확정 전에는 PTY 초안에 빈칸이나 지우기를 보내지 않는다.
- 고른 범위 바탕은 `accent` 알파 0x48(`BAND_ALPHA`), 높이 글자+4. 조합 중인 한글이 있으면 그리지 않는다.
- 설정·첫 실행 입력칸의 조합 글자도 커서 자리에 끼워 뒤 글자를 밀어낸다. 빈 칸의 예시 글은 조합이 시작되면 감춘다 — 덮어 그리면 Windows 한글 IME 로 친 첫 글자가 예시와 겹친다.
  설정 칸에 들어설 때의 「칸 전체 선택」(알파 42, 칸 전체)은 그대로고, ⇧ 로 줄이기 시작하면 이 바탕으로 바뀐다.

### 칸 머리 탭 띠 (`render.rs draw_pane_tabs` · `tab_list.rs`)

바뀜(2026-12-17): 맥의 「+N」 탭 목록은 단추에 붙는 NSPopover 다 — 지금 탭은 굵게(왼쪽 강조 막대 없음), 휠 대신 판 안에서 굴린다 → B 절 「팝오버·확인」.

2026-12-16 다른 터미널과 나란히 놓고 고른 것: 활성 칸 표시, 분할 시 모든 칸에 머리, 탭 프로그램 아이콘, 넘친 탭 수·목록,
덜 상자 같은 탭.

- 머리 높이 34. 기본 「칸을 나눴을 때」 방식에서 둘 이상으로 나뉜 방의 칸은 탭이 하나여도 머리를 세운다(`PaneState::in_split`,
  `header_by_mode`) — 머리 없는 칸은 나뉜 방에서 이름도 닫기도 안 보였다. 나뉘지 않은 칸은 손잡이만 두고, 「숨김」은 나뉘어도
  세우지 않는다. 표시는 렌더 시작과 PTY 크기 맞춤에서 배치 나무로 다시 매기고, 바뀌면 그 자리에서 PTY 행 수를 다시 맞춘다.
- 탭 알약은 띠 위아래 4 를 띄운 높이 26, 모서리 `radius_sm`, 띠 왼쪽 8, 탭 사이 6, 폭 56~320. 탭 사이 세로선과 띠 윗선은
  두지 않는다 — 탭 하나하나가 상자로 읽혔다. 머리와 본문 사이에는 `border` 1px 한 줄(지금 탭 자리만 비운다).
- 지금 탭은 칸 몸과 한 판이다(`render::draw_tab_join`) — 알약 대신 머리 자리(`tab_head_span`: 알약 둘레 4, 맨 앞 탭이면 띠
  왼끝까지, 띠 위끝부터 밑까지)를 `pane_bg` 로 칠하고 위 모서리만 칸 모서리처럼 둥글린다. 그 밑의 머리줄 선과 강조색 밑줄은
  없다 — 탭과 몸 사이 경계를 허문다(2026-12-22 「경계를 허물어」). 글자가 어느 칸으로 갈지는 초점 윤곽의 머리가 말한다.
  호버한 탭은 `surface_hover` 판. 끌어 옮기는 탭은 아래 「탭·칸 끌기」를 따른다. 별도 창 띠는 옛 알약(초점이면
  `raised_on(header_bg, true)` 판 + `accent` 2px 밑줄)을 그대로 쓴다.
- 탭을 위에 둔 배치의 지금 방 탭도 그 밑 칸과 한 판이다(`render::RoomJoin`, 2026-12-22 「탭 헤더 안 합쳐진 건 뭐야」). 알약 둘레 4 에서 칸 윗변까지 그
  칸 윗부분 색(머리가 있으면 `header_bg`, 없으면 `pane_bg`)으로 내려오고 칸 테두리가 탭을 돌아 나간다. 강조색 윗줄은 없다. 탭이 칸 사이 틈에 걸치거나
  숨긴 도구 막대가 잠깐 떠 있을 때는 이을 칸이 없어 옛 알약(`surface_active` + `accent` 윗줄)이다.
- 초점이 머리 없는 칸에 있으면 어느 머리도 지금 칸 강조를 받지 않는다. 첫 머리에 강조를 빌려 주던 때는 위 칸이 초점을
  가진 것처럼 보였다.
- 분할한 방의 초점 칸은 칸 테두리(1.5, 확대는 2)를 두른다. 자동 색은 학생 칸이면 학생 색, 그 밖은 `accent` — 셸 칸이 무테두리이던
  때는 분할한 방에서 초점이 안 보였다.
- 초점 테두리는 지금 탭이 머리처럼 솟은 한 윤곽이다(`render::draw_head_ring`) — 칸 몸과 지금 탭만
  감싸고, 머리줄의 나머지(다른 탭·「+」·오른쪽 단추)는 밖에 둔다. 머리 윗변은 칸 윗변에, 모서리는 칸 모서리 둥글기에 맞추고 탭
  알약 둘레를 4 띄워 감싼다. 맨 앞 탭이면 머리 왼변이 칸 왼변과 한 줄로 잇는다. 머리 없는 칸·지금 탭이 띠 밖으로 밀린 칸은
  칸 전체를 두른다(2026-12-22 「헤더 탭이랑 창까지만 머리 튀어나오게」).
- 탭 폭이 64 이상이면 이름 앞에 표를 단다(이름과 사이 4, `render::draw_tab_mark`). 사이드바 목록 줄과 같은 차례로 고른다
  (2026-12-17 「탭 안에 Claude Code 면 아이콘 자리에 캐릭터 얼굴」).
  - 캐릭터가 앉은 하네스 탭(claude·codex·agy 모두)은 그 캐릭터 얼굴 20(`TAB_FACE`) — 알약 26 안에 위아래 3. 아이콘 크기 16 으로는
    얼굴이 안 읽혔고, 20 은 사이드바 목록 줄 얼굴과 같은 크기다.
  - 캐릭터 없는 하네스 탭은 하네스 로고 16(`sprites::draw_harness_logo` — 순번색, 사이드바 줄과 같은 탭 키라 같은 탭은 같은 색).
  - 그 밖의 터미널 탭은 그 탭에서 도는 프로그램의 아이콘(`pane_program.rs` 의 표 — 사이드바 줄과 같은 판정, 뒤 탭까지 묻는다),
    웹 `globe`·문서 `file-text`·이미지 `image`·다른 기기 화면 `monitor`. 아이콘은 기본 `text_dim` 단색이고 「탭 아이콘에 색 사용」이 고른 자리면
    종류색. 얼굴·로고는 이 설정과 상관없이 제 그림·순번색이다.
  - 「프로그램과 폴더로 이름 짓기」(`prefer_generated_titles`, 기본 끔)를 켜면 셸이 정한 제목(OSC) 자리에 `vim · kasaterm` 을 넣는다. 프롬프트에 선
    셸은 폴더만 쓴다. 제목을 받는 자리(`App::refresh_generated_titles`) 하나에서 갈아 끼워 탭·칸 머리·사이드바·보드·폰이 같은 이름을 본다. 0.7초를
    버틴 명령만 이름이 된다 — 프롬프트가 부르는 `git` 에 이름이 번쩍이지 않게. 직접 붙인 이름, 하네스 탭의 대화 제목, 거울 탭은 그대로다.
  - 거울 탭은 원본이 `/term/panes` 에 실은 이름·하네스로 고른다(`display_tab_char`·`App::tab_harness`) — 이쪽 PTY 는 원본에 붙은
    통로라 이쪽 프로세스로는 하네스가 안 보인다. 사이드바 줄도 같은 값을 써 거울 칸 줄에 로고가 선다.
  - 셸이 첫 프롬프트를 내기 전(0.4~15초)의 이름 「셸 준비 중」은 흐린 글자 위로 빛줄기가 1.5초에 한 번 왼쪽에서 오른쪽으로 지나간다
    (`shell_loading::draw_waiting_text`, 폭 16). 이름 앞에서 돌던 반원 글자(◐◓◑◒)를 걷었다(2026-12-22) — 이름과 표 사이에서 뜻 없이 돌았다. 창 가운데
    제목도 같다. 동작 줄이기면 멈춘 글이다.
  - 탭이 일하는 중이면 그 탭의 얼굴은 걷고(`draw_student_walk`, 같은 상자) 로고는 일하는 움직임(스파크·빛줄기)이다 —
    사이드바 줄과 같은 규칙. **뒤 탭도 저마다 걷는다**(`TabMark::busy`) — 상태 판정이 뒤 탭을 PTY 번호로 따로 하므로, 보이는 탭
    하나만 보던 때는 일하는 뒤 탭이 서 있다가 누르는 순간 걸었다(2026-12-22). 「+N」 탭 목록도 같다. 기다림은 얼굴에 겹치지 않는다.
    배치도 칸 테두리와 사이드바 줄 띠가 이미 말하고, 같은 뜻을 머리에 한 겹 더 칠했다 되돌린 기록이 있다(「칸 vs 머리 점」).
- 탭이 다 안 들어가면 통째 탭만 이어 놓고 마지막 보이는 탭 뒤에 「+N」 단추(N = 숨은 탭 수)를 둔다. 이때 보이는 탭의 최소 폭은
  96 이다 — 56 짜리를 늘어놓으면 아이콘도 이름도 안 보였다(「D…」). 높이 26, 모서리
  `radius_sm`, 「+N」 글 14 `text_dim` + `chevron-down` 12. 폭은 탭 수 자릿수로 미리 잰다 — 휠로 넘기는 동안 단추 폭이
  흔들리지 않는다. 휠은 띠를 한 탭씩 넘긴다. 양끝 화살표만 있던 때는 몇 개가 숨었는지도, 숨은 탭으로 바로 가는 길도 없었다.
- 「+N」 을 누르면 단추 아래 4 에 탭 목록을 연다. 단추 왼쪽 끝에 맞추고 창 가장자리 8 안으로 당긴다. 판 `surface_active`
  모서리 `radius_md`, 안 여백 4, 줄 32, 폭은 이름 폭에 맞춰 200~320. 줄마다 아이콘 16(왼쪽 12) + 이름(사이 8), 지금 탭은
  굵은 `text` 와 왼쪽 2px `accent` 막대. 표는 띠와 같은 것(`draw_tab_mark`)이고, 얼굴이 한 줄이라도 서면 표 열을 20 으로 넓혀
  아이콘은 그 열 가운데에 놓는다 — 이름 시작이 줄마다 같다. 줄을 누르면 그 탭으로 가고 칸에 초점이 간다. 밖 누름·Esc·단추 다시 누름은 닫기만
  한다. 높이가 모자라면 보이는 줄만 놓고(지금 탭이 가운데) 휠로 넘기며, 더 있는 쪽에 `chevron-up`/`chevron-down` 12 를 단다.
  별도 창의 탭 띠는 목록 없이 휠로만 넘긴다.

### 칸 머리 조작

- Windows에서 사람이 새 방·분할 칸·셸 탭을 만들면 설치된 셸 선택판을 연다. 현재 탭의 셸을 먼저 고르고,
  방향키·휠로 선택, Enter로 생성, Esc·바깥 클릭으로 취소한다. 선택판 입력은 터미널로 전달하지 않는다.
  각 탭의 실행 셸을 복원 기록에 저장하며, 현재 기본 셸이 바뀌어도 그 탭은 고른 셸로 복원한다.
  실행 파일이 사라진 경우에는 기기의 기본 셸을 쓴다. 기존 작업의 셸 변경은 새 탭을 여는 방식이다.
  원격 칸·tmux와 자동화 API는 원래 생성 경로를 유지한다.
- 셸 선택판은 최대 280px, 제목 32px·행 36px다. 제목줄과 상태줄 사이 가운데에 두고 그 사이에 드는 행만 그리며
  같은 영역만 클릭받는다(`shell_picker::place`). 판의 제목·테두리를 눌러도 닫지 않고, 판 밖을 누르면 닫는다.
  목록이 길면 방향키·휠 선택을 따라 보이는 행이 바뀐다.
- 칸 머리의 압축·재시작·codex 칩은 실제로 그릴 오른쪽 단추 무리의 폭(터미널 셋, 그림·웹 넷, ⋮ 하나, 문서 도구) 왼쪽에서 시작한다.
  단추 수를 넷으로 어림하던 때는 셋뿐인 터미널 칸에서 칩이 「새 창」 단추에 걸쳤다.

- 점 세 개 손잡이의 22×22 버튼 영역을 더블클릭하면 칸을 작업 영역에 확대하고, 다시 더블클릭하면 되돌린다.
  점을 드러내는 상단 호버 띠는 확대 클릭 영역이 아니다.
- 탭이 보일 때는 실제 탭 영역의 더블클릭으로도 확대·복원한다.
- 헤더의 빈 공간은 더블클릭해도 확대하지 않는다. 누르기는 초점·탭 전환, 드래그는 칸 이동·탭 재배치만 한다.

#### 탭·칸 끌기 — 놓을 자리를 실제 모양으로 (`render::Landing`)

파란 삽입 막대와 반투명 판은 쓰지 않는다. 놓으면 될 모양을 놓기 전에 그대로 보여 준다(2026-12-22 「옮길 때 파란색 그거 말고
실제로 옮겨지게」).

- 탭을 띠 위로 끌면 그 띠가 손에 든 탭 폭만큼 벌어지고 탭은 그 틈에 앉는다. 떠나온 자리는 접힌다. 놓일 순서는 벌어지기 전
  띠 자리로 잰다 — 벌어진 띠로 다시 재면 틈이 커서를 피해 달아난다. 커서를 따라 띠 위를 미끄러지게 두었을 때는 틈이 끝에
  벌어진 채 알약이 옆 탭을 덮었다.
- 탭을 다른 칸 본문의 가장자리 쪽으로 끌면 그 칸이 실제로 갈라지고, 빈 새 칸 머리에 그 탭이 선다(칸 움직임 스프링을 탄다).
  그리기에만 쓰는 나무라(`DRAG_SEAT` 잎) 놓기 전까지 PTY 크기·세션·거울·소켓은 이 모양을 모른다. 갈라 보이는 동안 탭 띠
  눌림 자리는 지난 장면 것으로 둔다 — 비켜 선 띠가 커서 밑으로 오면 놓일 자리가 띠로 바뀌었다 돌아오며 깜빡인다.
- 다른 칸 본문 가운데에 놓으면 그 칸 띠 끝이 벌어져 탭이 앉는다. 칸 통째 끌기·탭 하나뿐인 칸 끌기는 배치 나무가 실제로
  재배치되는 길(`update_live_drag`) 그대로고, 가운데 넣기도 같은 틈을 쓴다.
- 놓으면 초점이 그 칸으로 가고 놓인 탭이 그 칸의 지금 탭이 된다 — 미리보기도 그 칸을 초점 칸으로 그려 몸과 이어진 머리와
  윤곽이 놓일 탭을 감싼다. 떠나온 칸은 윤곽을 내려놓고, 지금 탭이 들려 나갔으면 그 뒤 탭(끝이면 앞 탭)이 이어받는다. 틈만 벌리고
  윤곽은 옛 탭에 두었을 때는 놓일 탭이 칸 밖에 떠 있는 것처럼 보였다.
- 놓을 자리가 없으면(칸 사이·사이드바 위) 떠나온 탭은 흐리게 제자리에 남고, 손에 든 탭이 잡힌 자리 그대로 커서를 따라온다.
  손에 든 탭은 굵은 이름·× 이고, 놓일 자리에 앉으면 몸과 이어진 머리 위에 글만, 들려 있는 동안은 판·옅은 그림자·`border` 테를 단다. 칸을 잡아도 그 칸의
  지금 탭이 들려 따라온다 — 강조색 테두리 이름 알약은 걷었다.
- 창 맨 위 제목줄의 창 최대화·이동 동작과 명시적인 확대 메뉴·단축키는 유지한다.
- 확대하면 칸 오른쪽에 46px 띠가 선다(`zoom_strip.rs`): 맨 위 36px 단추가 원래 배치로 되돌리고, 그 아래 가려진 칸의 얼굴이 배치 나무의
  차례로 선다. 얼굴의 판·숨쉬는 색·걷기는 사이드바 칸(`room_row::cell`)과 같고, 상태 그림표는 부르거나 끝난 칸에만 붙는다. 올리면 왼쪽에
  이름이 서고, 누르면 확대가 그 칸으로 옮겨 간다. 다 못 서면 끝에 `+N`. 띠가 없으면 칸이 하나뿐인 방과 구별되지 않았다(2026-12-30).
- 확대 중 다른 칸으로 초점이 가면(미니맵·⌘[ ]·⌘⌥방향키·⌃숫자·알림·Info) 확대가 그 칸으로 옮겨 간다. 다른 방의 칸이어도
  확대 보기는 이어진다. 가려진 칸이 초점만 받으면 친 글자가 보이지 않는 칸으로 갔다(2026-10-19).
- 확대 중 분할하면 확대를 푼다(tmux 와 같다). 확대한 칸을 닫거나 다른 방으로 옮기거나 새 방을 열어도 푼다.
  확대 판정은 `live_zoom`(활성 방 트리에 살아 있는 leaf) 하나로 그리기·누름·PTY 크기가 같이 쓴다.

### 떠 있는 칸 (`auxterm/floating.rs`)

- 칸 머리·⋮ 메뉴의 띄우기(`external-link`, 「칸 띄우기」)는 맥에서 칸을 트리에서 들어 본창 안에 띄운다(Rex 의 Float Pane 흐름).
  남은 칸이 그 자리를 채운다. 떠 있는 칸은 제목 띠 없는 창을 본창의 자식 창으로 붙인 것이라 본창과 함께 움직이고 늘 그 위에 선다.
  셸·탭·입력·복원은 별도 터미널 창(`auxterm.rs`)과 같은 길이다. 다른 OS 는 옛 별도 창으로 연다.
- 처음 자리는 칸 자리 오른쪽, 넓이 45%·높이 60%, 위에서 남는 높이의 30% 내려온 곳이다. 앞서 띄운 칸이 있으면 28px씩 왼쪽 아래로 민다.
  끌어 놓거나 본창을 줄여 칸 자리를 벗어나면 마우스를 놓은 뒤 안으로 들인다.
- 머리는 36px — 왼쪽에 「학생 · 작업」(셸이면 탭 이름), 오른쪽에 띄우기(켜진 채, 「칸으로 되돌리기」)·접기(`minus`)·닫기(`x`).
  빈 자리를 끌면 창이 움직인다. 닫기는 칸 닫기 확인을 그대로 탄다.
- 되돌리기는 떠오르기 전 트리 자리(`PtyLayout::dock_spot` — 짝 가지의 잎·방향·앞뒤·비율)에 다시 꽂는다. 짝 가지 모양이 바뀌었으면
  남은 첫 잎 곁, 그마저 없으면 활성 칸 오른쪽이다. 탭에서 꺼낸 칸은 떠나온 칸 오른쪽으로 돌아간다.
- 접으면 창을 숨기고 칸 자리 오른쪽 아래(12px 안쪽)에 28px 알약(터미널 아이콘 + 이름, 최대 220px)을 오른쪽부터 6px 간격으로 세운다.
  알약을 누르면 같은 자리에 다시 펼친다. 사이드바 배치도의 별도창 칸을 눌러도 펼친다. 셸은 접힌 동안에도 돈다.
- 떠 있는 칸은 제 방이 보일 때만 선다. 떠 있는 칸에 초점이 가도 본창은 활성 모습(재질)을 지킨다.
- 복원 기록에 떠 있었는지·접혔는지를 함께 남긴다. 마우스 글자 고르기는 별도 창처럼 아직 없다.

### 다른 기기 칸에 파일 올리기 (`remote_drop.rs paint_card` · [remote-file-drop.md](remote-file-drop.md))

- 거울 칸에 놓거나 붙여넣은 파일을 올리는 동안 오른쪽 아래에 진행 카드를 세운다. 복원 카드 위 층이며 사이는 10px다.
  폭 360(좁으면 창 − 24), 높이 84, 안 여백 16, 모서리 `radius_md × 1.5`, 바탕 `surface_active`.
  첫 줄 「<기기>에 올리는 중」 14 굵게 + 오른쪽 끝 「끝낸 수/전체 수」 12 `text_dim`, 둘째 줄 「<지금 파일> · 보낸 양 / 전체」 12.5 `text_dim`,
  아래 5px 막대(`surface` 위 `accent`). 기기가 여럿이면 제목은 「다른 기기에 올리는 중」이고 수·양은 합친다.
- 누를 것은 없다. 0.3초 안에 끝난 묶음은 카드를 세우지 않는다. 다 올리면 걷히고 경로가 칸에 들어간다. 실패·폴더 거절은 OS 알림이다(앱 위 토스트는 없다).

### 복원과 보관된 칸

바뀜(2026-12-17): 맥의 시작 복원창은 본창 NSPanel 시트 한 장이다 — 얼굴 모음과 상세를 한 목록(방 묶음 체크 줄 + 작업 줄: 체크·얼굴·제목·탭·작업 폴더)으로 합쳤고 단추는 전체 선택·새로 시작·N개 이어가기, Esc 는 복원 보류 → B 절 「팝오버·확인」.

- 시작 복원창의 얼굴과 수는 같은 로컬 판정을 쓴다. 다른 기기 거울·단순 셸의 옛 캐릭터 이름은 얼굴로 표시하지 않으며, 로컬 탭과 별도창의 학생은 포함한다.
- 시작 복원창은 기본적으로 최대 560×324의 작은 얼굴 모음이다. 얼굴/종류 아이콘 아래 짧은 이름을 두고, 마우스를 올리거나 방향키로 고르면 아래에 작업 제목·종류·폴더를 미리 보여 준다. 얼굴을 누르면 체크 상태만 바뀌며 실행은 하단 「이어서 열기」에서 한다.
- 얼굴 칩은 폭 64, 간격 8, 프레임 56·얼굴 40·선택 표시 14다. 폭에 맞는 수만 놓고 넘치는 작업은 좌우 화살표로 넘기며 모든 얼굴을 직접 선택할 수 있다. 하단의 전체 선택·해제도 같은 체크 상태를 바꾼다. 키보드로 이동하면 초점 항목이 보이는 구간을 표시한다. 창 높이 312 미만에서는 칩 48×56·프레임 40·얼굴 28, 제목 42·상세 34·동작 36으로 줄인다.
- 보조 버튼 「상세」는 최대 620×620 안에서 방별 목록을 펼친다. 탭마다 제목·종류·작업 폴더·칸 번호를 확인하고 전체·방별·개별 선택한다. 돌아가기/Esc는 선택을 유지한 채 작은 얼굴 모음으로 돌아간다. 상세 선택의 제목 18pt, 방 머리 34·탭 행 76이며 목록만 스크롤한다.
- 양쪽 화면은 창 가장자리 16, 안 여백 24(폭 420 미만 16), 공통 26px 버튼을 쓴다. 상세 선택은 높이 480 미만에서 보조 설명을, 312 미만에서는 방 머리·하단 안내까지 접어 첫 작업을 보인다. 선택이 0개면 복원 버튼을 비활성화한다. 저장 시각은 전체 저장본의 시각만 표시한다.
- 방향키로 항목 이동, Space로 선택, Enter로 선택한 항목 복원, Tab/Shift+Tab으로 도구·하단 버튼을 이동한다. 작은 창의 닫기/Esc·새로 시작에서도 작업은 「복원 보류」로 보관하고, 선택하지 않은 탭도 같은 사유로 남겨 나중에 열 수 있다. 별도의 원격 복원 동작은 추가하지 않는다.
- 보관 사유는 「직접 숨김」·「자동 보관」·「복원 보류」·「보관됨」으로 구분한다. 이전 버전처럼 사유가 없는 기록을 사용자가 숨긴 것으로 추측하지 않는다.
- 「자동 보관」은 이 기기에서 도는 셸·이 앱이 세운 원격 셸만 받는다. 다른 기기 칸의 거울은 배치에서 빠지면 연결만 놓는다 — 원본은 그 기기에 남아 기기 방으로 다시 열린다. 이사 도착 자리를 잡아 둔 빈 세션은 셸이 뜰 때까지 건드리지 않는다. 폴더·대화·캐릭터·화면이 모두 빈 자동 보관 기록은 불러올 때 버린다.
- 실행 중 직접 숨긴 칸은 복원창의 「직접 숨김」 항목으로 센다. 한 칸을 선택하면 그 안의 탭도 함께 이어서 시작하고, 사이드바에서 「보이기」를 누를 때까지 화면에 펼치지 않는다. 선택을 해제한 직접 숨김은 같은 사유의 기록으로 남는다. 복원 진행 수는 시작할 탭까지 센다.
- 사이드바 보관 행은 사유를 먼저 표시한다. 자동 보관을 직접 숨김으로 표현하지 않는다.
- 다른 기기·폰·에이전트가 부탁해 세운 맨 셸(`/spawn-shell`·`remote.spawn_shell`·소켓 `window.new`)은 키·스크롤·도는 명령 없이 10분이 지나면 닫고 닫은 칸 기록으로 남긴다. 칸 하나뿐인 방은 방째 닫고, 탭·마지막 방·앞 창에서 포커스를 쥔 칸·학생을 띄운 셸은 두며, 표시는 세션 저장으로 재시작 뒤에도 이어진다(`requested_shells.rs`). 사람이 직접 연 칸은 표시가 없어 건드리지 않는다. 2026-12-09 모묘모 맥북에 빈 `~/Desktop` 방이 쌓였는데 여는 길이 열 곳이 넘어 범인 대신 이 자리에서 거둔다.
- 상세 목록에서 신원이 있는 학생은 26px 얼굴, 셸·웹은 종류 아이콘으로 식별한다. 체크박스는 18px이고 공통 26px 동작 버튼을 사용한다.
- 보관 사유를 고쳐도 기존 기록이나 실행 중인 세션을 자동 삭제하지 않는다. 여러 탭 중 첫 탭을 닫는 것은 그 탭의 실행만 끝내며 남은 탭을 보관 목록으로 보내지 않는다.

### 기기 이름 (설정 「연결 기기」 맨 위 · 폰 설정 「연결 기기」 → 「기기 이름」)

- 계정이 기계 id 에 붙이는 화면 이름(`device_names`). 기기 이름을 그리는 자리는 `pane_identity::device_name`(PC)·
  `machineName`(폰)을 거친다 — 기기 제 이름을 그대로 그리지 않는다. 아이콘·길은 제 이름으로 찾는다.
- PC: 묶음 제목 「기기 이름」(12.5 굵게) + 보조글 10.5 `text_mute` 한 단락, 그 아래 기기마다 `ROW_H` 40 한 줄.
  아이콘 `ICON_SIZE`(x 0) · 이름 12 `text`(위 5) · 둘째 줄 10.5 `text_mute`(위 22, 「원래 이름 …」 또는 「이름을 안 붙였어요」,
  이 기기면 「 · 이 기기」) · 오른쪽 연필 `CTL_H` 26 칸. 줄 아무 데나 누르면 그 자리에 입력칸(`CTL_H`, 글 시작선과 같은 x)이 서고
  아래 안내 한 줄(10.5 `text_dim`, 18). 줄 사이 1px 선(`border` 알파 140).
- 폰: 설정 「연결 기기」 페이지 「기기」 묶음의 첫 줄(계정으로 붙었을 때만) → 기기 이름 화면. 기준 기기 먼저, `~id` 로 닿는 계정 기기만
  (id 를 모르는 기기엔 이름을 못 붙인다). 누르면 입력 대화상자(40자, 「원래 이름으로」·「그만」·「바꾸기」).

### 기기 아이콘 설정

- 「연결 기기」에서 그 기기의 「편집」 아래에 있다. 노트북·데스크톱·서버·모바일 그림을 눌러 고르고, 이름을 읽어 저절로 정한 것도 고른 것으로 보인다. 가져온 SVG 는 쓰는 동안만 끝에 선다.
- 데스크톱 기기색은 사이드바의 **기기 줄과, 보는 기기로 물드는 사이드바·창·칸 바탕에만** 쓴다(「사이드바 기기 줄」·「사이드바 방 목록」). 글자와 상태 색에는 칠하지 않는다.
  - 배치도 칸은 기기와 관계없이 기존 중립 배경·테두리를 쓴다. 고른 칸·작업·확인 신호는 accent·attention으로 유지한다.
  - 한 번 배정한 색은 `device-color-slots.json`(이 기기에만)에 적어 두고 그대로 쓴다. 적지 않던 때는 앱을 켠 뒤 다른 기기가 연결되거나
    목록에서 빠질 때 색이 다시 배정돼 이 기기와 다른 기기의 색이 서로 바뀌었다.
  - 색은 기기 id 기준 자동 배정(`DEVICE_COLOR_PRESETS` — 파랑 `5b9dff`·보라 `a78bff`·민트 `34d0b6`·분홍 `ff7fb2`·살구 `ff9b78`)이고, 예전에 고른 저장값이 있으면 그것을 쓴다(`pane_identity.rs`).
  - 기존 기기 배지의 바탕은 해당 바탕과 `text`를 8% 섞고 글·아이콘은 대비 4.5 이상인 `text_dim`이다.
  - 학생색·초점·작업·경고 표시는 유지한다. 색과 하는 중 날씨는 「연결 기기」의 그 기기 「편집」에서 고른다. 「자동」을 누르면 배정된 색으로 돌아온다.
  - 예외 하나 — 다른 기기 화면 칸(`screen_stream/pane.rs`)은 그 화면을 같은 둘레선 색 2px 로 두른다(장이 없으면 칸 둘레). 이 기기
    화면·터미널과 한눈에 갈려야 해서다. 조작은 열면 켜져 있어(「조작 중」 알약이 강조색) 테는 늘 기기색이다.
  - 화면 칸 확대: 트랙패드 핀치·⌘(Windows Ctrl)+휠로 커서 아래를 축으로 1–8배. 조작을 안 켠 보기에서는 휠·두 손가락이 확대한
    장을 밀고, ⌘ = · ⌘ - · ⌘ 0 도 먹는다(조작 중이면 그 키는 그 기기 단축키다). 확대하면 「조작」 왼쪽에 배율 알약(「250%」)이 서고
    누르면 맞춤으로. 확대한 장은 칸을 채우고 칸 밖으로 넘치지 않는다. 누름은 보이는 범위 안 자리로 센다.
  - 화면 칸 키: 조작 중이면 「조작 중」 왼쪽에 「키」 단추. 누르면 아래로 이 기기 키보드로 못 보내는 키 메뉴(글 13, 줄 높이 25,
    검정 82% 판 모서리 6, 지나는 줄은 강조색) — Windows 면 Ctrl+Alt+Del · 시작 메뉴 · 한/영 · Alt+Tab · 작업 관리자, 맥이면 Spotlight ·
    앱 전환 · 강제 종료. 메뉴가 열린 동안 누름·움직임은 그 기기로 안 가고 어디를 누르든(Esc 도) 닫힌다.
  - 맥에서 Windows 를 조작하면 키보드 자리대로 ⌘ 가 Alt, ⌥ 가 Windows 키(⌥ 만 눌렀다 떼면 시작 메뉴), Caps Lock 이 한/영이다.
    글자는 글이 아니라 누른 키로 가서 한글은 그 기기 입력기가 조합한다. ⌘V 는 그대로 이 기기 클립보드 글 붙여넣기다.
  - 그 기기 화면이 둘 이상이면 배율 알약 왼쪽에 「화면 2/3」 알약 — 누르면 다음 화면으로 다시 붙는다(붙는 동안 상태 글).

### 하단바 칸 (`render.rs` 상태줄)

> 본창의 세로 사이드바 배치는 이 줄을 걷고 사이드바 이름 줄과 맨 아래 줄로 옮겼다(「사이드바 이름 줄과 메뉴」). 위에 탭을 둔 배치만 이 줄이 선다. 판 규칙은 같다.

- 계정·사용량(프로세스 상세 포함)·기기·모바일 연결·쪽지 등 하단바에서 펼치는 판은 모두 설정 본문과 같은 `settings_body`를 쓴다. 저장 팔레트의 `surface`를 판 바탕으로 쓰지 않는다. Dark에서는 창보다 밝게, Light에서는 흰 판에 가깝게 띄운다.
  `statusbar::popover_layer`로 판 전체의 색 문맥을 한정하여 버튼·호버·선택·보조 글자를 실제 바탕 기준으로 계산한다. 계정의 현재 행과 제공자 탭은 각각 그 채움 위에서 글자 대비를 보정한다. 계정 옆선·사용량 경고·연결 상태·QR의 의미색은 유지한다.
- 계정 사용량은 제공된 시간 창만 표시한다. 값 없는 「5h 미제공」·모델별 빈 행을 만들지 않는다. 폭이 모자라면 계정 이름·게이지부터 접고, 제공자 아이콘과 가장 소진된 창의 수치를 남긴다. 각 제공자의 글자 폭과 히트 영역은 배정된 폭 안에서 함께 계산한다.
- 하단바의 계정 영역은 한 팝오버를 열고 Claude와 Codex 탭으로 계정 목록을 바꾼다. 탭과 설정 입구는 고정하고 목록만 스크롤한다. 현재 계정에는 강조색 옆선과 「사용 중」을 둔다. 설정의 「코딩 에이전트」도 Claude와 Codex 제목 아래 구분선으로 계정을 나누며, 한도 자동 전환 설정은 두 목록 뒤에 둔다.
- 팝오버와 설정은 같은 사용량 막대를 쓴다. 설정에서 5시간·7일 창을 펼쳐 볼 필요 없이 표시하고 모델별 창은 해당할 때만 펼친다. 일시 실패 시 마지막 값은 「이전 조회」로 표시하며, 인증이 확인되어 끊긴 슬롯에만 「다시 로그인」이나 처음 쓰는 슬롯의 「로그인」을 둔다. 폰도 로그인이 필요한 계정에서만 버튼을 보여 준다.
- Claude는 새 사용량 관측이 들어오면 열린 화면에도 반영한다. Codex는 계정 화면이 열려 있는 동안 현재 계정을 15초 기준으로 다시 조회한다. 폰 계정 화면은 선택한 기기의 목록을 5초 간격과 앱 복귀 때 읽는다. 폰에서 Codex 재로그인을 누르면 해당 기기의 브라우저에서 승인을 마친다.
- 버전·기기 연결은 「기기 · 업데이트」 한 항목이다. 상태줄에는 연결 기기 수와 업데이트·끊김 같은 필요한 상태만, 펼친 판에는 이 기기 버전·업데이트 확인과 등록 기기의 연결·버전을 표시한다. 판은 최대 420px·창 안 여백 8px, 머리 44px·기기 행 62px·동작 32px이며 목록만 스크롤한다.
- 「학생 쪽지」(`statusbar/notes.rs`)는 클립보드 오른쪽 칩이다 — 폰 허브의 종과 같은 기록(`kasa_students::notes`, 아래 「학생 쪽지」)을
  PC 에서 연다(2026-11-19 「pc도 종아이콘기능」). 종 아이콘(`bell`)은 늘 서고, 안 읽은 것이 있으면 그 수를 `attention` 으로 적는다
  (좁으면 수 없이 종만 주의 색). 파일은 2초 박자로 읽어 폰이 읽은 것도 따라온다. 판은 최대 380px·창 안 여백 8px, 머리 40px
  (「알림」 12.5 굵게 · 오른쪽 「모두 읽음」 28px 글 단추), 걸린 경고(50, 그림 16 수준색 · 제목 12 굵게 · 까닭 11.5 `text_dim` · 오른쪽 ›)가 맨 위, 그 아래 안 읽은 것만 최근 순으로 선다. 줄은 위 10 · 얼굴 28(없으면 종) ·
  이름 12 굵게 + 종류 알약(폰과 같은 말·색, 그 색 16%) · 오른쪽 끝 시각 10 · 본문 11.5 `text_dim` 두 줄(넘치면 둘째 줄 끝 줄임표) ·
  아래 10. 줄을 누르면 읽음으로 두고 그 칸으로 간다(`focus_surface` — 없는 칸이면 「그 칸은 이제 없어요」). 올리면 시각 자리에 ×
  (22px) — 지운다. ×의 클릭 자리는 그리지 않을 때도 잡는다(옮기자마자 누른 클릭이 줄을 열지 않게). 「모두 읽음」은 읽음만 하고
  판은 열어 둔다(「안 읽은 쪽지가 없어요」). 답 칸은 없다 — PC 는 그 칸으로 가서 친다.
  붙은 다른 기기의 쪽지도 같은 목록에 선다(2026-11-20 「알림도 기기간에 확인하면 … 동기화」) — 기기 명부 폴러가 5초마다
  `/term/notes?unread=1` 을 받아 두고, 이름 뒤에 `· 기기 이름`(11 `text_mute`)을 붙인다. 쪽지의 정본은 그 학생이 도는 기기
  하나라 읽음·×·「모두 읽음」은 그 기기의 `/term/notes/read`·`/delete` 에 적고, 그 기기의 다음 답이 오기 전(30초까지)엔 그 줄을
  다시 세우지 않는다. 그래서 한 PC 에서 읽으면 다른 PC 와 폰의 수도 같이 준다. 「모두 읽음」은 그때 보이던 줄만 읽는다(그사이
  다른 기기에 새로 온 쪽지는 남긴다). 다른 기기 줄을 누르면 사이드바에서 그 칸을 누른 것과 같은 길로 그 기기 방을 연다.
  못 적으면 그 줄을 다시 세우고 「<기기> 의 쪽지를 고치지 못했어요 — 까닭」 토스트. 격리 검증은 `KASATERM_NOTES_PROBE=1`
  (`KASATERM_NOTES_FILE` 필수, 열기·×·줄·모두 읽음을 진짜 클릭으로 누르고 `[notes-probe]` 를 남긴다). `KASATERM_NOTES_PROBE_REMOTE=<명부
  이름>` 이면 그 기기(가짜 서버여도 된다)의 쪽지 11·12·13 을 ×·줄·「모두 읽음」으로 그 기기에 적는 걸음이 낀다.
- 저장된 하단바 순서에 없던 새 칩은 기본 순서의 앞 이웃 바로 뒤에 넣는다. 끝에 붙이면 맨 오른쪽 모바일 자리를 뺏는다.
- 사용량의 프로세스 묶음은 눌러 펼친다. 대표 셸 아래의 실행 수를 셸 수처럼 표시하지 않는다. 상세 행은 44px에 이름·PID·소속 칸 또는 폴더를 표시하고, 종료는 선택한 실행만 대상으로 확인한다. 판은 최대 420px, 좁은 창에서는 여백을 포함해 창 폭 안에 놓고 표시된 영역에만 클릭을 받는다.
- 실행 종료는 PID·시작 시각·소속을 다시 확인한다. 숨긴 셸은 다른 탭과 복원 기록을 남기며, 문서 탭이 함께 보관된 칸은 먼저 「열기」로 되돌린 뒤 개별 종료한다.

### 상태 피드 (바탕화면 펫은 따로 뗐다)

- 바탕화면 Live2D 펫은 2026-10-19 카사텀에서 떼어 냈다(별도 장난감 앱 `~/Desktop/momewomo/kasapet`). 카사텀에는 설정 페이지·하단바 칩·켜기·모델 받기가 없다.
- 카사텀은 그 앱이 남긴 `~/.config/kasaterm/pet.pid` 의 프로세스가 살아 있을 때만 `~/.config/kasaterm/pet/` 에 상태 피드를 쓴다 —
  `board.json`(지금 판: 상태 한 낱말·말풍선 한 줄·보고 있는 칸), `overlay.json`(사람 차례·작업·끝 수와 기다리는 학생), `inbox.jsonl`(밖에서 넣은 알림을 판에 한 번 싣는다).

### 계정 페이지 (설정 「계정」)

- KASA 계정 머리는 「코딩 에이전트」의 Claude·Codex 머리와 같은 급(아이콘 17, 이름 14.5 굵게). 계정 로그인을 부르는 입구(나쵸 로그인 등)는 「계정」을 연다.
- 비밀번호·북마크·탭 동기화는 켜고 끄는 단추가 없다(금고를 맞추는 기기는 늘 맞춘다). 상태는 카사브라우저 설정 「동기화」가 그리고,
  지우기 확인·금고 만들기는 그 페이지 단추가 카사텀 창에 확인 시트를 띄워 사람이 거기서 누른다(docs/browser-sync.md 「브라우저 설정 페이지」).
- 「계정」 맨 위 얼굴 줄 64: 로그인했으면 사진 원 40(위 8) · 12 띄워 닉네임 13.5 굵게(위 10)와 연결 상태 11 `text_dim`(위 30). 사진이 없으면 `surface_hover` 원에 첫 글자 15 굵게.
- 그 아래 Apple·Google·GitHub 줄은 `ROW_H` 40: 로고 16(위 12, Google 은 공식 색, 나머지는 단색) · 26 띄워 이름 12와 메일·아이디 10.5 `text_dim`. 이어진 줄은 오른쪽 끝 체크 16 `success`,
  안 이어진 줄은 「연결」, 로그인 전이면 「로그인」 단추다.

### 사이드바 이름 줄과 메뉴 (`sidebar_menu.rs` · `sidebar_navigation/devices.rs`)

- 폰 방 화면과 같은 짜임이다(2026-12-24 「2안이 좋네 메뉴도 pc랑 통일하자」). 방 목록 위에 38 줄 하나가 붙박이로 서고, 왼쪽에 고른 기기 이름(15 굵게), 오른쪽에 메뉴 아이콘이 선다.
  이름 옆은 **찾기 · 새 방**, 맨 아래 줄은 왼쪽에 **사용량**, 오른쪽에 **알림 · 설정**이다(2026-12-25 「사용량, 알림, 설정은 하단으로」). 넷을 다 이름 옆에 모으고 아래 줄을 걷었던 때는
  사용량이 맨 윗줄 구석의 물방울로만 남아 읽히지 않았다. 기기 고르기는 아래 줄에 두지 않는다 — 기기가 하나인 사람에게는 빈 줄이 된다. 폰은 넷 다 이름 옆이다.
- 어느 아이콘을 어디(이름 옆·맨 아래·숨기기)에 어떤 순서로 세울지는 설정 「창과 칸 · 사이드바 메뉴」에서 고른다(`sidebar_menu_order`·`sidebar_menu_bottom`·`sidebar_menu_hidden`). 기본에서 빠진 활동 보기·기기 화면 · 업데이트·기기 추가도 켤 수 있다.
  폭이 모자라면 뒤의 것부터 빠진다 — 앞에 둔 것이 더 자주 쓰는 것이다. 기기 이름에는 72 를 남긴다.
- 기기가 둘 이상이면 이름 옆에 ⌄ 가 서고 누르면 기기 목록이 열린다 — 기기마다 꺼짐·부르는 까닭, 다른 기기를 보는 중이면 그 기기 메뉴, 맨 아래 「기기 화면 · 업데이트…」와 「기기 추가…」.
  다른 기기가 부르면 그 수가 이름 옆에 상태색 알약으로 붙는다. **기기가 하나면 ⌄ 도 알약도 없다.** 시스템 메뉴가 없는 Windows 에서는 누르면 아래 기기 줄이 펴지고 접힌다.
- 칸을 끄는 동안에는 이름 줄이 놓을 기기 그림들로 바뀐다. 줄을 새로 끼우면 끄는 손 밑에서 목록이 밀린다. 이사하는 몇 초는 이름 자리에 「맥미니(으)로 옮기는 중 · 단계」가 선다.
- 알림 하나가 경고와 쪽지를 같이 맡는다(2026-12-24 「경고 아이콘만 종이랑 통합하자」). 누르면 걸린 경고가 맨 위, 그 아래 안 읽은 캐릭터 쪽지가 한 목록으로 선다. 「모두 읽음」은 쪽지만
  읽는다 — 경고는 까닭이 사라져야 빠진다. 경고(`statusbar::alert_summary`)는 메모리·디스크 중 걸린 것마다 한 줄이고, 점은 위험하면 `danger`, 아니면 `attention` 이다.
  사이드바를 접으면 신호등 줄 파일 트리 단추 옆에 주의 점(지름 6)만 남긴다.
- 툴팁은 「기능 — 지금 상태」다. 판은 이름 옆 아이콘이면 아래로, 맨 아래 아이콘이면 위로 열린다.
- 사용량은 첫 계정의 5시간·7일 한도다. 물방울(14, 쓴 몫만큼 물이 찬다) 옆에 쓴 몫을 11 로 적고, 자리가 모자라면 물방울만 남는다. 누르면 계정 메뉴. 설정에서 끌 수 있다(`sidebar_usage`).
- Windows 도 같은 줄(높이 44)이고 창 아래 상태줄이 없다(2026-12-26 「윈도우는 아직 하단바가 있네」). 시스템 메뉴로 된 기기 목록이 없어 「기기 화면 · 업데이트」가 기본으로 함께 선다 —
  새 버전·끊긴 기기 점이 거기 붙고, 기기 추가는 그 판의 「기기 설정」에 있다. 사이드바를 접으면 파일 트리 단추 옆 주의 점만 남는 것도 같다.
- 탭을 위에 둔 배치는 세로 사이드바가 없어 상태줄이 그대로다. KasaLite 는 상태줄도 종도 없이 이 줄만 있고, 디스크 경고 카드가 그 위에 선다.

### 디스크 경고 (`disk_warning.rs` · 폰 `screens/hub.dart _DiskWarning` · [disk-guard.md](disk-guard.md))

- 남은 공간이 경고 문턱(설정, 기본 20GB) 아래인 동안만 선다. 사람이 무엇을 비울지 골라야 하는 일이라 시야 가장자리
  (하단바 칩)가 아니라 사이드바 바닥, 늘 같은 자리에 둔다.
- PC: 종 판의 맨 위 줄이다(「사이드바 이름 줄과 메뉴」). 종이 없는 KasaLite 만 카드로 선다 — 트레이 선 바로 위 52(위아래 6 여백, 카드 40). 폭·왼쪽 끝은 「기기 추가」 단추와 같다. 그만큼 방 목록 높이가 준다.
  판은 `radius_md`, 테두리 1px 는 수준색 50%, 안은 `panel_bg` 위 수준색 11% — 문턱 아래 `attention`, 위험(기본 5GB 아래)
  `danger`. 왼쪽 10 에 `triangle-alert` 14(수준색), 그 오른쪽 8 에 첫 줄 「디스크 4.5GB 남음」 12 굵게 `text`(위 5), 둘째 줄
  10.5 `text_dim`(위 22) — 큰 곳 첫째(「큰 곳 · ~/Library/Caches 126GB」), 못 쟀으면 지운 빌드 산출물, 그것도 없으면 문턱.
  둘 다 폭에 맞춰 말줄임. 창이 낮아 트레이 위에 방 하나 높이가 안 남거나 폭이 64 아래면 그리지 않는다.
- 다른 기기도 같은 카드 한 장에 싣는다 — 위험이 먼저, 같으면 남은 공간이 적은 기기가 머리에 선다. 다른 기기가 머리면 첫 줄
  앞에 그 기기 이름(「맥미니 디스크 9.8GB 남음」), 둘 이상이면 둘째 줄 끝에 「 · 외 N대」. 카드를 기기마다 늘리면 방 목록이
  그만큼 준다.
- 툴팁 — 기기마다 「이름: 남은 공간·문턱」과 그 아래 큰 곳·지운 것(이 기기는 자동 정리를 껐으면 그 말), 끝에 「캐시·앱 데이터는
  자동으로 지우지 않아요」와 누르면 무엇을 하는지. 누르면 이 기기의 가장 큰 곳을 파인더에서 연다(못 쟀으면 정리 기록 파일).
  이 기기의 경고가 없으면(다른 기기만) 눌리지 않고 들림도 없다 — 다른 기기의 폴더는 이 맥에서 열 수 없다.
- 폰 허브: 방 제목 줄 바로 밑, 방들 앞. 카드 안 여백 `cardPad`, 모서리 `radius`, 테두리 1 수준색 55%, 바탕 수준색
  10%. 문턱 아래 `StatusStyle.attention`(글자는 `machineInk` 로 대비를 맞춘 색), 위험 `colorScheme.error`. 아이콘
  `warning_amber_rounded` 20, 첫 줄 15 굵게, 둘째 줄 13 `onSurfaceVariant` — 큰 곳 앞 둘, 지운 것이 있으면 다음 줄에.
  닿지 않는 기기와 `/term/disk` 가 없는 이전 버전 기기는 그리지 않는다.
- 설정 「연결 기기 → 디스크 지키기」: 「남은 공간 경고」 10·20·40GB 분할 선택, 「빌드 산출물 자동 정리」 토글, 켜져 있으면
  「빌드 산출물 상한」 10·15·30GB. 그 아래 10.5 `text_mute` 로 규칙 한 줄·지금 남은 공간·기록 파일 경로. Windows 는 정리 두
  줄을 그리지 않고 안내에 그 까닭을 붙인다.

### 사이드바 얼굴·로고·아이콘 (`sidebar_pulse.rs` · [boards.md](boards.md) 「다음 구조」)

「사이드바 글자 크기」(`sidebar_text_size`: 보통·작게·크게, 맥은 시스템 따름도)는 방 이름(13.5)과 칸 줄 이름(12, 활동 보기도)만 0.9·1.14 배로 바꾼다
(`pane_options::sidebar_title`, 반 포인트로 맞춤). 줄 높이·얼굴·흐린 둘째 줄은 그대로이고 이름 줄의 세로 가운데를 지킨다. 시스템 따름은 시스템 설정의
「사이드바 아이콘 크기」(`NSTableViewDefaultSizeMode`)를 설정을 읽을 때와 창이 초점을 받을 때 읽는다.

- 사이드바 기본 폭 240.
- 숨긴 칸 꼬리와 다른 기기의 숨긴 칸은 두 줄 행이다: 얼굴 20 · 첫 줄 세션 이름 12 · 둘째 줄 사유와 시간. 폭이 좁으면 한 줄이다.
- 얼굴이 없는 학생 칸(테마 캐릭터 없이 claude·codex·agy 가 도는 칸)은 얼굴 자리에 하네스 로고(`claude`·`codex`·
  `antigravity` 아이콘)를 얼굴과 같은 상자로 놓는다. 그런 칸이 여럿이면 칸 번호 순으로 `accent_variant(accent, 순번)` —
  같은 학생 여러 칸과 같은 색 규칙이다(`sprites::draw_harness_logo`, 2026-10-09 「테마 없는 클로드·코덱스는 로고, 겹치면 색 다르게」).
  목록 줄·배치도 칸(별도창 띠 포함)·칸 머리 탭 띠가 같은 함수를 쓴다. 거울 칸은 원본이 `/term/panes` 에 실은 하네스로 고른다. Agent 도구 팀원 칸도 여기 든다 — 팀원은 버전 번호 이름의 실행 파일
  (`…/claude/versions/<버전>`)로 떠서 프로세스 이름을 `claude` 로 읽는다(`kasa_pty::procinfo::comm_name`).
  폰도 같다(`HarnessLogo`, `StudentFace.of`) — 지도 칸·학생 줄·활동 목록·탭 줄·터미널 머리·대화 보기의 얼굴 자리에 같은
  로고를 얼굴 상자의 8% 안쪽에 놓고, 순번은 지금 화면에 선 같은 기기·같은 하네스 로고 칸만 칸 번호 순으로 센다. 일하는
  움직임(아래 두 항목)도 같은 값을 Dart 로 옮겼다(`claudeSparkAt`·`codexShineAt`) — 모든 칸이 벽시계 한 시계를 봐 같은
  위상이고, 다음 장 시각에만 다시 그린다. 동작 줄이기면 멈춘 로고다.
- 일하는 claude 로고는 claude.ai 가 답을 쓰는 동안의 `writing` 스파크로 꿈틀거린다(`claude_spark.rs`, 2026-12-14). 공식 그림은
  손그림 여덟 장·90ms(0.72초 반복)이고, 그림 파일은 들이지 않고 `claude.svg` 의 빛살을 축 방향으로만 줄여 같은 박자로 다시
  그린다. 장마다 이웃한 빛살 서너 개가 전체 길이 60% 까지 움츠러들고 그 자리가 시계 방향으로 한 바퀴를 여덟 걸음(33~67도로
  고르지 않게)에 돈다 — 앞 가장자리는 가팔라 바로 앞 빛살은 제 길이보다 7% 뻗고, 뒤는 세 빛살에 걸쳐 돌아온다. 값은 공식
  장을 재서 맞췄다(빛살 길이 차 평균 3.6%). 쉬는 칸·기다리는 칸은 정지 로고. 색은 위 순번 규칙 그대로다 — 공식 주황 하나로
  칠하면 한 방에 함께 서는 리더·팀원 칸을 못 가린다. 다음 장 시각은 크롬 시계(`sprites::chrome_changes_in`)에 적어 칸이 몇이든
  90ms 에 한 번 그린다.
- 일하는 codex 로고 위로는 Codex CLI 「Working」 글자의 빛줄기가 지나간다(`codex_shine.rs`, 2026-12-14). 값은 Codex 의
  `shimmer.rs` 그대로다 — 로고를 일곱 글자 폭으로 보고 양옆 10글자 여백을 둬 2초에 한 번 왼쪽에서 오른쪽으로, 한 글자씩
  끊어(74ms) 쓴다. 띠는 반폭 5글자 코사인, 한가운데서 로고 색을 흰색 쪽으로 90% 섞는다 — 카사텀 칸의 codex 는 터미널 색을
  못 읽어 대체 색(회색 글자 → 흰색)으로 그리고, 칸에서 보이는 것이 그 밝은 줄기라 로고도 같은 쪽이다. 띠 안은 글자 단위가 아니라 4분의 1 글자로 이어 칠한다(16px 로고에서 일곱 줄무늬는 계단으로
  읽힌다). 쉬는 칸·기다리는 칸은 정지 로고. 다음 걸음 시각은 크롬 시계(`sprites::chrome_changes_in`)에 적어 칸이 몇이든
  한 걸음에 한 번 그리고, 띠가 로고 밖인 0.7초는 깨우지 않는다. 가려진 창에서는 얼굴 gif·깜빡임처럼 넘기지 않는다.
- 학생 없는 pane 은 첫 줄에 그 pane 이름(zsh·웹…, 비면 종류). 숨긴 pane 꼬리 줄은 옛 22 한 줄 그대로.
- 얼굴도 로고도 없는 터미널 칸은 지금 도는 프로그램의 아이콘을 터미널 아이콘 자리에 단다
  (`pane_program.rs`, 2026-12-16 「Rex 처럼 칸에서 도는 프로그램 아이콘」). 이 자리를 고른 까닭: 목록 줄·배치도 칸은 늘 보이고
  이미 「그 칸이 무엇인가」를 말하는 자리다. 칸 머리 띠는 나뉘지 않은 단일 탭 터미널에선 기본으로 숨어 있어 한눈에 안 보인다.
  머리가 선 칸의 탭 띠도 탭마다 같은 표로 아이콘을 단다(「칸 머리 탭 띠」).
  python(ipython·uv)·node(npm·npx·pnpm·yarn)·bun·deno·ruby·go·rust(cargo)·docker·git(lazygit·tig)·psql·sqlite 같은 DB 셸·
  lua·php·java 는 파일 종류 세트(`ft/`), vim·nvim 과 ssh·mosh, htop·top·btop 은 저장소에서 그린 선 아이콘(`program-vim`·
  `program-ssh`·`program-top`)이다. 셸 프롬프트·모르는 프로그램은 터미널 아이콘 그대로.
  모두 `text_dim` 단색으로 칠한다 — 사이드바의 색은 기다림(`attention`)·끝남(`accent`)·오류(`danger`)와 하네스 로고 순번색이
  쓰고 있어, 브랜드색(rust·git 주황빨강)이 서면 신호로 읽힌다.
  바뀐 프로그램은 0.8초 넘게 이어져야 선다(`kasa_pty` `foreground.rs`, 표본은 500ms 박자라 1초 남짓) — `ls`·`git status`
  처럼 스치는 명령은 아이콘을 깜빡이지 않는다. 판정은 300ms 틱에 한 번이고 그리기는 표만 읽는다.
  아이콘이 선 줄의 이름은 `decorate_process_name` 표지(`⬢ node`·`⎇ git`)를 뗀다. 다른 기기 칸·거울 칸은 원본이
  `/term/panes` 행에 싣는 `program` 낱말로 같은 아이콘을 단다(이전 버전 원본은 낱말이 없어 터미널 아이콘).
- 격리 검증: `KASATERM_SIDEBAR_FIXTURE=1`(가짜 학생 여섯, 둘은 도는 중이라 배치도 칸과 목록 줄에 도는 윤곽·시간이 함께 선다).
  칸 상태를 직접 심으려면 `KASATERM_AUTOWAIT="%0:working,%2:bg,%5:blocked"`(일하는 중·뒤에서 도는 중·승인 대기).

### 사이드바 기기 줄 (`sidebar_navigation/devices.rs`)

- 설정 「창과 칸 · 기기 고르기」에서 「한 줄로 나열」(`sidebar_device_view: "row"`)을 고르면 이름 줄 위에 기기가 동그라미로 늘어선다(2026-12-24 「한번에 나열되는방식 그냥 설정으로」).
  기본은 이름을 눌러 여는 목록이다. 어느 쪽이든 **고른 기기의 방만** 펴고, 기기 줄이 서면 이름 자리는 비운다 — 이름은 위의 줄이 이미 말하고, 방은 바로 아래에 다 보인다(「방 5 · 하는 중 2」를 세우던 것은 2026-12-25 뺐다).
- 기기 하나는 늘 폭 54·줄 높이 62 — 지름 36 동그라미에 기기 아이콘 18, 아래에 이름 10.5. **몇 대든 크기가 같고 한 줄이다.** 폭을 대수로 나누던 탭은 기기가 늘면
  이름이 잘리고 다음 줄로 넘어가 빈칸이 생겼다. 넘치면 옆으로 밀고(그 줄 위에서 굴리기), 끝이 반쯤 걸려 더 있음을 말한다. 고른 기기는 저절로 보이는 데까지 밀린다.
- 고른 기기는 기기색을 채운 둥근 네모(모서리 12), 나머지는 기기색을 28% 깐 동그라미다. 회색 바탕에 아이콘 선만 기기색이던 때는 네 대가 다 같아 보였다. 끊긴 기기는 흐리고, 골라도 색 없이 `surface_active` 다.
  이름이 안 들어가면 「○○의 」와 뒤 낱말부터 뺀다. 사이드바가 180 보다 좁으면 이름 없이 지름 30(폭 38·줄 높이 42)이다. 기기가 하나뿐이면 줄이 없다. 활동 보기에서도 없다.
- 동그라미 오른쪽 위의 점(8)은 그 기기에서 사람을 부르는 가장 급한 상태다 — 확인 `attention`, 오류 `danger`, 끝남 `accent`. 펴 두지 않은 기기도 놓치지 않는다.
- 기기 줄과 이름 줄은 방과 함께 스크롤되지 않는다.
- **옆 기기로 넘기기**(2026-12-28 「폰처럼 슬라이드나 단축키」, `sidebar_device_swipe`) — 사이드바 위에서 두 손가락으로 옆으로 70px 쓸면 옆 기기로 간다(왼쪽으로 쓸면 다음). 한 번 쓸면 하나만, 끝에서는 멈춘다.
  마우스는 기기 줄 위에서 휠을 굴리거나(아래로 굴리면 다음) 목록 위에서 Shift+휠이다. 넘치는 기기 줄 위에서는 줄이 밀린다. 새 목록은 그 기기가 있는 쪽에서 260ms 미끄러져 들어오고,
  「움직임」을 끄면 바로 바뀐다. 칸 위에서 쓸면 예전처럼 사이드바가 여닫힌다.
  키는 ⌃⌘→·⌃⌘←(그 밖의 OS 는 Ctrl+Alt+→·←, 「단축키」에서 바꾼다)와 ⌥1…9(그 밖의 OS 는 Alt+숫자, 기기 줄의 순서)다 — 방 ⌘숫자, 칸 ⌃숫자와 같은 결이다. ⌥⌘숫자도 그대로 듣는다. 그 번째 기기가 없으면 키는 칸으로 간다.
  **방 번호는 기기마다 1부터 센다.** ⌘숫자는 펴 둔 기기의 그 번째 방이다 — 이 기기 방 뒤에 이어 세던 때는 앞 기기에 방이 늘 때마다 뒤 기기의 번호가 밀렸다(2026-12-31 「옵션 1,2,3으로 기기변경, 기기마다 커맨드 1부터시작하기」).
  폰·태블릿도 하드웨어 키보드가 붙으면 같은 키를 듣고 방 이름 오른쪽에 ⌘번호를 적는다(`number_keys.dart`).
- **단추 우클릭** — 이름 줄과 맨 아래 줄의 단추·사용량을 우클릭하면 그 자리에서 옮긴다(`tool_menu_items`): 이름 옆·맨 아래에 두기, 왼쪽·오른쪽으로(보이는 이웃과 자리 바꾸기), 숨기기, 숨긴 것 꺼내기, 설정.
  사용량은 Claude·Codex 를 따로 켜고 끈다. 줄의 빈 자리에서도 열려, 단추를 다 숨겨도 되돌릴 수 있다. 마지막 줄은 그 단추의 설정이다 — 알림은 「알림」, 기기는 「연결 기기」, 나머지는 「창과 칸」.
  방·칸 메뉴와 같은 `RoomMenu` 를 타서 맥은 NSMenu, Windows 는 그리는 메뉴다(2026-12-25 「사이드바 버튼 우클릭으로 바로 설정」).
- **기기를 고르면 창도 그 기기로 간다**(2026-12-24 「기기전환하면 창도 그 기기창으로」) — 그 기기에서 마지막으로 보던 칸, 없으면 이미 연 방, 그것도 없으면 첫 방을 연다.
  끊겼거나 방이 없는 기기는 갈 데가 없어 목록만 바뀐다. 거꾸로 방을 옮겨 다니면 기기 줄이 그 방의 기기를 따라간다. 칸을 끌고 머물러 편 것은 창을 옮기지 않는다.
  직접 고른 기기만 `sidebar_device`(기기 라벨, 이 기기는 빈 문자열)에 저장한다. 고른 기기가 명부에서 빠지거나 숨으면 이 기기를 펴고, 다시 붙으면 돌아온다.
- 칸을 끌어 기기에 놓으면 그 기기로 옮긴다. 놓지 않고 0.5초 머물면 그 기기가 펴져 그 안의 방·칸에 바로 놓을 수 있다. 우클릭은 기기 메뉴다.
- 동그라미를 4px 넘게 끌면 순서를 바꾼다. 끌리는 기기의 강조 테두리·따라오는 이름·세로 삽입선을 보이고, 끝에 대면 줄이 밀린다. 그 줄에서 한 칸 넘게 벗어난 곳에 놓거나 Esc·창 이탈·포커스
  상실이면 저장하지 않는다. 순서는 `sidebar_device_order` 에 저장하고, 새 기기는 뒤에 붙는다. 방 번호·단축키는 기기 순서에 따라 바뀌지 않는다.
- 격리 검증 `KASATERM_AUTODEVICEORDER_DIR=<폴더>`(`KASATERM_MACHINES='[]'`)는 가짜 기기 둘로 탭 고르기·끌기·취소·머물러 펴기·보는 방 따라가기를 실제 이벤트
  경로로 밟고 단계별 JSON·캡처를 남긴다. `KASATERM_DEVICEORDER_WIDTH`로 사이드바 폭을, 같은 설정 파일과 `KASATERM_DEVICEORDER_RESTORE=1`로 재실행 뒤 남는지 본다.

### 사이드바 방 목록 (`room_row.rs`)

- 방 하나는 이름 줄(28, 이름 13 `text_dim`)과 그 아래 **늘 보이는 칸들**이다. 큰 방 아이콘·접고 펴는 카드·기기색 바탕은 걷었다 — 하나의 상태를 방 아이콘·둘째 줄·칸이 세 번씩
  말해 무엇을 볼지 흐려졌다. 부르는 칸을 따로 모은 묶음도 두지 않는다. 모아 보는 것은 활동 보기(⌘.)가 한다.
- 칸은 실제로 나뉜 모양 그대로다. 위아래로 쌓인 줄마다 66, 칸이 하나면 48, 칸 사이 3. 안에는 얼굴 하나(둥글게 30), 하는 일(12.5), 그 아래 상태 그림(13)과 낱말(11.5)이 한 번씩만 선다.
  나란한 칸은 좁아서 이름을 두 줄까지 편다. 한 줄이던 때는 몇 글자 만에 잘렸고, 얼굴 22·이름 11.5 는 큰 화면에서 너무 작았다(2026-12-28 「방쪽 비율이 너무 작아」).
  얼굴은 30 을 넘지 않는다 — 크게 키운 캐릭터는 글을 밀어내고 부담스러웠다.
- **판은 보는 칸과 부르는 칸에만 선다**(2026-12-30 「6에서 그 칸만」). 조용한 칸은 얼굴과 글만 바탕 위에 놓인다. 칸마다 창과 같은 옅은 테두리(1, `edge_on`)를
  두른다(2026-12-30 「창이랑 비슷하게 아웃라인하자」) — 판을 걷은 뒤 테두리도 없던 동안은 어디까지가 한 칸인지 안 갈렸다. 확인 `attention`·완료 `accent` 는 판이 그 색으로 숨쉬고(1초·2초, `PaneSignal::glow`) 그 방을 보러 가면
  옅게 멈춘다. 오류 `danger` 는 숨쉬지 않는다. 모든 칸이 판이던 때는 볼 방이 안 갈렸고, 방까지 상자로 묶자 상자가 겹쳐 답답했다. 확인 칸은 무엇을 묻는지와 기다린 시간을 말한다(`room_row::Ask`) — 「확인」 두 글자로는 가 볼 일인지 알 수 없었다. 1분이 안 됐거나 시간을 안 주는
  이전 버전 기기는 「확인」이라고 적는다. 하는 중은 `success` 시간, 휴식은 흐린 달이다. 뒤에 깔린 탭이 불러도 그 칸이 부른다.
  보는 칸은 창 테두리와 같은 캐릭터 색 테(2)를 두르고, 그 칸이 부르거나 뒤에서 돌면 상태의 테는 3 안쪽에 선다 — 바탕만 밝혔더니 어디를 보고 있는지 안 보였다(2026-12-25).
- **하는 중인 칸은 캐릭터가 걷고 비가 내린다. 뒤에서 도는 칸은 `accent` 점선을 두른다**(`Person::running_behind`). 점선은 못 본 끝남에도 남는다 — 낱말은 「완료」인데 뒤에서 아직 도는 칸이
  다 끝난 칸으로 보였다. 하는 중이거나 부르는 칸에는 긋지 않는다. 방 목록을 칸만 남긴 모양으로 바꾸며 둘 다 빠져 「작업중인데 왜 가만히있어」·「백그라운드 점선은 어디갔징」으로 되살렸다(2026-12-26).
- **탭이 여럿인 칸은 한 장씩 넘겨 본다**(`tab_pages.rs`, 2026-12-30 「탭안에 있는거 그전에 넘기는거로 했잖아」): 칸 위에 작은 탭 줄(17)이 서고 아래에 고른 탭의 얼굴·이름·상태가 보인다. 탭을 누르거나 칸 위에서 옆으로 쓸면(⇧ 휠) 그 탭이 옆에서 밀려 들어온다.
  넘기는 것은 보기만 바꾸고, 칸을 누르면 보고 있던 탭이 열린다. 원래 칸의 앞 탭이 바뀌면 그 탭으로 돌아간다. 앞 탭이 조용한데 뒤 탭이 부르면 그 장이 먼저 선다 — 앞 탭의 얼굴이 뒤 탭의 말을 대신하면 누가 부르는지 틀린다. 탭마다 얼굴(13)과 상태 색의 점(5)이 서고 보는 탭에는 글자색 18% 판이 깔린다. 쉬는 탭은 점이 없고 뒤에서 도는 탭은 빈 고리다. 그 방은 줄마다 탭 줄만큼 키가 커서 이름과 묻는 말이 줄지 않는다. 다 못 서면 보는 탭이 들게 자르고, 칸이 낮거나 좁아 탭 줄이 못 서면 아래 가운데 점(지금 장 8, 나머지 4)이 남는다.
  점만 있던 때는 뒤에 탭이 있는 줄도 몰랐고, 얼굴이 옆에서 내다보거나 독처럼 튀게 하자 일하는 캐릭터와 눈길을 다퉈 「별론데」로 걷었다 — 움직이는 그림은 도는 일뿐이다. 칸 위의 옆 쓸기는 기기 넘기기보다 먼저다. 폰도 같다(`cell_tabs.dart`, 줄 20 · 얼굴 15).
  폰 `HubCell` 도 같다 — 판이 서는 때, 숨쉬는 색, 묻는 말과 기다린 시간, 조용한 칸의 옅은 테두리, 보는 칸의 밝은 판과 테두리(2), 굵은 방 이름까지 한 벌이다.
  나란히 선 화면이 아니면 그 기기에서 마지막으로 연 칸이 보는 칸이다(2026-12-31 「폰 미니맵 컴이랑 다르다니까」).
- **보는 기기의 색으로 앱이 물든다**(`theme::grounds_of`, 2026-12-30 「창도 색 바뀌게 할까」). 사이드바·창 바탕·칸·칸 머리가 한 색조를 나눠 쓴다 — 사이드바가 가장 진하고, 창 바탕은 가장 어둡고, 칸은 옅다. 파일트리는 칸과 같은 색이다(`theme::tree_ground`) — 사이드바 색이면 두 기둥이 한 덩어리로 보인다. 그 안의 검색칸은 바탕에서 파낸 색(`field_on`)을 쓴다.
  사이드바만 진하게 물들이던 때는 푸른 회색 창과 남남인 두 색이 붙어 보였다. 바탕을 어둡게 하고 색조만 옮기며(OKLab), 어두운 테마에서는 색조를 푸른 보라 쪽으로 20% 돌린다. 그대로 어둡게만 하면 민트는 숲색, 살구는
  흙색이 된다. 화면이 못 내는 색은 낼 수 있는 데까지 옅게 한다. 유리 창에서는 재질의 회색이 섞이지 않게 고른 진하기만큼 더 덮는다. 기기를 바꾸면 색이 번져 가고(`Glide`), 끊긴 기기와 기기 하나뿐인 집은 물들이지 않는다.
- 입히는 정도는 설정 「연결 기기 · 기기 색 입히기」에서 고른다(`device_tint.rs`): 입힐 곳(안 입히기·사이드바만·창까지, 처음 값은 창까지)과 진하기·창 진하기·밝기(0~100, 처음 값 50). 기기마다의 색은 견본 아홉 개나
  색 고르기로 아무 색이나 된다. 넷 다 계정으로 맞춰지고 폰의 기기 설정에도 나온다. 팔레트 값 그대로가 필요하면 `theme::pane_base`·`header_base` 를 읽는다.
  목록 왼쪽에 기기색 세로줄을 세웠다가 「이 선은뭐여」로 걷었다. 보는 칸의 테를 기기색으로 두르는 것도 노란 기기가 「확인」과 헷갈려 쓰지 않는다.
- 칸 바탕은 `theme::seat_ground` 다. 밝은 테마에서는 흰 쪽으로 떠오른다 — 글자색을 섞던 때는 바탕과 같은 회색이라 칸이 안 보였다.
- 이름 줄에 마우스를 올리면 닫기가 서고, 두 번 누르면 이름을 고친다. ⌘N 번호는 이름 뒤에 흐리게 선다.
- 설정 「창과 칸 · 방의 칸」에서 「접고 펴기」(`sidebar_rooms: "fold"`)를 고르면 이름 앞에 꺾쇠가 선다. 보는 방은 저절로 펴지고 떠나도 펴진 채로 있으며, 꺾쇠나 이름을 누르면 접히고 펴진다. 접혀 있던 다른 방의 이름을 누르면 그 방으로 가면서 펴진다. 이때 이름 고치기는 0.35초 안에 두 번 누르기다(천천히 다시 누르면 접기). 접힌 방은
  이름 줄 끝에 가장 급한 칸의 상태를 말한다. 칸을 끌어 접힌 방 위에 0.5초 머물면 펴지고, 끌기가 끝나면 도로 접힌다. 펴고 접은 것은 세션(`sidebar_room_cards`·`collapsed_rooms`)에 남는다.
- 이 기기 방과 다른 기기 방이 `room_row` 의 자리 계산과 그림을 함께 쓴다.
- **폰 방 목록은 옆으로 밀어 기기를 바꾼다**(`hub_swipe.dart HubDeviceSwipe`, 2026-12-26 「좌우 슬라이드로 기기변경하게하자」). 그 기기의 방들이 손가락을 따라오고 기기 줄은 제자리에 선다(`HubSwipeMoves`). 들어오는 쪽 가장자리에는 갈 기기의 이름이 선다.
  폭의 28% 를 넘기거나 휙 밀면 넘어가고, 넘길 만큼 밀리면 그 이름이 기기색으로 차며 한 번 톡 울린다. 차례는 기기 목록 차례고, 더 갈 기기가 없는 쪽은 무겁게 끌리다 돌아온다.
  탭이 여럿인 칸과 기기 줄은 제 옆 밀기가 먼저다. 「동작 줄이기」면 미끄러지지 않고 바로 바뀐다.
- **폰 칸 화면 머리의 프사도 상태를 따라간다**(`status_face.dart StatusFace`, 2026-12-24 「상단프사도 상태추적, 아웃라인 효과」): 사진은 그대로 두고 틈 3 바깥의
  원 테와 오른쪽 아래 표식이 말한다(확인·오류·완료 실선, 압축 진행률, 백그라운드 점선). 하는 중은 캐릭터색
  빛이 2.4초에 한 바퀴 돌고 입력 점이 앉는다. 자판이 떠 28 로 줄면 입력 점은 빼고 테만 둔다. 완료는 원본이 준 시한과 폰이 끝남을 본 때부터
  6초 가운데 늦은 쪽까지다. 뒤에서 도는 일만 있으면 이름 아래 글도 지도 칸처럼 그 일의 이름이다. 연결이 끊기면 사진만 남는다.
- **폰 칸 화면에도 같은 방의 다른 칸이 선다**(`room_faces.dart`, 2026-12-30 「폰도 똑같이 맞춰줘」): 데스크톱의 크게 보기 띠와 같은 얼굴·판·그림표다. 폰은 제목 아래 46 한 줄이고 자판이 뜨면
  접힌다 — 오른쪽 띠로 세우면 대화 폭이 8분의 1 줄어든다. 아이패드는 목록을 접었을 때만 데스크톱처럼 오른쪽 46 띠로 선다(펴져 있으면 배치도가 옆에 있다). 되돌리는 단추는 없다 —
  뒤로 가기와 목록 펴기가 그 일을 한다. 누르면 밀려 들어오는 움직임 없이 그 칸으로 바뀌고, 뒤로 가면 목록이다. 보내지 않은 대화 글은 칸마다 남는다.
- 격리 검증 `KASATERM_AUTOROOMS_DIR=<폴더>`(`KASATERM_MACHINES='[]'`)는 접고 펴기·방 옮겨 가기·새 방·끌어 머물기·기기 줄 밀기를 실제 이벤트 경로로 밟는다.

### 방·칸 숨김 (`sidebar_navigation/room_cards.rs`)

- 방 이름 우클릭의 「방 숨기기」는 사이드바 표시만 숨긴다. 실행 중인 셸·학생·원격 연결은 계속 유지한다.
  각 기기 아래 「숨긴 방 N」을 펼쳐 방 이름을 누르면 다시 표시한다. 숨긴 방은 클릭 영역과 스크롤 높이에서 함께 빠진다.
- 숨김은 세션의 `sidebar_room_cards`에 저장한다. 방마다 높이를 끌어 정하던 손잡이는 걷었다 — 높이는 칸이 쌓인 줄 수가 정한다. 로컬 방 재배치·삭제·복원 시 인덱스를 함께 옮기며, 원격 방은 기기·방 키로 구분한다.
- 격리 검증의 `KASATERM_AUTOROOMCARDS_DIR`은 우클릭 메뉴·숨긴 방 복원과 셸 PID 유지를 검사한다.
  같은 세션으로 `KASATERM_ROOMCARDS_RESTORE=1`·`KASATERM_SERVER_RESTORE_TEST=1`·`KASATERM_AUTORESTORE=restore`를 주면 재실행 복원도 검사한다.
- 칸 우클릭 메뉴는 이 기기·다른 기기 모두 「칸 닫기」「칸 숨기기」 두 줄이다. 숨긴 칸 줄에서는 「다시 보이기」 한 줄이다.
  다른 기기 칸 숨기기는 사이드바에서만 치운다. 그 칸은 원본 기기의 배치에 있고, 보기 창에서 빼면 거울 연결을 놓게 된다.
  숨긴 칸은 이 기기 숨긴 칸처럼 그 방의 칸들 아래 꼬리 줄로 남는다(좁은 폭 한 줄 「직접 숨김 · 이름」, Wide부터
  두 줄 이름·「직접 숨김」). 줄을 누르면 그 칸을 보러 가고, 우클릭 「다시 보이기」로 배치도에 돌려놓는다. 칸이 다 숨으면 본문은 0이다.
  열쇠는 기기 라벨과 원본이 싣는 `surface_key`다 — 칸 번호는 그 기기가 다시 켜지면 남의 칸이 받는다(이전 버전만 번호로 물러선다).
  세션의 `sidebar_room_cards.remote_hidden_cells`에 방 숨김과 함께 저장한다.

### 기기 숨기기 (`sidebar_navigation/hidden_devices.rs`)

- 기기 이름·기기 줄 우클릭과 기기 목록의 그 기기 하위 메뉴(기기 메뉴)에 「기기 숨기기」를 둔다. 켜진 기기는 「화면 보기」 아래, 끊긴 기기는 상태 줄 아래
  구분선 뒤다. 끊긴 기기에도 둔다 — 늘 꺼 두는 기기가 자리를 차지하는 것이 치우고 싶은 첫 까닭이다.
- 숨기기는 사이드바에서 그 기기를 치운다. 거울 연결·원본 칸·그 기기의 작업, 방 번호·단축키,
  하단바 기기 연결 칸은 그대로다. 숨긴 기기는 클릭 영역·끌어 이사 과녁·스크롤 높이에서 함께 빠진다.
- 다시 보이기는 방 목록 끝 「숨긴 기기 N」(방의 「숨긴 방 N」과 같은 접이 줄, 32px)을 펼쳐 기기 이름을 누른다. 같은 자리·같은
  모양이라 방을 다시 보이던 손이 그대로 기기도 찾는다. 설정 「연결 기기」 목록에 스위치를 두는 길은 숨긴 것을 찾으러 설정까지 가야 해서
  두지 않았다.
- 이 기기의 settings.json `sidebar_hidden_devices`(기기 라벨 목록)에 둔다 — 기기 순서·접힘과 같은 자리라 앱을 다시 켜도 남는다.
  계정으로 맞추지 않는다. 기기마다 보이는 「다른 기기」가 다르고, 한 화면에서 치운 기기가 다른 화면에서 말없이 사라지면 그 화면에서는
  왜 없는지 알 길이 없다. 명부에서 잠시 빠진 기기도 기억은 남겨 다시 붙으면 숨은 채로 돌아온다.
- 격리 검증 `KASATERM_AUTOHIDE_DIR=<폴더>`(`KASATERM_MACHINES='[]'`)는 켜진·끊긴 가짜 기기로 우클릭 메뉴 → 기기 숨기기 →
  「숨긴 기기 N」 펼쳐 다시 보이기, 다른 기기 칸 숨기기 → 꼬리 줄 우클릭 다시 보이기를 실제 이벤트 경로로 밟고 단계별 JSON·캡처를 남긴다.
  `KASATERM_AUTOHIDE_WIDTH`로 사이드바 폭을, 같은 설정 파일과 `KASATERM_HIDE_RESTORE=1`로 재실행 뒤 남는지 본다.

### 활동 보기 (`sidebar_navigation/activity.rs`)

- 메뉴 「보기 ▸ 활동 보기」(⌘.)나 이름 줄 메뉴에 꺼내 둔 눈 단추를 켜면 방 카드 대신 **손이 갈 칸만** 한 목록으로 선다. 이 기기와 다른
  기기의 칸을 함께 모으고, 거울 칸은 원본 기기 줄로 한 번만 센다. 접힌 사이드바에서 켜면 사이드바부터 편다. 다시 누르면 보던 자리로 돌아간다.
- 묶기는 급한 순(확인 필요 → 오류 → 끝남 → 하는 중)이 기본이고 설정 「창과 칸 ▸ 활동 보기 묶기」에서 방별로 바꾼다(`activity_group`).
  쉬는 에이전트 칸은 「활동에 쉬는 칸도 넣기」(`activity_idle`)를 켤 때만 맨 뒤에 선다. 셸은 하는 일이 있을 때만 나온다.
- 하는 중이 못 본 끝남보다 먼저다. 새 일을 시작한 칸의 지난 보고는 지금 활동이 아니다.
- 줄은 44px — 얼굴 26px 오른쪽 위에 상태색 점 7px, 첫 줄 세션 이름 12, 둘째 줄 「방 · 기기」 10.5 와 경과 시간. 확인 필요·오류는 그 아래
  20px 상자에 까닭(승인 대기·오류 문구)을 상태색으로 적는다. 좁은 폭에서는 까닭과 시간을 뺀다.
- 켜져 있는 동안 방 카드의 자리(`sidebar_layout`·`sidebar_navigation::draw`)는 비운다. 남기면 안 보이는 카드가 눌린다.

### 떠 있는 칸의 글자 고르기와 어디서나 듣는 키 (`auxterm/select.rs` · `macos_ui/hotkey.rs`)

- 떠 있는 칸·빠른 터미널에서도 끌면 고르고, 두 번 누르면 낱말, 세 번이면 줄이다. 복사는 화면에 보이는 그대로, ⌘C·⌘V 도 듣는다. 마우스를 받는
  프로그램에는 누름을 넘기고 ⇧ 를 누르면 우리가 고른다. 치거나 굴리면 고른 것을 놓는다.
- 어디서나 듣는 키는 셋이다 — 빠른 터미널, 「새 메모」(맥), 「앱 보이기·숨기기」(`app.toggle`, 뒤에 있으면 앞으로, 앞에 있으면 숨김). 기본 키는 없다.

### 부드러운 스크롤 (`scroll_glide.rs`)

스크롤백은 줄 단위로 옮겨지지만 화면은 새 자리로 미끄러진다(남은 거리가 32ms 마다 1/e). 휠이 굴린 줄 수는 귀띔일 뿐이고, 새 화면이 옛 화면을
그만큼 민 것과 글자로 같은지 본 뒤에만 미끄러진다 — 굴리는 사이 출력이 끼면 바로 옮긴다. 그림·얼굴이 있는 칸, 대화로 보는 칸, 대체 화면, 글자를
고른 칸, 동작 줄이기에서는 줄 단위로 옮긴다. 60Hz 녹화로 재면 장마다 3~13px 씩 움직이고, 끄면 15px 와 0 이 번갈아 나온다. 설정은 앱 일반의
「편집과 스크롤」, 기본 켜짐이다.

### 테마 전환 (`reveal.rs` · `settings.rs begin_theme_fx`)

바꾸기 직전 화면을 사진 한 장으로 떠 두고, 누른 자리(설정 창에서 고르면 창 가운데)에서 새 화면이 둥글게 번지게 사진을 걷는다. 가장자리는
창 대각선의 16% 폭으로 흐리다. 사진 한 장을 덮는 일이라 화면이 복잡해도 장마다 드는 값이 같고, 그동안 화면을 다시 짓지 않는다. 시계는
새 테마의 첫 장이 나간 뒤부터 잰다 — 글자를 모두 다시 굽는 그 장에 앞부분이 묻히지 않는다. 도는 중에 또 바꾸면 덮인 모습에서 잇는다.
움직임 줄이기나 가려진 창에서는 바로 바뀐다. 옛 배경색 블록 1천여 개가 부서지던 효과는 2026-12-22 걷었다 — 장면을 새로 그릴 까닭으로 치지
않아 커서가 깜빡일 때나 한 장씩 넘어갔다.

### 칸 바탕과 여백 (`pane_fill.rs` · `pane_options.rs`)

- **여백에 프로그램 색 잇기** 자동·끔·항상. 자동은 대체 화면(vim·htop)에서 가장자리 칸의 절반을 넘게 덮은 한 색을 칸 끝까지 잇는다. 항상은
  변마다 맞닿은 칸의 색을 그대로 뻗는다. 「칸 머리까지」는 그 색 위에서 머리 글자의 대비가 3 이상일 때만 칠한다.
- **초점 없는 칸** 글자(기본 30%)와 바탕(기본 0%)을 따로 흐린다. 바탕은 창 바탕색 쪽으로 물리고, 프로그램이 칠한 칸도 같은 몫으로 물려 여백과
  갈라지지 않는다.

### 커서 효과 (`kasa-gridview trail.rs`)

없음(기본)·잔상·혜성·불티·물결. 커서는 늘 새 자리에 바로 서고 효과만 옛 자리에서 따라붙어 0.26~0.52초에 사라진다. 도는 중에 또 옮기면 남은
꼬리에서 잇고, 칸 밖으로 새지 않는다. 움직임 줄이기에서는 그리지 않는다.

### 캐릭터를 껐을 때의 칸 번호 (`sprites.rs draw_pane_number`)

얼굴 자리에 선 로고·아이콘 오른쪽 아래에 칸 번호를 작게 얹는다(사이드바 줄·배치도 칸·활동). 상태는 배치도 테두리가 말한다.

### 터미널 찾기와 명령 팔레트 (`term_find.rs` · `palette.rs` · `kasa-pty state/find.rs`)

- **찾기** ⌘F. 칸 오른쪽 위 띠(폭 320·높이 34, 칸이 좁으면 줄인다)에 글 칸·`몇/전체`·위·아래·닫기. 새것(아래)에서 시작해 Enter 로 옛것(위),
  ⇧Enter 로 새것이다. ⌘G · ⇧⌘G 도 같다. 지금 자리는 주의색, 나머지는 강조색을 옅게 글 뒤에 깐다. 대문자를 섞으면 대소문자를 가린다.
  터미널을 누르면 띠는 남고 글자만 터미널로 간다. 감긴 줄에 걸친 말도 찾고, 검색은 뒤 스레드가 격자를 2천 줄씩 나눠 쥐며 한다 —
  다 쥐고 훑으면 그동안 출력과 그리기가 선다. 대화로 보는 칸과 떠 있는 창에는 아직 없다.
- **팔레트** ⇧⌘P 는 앱 동작(`app_actions` 표), ⌘P 는 모든 기기의 칸(손이 급한 순)과 방. ⌘P 에서 `>` 로 시작하면 동작을 찾는다. 가운데 위
  폭 580, 줄 38, 열 줄까지. 이름의 처음 → 이름 안 → 낱말이 다 든 것 → 영문 글자 차례 순으로 세우고, 띄어쓰기·조합형·대소문자를
  가리지 않는다. ↑↓·⌃J ⌃K 로 옮기고 Enter 로 고른다. 떠 있는 동안 웹 칸은 숨긴다(그 위에 못 그린다).

### 빠른 터미널 (`auxterm/quick.rs` · `macos_ui/quick_window.rs` · `macos_ui/hotkey.rs`)

- 어느 앱에서든 한 키로 여닫는 셸 하나. 방에 속하지 않아 사이드바·활동 보기에 서지 않고, 세션에 저장하지 않는다. 숨겨도 셸은 돈다.
- 키는 「단축키」 표의 「빠른 터미널」(`quick.toggle`)이고 기본은 비어 있다 — 온 시스템에서 듣는 키라 사람이 고른다. 맥은 Carbon 등록 단축키라
  손쉬운 사용 허락이 필요 없고, 다른 앱이 이미 쥔 키면 알리고 카사텀 안에서만 듣는다. Windows 는 앱 안에서만 여닫는다.
- 마우스가 있는 화면의 쓸 수 있는 자리에 선다. 위에 붙고 너비 100%·높이 45%다. 다른 창을 누르면 숨고, 키로 닫으면 열기 전 앱이 도로 앞에 온다.
  설정 화면에는 두지 않는다(2026-12-25). 자리·크기·투명도를 바꿔 쓰던 사람의 `quick_terminal_*` 값은 설정 파일에서 그대로 따른다. 「단축키」에는 키를 정해 둔 사람에게만 보인다.
- 앱을 깨우기 전에 이 창을 키·주 창으로 세운다. 먼저 깨우면 본창이 쓰던 앱을 덮으며 나와 초점을 가져가고, 이 창은 뜨자마자 숨는다.
- 머리의 단추는 지금 방의 칸으로 넣기·숨기기·닫기. ⌘W 는 닫기다.

### 메모 (`macos_ui/memo_window.rs` · [memo.md](memo.md))

- 화면에 붙는 종이 한 장이 메모 하나다. 처음 260×230, 최소 190×130. 위 띠 28 · 글 14 · 아래 줄 32. 색은 여섯(노랑 기본·초록·분홍·보라·파랑·회색)이고
  종이보다 진한 같은 색 띠를 위에 둔다. 앱이 어두우면 같은 색의 어두운 종이로 바뀐다. 글자는 먹색(어두우면 미색), 단추는 그 68%.
- 띠: 왼쪽 새 메모, 그 옆 쓴 캐릭터 이름(사람이 쓴 것은 비움), 오른쪽 색 점 여섯·고정핀·닫기. 메뉴를 거치지 않는다 — 색 점은 누르는
  즉시 종이가 바뀌고, 고정핀은 항상 위에 보이기를 켜고 끈다(켜면 채운 핀에 짙은 먹색). 지금 색은 점에 고리를 두른다. 점은 15 폭에
  지름 9 이고 띠보다 짙은 색이라 어느 띠 위에서도 보인다. 가장 좁은 190 에서도 여섯이 다 든다.
  띠를 잡아 옮긴다. 색 점을 잡고 끌어도 창이 따라온다.
- 지우기는 띠나 아래 줄을 오른쪽 클릭한 메뉴에만 있다. 되돌릴 수 없는 것을 띠에 꺼내 두지 않는다.
- 아래 줄: 왼쪽 알림(걸면 「오늘 18:30」처럼 때를 보인다), 오른쪽 「끝냄」.
- 닫기는 화면에서만 치운다. 「메모」 메뉴에 체크 없이 남고 고르면 다시 붙는다. 아무것도 안 적은 메모는 닫을 때 사라진다. 끝낸 것은
  「끝낸 메모 되돌리기」에 30일 있다. 지우기만 되돌릴 수 없어 묻는다.
- 앱을 앞으로 끌어내지 않는 판이다 — 다른 앱을 쓰다 눌러 적어도 본창이 따라 나오지 않는다. 본창을 닫아 앱이 숨어도 메모는 남는다.
  캐릭터나 다른 기기가 붙인 메모는 초점을 가져가지 않고 카사텀 창들 앞에만 선다. 다른 앱 위로 올리는 것은 사람이 누른 고정핀뿐이다.
- 새 메모는 마우스가 있는 화면의 오른쪽 위에 28씩 어긋나게, 메모에서 만들면 그 곁에 같은 색으로 선다. 옮긴 자리는 기억한다.
- ⌘C·⌘V·⌘X·⌘A·⌘Z 는 판이 메뉴보다 먼저 받는다 — 앱 메뉴의 복사·붙여넣기는 터미널 것이다. ⌘N 은 새 메모, ⌘W 는 닫기.
- 「새 메모」 키는 「단축키」에서 정하면 어느 앱에서든 듣는다. 기본은 비어 있다.
- 창은 맥에만 있다. Windows 는 CLI·알림·기기끼리 맞추기만 된다.

### 메뉴 막대와 단축키 (`app_actions.rs` · `macos_ui/menu_bar.rs` · `native_settings/shortcuts.rs`)

- 앱 동작은 표 하나(`app_actions::ACTIONS`)에 이름·글자·갈래·기본 키로 있고, 메뉴 막대·설정 「단축키」·키 처리·아이콘 툴팁·init.lua 가
  그 표를 읽는다. 동작을 더하면 표에 한 줄, 메뉴에 보일 것이면 `menu_bar.rs` 의 그 메뉴에 한 줄이다.
- 메뉴는 앱 · 파일 · 편집 · 보기 · 칸 · 이동 · 메모 · 창 · 도움말. 켜고 끄는 것과 여럿 중 하나를 고르는 것은 체크로 지금 값을 보인다.
  하위 메뉴 안의 항목은 위 메뉴가 말한 낱말을 빼고 쓴다(「칸 머리 ▸ 항상」).
- **파일·보기·칸·이동·도움말 메뉴는 키를 보여 주기만 한다.** NSMenu 가 키를 먼저 채 가면 설정 창·문서 창·확인 창에서 누른 ⌘W 가
  본창의 칸을 닫는다. 막대의 `performKeyEquivalent:`(`MainMenu`)가 그 키들을 받지 않고 돌려보내 창마다 제 처리로 간다.
  delegate 의 `menuHasKeyEquivalent` 로 막던 것은 듣지 않았다 — 설정 창·떠 있는 창에서 누른 ⌘D 가 본창을 나눴다(2026-12-22).
- 고친 키는 settings.json `shortcuts`(동작 이름 → `shift+cmd+d`, 빈 글자는 키 없음)에 둔다. 이미 쓰는 키를 넣으면 앞 주인에게서 떼고
  누구 것이었는지 알린다. 옮긴 동작의 옛 기본 키는 아무 일도 하지 않는다. 기기마다 자판·OS 가 달라 계정으로 맞추지 않는다.
- 키 칸(`KeyField`)은 누르면 「키를 누르세요」가 되고 다음 키를 받는다. ⌫ 는 떼기, Esc 는 그만두기, 고친 줄에만 「기본 키로」가 선다.

### 사이드바 움직임 (`motion.rs` · `chrome/slide.rs`)

다른 터미널(Rex 1.0)의 사이드바를 120fps 로 실측해 시간·곡선·무엇이 움직이는지만 맞췄다(2026-12-16). 그림·코드는 옮기지 않는다.

- 여닫기(타이틀바 단추): 사이드바 내용은 제자리에 두고 **칸 묶음이 미끄러지며** 덮거나 드러낸다. 280ms, 5제곱 ease-out
  (처음 50ms 에 절반 넘게 가고 끝에서 길게 가라앉는다 — 실측도 여닫기 모두 약 250ms 에 1px 안으로 들어왔다).
  칸들은 오른쪽 끝을 지킨 채 왼쪽 끝을 따라 같은 비율로 늘거나 준다. 사이드바 칼럼은 미끄러지는 끝까지만 칠하고 그 밖은 자른다.
  토글 단추는 닫힌 자리와 열린 자리 사이를 같은 곡선으로 옮기며, 그리기와 클릭이 같은 자리를 본다.
- 터미널 격자는 한 번만 맞춘다. 열 때는 시작에서 끝 크기(좁은 쪽)로, 닫을 때는 끝난 뒤에 맞춘다. 그래서 미끄러지는 동안
  칸은 늘 글자판보다 넓고, 글자가 잘리거나 프레임마다 다시 감기지 않는다(실측한 쪽은 매 프레임 다시 감는다).
  도중에 다시 누르면 지금 자리에서 반대로 간다. 칸 위에서 두 손가락으로 옆으로 70px 쓸어도 여닫는다(사이드바 위에서는 옆 기기로 간다. 설정: 두 손가락·⌥ 누르고·끔) — 그림·문서 칸 위에서는
  그 칸이 옆으로 움직인다. 탭을 위에 두었거나 파일트리 칼럼이 열려 있으면 미끄러지지 않고 바로 바뀐다.
- 높이·자리는 열쇠마다 마지막 목표로 300ms 3제곱 ease-out 으로 가라앉는다. 그리기와 클릭 판정은 같은 장면 시각의 값을 본다.
  바뀜(2026-12-17): 300ms 3제곱 → 스프링 0.27초, 새 줄·칸 150ms 바로 떠오름 → 130ms 뒤 60ms, 사라진 줄 바로 빠짐 → 제자리에서 60ms 흐려짐 → B 절 「움직임 토큰」
  - 방 접기·펴기: 카드 높이가 가라앉고 아래 카드는 그만큼 따라온다. 카드 안 줄·배치도는 카드 경계로 잘려 덮이고 드러나며,
    펴진 정도에 smoothstep 을 씌워 흐린다(접을 때 약 160ms 면 거의 안 보이고, 펼 때도 그쯤 다 떠오른다).
    카드 밖으로 나간 부분은 클릭도 안 된다.
  - 기기 묶음·다른 기기 방의 접기·펴기도 같은 높이·흐림을 쓴다. 기기 묶음은 몸통 높이에 펴진 정도를 곱해, 안의 방이
    따로 가라앉는 중에도 묶음이 그 뒤를 늦게 쫓지 않는다.
  - 항목이 생기고 사라질 때: 목록 줄·배치도 칸은 pane 마다 자리를 기억한다. 자리가 바뀌면(차례 정렬·분할·닫기·끌어 옮기기)
    지금 자리에서 새 자리로 가라앉고, 방 카드 높이도 함께 늘고 준다. 새로 생긴 줄·칸은 150ms 동안 흐림에서 떠오른다.
    사라진 것은 바로 빠지고 남은 것이 그 자리를 메운다. 앱을 켠 직후 600ms 안에 처음 본 것과 30초 넘게 안 보였다
    다시 나타난 것은 각각 원래 있던 것·새로 생긴 것으로 친다.
  - 방을 옮기거나 닫으면 방 번호로 맨 높이도 같이 옮긴다. 세션을 복원하면 처음부터 그 높이로 선다.
- 접는 중인 방·기기 묶음은 그림만 가라앉고, 접기를 누른 장면부터 클릭·손잡이가 빠진다. 펴는 중이면 묶음 경계 안에 들어온 만큼만 눌린다.
- 검증 리그는 접고 편 뒤 움직임이 가라앉을 때까지 그린 다음 다음 자리를 찾는다(`settle_sidebar_motion`) — 접히는 중에는 아래 머리가 아직 화면 밖일 수 있다.
- 끌기 중(방 높이 손잡이·사이드바 폭)에는 가라앉히지 않고 손을 그대로 따른다.
- 동작 줄이기: macOS 「동작 줄이기」, Windows 「애니메이션 효과」 끔이면 모든 움직임 없이 바로 선다(2초마다 다시 읽는다).
  검증은 `KASATERM_REDUCE_MOTION=1` 로 같은 길을 켠다.
- 움직이는 동안만 8ms 주기로 그리고, 멎으면 펌프에서 빠진다.

### PC 사이드바 폭 단계 (`chrome::Density` · `chrome/sidebar.rs`)

- 기준은 창 폭이 아닌 실제 사이드바 논리 폭이다. 기존 Icon(<124)·Compact(124~167)·Full(168~319)을 유지하고 Wide(320~479)·Spacious(480 이상)를 더한다. 다른 칼럼의 `Density::of` 문턱은 바꾸지 않는다.
- 목록 행은 Icon·Compact 28px 한 줄, Full 40px 제목·진행 눈금, Wide 48px 제목·상태 설명, Spacious 56px 제목·상태 설명이다. 얼굴은 20px, Spacious는 26px다. 상태 설명은 확인 필요·작업 중·백그라운드 작업·입력 대기·닫힌 칸을 구분하고 경과 시간은 오른쪽에 예약한다. 부제 시작은 위 22px(56px 행은 29px)이며 눈금은 마지막 6px 위치에 둔다.
- 하단 44px 트레이는 고정하고 Windows 는 Wide부터 기기 추가의 연결 설명을 함께 표시한다(맥은 아이콘 줄).
- 배치도는 실제 칸의 배치를 보존한다. 기본 높이 `clamp(36 + 13 × 칸 수, 46, 150)`에 Wide부터 `사이드바 폭 / 240`(최대 2.2)을 곱한다.
- 배치도 프사는 충분한 공간에서 26px로 고정한다. 방·사이드바를 늘려도 프사가 함께 커지지 않으며, 아주 작은 칸만 줄여 담는다. 걷기와 얼굴은 같은 상자를 쓴다.
- 세션 이름은 `sidebar_map.rs`에서 로컬·원격·별도창에 같은 배치를 쓴다. 낮고 넓은 칸은 얼굴 옆에, 높은 칸은 얼굴 아래에 12pt 본문색으로 1~2줄을 표시한다. 공간은 실제 칸 크기로 판단하고 사이드바의 Wide 여부로 숨기지 않는다. 아래 탭 점·진행 눈금과 겹치지 않는다.
- GIF 얼굴은 합집합 크롭을 유지하며 128px 이하 원본은 축소하지 않는다. 큰 원본만 고품질로 줄여 Retina에서 32px 캐시를 다시 확대하던 손실을 피한다.
- 별도창은 좁을 때 최대 폭 40px·행 높이 30px, Wide부터 최소 폭 120px·행 높이 64px 타일로 가능한 열 수를 채운다. 타일 간격 3px, 넘치는 칸은 다음 줄로 보내며 높이·스크롤·히트 영역을 같이 늘린다.
- 보관 행·창 밖 셸은 기본 22px, Wide부터 40px로 제목과 보관 사유 또는 폴더·실행 상태를 나눈다. 좁은 폭에서는 장식·부제부터 접고 닫기·펼치기 동작은 남긴다. 창 밖 셸의 일괄 닫기는 168px 미만에서 26px 아이콘 단추다.
- 로컬 방·원격 방은 같은 높이 계산을 쓴다. 스크롤 한계·렌더·클릭은 같은 폭의 측정값을 공유하며, 폭 변경 시 숨겨진 히트 영역을 남기지 않는다.

### 끊긴 기기 (`sidebar_navigation.rs` · `statusbar.rs` 기기 연결 · `info.rs` 기기 메뉴)

연결 기록의 판정·이유는 [machine-link.md](machine-link.md). 여기엔 모양만.

- 명부에 있는 기기는 끊겨도 탭을 지우지 않는다. 상태 줄(11pt `text_dim`)은 「끊김 · 이유 · 마지막으로 닿은
  시각」 — 하루 안이면 `15:32`, 그 전이면 `2일 전 15:32`, 닿은 적이 없으면 「닿은 적 없음」. 폭이 모자라면 잘린다.
  무엇이 꺼졌는지 알면([machine-link.md](machine-link.md) 「무엇이 꺼졌나」) 「끊김 · 이유」 대신 「카사텀 꺼짐」·「기기 꺼짐」·
  「카사텀·카사데스크 꺼짐」. 붙은 기기는 「연결됨 · 카사데스크 꺼짐」. 판정 말은 기본 폭 240 에서 시각까지 안 잘리게 짧게 둔다.
- 기기 아이콘 오른쪽 아래 모서리에 켜짐 점(6, 둘레 1.5 `panel_bg` 고리): 다 붙음 `success`, 일부만 꺼짐·기기는 켜짐 `attention`,
  기기 꺼짐·모름 `text_mute`. 꺼짐을 빨강으로 두지 않는다 — 늘 꺼 두는 기기가 늘 경고로 보인다. 좁은 사이드바는 펼침
  화살표 자리 오른쪽 위.
- 본문은 방 대신 줄 하나(44, `PANE_H`): 위 8 에 판정 풀이(「기기는 켜져 있어요 · 카사텀을 켜면 붙어요」), 없으면 이유
  전문(11pt `text_dim`), 위 25 에 「15:32까지 · 방 N개는 붙으면 돌아와요」
  (10pt `text_mute`, 기본 폭 240 에서 안 잘리는 길이). 재시작 전에 보던 그 기기 방이 다시 열리기를 기다리면 그 줄은
  「보기 방 N개는 붙으면 다시 열려요」. 지난 방을 흐리게 남기지 않는다 — 누르면 닿지 않는 기기에 거울을 열게 된다.
  다시 붙으면 폴링이 방을 저절로 되돌린다.
- 명부에서 빠진 기기(손님 기한·명부 파일 못 읽음·계정 동기화 주소 못 풂)도 같은 모양으로 남는다. 설정에서 사람이 지운
  기기만 바로 사라진다.
- 머리의 이름·상태 자리(+ 단추 왼쪽까지)에 올리면 연결 기록 툴팁 — 사이드바 툴팁과 같은 판(`draw_hover_tip`). 첫 줄
  「<기기> 연결 기록」, 판정이 있으면 「지금 기기 꺼짐 · 풀이」 한 줄, 그 아래 새 것부터 8개(「15:32 끊김 · 이유」·
  「15:40 붙음」), 끝에 「원문: …」 한 줄. 판정이 머리를 차지해도 길의 이유는 여기서 본다.
- 하단바 기기 연결 칸은 끊긴 기기도 센다 — 「직통 2·끊김 1」, 다 끊기면 「끊김 N」. 점 색은 붙은 길의 질만 본다(다 끊겼을
  때만 나쁨) — 늘 꺼져 있는 기기 하나가 점을 늘 빨갛게 두지 않게. 팝오버의 끊긴 줄은 오른쪽에 「끊김 · 15:32」(11pt
  `text_mute`), 그 아래 14 를 더 써서 이유 한 줄(10pt `text_mute`, 이름과 같은 x 32).
- 하단바 팝오버의 기기 줄도 판정이 있으면 「끊김 · 이유」 대신 판정.
- 기기 메뉴(머리의 …)의 끊긴 기기 줄도 머리와 같은 줄(판정 또는 「끊김 · 이유 · 시각」). 기기 메뉴에는 데려오기 항목을 두지 않는다 — 칸을 이 기기로
  끌어 놓는 것이 같은 이사다(아래 「기기 간 끌어 이사」). 끊긴 기기 메뉴에도 「기기 숨기기」가 선다(위 「기기 숨기기」).

**폰은 다르다 — 지난 방을 흐리게 남긴다.** 폰은 들고 다니다 망이 끊기는 일이 잦고, 앱을 켜는 순간에도 데스크톱
확인이 끝나기 전이라 지난 방이 사라지면 허브가 통째로 비었다(2026-11 「모바일도 기기 연결 안 돼도 컴터처럼 다
뜨게」). PC 가 지난 방을 지우는 까닭(누르면 닿지 않는 기기에 거울을 연다)은 폰에서 누름의 뜻을 바꿔 피한다 — 끊긴
학생을 누르면 마지막으로 본 화면([offline-conversations.md](offline-conversations.md))이 읽기 전용으로 열리고, 기기에
닿아야 하는 조작(입력·새 방·방 고치기·끄기·끌어 옮기기)은 달지 않거나 누르면 까닭을 한 줄로 알린다. 모양은 아래
「카사모바일 폰」의 허브 항목.

### 기기 간 끌어 이사 (`drag_transfer.rs` · `sidebar_navigation.rs`)

- 놓는 자리: 다른 기기의 방 카드·배치도 칸이면 그 방, 그 기기의 동그라미나 펴 둔 방 목록 빈 곳이면 **그 기기의 새 방**,
  이 기기 방 카드·칸이면 데려오기, 다른 기기 칸을 **이 기기 동그라미**에 놓으면 이 기기의 새 방으로 데려오기다. 새 방 이름은
  출발 방 이름을 잇고, 「3번 방」 같은 자리 번호나 빈 이름이면 「이사 온 방」. 끊긴 기기·같은 기기 탭에 놓으면 알림으로만
  거절한다.
- 출발 신원은 **누르는 순간** 고정한다. 이 기기 칸은 앱 상태에서 바로 읽는다. 다른 기기 칸은 누를 때 화면이 보던 칸 열쇠
  (거울 연결이 확인한 것과 기기 목록의 `surface_key`)를 함께 고정하고, 그 열쇠의 관측이 있으면 쓰고 없으면 누를 때 보낸
  조회가 같은 열쇠일 때만 받는다. 놓은 뒤 「다시 끌어 주세요」로 돌려보내지 않는다 — 조회가 끝나는 대로 이어 간다.
  화면 열쇠를 모르거나 둘이 엇갈리면 「목록을 새로 고친 뒤 다시 끌어 주세요」, 그 기기가 열쇠를 안 싣는 이전 버전이면 「새 버전으로
  올려야」로 거절한다 — 칸 번호만으로는 고르지 않는다.
  도착 방은 **놓는 순간** 고정한다(이 기기는 앱 상태, 다른 기기는 5초 안 관측, 없으면 놓은 직후 조회). 그 뒤 칸이 다른
  세션으로 바뀌었거나 방이 사라졌으면 엔진이 신원 대조로 거절한다.
- 놓으면 앱 안 확인 카드(위 「창 닫기 확인」의 공용 카드)로 한 번 묻는다. 제목 「<학생>을(를) 옮길까요?」
  (이름을 모르면 「이 대화를 옮길까요?」), 설명 두 줄 「<출발 기기> → <도착 기기>[ · 새 방]」·「하던 작업이 있으면 끝난 뒤 옮겨요.」,
  단추는 「옮기기」(`accent` 채움)·「취소」. Enter·Esc 는 둘 다 취소다 — 카드를 못 보고 칸에 치던 Enter 가 대화를 보내면 안 된다.
  같은 기기 안 자리 옮기기는 묻지 않는다. 놓는 순간 거절이 정해진 끌기(끊긴 출발 신원·빈 셸·이전 버전·세션 번호 없음)는 묻지 않고
  까닭만 알린다.
- 「옮기기」를 누른 그 프레임에 알림 「이사를 시작했어요 · …」이 서고, 도착 기기의 상태 줄이
  `accent` 로 「이사 받는 중 · 단계」가 된다. 단계는 출발 세션 확인 → 도착 방 확인 → 옮기는 중(또는 「지금 작업이 끝나길
  기다리는 중」). 엔진이 끝내면 원래 상태 줄로 돌아온다. 같은 기기 안 자리 옮기기는 알림만 쓴다.
- 「도착」 문구는 엔진이 도착 세션을 확인한 뒤에만 쓴다. 놓은 뒤 1초 안에 보장하는 것은 이 진행 표시까지다. 실제 완료
  시간은 대화 크기와 CLI 재개에 달려 있어 화면에 시간을 약속하지 않는다. 결과를 확인하지 못한 이사는 성공으로 말하지
  않고, 같은 칸을 다시 놓아도 두 번째 이사를 시작하지 않는다.
- **방째 옮기기**: 이 기기 방 줄을 잡아 다른 기기에 놓으면 그 방의 Claude·Codex 대화를 모두 그 기기의
  새 방 하나로 옮긴다(카드 아래 배치도 칸을 잡으면 칸 하나만 끈다). 머리 위에 있는 동안은 방 순서 삽입선을 숨긴다.
  확인 카드는 제목 「「<방>」 방을 옮길까요?」, 설명 「이 기기 → <도착 기기> · 새 방」·「방의 Claude·Codex 대화를 이름
  그대로 한 방에 옮겨요. 남는 빈 셸은 닫아요.」·「하던 작업이 있으면 끝난 뒤 옮겨요.」. 대화는 쉬는 것부터 하나씩 옮기고, 기기
  머리 단계는 「옮기는 중 · 옮긴 수/전체」. 끝나면 「「<방>」 방의 대화 N개를 옮겼어요」, 못 옮긴 것이 있으면 첫 까닭을 붙인다.
  다른 기기 방의 보기 창은 방째 옮기지 않고 까닭만 알린다.
- CLI·본인 세션·덮개 이사도 같은 대화 재개 확인을 거친다. 예약 안내에는 아직 도착 전임을 표시한다. 앞선 이사 중 접수한
  실행 중 세션은 신원을 고정해 대기하며, 도착 기기가 재개 확인을 지원하지 않거나 작업 폴더가 없으면 출발 세션을 유지한다.

### 상태 테두리 (`pane_signal.rs`)

색의 자리를 나눈다 — **보는 칸을 두르는 색은 어디서나 그 칸의 캐릭터 색 하나다**(2026-12-26 「아웃라인 캐릭터 색으로 통일하자」). 창 테두리와 배치도의 보는 칸은 `pane_options::focus_tone` 한 값을 받고, 입력칸 줄과 이름표,
폰·태블릿의 화면 테두리·프사 둘레를 도는 빛·목록의 보는 칸도 그 캐릭터 색이다. 창은 캐릭터 색인데 배치도는 흰색이던 때는 같은 칸을 가리키는지 안 읽혔다. 하루 강조색 하나로 맞춰 봤다가(v0.2.405) 되돌렸다 —
누구 칸인지가 테두리에서 사라진다. 맨 셸과 에이전트 목록 보기는 강조색이고, 「창과 칸」의 초점 색에서 강조색·팔레트·글자색을 고르면 창과 배치도가 함께 따라간다.
기기는 바탕색이, 상태는 배치도 칸 테두리가 말한다. 배치도 칸·목록 줄,
이 기기와 다른 기기가 `PaneSignal::of` 한 판정을 쓴다. 겹치면 표의 위쪽이 이긴다.

**창에는 비나 프로세스바만 온다** — 설정의 「작업 중 표시」에서 고른다([weather.md](weather.md), 2026-12-22 「설정에서 프로세스바랑 선택할수있게」). 상태 테두리 색·우산 차양·무지개 띠·물방울 윤곽을 창에도
그려 봤다가 걷었다. 예전에 내 차례를 말하던 `attention` 테두리 깜빡임도 없다. 창의 압축 몫은 「압축 N%」 칩이 말한다.

| 상태 | 배치도 칸 테두리 1.5 | 배치도 칸 안 |
|---|---|---|
| 내 차례(승인·질문) | `attention` | 손 흔드는 캐릭터(`wave`), 느낌표 「확인」, 같은 색 판이 1초로 숨쉰다 |
| 압축 중 | `accent` 를 글자색 쪽으로 45%, 왼쪽 위부터 시계 방향으로 몫만큼 | 걷는 캐릭터, 「N%」 |
| 하는 중 | 그대로 | 걷는 캐릭터, 시계 「12분」(1분 전에는 「작업」), 「작업 날씨」를 켰으면 비 |
| 오류로 멈춤 | `danger`, 난 순간 반 초 흔들린다 | 얼굴, 삼각형 「오류」, 옅은 붉은 판 |
| 끝남(못 봄) | `accent` | 만세하는 캐릭터(`cheer`), 체크 「완료」, 같은 색 판이 2초로 숨쉰다 |
| 뒤에서 도는 중(끝남과 겹쳐도) | `accent` 점선(획 5.5·틈 4) | 얼굴, 겹친 판과 그 일의 이름 「배포 감시 +1」 |

- 턴이 끝난 순간에는 그 칸이 1.8초 동안 번쩍인다 — 지금 탭과 칸 몸을 한 덩어리로 감싼 윤곽(`draw_head_ring`)을 `accent` 2px 와 그 밖 5px 28%로 두르고 걷힌다.
  머리 줄을 통째로 초록으로 칠하던 때는 탭 밖 빈 자리까지 물들어 창에서 떨어진 띠로 떠 보였다.
- 이 표는 「테두리로 말하기」 시안에서 끝남만 초록 대신 강조색으로 바꾼 것이다(2026-12-22 「여기에서 완료만 강조색으로」). 하는 중은 시안의
  도는 빛 대신 칸 안에 비를 내린다(「도는거 말고 기존 비오는거」). 우산·무지개·번개구름·고인 물·물방울 점선은 그려 봤다가 걷었다.
- **배치도 칸의 짜임**(`sidebar_map::layout` · 폰 `hub.dart _MiniCell`, 2026-12-23 「상태를 아이콘위주랑 명사형으로」): 두 줄이다. 위는 캐릭터(24, 폰 28)와 그 옆의
  상태 — 그림 12 + 명사 하나(10.5). 아래는 칸 폭을 다 쓰는 이름 한 줄(11.5). 폭 64·높이 48(폰 50)부터 이 모양이고, 낮은 칸은 한 줄로 줄여 상태를 그림만
  남기고, 더 작은 칸은 캐릭터와 오른쪽 위 그림만 선다. 낱말은 `Mark`(폰 `CellMark`)가 정한다 — 확인 · 오류 · 완료 · 뒤에서 도는 일의 이름(겹친 판) · 압축이면 몫 · 하는 중이면
  시간 · 휴식(달). 쉬는 맨 셸은 말이 없다.
  데스크톱 칸이 130(`room_row::CELL_WORDS_W`)보다 좁으면 글을 다 빼고 가운데 얼굴(최대 44)과 모서리 표식만 둔다(`cell_face`). 하는 중은 방 아이콘과 같은 초록 입력 점, 쉬는 중은
  흐린 달이다 — 둘을 얼굴만으로 뒀더니 「상태 안뜨고 스프라이트만 나오는경우」로 읽혔다(2026-12-24). 확인·완료는 같은 색이 깔린 칸 위라 꽉 찬 동그라미 그림과 본문색 글자를 쓴다.
  그 전에는 이름이 캐릭터 옆에 좁게 서서 「계정 설…」처럼 잘렸고 느낌표가 둘 사이에 끼었다. 이름 두 줄·캐릭터를 위에 둔 짜임과 나란히 그려 골랐다.
- **뒤에서 도는 일은 이름으로 적는다**(`agent_state::Behind`, 폰 `Pane.behindNames`, 2026-12-23): 「백그라운드」만으로는 무엇이 도는지 들어가 봐야 알았다. 백그라운드 셸·
  감시, 그다음 서브에이전트의 설명 첫 줄이고, 여럿이면 자리가 남을 때 「+1」을 붙인다. 이름이 길면 잘라 적고 30(폰 34)보다 좁으면 그림만 둔다. 같은 칸 뒤 탭에서 도는
  것이면 「뒤 탭」, 이름을 모르면 「백그라운드」다. 목록 줄 둘째 줄도 같은 이름이다. 다른 기기 칸은 `/term/panes` 의 `background`·`subagents` 로 읽는다.
- **움직이는 그림은 도는 일뿐이다**(`mark_motion.rs` · 폰 `mark_motion.dart`): 작업은 시계의 긴바늘이 6초에 한 바퀴, 뒤에서 도는 중은 겹친 세 장이 위에서 아래로
  1.8초마다 차례로 밝아지고, 압축은 위아래 꺾쇠가 1.4초마다 모인다. 확인은 1.6초에 한 번 콩콩 뛴다(2.4 · 1.1). 쉼·오류·완료는 가만히 있다. PC 는 장마다 그린 SVG 를
  바뀔 때만 넘기고(초당 4~9장), 폰은 한 시계로 초당 열두 번만 넘기며 안 보이는 탭에서는 멈춘다. 동작 줄이기면 모두 멈춘 그림이다.
- 칸 모서리는 6 이다. 점선과 압축의 찬 선은 둥근 윤곽을 그대로 따라간다 — 점선은 테두리 선 하나를 칸 바탕색으로 끊어 만들고 모서리 넷은 둥근 획으로 남긴다. 곧은 막대만 얹고
  모서리를 비우던 때는 점선이 칸과 따로 놀았다. 방 배치도 높이는 `44 + 20 × 칸 수`(66~200).
- 캐릭터는 어느 상태에서나 남는다. 몸짓은 얼굴 상자의 1.12 배라 테두리를 넘지 않는다. 몸짓 그림이 없는 테마는 얼굴로 선다.
- **안이 빈 `accent` 실선은 「지금 보는 칸」 하나만 뜻한다.** 끝남은 같은 색이지만 안쪽 판이 함께 찬다. 압축이 다 차면
  실선이 되므로 색을 밝혀 가른다. 보는 칸이 압축 중이면 그 선은 초점 실선 안쪽 2.5 에 긋고, 뒤에서 도는 중이면 점선도 초점 실선 안쪽 3 에 긋는다. 테두리는 숨쉬지 않는다 — 안쪽 판만 숨쉰다.
- 숨쉬기(`sprites::pulse`)는 꼭대기와 바닥에서 반을 쉰다. 그동안은 다시 그리지 않는다. 점선은 흐르지 않는다.
- 도는 중에 도구 하나가 실패한 것은 멈춘 오류가 아니라 테두리가 붉어지지 않는다. 시계 자리에 삼각형만 선다.
- 별도창 칸도 같은 그림이고 모서리의 나가기 아이콘이 다른 창에 있음을 말한다. 점선은 뒤에서 도는 칸만 쓴다.
- 폰·태블릿(`mobile/lib/pane_signal.dart`): 지도 칸은 위 표 그대로고, 학생 줄은 안쪽 판 없이 같은 테두리(모서리 12, 좌우 5·위아래 3
  안쪽)가 줄을 두른다. 오류는 줄 둘째 줄에 까닭을 `error` 색으로 적는다. 끝남은 안 읽은
  끝냄 쪽지가 있는 칸이다. 서브에이전트가 도는 칸도 점선이고 지도 칸 오른쪽 위에 수를 `accent` 로 남긴다. 손 흔들기·만세 그림은
  데스크톱 `/term/pose/<몸짓>/<slug>.png` 에서 받고, 그 길이 없는 옛 데스크톱이면 얼굴로 선다.

### 일하는 중 표시 — 스프라이트 (`render::activity_text`)

일하는 중은 테두리·진행 줄이 아니라 **얼굴이 말한다** — 학생이 걷고, 얼굴 없는 하네스 칸은 로고가 움직인다(탭·목록 줄·배치도
칸·별도창 칸 모두 같은 사슬). 칸 윤곽을 돌던 빛 조각은 걷었다(2026-12-21 「그냥 프로세스바는 다뺄까? 스프라이트로만
구분하고」). 도는 빛을 되살리는 안과 비를 견줘 비를 골랐다(2026-12-22).

「작업 날씨」를 고르면 데스크톱 터미널 칸과 폰의 학생 줄·지도 칸에 해당 상태에 선택한 날씨와 프로세스바가 나타난다.
폰에서 열어 둔 터미널과 대화에도 같은 효과를 그린다. 완료 상태를 6초 보여 준 뒤 쉬는 중 설정으로 돌아간다. 다음 상태의 날씨가 비어 있으면 효과가 걷힌다. [날씨 설정](weather.md)

- 압축 중: 끝이 있는 일이라 몫을 글로 말한다. 머리 있는 칸은 오른쪽 단추 무리 왼쪽에 「압축 N%」 칩(`accent` 0x33 판 ·
  `accent` 굵게, 몫을 모르면 「압축 중」), 머리 없는 칸은 칸 오른쪽 위에 같은 칩(10pt). 배치도 칸·목록 줄은 경과 시간 자리에
  「N%」.
- 칸 머리와 창 제목에는 기기를 적지 않는다(2026-12-30 「미러링 창 헤더에 기기 뭔지 뜨는거 필요없어」). 보는 기기는 창 전체의 색과 사이드바의 기기 줄이 말한다.
- 폰·태블릿: 일하는 중은 지도 칸·학생 줄·활동 목록의 얼굴 자리에 그 학생의 걷는 그림(`StudentWalk`)이 서고, 걷기를 못 받으면
  얼굴 그대로다. 나머지 상태는 아래 「상태 테두리」의 폰 항목을 따른다. 학생 얼굴이 없는 칸(캐릭터 없는 claude·codex·agy)은 얼굴
  자리의 하네스 로고가 데스크톱과 같은 일하는 움직임을 한다(아래 「얼굴이 없는 학생 칸」).

### 거울 칸의 원본 크기 표시 (`mirror_follow.rs paint_badge`)

다른 기기가 원본 격자를 쥐어 거울 칸이 남의 크기로 보이는 동안 칸 본문 오른쪽 위에 작은 표시를 띄운다. 규칙과 계기는
[mirror-render.md](mirror-render.md) 「원본 크기를 잡는 칸」.

- 꼴: 좁은 도구 모음 치수 — 높이 24px·글자 12px·좌우 여백 10px, 모서리 `radius_sm`, 채움 `surface_active` 에 채움 기준
  테두리(`panel_rect_outlined`). 본문 위·오른쪽에서 8px 안쪽. 원본이 칸보다 작으면 빈 자리고, 크면 글이 왼쪽에 몰려 대개
  빈 자리다 — 오른쪽 아래는 원본 TUI 의 입력 줄·상태줄과 겹쳐 쓰지 않는다.
- 말: 「다른 기기 크기 · 눌러서 맞추기」(글 `text`). 칸이 좁으면 「다른 기기 크기」, 그래도 안 들어가면 안 그린다.
  되찾는 동안 「크기 맞추는 중」(글 `text_dim`).
- 누름: 그린 사각형 그대로가 누름 영역이고, 셀 누름(선택·원본 앱 마우스)보다 먼저 받아 그 칸이 원본 크기를 되찾는다.
- 깜빡이지 않기: 비켜 선 지 0.4초 그대로일 때 띄운다. 떠 있던 표시는 「크기 맞추는 중」으로 이어지다 크기가 맞으면
  진다. 표시가 없던 칸은 맞추기가 0.4초 넘게 걸릴 때만 「크기 맞추는 중」을 띄운다. 방·탭을 오가 다시 보기 시작한 칸은
  비켜 선 것을 잊고 다시 잡으므로 표시가 뜨지 않는다.

### 깜빡임 멈춤 — 방을 보러 오면

- 손을 기다리는 칸·못 본 완료의 깜빡임(배치도 칸·목록 점·방 점)은 사람이 그 방을 보러 오면 멈춘다 —
  방으로 옮겨 올 때·앱 창이 다시 초점을 받을 때·그 방을 누를 때(2026-10-07 「pane 깜빡거리는 거 방 포커스하면 없어지게」).
- 멈춰도 상태는 서 있다: 배치도 칸 채움은 알파 90 으로 멈추고, 점은 꽉 찬 점.
- 끝남·기다림·오류가 새로 나면 그 칸이 다시 깜빡인다(`wake_blink`). 멈춘 칸은 프레임 펌프도 안 건다.
- 깜빡이는 동안은 값이 오르내리는 가장자리에서만 33ms 마다, 켜짐·꺼짐 구간은 그 끝에 한 장을 그린다. 사이드바의 대기 gif
  얼굴도 장 경계마다 그린다(`sprites::chrome_changes_in` · 전용 타이머, 걷기 타이머가 돌면 그 장에 얹힌다). 커서 깜빡임에
  얹혀 그리면 gif 장 순서가 건너뛰고 깜빡임이 제멋대로 번쩍여 미니맵이 깜빡이는 것으로 읽혔다(2026-11-20).

### PC 대화 보기 (pane ⋮ → 그려서 보기 — `chat_view.rs`·`chat_view/classic.rs`)

⋮ 전환의 두 이름은 무엇을 보이는지를 말한다 — 「그려서 보기」(paintbrush, 카사텀이 기록에서 그린 화면)와
「풀스크린으로 보기」(fullscreen, 원본 풀스크린 TUI 그대로). 머리 단추·⋮ 메뉴·툴팁이 같은 이름·아이콘을 쓴다.

**새로 디자인하지 않는다.** 기준은 claude classic 렌더러(`CLAUDE_CODE_DISABLE_ALTERNATE_SCREEN=1`, 2.1.299)가
카사텀 칸에서 내는 화면이다 — 요소·순서·글리프·색·들여쓰기는 그대로 두고, 하는 일은 기록을 칸 폭에 맞춰 접어
터미널 스크롤백처럼 한 줄기로 위로 쌓는 것뿐이다(2026-10-14 「tui풀스크린아닌걸 배치만 하면되는거」). 폰 대화 보기는
아래 「카사모바일 폰」 그대로다. 고칠 때는 같은 대화를 classic 칸과 나란히 찍어 대 본다(리그 `KASATERM_AUTOCHAT`).

- 격자: 터미널 칸과 같은 셀·같은 고정폭 글꼴. 지은 격자를 터미널 합성기(`compose_terminal_pane`)에 넘겨 학생 얼굴·
  배너 그림·표 꾸밈·프롬프트 띠·상태줄·입력칸 꾸밈이 터미널 칸과 똑같이 얹힌다(`TerminalPane::laid_out` — 거울
  다시 접기는 건너뛴다).
- 바닥: 진짜 화면에서 스피너·(풀스크린의 「◉ effort」 줄)·입력칸·상태줄을, 입력칸 대신 선택지 창(승인·질문 — 번호 없는
  `Deny`·`❯ Allow` 허락 창 포함, 판정은 아래 「카사모바일 폰」의 고르는 창)이 섰으면 그 창 머리 가로줄부터(밀려 올라갔으면 화면 맨 위부터) 옮겨 붙인다. 가로줄은 칸 끝까지 다시 긋고 끝의 세션 이름표는
  오른쪽에 둔다. 원본 칸 폭이 다른 거울은 바닥도 이 칸 폭으로 다시 짓는다(`chat_view/bottom.rs` — 접힌 입력 줄·선택지를
  되이어 글머리 뒤로 다시 접고, 오른쪽에 붙은 글은 오른쪽에, 코덱스 입력칸 바탕은 칸 끝까지). 커서 블록·한글 조합 글자는
  옮겨 간 자리에 선다. 그래서 치기·한글 조합·`/` 명령·선택지 답은 터미널과 똑같이 학생 TUI 로 간다. 바닥을 못 찾거나(`/config` 같은 판) 칸의 60% 넘게
  덮으면 그동안 진짜 터미널을 그리고, 닫히면 돌아온다.
- 대화 줄(위에서 아래로, 덩이 사이 빈 줄 하나): 배너 — 진짜 화면에서 본 배너 줄(claude 로고 세 줄·코덱스 `>_` 두 줄)을
  기억해 그대로 세운다. 그래서 기록이 아직 없는 첫 말 전 새 세션도, 말이 쌓여 화면 밖으로 밀린 뒤에도 맨 위에 선다.
  못 본 칸(중간에 연 칸)은 기록의 판·모델·폴더로 짓는다(로고 174·바탕 16, `Claude Code` 굵게, 나머지 `text_mute`) → hook 줄 `  ⎿  <Hook> says: …`(`text_mute`, 이어진 것끼리 빈 줄 없음) → 내 말 `❯ ` + 글(`text`, 백틱
  코드는 153, 줄 전폭 바탕 237 — 카사텀 띠 꾸밈이 덮는다, 이어지는 줄 들여 2) → 답(학생 얼굴이 있으면 턴 첫 답은 4×2,
  같은 턴 도구 뒤 답은 2×1 얼굴 + 한 칸, 없으면 `⏺ `(`text`); 마크다운은 얼굴 폭+1 들여, 문단·표·코드 사이 빈 줄,
  목록 `- `·`1. `, 굵게·기울임, 글 속 코드 153, 표는 `┌┬┐ ├┼┤ └┴┘` 칸마다 가름선, 칸 폭보다 넓으면 claude 처럼 칸 안에서 접고 머리글은 가운데·짧은 칸은 세로 가운데 — 코덱스 꼴 표도 같이 접는다) → 도구 `⏺ Name(인자)`(성공
  `success`·실패 `danger`·도는 중 `text_mute`, 이름 굵게) + `  ⎿  ` 결과 세 줄 + `     … +N lines (ctrl+o to expand)`
  (흐리게). 읽기 도구(Read·Grep·Glob·LS, `cat`·`ls`·`grep` 꼴 Bash)는 `  Read 1 file, searched for 1 pattern (ctrl+o to
  expand)`(`text_mute`, 수 굵게) 한 줄로 접는다. Write 는 `Wrote N lines to <경로>` + 줄 번호 붙은 열 줄, Edit 는
  `Added N lines` + 기록의 `structuredPatch` 그대로(번호 흐리게, 넣은 줄 77/22·지운 줄 203/52 띠가 오른쪽 일곱 칸 앞까지).
  생각은 classic 처럼 안 보인다. 턴 끝 `N초 걸려 끝났어요`(얼굴 2×1 또는 `◆`, 학생 색 — student-face mod 와 같은 글),
  압축 `✻ Conversation compacted (ctrl+o for history)`, 멈춤 `  ⎿  Interrupted · What should Claude do instead?`.
  다른 칸·카사텀이 넣은 말은 기록 원문(`⟦이름⟧ …`) 그대로 내 말 꼴 — 카사텀 쪽지 꾸밈이 얹힌다.
- 접힌 줄(`… +N lines`·읽기 묶음)은 누르면 펼치고 다시 누르면 접는다(ctrl+o 대신).
- 학생 그림(캐릭터 테마)은 터미널 칸과 같은 합성기가 이 격자에 얹는다 — 일하는 동안 스피너 줄에서 걷고, 쉬거나 끝나면
  입력창 위에 선다. 서 있는 그림(세 줄)이 글을 덮으면 합성기가 안 세우는데, 대화를 칸 폭에 다시 접으면 입력창 바로 위까지
  글이 차서 학생이 사라졌다. 그래서 학생 그림이 있는 칸은 바닥 위를 비운다 — 바닥 첫 줄이 입력창 테두리면 세 줄,
  effort·스피너 줄이 발판이면 두 줄(대화 끝의 빈 줄만큼 덜). 그 빈 줄은 바닥 몫이라 누름이 입력칸 커서를 옮기지 않는다.
- 올려 보는 동안 두 가지는 풀스크린 claude 것을 그대로 가져온다(2026-11-20 사용자 요청 — classic 에 없는 유일한 것들):
  지금 보는 턴의 내 말이 화면 위로 밀렸으면 대화 줄 맨 위 한 줄에 그 첫 줄을 붙인다(내 말 띠 그대로, 넘치면 `…`, 누르면
  그 말이 맨 위에 서게 간다). 대화 줄 맨 아래 가운데(스크롤바 칸 뺀 폭)에는 알약 ` Jump to bottom ↓ `(글 231·바탕 237,
  양옆 한 칸 — 2.1.329 실측) — 맨 아래를 떠난 뒤 답이 오면 ` N new messages ↓ `, 바닥에 선택지 창이 섰으면
  ` Waiting for your answer ↓ `. 누르면 맨 아래로. 둘 다 그 줄을 덮고, 고르기·복사는 기록 줄을 읽어 덮인 글도 빠지지 않는다.
- 스크롤바(`chat_view/scrollbar.rs`): 대화 줄 칸의 마지막 한 칸(`BAR_COLS`) — 대화 줄은 그만큼 좁게 접는다. 칸 경계의
  나누기 손잡이가 경계 양쪽 6px 를 먼저 받아 여백에 두면 눌리지 않는다. 손잡이는 쉴 때 폭 3.5 · `with_alpha(text, 0x66)`,
  올리거나 끄는 중 폭 5 · `0x99` 에 홈 `with_alpha(text, 0x14)`, 최소 높이 24, `pill_rect`. 대화가 한 화면에 들면 없다.
  손잡이 끌기는 잡은 자리가 따라가고, 홈 누름은 그 자리가 가운데 오게 옮긴 뒤 이어 끈다. 바닥(입력칸)에는 막대가 없다.
- 손: 휠·PgUp·PgDn 은 대화 줄을 넘기고 ⌥↑·⌥↓ 는 위·아래 내 말 줄을 맨 위에 세운다(아래로 더 없으면 맨 아래).
  그 밖의 키는 학생 TUI 로 가고(⌥←→ 단어 이동·⌥⌫ 단어 지우기 포함), 치기 시작하면 맨 아래로 돌아온다. 빈 입력칸·쉬는
  칸에서 0.8초 안의 두 번째 Esc 는 삼킨다(claude 되감기 창).
- 고르기(`chat_view/select.rs`, 카사뷰어 렌더 뷰와 같은 결): 끌어 고른 자리는 쌓인 대화 줄 번호라 휠로 굴려도 남고, 본문
  위·아래 밖으로 끌면 40ms 마다 대화가 따라 굴러(본문에서 두 줄 멀어질 때마다 한 줄씩 빨리) 화면 밖까지 고른다. 두 번 누르면
  낱말·세 번이면 줄, ⇧누름은 끝만 옮긴다. 고른 글이 있으면 ⇧←→·⇧⌥←→·⇧↑↓ 가 끝을 낱자·낱말·줄씩 옮긴다(없으면 TUI 로).
  ⌘A 는 대화 전부, ⌘C 는 글만 — 칸 폭에서 꺾인 줄은 빈칸 하나로 잇고 들여쓰기·얼굴 자리는 뺀다(코드 칸 들여쓰기·`⏺`·`❯`·
  표 테두리는 남는다). 바닥(입력칸·상태줄)은 바닥 줄끼리 고른다. 폭이 바뀌거나 묶음을 펼치면 고른 것을 버린다.
- 입력칸을 누르면(⌥클릭도 같다) claude 커서가 그 글자로 간다 — 같은 줄은 ←/→, 다른 줄이면 ↑/↓ 뒤 그 줄에 서면 ←/→.
  글 끝 너머는 글 끝, 글머리(`❯ `) 위는 글 처음, 넓은 글자 오른쪽 반은 그 글자 뒤. 흐린 제안 글은 입력 글로 안 센다.
- 데이터: 그 칸에 묶인 기록(jsonl·codex rollout)을 **처음부터** 1초마다 덧붙은 만큼 읽는다(`chat_view/history.rs`).
  대화 칸에 안 쓰이는 무게(그림 base64·`toolUseResult`·메타·첨부 줄)는 걷고 도구 결과·입력 2KB·생각 4KB 로 자른다 —
  135MB 기록이 5MB, 0.25초. 거울은 원본의 `/transcript-raw?history=1` 이 같은 함수로 답한다. 줄은 덩이마다 칸 폭으로
  펴 두고(바뀐 덩이만 다시) 보이는 만큼만 격자로 옮긴다.
- 격리 검증: `KASATERM_CHAT_FIXTURE=[%N:]<jsonl>` 은 기록이 안 묶인 칸(`%N` 이면 그 칸만, 가짜 claude)에서 그 사본을 읽는다 ·
  `KASATERM_AUTOCHAT="75000:toggle=%0;90000:scroll=999999;95000:jump=0"` · 손은 `KASATERM_AUTOCLICKS` 의 `drag:`·`opt:`
  와 `KASATERM_AUTOKEYS`(verify-app.md), 복사는 `KASATERM_TEST_CHAT_COPY_PATH` 파일로 받는다(사람 클립보드 안 건드림).

### 터미널 쪽지와 원본 TUI 전경

- 학생 보고의 `완료`·`실패`·`막힘`·`재시작 필요`·`승인 필요`는 모두 발신 학생의 메시지다. 대화 보기에서는 사람 말풍선과 구분하고 보고 상태를 남긴다. 예약·Claude·Codex·저장본에 같은 판정을 쓴다.

- 진행 문구의 `…`와 `...`는 같은 스피너 표식이다. 경과시간이 붙기 전·후와 Tip 행이 붙는 경우에 같은 학생 그림·색을 유지한다.
  글로우는 줄임표 끝 셀까지만 적용하고 시간·토큰 꼬리는 차분한 학생색을 쓴다. 본문 인용·불릿을 제외하는 기존 위치·시간 판정은 유지한다.
- 엔진의 작업 시작 신호가 도착하면 화면용 상태를 다음 그리기 전에 갱신한다. 정기 갱신을 기다리느라 첫 진행 줄만 기본색·별표로
  보이지 않게 하며, 사용량 변화만으로 이 즉시 갱신을 반복하지 않는다.
- tell의 `⟦이름⟧`은 그 표식이 차지하던 셀 안에서 `이름 ›`로 바꾼다. 본문은 원본 열을 유지해 인식된 웹 주소·파일 경로의
  클릭 영역, 선택·마우스 전달과 같은 좌표를 쓴다. 얼굴은 앞의 프롬프트 여백이 있을 때만 2셀×1행에 둔다.
- 학생색은 중립 본문에만 입힌다. ANSI 링크·오류색, 밑줄, 역상 선택, 숨김 표식은 보존한다. 보통 글자는 실제 셀 배경과
  최소 4.5:1이 되도록 기존 대비 함수를 거치며, 흐림 속성은 원본의 의미를 유지한다.
- 원본에 배경 띠가 있는 tell만 같은 발신자색을 어두운 바탕에는 18%, 밝은 바탕에는 10% 섞는다. 띠의 모양은 원본 그대로 두고
  색만 바꾼다: 줄 끝·여백까지, codex 가 띠 위아래에 두는 빈 띠 줄 한 줄씩까지 한 색이다(글 끝에서 끊으면 줄마다 끝이 들쭉날쭉하고
  빈 줄만 원본 띠색으로 남는다). 원본 띠색인 셀만 바꾸며 다른 ANSI 배경과 역상 선택은 그대로다. 이어지는 행은 양 끝 셀의 띠색이
  같을 때만 묶는다. 같은 띠 안의 문단 사이 빈 줄·들여쓴 표와 코드는 이어 칠하고, 다른 배경이나 다음 프롬프트에서는 끊는다.
  닫힌 TUI 판은 별도 보호 범위를 유지한다. 얼굴 자산이 없거나 캐릭터 표시를 끄면 tell은 원본 일반 메시지로 보인다.
- 사람이 친 지난 질문의 띠도 같은 비율(어두운 바탕 18%, 밝은 바탕 10%)로 칸 색을 섞고 글자는 보는 테마의 기본색으로 둔다. claude 의 `❯`
  띠는 글 끝까지만, codex 의 `›` 띠는 위아래 빈 띠 줄까지 원본 모양 그대로다. codex 는 띠색을 그릴 때의 바탕으로 한 번 정하고 지나간 줄을
  다시 안 칠해, 시스템 테마가 아침에 밝아지면 어두운 띠에 어두운 글자가 남았다(2026-12-26). 띠 위 빈 줄이 없는 `›` 줄은 목록 선택이라 원본이다.
- 머리(`⟦이름⟧`·`›`)가 화면 위로 밀려나도 띠의 색은 그대로다. 전체 화면 에이전트는 스크롤을 스스로 해서 스크롤백에 머리가 없다. 쪽지는 머리가 보이던
  때의 본문과 이 기기의 대화 기록에서 발신자를 찾고(`tell_memory.rs`), 못 찾은 codex 띠는 칸 색으로 칠한다. 빈 띠 줄로 끝나지 않는 바탕은 diff 일 수
  있어 원본이다.
- 최소 대비는 앱이 색을 직접 고른 글자뿐 아니라 **앱이 직접 고른 바탕 위의 기본색·ANSI 글자**에도 건다. 테마는 자기 바탕 위에서만 그 글자가
  읽힌다고 보장한다. 흐림 속성은 그대로 두고, 테마 바탕 위의 기본색도 손대지 않는다.
- 원본 TUI의 닫힌 테두리 판은 글자·색·위치를 보존한다. 같은 행의 바깥 본문만 꾸미고, 실제 이미지 영역이 판과 겹치는
  학생·배너·스피너·모델 아이콘·제목 테두리는 얹지 않는다. 원본 프로토콜의 인라인 이미지는 이 장식 제외에 포함하지 않는다.
- 본창·PC 미러·별도 터미널 창은 같은 합성 규칙을 따른다. 좁은 미러에서 줄이 접히면 원본 셀 대응표로 판의 보호 범위를 옮긴다.
  새 팝업 구조를 해석하지 못했을 때 본문 열을 옮겨 추측하지 않는다. 장식을 빼는 경우에는 그 그림을 위해 비웠던 원본 글리프도 돌려놓는다.

### 풀스크린 claude 프롬프트 이동 (`collab-hooks/claude-mods/prompt-nav`)

풀스크린(대체 화면) claude 칸 오른쪽의 스크롤바·프롬프트 눈금은 **2026-10-19 걷었다.** claude 가 스크롤을 쥐고 있어
카사텀이 직접 못 굴리고, 칸 안 mod(`collab-hooks/claude-mods/prompt-nav`)에 요청 파일 + 숨은 화음 두 번으로 부탁해야 했다.
한 번에 0.2~0.9초라 끌면 느리고 튀었고, 착지가 몇 줄 어긋났다. **다시 그리지 마라** — 스크롤바가 필요하면 우리가 스크롤을
쥐는 대화 보기에 둔다. 휠은 claude 가 직접 받는다.

mod 는 남는다. Option·Ctrl+↑↓ 는 claude 로 가 mod 단추가 앞뒤 프롬프트로 옮긴다 — 앞은 지금 턴의 머리가 맨 위가 아니면 그 머리로,
맨 위면 하나 앞으로, 마지막 다음은 맨 아래(따라가기). `/prompt-nav 3` 은 셋째 프롬프트(classic 렌더러면 「풀스크린에서만」).
턴을 여는 줄은 사람이 친 것, tell·다른 세션·예약이 넣은 것, 슬래시 명령이다. 배경 작업 알림과 SendMessage 전달, plugin
프롬프트 위의 출처 줄(`› Prompt from …`)은 세지 않는다. codex 는 mod 가 없다.

### 태블릿(카사모바일 아이패드 — `mobile/lib/wide_layout.dart`)

- 기준은 기기 종류가 아니라 **창 폭**이다. 스플릿 뷰의 아이패드는 폰만큼 좁고, 큰 폰을 눕히면 넓다.
- 학생 목록: 방 상자를 열 최소 폭 340·열 사이 10(상자 아래 여백과 같음)으로 되는 만큼 세운다. 폰 세로 1열,
  아이패드 세로 2열, 가로 3열. 높이가 달라 벽돌 쌓기(차례대로 가장 낮은 열, 같으면 왼쪽)로 놓는다. 기계 머리는 전체 폭.
- 학생 화면의 테 모서리: 아이패드 18, iPad mini 21.5. 짧은 변 600 이상이거나 긴 변 1000 이상이면 아이패드로 본다.
- 설정(`screens/settings.dart` · `screens/settings_window.dart`, 값은 `wide_layout.dart`): 아이패드(짧은 변 600 이상)는 데스크톱처럼 **떠 있는
  설정창**이다(2026-12-23) — 허브를 뒤에 둔 채 가운데 940×760(둘레 좌우 32·위아래 24 는 남긴다), 모서리 28, `border` 1px, 뒤는 검정 28% 로만 가려
  고른 색과 밝기가 바로 견줘진다. 그래서 「외형」의 미리보기가 없다. 닫기는 목록 머리의 닫기 단추·창 바깥·Esc. 하루 전 허브 오른쪽 판에 폈을 때는
  보던 터미널이 설정으로 바뀌었다.
  창 안과, 폭이 660(왼쪽 목록 320 + 방 상자 한 열 340) 이상인 눕힌 폰은 두 칸이다 — 왼쪽 320 은 폰 설정 첫 화면 그대로, 그 오른쪽 1px 선 뒤가
  고른 페이지. 그보다 좁으면 폰 판 그대로다.
  - 처음 열린 페이지는 목록 맨 위 「앱 일반」(데스크톱과 같다). 연 페이지 줄은 › 대신 강조 18% 물이고 선택 상태로 읽힌다.
    「앱 판」·「지난 설치 기록」은 폰처럼 그 자리 동작이다.
  - 오른쪽 칸은 페이지마다 제 길(Navigator)이라 그 안에서 여는 화면(일 권한·기기 이름 …)도 그 칸에 서고 뒤로
    가기도 칸 안이다. 다른 페이지를 고르면 그 길을 새로 시작한다.
  - 페이지는 내용 열 800(데스크톱 `CONTENT_MAX_W`) 상한으로 칸 가운데에 선다(가로 아이패드 13 에서 걸린다).
  - 알림 띠는 오른쪽 칸 것만 그 칸에 뜬다(칸마다 ScaffoldMessenger — 둘이 하나를 나누면 같은 띠가 양쪽에 선다). 눕힌 폰의
    노치 쪽 가장자리는 칸째 비켜 둔다(목록 여백이 고정이라).
- 하드웨어 키보드: Esc·⌘.(Esc 없는 매직 키보드)·Tab·Shift+Tab·PageUp/Down·Ctrl+글자는 늘 pane 으로.
  방향·지우기·Home/End 는 입력칸이 비었을 때만(글이 있으면 그 글을 고치는 키). Shift+Enter 는 소프트 키 ⇧↵ 와 같은 줄바꿈.
  Ctrl 조합은 pane 입력상자를 바꾸므로 입력칸을 보내지 않고 비운다. ⌘ 조합(붙여넣기 등)은 입력칸이 받는다.

### PC 셸 입력 편집 (`shell_edit.rs` · `shell_complete.rs` · `shell_edit/*.zsh`)

- PC 셸은 원본 터미널을 유지한다. zsh의 ZLE가 편집을 소유하는 동안만 향상된 키를 사용하고, 실행 중인 명령·TUI·vi 명령 모드·기록 검색에는 전용 편집 키를 보내지 않는다.
- ↑↓는 명시적 줄바꿈과 화면에서 접힌 줄 안에서 같은 열로 움직인다. 작성 중인 글의 경계에서는 처음·끝에 머물고, 빈 입력에서 기록 탐색을 시작한다. 기록 탐색 중에는 연속 ↑↓로 앞뒤 항목을 고른다.
- ⇧방향키는 실제 입력 범위를 선택한다. ⌥⇧←→는 단어, ⌘⇧←→는 화면 줄의 처음·끝, ⌘⇧↑↓는 입력 전체의 처음·끝까지 고른다. ⌘A도 현재 입력 전체를 고른다.
- 선택 뒤 Backspace·Delete·타이핑·붙여넣기는 고른 범위에 적용한다. ⌘Backspace와 ⌘Delete는 커서 앞·뒤 줄만 지워 반대쪽 글을 남긴다. ⇧Enter는 실행하지 않고 줄을 추가한다. ⌘C/X와 ⌘Z/⇧⌘Z는 복사·잘라내기와 실행 취소·다시 실행이다.
- 마우스로 선택한 입력은 프롬프트 시작점과 화면 글을 함께 검증한 뒤 편집한다. 낡은 화면 좌표로 바뀐 명령을 지우지 않으며, 지난 출력의 선택으로 현재 입력 한 글자가 지워지지 않게 한다. 자동완성도 셸의 현재 입력·커서·선택 상태를 대조한 뒤 수락한다.
- **흐린 글자**(`autosuggest.rs`): 친 글로 시작하는 지난 명령의 나머지. 지금 폴더에서 쳤던 것 → 같은 저장소 → 직전 명령 뒤에 쳤던 것 → 최근 것 차례다.
  없는 명령이었던 것과 사라진 폴더로 가는 `cd` 는 빼고, 맞는 기록이 없으면 치던 파일 이름을 잇는다. → · End · ⌃E 는 전부, ⌥F 는 한 낱말. 줄 가운데를
  고치는 동안과 목록이 떠 있는 동안에는 없다.
- **완성 목록**(`shell_complete.rs`, 2027-01-01 「터미널자동완성 방식을 다른제품조사도 먼저하고 고쳐보자」): Tab 을 누르면 zsh 가 아는 후보를 커서 곁에 편다. 하나뿐이면 바로 넣는다. 저절로 뜨지는 않는다 —
  Warp 는 기본으로 꺼 두고, 저절로 뜬 목록이 Enter 를 가로챈다는 불만이 많았다. 친 낱말의 첫 글자 아래에 줄 글이 서고, 칸을 벗어나지 않으며 아래가 모자라면 위로 편다.
  줄 28 · 아홉 줄까지 · 폭 200~560 · 낱말 13 `text` · 설명 11.5 `text_dim`(가장 긴 낱말 뒤 한 줄) · 파일과 폴더는 아이콘 14. 고른 줄은 `accent` 알파 0x38.
  ↑↓ · ⇧Tab · PageUp/Down 으로 옮기고 Tab · Enter · 누름으로 고르고 Esc 로 닫는다. 이어 치면 앞부분 → 안에 든 것 → 글자 차례 순으로 좁히고, 낱말을 벗어나면 닫힌다.
  지금 폴더에서 자주 쓰던 것이 맨 앞이다. 변수·별표·지난 명령(`$` `*` `!`), 사람이 Tab 에 다른 것을 걸어 둔 셸은 셸이 하던 대로다.
  다른 기기의 거울 칸에서도 같다 — 후보는 원본 셸이 거울 바이트로 주고, 흐린 글자는 원본 기기의 `/term/suggest` 에 묻는다(이 기기 기록은 안 섞는다). 거울의 목록은 이름 차례다.
- 프롬프트 표식은 그 바이트 위치에서 좌표를 잡는다. 표식과 입력 전체가 한 읽기에 들어오는 재그리기를 읽기 끝의 커서로 기록하지 않는다.

### 폰 셸 명령 묶음 (`screens/shell_blocks_view.dart` · 트리 `screens/shell_tree_sheet.dart`)

폰의 셸 칸은 원본이 모은 OSC 133 구간(`/term/blocks`)을 카드로 쌓는다. 원본 칸 크기는 안 건드린다
(`docs/mirror-render.md`). 결과는 터미널 글꼴로 그린다 — 출력의 줄 맞춤이 고정폭에 기대니까.
PC 셸 칸은 늘 원본 터미널이다 — PC 의 「명령으로 보기」는 2026-10-21 걷었다(파일 이동은 왼쪽 파일트리 칼럼이 맡는다, 아래).

- 자리: 대화 칸과 같은 자리의 둘째 쪽 — 열면 이 쪽이 먼저, 닫기 옆 단추(터미널에선 `view_agenda`)·좌우 밀기로 바꾼다.
- 카드: 판 바탕을 글자 쪽으로 6% 섞은 채움 + `Look.corners`, 도는 명령은 커서색 테. 머리 줄 44(점 8 · 명령 13/600 고정폭 두 줄까지 ·
  시간 13 · 복사), 결과 13 고정폭 줄 1.35, 끝난 결과가 24줄을 넘으면 앞 10·뒤 6 만 두고 접기 줄 44, 도는 명령은 뒤 16줄.
  카드 머리 줄을 누르면 그 명령이 입력칸으로, 복사 왼쪽 ↻ 는 다시 실행. 폴더 고리는 커서색 글자 + 밑줄, 누르면 그 셸이 `cd`.
- 입력칸은 대화 보기의 것(「명령 보내기」, 멈추기 = ctrl-c). 그 바로 위에 맥락 줄 — 높이 `Look.tap` 단추(폴더 14 · `~` 폴더 ·
  브랜치, 고정폭 13 판 글자색 40% 흐림 · 끝에 `keyboard_arrow_up` 16). 셸이 폴더를 아직 안 알렸으면 칸의 폴더.
  맥락 줄을 누르면 파일 트리 시트가 올라온다(아래).
- 추천 칩 줄 44(가로 밀기, 맥락 줄 아래 입력칸 바로 위) — 친 명령이 없으면(`cd` 만 쳤어도) `ls` · 저장소면 `git status` · `claude`,
  그 밖엔 최근 명령 셋과 `cd ..` · `ls` · 저장소면 `git status` · `git pull`. 알약 32(채움은 카드와 같고 테는 글자색 30%), 고정폭 13,
  최대 200. 누르면 입력칸을 채우기만 하고(Enter 는 사람이), 길게 누르면 바로 친다. 빈 목록은 쌍둥이 안내 한 줄.
  빈 목록·받는 중·이전 버전·실패 안내는 칸보다 크면 굴린다. 목록 칸이 240 보다 낮으면(눕힌 폰) 빈 목록 안내는 쌍둥이 그림을 빼고
  글만 — 가로에서 그림과 세 줄이 53 넘쳐 잘렸다(2026-12-17).
  입력칸에 치는 동안 같은 줄이 이어질 후보로 바뀐다(탭 완성 몫) — 앞부분이 같은 지난 명령 넷(원본 `/term/suggest` 가 PC 흐린 글자와 같은 차례로 고른 것 먼저, 옛 데스크톱이면 이 칸에서 친 것만. 길게 누르면 바로 침)
  다음에 끝 낱말 자리의 이름 24개까지(폴더는 `이름/`, 대소문자 안 가림·친 그대로 맞는 것 먼저, `.` 이름은 `.` 을 쳐야, `cd` 뒤엔 폴더만).
  누르면 입력칸을 그 글로 바꾼다 — 폴더는 `/` 로 끝나 그 안을 다시 묻고, 파일은 한 칸 띄운다. 이름은 원본 `/term/tree`(git 표시 없이)를
  120ms 쉬었다 한 층 받아 10초 쓴다. 첫 낱말은 `/` 가 있어야, `~/` 는 원본 홈(`/term/path`)을 받은 뒤, 따옴표·변수 낱말은 안 채운다.
- 파일 트리 시트: `showModalBottomSheet` + 끌어 올리는 판(처음 60%, 30~92%), 판 바탕. 맨 위 `~` 폴더 고정폭 13 40% 흐림, 그 아래
  `..`(`arrow_upward`, 뿌리면 없음)와 펼친 대로 줄 — 줄 `Look.tap` 44, 들여쓰기 16, 화살표 18(28 칸), 아이콘 18
  (`folder_outlined`·저장소 `account_tree_outlined`·`insert_drive_file_outlined`), 이름 고정폭 13(폴더 판 글자색, 파일 20% 흐림,
  무시된 것·안내 50% 흐림), git 표시는 ANSI `M` 노랑 · `A`·`U` 초록 · `D` 빨강 · 그 밖 40% 흐림. 폴더 줄은 그 셸 `cd`(시트는 남아
  새 폴더를 편다), 화살표는 펼치기, 파일은 원본에서 받아 폰 미리보기. 목록은 원본 `/term/tree?git=1` 한 층씩, 묵은 지 5초 넘으면 다시.
- 줄여 보기: 셸 통합 표지가 없거나 원본이 대체 화면이면 원본 격자를 폭에 맞춰 줄여 보이고 위에 까닭 한 줄 13 `onSurfaceVariant`.
- 격리 검증: `test/shell_blocks_test.dart`(골든 `shell_blocks_390.png`, 트리 시트·칩 채우기).

### 파일트리 칼럼의 자리 (`render/file_tree_column.rs` · `chrome.rs file_tree_top`)

칸 머리가 제목 띠에 앉는 맥 배치에서는 칼럼도 창 위 끝부터 서고, 검색 줄이 띠 가운데(단추들과 같은 줄)에 선다. 띠 밑에서 시작하던 때는
그 위만 빈 자리로 남았다(2026-12-22). 띠 안의 빈 자리는 창을 끄는 자리다. 사이드바를 접으면 그 자리에 신호등과 단추가 있어 띠 밑에서 시작한다.

### 파일트리 칼럼의 셸 옮기기 (`render/file_tree_column.rs` · `shell_cd.rs`)

왼쪽 파일트리 칼럼에서 지금 칸 셸을 다른 폴더로 옮긴다. 명령을 쳐도 칼럼은 그대로라 셸과 트리를 함께 본다.

- 폴더 줄에 올리면 줄 끝 배지 자리에 단추 20(`terminal` 14, `text_dim`, 올리면 `text` · `hover_rect`) — 누르면 그 폴더로 `cd`.
  폴더 우클릭 메뉴 맨 위 「셸을 이 폴더로」도 같다(폴더 하나를 골랐을 때만).
- 트리 본문 위 고정 줄 「..」 — `arrow-up` 16 · 「..」 13 · 8 띄워 윗 폴더 이름 11.5 `text_mute`, 줄 26, 올리면 `hover_rect`.
  누르면 셸을 지금 셸 폴더의 윗 폴더로 옮긴다(뒤로 가기 — 트리 뿌리가 저장소 최상위에 묶여 트리만으로는 위로 못 간다).
  지금 칸이 셸 탭이 아니면(미리보기 탭) 없다.
- 셸이 놀 때만 옮긴다(`transfer_endpoints::idle_shell`) — claude·빌드가 돌면 까닭을 알림으로. 쓰던 줄은 `^U` 로 비우고 친다.
  다른 기기 칸은 이쪽에서 그 셸이 노는지 몰라 원본에 `POST /term/cd {pane, path}` 로 부탁한다.

### 카사모바일 폰 — 단추·배치 (`mobile/lib`, 2026-09-29 시안 A 「한 얼굴」 → 2026-10-01 「쌍둥이 결」)

「마지막으로 본 대화」 목록은 끊긴 허브의 계정 시트·연결 대기 화면·설정 「앱 일반」에서 연다. 끊긴 캐릭터를 누르면 그 대화의 마지막 화면이 바로 열린다. 대화를 열면 지난번 화면을 먼저 보이고(맨 위 한 줄 「마지막으로 본 화면 · 시각 · 새 대화를 받는 중」) 원본의 답이 오면 바꾼다. 동작은 [offline-conversations.md](offline-conversations.md).
목록은 `SettingsRow`, 예전 저장본 비우기 확인은 `ModalLook` 이고 원본을 못 찾은 대화를 이름으로 보인다.
읽는 쪽은 기존 말풍선·코드·도구 묶음과 글 선택을 유지하고 `읽기 전용`·마지막 동기화 시각을 표시한다.
기기 재연결로 읽던 화면을 닫지 않는다. 계정 전환·로그아웃은 내용을 잠근다. 외부 첨부가 포함되지 않는다는 안내와
이미지·영상 자리 표시를 두며 과거 승인·입력·작업 중 표시는 실행 가능한 조작처럼 보여주지 않는다.

색은 데스크톱 토큰(1장)을 그대로 입는다 — 폰은 데스크톱 테마를 따라 입으니 어떤 팔레트에서도 같은 규칙이 서야 한다.
모양은 2026-10-01 부터 「쌍둥이 결」이다(아래). 유리는 2026-12-21 아이폰의 떠 있는 조작층부터 입었다(아래 「유리와 판」).

값은 코드 한 곳 `mobile/lib/look.dart`(`Look`·`TwinTone`)에 있고 테마는 `main.dart buildThemeFrom`, 쌍둥이 그림 부품은
`twins_loading.dart`, 공용 조각(보내기 44·칸 위 이름표)은 `screens/controls.dart`. 화면 파일에 치수를 새로 만들지 말고
여기와 `Look` 을 함께 고친다.

#### iOS 부품 (2026-12-17)

아이폰·아이패드는 iOS 기본 부품을 입고 안드로이드는 Material 그대로다(사람 결정 — 맥은 AppKit, Windows 는 지금 그리기와
같은 나눔). 색·쌍둥이 그림·모서리 같은 카사 얼굴은 두 쪽이 같고, 플랫폼이 정하는 조작 부품만 갈린다. 판정은
`apple_look.dart isApple`(테마의 platform) 하나다 — 시험은 `debugDefaultTargetPlatformOverride` 로 고른다.

- 글꼴: iOS 는 시스템 글꼴(SF·Apple SD 산돌고딕 Neo), 안드로이드는 Pretendard. 크기·굵기 단계(`Look`)는 같다.
- 누름: iOS 는 물결 없이 눌린 동안 옅게 덮인다(`splashFactory` 없음).
- 앱바: iOS 는 제목 가운데, 뒤로는 ‹ 꺾쇠(Flutter 의 iOS 뒤로 아이콘).
- 확인 창: 화면은 늘 `showAppAlert(… ModalLook(child: AlertDialog(…)))` 로 짓는다. iOS 에서 ModalLook 이 같은 제목·내용·단추를
  iOS 경고 창으로 옮긴다 — 채운 단추는 굵은 기본 동작, 위험색 단추는 빨간 글자. 바깥을 눌러 닫지 않고 iOS 경고 창처럼
  살짝 커지며 나타난다. 화면마다 두 모양을 따로 짓지 않는다.
- 고르기만 하는 짧은 목록(사진·파일 같은 둘셋)은 `showActionPicker` — iOS 는 아래에서 올라오는 동작 시트(맨 아래 따로
  「취소」), 안드로이드는 목록 시트. 줄마다 설명·얼굴이 있는 시트(칸·방 동작)는 시트로 둔다.
- 도는 표시·스위치·슬라이더는 `.adaptive` — iOS 는 iOS 활동 표시·스위치·슬라이더. 값이 있는 진행 원(받는 중 몇 %)은
  두 쪽 모두 원 그대로다(iOS 활동 표시는 값을 못 보인다).
- 시트 손잡이: iOS 는 36×5 옅은 회색 알약. 설정 줄 끝 꺾쇠는 iOS 꺾쇠(17, 옅은 회색).
- Rex iOS 를 기준으로 맞춘 모양(2026-12-17): 설정은 iOS 설정 앱처럼 묶음 카드(inset grouped)다 — `flat` 묶음·줄도 아이폰에서는
  카드로 간다. 줄 아이콘은 강조색 하나의 선 그림 20(자리 26, 위험은 빨강, 2026-12-23 — 색을 채운 네모를 걷었다). 단추는 알약, 아이콘 단추는 원. 앱바 뒤로·닫기는 유리 원(36, 아래 「유리와 판」) 안의 꺾쇠·엑스. 아래 탭은
  고른 칸 알약 없이 아이콘·글자만 강조색(높이 56). 하단 알림은 알약. 하나 고르기 분할은 `ChoiceSegments` — iOS 는
  미끄러지는 iOS 분할(글자만).
- Rex iOS 둘째 묶음(2026-12-20): 앱바 오른쪽 아이콘 단추도 뒤로와 같은 유리 원(36)이다 — `actions` 의 아이콘 단추는
  `BarButton`, 펼침 메뉴 단추는 `PopupMenuButton(style: barButtonStyle(context), icon: barIcon(context, …))`. 원은 누름 영역(48) 가운데라 따로 띄우지
  않는다. 입력줄(대화·적어 두기·바로 치기)은 화면 위에 떠 있는 둥근 카드(`ComposerCard`, 모서리 22)에 글칸이 위, 사진·
  바로 치기·보내기(작은 원 32) 줄이 아래다. 펼침 메뉴는 테두리 없이 모서리 14 에 그림자로 뜬 판, 줄 글자는 본문 크기.
  고르기 표시는 iOS 동그라미 체크, 당겨 새로 고침은 `.adaptive`(iOS 활동 표시).
- 아이패드 나뉜 화면(2026-12-20, Rex 아이패드): 짧은 변 600 이상이고 폭이 목록 340 + 칸 520 이상이면 왼쪽에 허브,
  오른쪽에 연 칸이 상태 막대 아래에서 화면 오른쪽·아래 끝까지 붙는다(위 두 모서리만 16, `PadSplit`).
  바탕은 화면 전체에 한 장이고(목록은 `PlainBackdrop(clear)`), 오른쪽 판은 바탕과 같은 색에 `border` 1px 이다.
  둘레를 6 씩 띄운 뜬 판이던 때는 터미널이 액자 속 그림처럼 작아 보였다. 칸 머리의 뒤로 자리는 목록 접기·펴기이고, 터미널 칸
  머리는 늘 자판이 뜬 때의 한 줄 머리(높이 44 · 얼굴 28)다. 칸을 닫으면 빈 판으로 돌아가고, 이번에 연 칸이 있으면 빈 판 가운데
  「최근 연 칸」 알약(최대 넷, 칸 이름 위에 세션 이름)으로 바로 다시 연다. 좁은 분할 화면(Slide Over·작은 쪽)과 폰은 예전처럼
  밀어 연다 — 나뉜 채 좁아지면 열어 둔 칸을 위로 밀어 잇는다. 탭을 옮겨도 오른쪽에 연 것은 남는다. 문서는 왼쪽 목록을 둔 채
  고른 글이 오른쪽에 열리고, 설정은 탭이 아니라 떠 있는 창으로 뜬다(위 「태블릿」).
- 터미널 글자의 자동 크기는 데스크톱 보통 칸(42열)이 폭을 채우게 13~17pt 에서 고르는데, 폭 600 이상(아이패드의 연 칸)은 13 그대로
  두고 열을 더 담는다 — 키우면 13 인치 화면에 17pt 로 폰 화면을 확대한 것처럼 보였다.
- 아이콘: 화면은 `Icons.x` 대신 `glyphs.dart Glyphs.x`(같은 이름)를 쓴다. 아이폰은 짝지은 iOS 아이콘(SF Symbols 모양의
  CupertinoIcons), 안드로이드는 Material 아이콘이다. 새 아이콘은 `Glyphs` 에 짝과 함께 더한다. 짝이 없으면(애플 로고) 두 쪽 모두 Material.

#### 유리와 판 (`mobile/lib/glass.dart` · `plate.dart`, 2026-12-29)

표면은 둘뿐이다. 글 위에 **떠 있는 것은 유리**, 화면에 **놓인 것은 판**이다. 그 전에는 입력 카드는 윤기 나는 유리, 말풍선은 납작한 색, 도구 묶음은 반투명한 회색, 방 칸과 설정은 또 다른 판이라 한 화면에
질감이 넷이었다(「모든 ui 질감 좀 통일하자」).

- **유리**(`Glass`): 앱바의 동그라미(`GlassDisc`, 36, 펼침 메뉴 단추는 `icon: barIcon(context, …)`), 입력 카드(`ComposerCard`), 붙는 내 말, 「맨 아래로」, 승인·질문·선택지 카드(`AskGlass`, 테 색이 부르는 까닭), 새 버전 알림.
  - iOS 26 부터는 **시스템 유리**다(`UIGlassEffect`, `ios/Runner/GlassView.swift` 를 `UiKitView` 로 깔고 글과 단추는 Flutter 가 그 위에 그린다). 굴절, 빛 테, 밝기 맞춤을 iOS 가 한다. 셰이더로 흉내 내지 않는다.
  - 그 아래 버전은 뒤를 시그마 14(글이 빽빽한 화면 위의 `thick` 은 26)로 흐리고 판 색을 58~64% 얹는다. 흐림은 판 안쪽만 표본으로 쓴다(`bounded`) — 옆 내용이 가장자리로 번지지 않는다. 채도는 1.2 — 1.6 이던 때는
    어두운 바탕에서 입력 카드만 푸르게 떴다. 그림자는 판 바깥에만 그린다(흐림 9, 아래 5).
  - 안드로이드와 iOS 「투명도 줄이기」(`kasaterm/a11y`)·고대비는 같은 자리에 판이다.
- **판**(`Plate` · `TwinTone.plate`, 메뉴·시트·확인 창은 `PlateShape`): 말풍선, 도구 묶음, 방 칸, 설정·알림·인포 묶음, 키 줄. 색은 `TwinTone.card` 하나이고 테는 왼쪽 위가 조금 밝은 0.5 선, 밝은 테마는 옅은 그림자(5% · 흐림 6 · 아래 2).
  뜻이 있는 색만 바꾼다(내 말 `primary`, 다른 학생의 말, 예약). 위쪽 윤기와 아래 그늘을 얹어 보았더니 도톰해져 뒤가 비치는 진짜 유리와 따로 놀았다.
  목록 안의 판까지 시스템 유리로 만들지 않는다 — 뒤가 민무늬라 비칠 것이 없고, 화면에 수십 장이면 스크롤이 무겁다.
- **대화는 앱바와 입력 카드 뒤로 흐른다**(`TerminalScreen._chatPage`, `ConversationView.top·bottom`) — 유리 뒤로 지나는 것이 있어야 유리로 보인다. 앱바 높이까지는 바탕색 95% 이상으로 막고 그 밑 18 에서 스며
  이름·상태 줄이 뒤의 글과 겹치지 않는다. 입력 카드는 가운데부터 바탕으로 스며 카드 밑으로 글이 새지 않는다(`ComposerShore`). 폴더·브랜치·모델 줄은 입력 카드 안 첫 줄이다.
  쪽마다 제 입력줄을 데리고 있다 — 한 자리를 나눠 쓰면 대화 입력줄의 높이가 터미널 쪽 높이를 바꿔 원본 격자가 다시 접힌다.

#### 쌍둥이 결 (2026-10-01)

파스텔과 부드러운 그림자, 번갈아 깡총 뛰는 계정 확인 화면을 앱 전체에 적용했다(2026-10-01).
시작·로딩·빈 화면에는 츠유와 아메가 우산을 함께 쓰는 개인사이트 원화를 쓴다.
새로 고침·계정 카드의 얼굴은 카사텀·카사펫 제품 아이콘 원화를 쓴다.

**A 에서 바뀐 것과 까닭**

| A (09-29) | 쌍둥이 결 (10-01) | 까닭 |
|---|---|---|
| 카드 없음, 줄 아래 선만 | 묶음은 둥근 판 하나(방·설정 묶음) | 선만으로는 묶음이 흩어져 보였다. 판 하나가 「한 방」「한 묶음」을 말한다 |
| 모서리 6 하나 | 8 · 12 · 18 세 단계, 칩은 알약 | 6 은 각져 보였다. 작은 칸·조작·판의 크기가 달라 한 값으로는 같은 둥긂으로 안 읽힌다 |
| 단추 채움 없이 테만 | 주 동작 = 강조 채움, 일반 = 옅은 톤 채움, 테 없음 | 09-29 「대화랑 모달은 전이 더 나은데」 — 채운 쪽을 이미 골랐다. 대화·모달 예외와 한 얼굴이 된다 |
| 그림자 없음 | 판에만 옅은 그림자(밝은 테마) | 파스텔 판이 바탕에서 살짝 떠야 부드럽다. 어두운 테마는 그림자가 안 보여 대신 옅은 테 |
| 앱바 제목 「학생」 | 보고 있는 기기 이름 | 목록이 학생이라는 것은 화면이 말한다(2026-10-01 「학생이라고 돼 있는 거도 빼고」) |
| 학생 줄 왼쪽 2px 직선 띠 | 판 안쪽 3×28 알약 띠 | 둥근 판 가장자리에 직선 띠가 붙으면 모서리에서 잘린다. 뜻·색은 그대로 |

**두 색** — 하늘 `#8CCBF5`(언니 비옷·우산 하늘 칸), 호박 `#F5C95A`(동생 비옷·우산 호박 칸). 그림에서 뽑은 값이다.
장식·포인트 전용이다 — 상태 뜻(내 차례 `attention` · 하는 중 `accent`)과 기기색 자리에 쓰지 않는다.
원색 그대로 칠하지 않고 테마마다 `TwinTone` 이 다시 계산한다(`buildThemeFrom` 이 ThemeExtension 으로 싣는다):

- **물**(아이콘 타일·당김 원 바탕): 두 색을 판 위에 밝은 테마 18% · 어두운 테마 30% 로 섞는다.
- **잉크**(물 위 아이콘 그림): 두 색을 물 위 대비 3:1 까지 민다 — 장식 그림이라 글자 4.5 가 아니라 그림 3.

**홈 화면 위젯** (`mobile/ios/KasaWidget`, 2026-12-24) — 비 오는 길을 캐릭터가 우산 쓰고 걷는다. 기다리는 사람이 먼저고 호박색, 다음이 일하는 사람이다. 작은 칸은 둘, 넓은 칸은 다섯이 서고
넓은 칸은 누른 캐릭터의 대화가 열린다. 아무도 일하지 않으면 비가 그치고 쌍둥이가 선다. 잠금 화면 칸은 시스템이 한 색으로 그려 말로만 적는다. 홈 화면을 한 색으로 물들여도 캐릭터는 제 색을 지킨다.
위젯은 네트워크를 쓰지 않는다 — 앱이 앱 그룹 `widget/` 에 적은 `state.json` 과 걷는 그림만 읽는다(`lib/home_widget.dart` → `WidgetBridge.swift`). 새로 적는 때는 허브가 목록을 받을 때와 캐릭터 알림이 앱을
깨울 때다. 45분 넘은 상태에는 그 시각을 붙인다. 로그아웃하면 비운다.

**바탕** — 어두운 테마는 데스크톱 팔레트의 `bg`·`surface` 가운데 더 어두운 색을 16% 더 내린다(`groundOf`, 2026-12-24 「모바일 뭔가 구려보이지 색때문인가」). 데스크톱의 터미널 바탕을 화면
전체에 깔면 뿌연 회색이고, 칸과 판이 떠 보이지 않았다. 위쪽에 깔던 하늘·호박 빛은 바탕을 탁하게 해 걷었다. 데스크톱의 테두리는 반투명으로 오므로 바탕 위에 얹은 색으로 읽는다 — 알파를
버리면 밝은 회색 줄이 된다.
터미널도 같은 바탕이다(2026-12-24 「창 배경이랑 터미널 배경이랑 상단이랑 통일돼야」) — 바탕만 한 단 내리고 터미널을 데스크톱 색으로 두었더니 상단 바와 두 색으로 갈렸다. 칸이 사는 기기의
테마가 달라도 화면 바탕을 따르고, 밝기가 반대라 글자가 안 읽힐 때만 그 기기의 바탕을 쓴다. 프로그램이 데스크톱 바탕색을 직접 칠한 칸도 같이 옮긴다.

**모양**

- 모서리: 작은 칸 8(지도 칸·아이콘 타일) · 조작 12(단추·입력·지도 판·경고 띠) · 판 18(방·설정 묶음). 칩·상태 알약·
  분할 단추는 알약. 원은 얼굴·점·기기 아이콘 바탕.
- 판: 바탕에서 떠 보이는 색 — 어두운 테마는 데스크톱 `panel_bg`(바탕·`surface_hover` 반반), 밝은 테마는 바탕을 흰빛으로
  60%. 데스크톱 `surface` 는 대개 바탕보다 어두워(Dark #1a1d23 < 바탕 #252c35, 라테도) 그대로 깔면 판이 꺼져 보였다.
  밝은 테마는 테 없이 그림자 검정 6%·흐림 18·아래 6, 어두운 테마는 그림자 없이 `border` 60% 1px.
- 단추: 높이 44 · 좌우 18 · 15/600 · 모서리 12, 테 없음. 주 동작 = `accent` 채움 + `on_accent`, 일반 = `surface_hover`
  채움 + `text`, 위험 = `danger` 12% 채움 + `danger`. 눌림 = 그 위 `text` 8%. 한 화면에 주 동작은 하나.
- 입력칸: `surface_hover` 채움, 테 없음, 초점이면 `accent` 1.5. 모서리 12.

**움직임** — 깡총 한 박은 켤 때 계정 확인과 같은 1.1초. 동작 줄이기(`Look.still`)면 깡총·흐름·떠오르기 전부 멈추고
서 있는 그림으로.

- 쌍둥이 표(`TwinsMark`): 얼굴 동그라미 30 둘이 10 겹친다(츠유 왼쪽·아메 오른쪽). 기다리는 동안 반 박씩
  엇갈려 4 높이로 깡총.
- 당겨서 새로 고침(`TwinsRefresh`): 당긴 만큼 쌍둥이 표 둘이 내려오며 커지고(최대 40), 놓으면 새로 고치는 동안 깡총.
  당김 문턱 80.
- 확인 중 띠(`TwinBar`): 지난번 목록을 먼저 그린 동안 맨 위 2px — 하늘→호박 빛이 1.4초에 한 번 흐른다. 동작 줄이기면
  하늘·호박 반반 멈춘 띠.

**빈·실패 화면** — 쌍둥이 서 있는 그림(96) + 문장 15 `text_dim` + 다음 행동 단추. 받는 중은 깡총(`TwinsLoading`, 그림 96).
학생 칸의 대화 보기 첫 화면(「아직 대화가 없어요」)은 쌍둥이 대신 **그 학생**이 같은 자리·같은 크기(96)에 선다
(`StudentStanding` — 데스크톱이 입힌 테마의 idle 움직임 `/character-sprite?motion=gif`, 도트라 `FilterQuality.none`,
못 받으면 그 학생 프사 58). 쌍둥이는 칸 주인이 없는 화면(셸 칸·허브·계정)의 얼굴이다(2026-10-13).

**다른 화면에 펼친 것**

- 터미널 키 줄(2026-12-17): 키는 글자 칩이 아니라 **선 그림**이다 — `mobile/assets/icons/keys/<키 id>.svg`, 설정 메뉴 그림과
  같은 결(24 칸, 선 1.8, 둥근 끝·이음)로 직접 그리고 키 줄에선 20 으로 한 크기. esc 는 되돌림 화살, tab ⇥, ⇧tab ⇤, ctrl 꺾쇠 ^,
  ^C 는 원 안 정지 네모, ^B(claude 가 도는 명령을 뒤로 보낸다)는 백그라운드 표식과 같은 겹친 판 셋, 화살표 넷은 대 달린 화살, 지우기 ⌫, del ⌦, 줄바꿈은 글줄 감는 화살, 엔터 ↵, home ⇱, end ⇲, pgup·pgdn 은
  막대로 가는 화살, ⌘ 는 고리 넷. 키마다 네모 칩을 두르지 않고 **뜻 묶음**(찾기 ⌘ / 조작 esc·tab·⇧tab·ctrl·^C·^B / 움직이기 화살표·home·
  end·pgup·pgdn / 고치기 지우기·del·줄바꿈·엔터)이 이어진 자리를 알약 판 하나(톤 채움, 양 끝 안쪽 4)에 담고 판 안은 테 없는 그림
  단추(누름 44)다. 묶음은 사람이 고른 차례에서 뜻이 바뀌는 자리마다 끊고(`keyPads`), 판 사이 틈 8 이 묶음을 가른다 — 열두 칩이 같은
  무게로 늘어서 어디가 화살표인지 한눈에 안 들어왔다. 켜진 ctrl 은 강조 18% 원(36) 위 강조 그림. 입력칸은 톤 채움. 키마다 읽어 주는
  이름(설정의 키 이름)이 붙는다 — 그림뿐이라. 기기 화면 거울의 키 줄(`screen_mirror.dart`)도 같은 부품이다 — 도구(글 넣기 · 드래그) / 수정키(ctrl ^ · alt ⌥ · shift ⇧ ·
  ⌘/win ⌘, 켜면 강조) / 조작(esc · tab · 엔터 · 지우기) / 화살표 / 글자 / 숫자 / 기호(space ␣ 와 `-=[]\;',./`) / 쪽(home · end ·
  pgup · pgdn · del) / F1–F12 판. 그림으로 뜻이 안 서는 글자·숫자·기호·F 키만 글자(고정폭 13, 양옆 8)로 쓴다. 거울만 쓰는 그림
  (alt · shift · keyboard · drag · space)도 같은 폴더에 같은 결로 둔다.
- 대화 보기의 그림(`chat_pictures.dart`, 2026-12-28): 도구가 연 그림(Read 로 본 캡처 등)은 그 도구 묶음 판 아래에 선다 — 묶음이 접혀 있어도 보인다. 터미널에는 에이전트가 그려
  주는데 대화 보기만 버리고 있었다. 한 장이면 높이 220까지, 여럿이면 높이 132 로 늘어놓고 옆으로 민다. 누르면 크게 열린다. 사람이 보낸 사진(높이 200까지)도 같은 부품이다.
  PC 는 그림을 바이트로 보내지 않고 기록 안 자리(`source: {at: 줄 첫 바이트, n: 줄 안 차례}`)로 싣고(`/transcript-raw?pictures=ref` 와 보관 형식, `chat_view/pictures.rs`), 폰은 보이는 그림만
  `/transcript-picture` 로 받아 48MB 까지 쥔다. 캡처 한 장이 든 줄이 1MB 라 끝 창 하나가 그림에 다 찼다 — 같은 대화가 1003KB 에서 12KB 가 됐다. 받는 동안 자리를 잡아 두고, 못 받으면
  「눌러서 다시」. 자리를 모르는 그림(이전 버전 PC 의 앞 대화)은 「그림 N장 · PC에서 볼 수 있어요」, 저장본은 「저장본에 포함되지 않음」이다.
  끝 창에 말이 몇 줄뿐이면 손을 안 대도 앞 쪽을 이어 받는다. 쪽을 모르는 이전 버전 PC 는 몇 분이 걸릴 수 있어 단추를 눌러야 받는다.
- 대화 보기: 도구 묶음·답한 질문 칸은 판(위 「유리와 판」) 모서리 12, 명령 칩은 강조 16% 알약, 선택지 카드는
  판 색 모서리 18 + 강조 테(승인 기다림이면 `attention`). 그 칸 학생의 원격 승인·로그인 요청 카드
  ([conversation-asks.md](conversation-asks.md))도 같은 판·주의색 테로 선택지 카드 위에 서고, 단추는 승인 화면의 것(높이 44,
  거절 = `danger` 12% 톤, 허락 = 강조 채움)이다. 결과는 단추 자리의 띠로 4초 보이고 걷힌다. 카드 위쪽에 TUI 창 안 줄 — 첫 줄 `titleSmall` 굵게, 나머지
  `TermMono` 13(8줄까지) — 선택지 설명은 `bodySmall` `onSurfaceVariant`. 데스크톱 카드와 같은 재료·같은 결정 길. 받는 중은 쌍둥이, 빈 화면은 그 칸 학생. 거울 칩(`MirrorTag`)은 기기색 테 알약.
  **고르는 창은 전부 카드에서 답한다**(2026-11-13 「고를 때마다 터미널로 넘어가야 해서 불편」 — `parsePromptMenu`, 실화면 고정본
  `test/fixtures/claude_prompt_menus.dart`): 도구 승인·질문(하나·여러 개·질문 여러 개)·계획 승인·`/model` 같은 번호 메뉴.
  - 번호 없는 고르기(화면 조작 허락 「Take over the screen?」의 `Deny`·`❯ Allow`)도 카드다. 고른 표식(`❯`·`›`) 줄과 같은 들여쓰기로
    붙어 선 이웃 줄이 선택지, 더 들여 쓴 줄은 그 설명이다. 답글 속 `❯` 줄과 가르려고 마지막 줄이 고르기 꼬리(`enter to confirm`·
    `Enter to select`·`esc to cancel`, 대소문자 무관)이고 선택지와 꼬리 사이엔 빈 줄·키 안내만 설 때만 메뉴로 본다. 번호가 없으니
    누르면 줄 차례로 ↑↓ 옮긴 뒤 Enter, 「취소 (esc)」는 Esc. 선택지 위 키 안내(`esc to deny`)는 제목으로 안 읽는다. 데스크톱
    `parse_prompt_menu` 도 같은 판정이라 PC 대화 보기 바닥이 그 창을 옮겨 붙인다.
  - 글 칸(질문의 「Type something」, 계획의 「Tell Claude what to change」)은 단추가 아니라 입력칸(톤 채움 모서리 12, 오른쪽
    ↑ 보내기 44)이다. 빈 채로 Enter 가 가면 질문 전체가 「User declined」로 거절된다 — 글이 있어야 보낸다. 하나 고르기는
    옮기고·치고·Enter, 여러 개 고르기는 치기만 해도 골라져 Enter 를 안 보낸다(Enter 는 고름을 푼다).
  - 여러 개 고르기는 선택지 앞 체크 상자(20, 켜면 강조색)와 번호 없는 「Submit」 단추. 상자 켜기는 카드가 남고, 화면이 그
    누름을 그릴 때까지(1.2초 상한) 다음 누름을 받지 않는다 — 옛 커서로 센 ↑↓ 가 엉뚱한 칸을 켠다. 끝나는 고르기는 예전처럼 접는다.
  - 끝나는 고르기·허락·거절·취소 뒤 카드는 고른 창이 화면에 남아 있는 동안만 접는다(커서만 옮겨 간 같은 창 포함, 1.2초 상한).
    다른 창(다음 질문·다음 탭·새 승인)이 서면 접기를 끝내고 곧바로 세운다. 상한이 지나면 화면이 멈춰 있어도 다시 그린다 — 답을
    기다리는 TUI 는 화면을 다시 보내지 않아, 다른 계기를 기다리면 카드가 몇 초씩 늦게 떴다(2026-11-13).
  - 질문 여러 개는 카드 맨 위에 탭 알약(글 13, 보이는 높이는 낮아도 누름 44, 지금 탭은 강조 18% 물 + 강조 테, 답한 탭은 ✓).
    지금 탭은 TUI 가 배경색으로만 칠하니 격자의 칠한 칸으로 가르고, 못 가르면 알약은 보이기만 한다. 누르면 Tab·Shift+Tab
    (커서가 글 칸이면 Tab 이 안 먹어 한 칸 위로 먼저 뺀다). 검토 창(「Review your answers」)의 질문·답 줄도 창 안 줄로 싣는다.
  - 창이 낮아 굴린 목록(↑·↓ 표식)은 보이는 선택지만 단추로 세우고 「위·아래 선택지 더 보기」로 커서만 옮겨 굴린다. ↑↓ 수는
    화면 번호(숨은 칸·번호 없는 Submit 까지 센 차례)로 센다 — 단추 차례로 세면 숨은 칸만큼 어긋난다.
  - codex 비동기 질문(`request_user_input_async`)은 묻고도 일을 이어 가 창이 대개 접혀 있거나(턴 중 대기열) 아예 없다(턴 끝).
    그래도 같은 카드가 선다 — 접힌 것은 기록의 질문으로 세우고 누르면 ⇧← 로 펴서 같은 질문일 때만 고르며, 대기열이 없으면
    고른 답을 모아 보통 말로 보낸다(「나중에」로 접기). 보기 다음 칸은 「직접 입력」. 자세한 것은
    [conversation-asks.md](conversation-asks.md) 「codex 질문 카드」(2026-12-14 「코덱스는 다르게 작용하니 밑에 고정해 누르거나 치게」).
  - 창 안 줄은 8줄에서 접고 「N줄 더 보기」로 편다. 계획 승인은 화면의 계획 상자가 창 높이에서 잘리니 mod 가 알린 계획 원문이
    더 길면 그것을 싣는다. 카드 높이 상한은 자판을 뺀 화면의 45%.
  다른 학생이 넣은 말(tell `⟦이름⟧`·완료·실패 보고)은 그 학생 색으로 칠한다 — 말풍선 바탕은 화면 바탕에 학생색을 어두우면 24%,
  밝으면 16% 섞고(`senderFill`), 이름표는 그 색을 4.5:1 까지 민다. 색은 데스크톱 학생별 색(`characterAccents`)이고 카사텀·모르는
  이름은 보통 말풍선. 데스크톱 tell 띠(18%·10%)보다 진한 까닭은 폰 상대 말풍선이 푸른 표면색이라 10% 로는 학생 색이 묻혀서다.
  선생님 말과 학생끼리 주고받은 말이 같은 회색이라 누가 넣은 말인지 이름표를 읽어야 갈렸다(2026-11-13).
  말풍선 속 표(`chat_markdown.dart`)는 칸마다 글 길이만큼 서고 200 에서 꺾는다. 넘치면 표만 옆으로 민다(막대 보임, 아래
  6 자리). 글 13 줄 1.4 · 칸 여백 8×6 · 위 맞춤, 머리 줄은 600 에 코드 칸과 같은 바탕, 줄 사이만 `border` 1 가는 선(세로
  선 없음), 모서리 8. 말풍선 폭을 칸 수로 나누면 칸이 두세 글자로 꺾였다(2026-10-19 「표 가독성구려」).
  **복사**(2026-11-13 「이거 복사하는 것도 쉽게 되게」 — 학생이 「이 줄 복사해서 붙여 넣으세요」라고 하는 일이 잦다):
  코드 칸은 칸 폭에서 꺾는다(옆으로 밀지 않는다 — 긴 줄 끝까지 고르기 어려웠고 쪽 넘김과 겨뤘다. 데스크톱 대화 칸도 칸
  폭에서 접는다). 머리 줄 44 = 왼쪽 말 이름(`TermMono` 13 `onSurfaceVariant`, 없으면 빈칸) · 오른쪽 복사 단추(누름 44,
  그림 18 `content_copy_outlined` 흐림 — 셸 명령 쪽 복사 단추와 같다), 글은 그 아래 여백 10. 머리 줄은 고르기에 안 든다.
  인라인 코드는 누르면 통째로 담는다(토큰·경로·명령). 주소만 든 인라인 코드와 코드 칸·내 말 속 주소는 누르면 열기·복사
  시트(`showLinkSheet`, 마크다운 링크·맨 주소와 같다 — 주소 규칙은 격자 `links.dart` 그대로). 링크 글 속 코드는 링크가 누름을
  가진다. 말풍선 통째 복사는 고르기 메뉴의 「말풍선 복사」 — 고른 글이 말풍선 하나 안일 때만 「복사」 뒤에 선다(여러 말풍선에
  걸치면 어느 것인지 모른다). 담는 글은 **마크다운 원문**: 코드 울타리·링크 주소·목록 표가 남아 다른 학생·메모에 붙여도
  뜻이 그대로고, 보이는 글이 필요하면 고르기가 있다. 그림·소리 표시 블록(`[[ki:…]]`)만 걷는다. 복사하면 어디서든
  「복사했어요」(주소는 「주소를 복사했어요」)와 가벼운 떨림(`copy_notice.dart`).
  입력칸 바로 위에 셸 명령 쪽과 같은 맥락 줄(`PlaceLine` — 칸의 폴더 · 브랜치 · 모델·effort, 고정폭 13). 대화 쪽은
  데스크톱 상태줄과 같은 색을 입힌다: 폴더 `bb9af7`·브랜치 `73daca`·모델 `7aa2f7` 600, effort 는 알약(글자색 14% 바탕,
  모서리 4)으로 low `565f89`·medium `7aa2f7`·high `e0af68`·xhigh `f7768e`·max `bb9af7`. 밝은 바탕에선 4.5:1 까지 진하게
  민다. 모델 앞 13 로고는 하네스로 고른다 — Claude 는 브랜드 주황 `d97757`, Codex 는 OpenAI 로고를 본문 글자색으로.
  모델 칸(로고·모델·effort·펼침 14)은 높이 44 단추라 누르면 바꾸기 시트가 뜬다: Claude 는 데스크톱이 아는 모델 목록과
  effort 다섯 칸에서 골라 그 칸에 `/model <값>`·`/effort <단계>` 를 보내고, Codex 는 `/model` 만 보내 Codex 자체 고르기
  창(대화 선택 메뉴)으로 넘긴다. 일하는 중에도 연다 — 두 하네스 모두 일하는 중 친 `/model` 을 쌓지 않고 바로 받는다
  (Claude Code 2.1.327·Codex 0.169 실측, 2026-11-19). Claude 의 「Switch model?」 확인 창은 선택지 카드로 답하고, 고르면 같은
  턴의 다음 요청부터 새 모델이 받는다. 승인·질문 창이 떠 있으면 보내는 Enter 가 그 창을 고르므로 막는다. 폭은 모델 칸 62%·
  브랜치 24% 까지, 넘치면 각자 말줄임하고 남는 자리를 폴더가 쓴다(320 폭에서 셋이 넘쳤다). 셸 쪽 줄은 판 글자색 하나로 둔다.
  경로·브랜치만 보여 어느 모델로 도는지 터미널을 열어 봐야 했다(2026-11-13). 앱바 둘째 줄은
  실기기에서 135 남짓이라 경로 끝(어느 프로젝트인지)이 잘렸다. 일하는 중이면 맨 아래에 도구 묶음과 같은 판(높이 44 이상)에
  학생색 점 8 · 「하는 중」 600 학생색 · 사정 흐림 — 기록이 아직 비어도 이 줄은 선다(빈 화면이 쉬는 중으로 읽혔다). 그 줄 왼쪽
  얼굴 자리(30)에서는 학생이 걷는다(허브 지도 칸과 같은 `StudentWalk`, 못 받으면 얼굴). 사정은 mod 가 알리는 지금 도는 도구가
  먼저고, 없으면 칸 정보의 사정(`Pane.busyDetail`)이다. 다만 마지막 user 턴 뒤에 도구가 아직 없으면 칸 정보의 최신 도구 라벨은
  빼고(`busyContext` — 압축·백그라운드·서브에이전트만) 「하는 중」만 둔다. 그 라벨은 기록 꼬리의 마지막 도구라, 새 말을 보낸 뒤
  첫 도구가 돌기 전까지 앞 턴의 일을 보였다(2026-12-14 「전송하면 작업내역 그전꺼로 떠」).
  보낸 말은 누른 순간 말풍선으로 서고(70% 옅게, 시간 자리에 「보내는 중」) 기록에 같은 말이 오면 걷힌다. 작업 중에 보낸 말의
  사진은 흡수 첨부(`queued_command`)에서 붙이고, 붙은 만큼 「(사진)」 표를 앞에서부터 걷는다.
  목록을 위아래로 끌거나 빈 곳을 누르면 자판이 내려간다 — 입력칸 바깥 누름으로 하지 않는다(쪽을 미는 첫 손가락에 초점이 빠져
  새 쪽 입력칸으로 못 옮긴다). 입력줄 왼쪽에 앞 단추(사진)가 없으면 화면 여백 16 만큼 띄운다.
  글 고르기는 아래 「터미널 글자 고르기」와 같은 손맛 — 대화 쪽 전체가 한 고르기 영역이라 길게 눌러 낱말을 잡고 손잡이로
  말풍선을 넘어 넓히며, 메뉴는 「복사 · (말풍선 복사) · 전체 선택」. 초점을 잡지 않아 쓰던 입력칸·자판은 그대로고, 입력칸 초점·보내기·쪽
  넘김에 고름을 걷는다. 길게 누르기는 고르기 몫이라 말풍선 통째 복사는 그 메뉴에서 고른다(위 「복사」).
  남이 넣은 말은 왼쪽에 보낸 쪽 이름 · 종류로 단다(데스크톱 `chat_view::parse::relayed` 와 같은 규칙). 다른 기기 학생(`⟦이름@기기⟧`)은
  종류 자리에 「기기 쪽지」. 얼굴은 보낸 학생 것 —
  기록엔 이름뿐이라 `term/avatar/<이름>.png` 를 물으면 서버가 명부로 슬러그를 찾는다. 모르는 이름(카사텀)은 첫 글자. 칸 밖 프로그램(나쵸 서버)이
  `summon`·제목 붙은 tell 로 맡긴 일은 CLI 가 `⟦카사텀⟧` 을 달아 사람 말풍선에 안 담긴다. 옛 기록에서 완료 보고 안내(「끝나면
  `kasaterm-cli done …`」)로 끝나는 말은 「카사텀 · 맡긴 일」이고 그 안내 문단은 본문에서 뺀다.
- 아래 시트: 동작 줄은 설정 줄(`SettingsRow`)과 같은 모양, 위험한 동작은 `danger` 물 타일 + 위험색 이름. 받는 중은 깡총
  쌍둥이 표(40). 쪽지 상태 칩은 테 대신 그 색 16% 알약.
- 로그인: 맨 위 서 있는 쌍둥이(96) 아래 가운데 「KASA Mobile」. 아이디 칸 위 끝 123 → 263.5(844 화면) — 자판(약 508 위)보다
  로그인 단추까지 위에 선다. 기기 연결 기다림은 쌍둥이 표(40, 확인 중이면 깡총)와 기기 목록 판 — 본 허브가 없을 때만이다.

#### 공통

- **누름 영역 44×44 이상.** 보이는 테가 그보다 작은 칩·아이콘은 누름 영역만 44 로 넓힌다(데스크톱의 「보이는 사각형 =
  클릭 영역」의 폰 예외).
- **아이콘 단추**: 누름 44×44, 그림 20, 테 없음. 허브 머리줄은 기기 이름과 찾기·종, 끊긴 허브는 이름과 찾기다. 마지막으로 본 대화·
  클립보드 단추는 걷었다(2026-11-13 「기능 필요 없어」) — 저장본은 끊긴 학생을 누르거나 계정 시트에서 연다.
- **보내기**: 입력칸 오른쪽 44×44, 모서리 12. 글이 있으면 강조 채움·화살표, 없으면 톤 채움·`text_mute`.
- **상태 칩**: 높이 24 · 좌우 8 · 글자 12/600 · 알약. 줄 폭의 40% 를 넘으면 말줄임 — 이름을 밀어내지 않는다.
- **글자**: 18 제목 · 16 묶음 · 15 본문 · 13 보조, 굵기 400·600 두 가지. 칩 12 말고 12 밑은 쓰지 않는다.
  격자 밖의 고정폭 글(인라인 코드·코드 칸·도구 결과·글자 선택)은 `TermMono` + 대체 `Look.flowMonoFallback`(한글은
  Pretendard). `TermHangul` 은 한글 진행 폭이 반 칸이라 칸마다 놓는 격자 전용이다 — 흐르는 글에 쓰면 한글이 포개진다.
- **화면**: 좌우 여백 16, 묶음 사이 24, 묶음 제목 13/600 `text_dim` + 아래 8(판 안쪽 글자선 4 들여). 앱바 56.
- **행**: 한 줄 48 · 두 줄 60(이름 15/600 + 보조 13 `text_dim`, 사이 2). 판 안의 줄 사이 선은 글자 시작점부터(안쪽 선)
  `border` 1px, 마지막 줄 아래엔 없다. 조작은 오른쪽 끝.
- **허브 이름 줄**(`screens/hub_head.dart HubTopBar`, 2026-12-24 「2안이 좋네 메뉴도 pc랑 통일하자」): 데스크톱 「사이드바 이름 줄과 메뉴」와 같은 짜임이다. 높이 54, 왼쪽에 펴 둔 기기
  이름 23/600, 오른쪽에 메뉴 아이콘(칸 42×44, 그림 21.5). 기본은 **찾기 · 알림 · 설정 · 새 방**이고 문서·PC 기능·목록 순서를 꺼낼 수 있다(`hub_menu.dart`). 이름에 104 를 남기고
  모자라면 뒤의 것부터 뺀다. 화면 맨 아래 탭 막대는 걷었다 — 기기가 하나인 사람에게 하단은 과했다.
  - 기기가 둘 이상이면 이름 뒤에 ⌄ 가 서고, 누르면 그 아래로 기기 목록(폭 272, 줄 50)이 열린다: 기기색 아이콘 · 이름 · 「방 N」이나 「꺼짐」 · 부르는 표식. 그 아래에 목록 순서와 PC 기능.
    다른 기기가 부르면 그 수가 이름 옆에 상태색 알약으로 붙는다. **기기가 하나면 ⌄ 도 알약도 없다.**
  - 알림은 쪽지 판 하나다. 위에 지금 손이 갈 칸(「허브 활동 보기」에서 작업을 뺀 것 — 일하는 중인 칸은 알릴 것이 아니다), 아래에 안 읽은 쪽지가 선다. 쪽지가 있으면 수, 답을 기다리는 칸만 있으면 점 7 이 종에 붙는다.
  - 설정은 폰에서는 밀어 여는 화면, 아이패드에서는 허브를 뒤에 둔 떠 있는 창이다. 문서는 설정 안에 있다. 끊긴 허브는 알림·새 방이 없고 설정 자리가 계정(마지막으로 본 대화 입구)이며 문서가 나온다.
  - 메뉴와 순서, 배치도와 목록, 기기를 한 줄로 나열할지, 방을 접고 펼지는 설정 「방 화면」(`screens/settings_hub.dart`)에서 고른다. 이 폰에만 저장한다(`hub.look`).
- **기기 줄**(`screens/hub_devices.dart HubDeviceTabs`, 2026-12-23): 기기가 둘 이상이면 이름 줄 아래에 동그라미 줄(기기 하나 폭 72 · 지름 48 · 이름 12, 줄 높이 78)이
  서고 **고른 기기의 방만** 편다. 데스크톱 「사이드바 기기 줄」과 같은 규칙이다 — 몇 대든 크기가 같고, 넘치면 옆으로 굴리고, 고른 기기는 기기색을 채운 둥근 네모(모서리 16)다.
  나머지는 기기색을 28% 깐 동그라미, 끊긴 기기는 흐리다. 설정에서 「이름」을 고르면 이름 뒤의 목록으로 접힌다 — 처음 값이 「이름」이던 때는 폰에만 기기가 안 보였다(2026-12-28). 이름의 「○○의 」는 뺀다. 동그라미 오른쪽 위 표식은 그 기기에서 부르는 가장 급한
  상태(확인 · 오류 · 완료)다. 꾹 눌러 끌면 순서가 바뀐다(놓일 자리에 세로 `primary` 선 3).
  아이패드에서 기기를 고르면 오른쪽 판도 그 기기로 간다 — 마지막으로 연 칸, 없으면 펴 둔 방의 첫 칸. 폰은 목록이 곧 화면이라 칸을 저절로 열지 않는다.
  데스크톱이 색을 안 준 기기는 이름 해시에서 시작해 남이 안 쓰는 색으로 비킨다 — 두 기기가 같은 색이면 안 갈린다.
- **허브 방 목록**(`screens/hub_rooms.dart HubRoomBlock`, 2026-12-24): 데스크톱 「사이드바 방 목록」과 같은 짜임이다.
  - 방은 작은 이름 줄(누름 높이 34, 이름 13/600 흐리게)과 **늘 보이는 칸들**이다. 큰 방 아이콘·방 카드는 걷었다. 이름을 누르면 방 메뉴다.
  - 이름 줄 끝의 단추(누르면 바뀔 모양을 보인다)나 설정 「방 화면 · 칸 보기」로 **배치도와 목록**을 오간다. 처음 값은 배치도다. 목록은 칸과 탭을 한 줄씩(높이 58) 세운다 — 첫 줄은 하는 일, 둘째 줄은
    누가 무엇을 하는지, 오른쪽은 상태. 앞 탭 뒤에 숨은 칸도 제 줄이 있다. 12-24 에 걷었다가 이름으로 훑는 길이 없어져 되살렸다(2026-12-28). 고른 모양은 `hub.look` 의 `list` 에 남고 폰과 태블릿이 같이 쓴다.
  - 칸은 실제로 나뉜 모양 그대로다. 칸이 하나면 50, 나뉘면 쌓인 줄마다 68, 사이 4, 모서리 13. 글자를 키우면 함께 자란다. 안에는 둥근 얼굴 32, 하는 일 13.5(나란한 칸은 두 줄까지), 상태 그림과 낱말
    (`CellMark`)이 한 번씩만 선다. 폭 236 이상이면 한 줄로, 92 미만이면 글 없이 얼굴과 그림만 둔다.
  - 색은 부르는 칸에만 칠한다 — 확인·오류·압축은 테와 옅은 바탕(`SignalFrame`), 완료는 강조색 낱말, 작업은 초록 시간, 휴식은 흐린 달. 하는 중인 칸에는 비가 내린다.
  - 배치에 자리가 없는 칸(탭 안에 숨은 칸, 별도창)은 아래에 한 줄짜리 칸으로 서고 별도창은 나가기 그림이 붙는다. 하위 작업이 돌면 그 아래 한 줄이 서고 누르면 목록이 열린다.
  - 「방의 칸」을 「접기」로 두면 이름 앞에 꺾쇠가 서고, 접힌 방은 이름 줄 끝에 가장 급한 칸의 상태를 말한다. 칸을 끌어 접힌 방 위에 0.5초 머물면 펴지고, 끌기가 끝나면 접힌다.
  - 보는 기기의 색으로 앱이 물든다(`device_wash.dart`, 데스크톱 `theme::grounds_of` 와 같은 식이고 두 쪽 시험이 같은 값을 본다). 목록의 바탕과 판, 연 칸(터미널·대화)이 한 색조다. 연 칸은 목록에서 어느 기기를
    펴 두었든 제 기기의 색이다(`deviceColors`). 폰의 어두운 바탕은 데스크톱보다 한 단 어두워 그대로 누르면 검정에 묻혀서, 물든 바탕은 데스크톱 사이드바·칸과 같은 밝기로 세운다. 입히는 정도는 데스크톱 설정
    「기기 색 입히기」가 계정으로 온다(`device_tint.dart`). 기기가 하나거나 끊겼으면 물들이지 않는다.
  - 아이패드에서 오른쪽에 열어 둔 칸은 글자색 테(1.5)를 두른다.
  펴 둔 기기·방·순서는 폰·태블릿의 계정별 보기 설정에 저장한다.
  지도 칸 글은 데스크톱 배치도 칸과 같은 창 이름(`Pane.mapTitle` — 도는 표시를 뗀 `title`, 비면 `rowTitle`)이다.
  걷는 그림(`student_walk.dart StudentWalk`)은 알림 판의 하는 중 줄과 대화 보기가 쓴다. 터미널 화면도 같은 그림을
  스피너 자리(걷기)와 입력상자 위(서 있기, `character-sprite?motion=gif`)에 세운다 — 폰에 묶어 둔 정지 그림만 보던 때는 츠유·아메 말고는 아무도 안 나왔다(2026-12-24). 그림은 `GET /term/walk/<slug>.png` 한 장: 데스크톱 `sprites::student_walk_sheet` 가
  `student_sprite_frames(slug, "walk")`(고른 테마 → 활성 → 번들 → 다른 테마, 합집합 크롭)를 가로로 이어 주고 프레임 수·간격은 헤더(`x-kasa-walk-frames`·`x-kasa-walk-ms`)로 온다.
  폰은 받은 시트를 프레임마다 떼어 두고(한 장째로 줄여 그리면 이웃 프레임이 번진다) 비율을 지켜 상자 가로 가운데·바닥에 세운다. 받기 전·404(옛 서버·외형 끔·그림 없는 학생)·
  헤더 없는 답은 얼굴 그대로. 받은 시트와 못 받은 답은 주소마다 1분 쥔다. 움직임 줄이기에선 첫 걸음에 서 있는다.
  학생 이름은 얼굴이 말하므로 글로 적지 않는다. 첫 학생 줄은 첫 화면 높이의 절반 위에 온다(mobile-layout 관문으로 잰다).
- 기기 목록과 기기 줄(`hubDevices` → `deviceChoices`)은 같은 기기를 하나로 합친다 — id 가 같거나, id 를 모르면 제 이름(`normalizeDevice`)이
    같으면. 다른 기기인데 보이는 이름이 같으면 뒤에 구분 글자를 단다: 기준 기기는 「· 기준 기기」, 제 이름이 다르면 「· 제 이름」,
    아니면 「· id 앞 네 자」. (같은 이름이 두 번 보이던 까닭은 계정 연결의 기준 기기가 쓰는 중에 바뀌는데 기준 칸 이름을 켤 때 한
    번만 받아서였다 — 이제 기준 칸 줄의 `~id` 가 바뀌면 이름·기기 표를 다시 받고, 스냅숏 이름은 그 id 와 함께 둔다.)
- **허브 활동 보기**(`hub_activity.dart activityGroups` · `screens/activity_list.dart`): 알림 판 위쪽에 서는
  묶음 목록이다. 묶음은 손이 필요한 차례이고 말은 칸과 같은 명사 —
  「확인」(승인·질문) → 「오류」(멈춘 칸, 미리보기는 오류 첫 줄) → 「작업」 → 「완료」(안 읽은 끝냄·막힘 쪽지). 데스크톱의 「실행 중」(학생
  없이 도는 프로그램)은 폰 목록이 모르는 것이라 없다. 빈 묶음은 숨기고, 쪽지까지 없으면
  「지금 볼 것이 없어요」. 끊긴 기기·숨긴 칸은 넣지 않고, 펴 둔 기기와 상관없이 모든 기기를 본다.
  묶음 = 머리(이름 · 수 13/600 `text_dim`, 위 24 아래 8) + 판 하나. 줄은 학생 줄과 같은 자리(내 차례 알약 띠 · 얼굴 32 · 세션 이름
  15/600 · 오른쪽 시간 `elapsedLabel` · 둘째 줄 「방 · 기기」 13 흐림) 아래 8 에 미리보기 칸 — `surface_hover` 60% 채움 모서리 12,
  안 여백 10×8, 그림 16 + 상태 낱말 13/600(승인·질문·막힘 `attention`, 오류 `danger`, 작업 `accent`, 완료 성공색) 아래 한 줄 13. 미리보기는
  승인·질문이면 그 칸의 원격 승인 요청 한 줄(`Approval.headline`), 없으면 그 칸 최근 물음 쪽지의 첫 줄 · 하는 중은 사정(`busyDetail`) ·
  안 본 답은 그 보고의 첫 줄. 시간은 기다림·안 본 답이면 그 쪽지가 온 뒤(쪽지 시각은 데스크톱 시계), 하는 중이면 도는 시간.
  기다림·하는 중은 오래된 것부터, 안 본 답은 새것부터. 하는 중 줄은 윤곽을 빛 조각이 돈다. 누르면 그 칸(대화 쪽)으로.
  까닭: 「누가 내 답을 기다리나」를 보려면 쪽지 시트를 시간순으로 훑어야 했다(2026-12-17).
- **찾기**(`screens/palette.dart showPalette`): 허브 찾기 단추와 칸 화면 키 줄의 ⌘ 키가 연다. 화면 위쪽에 붙는 판(대화상자 모서리 28,
  둘레 12, 최대 폭 560, 자판 위까지) — 검색창(찾기 그림) + 닫기 44, 그 아래 줄 목록. 줄은 `SettingsRow`(세션은 아이콘 자리에 얼굴,
  기다리는 칸은 오른쪽에 상태 낱말 `attention`, 지금 고른 보기는 ✓). 빈 검색이면 묶음 머리 「이 칸 · 동작 · 세션 · 방」 차례로 다
  보이고, 치면 맞은 정도 차례(제목 시작 → 제목 안 → 다른 말)로 한 줄로 선다. 빈칸으로 나눈 낱말마다 어딘가 들어야 하고, 첫소리만 친
  낱말(「ㅋㅅㅌ」)은 첫소리끼리 견준다. 세션은 세션 이름·캐릭터 이름·창 이름·경로·브랜치로 찾는다. 검색어가 있으면 첫 줄을 칠하고
  (강조 18% 알약) Enter·↑↓(하드웨어 키보드)가 고른다. 고르면 판을 닫고 그 일을 한다.
  줄은 이미 있는 것만 — 세션(그 칸 열기, 끊긴 기기는 마지막으로 본 화면), 방(허브로 돌아가 그 방까지 굴린다, 접혔으면 편다), 동작(활동 보기,
  캐릭터 쪽지, 보기 모양 셋·기기 보기, 목록 순서, 숨긴 칸 다시 보이기, 새로 고침, 설정·외형, 기기마다 새 방·PC 기능). 칸 화면에서
  열면(`paneId` = `Pane.viewKey`) 맨 앞 「이 칸」 — 그 화면이 `offerPaneCommands` 로 내놓은 동작(터미널·대화 전환 등)과 「칸 메뉴」(허브의
  칸 시트 그대로). 다른 칸을 고르면 쌓인 칸 화면을 걷고 허브 위에 연다. 칸 화면은 허브와 다른 길에 쌓여 위젯 나무로 허브에 닿지 않으니
  허브가 `PaletteHost.current` 로 올라선다.
- **끊긴 허브**(`hub_snapshot.dart` · `screens/offline_hub.dart`): 허브는 마지막으로 본 기기 절·방 이름·배치·학생을 계정(옛 주소면
  그 주소)마다 Application Support `hub-snapshots/<범위 해시>.json` 에 둔다. 로그아웃(만료 포함)하면 지운다. 닿는
  데스크톱이 없어도(켤 때 확인 중·관문 끊김) 그 허브를 띄우고, 본 허브가 하나도 없을 때(처음 로그인)만 「기기 연결」 대기
  화면을 쓴다. 끊긴 기기 — 흐린 탭과 위쪽 알약 「끊김 · 15:32」(`danger` 낱말 + `text_dim` 시각, 하루 전이면 「2일 전 15:32」, 본 적
  없으면 「본 적 없음」, 켤 때 확인 중이면 「확인 중 · 15:32」), 머리의 + · … 단추 없음. 방 판 전체를 `Look.staleFade`(55%)
  로 비추고 학생은 지금 일(하는 중 윤곽·도는 시간·승인 띠·하위 작업)을 뺀 모습(`Pane.frozen`)으로 선다. 주소 기기는 목록을
  두 번 잇달아 못 받으면, 원격 기기는 명부가 끊김이라 하거나 명부를 두 번 못 받으면 끊긴 절이다. 다시 닿으면 다음 목록에서
  저절로 실시간으로 돌아온다. 데스크톱 없이 띄운 허브는 맨 위에 띠 하나(높이 60, `surfaceContainerHigh`, 구름 끊김 아이콘 ·
  「데스크톱에 닿지 않아요|데스크톱 연결을 확인하는 중」 15/600 · 「마지막으로 본 화면이에요 · 캐릭터를 누르면 그 대화」 13
  `text_dim` · 오른쪽 「다시 확인」). 띠나 이름 줄의 계정을 누르면 계정 시트 — 대기 화면과 같은 글·기기 목록·저장한
  대화·연결 다시 확인·로그아웃. 머리줄은 데스크톱이 받아야 하는 쪽지 종을 뺀다.
  연결이 서면 같은 기억에서 산 허브로 바뀌고(얇은 「확인 중」 띠), 읽던 마지막 화면은 닫지 않는다.
- **설정**(`screens/settings.dart`, 페이지는 `settings_general.dart`·`settings_devices.dart`·`settings_look.dart`·`settings_terminal.dart`·
  `settings_account.dart`·`settings_notifications.dart`): 데스크톱 설정 옆 목록과 같은 차례·묶음·이름이다(위 「설정 창」).
  머리줄(이름 「설정」 · 오른쪽 찾기 단추, 누르면 맨 위에 찾기 칸) → 계정 판(얼굴 52 · 계정 이름 16/700 · 닿는 길 「직통 12ms」 13, 앞에 점 7 —
  곧장 닿으면 초록, 관문을 거치면 주의색. 누르면 프로필) → 새 버전이 있을 때만 버전 카드 → 묶음 셋 「앱 일반·연결 기기」 / 「외형·작업 중 표시」 /
  「터미널·코딩 에이전트·캐릭터·계정·알림」
  (묶음 머리 글 없음, 데스크톱 옆 목록의 빈 줄 나눔과 같다) → 로그아웃 단독 판(`danger` 글자). 데스크톱의 「창과 칸」·「피드백」은
  폰에 짝이 없어 뺐다. 주소로 붙은 폰은 「캐릭터」·「계정」이 없다.
  첫 화면 줄은 한 줄 50 이다(2026-12-23) — 강조색 선 그림 20 · 이름 · 오른쪽에 지금 값(최신 · 3대 · 어둡게 · 비 · 키 12개 · 2계정 · KASA · Google · 켬).
  줄마다 색이 다른 네모와 설명글을 달던 때는 여덟 색이 다퉜고, 정작 지금 어떻게 돼 있는지는 들어가야 알았다. 값을 못 받으면 이름만 선다.
  안드로이드는 쌍둥이 물빛 그림.
  - 찾기는 페이지 이름·값과 그 안의 설정 이름(외형이면 밝기·강조색·모서리 …)을 함께 찾는다. 찾는 동안은 맞는 줄만 한 판에
    두고 계정 판·버전 카드·로그아웃은 걷는다. 없으면 「검색 결과 없음」, Enter 는 첫 결과를 연다.
  코딩 에이전트와 캐릭터는 각각 Claude 계정 화면, 학생 고르기 화면을 바로 연다.
  폰에서 제공하는 표시 설정은 외형 아래에 모은다. 넓은 창은 위 「태블릿」을 본다.
  - 「앱 일반」: 맨 위 버전 카드(지금 앱 아이콘 44 · 「카사텀」 · 「최신 버전 · 빌드 N|새 버전 V (B)|개발 설치」, 새 버전이면 오른쪽 [설치]).
    상태 글은 제자리에서 교차 페이드로 바뀐다. 그 아래 「앱」 묶음에 앱 아이콘과, 기록이 있을 때만 「지난 설치 기록」(복사·데스크톱 보내기).
  - 「알림」(데스크톱 「알림」의 짝): 「이 폰」 묶음의 「알림 허용」 한 줄(「켜짐 · 소리 · 배지|꺼짐 · iOS 설정에서 켜요|아직 허용을 묻지
    않았어요」, 누르면 iOS 설정의 이 앱 알림 화면, iOS 설정에서 돌아오면 다시 읽는다)과 「오는 알림」 묶음(끝냈을 때 두 음 · 물어볼 때·
    허락·막힘 세 음 · 연 페이지·카사브라우저 부탁 소리 없이)의 설명 줄. 소리·배지를 켜고 끄는 곳은 iOS 설정이라 앱에 스위치를 두지 않는다.
  - 「외형」: 미리보기(폰만) 아래 밝기와 모서리, 데스크톱 강조색을 둔다.
  - 「작업 표시」(`settings_work_mark.dart`): 데스크톱의 같은 이름 쪽과 짝이다. 미리보기(폰만) 아래 비 · 프로세스바 · 끔과 세기, 나머지는 「자세히 맞추기」를 눌러야 펴진다.
  - 「터미널」(데스크톱 「터미널」 쪽의 짝, 2026-12-17): 맨 위 **글자**, 그 아래 **키 줄**이다. 입구 값 「키 N개」.
    「글자」 판(Rex 의 글꼴 · 크기 · 줄 높이 흐름, 2026-12-22): 맨 위에 터미널과 같은 글꼴로 그린 석 줄 미리보기, 그 아래
    「화면 폭에 맞추기」 스위치(기본 켬 — 자동 크기), 끄면 「글자 크기」 `−` 14pt `+`(10~24, 1씩, 끌 때 지금 자동 크기에서 출발),
    「줄 간격」 `−` 기본 `+`(-10%~+60%, 5씩, 기본 줄 높이 1.2 에 곱한다). 범위 끝에서는 그쪽 단추를 끈다. 고른 크기는 좁은 칸을
    폭에 맞춰 키우는 것보다 앞선다. 값은 이 폰에만(`term_type_prefs.dart`).
    **칩만으로 고친다** — 키마다 줄을 깔고 스위치를 달았더니 스위치 열여덟 개가 늘어서 징그러웠다. 맨 위 「키 줄」 판에 실제 키 줄과
    같은 그림 단추가 한 칸짜리 알약(원 44)에 담겨 지금 차례대로 줄바꿈되며 흐른다(이게 미리보기라 따로 두지 않는다). 뜻 묶음이 바뀌는
    자리는 한 틈 더 벌려 키 줄의 판 나눔을 비춘다. 원 둘레 오른쪽 위에 작은 − 표(18, `onSurfaceVariant`),
    누르면 아래로 빠진다. 꾹 누르면(0.5초) 칩이 손가락 위로 떠 그 위 말풍선(`inverseSurface`)에 키 이름이 뜨고, 끄는 동안 손가락이
    다른 칩의 앞·뒤 반쪽 어디에 있나로 자리를 미리 비켜 보여 준다(빈자리는 30% 흐린 칩) — 놓으면 그 차례. 판 아래 흐린 한 줄
    「꾹 눌러 끌면 차례가 바뀌고, 누르면 아래로 빠져요」. 그 아래 「더 넣을 키」 판에 빠진 키가 기본 차례대로, 모서리에 + 표(강조색),
    누르면 위 키 줄 끝에 붙고 꾹 누르면 이름 말풍선. 키 이름은 말풍선과 읽어 주기에만 — 칩 곁에 글을 깔지 않는다. 맨 아래
    「기본값으로」 글 단추 하나(기본이면 흐림). 칩 사이 10. 읽어 주기는 칩마다 「이름, 빼기|키 줄 끝에 넣기」 + 「앞으로·뒤로 옮기기」 동작.
    값은 이 폰에만(`key_bar_prefs.dart`, 계정·기기와 상관없음). 기본은 ⌘ · esc · tab · ctrl · ^C · ← ↓ ↑ → · 지우기 · ⇧↵ · ↵ 이고,
    ⇧tab(Claude 모드 바꾸기) · home · end · pgup · pgdn · del 은 「더 넣을 키」에 있다. 저장본은 빠진 키도 적어 두어, 새 버전이 키를 더하면
    그 키는 기본 차례의 바로 앞 키 뒤에(기본에서 빠진 키면 「더 넣을 키」에) 끼운다 — 고른 차례가 안 흐트러진다.
    칸 화면의 찾기 판 「키 줄 바꾸기」도 이 페이지를 연다.
  - 「캐릭터」: 선택을 바꾸면서 상단에서 학생 얼굴과 사용 상태를 확인한다. 데스크톱에서는 편집할 학생의 얼굴을 편집기 위에 표시한다.
  - 「계정」: 「로그인 방법」(Google · GitHub · 아이디 · 비밀번호) · 「일 권한」(PR 승인 · 연결 끊기). 일 권한이 여기인 까닭 —
    그 권한은 이 페이지의 GitHub 연결 한 번으로 붙고(「연결이 곧 권한」), 데스크톱에서 걷힌 뒤 일 연결 끊기와 폰의 PR 승인이
    이 길뿐이다. 데스크톱처럼 묶음을 지우면 끊을 곳이 사라진다.
  - 「연결 기기」: 데스크톱 「연결 기기」 차례 — 「기기」(기기 이름 · 기기별 PC 기능) → 「브라우저」(브라우저 기기 · 개발 서버 열기). 데스크톱에 없는 PC 기능·개발 서버도 가장 가까운 이 페이지에 둔다.
  - 계정 없이 주소로 붙었으면 계정·캐릭터·기기 이름 줄이 빠진다.
  줄은 한 모양(`SettingsRow`)이고 아이폰은 **iOS 묶음 목록**이다(2026-12-23 「설정 ui ios가 아닌거같은데」): 판은 테·그림자
  없이 모서리 26, 줄 52 · 좌우 16, 아이콘 자리 28 + 14, 이름과 값 17 보통 굵기, 줄 사이 선 0.5 는 글자선에서 오른쪽 16 앞까지, 묶음 머리 15 흐리게. 줄마다 달던 보조글은 묶음 아래
  한 번(`footer`)으로 옮겼다. 안드로이드는 쌍둥이 카드에 최소 56 · 이름 15/600 이다.
  고르는 것은 셋뿐이다 — 하나 고르기 `SettingsPick`(오른쪽에 지금 값과 위아래 꺾쇠, 누르면 그 자리에서 펴지는 메뉴), 켜고 끄기 `SettingsSwitch`, 밀기 `SettingsSlider`. 테 두른 알약
  단추를 줄 세우던 것과 아이콘 선택지는 걷었다. 강조색은 동그라미 34(누름 44, 고른 것은 `text` 2px 고리와
  사이 3), 「새 버전」 같은 짧은 알림은 높이 24 알약(강조 16% 물 + 강조 글자 12/600). 「계정 알림은 준비 중」처럼 누를 것 없는 안내 줄은 두지
  않는다 — 까닭은 해당 줄의 보조글로.
- **새 버전 알림**(`release_notice.dart ReleaseNotice`): 데스크톱 창 위쪽 알림과 같은 한 줄이다 — 화면 위쪽 가운데, 이름 줄(56) 아래 8, 좌우 16, 폭 최대 540, 모서리 18. 두꺼운 유리(`Glass(thick: true)`)다 — 뒤를 26 으로 흐려 글자 꼴은 지우고 색만 비친다. 덮는 색은 어둡게 64%, 밝게 58% 다. 뒤가 온통 새하얗거나 새까매도 제목이 3.8:1 이상이고, 4.5:1 까지 덮으면 유리로 안 보인다. 설명은 글자색 85% 다.
  얇은 유리로 이름 줄 위에 섰을 때는 뒤의 칸 이름과 알림의 글이 겹쳐 둘 다 안 읽혔고, 걷기 전까지 뒤로 가기도 막혔다(2026-12-28 「너무 투명한가 위치가 이상한가」). 비치지 않는 판은 다른 떠 있는 판과
  재질이 달라 막힌 것처럼 보였다(같은 날 「너무 불투명인데」).
  지금 고른 앱 아이콘 32 와 그 절반짜리 동그라미(새 버전 강조색 아래 화살표 · 주의 느낌표 · 최신 초록 체크) · 제목 15/600 · 설명 13 `text_dim` · 알약 단추 「업데이트」(`ReleaseButton`: 강조색을 흰 글자 4.5:1 까지 또렷하게 올린 한 색 + 흰 글자 600, 보이는 높이 32, 누름 44. 바로 뒤에 iOS 설치 창이 뜨므로 그라데이션·테두리·그림자를 얹지 않고, 말도 그 창의 「설치」와 겹치지 않게 한다) · ×.
  위에서 0.37초로 내려오고 0.55초로 올라가며 흐려진다. 「나중에」는 × 와 위로 밀기(24)가 맡는다. 12초 뒤 걷히고, 놓쳐도 설정의 버전 카드가 같은 버전을 늘 보인다.
  허브의 「새 버전이 있어요」와 설치 단계 안내(「앱을 닫아야 설치돼요」, 60초)가 쓴다. 터미널이나 대화를 보고 있어도 그 위에 선다. 설정의 버전 카드도 같은 아이콘·동그라미·단추다.
  > 바뀜(2026-12-22): 그 전에는 화면 아래 큰 띠(하늘 물 타일 · [나중에][설치])였다. 데스크톱만 위쪽 한 줄로 바뀌어 둘이 달랐다.
- **아래 띠**(머티리얼 스낵바, `main.dart buildThemeFrom`): 띠는 뒤집은 면(`inverseSurface` = 글자색)이고 띠 위 글자는 띠와 4.5:1,
  단추 글자는 강조색을 띠와 4.5:1 로 민 색(`inversePrimary`)이다 — 라이트·다크·데스크톱 색 모두. 화면마다 단추 색을 따로 칠하지
  않는다. 까닭: 이 토큰을 비워 두면 단추가 `onPrimary` 로 떨어져 다크의 밝은 띠 위 흰 글자가 묻혔다(2026-12-17).
- **닫기**(`screens/pane_actions.dart closePaneFlow` — 허브 칸 판·방 판·터미널 화면이 한 길을 쓴다): 위 「창 닫기 확인」과 같은
  규칙·같은 말이다(2026-12-17). 원본에 `surface.close_idle_checked`(칸 하나는 `kind: tab`, 방은 `kind: room` + `window`)로 먼저 물어
  작업 없는 일반 셸뿐이면 묻지 않고 닫는다. 아니면 확인 창 — 제목 「이 칸을|이 탭을|이 방을 닫을까요?」, 원본이 실어 준 `reasons`
  (`close_reason.rs` 와 같은 차례: 답을 기다리는 중 → 아직 일하는 중 → 아직 안 본 답이 있어요 → 실행 중)를 줄 48(얼굴 32 · 사이 12 ·
  이름 15/600 · 사이 8 · 상태 13 `text_dim` · ›)로 넷까지, 넘치면 셋째 줄 뒤 「외 N개」. 줄을 누르면 닫지 않고 그 칸으로 간다.
  단추는 [취소][칸 닫기|탭 닫기|방 닫기](`error` 채움). 칸 하나의 범위는 원본의 `tab` 규칙대로 — 탭이 둘 이상인 자리면 탭, 방의
  마지막 칸이면 다른 방이 있을 때 방, 아니면 칸. 칸 판의 닫기 줄 이름도 같은 범위 이름이다. 닫으면 아래 띠 「닫았어요 · 되돌리기」
  (`Look.actionToast` 6초, 단추가 있어도 걷힌다). 되돌리기는 원본이 돌려준 닫힘 기록으로
  `surface.reopen_checked` — 데스크톱 되살리기 유예(`closed_pane_grace`)와 같은 기록이라 방째 닫은 것은 방으로, 탭은 그 칸의 탭으로 돌아온다. `reasons` 를 안 싣는 이전 버전 원본이면 폰이 아는 만큼(답 기다림·하는 중·학생) 줄을 세운다.
  웹 셸·거울 칸·신원(`surface_key`) 없는 이전 버전은 일 없는 셸인지 물을 길도 닫힘 기록도 없어 늘 묻고 예전 명령으로 닫으며 되돌리기가 없다.
  허브 끌어 놓기 휴지통도 칸 하나면 이 길, 한 방의 열린 칸을 다 골랐으면 방 닫기로 이 길을 탄다. 여러 방에 걸친 고름만 한 번 묻고
  `HubActions` 로 함께 닫는다 — 이 길은 칸 하나나 방 하나만 받는다.
- **새 방**(방 제목 줄 「+」 → `pane_actions.dart newRoom`): 누르면 바로 아래 띠 「<기기>에 새 방을 만드는 중」(돌기 20)이 서고 같은
  기기의 다음 누름은 무시한다(`newRoomBusy`, 키는 기기 route·기준 기기는 빈 문자열). 그동안 방 제목 줄 「+」는 돌기(`Look.iconSize`,
  선 2)로 바뀌고 눌리지 않으며 툴팁은 「새 방을 만드는 중」 — 동작 줄이기면 돌지 않고 흐린 「+」만. 빈 기기의 「새 방」 단추도 함께 쉰다. 원본 `window.new` 는 만든 방을 돌려주지 않아
  앞뒤 칸 목록을 견줘 새 칸을 찾고 「<기기>에 새 방 · 열기」(열기 = 그 칸 화면, `Look.actionToast`). 2초 안에 못 찾으면
  「<기기>에 새 방을 만들었어요」만. 까닭: 폰 화면은 그대로인데 맥에만 방이 생겨, 반응이 없는 줄 알고 또 눌러 방이 둘 생겼다.
- **학생 고르기**(설정 「에이전트」 → 「캐릭터」, 계정 연결일 때만 → `screens/character_picks.dart`, 앱바 「캐릭터」): 데스크톱 「사용할 캐릭터」·「캐릭터 테마」와 같은 값
  (`character_picks`·`character_theme`)을 계정에 쓴다. 맨 위 판 = 「새 창에 나오는 차례」(고른 순서 그대로, 없으면 테마 전원)
  · 「학생 테마」(아래 시트에서 고름). 그 아래 테마마다 판 하나 — 머리 줄 60(얼굴 32 셋이 10 겹침 · 이름 15/600 · 「N명 중 K명」
  13 · 펼침 ›). 처음엔 학생 테마와 고른 학생이 있는 테마만 펼친다. 펼친 판은 「전부 고르기」「선택 해제」(일반 단추) 뒤에
  학생 칸 격자 — 칸 최소 폭 80 으로 되는 만큼, 사이 8, 칸 모서리 12, 얼굴 48 동그라미 · 이름 13/600 · 차례 「N번째」(강조)
  또는 「선택」. 켠 칸은 강조 18% 물, 끈 칸은 얼굴을 흐리게(45%) — 얼굴 위에 체크를 얹지 않는다(미리보기를 가린다).
  후보(테마·이름·얼굴)는 붙은 데스크톱 `settings/characters`·`theme-roster`·`character-face` 에서 받는다 — 폰엔 테마 폴더가 없다.
  그 데스크톱에 없는 테마의 이름은 지우지 않고 「이 데스크톱에 없는 테마」 판에 글로만 보인다.
- **기기 색·아이콘**: 데스크톱 설정 「기기 색」「기기 아이콘」 그대로 — 색은 기준 기기 `settings/values` 의
  `appearance.device_colors`, 아이콘은 계정 설정 `device_icons`, 없으면 데스크톱과 같은 이름 규칙. 폰의 밝게·어둡게와
  상관없이 같은 색이고, 기기색 글자만 바탕과 대비 4.5 로 민다(데스크톱 머리 글자와 같은 보정).
- **학생 상태 낱말**: 판정은 데스크톱과 같다(내 차례 = 승인·질문 기다림뿐, `MachinesColRow::needs_you`). 「승인」「질문」
  (`attention`) · 「하는 중 · 사정」(`accent`) · 「쉬는 중」 · 「닫힘」. 방치(`idle`)·종류 모를 기다림은 쉬는 중이다.
- **입력줄**(나쵸·터미널): 최소 44, 여러 줄은 6줄까지 자라고 그 뒤 스크롤. 여러 칸 입력은 이름표를 칸 **위**에, 칸 사이 12
  (떠 있는 이름표 금지 — 칸 테에 걸린다).
- **학생 화면 첫 쪽·보기 단추**(2026-10-07 「대화를 기본으로 하고 x 옆에 터미널 아이콘으로 터미널 보기」): 열면 늘 둘째 쪽 —
  학생 칸은 대화, 데스크톱 셸 칸은 명령 묶음 — 이 먼저다. 지난번에 고른 쪽을 이어받지 않는다(한 번 터미널을 고르면 모든 칸이
  터미널로 열려 「대화 기본」이 사라진다). 폰이 연 웹 셸은 둘째 쪽이 없어 터미널뿐이고 단추도 없다. 앱바 맨 오른쪽 닫기(`close`)
  바로 왼쪽에 보기 단추 하나(누름 44, 아이콘 `Look.iconSize` 기본) — 아이콘은 **누르면 갈 쪽**이다: 명령 쪽에선 `terminal`,
  터미널 쪽에선 `forum`(학생)·`view_agenda`(셸). 대화 쪽만은 그 자리가 Info 단추(`info_outline`, 「칸 정보」)이고 터미널로 가는
  길은 그 시트 맨 위 줄로 옮겼다(2026-11-13 「터미널 버튼을 컴터 인포처럼」 — 아래 「폰 Info 시트」). 좌우 밀기는 그대로다. 자판이 떠도 같은 자리에 그대로 있다. 앱바 밑 「터미널 | 대화」 전환 줄(44)과
  자판 때의 점 둘은 걷었다 — 그 높이만큼 글이 더 보인다. 스크롤 자리를 든 링크(`scroll=`)만 터미널 쪽으로 연다.
  앱바 오른쪽은 이 보기 단추와 닫기 **둘뿐**이다(2026-10-07 「상단 버튼은 전환 버튼만 남겨 두자」). 터미널 쪽에 있던
  「글자 선택·복사」(지난 줄 수천 줄을 맨 위부터 따로 띄운 시트라 보던 자리가 안 나왔다)와 「격자 그대로 보기」(데스크톱 폭
  그대로라 줄 오른쪽이 잘렸다)는 걷었다. 글자는 아래 「터미널 글자 고르기」로 터미널 위에서 바로 고른다.
- **맨 위에 붙는 내 말**(`conversation_view.dart _PinnedPrompt`, 2026-12-12 「내가 보낸거 상단고정」 — 11-13 에 같은 말로 청한
  것은 Info 시트 「내 프롬프트」 이동으로만 갔다): 위로 올려 보는 동안(「맨 아래로」 단추가 서는 때와 같다) 화면 맨 위 줄 위로 가장
  가까운 **내가 친 말**을 목록 맨 위에 붙인다 — 그 말풍선의 위 끝이 화면 위로 밀렸을 때만. 쪽지·완료 보고(남이 넣은 말)·codex 질문에
  고른 답·예약·보내는 중인 말은 붙이지 않는다(「내가 친것만」, 같은 날 — Info 「내 프롬프트」와 같은 거르개). 그래서 쪽지로 연 턴을
  보고 있으면 그 앞에 내가 친 말이 붙는다. 앱바 바로 밑 **가운데의 유리 알약**이다: 글자 길이만큼(최대 폭 72%), 모서리 18, 글 13/500 한 줄 말줄임(줄바꿈은 빈칸으로), 오른쪽에 흐린 위 화살표 13.
  알약은 낮아도 누르는 자리는 44 다. 서고 걷힐 때와 다른 말로 바뀔 때는 180ms 동안 옅어지며 위로 조금 미끄러진다. 그 말풍선 위 끝이 앱바 밑에 보이면 붙이지 않는다(이동해 세운 말 위에 그 앞 말이 덮였다).
  > 바뀜(2026-12-29): 화면 폭을 다 쓰는 내 말풍선 색 띠였다. 대화를 가리고 무거웠다.
- **말로 이동**(`_rowToTop`, 붙은 알약과 Info 「내 프롬프트」가 같이 쓴다, 2026-12-14 「누르면 올라가는 느낌이 없고」): 그 말까지
  **굴려 올라간다** — 뛰어 옮기면 어디로 갔는지 몰랐다. 목록은 게으르게 그려 먼 말은 아직 없으니, 그려진 칸의 평균 높이 × 사이
  칸 수에서 반 화면 덜 간 거리를 어림해 굴리고(첫 구간 easeIn, 다음은 고르게, 화면 수에 따라 220~650ms), 가는 길에 그 말이
  그려지면 멈춘다. 마지막은 그 말풍선 위 끝을 맨 위에 맞추며 320ms easeOutCubic. 도착하면 **한 번 반짝인다**: 그 줄 뒤로 `primary`
  20% 둥근 띠(모서리 12)가 번졌다 사라지고(1.2초 — 15% 오르고 30% 머물고 55% 내림), 말풍선이 처음 0.5초 안에 1.035배로
  살짝 부풀었다 돌아온다(내 말은 오른쪽을 축으로). 모든 칸을 같은 꼴로 감싸 둔다 — 반짝일 칸만 감싸면 그 아래가 새로 붙어 그림이
  다시 풀린다.
- **폰 Info 시트**(`screens/pane_info_sheet.dart`, 2026-12-29): 대화 쪽 앱바 「칸 정보」가 여는 아래 시트(끌기 손잡이, 높이 상한 화면 88%, 좌우 여백 16, 바탕은 화면 바탕이고 그 위에 판). 위에서부터
  - **머리**: 얼굴 52 · 하는 일(`mapTitle`, 두 줄까지) · 이름과 상태(`CellMark`) · 오른쪽 터미널로 가는 동그란 단추 44.
  - **「지금 | 내가 한 말 N」** 나눔. 한 말이 없으면 나눔 없이 「지금」만 선다.
  - 「지금」의 첫 판은 사실이다: 문맥(백분율 · 쓴 양 / 전체, 그 밑에 막대. 80% 부터 `attention`), 모델 · 추론 강도, 폴더(누르면 경로 **복사** — 그 기기 폴더를 폰이 못 연다), 서버(누르면 데스크톱 개발 서버 화면 `openShownLink`).
    둘째 판은 하는 일이다: 승인 기다림(`attention`) → 도는 도구(초록) → 뒤에서 도는 것(`primary`) → 방금 끝난 도구 셋(흐리게, 실패는 빨강). 도는 것은 받은 뒤 흐른 만큼 1초마다 더해 그리고, 끝난 것은 걸린 시간만 적는다.
    사실은 원본 데스크톱의 `/term/pane-info`(거울 기기가 받는 것과 같은 답 — pane·surface_key 로 신원 확인, 바뀔 때만 답하는 긴 쥐기)라 따로 짓지 않는다. 못 받은 까닭은 둘째 판 첫 줄에 `attention` 글자로 적는다.
  - 「내가 한 말」 — 사람이 직접 친 말과 고른 답(`my_prompts.dart myPrompts`), 새 것이 위. 쪽지·완료 보고·예약·보내는 중·슬래시 명령은 뺀다. 줄은 높이 50: 끝낸 것 표시 동그라미(누름 46×50) · 첫 줄 하나 · 친 시각(오늘은 시각만).
    끝낸 줄은 글이 흐리다. 지금 대화 보기 맨 위 줄을 품은 질문은 강조색 글과 옅은 바탕이다. 줄을 누르면 시트를 닫고 대화 보기가 그 말풍선의 위 끝을 앱바 바로 밑에 세운다(답은 답한 질문 칸). 목록은 게으르게 그려 먼 칸이 없으니,
    그려진 칸과 차례를 견줘 화면 한 장부터 두 배씩(최대 8장) 성큼 걷고 지나치면 반씩 돌아와 그 칸이 서면 맞춘다. 못 찾으면 「대화 보기에서 그 말을 찾지 못했어요」.
    > 바뀜(2026-12-29): 「터미널로 보기」 줄, 「이름 · 값」 글자 표, 내 프롬프트가 한 줄로 이어졌다. 표가 무엇을 하는 칸인지 한눈에 말하지 못했고 한 말은 늘 한참 아래에 있었다.
    목록의 재료는 대화 보기에 실린 기록이다 — 저장된 대화가 있으면 처음부터, 없으면 받은 꼬리(512KB)뿐이라 대화 보기 맨 위
    「앞 대화 보기」로 앞 쪽을 받기 전에는 그 앞 말이 줄에 없다.
    그래서 줄은 모두 옮길 수 있다(데스크톱의 「화면 기록에 없어 옮길 수 없어요」 흐린 줄이 없다).
  - **체크는 폰만의 저장**이다(계정 범위별 보안 저장소 `prompt-checks.<scope>`, 상한 2000). 데스크톱 `prompt-checks.json` 은 그 기기
    설정 파일 옆에만 있고 내주는 HTTP 길이 없으며, 앱은 GUI 스레드에 든 사본으로 켜고 끄기 때문에 HTTP 일꾼이 파일을 고쳐도 다음
    체크 때 사본으로 덮인다 — 맞추려면 GUI 스레드를 거치는 길과 데스크톱 배포가 따로 든다. 열쇠는 데스크톱과 같은 꼴
    (`친 초|머리글|질문 머리글`, 머리글은 첫 줄에서 마커·공백을 걷은 앞 40자)이라 그때 그대로 합친다.
- **학생 쪽지**(허브 앱바 종 → `screens/notes_sheet.dart`, 2026-11-13 「그 종 아이콘에서 바로 답 가능하게 하자, 창 안 가도」,
  PC 는 하단바 「학생 쪽지」 칩 — 위 「하단바 칸」):
  종 목록에는 세션의 완료·막힘 보고와 원본 기기에서 확인한 미응답 승인·질문을 표시한다. 완료·막힘 보고는 읽을 때까지 남는다.
  새 응답이나 취소로 승인이 끝나면 목록에서 빠진다. 질문 ID가 있으면 그 질문이 열려 있는 동안만 표시하고, 같은 질문의 반복은 한 줄로 접는다.
  종류는 `permission`·`question`·`blocked`·`done`이다(`notes::KINDS`).
  칩은 승인·질문·막힘 `attention`, 끝냄 성공색. 본문은 알림 본문(학생이 선생님께 하는 말) 세 줄.
  아래 시트(끌기 손잡이, 처음 화면 60% · 상한 92%). 줄은 얼굴 40 · 이름 + 종류 칩 · 시각 · 본문 · 오른쪽 끝 단추 둘.
  - **모두 읽음**: 누른 순간의 쪽지만 읽는다. 위에서부터 오른쪽으로 미끄러지며 자리와 구분선이 함께 접혀 아래 줄이 이어 올라온다.
    움직이는 중에도 목록을 스크롤하거나 시트를 끌어 내려 닫을 수 있다. 동작 줄이기에서는 바로 접힌다.
  - **누르기는 대화로**(그대로) — 그 학생 화면으로 가며 읽음.
  - **데스크톱에서 보기**(모니터 그림 20, 누름 44, 「답」 왼쪽): 그 기기 앱의 초점을 그 칸으로 옮긴다(`surface.focus`, 방도 넘어간다).
    폰 화면과 쪽지는 그대로 — 책상으로 가서 이어 보는 길이다. 닫힌 칸·끊긴 기기 쪽지엔 없다.
  - **답 칸**: 줄을 오른쪽으로 밀거나(문턱 25%, `primary` 바탕 · 「답」, 쪽지는 제자리로 돌아온다) 오른쪽 끝 「답」(누름 44, 그림 20,
    열리면 `primary`)을 누르면 그 줄 밑에 대화 보기 입력줄(`ChatComposer` — 한 줄에서 6줄까지 자람, 보내기 44)이 열리고 자판이 뜬다.
    왼쪽 밀기는 그대로 지우기다. 밀기는 쪽지 줄에만 걸고 답 칸·고를 것엔 걸지 않는다 — 입력칸에서 글을 고르다 옆으로 끈 것이
    쪽지를 지우면 안 된다. 답 칸은 한 번에 하나만 열린다. 열면 시트를 상한까지 올리고, 시트는 자판 높이만큼 아래를 비운다
    (아래 시트는 화면 Scaffold 처럼 자판에 밀려 오르지 않는다). 자판이 오르내리는 동안 답 칸 아래 끝을 보이는 칸 아래 끝에 맞춰
    답 칸은 자판 바로 위, 그 쪽지는 그 위에 선다 — 엄지 하나로 밀고 쓰고 보낸다.
  - **보내는 길**: 대화 보기 입력과 같은 `/term/chat-send`(데스크톱 입력칸이 빌 때 넣고, 일하는 칸이면 진행 중인 턴 안으로, 같은
    표식으로 다시 보내기)를 **쪽지의 기계**로. 보냈으면 그 쪽지는 읽음(종 숫자에서 빠진다)이지만 목록엔 남아 줄 아래 「보냈어요 · 14:32」
    (성공색 13/600) + 보낸 글 세 줄을 판 색보다 한 단 짙은 작은 판(모서리 `radiusSm`)에 단다. 못 보냈으면 그 자리에 「못 보냈어요 · 까닭」
    (`danger`)이고 쓴 글과 답 칸은 그대로 둔다 — 까닭을 보고 다시 누르면 된다.
  - **이어지기**: 학생이 다음에 답하면 새 쪽지가 온다. 같은 칸에서 **보낼 때 본 가장 큰 쪽지 번호보다 큰** 첫 쪽지가 다음 답이다 —
    쪽지 시각은 데스크톱 시계라 폰 시각과 견주면 어긋난다. 그 쪽지가 오면 답한 쪽지는 목록에서 빠지고 새 쪽지 요약 위에 「내 답 · 14:32」
    + 보낸 글 한 줄을 단다. 같은 학생이 「답한 것」「새로 온 것」 두 줄로 갈라져 서지 않게. 보낸 답은 앱이 도는 동안만 기억하고,
    「모두 읽음」·지우기가 함께 걷는다.
  - **고를 것**: 승인·질문 쪽지이고 그 학생이 지금 기다리면(`needsYou`) 고를 것이 쪽지 줄 바로 밑에 선다 — 대화 보기의 승인 카드·
    선택지 카드 그대로(`ConversationView.asksOnly`: 화면에서 읽은 `parsePromptMenu`·mod 요청 id 로 허락·거절·화면 키로 보기 번호).
    판정·키 보내기를 두 곳에 두지 않으려고 같은 보기에 대화 없이 카드만 세우게 했다. 쪽지마다 그 칸의 격자 소켓을 따로 열고(보기만
    해서는 원본 크기를 안 쥔다) 줄이 사라지거나 학생이 더 안 기다리면 닫는다. 같은 칸의 쪽지가 여럿이면 맨 위(최근) 쪽지에만 —
    같은 창이 여러 번 서지 않게. 「거절」은 그 쪽지 답 칸의 글을 까닭으로 함께 보낸다(대화 보기와 같다).
  - **막힘**: 답 칸 자리에 까닭 한 줄(13 흐림, 막힘 그림 16) — 「기기가 끊겨 답할 수 없어요」·「칸이 닫혀 답할 수 없어요」·
    「학생이 나가 셸만 남았어요」(셸만 남은 칸에 넣은 글은 명령으로 돈다). 끊긴 기기의 쪽지도 목록에 둔다 — 답 칸을 쓰던 쪽지가
    끊기는 순간 사라지지 않고 끊겼다고 말하게. 명부에서 빠진 기기 것만 뺀다.
- **터미널 글자 고르기**(`grid_select.dart`): 대화 보기의 마크다운 글과 같은 손맛 — 길게 누르면 낱말이 잡히고 손잡이가
  뜬다. 누른 채 끌면 낱말 단위로 넓히고(위로 끌어도 처음 낱말은 남는다), 놓으면 메뉴 「복사 · 전체 선택」(복사하면
  「복사했어요」). 손잡이를 끌면 글자 단위. 터미널 위·아래 가장자리 너머로 끌면 지난 줄로 굴러간다. 경계는 칸 단위라 한글
  두 칸 글자는 반으로 갈리지 않는다(가운데를 넘으면 그 뒤). 낱말은 글자·숫자·한글에 `_-./~:@%+=?&#` 까지 — 경로·주소가
  한 번에 잡힌다. 복사하는 글은 폰 폭으로 접힌 줄을 다시 잇고(접으며 버린 빈칸은 되살리고 글머리 들여쓰기는 뺀다) 줄 끝
  빈칸은 걷는다. 고르기는 초점을 잡지 않는다 — 잡으면 터미널을 누를 때마다 입력칸이 초점을 잃어 자판이 내려간다. 대신
  치기·보내기·입력칸 초점·쪽 넘김에 고름을 걷는다. 주소 위 탭은 그대로 열기·복사 시트이고, 나머지 탭은 고름을 걷는다.
  밀기 판정은 고르기 영역 안쪽에 한 벌 더 둬서 고른 채로도 가로로 밀면 쪽이 넘어간다. 바닥에 붙잡아 둔 입력상자(스크롤을
  올린 동안)는 사본이라 고르지 않는다.
- **터미널**: 자판이 뜨면 머리를 앱바 한 줄로 접는다. 자판이 뜬 채로 글 보이는 높이가 **자판 위 공간**의 절반 이상
  (전체 화면 기준이 아니다 — 아이폰 자판이 약 40% 를 먹어 전체의 절반은 앱바·입력줄을 없애야만 된다. 2026-09-29 실측 62%).
  - **눕힌 폰**(가로이고 높이 500 미만 — `flatComposer`): 입력줄과 키 줄을 한 줄에 둔다 — 사진 · 입력줄(2) · 키 줄(3, 옆으로 민다).
    가로 아이폰 자판이 160–185 를 먹어 두 줄이면 글이 서너 줄뿐이었다. 아이패드 가로는 높아서 세로처럼 두 줄이다.
  - **자판을 띄운 채 돌리기**: iOS 엔진은 돌리는 순간 자판 높이를 0 으로 내렸다 다음 자판 알림에 되찾는데(시뮬레이터 약 0.7초),
    실기 가로에선 0 에 남아 화면이 자판 뒤까지 깔렸다 — 입력줄·키 줄이 자판에 가리고 머리도 안 접혔다(2026-12-17). 돌리고
    1.5초 뒤에도 0 이고 입력칸이 초점이면(폰만 — `keyboardLostOnTurn`) 입력칸 초점을 놓았다 다시 잡아 새 높이를 받는다. 쓰던 글은
    남는다. 채널에 `TextInput.hide`·`show` 를 바로 보내는 길은 자판이 다시 안 올라와 쓰지 않는다. 대화·명령 쪽 입력줄도 같다.
  - **⌘ 키**: 키 줄 맨 앞(설정에서 숨길 수 있다). 누르면 이 칸의 찾기 판(`showPalette(paneId: Pane.viewKey)`). 칸 화면은
    「이 칸」 묶음에 보기 전환(터미널로·대화로·명령으로) · 칸 정보(대화 쪽) · 입력 방식(터미널 쪽, 바로 치기 ↔ 적어 두고 보내기) ·
    키 줄 바꾸기를 내놓는다. 닫기·옆에 추가 같은 칸 메뉴 동작은 허브가 붙인다.
- **터미널 세로 끌기**: 대체 화면에 마우스 보고(SGR)를 켠 앱(Claude 전체 화면)은 스크롤백이 없어 앱이 스스로 굴린다 —
  세로 끌기를 데스크톱 휠과 같은 SGR(64 위·65 아래, 보이는 한 줄 끌 때마다 하나)로 넘긴다. 셸처럼 스크롤백이 있는
  화면은 폰이 지난 줄을 굴린다.
  대체 화면인 동안은 지난 줄을 아예 안 보인다 — 원본이 그 화면을 줄일 때 밀려 올라간 윗줄이 옛 머리말로 겹쳐 보였다.
  대체 화면에서 나오면 원본의 지난 줄을 다시 받는다. 대체 화면이 폰 화면보다 짧으면(원본이 크기를 되찾아 원본 크기 그대로일 때)
  바닥이 아니라 위에 붙인다 — 바닥에 앉히면 위쪽이 통째로 빈다. 칸 크기를 누가 쥐는지는 mirror-render.md
  「지금 규칙에서 바뀌는 것」(터미널 보기는 보는 동안 폰 크기를 쥔다).
- **터미널 한글**: 한글·한자·가나는 그 글꼴의 1em 을 두 칸에 맞춰 키워 칸 왼쪽에서 그린다(데스크톱 D2Coding 과
  같은 비율, 잉크가 두 칸의 약 87%). 칸 글꼴(JetBrains, 0.6em)로 그대로 두면 72% 만 차 「유 우 카」로 벌어진다.
- **터미널 ↔ 대화 밀기**(2026-10-02, `terminal.dart _ViewSwipe`): 학생 화면의 두 보기는 옆으로 붙은 두 쪽이다(터미널 왼쪽).
  보기 단추·「터미널로 보기」와 밀기가 같은 쪽을 움직이고, 반을 넘는 순간 보기 단추·입력줄·앱바 단추가 그 쪽 것으로 바뀐다.
  - 받는 밀기: 본문(격자·말풍선 칸)에서 시작해 가로가 세로의 **1.5배 이상**(약 34° 안)인 것만. 세로 스크롤은 세로 18 에서
    바로 가져가니 그보다 비스듬하면 읽기 스크롤이다 — 두 보기 다 세로로 읽는 화면이라, 잘못 넘어가는 쪽(입력줄·자판이
    바뀐다)이 한 번 더 미는 것보다 비싸다. 문턱 18 을 못 넘은 손가락은 놓아도 넘기지 않는다.
  - 안 받는 곳: 왼쪽 가장자리 띠(안전 여백과 20 중 큰 폭 — iOS 뒤로 가기 몫, 뒤로 가기는 그대로), 입력줄·키 줄(커서 끌기·
    키 줄 가로 스크롤). 표처럼
    안쪽에 가로 스크롤이 있으면 그 칸이 먼저 가져간다(밀 거리가 없으면 쪽 넘김이 받는다). 코드 칸은 꺾으니 쪽 넘김이 받는다.
  - 놓으면 반 넘게 갔거나 그쪽으로 튕겼을 때 넘긴다. 단추로 바꾸면 240ms 미끄러진다. 동작 줄이기(`Look.still`)면
    손가락은 따라오되 놓는 순간·누르는 순간 바로 바뀐다.
  - 두 쪽과 두 입력줄은 살려 둔다 — 쓰던 글·붙인 사진·스크롤 자리가 남고, 입력칸에 초점이 있었으면 새 쪽 입력칸으로 옮겨
    자판이 내려가지 않는다. 대화 칸은 따로다(바로 치기 칸의 글은 이미 화면 입력상자에 가 있다). 밀어 둔 쪽은 움직임을 멈추고
    대화도 받지 않는다.
- **경고 띠**: `danger` 12% 바탕 + `danger` 글자, 모서리 12. 원색 채움 금지.
- **빈·실패 화면**: 문장 하나 + 다음 행동 단추(「다시 시도」 등). 문장만 두지 않는다. 쌍둥이 그림은 위 「쌍둥이 결」.
- **밝기**(`desktop_palette.dart`): 「데스크톱 따라감」은 데스크톱 팔레트 그대로, 밝게·어둡게는 **같은 팔레트를 그 밝기로
  뒤집는다** — 폰 기본색으로 가지 않는다. 바탕·면·선·글자는 OKLab 밝기만 바탕(밝음 .975 · 어두움 .25)↔글자(.25 · .93)
  사이에서 거울로 옮기고 색조·채도는 둔다. 강조·위험색은 원색을 지키고 새 바탕 위 4.5:1 까지만 민다(데스크톱
  `accent_text_bg` 와 같은 공식). 학생 색은 이름표라 그대로, 터미널 ANSI 16색은 그 밝기의 기본 버전. 명암은 테마 키가 아니라
  바탕 휘도(BT.601, 데스크톱 `is_light`)로 잰다.
- **iOS 시작 화면**(`LaunchScreen.storyboard`): 앱이 열리기 전 우산 원화를 가운데 168×176pt 안에 표시한다. 바탕은
  `LaunchBackground` 색 자산 — 폰이 밝으면 `#F5F9FF`, 어두우면 `#0F1B2D`(폰 기본 테마의 바탕). 이 화면은 앱이 뜨기 전에
  iOS 가 그려 앱의 밝기 설정을 못 읽는다 — 폰의 밝기만 따른다.
- **켤 때 첫 화면의 얼굴**(`launch_look.dart`, 2026-12-14 「켤 때 다크모드 반영되게 로딩 때」): 밝기 설정은 보안 저장소에서,
  데스크톱 색은 연결 뒤에야 와서, 그 사이 대기 화면이 폰 기본 밝기로 떴다가 뒤집혔다. 마지막으로 입은 밝기 설정과 데스크톱 색을
  Application Support 의 `hub-snapshots/launch-look.json` 에 남기고, 켤 때 `runApp` 전에(최대 250ms) 다시 입는다. 켠 뒤 처음
  붙는 기계와 계정은 그 얼굴을 비우지 않고 새 값을 기다린다 — 기계·계정을 바꿀 때만 비운다. 기계를 바꾸는 사이 잠깐 빈 색은
  남기지 않는다.
- **켤 때 계정 확인**(`twins_loading.dart`): 츠유와 아메가 함께 있는 우산 원화가 한 박 1.1초에 12pt 높이로 움직인다. 아래 24 띄워 「계정 확인 중」 15 `text_dim`
  + 차례로 켜지는 점 셋. 동작 줄이기(`disableAnimations`·iOS `reduceMotion`)면 서 있는 그림. 기다림 화면을 본 뒤의 다시
  확인은 그 화면 단추가 진행을 보인다.
- **예외 — 대화와 모달은 A 이전 모습**(2026-09-29 「대화랑 모달은 전이 더 나은데」). 쌍둥이 결이 이쪽으로 왔으니 이제
  예외라기보다 값이 조금 더 둥근 같은 얼굴이다.
  - 대화(나쵸 대화·학생 대화 보기): 말풍선. 내 말은 오른쪽 강조색 채움, 상대는 왼쪽 표면색 채움. 보내기는 채운 원 44.
    말풍선 모서리 16 · 말한 쪽 아래 모서리 4 · 안 여백 14×10 · 맞은편 여백 48(`SpeechBubble`). 예약(아직 안 간 내 말)은
    강조색 대신 `attention` 12% 바탕.
    붙여 두고 아직 안 보낸 사진은 입력줄 위에 48 정사각(작은 칸 모서리 8, 사이 8, 넘치면 옆으로 민다) + 「보내면 함께 가요」
    13 `text_dim`, 아래 8. 이 줄이 알려 주니 첨부 알림 띠는 띄우지 않는다(입력줄을 덮는다). 칸마다 오른쪽 위(안쪽 3)에 지름 20
    검정 60% 원 + 흰 `close` 14 — 48 칸 전체가 누름 영역이다(X 를 칸 밖으로 내밀면 옆으로 미는 줄이 잘라 못 누른다). 누르면
    원본 입력상자를 비우고(^E^U) 남은 사진을 다시 붙인다 — 상자의 `[Image #N]` 하나만 골라 지울 길이 없다(2026-12-12 「사진첨부햇다가 엑스」).
    파일도 붙인다(같은 날 「사진말고도 파일첨부 다」): 입력줄 앞 단추가 `attach_file`(툴팁 「첨부」)이 되고 누르면 아래 시트에
    「사진」(`photo_library_outlined`)·「파일」(`insert_drive_file_outlined`) 두 줄. 파일은 사진 칸 뒤에 이름 칸 — 높이 48, 최대 폭 168,
    `surfaceContainerHighest` 바탕, 작은 칸 모서리 8, 안 여백 좌 10 우 8, 파일 아이콘 18 + 이름 13 한 줄 말줄임 + `close` 16 흐림.
    칸 전체가 빼기 누름 영역. 웹은 파일 고르기가 없어 단추가 사진만 한다.
  - **사진 편집**(`screens/photo_editor.dart`, 2027-01-01 「사진첨부할때 조금편집할수잇게」): 사진을 고르면 붙이기 전에 검은 전체 화면으로 뜬다. 위 줄(56)
    왼쪽 「취소」·오른쪽 채운 「첨부」, 가운데 그림(둘레 여백 16, 비율대로 가장 크게), 아래에 도움말·색 줄(44)과 도구 줄 — 자르기 · 그리기 · 가리기 ·
    오른쪽으로 돌리기 · 되돌리기(누름 44, 사이 8, 고른 도구는 흰 원에 검은 그림). 처음 도구는 자르기라 그대로 「첨부」를 누르면 원본이 붙는다.
    자르기 상자는 흰 선 1 과 모서리 꺾쇠(굵기 4, 팔 22), 바깥은 검정 54%. 모서리·변은 28 안에서 잡히고(그림 밖 여백에서도) 안쪽을 끌면 상자가
    옮겨진다. 그리기·가리기에서는 자른 곳만 크게 보인다. 펜은 굵기 4, 색 다섯(빨강 기본 · 노랑 · 파랑 · 하양 · 검정, 동그라미 26).
  - 다른 앱의 공유로 카사텀을 고르면 「누구에게 보낼까요」 화면(`share_target.dart`, 전체 화면 대화상자) — 앱바 아래 받은 것 요약
    (「사진 N장 · 파일 M개 · 글 앞 40자」 13 `text_dim`), 기계 이름(12 굵기 600 흐림, 위 16) 아래 그 기계의 학생 줄(얼굴 36 +
    이름 + 폴더 이름, 줄 높이 56). 셸 칸·닫힌 칸·꺼진 기계는 빠진다. 고르면 그 학생의 대화 보기가 받은 것을 붙인 채로 열리고, 글
    (웹 주소 포함)은 입력칸에 들어간다 — 보내기는 사람이 한다.
  - 모달(대화상자·아래 시트): 둥근 판(대화상자 모서리 28, 시트 위쪽 28)과 채운 주 동작 단추(모서리 12 — 쌍둥이 결의 단추와 같다).
    판은 테마가, 채운 단추는 `ModalLook` 이 맡는다 — 주 동작이 있는 대화상자·시트는 `ModalLook` 으로 감싼다.
    입력칸 이름표는 칸 위·칸 사이 12 를 그대로 둔다 — 떠 있는 이름표가 칸 테에 걸리던 것은 되살리지 않는다.

### ⚠️ 아직 정돈 안 된 곳

행 높이가 파일마다 다르다. **여기 손대게 되면 위 표로 맞춰라.**

```
ROW_H = 40  native_settings.rs   ← 목업 기준
ROW_H = 44  statusbar.rs
ROW_H = 22  info.rs
PAD   = 5 / 7 / 8   render.rs (한 파일 안에서 셋)
GAP   = 4 / 8 / 12  공통 조작부 · 패널 경계 · 내용 여백
```

## 4. 형태 규칙 — 목업에서 온 것

**OS 스타일의 표면과 조작 상태를 공유한다.** Nava OS 외형 설정 영상의 부드러운 표면·색 견본·즉시 미리보기를 참고한다.

- 버튼·드롭다운·스테퍼·입력칸은 테마 표면색을 채운다. 주 동작·선택은 강조색 채움과 대비를 확보한 글자, 일반 동작은 중립 표면과 얇은 경계다. 전면 개편 요청에 따라 이전의 채움 금지 규칙을 대체한다.
- **토글**: 꺼짐은 중립 트랙, 켜짐은 강조색 트랙과 대비를 확보한 손잡이다.
- **슬라이더**: 연속 수치는 강조색 트랙과 손잡이, 단위가 붙은 현재 값으로 조절한다. 드래그 중에는 값을 미리 보여 주고 놓을 때 저장한다. 데스크톱에서는 방향키와 Home·End로도 조절한다.
- **스테퍼**: 자동 저장 시간처럼 간격이 정해진 수치는 `−`, 현재 값, `+`를 한 줄에 둔다. 범위 끝에서는 더 갈 수 없는 쪽의 조작을 끈다.
- **행**: 왼쪽 이름(+보조글), 오른쪽 조작, 아래 얇은 선. 조작은 오른쪽 끝에 붙는다.
- **입력**: 한 줄은 이름 왼쪽·칸 오른쪽의 한 행. 여러 줄은 이름 위·칸 아래.
- **묶음 제목**: 작은 흐림 글자 하나(11pt `text_dim`). 설명은 제목에 붙이지 말고 행마다 보조글로.
- **옆 목록(nav)**: 구분선 없이 배경만 다르게. 머리글은 작은 흐림 글자.
- 테마·색처럼 고르는 대상은 미리보기 타일로 표현한다. 일반 설정은 같은 읽기 열에 묶고 항목마다 장식 카드를 반복하지 않는다.
  묶음을 판으로 감싸지도 않는다 — 2026-09-10 사용자가 「카드 다 제거하고 플랫하게」로 정했다. 다른 앱의 묶음 카드와 비교해도 이 결정을 따른다.

### OS 스타일 반응형 설정

- 기본 표면 팔레트는 Frost Light와 Frost Dark를 추가하고, 기존 팔레트·커스텀 색은 함께 유지한다. 색은 `theme.rs`의 같은 역할 토큰으로 설정·작업 방·문서에 전파한다.
- 설정 바탕은 창 내용 전체를 채운다. 옆 목록 판은 왼쪽과 위아래에서 6px 들이고 모서리에 `radius_md`×1.2를 쓴다. 넓은 화면의 탐색은 208px, 760px 미만은 154px다.
- 패널 폭 600px 미만은 옆 탐색을 상단의 3~4열 선택 목록으로 바꾼다. 각 항목은 32px, 간격 4px이며 돌아가기는 머리에 둔다. 탐색과 본문은 서로 다른 뷰포트다.
- 본문 좌우 여백은 넓을 때 24px, 760px 미만 16px, 상단 탐색에서는 12px다. 가용 폭에 최소 180px를 강제로 더하지 않는다.
- 설정에서 값 하나를 고르는 드롭다운은 닫혔을 때 현재 값만 오른쪽에 표시한다. 좁아서 라벨과 조작부가 겹치면 조작부를 다음 줄로 내린다. 설명이 있는 토글은 설명을 줄바꿈하고 행 높이도 함께 늘린다.
- 강조색은 36px 색 견본과 이름으로 고른다. 색 선택 면과 색상 띠는 각 한 GPU 인스턴스에서 HSV를 연속 계산한다. 348개의 작은 사각형과 색 경계를 없애고 터미널 채도·글자 보정은 적용하지 않는다. 움직이는 장식·화면 전체 블러는 기본 렌더 루프에 추가하지 않는다.

### 설정 표면 밝기 (`theme::settings_*`)

본문 판을 `surface` 로 칠하던 때는 그 값이 `bg` 보다 어두운 팔레트(Dark·Light·Catppuccin·Gruvbox·Tokyo Night·
Graphite·Ink·Paper·Mist)에서 본문이 외곽·메뉴보다 가라앉았다 — Dark 실측 외곽 L\*17.7 · 메뉴 20.4 · 본문 10.7.
버튼 채움(`surface`→`bg` 16%)은 본문과 L\* 1 차이라 판이 안 보였고, 아래 스크롤 흐림(`bg` 알파)은 본문보다 밝은 띠로 떴다(2026-10-21).

- 저장 팔레트·사용자 색은 바꾸지 않는다. 설정의 네 판은 지금 팔레트의 `bg`·`text` 에서 유도하고, 명도는 늘 외곽 < 본문 < 메뉴 < 카드다.
  행은 묶음 카드에 올라가서 카드가 가장 떠 있다. 카드는 옛 본문 값 그대로라 그 위 조작 대비가 아래 실측과 같고,
  본문은 카드 아래 바탕으로 가라앉았다(2026-12-15). 상태줄 팝오버도 카드 판을 쓴다.

| 판 | 어두운 테마(`bg` 휘도 ≤ 128) | 밝은 테마 |
|---|---|---|
| 외곽 `settings_canvas` | `bg` | `bg`→`text` 6% |
| 본문 바탕 `settings_body` | `bg`→`text` 2.5% | `bg`→`text` 3% |
| 메뉴 `settings_nav` | `bg`→`text` 5% | `bg`→흰색 40% |
| 묶음 카드 `settings_card` | `bg`→`text` 8% | `bg`→흰색 75% |

- 판 안의 조작은 `theme::settings_layer(판색)` 가드 안에서 그린다. 가드가 살아 있는 동안 **그 GUI 스레드에서만**
  `bg` = 판, `surface`·`surface_hover`·`surface_active` = 판→`text` 7%·12%·18%(밝은 테마 4%·7%·12%)로 읽혀,
  `native_controls` 의 버튼·입력칸과 설정의 선택 상자·토글·세그먼트·타일·팝업이 고치지 않고 판 기준으로 따라온다.
  어두운 테마에서 조작은 판보다 밝게 뜨고, 밝은 테마에서는 흰 판 위 옅은 회색이다.
- 같은 가드 안에서 `text_dim`·`text_mute` 는 판과 4.5:1 이상으로 보정한다 — 10.5pt 설명문도 `text_mute` 를 쓴다.
- 가드를 놓으면 앞 값으로 돌아간다(중첩 가능). HTTP 디자인 토큰처럼 다른 스레드가 읽는 값과 저장 값에는 영향이 없다.
  「작업 화면 미리보기」는 설정 판이 아니라 작업 화면을 비추므로 `without_settings_layer` 안에서 틀의 창 바탕까지 저장 팔레트로 그린다.

격리 리그 wgpu 캡처 실측(Frost Dark 는 계산값, 2026-10-21 판 — 그때의 「본문」이 지금의 카드다). 카드 위 `text_mute` 는 4.5:1 로 올라왔다(옛 Dark 3.17 · Light 2.74).

| 팔레트 | 외곽 | 메뉴(옛) | 카드(옛 본문) | 카드 위 글자 · 보조글 |
|---|---|---|---|---|
| Dark | #262c34 L\*17.7 | #2e343c 21.4 | #363c43 25.0 | 9.6 · 4.56 |
| Light | #eaebed 93.0 | #f2f3f5 95.8 | #fdfdfe 99.3 | 16.1 · 6.03 |
| Frost Dark | #182131 12.6 | #212939 16.5 | #293241 20.6 | 11.7 · 6.38 |
| Frost Light | #dfe5ed 90.7 | #e6ebf3 92.9 | #fafbfd 98.6 | 12.1 · 5.77 |

## 5. 배치 규칙

### 떠 있는 것의 층 (`layer.rs`)

엔진은 넣은 차례로 그린다. 프레임 중간에 그린 셸 선택판·⋮ 메뉴·탭 목록·사이드바 메뉴가 뒤에 그린 칸 테두리·칸 머리·커서·
상태줄에 깔렸다(2026-12-16). 떠 있는 것은 그리는 자리와 상관없이 아래 층으로 쌓는다 — 새로 만들면 `layer::with` 로 감싼다.

| 층 (아래 → 위) | 무엇 |
|---|---|
| 바탕(층 없음) | 칸·칸 머리·커서·사이드바·칼럼·상태줄·첫 실행 패널 |
| `Window` | 앱 안 그림·영상 미리보기 창 |
| `Card` | 모서리 카드: 복원 진행·파일 올리기·새 버전 |
| `Popup` | 메뉴·드롭다운·셸 선택판·탭 목록·상태줄 펼침·계정 목록 |
| `Modal` | 확인 카드·복원 고르기·커밋 대화 |
| `Drag` | 손에 든 탭 |
| `Tooltip` | 툴팁·호버 명단·「내 프롬프트」 호버 카드·그림 썸네일 |

- 같은 층 안은 그린 차례다. 클립은 층을 옮겨도 그대로 따른다.
- 입력도 이 차례를 따른다. `App::popup_open` 이 참이면 그 아래 층(미리보기 창·모서리 카드)은 누름을 가져가지 않고,
  모달·팝업이 떠 있는 동안 미리보기 창은 키·마우스를 받지 않는다.
- 메뉴·선택판·카드는 제목줄 아래부터 상태줄 위까지(`layer::float_span`)에 둔다. 창 전체 높이로 가두던 메뉴가 상태줄을 덮었다.
  상태줄 칩 위로 여는 팝오버는 `layer::room_above` 만큼만 키우고 `layer::top_above` 로 위 끝을 정한다. 위 끝은 제목줄 아래에서
  멈춘다 — 높이가 고정이던 터널(모바일) 팝오버가 450px 보다 낮은 창에서 창 안 8 까지 올라가 Windows 창 조작 단추를 덮었다.
  내용이 정해진 팝오버도 `layer::fit_above` 로 높이를 접고 머리(제목·스위치)와 바닥 줄은 둔 채 그 사이 본문만 굴린다
  (터널). 여는 방향을 뒤집지 않은 것은 칩이 늘 창 바닥에 있어 아래에 자리가 없어서다.
  굴려서 가려진 단추는 클립 밖이라 누름도 받지 않는다(`clip_hit`).
- 계정 목록(`account_popover::layout`)은 손잡이 위아래 중 넓은 쪽으로 열되, 위로는 제목줄, 아래로는 상태줄 앞 4 에서 멈추고
  넘치는 계정만 굴린다. 아래 여유를 창 바닥까지 재던 때는 아래로 연 긴 목록이 상태줄을 덮었다. 지금 손잡이는 상태줄뿐이라
  아래로 여는 길은 리그(`KASATERM_AUTOPOPOVER=statusbar-accounts-top`)로 확인한다.
- 오른쪽 아래 모서리 카드(복원 진행 · 다른 기기에 올리기, 아래부터)는 `layer::stack_cards` 가 `layer::card_span`
  (제목줄 아래 8 ~ 상태줄 위 12) 안에 10 간격으로 쌓는다. 카드마다 바라는 높이와 접힌 높이(`CardFit`)를 내고, 자리가 모자라면
  아래 카드부터 접는다 — 남는 높이는 위 카드부터 돌려준다. 접힌 카드는 제목·진행 막대·단추를 남기고 본문 줄부터 뺀다
  (복원 진행 52, 실패면 「다시 시도」까지 120 · 올리기 60). 접어도 안 들어가는 카드는 겹쳐 그리지 않고 자리가 날 때까지 미룬다.
  카드마다 제목줄 아래에서 멈추기만 하던 때는 작은 창에서 위 카드가 아래 카드를 덮었다. 리그는 `KASATERM_AUTOCARDS_MS`(복원 진행·올리기).
  새 버전은 2026-12-17 부터 이 쌓기에 들지 않는다 — 창 위쪽 가운데 알림이다(「새 버전」).
- 스크롤 영역의 아래 흐림(`native_settings::paint_scroll_affordance`)은 남은 거리가 끝 여백(마지막 글자 아래 빈자리)보다 클 때만
  깐다. 다 보이는 마지막 줄을 덮지 않는다. 흐림 색은 그 영역의 바탕이다.

- **읽기 열은 가운데 세운다.** 열이 `CONTENT_MAX_W` 에서 멈추므로 넓은 창에서 남는 폭을
  좌우로 갈라야 한다. 안 그러면 전부 오른쪽에 쌓여 글이 왼쪽 벽에 붙는다
  (2560 창에서 우여백 1026px 였다). → `content_column()`, 회귀 테스트 둘.
- **세로로 남는 공백은 채우지 않는다.** 항목이 적은 페이지 아래가 비는 것은 정상이다.
  페이지마다 다른 양을 내리면 카테고리를 바꿀 때 본문이 튀고, 이름은 헤더에 고정이라
  본문만 내려가면 이름이 떠 보인다.
- **개수를 고정하지 말고 폭에 맞춰 채워라.** 미리보기 얼굴·격자 열 수는 상자 폭에서 계산한다.
  고정 개수는 상자가 넓어진 날 가운데가 빈다.
- **없는 동작의 자리는 비우지 말고 이유를 적어라.** 번들 테마에는 이름 바꾸기·열기·지우기가
  없는데 그 모서리를 비워 두니 카드마다 줄이 어긋나 보였다. 못 쓰는 단추를 세우는 대신
  「기본」 알약을 같은 자리에 놓았다.
- **선택은 강조로 말하지, 요소를 빼서 말하지 마라.** 고른 카드에서 단추가 사라지면 격자가 깨진다.
- **칸 자동 배치는 기본으로 켠다.** 칸이 열리거나 닫힐 때 방을 다시 짜며, 설정을 끄면 기존 분할 트리와 비율을 따른다(`layout.rs rebento_window`).
  모양은 셸 격자로 40칸×16줄(`BENTO_MIN_COLS`·`MIN_PANE_ROWS`)을 남기려 고르되, 새 칸은 그보다 좁아져도 칸으로 연다.
  물리 하한 20칸×6줄(`BENTO_FLOOR_*`)도 못 지킬 때만 연 칸의 탭으로
  보낸다. 터미널이 아닌 것(웹·문서·이미지)은 칸을 차지하지 않고 연 칸의 탭으로 연다.

## 6. 글자

### 팔레트 미리보기

- 첫 선택 줄은 Frost Light·Frost Dark·Graphite·Paper 네 개만 색 미리보기로 보여 준다. 폭 560px 이상은 4열, 그 미만은 2열이며 간격은 8px이다.
- 각 선택은 높이 96px로, 실제 pane·sidebar 토큰을 쓰는 54px 미리보기와 이름·선택 표지으로 구성한다.
- 선택 중인 기존·커스텀 팔레트는 현재 이름을 계속 표시한다. 나머지 프리셋은 기본 접힘 「다른 팔레트」에서 고르며 삭제하지 않는다.
- 설정의 앱 미리보기는 Rust 네이티브로 높이 224px에 헤더·사이드바·분할 터미널·우측 패널을 그린다. 좌우 패널은 상단까지 이어지며 그 상단을 눌러도 해당 패널 색 편집기에 연결한다.
- `bg`는 창 바탕, `pane_bg`는 터미널 기본 배경, `header_bg`는 타이틀·pane 헤더, `sidebar_bg`는 사이드바·좌우 패널이다. 후자의 세 값이 없으면 기존 팔레트 값에서 유도한다.
- 기존 기본색 11칸·ANSI 16칸의 순서를 유지하고 역할색 세 칸은 마지막에 추가한다. 저장·미리보기·실제 렌더가 같은 값을 읽는다.
- 미리보기는 12pt 본문·10.5pt 보조글과 26px 헤더를 사용한다. 색 이름을 항상 함께 보여 주며, 선택은 강조색 테두리로 표시한다.
- Graphite·Ink·Paper·Mist는 본문·보조글을 창·입력·패널 바탕에 대조한 대비가 모두 4.5:1 이상이다. 새 색 조합은 같은 역할별 대비 검사로 검증한다.

- 본문 12 · 보조글 10.5 · 묶음 제목 11 · 페이지 이름 20 · 카드 이름 14 · 알약 9.5 (pt, 논리)
- 넘치는 글자는 `fit(g, text, 가용폭, 크기, 굵게)` 로 자른다. 직접 자르지 마라.
- 비례 배치 글에서 넓은 글자(CJK)는 글꼴이 정한 전진 폭으로 밀되 1em 을 넘기지 않는다(`kasa_gridview::renderer::pen_step`).
  고정폭 얼굴이 주는 두 칸(≈1.2em)은 1em 으로 줄고, Apple SD Gothic Neo(0.865em) 같은 UI 글꼴은 자기 폭을 쓴다. 1em 고정이던 때는
  UI 글꼴 한글이 글자마다 0.135em 벌어져 「외 형」「강 조 색」처럼 읽혔다(2026-12-15). 잉크 폭으로 좁히지는 않는다.
- UI 글꼴은 `theme::ui_font()`. 미지정 시 시스템 고딕을 사용한다. 터미널 글꼴과 다른 축이다.
- PC 터미널의 기본 영문은 JetBrains Mono, 한글 폴백은 앱에 포함한 D2Coding 1.4.0 Regular/Bold다.
  설치 JetBrains 폴백 다음에 번들 D2Coding을 두고, 이전 버전 D2Coding Nerd Font보다 먼저 읽는다.
  D2Coding의 사설영역(PUA)은 Nerd 아이콘과 충돌하므로 이 폴백에서 제외한다. UI·대화 본문의 기본 글꼴과 사용자가 명시한 주 글꼴은 유지한다.

## 7. 고칠 때 지킬 것

### 자체 브랜드와 다음 시각 방향

- 모바일의 표시 이름은 `KASA Mobile`이다. 내부 bundle ID·Keychain 식별자는 바꾸지 않는다.
- 제품 로고·기본 배경·기본 캐릭터는 KASA 자체 에셋을 사용한다. 특정 작품의 로고·학교·교실 그림을 제품 기본 얼굴로 배포하지 않는다. 사용자 소유 테마 파일과 기존 세션의 이름·주소는 보존한다.
- 자체 캐릭터의 기준은 하늘색 긴 트윈테일과 차분한 눈의 언니, 호박색 경단머리와 활발한 표정의 동생, 두 색의 우산이다. 기존 시안은 보존하며 새 제작물의 입력·모델·원본 위치를 함께 기록한다.
- 모바일 UI 글꼴은 Pretendard 400/600을 기준으로 한다. 터미널 격자는 별도 고정폭 글꼴과 한글 두 칸 규칙을 유지한다. 글꼴 이름·공통 테마는 계정 설정으로 동기화하고 로컬 글꼴 파일 경로는 보내지 않는다.
- 다음 디자인 방향은 **비에 젖은 유리**다: 은은한 투명 표면·절제된 물방울·하늘색과 호박색 빛. 이번 로그인/업데이트 구현의 완료 조건에는 유리 셰이더 구현을 포함하지 않는다.
- 유리 효과는 장식이며 가독성을 대신하지 않는다. 글자 뒤에는 안정된 표면을 두고 텍스트 대비 4.5:1, 상태 경계 3:1을 검증한다. 투명도 감소 설정과 저성능 환경에는 불투명 표면을 제공한다. 입력·스크롤 중 지속적으로 움직이는 물방울은 기본값으로 넣지 않는다.

### 화면 문구 (설정·첫 실행·칸 머리)

- 문장은 해요체로 쓴다(「~해요」「~돼요」). 한 화면에서 「~합니다」와 섞이면 같은 앱의 말로 읽히지 않았다. 단추·행 이름은 명사형이다.
- 같은 것은 한 이름만 쓴다 — 칸(pane 아님) · 칸 머리(상단바 아님) · 외형 · 팔레트(색상 테마 아님) · 글꼴(폰트 아님) · 단축키 ·
  별명(계정 이름·표시 이름 아님) · 연결 서버(관문 아님) · kasaterm(카사텀 아님). 창 위 OS 제목 띠는 제목줄이다.
- 프로그램은 「실행」하고, 설정은 「켜고 끈다」. 앱을 껐다 켜야 적용되는 것은 「kasaterm을(앱을) 다시 열면 적용돼요」로 쓴다.
- 안쪽 말(굽기·한 벌로 갈아끼기·실행 통로·가짜 굵게)은 하는 일로 바꾼다(만들기·테마째 바꾸기·모델·합성 굵게).
- 화면 안 이름을 가리킬 때는 「」로 싼다. 입력칸은 「입력칸」이라 써서 칸(pane)과 헷갈리지 않게 한다.
- 펼침 줄 바로 밑에 같은 이름의 제목을 다시 두지 않는다. 펼친 안쪽 제목은 그 안에 든 것(찾은 터미널·설치된 고정폭 글꼴)을 말한다.
- 한국어를 바꾸면 `native_strings.rs`의 영어 짝 열쇠도 같은 커밋에서 바꾼다. 열쇠가 어긋나면 영어 화면에 한국어가 샌다.

### 공통 조작 부품과 닫기

- 구현 정본은 `native_controls.rs`다. 설정·문서 창·우측 패널은 같은 버튼 페인터를 쓴다.
- 일반 텍스트 버튼은 높이 32px, 본문 13px, 좌우 여백 12px다. 아이콘 버튼도 기본 32×32px다. 좁은 도구 모음은 높이 26px·본문 12px·좌우 여백 10px로 줄이며, 주어진 칸을 넘기지 않는다.
- 설정 행의 이름·보조글과 토글에도 같은 10px 안쪽 여백을 둔다. 포커스 테두리가 글자나 토글 외곽과 겹치지 않아야 한다.
- 우측 패널 머리의 아이콘 버튼 간격은 8px, 줄바꿈 탭의 줄 높이는 38px다. 다음 줄의 클릭 영역이 윗줄 버튼에 겹치지 않는다.
- 보이는 버튼과 클릭 영역은 같은 사각형이다. 선택·주 동작은 강조색 채움, 일반은 테마 표면, 호버는 표면 명도와 경계로 구분한다. 채움 위 글자는 최소 4.5:1 대비를 확보한다.
- 설정의 Tab·Shift+Tab은 전체가 보이는 활성 조작을 순환한다. Enter·Space는 한 번만 실행하고, PageUp·PageDown은 본문을 이동한다.
- 스크롤·카테고리·팝업 변경 후 이전 좌표로 조작하지 않는다. 잘린 색 선택기는 원래 색판 좌표로 값을 계산하고, 한 줄 입력 커서는 실제 그린 글리프 경계를 사용한다.
- 비활성 버튼은 흐린 글자이며 클릭 영역에 등록하지 않는다. 위험한 동작은 위험색과 동작 이름을 함께 쓴다.
- 마우스를 켠 TUI(DECSET 1003, Claude Code 전체화면) 위에서는 버튼 없이 움직여도 칸이 바뀔 때마다 이동을 넘긴다 —
  앱의 호버 효과(×가 밝아지는 것 등)는 이걸 받아야 그려진다. 넘긴 칸을 앱이 같은 글자로 모양만 바꿔 그리면
  누를 수 있는 것으로 보고 손가락 커서를 띄운다. 앱이 포인터 모양 신호(OSC 22)를 안 보내서 이것이 유일한 단서다.
- 키보드 포커스는 실제 클릭 영역 안쪽에 2px 강조색 테두리와 1px 대비색 안쪽 선으로 표시한다. 강조색 채움 위에서도 포커스가 남아야 한다. Tab/Shift+Tab은 활성 조작 사이를 이동하며 Enter/Space는 한 번만 실행한다.
- 문서 편집의 Tab 들여쓰기는 유지한다. F6으로 문서 도구모음에 진입하고, 도구모음에서 Tab으로 이동하며 F6/Esc로 문서에 돌아간다.
- `x`는 오른쪽 위에서 **현재 화면을 닫기**다. 패널 닫기는 패널만 숨기고 실행 중인 작업을 종료하지 않는다.
- 세션 종료는 `세션 종료` 또는 `작업 종료`로 표시한다. 패널의 `x`와 같은 이름·설명을 사용하지 않는다.
- 문서 창의 `x`는 저장하지 않은 편집 확인을 거친다. 팝오버 바깥 클릭·Esc는 팝오버만 닫는다. 종료 확인을 자동 승인하지 않는다.
- 칸·탭의 닫기는 원본과 거울에 같은 동작이다. 원본/거울 선택창이나 「저쪽 칸은 남김」 메뉴는 두지 않는다.
  미러 칸·탭·방과 기기 목록의 세션 닫기는 원본에서 대상 전체가 작업 없는 일반 셸인지 다시 검사한다. 모두 일반 셸이면 확인 없이 닫고, 실행 중인 명령·학생이 있거나 원본이 이전 버전이면 확인한다. 확인은 원본과 같은 제목·「닫기」「취소」를 쓰며, 미러는 원본 기기와 대상도 표시한다. 여러 원본 기기에 걸친 닫기는 먼저 확인한다.
  확인은 앱 안 공용 확인 카드(위 「창 닫기 확인」)로 묻고, Enter·Esc 기본 동작은 취소다. 시스템 대화상자는 쓰지 않는다 — 떠 있는 동안 앱 루프가 멈춘다.
  첫 탭도 그 탭만 닫고, 방 전체 닫기는 원본 방을 닫는다. 확인 때의 기기·세션·구성을 원본 GUI에서 다시 검사하며, 실제 완료 응답 뒤 미러를 정리한다. 기다리는 동안 바뀐 로컬 탭·문서는 남긴다.
  칸 닫기의 되살리기는 원본의 정확한 닫힘 기록으로 요청한다. 연결 실패 때 기록을 버리지 않으며, 원본이 되살아난 뒤 미러를 다시 연다. 원본에 저장하지 않은 문서가 있으면 저장 후 재시도를 안내한다.
  원격 요청 중에는 진행 상태만, 실패하면 까닭과 「다시 시도」「취소」를 표시한다. 앱 종료·패널 닫기는 이 규칙과 별개다.
- 설정의 Esc는 열린 선택 목록, 편집 중인 입력, 버튼 포커스를 먼저 해제한다. 해제할 대상이 없을 때만 설정을 닫는다. Enter·Esc를 계속 누르고 있어도 닫힌 확인창 뒤로 입력이 전달되지 않는다.
- 확인창이 열려 있으면 키보드와 IME 입력은 맨 위 확인창만 소유한다. Git 커밋 확인창의 Enter는 화면에 선택한 포함 범위를 지킨다.
- 새 화면은 공통 부품을 사용하고, 기존 화면을 수정할 때 같은 역할의 사설 페인터를 함께 걷는다.

1. 값이 필요하면 **여기서 찾고**, 없으면 여기 추가한 뒤 쓴다.
2. 치수를 파일 안 `const` 로 새로 만들지 마라 — 위의 「아직 정돈 안 된 곳」이 그렇게 생겼다.
3. 눈으로 판정하기 전에 **px 로 재라.** 판독은 틀린다(2026-09-22: 「여러 페이지 하단이 비었다」가
   실제로는 한 페이지뿐이었고, 「카드 오른쪽 절반이 빈다」는 카드는 실제로 차 있었다).
   재는 법은 [`verify-app.md`](verify-app.md).
4. 배치 계산은 순수 함수로 빼고 테스트를 걸어라. 걸었으면 **한 번 깨뜨려** 잡히는지 확인해라.

관련: [`code-map.md`](code-map.md) · [`verify-app.md`](verify-app.md) · [`theme-pipeline.md`](theme-pipeline.md)

### 계정 메일 표지

- 설정·다른 기기 계정 목록·계정 메뉴·현재 선택 칩은 공통 `account_brand`로 메일 제공자를 표시한다. 실제 이메일의 `gmail.com`/`googlemail.com`, `naver.com`, `icloud.com`/`me.com`/`mac.com`(iCloud, Simple Icons 구름 `#3693F3`), `sionic.ai`만 판정하며 슬롯 별명·조직명으로 추측하지 않는다. 알 수 없는 주소는 기본 메일 아이콘이다.
- 목록은 14px, 상태줄은 12px, 아이콘과 글 사이 6px이다. 공식 Gmail·NAVER·Sionic 자산의 색·비율은 보존한다. NAVER 가로 로고는 14px 행 안에서 높이 8px 비율로 놓고 실제 폭을 먼저 예약해 글자와 겹치지 않게 한다.
- 브랜드 그림은 식별 보조이며 로그인 상태·계정 이름을 대신하지 않는다. 작은 폭에서는 아이콘을 위한 폭이 있을 때만 표시한다.
- Claude 탭에는 공통 선택 반영이 진행 중이거나 실패했을 때 마지막 계정 아래에 기기별 상태를 표시한다. 로그인된 현재 계정은 그 상태 아래의 「다른 기기에 다시 보내기」로 다시 전파할 수 있다.

### 폰 PC 기능

**PC 설정** — 설정 첫 화면의 「PC 설정」에서 기기만 고르면 바로 열린다(기기가 하나면 고르지 않는다). 데스크톱이 `settings/values` 의 `rows` 에 줄마다 묶음·이름·지금 값·고를 것을 실어 보내고
(`app/kasaterm/src/remote_settings.rs`), 폰은 그대로 그려 `row` 액션으로 고른 값을 돌려보낸다. 폰이 이름을 따로 들던 때는 데스크톱에 설정이 늘 때마다 폰에서 빠졌다(2026-12-24). 새 설정은 그 파일에 한 줄이면 된다.
창을 봐야 고를 수 있는 것(색 고르기·단축키·글꼴)은 싣지 않는다. 폰이 모르는 종류의 줄은 그리지 않는다.

폰의 기기별 설정·대화 기록·화면 조작 입구와 지원 범위는
[mobile-desktop-controls.md](mobile-desktop-controls.md)에 정리한다. PC 기능은 허브 기기 이름 메뉴와
설정에서 열며 기기 이름을 다음 화면 제목에 유지한다. 설정은 검색 가능한 공통 행과 선택 시트를 쓰고,
큰 글자·자판에서도 세로로 굴릴 수 있다. 화면 조작은 스크롤과 끌기·선택을 명시적으로 고르며
수정키는 켜진 상태를 보여 준다. 플레이어 볼륨은 스피커 단추를 눌러 여는 시트에서 조절한다.

폰 미니맵과 목록의 칸을 길게 누르면 얼굴·이름이 손가락 위로 떠오르고 하단에 선택·숨기기·휴지통·더보기가
나온다. 놓을 동작은 배경색과 테두리로 표시한다. 다른 칸의 가장자리에서는 배치될 방향에 굵은 선을 둔다.
선택한 칸은 강조색 테두리로 유지하고 탭으로 여러 칸을 더 고른다. 숨긴 칸은 허브 위의 관리 입구에서 다시 보인다.
탭 안·별도창 얼굴도 44px 누름 영역을 확보한다. 실행 중인 서브에이전트는 부모 상태와 별개로 초록 테두리·수와
지도 아래 작업 요약으로 표시하며, 부모의 질문·승인 표시는 남긴다. 상세 목록은 허브 갱신을 따라 완료된 작업을 걷는다.

### 폰 Claude 재로그인

- 설정과 만료 알림은 같은 계정 목록을 연다. 위에는 대상 기기, 바로 아래에는 등록된 계정·상태·「다시 로그인」을 둔다. 로그인 시작 뒤 대상 기기·슬롯은 고정한다.
- 기존 `Look`·`SettingsGroup`·공통 버튼과 글꼴을 쓴다. 좌우 16px·묶음 간격 24px, 터치 영역 최소 44px, 인증코드 입력 글자는 16px 이상이다. 390×844에서 첫 계정 행은 189px, 로그인 버튼은 48px다.
- 진행 화면은 선택 계정 → 브라우저 승인 → 인증코드 입력 → 결과 순서다. 코드 입력은 가림·붙여넣기 허용·자동완성 없음이며 자동 클립보드 읽기는 하지 않는다. 320px 폭·200% 글자·336px 자판에서도 조작을 스크롤해 닿을 수 있어야 한다.
- 코드 입력 아래에는 명시적인 「인증코드 붙여넣기」를 둔다. 형식 오류는 입력칸 아래에 표시하고 수정하면 걷는다. 전송 오류가 있어도 입력과 브라우저 열기를 잠그지 않으며, 만료·실패·취소 뒤에는 같은 대상을 「다시 로그인」할 수 있다.
- 신원 미확인 슬롯의 명시 확인에는 실제 이메일·조직을 보여 준다. 저장 성공, 현재 칸 반영 보류, 취소 미확인, 연결 끊김, 업데이트 필요를 서로 다른 상태로 표시한다. 알림을 여는 것만으로 로그인이나 계정 교체를 실행하지 않는다.

### 사용자 지정 색 편집

- 강조색은 프리셋 이름 또는 정규화한 `#rrggbb` 값으로 저장한다. 모든 임의 RGB를 미리보기·저장·재시작·원격 디자인 토큰에 그대로 반영한다.
- 강조색 견본과 「색 고르기」를 외형의 같은 열에 둔다. 넓은 데스크톱에서는 실제 pane 옆, 폰과 좁은 데스크톱에서는 pane 아래에서 편집한다. 색판·색상 띠·현재 색과 미리보기 견본은 같은 시작선에 놓고 여백으로 나눈다. 색상 띠로 계열을 고르고 색판을 끌어 밝기와 채도를 조절한다. HEX는 펼쳐서 입력한다.
- 설정의 한 줄 버튼·입력칸·토글·선택지는 반경을 짧은 변의 절반으로 둔다. 버튼은 설정 바탕에 옅게 물들이고, 주 동작과 선택 상태는 강조색 테와 글자로 구분한다. 외형의 pane은 사용자가 고른 터미널 모서리 형태를 보여 준다. 팔레트는 견본과 이름 한 쌍으로 두고 견본마다 1px 테, 선택한 견본에는 2px 테를 두른다. 날씨와 화면 설정은 여백과 구분선으로 묶는다.
- 강조색 변경은 pane에 즉시 미리 보여 준다. 드래그를 마치거나 HEX를 입력해도 적용을 누를 때까지 저장하지 않는다. 취소하거나 편집을 벗어나면 저장된 강조색으로 돌아간다. 팔레트와 하단바의 기존 색 편집 흐름은 손을 뗄 때 저장한다.
- 스포이드는 macOS 시스템 확대경, Windows 는 같은 꼴의 자체 확대경(`eyedropper/win.rs`)이다. 화면 픽셀 13×13 을 칸마다 10px(모니터 배율을 곱한다)로 키운 지름 130px 원을 커서 한가운데에 둔다. 칸 사이 1px 격자는 칸 색을 회색으로 20% 당긴 색, 가운데 칸은 흰 테 1.5px(바깥 검은 1px), 둘레는 흰 테 2px(바깥 어두운 1px)다. 누르면 집고 Esc·오른쪽 누름·초점 잃음·60초에 취소한다. 확대경을 캡처에서 못 빼는 환경에서는 커서 오른쪽 아래 24px 로 비켜 둔다.
- 잘못된 HEX는 적용하지 않는다. 편집기 아래에서 형식을 안내하고 완료·Enter는 유효한 색일 때만 닫는다.

### 터미널 링크와 결과 이미지

- 일반 클릭·드래그는 텍스트 선택과 TUI 조작에 남긴다. 웹 주소와 파일 경로는 macOS Cmd+클릭, 다른 데스크톱 Ctrl+클릭으로 연다. 수정키를 누를 때 손 커서와 링크 전체 밑줄을 표시한다. 누른 뒤 드래그하거나 수정키를 놓거나 내용이 바뀌면 열지 않는다.
- 주소의 괄호는 균형을 검사하고 URL 바깥의 닫는 괄호·후행 문장을 제외한다. 줄바꿈·TUI의 링크 여백·한글 두 칸을 실제 화면 좌표로 잇는다. 따옴표·각괄호로 감싼 공백 경로, 현재 작업 폴더 기준 상대 경로, 홈 경로, file URI를 지원한다. 원격 파일은 원본 기기에서 받아 연다.
- 하네스가 URL 중간에 직접 줄바꿈하고 색·밑줄을 초기화해도 같은 폭의 행에서 좌우 여백이 각각 4셀 이내이고 URI 경로 조각이 이어지면 한 링크로 읽는다. 이어진 어느 줄을 눌러도 전체 주소를 열고 같은 범위에 밑줄을 긋는다. 별도 URL 시작·목록 기호·일반 설명은 이 보정으로 붙이지 않는다.
- 수정키로 연 파일이 그림(png·jpg·gif·webp·bmp·tiff·svg)·영상·음성·PDF면 macOS 기본 앱 대신 카드의 크게 보기와 같은 앱 안 미리보기로 연다 — 그림은 그림 미리보기(SVG 는 결과 그림으로 구워서), 음성·영상은 크게 보기, PDF 는 쪽 넘김 미리보기. 등록·굽기는 일꾼이 하고, 못 열면 기본 앱으로 넘긴다. 다른 기기 파일은 받은 뒤 같은 길이다. 예전엔 같은 결과물이 Claude 칸에선 미리보기·QuickTime, Codex 칸에선 Codex 자체 보기, 카드에선 앱 안으로 열렸다(2026-12-21).
- OSC 8 하이퍼링크는 화면 글자가 아니라 함께 온 대상을 연다. 하네스가 경로를 숨기고 이름만 그린 링크(Codex 의 `[이름](/경로/그림.jpg)`)도 같은 수정키 클릭으로 열고, 이름이 줄바꿈돼 다음 행 들여쓰기 뒤에 이어지면 같은 대상을 단 칸 전체에 밑줄을 긋는다. 누른 칸에 OSC 8 대상이 있으면 글자로 찾은 주소보다 우선한다. 거울로 다시 그려 보내는 화면에도 대상을 싣는다.
- Codex 전체화면 대화는 로컬 파일 링크를 이름만 링크색으로 그리고 OSC 8 을 내지 않는다(대상은 Codex 안 문서 사이드바 몫). 그 이름을 수정키로 누르면 대화 기록(거울 칸은 원본의 기록, 이 기기 칸은 칸에 묶인 `rollout-*.jsonl`)에서 같은 이름의 대상(같으면 가장 최근 답)을 찾아 이 기기에서 연다. 기록이 아직 안 왔으면 받는 대로 연다. 일반 클릭은 그대로 Codex 로 가서 Codex 가 연다.
- 마우스 보고를 켠 TUI 에는 다른 터미널처럼 누른 채 칸이 바뀔 때만 끌기를 알린다. 같은 칸 끌기를 보내면 Codex 는 클릭을 끌기로 읽어 링크를 열지 않는다.
- 결과 사진은 아래 CLI 공통 표시 블록으로 본문에 그린다. 자동 SendUserFile 훅은 이력만 기록하고 탭을 열지 않는다. 셸 `imgopen`은 현재 터미널 폭에서 좌우 2칸을 빼고 최대 80열, 화면 높이의 절반·최대 24행 안에 비율을 유지해 표시한다. Windows 칸은 앱이 동봉 OpenConsole 을 실었으면 맥과 같이 kitty 로 그린다. 시스템 ConPTY(동봉 버전이 없거나 `KASATERM_CONPTY=system`)는 kitty 그림을 걸러 내므로 그때만 표시 블록의 그림 줄(울타리 없이)로 그린다. `imgopen --tab`만 명시적 미리보기 탭을 연다.
- 맨 경로의 알려진 확장자·`:행:열` 뒤 한국어 조사·어미는 링크 대상과 밑줄에서 제외한다. 백틱·따옴표·각괄호·스마트 따옴표로 감싼 명시적 파일 이름은 그대로 보존한다. HTTP(S)의 한글 경로·질의·fragment는 유효한 URL이므로 문장으로 추측해 제거하지 않는다.
- 맨 웹 주소의 숫자 포트·ASCII 도메인 뒤에 바로 붙은 한국어 조사·어미는 주소에서 제외한다(`http://localhost:8795를` → `http://localhost:8795`). 하네스가 그 조사까지 같은 링크색·밑줄로 출력하면 조사만 일반 글자로 돌린다. 다른 배경·역상·전경색과 명시적으로 감싼 주소는 보존한다. 줄바꿈 뒤에서도 클릭 범위와 그리는 범위를 같이 맞춘다.
- 하네스가 가로채는 파이프에 그래픽 escape를 출력하지 않는다. 표시 블록의 일반 텍스트 행으로 하네스가 자리를 확보하고 카사텀이 그림으로 합성한다.

### 카사뷰어 본문 링크 (`document-editor/src/editor.ts` · `auxwin.rs` `open-link`)

- 문서 본문의 링크는 일반 클릭으로 연다. 4px 넘게 끌면 고르기이고, Option·Shift 클릭은 링크 글자 안에 커서를 두는 편집이다. 링크 위 커서는 손 모양이다. 터미널 링크의 수정키 규칙과 다르다 — 뷰어로 여는 문서라 따라가기가 기본이다.
- 웹·메일 주소는 기본 앱으로, `#제목`은 같은 문서의 그 제목으로 간다. 상대 경로는 지금 문서 폴더 기준이고 절대 경로·`file://`·퍼센트 인코딩도 푼다. 마크다운은 같은 창에서 열고 `#조각`이 있으면 그 제목까지 내린다. 그림·PDF는 기본 앱, 그 밖의 파일은 Finder에서 보여 준다. 못 찾은 파일과 모르는 스킴은 열지 않고 상태줄에 알린다.

### CLI 공통 인라인 결과 이미지

- PC 인라인 결과 그림은 실제 그려지고 클리핑된 영역을 단순 클릭하면 같은 창의 미리보기로 연다. 4px를 넘는 끌기는 기존 선택에 남긴다. 프로토콜 그림 중 원래 배치가 4×2칸 이하이거나 양변 표시 크기가 64px 이하인 얼굴·아이콘은 제외하지만 명시적 `[[ki:…]]` 결과는 크기와 무관하게 연다.
- 미리보기는 위 「그림·영상 미리보기 창」의 크게 보기 틀이다(2026-12-21 영상 창과 맞춤 — 예전엔 앱 1/4 로 열려 제목·글 단추 줄·상태 줄이 그림 위를 차지했고 Enter 가 닫기였다). 머리 이름은 파일 이름, 결과 그림(내용 해시 이름)은 「결과 그림」, PDF 는 카드 이름. 무대 전체를 그림에 쓰고, 처음에는 확대 없이 맞추며 휠·핀치·+/−로 맞춤의 1~32배까지 확대하고 드래그로 이동한다. 100%는 화면에 올린 이미지 픽셀 크기다.
  아래 줄 왼쪽: PDF 면 이전·「1 / 2쪽」·다음(←→·PageUp/Down 도) 다음 16px 띄고, 축소 · 배율(12 흐림, 48px 가운데) · 확대, 테 없는 글 단추 「맞춤」(0)·「100%」(1). 오른쪽 끝에서 저장(`download`)·복사(`copy`). 그 사이 오른쪽 맞춤으로 복사·저장 알림, 없으면 「1600 × 1000 px」(4096px를 넘는 그림은 「축소 미리보기 … · 원본 … px」) — 다 안 들어가면 비운다. 불러오는 중·못 연 까닭은 무대 가운데. 복사·저장은 받은 이미지 전체를 유지하며 1600px 결과 캐시를 원본 파일 해상도로 표현하지 않는다.
- Esc·닫기는 미리보기만 닫는다. 열린 창의 키보드·IME·휠·메뉴 붙여넣기는 미리보기가 소유하고 뒤 터미널로 보내지 않는다. 복사·저장·디코드는 워커에서 수행하며 저장 위치는 OS 파일 선택기로 정한다. 원본/미러·별도 터미널 창은 같은 그림 조작을 제공한다.

- Claude Code·Codex 결과는 `imgopen --block FILE`이 반환한 fenced 표시 블록을 답변에 그대로 넣는다. 하네스의 이미지 출력 지원 여부와 무관하게 카사텀이 등록된 PNG를 그린다. 일반 셸 TTY의 Kitty 출력은 그대로다.
- `imgopen`은 비트맵 외에 SVG와 움직이는 그림(GIF·애니메이션 WebP·APNG)도 받는다(`inline_result/load.rs`). SVG는 긴 변 1600px로 굽는다. 배경 없이 어두운 선·글만 있는 SVG는 칸 바탕에 묻히므로 흰 종이 위에 얹고, 밝은 선 그림은 투명한 채 둔다. 움직이는 그림은 첫 장을 정지 그림 PNG로 등록하고 원본(16MiB 이하)을 `<id>.anim`으로 곁에 둔다. 정지 그림 PNG의 `tEXt` 조각 `kasaterm-anim`에 원본의 SHA-256을 적어 표식·옛 앱 버전·옛 폰은 그대로 첫 장을 보이고, 첫 장이 같은 두 그림도 id가 갈린다. 상한을 넘으면 첫 장만 등록하고 stderr로 알린다. 셸 TTY에서도 움직이는 그림은 Kitty 대신 표시 줄로 낸다 — Kitty로 내면 첫 장에 멈춘다.
- 칸 안 움직이는 그림은 소리 없이 저절로 반복한다(누르지 않는다). 장은 일꾼 스레드에서 한 번 풀어 두고(그림 하나 96MiB, 넘으면 절반씩 줄이고 더 못 줄이면 뒤 장을 버린다. 전체 384MiB는 5초 넘게 안 그린 것부터 놓는다), 그리는 쪽은 장이 바뀔 때만 같은 텍스처에 다시 쓴다(`inline_result/anim.rs`). 0~10ms 장 간격은 브라우저처럼 100ms로 본다. 다음 장 시각은 대기 만기로만 루프를 깨우고, 보이는 움직이는 그림이 없으면 만기도 없다. 같은 그림은 어느 창·칸에서든 같은 시계로 같은 장을 보인다. 큰 미리보기도 같은 장을 돌리되, 예산 때문에 줄여 푼 그림은 원본 크기 미리보기에서 작아지므로 정지 그림으로 둔다.
- 표식 한 줄은 29자이며 이미지 식별자·행 번호·전체 행 수를 함께 가진다. 기본 영역은 64열과 셀 비율 2.2 기준으로 계산한 6~18행이다. 미리보기는 최대 1600px로 저장한다. 원본 경로는 표식에 넣지 않는다.
- 완전한 표식만 있는 행에만 그림을 그린다. 접힌 도구 출력·다른 문장·입력칸을 지우지 않는다. 위쪽이 스크롤되어 사라져도 남은 행 번호로 같은 그림의 위치를 복원한다. 모르는 식별자는 일반 텍스트로 남긴다.

- 모바일 대화는 같은 이미지 표시 블록을 원본 기기의 인증된 `/term/inline-result` 이미지로 바꾼다. 식별자·행 순서가 완전한 블록만 변환하며 앞뒤 마크다운을 보존한다. 본문 이미지 높이는 최대 360px, 로딩 영역은 96px이고 390px 폭을 넘지 않는다. 그림 오른쪽 아래 4px 안쪽에 저장 단추(누름 44, `surface` 85% 원 — 오른쪽 위 눈과 같은 원)를 두고, 누르면 받아 둔 그림을 그대로 공유 시트에 넘긴다. 크게 보기는 닫기 왼쪽 8px에 같은 저장 단추(검정 45% 원·흰 그림)를 둔다.
  그림(결과 이미지·내가 보낸 사진)을 누르면 화면 가득 연다(`image_viewer.dart`, 2026-12-12 「사진오면 터치하면 크게보는거도」 — 영상은
  이미 플레이어로 열렸다): 검정 바탕에 맞춰 넣기, 페이드 180ms. 두 손가락으로 6배까지, 두 번 누르면 그 자리를 2.5배(다시 두 번이면
  원래대로, 200ms). 원래 크기일 때 위아래로 120 넘게 밀거나 털면 닫히고, 미는 동안 바탕이 흐려진다(최저 30%). 키운 동안 손가락은
  그림을 옮긴다. 오른쪽 위 닫기 `close` 흰색(검정 45% 원, 누름 48).

- 모바일 대화의 파일 링크는 원본 기기의 작업 폴더·홈 경로를 기준으로 해석한다. 탭하면 열기·복사 시트를 표시하고, 열기를 선택했을 때만 인증된 파일 읽기로 최대 32MiB를 받아 iOS Quick Look으로 연다. 실패하면 대화 위치를 유지한 채 오류를 표시한다.

### PC 미러의 기본 보기

탭 줄에 놓으면 포인터가 가리키는 순서에 넣는다. 다른 칸의 본문 가운데에 놓으면 그 칸 탭 맨 뒤에 붙인다. 같은 원본 기기의 거울 방에서는 원본 탭을 옮기고, 각 보기 창은 원본이 보낸 탭 순서와 묶음을 따라간다.

그려서 보기에서 슬래시 자동완성은 입력창과 함께 표시한다. 모델·추론 깊이 선택창을 열면 원본 화면의 제목, 선택지, 조작 안내를 한 영역으로 표시한다.


Claude Code의 student-face mod는 답 블록 위 별도 행에 4×2 얼굴을 두며, Markdown 본문은 전체 폭을 쓴다. 과거 답의 재렌더와 턴 상태에 따라 얼굴 크기를 바꾸지 않는다.

Codex 상태줄에 계획 모드 등 추가 모드나 해석하지 못하는 상태가 있으면 원본 행을 보존한다. 알려진 모델·effort·경로·문맥 사용량만 있는 행에 공통 꾸밈을 적용한다.

Codex Astra의 점자 장식은 입력칸의 위치·배경·학생 자리와 작업 상태를 바꾸지 않는다. 입력칸 배경은 장식 셀을 제외한 동일 채움색으로 판독하며, 입력칸과 판독된 모델·effort 상태줄의 장식은 작업 스피너로 세지 않는다. 원본과 미러에 같은 규칙을 적용한다.

Claude·코덱스 PC 미러는 원본 TUI의 글자·색·커서 배치를 그대로 그리는 「풀스크린으로 보기」로 시작하고, ⋮ 「그려서 보기」를 고른 칸만 칸마다 기억해 기록에서 그린 대화로 연다(2026-12-16). 셸 미러는 원본 터미널이다. 원본 크기 제어·반환 규칙은 `docs/mirror-render.md`를 따른다.

- 바뀜: 2026-11-16~12-15 에는 그려서 보기로 시작하고 ⋮ 「풀스크린으로 보기」로 돌린 칸만 원본 TUI를 그렸다. ⋮ 의 두 이름·아이콘(paintbrush·fullscreen)과 이 기기 칸·폰 「대화」 첫 얼굴은 그대로다.

### OAuth 인증 코드 입력

이 기기의 Claude 로그인과 본진에서 확인된 Claude 슬롯은 시작한 순간부터 코드 입력칸을 보여 준다. 「브라우저에 코드가 나오면 아래에 붙여넣고 확인하세요」라는 조건형 안내로 자동 전달과 수동 입력을 함께 열어 두며, 자동 완료나 필수 붙여넣기를 약속하지 않는다. `Running`과 `NeedCode`는 같은 입력칸·위치·높이를 쓰고, 표시를 앞당겨도 클립보드 감시·마감 연장 시점은 바꾸지 않는다. 폰 로그인 임대와 공급자를 구분할 수 없는 본진의 기본 로그인은 기존 진행 표시를 유지한다. 코드 입력칸은 본문 너비를 쓰고, 32px 조작 줄의 붙여넣기·확인·로그인 취소는 실제 글자 폭으로 배치하고 좁으면 다음 줄로 보낸다. macOS 메뉴와 키보드의 붙여넣기는 활성 네이티브 설정 입력칸을 먼저 처리한다.

PC 미러의 `[[ki:…]]` 이미지 표식은 원본 기기의 인증된 이미지 창구에서 PNG를 받아 그린다. 12MiB·1600px·내용 해시를 검증하고 워커에서 저장하며, 받기 전에는 표식을 유지한다. 같은 요청은 합치고 동시 요청은 4개, 실패 재시도 간격은 30초다. 저장 완료 시 이전의 없는 파일 캐시를 지우고 다시 그린다. 받은 PNG에 `kasaterm-anim` 표식이 있으면 `GET /term/inline-result/anim?id=`로 원본을 받아 표식의 SHA-256과 맞을 때만 `<id>.anim`으로 두고 돌린다. 길이 없는 옛 원본 기기·맞지 않는 원본이면 첫 장(정지 그림)으로 남는다. 폰도 같은 규칙이다(`mobile/lib/inline_result.dart`, `Image.memory`가 GIF·WebP를 돌린다).

### 앱 밖 웹 화면 — 폰 설치 페이지 · `/app` 안내

관문의 설치 페이지(`/relay/install/<token>/`·등록 상태)와 하단바 QR 이 여는 `/app` 은 한 겉모습을 쓴다 —
`kasa_device::web_look`(`crates/kasa-device/assets/web/os.css`). 예전에는 둘이 따로 놀아 어두운 회색 페이지였다.

- 색은 폰 앱의 설정 화면과 같은 무채색 층이다(2026-12-25): 어두움 바탕 `#16181C`·판 `#22262C`, 밝음 바탕 `#F2F3F5`·판 흰색. 판에 테두리와 그림자를 두지 않고, 그라데이션을 쓰지 않는다.
  강조색은 흰 글자 4.5:1 을 넘는 `#2F6FD4`(어두움 `#3F7BDB`)를 주 단추 하나에만. 앱을 다 바꾼 뒤에도 여기만 파란 그라데이션이라 다른 앱처럼 보였다.
- 설치 페이지는 앱 스토어의 앱 머리와 같은 차례다: 진짜 앱 아이콘 88px · 이름 · 버전과 구운 때와 크기 → 「설치」 → 접힌 「이 기기에 처음 설치한다면 먼저 등록」(걸음 셋과 「기기 등록」).
  거의 모두 이미 등록한 기기로 새 버전을 받으러 온다. 등록을 앞세우던 때는 표(쿠키)가 없는 기기마다 매번 등록부터 권했다. 표가 있으면 접힌 줄이 「다른 기기에 처음 설치하기」로 바뀐다.
- 아이콘은 버전 폴더의 `icon.png`, 없으면 카사텀만 관문이 든 그림(`/relay/install/<token>/icon.png`). manifest 의 `display-image`·`full-size-image` 도 같은 주소라 받는 동안 홈 화면에 빈 네모가 서지 않는다.
- `/app` 안내는 머리 막대(우산 표식 · `KASATERM` · 하는 일)를 쓴다. 단추는 50px 이상, 보조 단추는 옅은 강조색 판이다.
- 설치 페이지 CSP 는 글꼴·스크립트와 바깥 그림을 막는다(`img-src 'self'`). QR 은 인라인 SVG 로, 글꼴은 OS 산세리프로 그린다.
- QR 은 앱 하단바와 웹이 같은 모양이다 — 둥근 점, **각진 남색 찾기 무늬**, 가운데 강조색 판의 흰 우산(High 정정, 가린 면적 약 5%).
  찾기 무늬를 둥글리거나 강조색으로 칠하면 판독기가 못 찾았다(2026-11-18 비교). 바탕은 다크 모드에서도 흰색.
  설치 페이지의 QR 카드는 마우스가 있는 화면(`hover: hover` · `pointer: fine`)에서만 보인다 — 컴퓨터로 연 사람을 폰으로 옮긴다.

### 앱 아이콘

- 원본은 Icon Composer 문서 `assets/AppIcon.icon` 하나다. 흰 블라우스 차림의 Sky 얼굴을 중심으로 확대하고 우산 꼭지와 물방울 장식까지
  1024×1024 투명 레이어(`Assets/sky.png`)에 담는다. macOS 26 이 모양(라이트·다크·투명·색조)에 맞춰 타일을 채운다.
  그림 결정은 `assets/original/README.md`.
- `scripts/build-icon.sh`(Xcode 26 의 actool·ictool)가 `AppIcon.car`(앱의 `Resources/Assets.car`, `CFBundleIconName`)·
  `AppIcon.icns`(26 이전 맥, 라이트 렌디션)·`AppIcon.png`(스플래시·설치 그림)·`app.ico`(Windows)를 만든다. icns 의 16·32pt 칸은
  안전 여백을 잘라 타일을 채운다 — 목록 보기에서 점처럼 작아지지 않게. 원본을 고치면 이 스크립트와 `installer-art.py` 를 다시 돌린다.

- 폰 설정 「앱 → 앱 아이콘」은 데스크톱의 15가지 그림과 같은 계정 값을 쓰고, 그림과 이름을 함께 보여 주는 타일에서 고른다. 선택 타일은 강조색 테와 체크 표시를 갖고, 강조색 변형은 폰에서 고정 파란색임을 표시한다. 계정·플랫폼 적용 계약은 [account-settings-sync.md](account-settings-sync.md)다.

### 설치 화면 — Windows MSI · 맥 DMG

- 그림은 `scripts/installer-art.py` 가 앱 아이콘(`assets/AppIcon.png`)과 클린 블루로 그린다 — MSI `Banner.bmp`(493×58, 왼쪽은
  설치기가 검은 제목을 쓰니 흰색, 오른쪽 끝에 아이콘)·`Dialog.bmp`(493×312, 왼쪽 164px 강조색 판에 아이콘과 `KASATERM · 작업 OS`,
  오른쪽은 설치기가 글자와 끝 화면 「바로 열기」 체크 상자를 얹는 자리라 Windows 대화상자 바탕색 #F0F0F0 — 체크 상자는 투명하게 못 그린다), DMG `assets/dmg/background.tiff`(660×400 과 @2x). 아이콘·색을 바꾸면 다시 돌려 함께 넣는다.
- DMG 바탕은 다음 시각 방향인 「비에 젖은 유리」다: 하늘색 바탕 위 반투명 두 판에 앱과 Applications 를 하나씩 앉히고 사이에 흰 화살표.
  Finder 는 아이콘 이름을 다크 모드에서 흰 글씨, 라이트 모드에서 검은 글씨로 쓰니 이름 자리의 상대 휘도를 0.18 근처로 둬서 둘 다
  4.5:1 을 넘긴다(밝은 바탕은 다크 모드에서 흰 이름이 사라진다). 아래 30px 은 제목줄 높이에 따라 잘려도 되게 비운다.
- MSI 차례는 `main.wxs` 의 `KasatermUI` 다: 환영 → 설치 준비(관리자 확인) → 진행 → 끝. 사용권 동의 쪽은 없다(MIT, 파일은 설치 폴더에
  남는다). 끝 화면 「kasaterm 바로 열기」는 기본 켬이고 사람 권한으로 띄운다. 앱 안 업데이트(`/passive`)는 이 화면을 안 거친다.
- MSI 는 `-cultures:ko-kr` 에 `app/kasaterm/wix/ko-kr.wxl` 로 WixUI 기본 한국어(「~하십시오」)를 앱 말투로 덮는다. 코드 페이지
  949 라 `—` 같은 글자는 MSI 문자열에 못 쓴다(light LGHT0311) — 주석은 괜찮다.
- DMG 는 `scripts/dmg-layout.sh`(발행기는 `macsign.stage_dmg_layout`)가 배경과 `assets/dmg/DS_Store`(창 660×422 — 제목줄 포함,
  아이콘 128, 앱 (170,215)·Applications (490,215))를 스테이징 맨 위에 놓는다. DS_Store 의 배경 별칭은 볼륨 이름 `kasaterm` 을 가리키니
  `hdiutil -volname` 을 바꾸면 dmgbuild 로 DS_Store 를 다시 만든다.
- DMG 묶기는 `scripts/dmg-pack.sh`(발행기는 `macsign.dmg_commands`)다. 볼륨 아이콘(`assets/AppIcon.icns` → `.VolumeIcon.icns`)은
  쓰기 이미지를 열어 볼륨 루트에 사용자 아이콘 표시를 세운 뒤 LZMA(ULMO)로 줄인다 — `-srcfolder` 는 루트 속성을 옮기지 않는다.
