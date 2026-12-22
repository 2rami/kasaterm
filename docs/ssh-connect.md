# ssh 주소로 기기 붙이기

카사텀이 없는 기기에 `ssh://[user@]host[:port]` 하나로 붙는다. 사람의 ssh(열쇠·에이전트·`~/.ssh/config`)로 들어가서
창 없는 서버(`kasa-serve-web`)를 사용자 권한으로 놓고 띄운 뒤, 그 ssh 연결 안으로 붙는다. 한 번 붙이면 명부(`machines.json`)에
ssh 기기로 올라가고, 다음부터는 이름으로 붙는다. 기존 길(카사넷·명부의 ssh 별칭이 가리키는 상대 카사텀 8765)은 그대로다.

```sh
kasaterm-cli machines connect ssh://kasa@build.example:2222 [--name 빌드] [--here] [--cwd 경로] [--run 명령]
kasaterm-cli machines connect 빌드            # 다음부터
```

설정 「기기」의 「기기 추가」에서 연결 주소에 `ssh://…`를 넣고 저장해도 된다. 그때는 명부에 바로 적지 않고 새 방에서 위
명령을 돌린다. ssh 가 호스트 확인이나 비밀번호를 물으면 사람이 그 칸에서 답하고, 끝나면 그 칸이 그 기기의 셸이 된다.

## 걸음 (`crates/kasa-socket/src/cli/ssh_connect.rs`)

1. **들어가기.** `ssh -o BatchMode=yes` 로 먼저 들어가 본다. 열쇠로 안 되면(호스트 확인·비밀번호) 칸의 tty 에서
   `ssh -o ControlMaster=yes -o ControlPersist=yes -fN` 을 사람이 답하게 띄운다. 비밀번호는 ssh 가 받고 카사텀은 받지 않는다.
   호스트 확인만 필요했던 기기는 확인 뒤 열쇠로 들어가지므로 그 마스터를 바로 닫는다. 비밀번호 기기는 마스터를 남겨 앱 터널이
   이어 쓴다. 망이 끊겨 마스터가 죽으면 앱은 다시 들어갈 수 없어 연결 기록에 그 까닭을 남기고, 사람이 이 명령을 다시 친다.
   마스터 자리는 `/tmp/kasaterm-ssh-<uid>/%C` 다(macOS 소켓 경로 104바이트 한도와 ssh 의 임시 꼬리 때문에 짧은 자리).
2. **묻기.** 한 번의 `sh -s` 로 `uname -s`·`uname -m`·`$HOME`·`uname -n`, 깔린 서버의 `--version`, 도는 서버의 `--ping`,
   `loginctl show-user -p Linger` 를 받는다.
3. **실행 파일 고르기.** 첫 버전은 macOS(arm64)와 Linux(x86_64·aarch64)다. 이름은 `kasa-serve-web-<triple>`
   (`aarch64-apple-darwin`·`x86_64-unknown-linux-musl`·`aarch64-unknown-linux-musl`). 찾는 순서:
   `KASATERM_REMOTE_SERVE_DIR`(손으로 구운 폴더) → 같은 OS·CPU 면 CLI 옆의 `kasa-serve-web` → 받아 둔 것
   (`~/Library/Caches/kasaterm/remote-serve/v<버전>/`) → 그 버전의 GitHub 릴리스에서 받기(`.sha256` 이 맞아야 쓴다).
4. **올리기.** 깔린 버전이 이 CLI 버전과 다르거나 없으면(`--reinstall` 이면 늘) ssh 표준입력으로 `~/.local/bin/.kasa-serve-web.new`
   에 쓰고 `mv` 로 바꿔 끼운다. sudo 는 쓰지 않는다.
5. **갈아 끼우기.** 도는 서버의 버전이 다르면, 쥔 셸이 없을 때만 멈추고 새 버전으로 띄운다. 셸이 있으면 그대로 두고 알린다 —
   서버를 멈추면 그 셸이 다 닫힌다. `--restart` 면 셸이 있어도 갈아 끼운다.
6. **띄우기.** `kasa-serve-web --socket ~/.local/state/kasaterm/serve.sock --detach`. 떠 있으면 그대로 둔다(멱등).
   서버는 새 세션 머리(`setsid`)라 ssh 가 끊겨도 남는다. 로그는 같은 폴더의 `serve.log`.
7. **Linux 로그아웃.** systemd 기기에서 `Linger` 가 `yes` 가 아니면 「로그아웃하면 사용자 프로세스를 거둘 수 있다, 남기려면
   `loginctl enable-linger`」를 안내한다. 자동으로 켜지 않는다.
8. **명부에 올리기.** 앱 소켓 `machine.add_ssh {label, ssh, serve_socket}` — 같은 ssh 주소가 있으면 그 항목의 이름·열쇠·경로
   규칙을 살리고 소켓만 고친다. 다른 기기가 같은 이름이면 거절한다(`--name`).
9. **셸 열기.** 그 기기가 연결될 때(최대 40초)를 기다린 뒤 `surface.remote` 로 그 기기에 셸을 연다(`machines connect <이름>` 과 같다).

명부 항목:

```json
{"label": "빌드", "ssh": "ssh://kasa@build.example:2222", "serve_socket": "/home/kasa/.local/state/kasaterm/serve.sock"}
```

