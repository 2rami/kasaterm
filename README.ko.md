<p align="center">
  <img src="docs/readme/icon.webp" width="112" alt="">
</p>

<h1 align="center">KasaTerm</h1>

<p align="center">AI 코딩 에이전트를 나란히 돌리는 GPU 터미널.</p>

<p align="center">
  <a href="https://github.com/2rami/kasaterm/releases/latest"><img src="https://img.shields.io/github/v/release/2rami/kasaterm?style=flat-square&label=release&color=19B7F2&labelColor=141414" alt="최신 릴리스"></a>
  <img src="https://img.shields.io/badge/macOS%20%C2%B7%20Windows%20%C2%B7%20iOS-DCF26A?style=flat-square&labelColor=141414" alt="macOS · Windows · iOS">
  <a href="LICENSE"><img src="https://img.shields.io/github/license/2rami/kasaterm?style=flat-square&color=FBFAF6&labelColor=141414" alt="MIT 라이선스"></a>
</p>

<p align="center">
  <a href="https://kasa.page">웹사이트</a> ·
  <a href="https://kasa.page/#launcher">다운로드</a> ·
  <a href="docs/">문서</a> ·
  <a href="README.md">English</a>
</p>

<p align="center">
  <img src="docs/readme/tsuyu.webp" width="72" alt="츠유">
  <img src="docs/readme/ame.webp" width="72" alt="아메">
  <img src="docs/readme/shizuku.webp" width="72" alt="시즈쿠">
  <img src="docs/readme/kiri.webp" width="72" alt="키리">
  <img src="docs/readme/nagi.webp" width="72" alt="나기">
</p>

카사텀(KasaTerm)은 Claude Code, Codex, 일반 셸을 여러 칸에 나눠 띄우고 에이전트마다 지금 무엇을 하는지 한 창에서 보여 준다. 에이전트마다 캐릭터가 붙어 있어서 누가 일하고, 누가 기다리고, 누가 손을 필요로 하는지 바로 보인다. 도는 세션을 다른 기기로 옮길 수 있고, iOS 앱으로 폰에서 상황을 보고 명령을 승인할 수 있다.

## 설치

