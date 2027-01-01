# 코드 맵 — main.rs 와 기능 모듈들

프로젝트 개발 안내가 여기를 가리킨다. Rust 를 수정할 때 해당 영역을 찾아 읽는다.

브라우저 앱·Chrome 도구·카사텀 연결의 경계는 [browser-integration.md](browser-integration.md)다.
`kasa-browser/{route,target,phone}.rs`가 URL 도착 기기와 폰 명령 중계를 맡고,
`kasa-http/http/phone_browser.rs`가 HTTP 권한·라우트를 조립한다. 브라우저 엔진과 UI는 별도 `kasabrowser-go`에 있다.

폰이 마지막으로 본 대화 화면을 남기고 끊겼을 때 읽는 일은 [offline-conversations.md](offline-conversations.md)가 계약이다.
모바일 `last_screen*.dart`는 대화마다 화면 하나의 파일과 알림 때 받기, `screens/last_screens.dart`는 목록과 읽기 화면이다.
`kasa-remote/conversation_archive.rs`와 `gateway_conversations.rs`는 옛 앱이 읽는 계정 보관함이며 새로 올리는 쪽은 없다.

계정 간 공유방은 관문 쪽만 남아 있다(PC·모바일은 걷음). [shared-rooms.md](shared-rooms.md) 참고.

터미널 글꼴 선택은 `crates/kasa-gridview/src/fonts.rs`, 번들 D2Coding 버전·출처는 `crates/kasa-gridview/assets/fonts/README.md`다.
`kasa-cells/src/shaper.rs`가 글꼴별 사설영역 제외와 Regular/Bold 짝을 동일한 측정·그리기 경로에서 적용한다.
크레이트 사이 층과 의존 방향은 [`workspace.md`](workspace.md)(검사 `scripts/check-workspace.py`).

`main.rs` = `struct App`/기타 struct·enum 정의 + `new` 생성자 + 그리기·문서 자유함수(`file_icon`/`parse_markdown`/`round_rect` 등) + `fn main`(부팅 순서 조립) + tests 만. 부팅 자유함수는 아래 세 모듈에 있고 main.rs 가 옛 경로(`crate::verification_run` 등)로 재수출한다. **App 메서드는 기능별 모듈로 분리**(전부 `impl App { ... }` 확장 + `use super::*`, 타입·자유함수는 crate root 그대로 참조, cross-module 호출 메서드는 `pub(crate)`):

- `bootstrap.rs` — `main()` 이 창을 띄우기 전에 부르는 것: 패닉·stderr 로그, 물려받은 claude 표식 지우기(`CLAUDE_MARKER_ENV`), 라이트(`lite_mode`·`apply_lite_env`)·캡처 env·검증 실행 판정(`verification_run`), 엔진 호스트 정책(`install_pty_host_policy`), 자기설치(`install_pending`·`arm_self_install`), 끝난 태스크·빈 인박스 청소, 살아 있는 인스턴스 pid
- `pane_shims.rs` — 칸 셸 PATH 앞에 놓는 shim 설치(`install_pane_shims`, 원자 교체 `write_shim`)·미리보기/`open`(Windows 는 칸 `BROWSER` 를 `kasaterm-open.exe` 로 — `kasa_socket::cli` 의 browser 멀티콜)/tmux/rust-analyzer shim·칸 env(`proxy_env`·`agent_name_suffix`·신원 도우미)·학생 shim(`install_student_shims`). 파일은 설정 폴더의 `runtime/kasaterm[-lite]-shim-<pid>`에 보관한다([수명·복구](pane-shims.md)). 하네스별 래퍼는 자식: `pane_shims/claude.rs`(claude 래퍼·협업 훅·연결 mod·계정 줄) · `pane_shims/codex.rs`(codex 래퍼·계정 파일·`codex_binary`) · `pane_shims/agy.rs`(agy 훅 래퍼)
- `shell_edit.rs`·`shell_edit/zsh.zsh` — 일반 zsh 입력의 시각적 줄 이동·선택·삭제·클립보드와 프롬프트 검증. `pane_shims.rs`가 ZLE 위젯을 설치하고 `kasa-pty/state/shell_editor.rs`가 편집 준비·선택 표식을 읽는다. `input.rs`는 실제 셸이 편집을 소유할 때만 전용 키를 쓴다.
- `shell_complete.rs`·`shell_edit/complete.zsh` — Tab 완성 목록. 앱이 Tab 대신 `ESC[9002~<번호>ESC[201~` 를 보내면 zsh 가 `compadd` 를 가로채 모은 후보를 `OSC 777;kasaterm;complete;<번호>;<전체 수>;<base64>` 로 주고(`kasa-pty/state/shell_editor.rs` 가 읽는다), 고른 번호를 `ESC[9003~` 로 돌려받아 같은 인자의 `compadd` 로 넣는다. 셸이 `complete;ready` 를 알린 칸에서만 쓴다 — 앱을 바꾸기 전에 뜬 셸은 그 키를 몰라 글자로 찍는다.
- `autosuggest.rs`·`crates/kasa-git/src/shell_history.rs`·`shell_edit/runs.zsh` — 흐린 글자와 폰 칩(`GET /term/suggest`)이 쓰는 기록. 셸이 끝난 명령마다 설정 폴더의 `shell-runs.tsv`(나만 읽음, 1MB 넘으면 최근 5천 줄)에 「끝난 코드 · 셸 번호 · 폴더 · 명령」을 남긴다. 빈칸으로 시작한 줄·`HISTORY_IGNORE`·`HISTFILE` 없는 셸은 안 남긴다. 고르기는 뒤 스레드가 한다.
- `spawn_env.rs` — 칸이 뜰 자리: 시작 cwd(`resolve_spawn_cwd`)·기본 셸·Windows 래퍼용 셸(`hook_shell_program`)·고를 수 있는 셸, 이 인스턴스의 소켓 경로(`resolve_kasaterm_socket_path`)와 HTTP 포트(`mcp_panel_port`)
- `shell_picker.rs` — Windows의 새 방·분할·탭에서 사용할 셸 선택과 입력 포커스. `session/save.rs`·`restore.rs`가 `PtySession::shell_program`을 탭별로 보존한다.
- `crates/kasa-socket/src/agent_choice.rs` — 새 학생이 사용할 Claude·Codex 계정 비교와 섞어 부르기 차례(`Running` 칸 수). `agent.plan` RPC를 CLI 소환과 디스패처가 공유하며, 원격 소환은 도착 기기의 `/agents/plan`이 고른다.

- `render.rs` — GPU 렌더 패스(`render_frame`/`render_frame_gpu`/`paint_gpu_overlays`/`gpu_overlay_snapshot`). 자유함수는 2026-08-15 에 아래 두 모듈로 분리(13180→8360줄), 옛 `render::…` 경로는 glob 재수출로 유지.
- `layer.rs` — 떠 있는 것의 층 표(`Layer`)와 메뉴·팝오버가 설 자리(`float_span`·`room_above`·`top_above`), 열린 팝업 판정(`popup_open`). 엔진 `kasa-gridview/src/layers.rs` 가 장을 내기 직전 층 차례로 다시 묶는다. 규칙은 [design.md](design.md) 「떠 있는 것의 층」.
- `icon_tooltip.rs`·`shortcuts.rs` — 데스크톱 아이콘의 클릭 영역을 따라 툴팁 지연·위치를 정하고 `draw_hover_tip`으로 표시한다. 단축키 표기는 같은 키 바인딩에서 만든다.
- `lua_config.rs` — init.lua 의 앱 쪽(`docs/lua.md`): `kasa_lua::Config` 스레드를 띄우고, 묶은 키를 키 처리 맨 앞(`handler.rs` `lua_key`)에서 가로채 이름 동작은 GUI 에서·함수는 Lua 스레드로 보낸다. `shortcuts.rs` 툴팁이 같은 표를 읽고, `kasa.set` 은 `settings_web_action` 으로 들어가 설정 화면 맨 위에 「init.lua에서 정함」으로 보인다. 소켓 `config.reload`·`lua.*`(`kasaterm-cli do`)도 여기서 받는다.
- `terminal_scene/preedit.rs` — 터미널 입력칸의 조합 글자 삽입·줄 접기. 화면 사본과 원본 셀 대응표를 함께 바꿔 뒤 문장·팝업을 보존하고 조합 밑줄 범위를 반환한다.
  `render_frame_gpu` 는 그리는 **차례**를 보여 주고, 화면 구역별 패스는 자식 모듈이 그린다: `render/sidebar.rs`(방 카드·배치도/별도창 띠·pane 줄·목록 가장자리·줄 우클릭 메뉴) · `render/file_tree_column.rs`(파일트리 칼럼) · `render/status_bar.rs`(하단 상태줄) · `account_popover.rs`(계정 드롭다운 배치와 그리기). 자식 패스는 `g` 와 이 프레임에 읽는 작은 `Frame`, 고쳐 쓸 상태 `&mut` 만 받는다 — `g` 가 `self.gpu` 를 잡은 안쪽이라 `&self` 메서드로 구할 값은 부르는 쪽이 미리 풀어 넘긴다. 클립·히트렉트·그리는 순서는 옮기기 전과 같다