## 길 (`crates/kasa-device/src/machines.rs` `tunnel_tick`)

- `serve_socket` 이 있는 기기는 `ssh -N -L <로컬 포트>:<serve_socket>` 하나만 든다. 상대에서는 네트워크 포트를 새로 열지 않는다 —
  되돌아오는 길(`-R`)과 `/machines/announce` 도 하지 않는다. base 는 다른 ssh 기기처럼 `http://127.0.0.1:<tunnel_port>` 다.
- 터널을 들기 전에 서버를 띄운다(6번과 같은 명령). 못 띄우면 그 까닭을 터널 stderr 자리에 적어 연결 기록이 읽게 하고 늦춰 다시 한다.
- 로컬 포트는 열려 있는데 폴링이 20초 넘게 답을 못 받으면(재부팅·누가 서버를 끔) 서버를 다시 띄운다 — `-L` 소켓 포워드는
  연결마다 실패할 뿐 ssh 가 안 죽어서 터널 재시작만으로는 안 돌아온다. 판정은 터널 프로세스가 아니라 폴링 답으로 한다:
  비밀번호 기기는 마스터가 있으면 `ssh -N -L` 이 포워드를 마스터에 얹고 곧바로 끝나서 터널 프로세스가 아예 없다(로그에
  「터널 끊김」이 한 번 찍히고 포트는 마스터가 계속 쥔다).
- ssh 기기의 모든 ssh 호출에 마스터 자리(`ControlPath`)를 준다. 마스터가 없으면 ssh 는 그 자리를 지나 평소대로 붙는다.

## 서버 (`crates/kasa-serve/src/bin/serve_web.rs`)

- `--socket <경로>` 면 TCP 를 열지 않고 유닉스 소켓만 연다(`kasa_http::Ingress::Unix`). 폴더는 0700, 소켓은 0600 이다.
  루프백 TCP 도 같은 기기의 다른 계정이 닿아 남이 이 사람의 셸을 열 수 있어서다. 소켓으로 온 요청은 이 기기 루프백 호출과 같은
  자격으로 본다.
- `--detach`·`--ping <경로>`·`--stop <경로>`·`--version`. `/version` 에 `pid`·`sessions`(쥔 셸 수)가 실린다.
- 셸은 이 프로세스가 쥔다(`/term/ws` 새 셸·`/spawn-shell`, `web-<uuid>`). 연결이 끊겨도, 앱을 껐다 켜도 남는다.
  `/spawn-shell` 은 방이 없는 서버라 자리 지정을 무시하고 셸만 세운다 — 붙은 앱이 제 화면의 그 자리에 거울로 앉힌다.
- 빌드 표식은 `build.rs` 가 git rev(8자리, 고친 트리 `+`)를 박는다. 앱과 같은 꼴이라 같은 커밋이면 「빌드 다름」이 안 뜬다.
- Linux 칸의 `BROWSER`(`kasaterm-open`)는 소켓으로 뜬 서버면 `KASATERM_SERVE_SOCKET` 으로 그 서버를 찾는다.

## 굽기

- 버전 태그마다 `.github/workflows/kasa-serve-remote.yml` 이 세 실행 파일과 `.sha256` 을 그 릴리스에 붙인다. controller 흐름과 따로
  돌고 이미 붙은 자산은 덮지 않는다. Linux 는 각 CPU 러너의 `rust:1.98.1-alpine` 컨테이너에서 musl 정적으로 굽는다.
- 아직 릴리스에 없는 버전은 `scripts/build-remote-serve.sh [--arch aarch64|x86_64]` 로 docker 에서 굽고
  `KASATERM_REMOTE_SERVE_DIR=<저장소>/target/remote-serve` 로 준다.

## 시험

- 단위: `cargo test -p kasa-socket ssh_host`·`cargo test -p kasa-socket ssh_connect`, 설정 편집기
  `cargo test -p kasaterm --bin kasaterm an_ssh_address_opens_a_connect_pane`.
- 설정 화면 길: 검증 실행에서 `KASATERM_AUTOSETTINGS=machines KASATERM_AUTOSETTINGS_MS=15000
  KASATERM_AUTOSETTINGS_ACTION=settings-machine-ssh KASATERM_AUTOSETTINGS_MACHINE='이름|ssh://user@host:port'` 가 「기기 추가」에
  주소를 넣고 저장한다. 사람 ssh 설정을 타지 않게 닿지 않는 주소(`ssh://nobody@127.0.0.1:1`)로 방이 서고 명령이 쳐지는지만 본다.
- 끝까지: 아무것도 깔리지 않은 sshd 컨테이너를 대상으로 격리 앱에서 붙고, 셸을 열고, 터널을 끊었다 다시 잇고, 앱을 다시 띄운 뒤
  이름으로 붙는다. 회사 서버·GPU 노드·남의 기기에는 깔지 않는다. 리그의 ssh 설정·열쇠는 사람 것을 건드리지 않게 PATH 앞에 둔
  `ssh` 감싸개가 `-F <리그 설정>` 을 붙인다(설정에 `UserKnownHostsFile`·`IdentityFile` 을 리그 폴더로).