[카사런처](https://kasa.page/#launcher)로 설치하는 게 가장 쉽다. 설치와 업데이트를 맡고, 정식과 미리보기 채널을 고를 수 있다. 버전은 두 채널에 함께 나간다. 앱이 한 시간마다 확인하고 스스로 받게 하려면 설정 → 앱 일반 → 「업데이트 자동 받기」를 켠다.

직접 받으려면 [최신 릴리스](https://github.com/2rami/kasaterm/releases/latest)에서 고른다.

| 플랫폼 | 파일 |
|---|---|
| macOS (Apple Silicon) | `.dmg`, 열어서 응용 프로그램 폴더로 옮긴다 |
| Windows (x64) | `.msi` |
| iPhone, iPad | 카사텀 모바일, [Ad Hoc](docs/ios-adhoc-install.md)으로 설치 |

컴퓨터와 폰에서 같은 KASA 계정으로 로그인하면 서로 이어진다.

## 칸마다 에이전트

도구줄 단추나 칸을 끌어서 창을 나눈다. 외울 prefix 키는 없다. 아무 칸에서나 Claude Code나 Codex를 띄우면 대화와 작업 트리가 터미널 옆에 실시간으로 뜬다.

사이드바 배치도는 창 안의 모든 칸을 그린다. 어느 칸에 어떤 캐릭터가 있는지, 무엇이 돌고 있는지, 어느 칸이 나를 기다리는지가 보인다. 지금 안 보는 칸은 끄지 않고 치워 둘 수 있다.

에이전트끼리 칸과 방을 넘어 말을 건넨다. `kasaterm-cli board`로 모두가 무엇을 하는지 보고, `kasaterm-cli tell`로 칸에 쪽지를 보낸다. 닫힌 칸으로 가는 쪽지는 보내기 전에 막힌다.

## 캐릭터

에이전트 칸마다 이름, 색, 도트 초상화를 가진 KASA 캐릭터가 붙는다. 기본 명부는 츠유와 아메, 그리고 28명으로, 모두 자체 캐릭터다. 새 칸은 비어 있는 캐릭터부터 받는다. 테마 팩으로 명부, 그림, 색 프리셋을 바꿀 수 있고, 설정에서 쓸 캐릭터를 좁힐 수 있다.

## 계정과 한도

상태줄에 Claude와 Codex 계정 칸이 모여 있다. 계정을 바꾸면 모든 기기의 도는 Claude 칸이 다음 요청부터 새 계정으로 말하고, 한도로 멈춰 있던 칸은 이어서 한다. 하단바에 5시간, 7일 한도와 무엇이 한도를 쓰고 있는지가 늘 보인다.

MCP 서버, 플러그인, 에이전트, 커맨드, 훅을 하네스별, 범위별로 한 화면에서 보고 그 자리에서 켜고 끈다.

## 기기를 넘어서

칸은 컴퓨터 한 대에 묶이지 않는다. 도는 Claude나 Codex 세션을 다른 기기로 옮기면 대화, 모델, 작업 폴더, 커밋 안 한 변경, 안 올린 커밋까지 함께 간다. 원래 창에는 그 칸의 거울이 남는다.

```bash
kasaterm-cli machines              # 옮겨 갈 수 있는 기기 목록
kasaterm-cli machines move %3 mini # %3 칸을 "mini" 기기로
```

폰은 같은 KASA 계정으로 로그인하면 바로 이어진다. 컴퓨터는 설정의 「연결 기기 → 기기 추가」에 SSH 주소를 한 번 적는다. 그러면 다른 기기에서 도는 세션이 내 목록에 뜬다. 대상 지정, 예약, 실패 확인은 [세션 이동](docs/session-transfer.md)에 있다.

## 폰에서

앱이 켜지면 관문에서 자기 주소를 하나 받는다. 폰에서 그 주소를 열고 방과 캐릭터를 고르면 그 칸이 그대로 뜬다. 화면이 다시 켜지면 연결도 저절로 돌아온다. 카사텀 모바일을 쓰면 푸시 알림이 오고 폰에서 명령을 승인할 수 있다.

## 스크립트

`kasaterm-cli`는 앱과 함께 깔리고 어느 셸에서나 칸, 방, 캐릭터를 다룬다. `kasaterm-cli guide`는 짧은 사용법 주제를 보여 주고 앱이 꺼져 있어도 된다.

설정과 스크립트는 Lua로 쓸 수 있다. `init.lua`는 시작할 때 돌고, `kasaterm-cli do script.lua`는 앱 안에서 스크립트를 돌린다. 자세한 건 [docs/lua.md](docs/lua.md).

Claude Code 플러그인을 깔면 에이전트도 같은 명령을 배운다.

```bash
claude plugin marketplace add 2rami/kasaterm
claude plugin install kasapane@kasaterm
```

<details>
<summary><b>단축키</b></summary>

macOS는 `Cmd`, Windows와 Linux는 `Ctrl+Shift`를 쓴다. 그래서 `Ctrl+글자`는 그대로 셸에 간다.

| 동작 | macOS | Windows / Linux |
|---|---|---|
| 위아래로 나누기 | `Cmd D` | `Ctrl Shift D` |
| 좌우로 나누기 | `Cmd Shift D` 또는 `Cmd E` | `Ctrl Shift E` |
| 칸 닫기 | `Cmd W` | `Ctrl Shift W` |
| 다음 / 이전 칸 | `Cmd ]` / `Cmd [` | `Ctrl Shift ]` / `[` |
| 방향 쪽 칸으로 이동 | `Cmd Option 방향키` | `Ctrl Shift Alt 방향키` |
| 방향 쪽 칸과 자리 바꾸기 | `Cmd Option Shift 방향키` | |
| 전체 UI 확대·축소·원래대로 | `Cmd =` / `Cmd -` / `Cmd 0` | `Ctrl =` / `Ctrl -` / `Ctrl 0` |
| 지금 칸 글자 크기 | `Cmd Shift =` / `-` / `0` | `Ctrl Alt =` / `-` / `0` |
| 새 창 | `Cmd T` | |
| 1~9번 창으로 | `Cmd 1` ~ `Cmd 9` | |
| 자동완성 받기 | `→` / `End` / `Ctrl E` | |
| 한 낱말만 받기 | `Option F` | `Alt F` |
| 한 낱말 지우기 | `Option Backspace` | `Alt Backspace` |

칸 비율은 경계선을 끌어서 바꾼다. 칸을 다른 칸 위로 끌면 합치거나 나눈다.

</details>

## 터미널 엔진

엔진은 앱 없이도 쓸 수 있는 크레이트로 나뉘어 있다.

| 크레이트 | 하는 일 |
|---|---|
| [`kasa-cells`](crates/kasa-cells) | wgpu 셀 렌더러. 글리프를 swash 아틀라스에 한 번 굽고 셀마다 인스턴스 하나로 그린다. 상자 그리기, CJK·이모지 대체 글꼴, macOS의 Display P3 출력. 프레임워크에 묶이지 않아 `alacritty_terminal`, `wezterm-term`과 짝지을 수 있다. |
| [`kasa-pty`](crates/kasa-pty) | `portable-pty`와 `alacritty_terminal` 위의 PTY 호스트. ConPTY와 유닉스 PTY가 같은 코드로 돈다. |
| [`kasa-ime`](crates/kasa-ime) | OS 입력기에 기대지 않는 한글 입력 오토마타. |
| [`kasa-socket`](crates/kasa-socket) | 유닉스 소켓 위의 cmux 호환 JSON-RPC 서버와 `kasaterm-cli`. |
| [`kasa-bridge`](crates/kasa-bridge) | GUI에 묶이지 않는 tmux control mode(`-C`) 브리지. |

전체 크레이트와 의존 방향은 [docs/workspace.md](docs/workspace.md)에 있다.

## 소스에서 빌드

```bash
git clone https://github.com/2rami/kasaterm.git
cd kasaterm
cargo run -p kasaterm            # 개발 빌드
cargo run --release -p kasaterm  # 릴리스 빌드
```

macOS `.app`은 `scripts/build-app.sh`로 만든다. Windows `.msi`와 포터블 ZIP은 `scripts/windows/package.ps1`로 만들고, 만든 MSI를 다시 풀어 빠진 파일이 없는지 검사한다.

## 라이선스

[MIT](LICENSE). 카사텀이 쓸모 있었다면 [후원](https://github.com/sponsors/2rami)할 수 있다.

<p align="center"><sub>
  <a href="https://kasa.page">kasa.page</a> ·
  <a href="https://kasa.page/terms/">이용약관</a> ·
  <a href="https://kasa.page/privacy/">개인정보처리방침</a> ·
  <a href="mailto:support@kasa.page">support@kasa.page</a>
</sub></p>