- `screenread.rs` — claude/codex **화면 그리드 판독·재작성** 자유함수: 스피너(`find_claude_spinner`)·입력박스(`prompt_box`)·배너/픽커/앵커 감지, 팀메시지(tell/SendMessage) 색칠·프사 배치·상태줄 mod 가 막 지은 줄 덧칠(`paint_status_line`)
  `screenread/foreground.rs`는 원본 TUI의 닫힌 테두리 판을 보존하고, 본문 후처리 범위·학생 장식의 실제 사각형 차폐를 공통으로 판정한다.
- `pane_program.rs` — 칸에서 도는 프로그램 아이콘. `refresh_pane_activity` 틱에 보이는 탭마다 `kasa_pty` 의 `foreground_program`(거울 칸은 원본 `/term/panes` 의 `program`)을 물어 `App.pane_programs` 표에 두고, 사이드바 목록 줄·배치도 칸이 그 표로 터미널 아이콘 자리를 채운다
- `sprites.rs` — 학생 스프라이트·프사 **에셋 적재와 드로잉**: 번들/override 프레임, idle GIF 캐시, `draw_student_*`
- `claude_spark.rs` — 일하는 claude 로고 칸의 `writing` 스파크 여덟 장. `claude.svg` 빛살을 공식 장에서 잰 박자로 줄여 `claude-spark-N` 아이콘으로 내고, `sprites::draw_harness_logo` 가 크롬 시계로 장을 고른다
- `codex_shine.rs` — 일하는 codex 로고 칸의 빛줄기. Codex CLI `shimmer.rs` 값으로 띠 자리마다 덧칠 한 장(`codex-shine-N`)을 짓고, `sprites::draw_harness_logo` 가 크롬 시계로 골라 흰색으로 얹는다
- `handler.rs` — winit `ApplicationHandler`(`window_event`/`user_event`/`new_events`/`resumed`/`exiting`/`about_to_wait`). 소켓 백엔드 위임(`SocketBytes`/`SocketSplit`/`SocketFocus`) 처리·`window.json` 저장(`exiting`)/복원(`resumed`)·header/divider drag·tab-drag move·socket 명령 드레인
- `motion.rs` — 움직임 길이·곡선 토큰 한곳(임계감쇠 `spring`·`reduced()` 동작 줄이기·사이드바 `Slide`·가라앉는 `Glide`). `pane_motion.rs` — 칸 나누기·닫기·확대의 움직임: 칸 묶음 모양이 바뀐 것을 장면·PTY 크기 맞추기에서 알아채 지난 자리에서 스프링으로 옮기고, 늘어나는 칸의 격자는 끝에서 한 번 맞춘다
- `layout.rs` — pane 조작(`split_active_pane`/`move_pane`/`close_active_pane`/`spawn_new_tab`/`swap_dir`/`focus_dir`/`drop_*`/`divider_at_px`/`toggle_pane_zoom`/`close_tab`) + `resize_backend`/`publish_pty_layout`/좌표·`target_*`
- `requested_shells.rs` — 부탁받아 세운 맨 셸 표시(`mark`·저장 키)와 10분 방치 뒤 닫기(`sweep_idle_requested_shells`).
- `session.rs` — 칸 번호(`used_pane_ids`·`alloc_pane_id`)·새 칸 세우기(`spawn_session_pane`·`bring_pane_home`)·PTY 등록(`insert_pty`)·칸 판정(`window_leaves`·`pane_bypass_on`·`pane_agent_working`). 기능별 몸통은 `session/` 자식(옛 `session::…` 경로는 재수출):
  `boot.rs`(첫 칸 `start_pty`·옛 tmux·소켓 서버 `start_socket_pty`) · `screen_pump.rs`(`apply_screen_update`·`pump_pty_screens`) ·
  `agent_launch.rs`(칸에 학생 env 심기·학생/페르소나 바꾸기·`restart_pane_agent`) · `accounts.rs`(claude·codex 계정 전환과 재시작 대기) ·
  `save.rs`(`session_state_json`·`save_session_state`) · `restore.rs`(`restore_session_state`·복원 명령·복원 전 수 세기) ·
  `local_restore.rs`(저장·옛 저장본 복원에서 다른 기기 미러 제외, 섞인 로컬 탭·방 번호 보존) ·
  `titles.rs`(대화 기록 꼬리 → 칸 제목·effort) · `rooms.rs`(방 만들기·고르기·순서·닫기·이름, 칸·탭 초점) ·
  `closed_panes.rs`(닫은 칸 기록·되살리기·직접 숨김/자동 보관 사유) · `closed_rooms.rs`(방째 닫기의 유예 기록과 방 다시 세우기) · `closed_tabs.rs`(탭 닫기의 유예 기록과 제자리 탭 되살리기) · `verify.rs`(격리 복원 표시·첫 탭 닫기 회귀 리그) · `file_tree.rs`(cwd·파일 트리·파일 열기) · `sidebar.rs`(방 카드 높이·스크롤) ·
  `remote_rooms.rs`(원격 셸·거울 칸·원격 방 보기 창) · `migrate.rs`(칸 이사·되돌리기)
- `chrome.rs` — 치수 getter·git col·사이드바/파일트리 토글·패널·줌/폰트·toast/version. `chrome/sidebar.rs`의 `SidebarMetrics`가 방 칸·보관·별도창 높이를 로컬·원격·스크롤에 함께 제공한다.
- `mirror_close.rs` — 원본과 같은 닫기 확인·원격 완료 응답. `mirror_close/source.rs`는 원본 GUI의 신원·구성 재검사와 닫기·복원, `scope.rs`는 응답을 기다리는 동안 바뀐 로컬 탭 보호, `reopen.rs`는 원본 닫힘 기록으로 미러 되살리기.
- `confirm_card.rs` — 앱 안 확인 카드 한 모양(닫기·문서 저장·이사·학생 교체·계정 전환). 단추는 카드 판 위 설정 층의 공용 `text_button`.
- `drag_transfer.rs` — 끌기 시작의 칸 신원·화면 열쇠 고정과 도착 방·기기 머리 경로, 방 카드째 옮기기, 즉시 진행 표시. `session_transfer.rs`는 기기·세션 재검사와 도착 방·대화 준비 확인을 맡는다.
- `transfer_endpoints.rs` — 기기 간 스냅숏·방 선택·빈 셸 예약과 정체 검사. `transfer_endpoints/launch.rs`는 예약한 셸의 입력 세대·프롬프트를 대조해 한 번만 재개 명령을 보내고, 같은 대화의 실제 입력창을 기다린다. 입력창 판정은 `tell_delivery.rs`의 공통 판독을 사용한다.
- `chrome.rs notify_desktop` — OS 알림 전송과 세션·동작 경로. 조작 안내도 이 경로를 사용하며 자체 토스트·배너 창은 없다. `CollabState.last_notice`는 소켓 작업의 오류 회신용이다.
- `macos_ui/` — 맥 본창에 AppKit 부품을 얹는 공통 바탕(`docs/design.md` B 「공통 바탕」): `host`(본창 NSWindow·winit 뷰·좌표), `bus`(타깃-액션 → `UserEvent::MacUi` → `App::mac_ui_event`), `focus`(초점 되돌리기), `look`(NSAppearance·tint), `capture`(창 서버 캡처 리그), `menu`·`menus`(메뉴 기술 → NSMenu, 항목별 할 일), `app_menus`(그리는 메뉴의 열림 상태 → NSMenu), `tooltip`(툴팁 자리 → 시스템 툴팁).
- `macos_ui/toolbar.rs` — 맥 본창 제목 띠: 항목 없는 통합 툴바로 띠 높이·신호등 자리만 AppKit 에 맡기고 → `title_h()`·`rex_band()`, 신호등 오른쪽 띠를 winit 뷰로 돌려보내기(`docs/design.md` B 「창 크롬·사이드바 재질」).
- `macos_ui/material.rs` — 맥 본창 뒤 시스템 재질(NSVisualEffectView)과 투명도 줄이기 판정. 칸 밖 팔레트 색의 불투명도는 `window_glass::MATERIAL_TINT`.
- `macos_ui/settings.rs` — 맥 설정 창의 AppKit 껍데기: winit 뷰 위에 덮은 분할 뷰(사이드바 검색·쪽 목록 `settings/sidebar.rs`, 제목줄 뒤로·앞으로·쪽 이름), 본문 자리(`Shell::body`)를 wgpu 페인터에 넘기고 AppKit 폼 쪽은 `settings/form.rs` 의 쪽 선언 틀(`Page`·`Group`·`Row`·`Control`)로 세운다. 쪽 선언은 `native_settings/<쪽>.rs` 의 `appkit_page`, 이벤트는 `App::mac_settings_event`.
- `macos_ui/popover*.rs` — 맥의 떠 있는 판과 확인(`docs/design.md` B 「팝오버·확인」): `popover`(내용 낱말 `Content` → NSPopover·뷰), `popovers`(탭 목록·하단바 판을 모델과 맞춤), `popover_bar`(계정 메뉴·하단바 칸 내용), `popover_confirm`(닫기 확인 팝오버·NSAlert 시트, 계정 전환·학생 교체·옮기기), `popover_sheet`(복원 고르기·git 커밋 NSPanel 시트).
- `win_notify.rs` — Windows 알림센터 토스트(HKCU AUMID 등록·COM 활성화기 → `UserEvent::NotifyFocus`)와 작업표시줄 배지(`set_taskbar_badge`). `chrome::notify_desktop` 이 OS 토스트로 보내고, OS가 막으면 자체 배너로 우회하지 않는다.
- `account_brand.rs` — 실제 이메일 도메인으로 계정의 Gmail·NAVER·Sionic 표지를 고르는 공통 판정과 네이티브 그리기. 설정·계정 팝오버·상태줄이 같은 폭과 자산을 쓴다.
- `render/status_bar/accounts.rs` — 제공된 사용량 창만 폭에 맞춰 표시하는 계정 칩. `statusbar/devices.rs`는 기기 연결·버전·업데이트 판과 기기마다 지금 Claude 계정·막힌 사유 줄(`device_accounts.rs`가 그 기기 `/settings/values` 계정 칸을 팝오버가 열린 동안만 읽는다), `statusbar/usage.rs`는 실행별 사용량 상세, `statusbar/notes.rs`는 폰 종과 같은 학생 쪽지 판(이 기기와 붙은 기기의 안 읽은 것 · 읽음·지움은 쪽지가 사는 기기에)을 그린다.
- `disk_warning.rs` — 디스크 지키기의 앱 쪽: 지키미 이벤트를 받아 값을 들고(`State`), 문턱을 새로 넘으면 맥 알림·폰 푸시, 다른 기기 값은 기기 명부 캐시(`kasa_device::machines::cached_disk`)에서 읽어 새로 넘으면 이 맥 알림, 사이드바 트레이 위 경고 카드(`paint_card`, 배치는 `chrome::sidebar_tray_layout`), 설정 「디스크 지키기」 값. 재기·정리는 `kasa_socket::disk_guard` 뒤 스레드 몫이고 그리기 경로에서 부르지 않는다([disk-guard.md](disk-guard.md)).
- `memo.rs`·`macos_ui/memo_window.rs` — 화면에 붙는 메모([memo.md](memo.md)): 앞은 시각·덮개 알림과 다른 기기 메모 합치기(뒤 스레드 `memo`), 뒤는 메모마다 하나씩 뜨는 맥 판. 저장·시각 풀기·CLI 는 `kasa-socket` 의 `memo.rs`·`memo/when.rs`·`cli/memo.rs` 다.
- `process_usage.rs` — PID·시작 시각과 PTY 세대로 실행 신원을 고정하고 개별 종료한다. 숨긴 다중 셸의 복원 기록을 나누고, 문서가 함께 숨겨졌으면 먼저 열어 개별 종료하게 한다. `screen_pump`의 EOF도 같은 PTY 세대일 때만 칸을 걷는다.
- `session/accounts/sync.rs` — 다른 기기의 Claude 계정 선택: 검증 신원 일치·중복 별명 판정, 최신 선택 직렬 전파와 기기별 적용 확인. 계약은 `docs/agent-account-selection.md`.
- `pane_facts.rs` — 폰의 「지금 보는 칸」 시트에 답할 칸 하나의 사실(`/term/pane-info` 의 `set_provider`)
- `info.rs` — 하단바 포트·예약·자원 표시용 수집 워커(`ps`+`lsof`), 칸 ⋮ 메뉴의 「캐릭터·기기 바꾸기」(`persona_menu`)와 기기 메뉴의 항목·그리기, 글 자르기 도우미
- `session/restore_dialog.rs` — 저장된 작업의 종류 아이콘·학생 신원 표시 모델. 선택 복원 화면은 `restore_picker.rs`, 재구성은 `session/restore.rs`가 맡는다.
- `nl_command.rs` — 셸 입력줄의 `# 자연어 요청` + 맨 Enter 를 명령 한 줄로 바꿔 **넣기만** 한다(실행은 사람이 Enter). 셸 프롬프트 판정은 OSC 133 `B` 마크 + 마지막 명령 블록이 닫힘(`C` 뒤 `D` 전이면 claude·vim 같은 그 명령이 키를 받는 중이라 안 가로챈다). 모델은 OpenGateway(`themegen::og_key`·`curl_post`), settings `nl_command`·`nl_command_model`. 시험 `KASATERM_AUTONLCMD`
- `remote_drop.rs` — 파일 놓기·Finder 붙여넣기(`drop_file`). 다른 기기 칸이면 한 사건 묶음을 모아 `kasa_remote::upload` 로 올리고 받은 경로를 그 칸에 넣는다. 진행 카드 `paint_card`. 받는 쪽은 `kasa-http/http/pane_upload.rs`([remote-file-drop.md](remote-file-drop.md))
- `input.rs` — `send_bytes`·mouse(`send_mouse_sgr`·호버 전달 `forward_hover`·손가락 커서 판정 `refresh_hover_pointer`)·copy/paste·`handle_wheel`·`forward_key`·claude 상태 글리프
- `markdown.rs` — `md_editor_*`·md 링크/블록
- `local_time.rs` — 유닉스 시각을 이 기기의 연·월·일·시로 푼다
- `lineedit.rs` — 입력칸(방 이름·git 커밋·트리 검색·웹 주소·MCP·설정 칸) 공용 편집기: macOS 표준 키·선택·클립보드·되돌리기, 고른 바탕 `paint_band`. 선택·기록은 초점 칸 하나만 여기 둔다
- `lineedit/pointer.rs` — 방 이름의 공통 입력 화면·실측 글자 위치·마우스 선택·가로 스크롤. 커서를 글자에 섞지 않고 그리며, 클릭은 되돌리기 기록을 유지한다.
- `testkit.rs` — `schedule_auto*`·`arm_auto*`·`run_pending_auto*` (env 자동테스트 하네스)
- `gpu.rs` — `KASATERM_RENDERER=gpu` 경로. 자체 wgpu Surface + 셀 파이프라인(sugarloaf 경로와 상호배타)
- `auxwin.rs` — 자체 wgpu Surface 기반 **별도 OS 창**(chrome.rs 의 wry webview 패널들과 다름): 문서(마크다운) 창 + 별도창 공용 틀(`AuxWindows`, 이벤트 위임, documents.json)
- `auxterm.rs` — 터미널 pane 을 별도 OS 창으로 뗀다(undock/dock). `auxterm/floating.rs` 는 맥에서 같은 창을 본창의 자식 창으로 붙여
  본창 안에 띄운 칸(자리 잡기·접기 알약·방 따라 숨기기)으로 쓴다. 창은 `pane_id` 만 들고 셀·PTY 는 App.ws/App.pty 에 그대로 — 그리기는 본창과 같은 `compose_terminal_pane`
- `settings.rs` — 설정 변경 적용·계정 로그인·연결 초안 저장. `native_settings.rs`가 검색·네이티브 폼·입력 상태를 그리고, `settings_scene.rs`가 검색어·스크롤·키보드 초점을 유지한다. `settings_window.rs`는 설정 창의 GPU·위치·입력 이벤트를 쥔다.
- `native_settings/devices.rs` — 기기 목록(이름·연결·색·아이콘을 한 기기로 묶는 `list`)과 그 줄의 편집, 연결 추가·수정·삭제 폼. 색 판과 예시 그림은 `device_art.rs`, 더하는 길 셋은 `phone_setup.rs`. 저장 전 초안, 입력 검증, 원래 항목 대조와 메타데이터 보존을 같은 모듈에서 검사한다.
- `native_settings/window_panes_appkit.rs` — 맥 설정 「창과 칸」 쪽의 AppKit 폼 선언(창 바탕·칸 모양·나누기와 초점·탭). 고르는 그림은 `sketches.rs`, 그리기는 `native_settings.rs` 의 `paint_window_backdrop`·`paint_window_panes`.
- `native_settings/terminal_appkit.rs` — 맥 설정 「터미널」 쪽의 AppKit 폼 선언(글자·고급 글꼴·커서·텍스트 선택·키보드·터미널 권한·셸). `appkit_rows.rs` 는 AppKit 폼 쪽들이 같이 쓰는 행 도우미(스위치·차례 값).
- `native_settings/agents_appkit.rs` — 맥 설정 「코딩 에이전트」 쪽의 AppKit 폼 선언(Claude·Codex 계정 줄·로그인 코드·자동 전환·에이전트 기본값·재시작 프로그램). 그리기는 `paint_claude`.
- `native_settings/characters_appkit.rs` — 맥 설정 「캐릭터」(목록)·「캐릭터 테마」 쪽의 AppKit 폼 선언. 캐릭터 한 명 고치기는 wgpu `paint_students`.
- `native_settings/appkit_art.rs` — 설정 AppKit 폼에 넣는 그림(앱 SVG·계정 상표·캐릭터 얼굴·RGBA)을 `Art` 로 굽는다.
- `settings/phone_login.rs` — 폰 Claude 재로그인의 요청별 상태·CLI 점유·확인·취소. 자격 반영은 `claude_auth/phone_credentials.rs`, 폰 화면은 `mobile/lib/screens/claude_accounts.dart`; 계약은 `docs/mobile-claude-login.md`.
- `socket.rs` — agent-socket ↔ TmuxSession 브리지(`PtyBackend`)·`open_preview`·`pane_record`/`window.json` IO
- Windows 전용 조각: `win_dialog.rs`(셸 IFileOpenDialog·IFileSaveDialog, 시험용 숨은 데스크톱 `hidden_desktop`) ·
  `doc_forward.rs`(`.md` 더블클릭으로 뜬 두 번째 실행이 같은 exe 로 떠 있는 앱에 `app.open_document` 로 넘기고 끝남 — 맥 odoc 자리) ·
  `eyedropper/win.rs`(스포이드 덮개·확대경, GDI 화면 읽기) · `onboarding/windows_terminal.rs`(Windows Terminal 가져오기)
- `transcript` — Claude/Codex 기록(jsonl) → board 스냅샷 추출. 본체는 `crates/kasa-agents/src/transcript.rs`(main.rs 가 `use kasa_agents::transcript` 로 옛 경로 유지), `transcript/signals.rs`는 정상 종료·중단 구분과 Codex 질문 호출/접수/답변 추적
- `crates/kasa-agents/src/codex_children.rs` — Codex 하위 작업의 생성·후속 작업·중단·완료 기록을 증분으로 읽는다. 전용 일꾼이 파일을 읽고 보드는 캐시만 받아, 부모가 플랜·대기 상태여도 실제 하위 작업 목록을 폰에 보낸다.
- `chat_view.rs` — 학생 pane 「그려서 보기」(⋮ 메뉴, PC. 반대는 「풀스크린으로 보기」). 위는 기록에서 편 claude classic 꼴 대화, 아래는 진짜 화면 바닥(스피너·입력칸·상태줄·선택지 창, `bottom_region`)을 붙인 격자(`chat_frame`)를 지어 터미널 합성기에 넘긴다 — 키는 학생 TUI 로 가고 휠·PgUp·접힌 줄 누름·선택 복사만 이 보기가 받는다. 바닥을 못 찾는 판은 진짜 터미널. 자식: `chat_view/bottom.rs`(진짜 화면 바닥을 칸 폭으로 다시 짓기 — 원본 폭이 다른 거울, 문단 이음은 `kasa_bridge::reflow`) · `chat_view/classic.rs`(대화 줄 짓기 — classic 렌더러의 요소·글리프·색·들여쓰기 그대로, 덩이마다 칸 폭으로 펴 두고 바뀐 것만 다시) · `chat_view/history.rs`(기록 처음부터 읽기와 무게 걷기, 그려서 보기는 끝 쪽부터 한 쪽씩 — 위로 올리면 앞 쪽, 거울은 원본 `/transcript-raw?history=1&page=1`) · `chat_view/parse.rs`(jsonl·rollout → 대화 칸, 폰 `mobile/lib/conversation.dart` 와 같은 규칙, 화면 선택지 판독) · `chat_view/select.rs`(문서 좌표 고르기·글만 복사·⇧ 화살표 늘이기·⌥↑↓ 내 말 뛰기·입력칸 누름 커서 옮기기)·`chat_view/scrollbar.rs`(대화 줄 마지막 칸의 스크롤바 — 끌기·홈 누름)
- `bridge.rs` — bg SendMessage 브리지(teammate 플래그 유실된 detach 세션 인박스를 `claude attach` pty 로 직접 주입)
- `stream.rs` — 제거된 데몬 스트림 프로토콜에서 남은 GUI 뷰 타입(`DockedView`/`PaneStatusView`)
- 엔진·협업 크레이트(카사라이트·`kasa tui` 가 git rev 로 함께 쓴다, 설계 `docs/terminal-engine.md`):
  `kasa-screen`(셀·행·ScreenUpdate·ANSI·리플로우·칸 배치·웹 grid 프레임 `wire` — kasa-bridge 가 재수출) ·
  `kasa-collab`(보드 수집기 `board_service`·tell 장부 `tell_service`·칸 열쇠 `surface_keys`·기계 id `identity`·GUI 없는
  호스트용 tell 전달 `delivery`·GUI 없는 호스트의 claude 훅 설치 `hooks`. 기기 명부·관문·원격 칸은 호스트가 `env::CollabEnv` 로 꽂는다 —
  본판은 `kasa_http::install_collab_env`, 소비자는 kasa-collab을 직접 참조) · `kasa-agents`(대화 기록 읽기 · 설정·학생 드롭다운·폰이 쓰는 Claude 모델 목록 `claude_models` — CLI 초기화 응답에서 받는다) · `kasa-acp`(ACP 클라이언트 — 어댑터를 띄워 이벤트로 부린다, `docs/acp.md`) · `kasa-lua`(init.lua·`do` 스크립트의 Lua 런타임, `docs/lua.md`) ·
  `kasa-socket::cli`(`kasaterm-cli` 본체 — 바이너리와 `kasa tui` 멀티콜이 부른다)
- `kasa-host` — 창 없는 카사텀(설계·소켓 계약 `docs/kasa-host.md`). `lib.rs`(세션 표·메서드) · `server.rs`(유닉스 소켓) ·
  `keys.rs`(키 이름 → 바이트)
- `pty_holder.rs` — 기본 켜짐(검증 실행·시험은 꺼짐, `KASATERM_PTY_HOLDER`): 로컬 칸의 PTY 를 앱 밖 프로세스(같은 실행 파일 `--pty-holder`)가 쥔다.
  앱 쪽은 칸 띄우기(`start_local`)·재시작 복원(`reattach`)·저장(`saved_id`)·버전 전환(`current_holder`)·죽음 판정
  (`holder_lost`), `pty_holder/holder.rs` 는 쥐는 프로세스 본체(0600 제어 소켓·`kasa_http::spawn_term_ws_server`·`export`/
  `--take-over` fd 넘기기·`attach` 화면 스트림). 붙는 길은 제어 소켓 `attach` → `kasa_pty::PtySession::start_held_stream`
  (쥐는 쪽은 `attach_sink`, 옛 쥐는 프로세스면 `kasa_remote::remote::connect_held` → `start_held`), 넘겨받는 길은
  `PtySession::adopt_live`. 쥐는 프로세스가 죽은 칸을 같은 자리에 다시 세우는 것은 `session/held_revive.rs`(꼬리는 재시작 복원과
  같은 `session/restore.rs` 의 `relaunch_saved`). 붙은 칸의 API 중계와 앱 쪽 곁 기록(`/held-api/*`)은
  `kasa-students/src/proxy/held.rs`. 통로는 `pty_holder/conn.rs`(유닉스 소켓·Windows 파이프 이름), Windows 는
  `pty_holder/pipe.rs`(현재 사용자 전용 overlapped named pipe·입력 파이프 `DuplicateHandle`)와 `kasa-pty/src/conpty.rs`(입력
  파이프를 넘길 수 있는 ConPTY, `HostPolicy::shared_input`). 계약·측정 [pty-holder.md](pty-holder.md)
- `kasa-pty/src/state.rs` — `PtySession` 의 필드 한 곳, 책임별 `impl` 은 `state/` 자식: `lifecycle`(띄우기·입양·닫기) ·
  `reader`(읽기 스레드) · `vt`(파서·답장) · `grid`(격자 → 행·ANSI) · `screen`(읽기·구독) · `viewport`(크기의 주인) ·
  `input`(쓰기 관문) · `blocks`(OSC 133) · `inline`(OSC 1337·kitty) · `program_status`(OSC 7501 질의 답·칸별 상태 기록 —
  `app/kasaterm/src/agent_state.rs` 의 판정이 맨 먼저 읽는다) · `process`·`agents`(프로세스·에이전트 감지) ·
  `foreground`(칸 전경 프로그램 낱말 — 사이드바 아이콘과 `/term/panes` 의 `program`) ·
  `registry`(세션 등록부). 상세 지도는 `state.rs` 머리말이 정본. 칸 이벤트 허브(명령 끝·셸 끝·폴더·알림)와 `pane.events` 답은
  `kasa-pty/src/events.rs`, CLI `events`·`wait`·`launch --wait` 는 `kasa-socket/src/cli/pane_wait.rs` — [pane-events.md](pane-events.md)
- `kasa-http/src/http.rs` — 호스트 HTTP 서버. `http/router.rs` 가 모듈마다의 `routes()` 를 한 표로 합치고 공통 레이어
  (`kasa-device/access/auth`)를 두른다. 자식은 기능별: `socket`(`/term/ws`) · `term_*`(웹 터미널) · `sessions`·`panes`·`pane_read`(세션·칸) ·
  `collab`(보드·tell) · `migrate` · `files` · `git_api` · `settings` ·
  `machine_proxy` 등. 상세 지도는 `http.rs` 머리말이 정본
- 호스트 역할 분리(층·의존 그림은 `docs/workspace.md`):
  `kasa-device`(기기 계정·업링크·폰 입구·Claude 계정 슬롯), `kasa-gateway`(관문과 `kasa-relay`),
  `kasa-identity`(공용 OAuth·계정·봉인 자격), `kasa-remote`(원격 칸·포트·화면·레포 전송),
  `kasa-browser`(브라우저 URL 도착 기기·폰 명령 중계),
  `kasa-students`(학생 디스패치·팀·스케줄·작업), `kasa-characters`(캐릭터·페르소나),
  `kasa-git`(Git 상태·작업·감시),
  `kasa-wire`(화면 전송 형식·피드), `kasa-backend`(독립 Backend), `kasa-serve`(`kasa-serve-web` — 웹뷰 받침과 ssh 주소로 붙는 기기의 서버, [ssh-connect.md](ssh-connect.md)).
  `kasa-http`는 이 표면들을 같은 HTTP 경로로 합친다. 학생 디스패처 정본은 `crates/kasa-students/src/dispatch.rs`다.
- 기기 화면 거울 — `kasa-remote/src/screen_mirror.rs`(소켓·ack 창 2장·뜨는 박자, 앱이 꽂는 `Source`)·`http/screen.rs`(`/screen/ws` — 폰.
  PC 는 화면 칸), `kasa-cast-host/src/jpeg.rs`(macOS `CGDisplayCreateImage`·
  Windows `StretchBlt` 줄여 뜨기·JPEG)·`kasa-cast-host/src/input.rs`(조작 넣기 — macOS CGEvent·손쉬운 사용 권한, Windows `SendInput`). PC 입구는 사이드바 기기 메뉴 「화면 보기」(`machinescol.rs open_screen_mirror`),
  폰은 `mobile/lib/screen_session.dart`·`screens/screen_mirror.dart`(허브 기기 머리글 모니터 단추). 계약 [screen-mirror.md](screen-mirror.md)
- 화면 스트림(하드웨어 영상) — 계약·흐름은 `crates/kasa-cast`(카사넷 `kasa/screen/1` 틀·보내기·보기·소리 허브, `Capture`), 앱 프로세스에 꽂는
  자리는 `kasa-remote/src/screen_stream.rs`(입구·`serve_ws`·base 로 보기)·`kasa-device/src/kasanet.rs`(입구 `SCREEN_ALPN`·`connect`·`screen_capable`).
  OS 부분은 `crates/kasa-cast-host`(macOS: `capture.rs` SCK·`codec.rs` VT 압축·풀기·`host.rs` 보내는 세션과 정지 화면 다듬기·`scroll_probe.rs` 검증 스크롤;
  Windows: `win.rs` DXGI 복제(입력 데스크톱 따라가기)·MF 하드웨어 압축·`win_agent.rs` SYSTEM 화면 도우미 서비스와 파이프(UAC·잠금 화면, 설치기 `wix/main.wxs` 가 서비스 등록)·`win_view.rs` MF 풀기와 D3D11
  공유 텍스처·`annexb.rs` Annex-B↔길이 머리 NAL; 소리 `audio*.rs`·스피커 끄기 `source_mute.rs`). 보기 하나는 `crates/kasa-castview` 다 — `view.rs` 풀기 일꾼·
  `input.rs` 조작 판정(누름·휠·키·한글·맥→Windows 키 자리)·`paint.rs` 장·「조작」·HUD·키 메뉴(글자는 `Canvas`)·`audio.rs` 「소리」 알약. 본 앱 `screen_stream/` 은
  그것을 칸 탭으로 쓴다 — `pane.rs` 화면 칸 여닫기·`input.rs` 어느 보기로 갈지·`window.rs` 별도 창·`desk.rs` 「화면 보기」를 보기 앱으로 넘기기. 따로 띄우는
  보기 앱 KasaDesk 는 따로 된 저장소 [2rami/kasadesk](https://github.com/2rami/kasadesk)다(`net.rs` 보기 앱 키 노드·`roster.rs` 본 앱 명부와 지난 명부·`desk.rs` 창과 입력·`scene.rs` 고르기 방 — 배치·카메라·광선 판정·이름표·다가가기·`scene/` wgpu 방·모형·셰이더·`update.rs` 업데이트·
  `ipc.rs` 하나만 띄우기·`account.rs` 관문 계정 로그인·기기 목록·등록·`login.rs` 로그인 판·`rig.rs` 리그 손잡이,
  [screen-service-split.md](screen-service-split.md) 「보기 앱」). 폰은 `/screen/ws` 영상 방식(`screen_stream::serve_ws`)을
  `mobile/lib/screen_video.dart`·`ios/Runner/ScreenVideo.swift`(VT 풀기 → `FlutterTexture`)로 본다. 칸 탭은
  `PaneContent::Screen`, 연결은 `App.screen_views`. 계약·실측 [screen-stream.md](screen-stream.md)
- `kasa-wire/src/terminal_wire.rs` — PC 터미널 미러의 협상된 무손실 압축·64KiB 해제 상한. `http/socket.rs`가 보내고 `remote.rs`가 VT 파서 앞에서 푼다. 이전 버전 연결은 원문 바이트를 유지한다.
- `kasa-device/src/access/claude_account/live_limits.rs` — Claude 사용량의 실시간 몫. 관측은 세 갈래다: 캡처 프록시(`kasa-students/src/proxy.rs`, 붙은 칸은 `proxy/held.rs` 의 곁 기록 `head`)가 `/v1/messages` 응답의 `anthropic-ratelimit-unified-*` 헤더를 Bearer 지문별로 남기고(경고선을 넘은 창만 실린다), 칸의 mod 측정(`claude_mod` 의 `usage`, 상태줄 `rate_limits` 와 같은 값)이 경고선 아래 5시간 창까지 그 칸이 프록시로 보낸 Bearer 에 묶이며, `peer_loop` 가 협업 판이 닿는 다른 기기와 `/claude-usage/live`(계정·조직 UUID 별, 토큰 없음)로 주고받는다 — 이 기기에서 새 관측을 보면 그 자리에서 밀고(POST), 15초마다 당겨 와(GET) 막 켜진 기기도 맞춘다. `/claude-usage`(`claude_account.rs`)는 같은 계정의 창마다 가장 새 관측을 `oauth/usage` 값에 덧입히고, 초기화 시각이 지난 창은 쓰지 않는다. 관측이 3분 안이면 상류 캐시를 5분으로 늘려 429 를 줄인다. 앱 폴러는 새 관측에 그 자리에서 깨어(`wait_dirty`) `?cached=1` 로 가진 값에 관측만 덧입혀 받아 다시 그린다 — 상류·토큰·키체인은 정기 조회 몫이다.
- `kasa-students/src/claude_mod.rs` — claude 안에 실린 연결 mod(`collab-hooks/claude-mods/kasaterm-bridge`)가 loopback HTTP(`/claude-mod/*`)로 알린 사실의 저장소: 칸별 턴·압축·승인·질문·사용량·백그라운드·활동, 승인 요청 브로커(원격 결정·감사 기록), tell 받은편지함, 바뀐 순간의 상태줄(`status_overlay` — 엔진이 다시 그릴 때까지만). 사실은 그 칸에 지금 도는 claude 가 hello 를 보낸 그 pid 일 때만(`live`) 정본이다. 계약 `docs/claude-mod-bridge.md`
- `kasa-http/src/http/claude_hooks.rs` — 연결 mod 가 넘긴 세션·프롬프트·도구 사건에 앱이 답하는 창구(`/claude-mod/hook`). 규칙은 `kasa-socket` 에 있다: 파일 잡기 `claims`, 패턴 뒤 옵션 `pkill`, 칸 명부 `roster`, ultracode 표식 `ultracode`
- `kasa-http/src/http/codex_claims.rs` — Codex 기록의 `FileChange` 를 읽어 고친 파일을 잡아 두고, 남이 잡은 파일이었으면 양쪽에 알린다
- `tell_delivery.rs` — 안전한 tell 의 이 기기 배달: 대기열에서 칸을 골라 신원을 증명한 뒤 빈 입력창·쉬는 칸·3초 입력 없음을 확인해 붙여넣고 Enter(mod 칸도 같다). 한 칸에는 앞 쪽지가 받아들여진 뒤 하나씩. 계약 `docs/tell-protocol.md`
- `agent_state.rs` — pane 상태의 **정본**: `AgentState`(Idle/Working/Compacting/Waiting/Error) 를 훅 턴 경계·기록 턴 경계·attention·명부(`agents --json`)·PTY 박동에서 `resolve` 하는 순수 함수 + `StateHub`(App.collab.hub, PtyBackend 와 Arc 공유, 250ms 메모). 헤더 바·사이드바·미니맵·보드·펫·스프라이트가 전부 이것을 읽는다. mod 칸은 `claude_mod::live` 가 정본이라 `resolve_module` 이 바로 판정하고 화면·기록 턴·명부·Enter 다리는 쉰다(`input.rs` 화면 스캔도 그 칸은 건너뛴다). **화면은 둘째 눈**(`ScreenSigns`: 살아 있는 스피너·승인 위젯·끊김 문구) — 정본(훅·기록·명부)이 없거나 어긋날 때만 판정을 바꾼다(조용한 열린 턴 6초 조기 닫기, 훅 죽었는데 도는 스피너, 훅 없는 하네스, 승인 위젯, 끊김). 화면으로 정본을 **대체**하지 마라. Codex의 기록된 열린 턴은 압축·도구 대기 중 출력 공백으로 닫지 않고, 완료·중단 기록과 하네스 종료를 따른다. 닫힌 턴도 남은 스피너 프레임으로 다시 열지 않는다. OSC 7501 보고가 있으면 그 뜻이 먼저다(`resolve_reported`) — 단 Claude Code 는 배경 작업을 연 턴을 닫아도 루트를 working 으로 두고 작업을 자식 기록으로 달아, 자식이 돌고 훅·기록·mod 가 턴이 닫혔다고 하면 쉼(점선)으로 본다
- `board_digest.rs` — 모든 기기 보드 스냅샷(`collab.snapshot`)의 요약: 사람 차례·하는 중·끝 수와 사람을 기다리는 학생. 사이드바 학생 줄·상태 피드(`overlay.json`)가 쓴다. 보드 판은 걷었다(나쵸 대화·작업은 나쵸 독립 앱)
- `room_row.rs` — 방 이름 줄과 칸 하나의 자리·그림(이 기기·다른 기기 공용). `sidebar_menu.rs` — 이름 줄 메뉴의 종류·순서·숨김과 자리 계산(settings.json `sidebar_menu_order`·`sidebar_menu_hidden`).
- `sidebar_pulse.rs` — 숨긴 칸 꼬리 줄과 학생 줄 사정(모든 기기 보드의 사람 차례·작업·끝). 수는 `board_digest.rs`(원격 거울 줄 제외)를 백그라운드로 3초마다 읽고 펫 현황판에도 적는다.
- `sidebar_navigation.rs` — 기기 머리·원격 방의 배치와 클릭. `sidebar_navigation/devices.rs`는 이름 줄(기기 고르기·메뉴)과 기기 줄·저장·가장자리 스크롤, `device_order.rs`는 표시 순서와 삽입 위치 계산, `device_probe.rs`는 이벤트·저장 복원 리그를 맡는다. `room_cards.rs`는 방 숨김·펴짐·복원과 인덱스 재배치, 다른 기기 칸 숨김을 관리한다. `hidden_devices.rs`는 기기 숨기기와 목록 끝 「숨긴 기기 N」, `hide_probe.rs`는 그 리그다. 로컬 방은 `session/sidebar.rs`가 같은 기기 위치를 사용한다.
- `version.rs` — 지금 버전과 피드 최신 버전 견주기, 계정 메뉴 버전 번호 줄의 업데이트 입구(`update_entry`: Sparkle·Windows 자체 받기·없으면 릴리스 페이지). 여러 기기 패치 릴리스 계획·추적은 앱 밖 `tools/release/`(fastpatch=계획·CLI, backend=실제 단계, nacho=승인 소비·재개, deps=도구 고르기, devices=기기 받기 계획, proc=명령·HTTP 실행기) — `docs/fast-patch-release.md`
- `native_device_account.rs` — 설정 「계정」의 KASA 계정(로그인·Google·GitHub 연결·선택). 자식 `native_account_profile.rs` 는 얼굴 줄(프사·닉네임)·「로그인 방법」·아이디·비밀번호 바꾸기, `native_work_permissions.rs` 는 설정 「계정」에서 여는 PR 요청 확인 창. 관문 쪽은 `kasa_http` 의 `gateway_profile.rs`(`/relay/profile`)·`device_profile.rs`(이 기기 호출) — `docs/account-oauth.md` 「Profile」
- `decision_sheet.rs` — 본창에 붙는 결정 시트(맥 `NSAlert`): 단추 0 이 주 동작, 1 이 Return 을 받는 기본 동작. 금고 확인(`native_login_vault.rs`)과 터미널 권한(`terminal_permissions.rs`)이 부른다. 학생의 키체인 요청은 소켓 `op.secret`(socket.rs, 칸은 소켓 상대 pid 로) → `kasa-device/src/op_approval.rs` — `docs/secret-touchid-approval.md`
- `native_login_vault.rs` — 카사브라우저 설정 「동기화」의 확인 단추(`POST /browser-sync/ask`)를 카사텀 창 확인 시트로 묻는 자리. 상태 한 장은 `kasa-device` `browser_sync::display` 가 `sync.state.put` 으로 보낸다 — `docs/browser-sync.md` 「브라우저 설정 페이지」
- `win_sheet.rs` — Windows 결정 시트(맥 `NSAlert` 시트 자리): 본창에 붙은 소유 창, 고정폭 원문 칸·[주 동작][기본 동작], Enter=기본·Esc=결정 없음. `decision_sheet.rs` 의 `cfg(windows)` 가 부른다 — 값은 `docs/design.md` 「결정 시트」
- `update_card.rs` — 새 버전 카드(오른쪽 아래): 업데이터가 `post` 한 단계를 그리고 단추를 돌려준다. `update_notice.rs` 는 앱 쪽 — 카드 단추를 업데이터에 넘기고, 끊길 일을 재고, 업데이트 리그 누르기·캡처. 맥은 `macos_sparkle.rs`(Sparkle 사용자 드라이버), Windows 는 `win_update.rs`(받기·EdDSA 확인·MSI 도우미)와 `win_sparkle.rs`(정식 피드·확인 주기) — `docs/automatic-preview-updates.md`
- `app_restart.rs` — 앱 재시작 계획용 사실을 GUI 스레드에서 잰다(바쁜 학생·미저장 편집기·자기설치 예정). 계약·도우미는 `kasa_socket::app_restart`, 절차 `docs/app-restart.md`
- `crates/kasa-socket/src/disk_guard.rs` — 디스크 지키기 본체: 지키미 스레드(`spawn`, 1분마다 `statfs`, 정기·문턱 아래 정리, 큰 곳 `du`, 알림 판정 `next_alert`), 설정(`Config`)·값(`status`·`snapshot`)·다른 기기 값의 같은 판정(`Status::alert_step`). 정리 한 바퀴는 `disk_guard/prune.rs`(때 `Schedule`·계획 `plan`·다시 재기 `run_in`·`run_pass`), 찾기·지우기 가드는 `disk_guard/outputs.rs`, 쓰는 중 판정(`ps -E`·`lsof`)은 `disk_guard/in_use.rs`. 앱(`disk_warning.rs`)·HTTP `/term/disk`·CLI `kasaterm-cli disk`(`cli/disk.rs`)가 같이 쓴다 — [disk-guard.md](disk-guard.md)
- `app_update.rs` — 앱 업데이트 창구의 이 기기 쪽: 수락(나쵸 승인·지금 사실), 받기·확인·준비·적용 스레드(한 번에 한 작업), 부팅 표식. 계약·검증·도우미는 `kasa_socket::app_update`, 절차 `docs/app-update.md`
- `machinescol.rs` — 기기 절의 재료(`refresh_machines_col`, `machines::snapshot` 을 기기·방 줄로)와 이사·화면 보기 동작, 하단바 기기 연결 요약. 끊긴 기기의 이유·마지막으로 닿은 때·연결 기록 글도 여기서 짓는다 — 판정과 기록 본체는 `kasa-device/src/machines/link.rs`([machine-link.md](machine-link.md))
- `mirror_follow.rs` — 원본 격자는 마지막으로 만진 쪽을 따른다(tmux `window-size latest`). 다시 그릴 수 없는 거울(`mirror_needs_source`)만: 사람 손(키·IME·왼클릭·SGR 누름·확대)이 닿거나 보기 시작하면(`ViewHold` — 1.2초 판정 유지, 안 보면 놓고 되찾기면 비킨다) `remote::touch_source` 로 원본을 그 칸 크기로 잡고, 원본 칸을 만지면 `reclaim_viewer_sizes` 로 되찾는다. 비켜 선 거울은 창 초점·창 위 포인터(`reclaim_by_pointer`, 기다림·다툼 판정)·잠깨기(`wake_watch`)·「다른 기기 크기」 표시(`paint_badge`·`mirror_badge_click`)로 되찾는다. 리그 탐침은 `mirror_reclaim_probe.rs`. 잡기 전 거울은 `mirror_view` 가 뷰어 쪽에서 다시 접는다. 호스트가 `viewport_latest` 를 모르면(이전 버전) 확대 때만 키우는 옛 규칙(`layout.rs fit_zoomed_mirror`). 폰까지 묶은 칸 크기 규칙은 `docs/webterm-handoff.md` 「원본 크기는 쓰는 쪽이 쥔다」
- `mirror_render.rs` — Claude·코덱스 PC 거울은 풀스크린(원본 TUI)으로 시작한다. `MirrorKind`는 보기 전환과 크기 제어 판정에 쓴다. 그려서 보기는 ⋮ 로 고른 칸만 `ChatViews::panes`에 든다. `pump_mirror_views`는 원본 터미널을 보는 칸만 `mirror_follow`에 넘긴다. 계약은 `docs/mirror-render.md`.
- `shell_cd.rs` — 셸을 다른 폴더로 옮긴다: 왼쪽 파일트리 칼럼의 폴더 줄 `>_` 단추·우클릭 「셸을 이 폴더로」·트리 위 「..」(`cd_active_shell`), 다른 기기가 부르는 `POST /term/cd`(`kasa_http http/term_files.rs` → `Backend::surface_cd`). 놀고 있는 셸만(`transfer_endpoints::idle_shell`), 다른 기기 칸은 그 기기가 판단한다.
- `trust_prompt.rs` — claude 폴더 신뢰 화면 자동 통과. 화면 펌프(`pump_pty_screens`)가 후보 pane 을 적고 GUI 틱이 판정한다: claude pane·입력 조용·한글 조합 아님일 때만, 초점이 No 면 아래 화살표 한 번, Yes 면 Enter 한 번(같은 화면에 반복 없음). 신뢰 선탑재는 `kasa_socket::claude_trust`(claude shim 이 `kasaterm-cli claude-trust "$PWD"` 로 부름)
- `own_room.rs` — 이 기기 방 지키기: 현지에 세울 칸(셸·학생·연결 칸)의 기준이 다른 기기 방의 보기 창이면 이 기기 방으로 옮기고(`own_spawn_host` — 섞이면 그 방이 통째로 「이 기기」 절로 넘어가 저쪽 학생이 이쪽 학생처럼 보인다), 자기 칸이 0 이 되면(닫기·이사·미러만 복원) 이 기기 셸 방을 하나 세운다(`keep_own_room`, 1초 틱)
- `lid.rs` — 맥북 덮개와 화면 판독(닫혔나·잠들었나). 메모의 「덮을 때」 알림과 저절로 다시 켜기가 본다. 없앤 「덮어도 마저 하기」가 남긴 잠자기 막음·감시는 `kasa_socket::lid_away::retire` 가 켜질 때 한 번 걷는다
- `session_end.rs` — Windows 세션 끝(로그오프·끄기·다시 시작)을 숨은 최상위 창으로 받는다(winit 은 WM_QUERYENDSESSION 을 안 넘긴다). 받으면 `kasa_socket::session_end` 플래그로 주기 폴러(claude 명부·git 패널·사용량 curl·netstat)를 멈추고, 칸이 살아 있을 때 복원 스냅샷·창 틀을 저장한 뒤 그동안 다른 저장을 막는다. 끄는 중 띄운 자식의 0xc0000142 오류 창은 `main` 첫 줄의 오류 모드(`quiet_loader_error_boxes`)가 막는다
- `frame_pace.rs` — 몰려오는 그리기(PTY 출력 끝·`RedrawRequested`, `render_frame_paced`)를 화면 주사율 이상은 한 장으로 합친다. 미룬 그림은 `frame-pace` 스레드가 주기 끝에 `UserEvent::Redraw` 로 깨워 반드시 그린다. 사람 동작 직후·캡처·하네스는 `render_frame` 을 그대로 불러 미루지 않는다. 손 뗀 배경 애니는 사람이 어디 있는지(`Presence` — 카사텀 앞·다른 앱·창 가려짐)에 따라 두 주기·30장 안팎·4장으로 그린다
- `turn_probe.rs` — 이벤트 루프 한 바퀴의 메인 스레드 시간. 1초 넘는 바퀴는 늘 `[stall]`, `KASATERM_PROFILE` 이면 클릭 바퀴·50ms 넘는 바퀴도, `KASATERM_LAG_PROBE` 면 이벤트가 처리되기까지 줄 선 시간을 `[lag]` 로 찍는다
- `stall_dump.rs` — (Windows) 바퀴가 10초 넘게 안 끝나면 감시 스레드가 그 순간의 미니덤프를 `%LOCALAPPDATA%\kasaterm\stall-dumps`(검증 실행은 임시 폴더)에 남긴다. 최근 5개만 둔다. `KASATERM_STALL_DUMP_MS` 로 문턱, 검증 실행의 `KASATERM_TEST_MAIN_STALL_MS` 로 일부러 멈춤
- `input_trace.rs` — 키 발자국: 창이 받은 키와, 어디로도 안 갔으면 그때 앞을 가린 화면을 `kasa_pty::input_trace` 고리(메모리, 4000줄)에 올린다. 쓰기는 `send_bytes_to_surface`·PTY 관문(tell 이 붙든 키)·거울 송신·tell 붙여넣기/Enter·100ms 넘는 바퀴가 같은 고리에 남긴다. 글자는 종류만. `kasaterm-cli input-trace [초]` 로 꺼낸다
- `shell_loading.rs` — 이 기기 셸이 첫 프롬프트(OSC 133 `prompt_end`)를 내기 전 0.4~15초 동안 창 제목·탭 이름·Alt 카드 자리에 「◐ pwsh 준비 중」. 켜진 시각은 `TerminalPane.started`(첫 화면 갱신이 닿을 때 적는다)
- `agent_transitions.rs` — 실제 PTY·세션별 알림 관찰자와 상태 전이 순수 함수. 끝남은 폰 푸시와 같은 판정 `kasa_agents::ring`(정상 종료가 백그라운드·예약 없이 5초 유지, 사람이 시킨 말 뒤의 첫 끝만 사람을 부름)이고, 질문은 호출 ID별 한 번이다. 탭 선택이나 조용한 idle 전이는 완료가 아니다. 데스크톱 알림·토스트·펄스와 이 기기 칸의 폰 푸시는 `chrome.rs apply_transition_event` 한 곳에서 같은 말(`ring::finished`·`ask`, 본문은 학생의 마지막 답 글 첫머리)로 낸다. 다른 기기 칸은 `RemoteObserver` 가 원본의 `response_end`(`kasa_socket::backend::ResponseEnd`, `/term/panes`)를 새 machines 세대에서만 같은 규칙으로 보고, `chrome.rs pump_remote_completions` 가 거울 칸이나 원격 목록 읽지 않음(`MachinesColState.done_marks` → `sidebar_navigation`)으로 옮긴다

새 App 메서드 추가 시 도메인 맞는 모듈에. 다른 모듈/crate root 에서 호출되면 `pub(crate)`. 상세 [[reference_kasaterm_main_module_split]].

- `program_resume.rs` — 셸 칸 프로그램 재시작 복원: 설정 규칙(`program_resume`, 기본 꺼짐)·저장(`saved`)·복원 판정(`plan_saved`)·고르기 화면 미리 보기·주인 끝남 정리(`refresh_program_resume`). 감지 규칙은 `program_resume/detect.rs`, OSC 7577 받기는 `kasa_pty` `state/resume.rs`, 실행은 `kasaterm-cli resume-exec`(`kasa_socket::resume_exec`). 정본 `docs/program-resume.md`.
- `restore_picker.rs` — 복원 선택 상태·키보드와 방·탭 상세 목록. `restore_picker/welcome.rs`는 작은 얼굴 카드·페이지 이동·작업 미리보기를 그린다. `session/restore_selection.rs`는 저장 정보의 표시 모델, `session/local_restore.rs`는 선택한 탭의 배치 재구성과 미선택 작업의 보류 기록을 맡는다.

- `design_study.rs` · `design_study/style.rs` — 전면 개편 A/B/C 네이티브 비교 시안. 격리 검증 환경에서만 진입하며, 페이지·색·선택 값은 메모리에만 두고 실제 설정이나 세션에 반영하지 않는다.

- `native_controls.rs` · `native_layout.rs` — 글리프 실측 버튼·공통 필드·패널과 내용 너비/줄바꿈 배치. `gpu.rs`의 `ChromeTextMetrics`로 실제 글자 영역을 가운데에 맞추며, `native_controls/probe.rs`는 격리 실행에서 글꼴·배율별 GPU 결과와 버튼 경계를 검사한다.

- `links.rs` · `links/scan.rs` — 실제 터미널 셀 기준 URL·파일 경로 범위와 수정키 클릭, 로컬/원격 파일 열기. `links/hidden.rs`는 거울 Codex 칸의 숨은 파일 링크 이름을 원본 대화 기록에서 찾는다. `links/tests/mirror.py`는 원본·거울 리그 둘로 거울 칸의 수정키 파일 링크와 마우스 보고를 잰다. `links/probe.rs`는 격리 화면의 좌표·글자 클릭을 검사한다. `inline_image.rs`는 GUI 초기화 전에 처리하는 Kitty 이미지 출력이며 `imgopen`의 기본 경로다.

- `inline_result.rs` — CLI가 공통으로 출력하는 이미지 표시 블록·내용 해시 PNG 캐시·행별 클리핑. `inline_image.rs`의 도구 출력과 `terminal_scene.rs`의 실제 그리기를 연결하며 Claude/Codex 래퍼는 필요한 지침을 찾는 짧은 안내를 전달한다.

- `mobile/lib/inline_result.dart` — 대화의 등록 이미지 블록 파싱·원본 기기별 인증 이미지 읽기. 저장소 경로와 ID 검사는 `kasa_socket::inline_results`, HTTP 창구는 `http/files.rs`가 공유한다.

- `mobile/lib/file_link.dart` — 대화·터미널 링크의 원본 기기 경로 해석과 파일 열기. `Server.resultFileBytes`가 인증된 파일을 받고 `ios/Runner/AppDelegate.swift`의 Quick Look 다리가 임시 미리보기를 연다.

- `inline_result/remote.rs` — PC 미러 결과 이미지의 원본 기기 읽기·해시/치수 검증·로컬 캐시와 재시도. 렌더는 읽기를 예약하고 PNG가 준비되면 다시 그린다.
- `card_eye.rs` — 결과 카드 가림(기본 가림)·눈 단추·가린 그림 띠·누름. 폰은 `mobile/lib/inline_card_visibility.dart`.
- `inline_media/web.rs` — 웹 카드 등록: 쪽 제목·`og:image` 대표 그림을 받아 `.url` 원본으로 등록한다.
- `kasa-http/src/pdf.rs` — PDF 카드의 쪽 그림(hayro, 순수 Rust). 등록 때 첫 쪽·쪽 수(`probe`), `/term/inline-media/page` 와 이 기기 카드 미리보기가 같이 쓰는 등록 PDF 쪽 그리기(`registered_page`). 폰 쪽 보기는 `mobile/lib/screens/pdf_pages.dart`.
- `inline_result/load.rs` — `imgopen` 입력을 결과 그림으로: 비트맵·SVG 굽기·움직이는 그림 판별과 정지 그림 PNG의 `kasaterm-anim` 표식 쓰기·읽기. `inline_result/anim.rs` — 움직이는 결과 그림의 원본 받기(거울)·장 풀기와 메모리 상한, 창마다 텍스처 장 갈기(`Player`)와 이벤트 루프 만기.
- `preview_frame.rs` — 그림·영상 미리보기의 초기 1/4 크기, 제목줄 이동, 모서리 크기 조절, 화면 안 제한·취소를 공유한다.
- `sidebar_map.rs` — 칸 크기에 따른 얼굴·세션 이름·상태 표식(`Mark`) 배치. 로컬·원격·별도창이 같은 함수를 쓴다.
- `image_preview.rs` — 실제 인라인 그림 영역의 클릭·드래그 구분과 창별 미리보기. 워커 디코드·복사·저장, 클리핑된 히트 영역, 앵커 줌·팬·키보드 포커스를 공유하며 본창과 별도 터미널 창이 같은 상태를 사용한다.
- `native_settings/login_probe.rs` — 격리 화면에서 가짜 로그인 상태와 테스트용 클립보드 값으로 메뉴·버튼 붙여넣기를 검사한다. 실제 인증 코드나 시스템 클립보드를 읽지 않는다.

- `inline_media.rs`·`inline_media/cache.rs` — 음성·영상 표시 블록, 원본 기기별 메타데이터·썸네일 캐시와 스트리밍 재생 참조. `media_preview.rs`는 카드 안 재생(한 번에 하나)·크게 보기로 이어 틀기·저장과 큰 미리보기의 재생 조작, `media_preview/volume.rs`는 카드·미리보기의 공통 음량과 음소거 저장을, `media_preview/probe.rs`는 조작 관찰·볼륨 이벤트 검증을 맡는다. `media_player.rs`는 플랫폼 디코더·음성 시계·영상 프레임을 맡는다(macOS `media_player/macos.rs`, Windows `media_player/windows.rs`와 루프백 창구를 읽는 바이트 스트림 `windows_stream.rs`). 로컬 등록과 HTTP 읽기는 `kasa_socket::inline_media`·`kasa_http::http`에 있고, 재생용 루프백 Range 창구는 `kasa_remote::media_stream`이다. 계약은 [inline-media.md](inline-media.md).
- `mobile/lib/inline_media.dart`·`inline_media_bridge_io.dart`·`screens/media_player.dart` — 폰의 결과 카드·루프백 Range 전송·네이티브 재생. 원본 인증 경로로 필요한 512KiB 조각만 읽고 닫힌 소비자의 요청을 취소한다.
- `kasa-remote/src/shell.rs` — 카사셸([kasa-shell.md](kasa-shell.md)). 받는 쪽 `/shell/run` 이 칸 없이 셸을 띄워 잇고 `shell/log.rs` 가 누가 무엇을 돌렸는지 적는다. 보내는 쪽 `open` 은 CLI(`kasa-socket/src/cli/shell.rs`)가 붙을 루프백 문을 연다. 길이 안 열리면 CLI 가 `cli/shell/over_ssh.rs` 로 명부의 ssh 주소에 돌린다. 틀은 `kasa_socket::shell_wire`, 폴더 묶음은 `folder_tar`.
- `kasa-device/src/roster.rs` — 새 기기 허락과 믿는 기기 명단([device-join.md](device-join.md)). 서명은 `kasa-net/src/trust.rs`, 기다리게 하는 관문은 `kasa-gateway/src/gateway_roster.rs`, 앱 화면은 `app/kasaterm/src/join.rs`, 폰은 `mobile/lib/device_roster.dart`.
- 관문을 집 맥에 두는 구성은 [home-gateway.md](home-gateway.md)(`tools/kasa-gateway-home/`).
- `kasa-net/src/home.rs` — 곧장 안 이어지는 둘을 내 컴퓨터를 거쳐 잇는 본진([home-base.md](home-base.md)). 배선은 `kasa-device/src/kasanet/home.rs`, 될 만한지 재기는 `kasanet/fit.rs`, 앱 화면은 `app/kasaterm/src/home_base.rs`.
- `kasa-remote/src/share.rs` — 링크로 보기([share-link.md](share-link.md)). `share/lock.rs` 자물쇠, `scope.rs` 볼 수 있는 칸, `door.rs` 물을 수 있는 것, `live.rs` 붙은 폰. 바깥 문은 `kasa-net/src/door.rs`, 앱 쪽은 `app/kasaterm/src/share.rs`, 브라우저 쪽은 `mobile/web/share_link.js`·`mobile/share_wasm`·`mobile/lib/share_link*.dart`.
- `kasa-socket/src/guidance.rs` — 앱 연결 없는 `kasaterm-cli guide`와 칸에 까는 kasapane 스킬. 한국어(`skills/kasapane`)와 영어(`skills/kasapane-en`) 원문을 내장하고, 앱의 「언어」에 맞는 쪽에서 요청한 주제 하나만 출력한다. 개발 절차(`docs/develop.md`)는 싣지 않는다. 셰임이 이 스킬을 칸마다 싣고(claude `--plugin-dir`, codex 칸 홈 `skills/`), 늘 지킬 규칙(완료 보고·폰·다른 기기 학생)은 스킬 설명에 둔다. 실행 지침엔 말투만, 새 작업 브리프엔 보낸 학생 표식이 없을 때만 완료 보고 한 줄을 붙인다.
- `kasa-socket/src/cli/summon_place.rs` — 학생 소환의 작업방 선택. 원격은 기존 칸 주소(`--beside`) 또는 이름 붙인 새 방(`--new-room`)을 지정하고, 사람의 활성 방으로 임의 배치하지 않는다.

- HTTP 대화 기록 CPU·배포 최적화: [http-performance.md](http-performance.md), `crates/kasa-http/examples/transcript_http_bench.rs`·`scripts/bench-transcript-http.py`.

- `app_control.rs` · `kasa-socket::app_control` · `kasa-http::http::app_control` — 에이전트의 현재 앱 상태·실제 모니터 캡처·선택 복원·재시작과 자동 복원. 관측 revision을 GUI에서 다시 확인하고 기존 재기동 도우미를 공유한다. 계약은 [app-controls.md](app-controls.md).

- 앱 `summon_mix.rs` — 섞어 부르기가 비교할 이 기기의 Claude·Codex 칸 수와 막 골라 준 몫.
- `kasa-socket::agent_choice`·`cli/account_run.rs`·앱 `account_launch.rs` — 새 세션의 전체 Claude/Codex 계정 선택과 자식별 인증 경로, 같은 기기 복원 시 계정 유지. TUI·ACP·원격 소환이 같은 계획을 사용한다. 계약은 [agent-auto-accounts.md](agent-auto-accounts.md).
