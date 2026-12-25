# 개인 기기의 빠른 업데이트

자동 줄이 내는 버전은 preview 와 정식(stable)에 함께 나간다(아래 「정식 승격」). 두 채널의 피드는 같은 버전을 가리키고, 앱 안 업데이터는
모두 정식 피드를 본다. 기기마다 고르는 것은 확인 주기와 자동 받기를 함께 정하는 「업데이트 자동 받기」 하나다(아래 「처음 한 번: 받는 기기」).
「업데이트 자동 받기」는 기본 켬이다. 켠 기기는 묻지 않고 뒤에서 받고, 맥은 받은 버전을 카사텀을 5분 동안 안 썼고 끊길 일이 없으면 저절로 다시 켜고
칸·세션을 복원한다. 지금 상태는 설정 「앱 일반」 맨 위 줄과 하단바 「기기 · 업데이트」가 늘 보이고, 창 위쪽 가운데 알림(`update_card.rs`·맥
`macos_ui/notice.rs`)은 사람이 눌러야 할 때만 선다. Windows 도 같다 — 화면 서비스가 관리자 확인 없이 설치한다(아래 「Windows」, 2026-12-26).

> 바뀜(2026-12-17): 그 전에는 일반 사용자가 안정 버전만 받고 빠른 업데이트에 참여한 기기만 preview 피드를 봤다. 안정 버전은 버전마다
> 주인 승인 단추를 누르는 나쵸 단발 승인([fast-patch-release.md](fast-patch-release.md))으로만 나가 v0.2.1(2026-09-27)에 멈춰 있었다.

## 작업 완료와 발행

1. 에이전트는 수정·검사·커밋을 끝내고 정확한 커밋을 `origin/main`에 올린다. 다른 작업자의 미완성 변경은 포함하지 않는다.
2. 같은 저장소에서 `python3 -m tools.release.auto enqueue <40자리 커밋 SHA>`를 실행한다. 이것은 `preview-ready/<SHA>` 원격 태그 하나만 멱등 등록한다. 임의 브랜치나 아직 main에 없는 커밋은 발행하지 않는다.
3. 전용 controller가 대기열을 직렬 처리한다. 깨끗한 별도 checkout에서 검사 → 패치 버전 증가 → Developer ID 서명 → 공증 → 태그·prerelease → CI 검증·EdDSA → preview·안정 버전 피드 → 정식·Latest 순서다.
   정책이 Windows 를 허가하면 같은 버전의 Windows MSI 가 아래 「Windows 덤」으로 뒤따른다.
4. 완료는 명령 종료 코드가 아니라 `feed` 단계까지 검증된 상태다. CI 대기 중인 작업을 성공으로 보고하지 않는다. 실패·대기는 상태와 원인을 남긴다.

검사는 앱과 기반 크레이트·화면 서비스 18개를 한 Cargo 호출에 함께 넣는다. 호출마다 합쳐지는 macOS 의존성 기능이 제품 빌드와
같도록 유지하며, 각 패키지의 시험을 이름 필터 없이 전부 실행한다. 실패·시간 초과는 그대로 발행을 막는다.

### 정식 승격 — preview 와 정식을 함께

자동 줄의 버전은 같은 공증 dmg·MSI·EdDSA 항목으로 preview 와 정식에 함께 나간다. 다시 굽거나 다시 서명하지 않는다.

- controller 는 계획 커밋의 CI 가 승격을 알 때(release.yml 의 `RELEASE_PROMOTE`, `tools/release/common.py` 의 `promotes`) 계획에
  `promote` 를 달고 버전 커밋의 채널 기록(`.github/release-channel.json`)에 `"promote": true` 를 싣는다. 표식은 태그에 박혀 그 태그의
  모든 실행(태그 push·Windows 덤·마무리)이 같은 답을 본다. 모르는 옛 커밋에는 달지 않는다 — 그 태그의 resolve 가 모르는 키로 멈춘다.
- 릴리스는 검증이 끝날 때까지 prerelease 다. appcast job 이 build-dmg 가 검증한 그 dmg 의 EdDSA 항목을 preview 와 안정 버전 자리
  (기존 `appcast*.xml`, 공개 경로 `kasaterm/<채널>/<OS>.xml`, 서명 매니페스트 `kasaterm/<채널>.json`)에 한 커밋으로 싣고, Pages 가
  게시한 바이트를 확인한 뒤에야 릴리스의 prerelease 를 떼고 Latest 로 올린다(`feed_publish --promote`). 더 새 버전이 이미 Latest 면
  Latest 는 그대로 두고 prerelease 만 뗀다.
- 검사·공증 확인·CI 검증·해시·신원 가운데 하나라도 실패하면 피드가 안 나가고 릴리스도 prerelease 로 남는다 — 정식도 안 나간다.
  피드는 나갔는데 정식 전환만 실패했으면 `KASATERM_APPCAST_PROMOTE_UNFINISHED` 를 남기고, controller 가 Pages 미완과 같은 길로
  그 appcast job 만 다시 돌린다(같은 피드는 `already_published`).
- Windows 덤도 같다. MSI 를 붙인 뒤 Windows preview·안정 버전 피드를 한 커밋으로 낸다. mac 실행이 이미 정식으로 바꾼 릴리스에도 붙는다.
- controller 는 CI 성공 뒤 릴리스가 정식인지(release 단계), 안정 버전 mac 피드(`appcast.xml`)도 같은 파일·서명을 가리키는지(feed 단계,
  `stable-macos`) 확인해야 그 버전을 끝낸다.
- 버전마다 누르던 주인 승인 단추는 자동 줄에 없다(2026-12-17 사람이 정했다). 승격도 같은 preview 정책 안에서 돌아 정책 revision 은 그대로다.

이미 나간 preview 버전(표식이 생기기 전 버전, 승격이 중간에 멈춘 버전)은 굽지 않고 올린다.

```sh
gh workflow run promote.yml --repo 2rami/kasaterm --ref main -f tag=vX.Y.Z
```

`promote.yml` 은 main 의 preview 피드가 그 태그를 가리키는 플랫폼마다 릴리스 산출물을 받아 해시·크기·EdDSA 를 다시 보고
(`feed_publish --from-preview --promote`), 같은 항목을 안정 버전 자리에 싣고 공개 피드를 확인한 뒤 릴리스를 정식·Latest 로 바꾼다.
쓰는 것은 정식 게시다 — 주인이 정한 범위에서만 부른다.

> 바뀜(2026-12-17): 그 전 preview 는 GitHub prerelease·`latest=false`·preview 피드만 썼다. 정식 승격은 같은 태그의 두 플랫폼을
> 7일·기기 두 대 이상 관측한 뒤 후보를 판정하는 도구(`promotion_candidate`)와 사람 승인으로 하기로 했었다 — 그 도구는 걷었다.

### 검사 자리 — 원격이 먼저다

검사(시험만, 결과물 없음)는 ssh 로 닿는 맥 가운데 지금 일꾼을 가장 많이 낼 수 있는 곳에서, 없으면 controller 에서 돈다
(`tools/release/verify_hosts.py`). 서명·공증은 열쇠고리·공증 프로필이 있는 controller 에서만 한다. Rust 굽기는 아래 「굽기 자리」.

- 일꾼 수 = min(코어 − 5분 부하, 메모리 여유 ÷ 3GB, 8). 메모리 여유는 `kern.memorystatus_level`(Activity Monitor 의 메모리 여유)이다.
  스왑 사용량은 지난 흔적이라 보지 않는다.
- 원격 후보는 `KASATERM_VERIFY_HOSTS`(쉼표·공백 목록, 비우면 원격 없음), 기본은 `macbook-hifumi`(회사 맥북, 미니에서만 닿는 역터널)와
  `homehub-wan`(모묘모 맥북, 서울 관문 역터널)이다. 모묘모 맥북은 미니 `homepc` 열쇠를 `restrict,from="127.0.0.1,::1"` 로만 받는다.
  controller 가 회사 맥북인 지금 `macbook-hifumi` 는 자기 자신이라 닿지 않는 후보로 빠지고, 둘 가운데서 고른다.
  Windows 집 PC 는 맥 시험을 못 돌려 후보가 아니다. 후보끼리 일꾼 수가 같으면 목록 앞쪽이다.
  사람이 쓰는 기기라 코어 둘을 남기고, 전원에 꽂혀 있고 디스크 여유가 40GB 이상일 때만 맡기며, `nice 10` 으로 돌린다.
  부하가 높아도 메모리가 되면 일꾼 4개(`PERSONAL_MIN_JOBS`)는 낸다 — 늘 부하 10 안팎이라 남는 코어만 세면 후보에서 빠졌고, 미니 혼자 돌던 검사가
  2시간 제한에 걸렸다(2026-12-24). 굽기 자리도 같은 규칙이다.
  일꾼을 4개 이상 낼 수 있는 원격이 있으면 controller 의 일꾼이 더 많아도 원격이다. controller 는 LaunchAgent 의 `Background` 로 돌아 CPU 를
  거의 못 받는다 — 일꾼 5개로 고른 controller 의 굽기가 1시간 제한에 걸렸다(2026-12-25, 원격은 4개였다). 원격이 4개를 못 내면 일꾼이 더
  많은 쪽이다. controller 는 늘 1개 이상이고, `CARGO_BUILD_JOBS` 가 있으면 그 값으로 고정한다.
- 원격은 그 기기의 `~/.local/share/kasaterm-verify` 에 전용 사본(`repo/`)과 이어 쓰는 `target/` 을 두고, 계획 커밋을 checkout 해
  controller 와 같은 rust 버전(`cargo +<버전>`, 없으면 `--no-self-update` 로 깐다)으로 같은 명령을 돌린다. 한 기기에 자리는 하나라
  다른 계획의 검사가 남아 있으면 멈추고 새로 띄운다. 커밋이 바뀌면 `target/` 에서 지난 버전의 작업 크레이트를 먼저 지운다 — 다시
  쓰이지 않으면서 쌓여 디스크 하한을 깎는다. 굽기 자리도 같다.
- 띄운 뒤에는 tick 마다 상태만 읽는다. 그동안 verify 단계는 `waiting` 이고 대기열 항목도 `waiting`(까닭에 「… 에서 검사 중 · N분째」)이다.
  미니에서만 검사하던 때처럼 새 등록이 와도 검사가 끝날 때까지 기다린다 — 등록이 잦은 날 검사가 끝나지 못하는 일을 막는다.
- 준비(clone·fetch·LFS·rust 버전)가 실패하거나 20분 넘게 닿지 않으면 그 계획은 controller 에서 검사한다. 시험이 실패하면
  한 번 더 돌리고, 또 실패하면 새 계획이 올 때까지 그 실패를 그대로 둔다. 2시간이 넘으면 멈추고 시간 초과로 막는다.
- 고른 자리와 기기마다의 판정은 verify 단계 기록(`place`·`seen`)에, 원격 진행은 계획 `work/verify-remote.json` 에 남는다.
- 원격 상태를 손으로 볼 때: 그 기기의 `~/.local/share/kasaterm-verify/run/`(`plan`·`commit`·`exit`·`why`·`test.log`).

### 굽기 자리 — Rust 바이너리는 맥북에서

미니가 controller 이던 때는 굽기를 일꾼 하나(`CARGO_BUILD_JOBS` 기본 1)로, 계획마다 새 워크트리에서 해 release 굽기만 40분을 넘겼다
(2026-12-10 0.2.312). 그래서 공증에 낼 버전의 Rust 바이너리(`kasaterm`·`kasaterm-cli`·`kasa-acp`·`kasaterm-screen`)는 원격 맥에서 굽고,
번들·서명·dmg·공증은 controller 가 한다(`tools/release/build_hosts.py`). 처음 굽기(빈 target)가 이 맥북 일꾼 4개로 8분이었다.

- 후보·재기·고르기는 검사와 같다(`KASATERM_VERIFY_HOSTS`, 전원·디스크·`nice 10`).
- 버전 커밋은 controller 의 격리 워크트리에만 있어 `git bundle`(`HEAD ^계획커밋`)로, 레포가 무시하는 `Cargo.lock` 은 controller 의
  것을 scp 로 보내 `--locked` 로 같은 의존성 버전을 굽는다. 원격은 `~/.local/share/kasaterm-build` 의 전용 사본(`repo/`)·`target/`
  에서 HEAD 가 그 버전 커밋이고 트리가 깨끗할 때만 굽고, 바이너리 sha256 을 적는다.
- controller 는 바이너리를 scp 로 받아 해시를 맞춘 뒤 `KASATERM_PREBUILT_BINDIR` 로 `scripts/build-app.sh` 에 넘긴다 — 이때
  build-app.sh 는 cargo 를 부르지 않는다. 해시가 다르면 막는다.
- 굽는 동안 build 단계는 `waiting` 이고, 검사처럼 새 등록이 와도 끝날 때까지 기다린다. 닿지 않은 채 20분, 준비·굽기 실패,
  90분 초과면 그 계획은 controller 에서 굽는다(실패가 진짜면 거기서 다시 드러난다). 어디서 구웠는지는 build 단계 기록 `compiled`,
  원격 진행은 계획 `work/build-remote.json`, 손으로 볼 때는 그 기기의 `~/.local/share/kasaterm-build/run/`(`exit`·`why`·`build.log`·`sums`).

### Windows 덤 — mac 을 기다리게 하지 않는다

preview 태그의 채널 기록(`.github/release-channel.json`)이 `platforms: ["macos","windows"]` 이면 CI 는 Windows 를 그 태그
실행에서 굽지 않는다. mac 피드를 게시한 뒤 `windows-followup` job 이 같은 태그로 `release vX.Y.Z (windows)` 실행을 부르고,
그 실행이 MSI 를 굽고 mac 실행이 만든 prerelease 에 붙인 뒤(만들지도·채널을 바꾸지도·있는 파일을 덮지도 않는다) 같은 EdDSA
키로 서명해 `docs/appcast-win-preview.xml` 을(승격 버전이면 `appcast-win.xml` 도 한 커밋으로) 게시한다. 게시는 mac 과 같은 `feed_publish` 다 — 태그 커밋·채널·플랫폼,
버전·주소·크기·산출물 해시, 저장소 공개키로 서명 확인, main CAS, Pages 빌드와 공개 피드 대조.

- mac 의 공증 dmg 검증(build-dmg)·appcast 게시 job 은 저장소 변수 `MAC_RUNNER` 를 따른다. `kasa-mac` 이면 미니·집 맥북의 자체 러너
  (`~/actions-runner/kasaterm`, launchd `actions.runner.2rami-kasaterm.*`) 가운데 켜진 쪽이 받는다. GitHub 맥 러너가 자리 없어
  job 을 못 받고 취소되던 일(v0.2.312 두 번)을 막는다. 자체 러너는 태그 마무리 실행에서만 쓰고, 빈 태그 빌드 검증·`MAC_ARTIFACT=ci`
  굽기는 default-keychain 을 바꾸므로 GitHub 러너로만 간다(자체 러너에서 그 길이 열리면 첫 단계가 막는다). 둘 다 꺼져 있으면
  변수를 지워 되돌린다(`gh variable delete MAC_RUNNER`).
- Windows 굽기 러너는 저장소 변수 `WINDOWS_RUNNER` 를 따른다. `kasa-home` 이면 집 PC 자체 러너가 target 을 이어 써서 굽고,
  변수가 없으면 GitHub `windows-latest` 다. 집 PC 가 꺼져 있으면 job 이 러너를 기다리며 서 있으니
  `gh variable delete WINDOWS_RUNNER -R 2rami/kasaterm` 로 되돌리고 `release vX.Y.Z (windows)` 를 다시 부른다.
- 따로 도는 실행이라 Windows 굽기(CI 에서 수십 분)의 시간·실패가 mac preview 와 controller 를 늦추거나 막지 않는다. controller 는
  mac 실행만 기다리고(`backend.tag_run_platforms`), `(windows)` 실행은 controller 의 실행 찾기에 걸리지 않는다.
- 같은 이유로 Windows preview 피드는 계획의 기준 해시(`feed_base`)에 넣지 않는다. 늦게 나간 Windows 피드가 다음 계획을 낡게 만들어
  20분 굽기를 버리게 하지 않는다. 버전 번호는 원격 태그로 오르니 Windows 피드가 버전을 되돌리지 못한다.
- Windows 덤이 실패하면 그 버전의 Windows 만 빠진다. 고친 뒤 `gh workflow run release.yml --repo 2rami/kasaterm --ref main -f tag=vX.Y.Z -f platforms=windows`
  로 다시 부른다. 늦은 버전이 이미 나갔으면 `feed_publish` 가 이전 버전으로 덮기를 거절한다.
- 안정 버전은 예전대로 한 실행에서 두 피드를 한 커밋으로 낸다. `windows` 실행은 Windows 를 싣는 preview 태그에만 열린다.
- Windows 굽기는 `kasaterm.pdb`·`kasaterm_cli.pdb`·`kasa_acp.pdb` 를 릴리스 자산이 아니라 그 실행의 산출물
  `kasaterm-windows-pdb`(보존 90일)로만 남긴다. controller 는 tick 마다 끝난 release.yml 실행에서 그것을 받아
  `<상태폴더>/symbols/<태그>/` 에 계속 둔다(`tools/release/symbols.py`). 받지 못해도 출시는 그대로 가고, 산출물이 없던 실행은
  `symbols/.no-artifact.json` 에 적어 다시 묻지 않는다. 집 PC 덤프의 `kasaterm.exe + 오프셋` 을 함수로 바꿀 때 그 버전의 PDB 를 쓴다.

CI의 피드 push만으로는 GitHub Pages가 다시 빌드되지 않는다. appcast job에만 `pages: write`를 주고,
검증된 피드 커밋 뒤 기존 `main:/docs` 사이트에 빌드를 한 번 요청한다. 게시 커밋을 포함한 Pages 빌드 성공과
공개 피드의 버전·주소·서명·크기를 최대 60회(확인 사이 10초) 대조한다. 실패·시간 초과는 CI 실패이며,
이미 올라간 피드 커밋·태그·산출물을 되돌리거나 새 릴리스를 만들지 않는다. 사이트 설정도 자동 변경하지 않는다.
원인을 해결한 뒤 해당 appcast job만 명시적으로 재실행하면 같은 검증 피드를 확인하고 Pages 게시를 재시도한다.

legacy Pages 빌드는 가끔 까닭 없이 실패하거나 15분씩 「빌드 중」에 머문다(2026-10-02 v0.2.28: 피드 커밋 빌드가 15분 뒤 실패,
다음 빌드는 20초). 그래서 게시 커밋을 품은 빌드가 실패했거나 같은 빌드가 3분(`PAGES_STALL` 18회) 넘게 대기·빌드 중이면 빌드를
두 번까지 다시 요청한다(`PAGES_REBUILDS`). 그래도 못 끝내면 `KASATERM_APPCAST_PAGES_UNFINISHED` 표식을 남기고 실패한다.
controller 는 게시 job 만 실패하고 표식이 `KASATERM_APPCAST_CAS_EXHAUSTED`·`KASATERM_APPCAST_PAGES_UNFINISHED`·`KASATERM_APPCAST_PROMOTE_UNFINISHED` 중 하나면 그 job 만
실행 시도 번호 2까지 스스로 다시 돌린다(`APPCAST_AUTO_RERUNS`, `gh run rerun <run> --job <job>`) — 같은 서명 피드를 다시 확인할
뿐 새 릴리스·태그는 만들지 않는다. 세 번째 시도도 실패하면 막힌 채 로그에 재실행 명령을 남긴다. v0.2.28 은 이 장치 전에 나흘
막혀 있다가 2026-10-06 그 job 을 손으로 다시 돌려 풀었다.
근거: [Pages의 GITHUB_TOKEN 제한](https://docs.github.com/en/pages/getting-started-with-github-pages/configuring-a-publishing-source-for-your-github-pages-site#troubleshooting-publishing-from-a-branch),
[Pages 빌드 요청과 권한](https://docs.github.com/en/rest/pages/pages#request-a-github-pages-build).

일반적인 `build-app.sh` 실행이나 자유문구 `done`만으로 공개 발행을 승인하지 않는다. 새 커밋을 검증하고 위 대기열에 등록하는 것까지가 빠른 업데이트 작업의 완료 기준이다.

### 리눅스 kasa-host — 버전마다 붙는 덤

버전 태그마다 `.github/workflows/kasa-host-linux.yml`이 리눅스 kasa-host를 굽어 그 릴리스에 `kasa-host-x86_64-linux-gnu`와
`.sha256`을 붙인다. VM 가재(sionic-ai/gajae-launcher)는 이것을 버전과 sha256으로 고정해 업데이트 묶음에 싣는다.

- controller 흐름과 따로 돈다. 릴리스를 만들지 않고 controller가 만든 릴리스를 기다렸다 붙인다. 실패해도 맥·Windows 게시와 피드는
  그대로 나간다.
- 굽는 자리는 GitHub 러너의 `rust:1.98.1-bookworm` 컨테이너(glibc 2.36)다. 미니의 열쇠·공증과 상관없다.
- 이미 붙은 자산은 덮어쓰지 않는다. 받는 쪽이 해시를 고정하므로, 다시 구운 다른 바이트로 바꾸면 그쪽 빌드가 깨진다.
- 이 워크플로가 생기기 전의 버전이나 붙이기가 멈춘 버전은 `gh workflow run kasa-host-linux.yml -f tag=vX.Y.Z`로 다시 붙인다.

### 끝난 계획 거두기

계획마다 `plans/<id>/work/` 에 격리 워크트리·dmg·자산(버전마다 1.1GB 남짓)이 남는다. 지우는 곳이 없어 맥미니에 38개 29GB 가
쌓였다(2026-11-13). tick 끝에 `plan_sweep.py` 가 최근 2개와 아직 안 끝난 요청(지금 굽는 것·`cancelled_plans` 포함)이
가리키는 계획은 두고 나머지의 `work/` 를 지운다 — 워크트리는 checkout 에서 `git worktree remove` 로 떼고 `prune` 한다.
`plan.json`·`state.json` 은 남긴다. 실패해도 그 tick 의 결과는 그대로다(`symbols` 와 같은 꼴). 끝난 계획의 `work/` 는 다시
읽는 곳이 없고 산출물은 릴리스에 있어, 처음의 5개를 2개로 줄였다(2026-12-25, 5개가 5.3GB).

tick 들이 같이 쓰는 `<상태폴더>/target` 도 버전마다 워크스페이스 버전이 올라 우리 크레이트가 새 해시로 다시 구워지면서
옛 해시가 하루 2GB 남짓씩 쌓였다(2026-12-17, 11GB). 그 볼륨은 읽어도 atime 이 안 바뀌어 「마지막으로 쓴 때」를 볼 수 없으므로,
tick 끝에 `target_sweep.py` 가 워크스페이스 크레이트 가운데 target 의 가장 새 산출물보다 하루 넘게 먼저 만든 해시만
`.fingerprint`·`deps`·`build`·`examples` 에서 지운다. 바깥 크레이트는 오래돼도 매 굽기에 쓰이므로 두고, 기준이 지금이 아니라서
며칠 굽지 않아도 캐시가 비지 않는다. 멤버 이름은 `<상태폴더>/checkout/Cargo.toml` 에서 읽고, 못 읽으면 아무것도 안 지운다.

### 무엇을 굽나 — 등록된 커밋 그대로

controller는 마지막 발행 뒤 main에 들어온 등록 커밋 가운데 가장 새 것을 **그 커밋 그대로** 굽는다. main 끝이 아니다.
1번의 「정확한 커밋」·「미완성 변경 제외」가 등록의 뜻이라, 등록 안 된 커밋은 버전에 싣지 않는 것이 정책에 맞는다.

- main 끝이 등록 안 된 커밋(폰·문서·관문만 바꾼 것 등)이어도 기다리지 않는다. 그 아래 가장 새 등록 커밋이 나간다.
- 그 버전이 품은 더 오래된 등록은 「이미 나간 버전에 포함」으로 끝낸다. 마지막 발행을 품지 않은 곁가지 커밋은 내지 않는다(앞 버전에 실린 변경이 빠진 버전이 되므로).
- 검사가 실패해 아직 굽지 못한 계획은 더 새 등록이 오면 양보한다. 다 구운 계획은 더 새 등록이 와도 먼저 낸다.

### 굽는 사이 main 이 움직이면

굽기가 20분 남짓이고 그 사이 여러 학생이 main 에 push 한다. 그래서 태그 직전 판정은 「main 이 계획 커밋 그대로인가」가 아니라
다음 셋이다(`policy.untagged_stale`).

- origin/main 이 계획 커밋을 품는다(조상이거나 같다).
- 계획 버전 이상의 `v*` 태그가 원격에 없다.
- preview 피드가 계획 때 그대로다.

셋 중 하나라도 어긋나면 그 계획은 태그 없이 버리고 다음 tick 이 새 계획을 잡는다. 통과하면 태그는 계획 커밋에 버전 번호·채널 기록만
바꾼 버전 커밋에 선다. main 이 계획 커밋 그대로면 그 버전 커밋을 main 에 올리고, 앞서 갔으면 **main 끝 + 버전 커밋 합침 커밋**
(트리는 main 끝 그대로에 `Cargo.toml` 버전 번호 줄과 `.github/release-channel.json` 만 바꾼 것)을 태그와 `--atomic` 으로 함께 올린다.
버전에 실리는 것은 태그 커밋이고, 그 사이 들어온 남의 변경은 main 에만 남는다. push 하는 사이 main 이 또 움직이면 원격이 태그 없이
그대로이므로 새 끝에 다시 합쳐 5번까지 올린다. 버전 번호는 계속 오르고, 나가는 커밋은 모두 main 에 있다.

이 완화는 preview 만이다. stable(나쵸 단발 승인)은 예전대로 main 이 계획 커밋일 때만 태그를 올린다.

### controller 소스 갱신

`tools/release` 를 고쳐 main 에 올렸으면 controller 가 도는 소스 checkout 을 그 커밋으로 옮긴다. LaunchAgent 의 `WorkingDirectory` 가
그 폴더다(`~/.local/share/kasaterm-preview-controller`).

```sh
export PATH="$HOME/.local/bin:$PATH" GIT_LFS_SKIP_SMUDGE=1   # git-lfs 위치. 소스는 파이썬 도구만 쓰니 그림은 안 받는다
git -C /절대/controller소스 fetch -q origin main
git -C /절대/controller소스 merge-base --is-ancestor <40자리 SHA> origin/main   # main 에 있는 커밋만
git -C /절대/controller소스 checkout -q --detach <40자리 SHA>
python3 -m tools.release.auto --state-dir /절대/상태폴더 status                  # 새 코드로 정책·대기열을 읽는지
```

도는 tick 은 시작할 때 모듈을 다 읽어 둔 채 끝까지 옛 코드로 가고, 다음 tick(1분 간격)부터 새 코드다. 그래서 굽는 중에 옮겨도 된다.
LaunchAgent 는 다시 등록하지 않는다. 그 checkout 은 사람이 손대지 않는 깨끗한 detached 상태로 둔다.

ssh 로 들어간 셸은 PATH 에 git-lfs 가 없어 첫 줄을 빼면 checkout 이 LFS 필터에서 반쯤 멈춘다 — HEAD 는 옛 커밋인데 파일만
바뀐 채가 되고 다음 tick 이 그 섞인 파일로 돈다(2026-10-01). 직전이 깨끗했다면 그 변경은 실패한 checkout 산물뿐이니 같은 SHA 로
`checkout -q -f --detach` 해 마무리한다.

## 처음 한 번: controller

controller는 Mac 한 대다. 2026-12-25 부터 회사 맥북이다. 그 전에는 미니였는데, 학습이 함께 돌면 부하가 40을 넘어 커밋 고르기만 10분이 걸리고
2초짜리 서명 확인이 제한 시간을 넘겨 다 구운 버전이 막혔다. 대신 이 맥북이 잠들거나 덮여 있으면 발행이 멈추고, 깨면 다음 tick 이 이어 간다.
소스와 상태, LFS 캐시는 Desktop·Documents·Downloads 밖에 둔다. 상시 정책 파일은 저장소 밖의 소유자 전용 0600 파일이고 저장소·기계 id·preview 피드·Mac·현재 minor의 패치 증가·서명 팀·공증 프로필·LFS 경로에 결속된다.

LFS 경로는 `~/.local/share/kasaterm-lfs` 다. 미니 LFS 서버([fast-patch-release.md](fast-patch-release.md) 「미니 LFS 서버」)의 객체를 옮길 때 한 번 받아 두었고, 그 뒤에 올라온 그림은 checkout 이 서버에서 받아 여기에 쌓는다. 2026-09-29 GitHub LFS 예산 초과로 controller 가 멈춘 뒤 합쳤다(정책 revision 4).

직렬 controller는 상태 폴더의 0700 `target/`에 컴파일 캐시를 재사용한다. 계획별 소스·검사 결과·서명 산출물은 계속 분리하며, 새 커밋의 검증을 캐시가 대신하지 않는다.

```sh
python3 -m tools.release.auto --state-dir /절대/상태폴더 enable \
  --controller 기계_ID --minor 0.2 \
  --lfs-storage ~/.local/share/kasaterm-lfs \
  --keychain ~/Library/Keychains/login.keychain-db
python3 -m tools.release.auto --state-dir /절대/상태폴더 install \
  --source /절대/controller소스 --python /절대/python3 --apply
```

`install`은 `--apply`가 없으면 LaunchAgent 내용을 보여줄 뿐이다. 서명 키·비밀번호·공증 자격 내용은 정책이나 로그에 넣지 않는다. 기존 키체인과 이름 있는 공증 프로필을 쓴다.

- 로그인 열쇠고리로 서명하면 다른 팀의 Developer ID 가 함께 있어도 정책의 팀 것만 쓴다(`macsign.local_signing` 의 `KASATERM_SIGN_TEAM`). 로그인해 있는 동안 풀려 있으므로
  `--unlock-signing` 은 주지 않는다. 서명 전용 열쇠고리(`codesign.keychain-db`)를 쓰는 미니 같은 기기에서만 준다.
- 공증 프로필을 `--keychain` 없이 저장한 맥에서는 로그인 열쇠고리 파일을 짚어 물으면 「없다」고 나온다. 그래서 그때는 열쇠고리를 짚지 않는다(`macsign.notarize_command`).

### controller 를 다른 맥으로 옮기기

발행하는 맥은 늘 하나여야 한다. 옛 맥을 먼저 끄고 새 맥을 켠다.

1. 새 맥에서 LaunchAgent 가 띄운 셸로 서명·`notarytool history`·`gh api`·`ssh <굽기 자리>` 가 창 없이 되는지 본다. 터미널에서 되는 것과 다를 수 있다.
2. 옛 맥에서 `disable`. 태그가 붙은 계획이 진행 중이면 끝날 때까지 기다린다 — 태그 없는 계획은 버려도 된다.
3. `queue.json` 을 새 상태 폴더로 옮긴다. 안 옮기면 「마지막 발행」을 몰라 옛 등록을 모두 새 후보로 본다. `active` 는 비우고, 태그 없이 남은 요청은
   `replan` 이 하듯 `{"state":"queued","cancelled_plans":[…]}` 로 바꾼다. 계획 폴더와 target 은 옮기지 않는다.
4. 소스와 상태 폴더에 `rustup override set <버전> --path <폴더>` 를 건다. 굽는 rust 버전은 controller 의 `rustc -V` 를 따르고(원격도 그 버전으로 굽는다),
   사람이 쓰는 맥의 기본 rust 는 다를 수 있다 — 2026-12-25 이 맥의 기본은 1.95, 그동안 내던 버전은 1.98.1 이었다.
   LaunchAgent 의 python 은 uv 가 깐 것을 준다. Homebrew 것은 버전을 올릴 때 경로가 사라져 tick 이 뜨지 못한다.
5. 새 맥에서 `enable` → `install --apply`. `symbols/` 는 지난 Windows 덤프를 풀 때 쓰니 따로 복사한다.

알림 배너의 큰 아이콘을 학생 얼굴로 그리는 대화 알림 권한은 Developer ID 프로파일이 있어야 실린다. App ID `com.kasa.kasaterm`에 Communication Notifications를 켜고 `MAC_APP_DIRECT` 프로파일을 controller의 `~/.config/kasaterm/signing/kasaterm-developer-id.provisionprofile`(또는 `KASATERM_MAC_PROFILE`)에 둔다. 프로파일이 없거나 팀·번들 id·서명 인증서가 안 맞으면 `scripts/mac-provision.py`가 까닭을 남기고, 버전은 권한 없이 서명돼 앱 아이콘 배너로 돌아간다. 인증서를 새로 받으면 프로파일도 새로 받는다.

`enable` 은 정책의 `platforms` 를 `["macos","windows"]` 로 봉인한다. 그 전에 봉인한 `["macos"]` 정책은 그대로 유효하고 mac 만
낸다 — 코드가 주인이 허가한 범위를 넓히지 않는다. Windows 를 싣으려면 controller 에서 `enable` 을 다시 친다(같은 인자, 정책 revision 이
오른다). 진행 중인 계획은 옛 정책 해시에 묶여 있으니 `status` 의 `queue.active` 가 비었을 때 친다. 계획은 정책이 허가하고 그 커밋의
Windows 앱이 preview 피드를 알 때(`win_sparkle.rs` 에 `appcast-win-preview.xml`), 또는 승격 버전이고 그 앱에 안정 버전 피드를 읽는 업데이터가
있을 때 Windows 를 싣는다. 앱이 채널 고르기를 걷고 안정 버전 피드만 읽게 된 v0.2.336 은 이 조건이 옛 것이라 Windows 없이 나갔다.

```sh
python3 -m tools.release.auto --state-dir /절대/상태폴더 status
python3 -m tools.release.auto --state-dir /절대/상태폴더 disable
python3 -m tools.release.auto --state-dir /절대/상태폴더 observe
```

`disable`은 미착수 controller 작업을 막는다. 이미 외부 태그·DMG 업로드가 시작된 트랜잭션은 CI가 검증 후 피드 게시를 마무리할 수 있다. 이미 시작한 외부 작업을 취소했다고 보고하지 않는다. 이 경계는 `publication.commit_point`와 `ci_may_finish_after_disable`에 기록한다.

정책을 껐다 다시 켠 뒤에는 같은 범위의 정확한 계획만 `reauthorize <plan_id>`로 재허가한다. 태그가 없는 계획만 `replan <plan_id>`로 새 검사·계획을 요청할 수 있다. 이미 태그가 있는 계획을 버리고 다른 릴리스를 만들어 우회하지 않는다. 예외는 같은 버전 번호를 다른 길(수동 태그·Windows 먼저 내기)이 먼저 낸 경우 하나다 — 이 계획의 태그 단계 기록이 없고 원격 태그 커밋이 이 계획이 구운 버전 커밋과 다르면, 이 계획의 dmg 는 그 태그에 붙을 수 없어 `blocked`(원격 태그가 구운 버전의 커밋이 아니다)에서 영영 못 나온다. 그때는 `replan` 이 받아 줘 다음 버전 번호로 넘어가고, 그 버전은 먼저 낸 쪽 플랫폼만 남는다(2026-11-18 v0.2.245).

## 처음 한 번: 받는 기기

앱 안 업데이터는 모두 정식 피드를 본다 — 맥 `https://update.kasa.page/kasaterm/stable/macos.xml`(못 읽으면 `https://2rami.github.io/kasaterm/appcast.xml`),
Windows `https://update.kasa.page/kasaterm/stable/windows.xml`(못 읽으면 `https://2rami.github.io/kasaterm/appcast-win.xml`).
기기마다 고르는 것은 「업데이트 자동 받기」 하나이고, 받는 버전은 어느 쪽이든 같다.

값은 기기별 `settings.json`(Mac `~/.config/kasaterm/settings.json`, Windows `%USERPROFILE%\.config\kasaterm\settings.json`)의
`automatic_update_on_quit` 다. **값이 없으면 켬**이고, 사람이 토글로 끈 기기만 `false` 가 적혀 끈다. 계정 공통 설정 동기화에는 포함하지 않는다
(끈 값이 다른 기기로 가지 않고, 동기화가 그 값을 지우지도 않는다 — `account_sync` 시험). 앱은 켤 때 한 번 읽는다 — 바꾼 뒤 한 번 껐다 켠다.

```json
{"automatic_update_on_quit":false}
```

- 켬(기본): 켠 지 10초 뒤와 한 시간마다 확인하고, 찾은 버전을 묻지 않고 받는다. 맥은 아래 조건이 맞으면 저절로 다시 켠다.
- 끔: 맥은 Info.plist 의 하루 주기, Windows 는 켠 지 10초 뒤와 하루마다 확인한다. 찾은 버전은 창 위쪽 알림이 받을지 묻는다.
- 「앱 일반」의 「업데이트 자동 받기」 토글이 이 값을 쓰고 `update_channel` 을 지운다. 끄면 지금 실행의 자동 받기·다시 켜기도 바로 멈춘다.
- 이전 버전이 남긴 `update_channel` 은 읽지 않는다. 「안정 버전」을 고른 기기도 켬이다 — 그 선택은 어느 버전을 받을지였지 스스로 받기를 거절한
  것이 아니고, 이제 두 채널이 같은 파일이라 가를 것이 없다. 사용자가 정한 기본(켬)을 따른다.
- 카사런처의 채널 선택(`KasaLauncher/channels.json`)은 앱 안 업데이터가 읽지 않는다.

> 바뀜(2026-12-17, 둘째): 그 전에는 `automatic_update_on_quit: true` 일 때만 켬이라 새 설치는 꺼져 있었고, `update_channel:"stable"` 이 남은
> 기기는 켜도 끈 것으로 읽었다. 사용자가 「기본 켜짐」으로 정했다.
> 바뀜(2026-12-17): 그 전에는 `{"update_channel":"preview","automatic_update_on_quit":true}` 두 키가 모두 있어야 preview 피드(`appcast-preview.xml`)를
> 한 시간마다 보고 스스로 받았다. `update_channel` 이 `preview` 면 자동 받기를 꺼도 preview 피드를 봤고, 카사런처가 채널을 정하면 앱은 런처의 채널을 따랐다.
> 버전이 두 채널에 같은 파일로 나가면서 채널 고르기를 걷고 토글 하나만 남겼다.

이 동작을 지원하는 앱을 처음 한 번 전달해야 한다. 이후 자동 받기를 켠 정식 설치본은 켠 지 10초 뒤와 한 시간마다 정식 피드를 확인한다(`checkForUpdatesInBackground`).
이 프로세스에서만 Sparkle 자동 확인·자동 받기를 꺼 두므로(`NSArgumentDomain`) Sparkle 의 확인은 버전을 찾기만 하고 받지 않는다 — 받기는 앱이 카드에서 누른다.
설치본의 부모 폴더에 쓸 수 없으면 자동 받기를 켜도 끈 것과 같은 수동 길로 둔다(그 전에는 업데이터를 아예 켜지 않았다).

- 화면은 앱이 그린다 — `SPUStandardUpdaterController` 대신 `SPUUpdater` 에 앱의 사용자 드라이버(`KasatermUserDriver`, `macos_sparkle.rs`)를 넘긴다.
  Sparkle 이 부르는 단계(찾음·받는 중·푸는 중·준비됨·설치 중·최신·오류)가 설정 줄·위쪽 알림·하단바에 서고, 그 단추가 쥐고 있던 Sparkle 의 답을
  부른다. 피드·EdDSA 확인·설치·다시 켜기는 그대로 Sparkle 몫이다. 표준 창일 때는 일반 앱이면 「앱이 다시 활성화될 때」까지 창이 미뤄졌다 — 카드는
  늘 그 자리에 서고, 키보드로는 못 누른다(타자 중 Return 이 「다시 켜기」를 누르지 않게).
- 찾은 버전(자동 받기를 끈 기기)은 위쪽 알림이 [건너뛰기][받기]로 묻는다. [받기]는 받고(배지의 원이 찬다) 서명을 확인하고 풀어 「준비됐어요」로
  간다. 설정 줄·하단바의 「지금 확인」은 그 줄에서 바퀴살이 돌고 결과도 그 줄에 선다. 계정 메뉴의 「업데이트 확인」은 결과를 위쪽 알림이 바로
  말한다(「찾는 중」은 번쩍이지 않는다, 「최신 버전이에요」는 4초 뒤 걷힌다).
- 준비된 버전의 줄·알림은 지금 다시 켜면 끊길 일을 2초마다 다시 재 주의 색으로 보이고, 그때 주 단추는 「그래도 다시 켜기」가 된다 — 누르는 것이
  확인이라 따로 OS 시트를 띄우지 않는다. 종료는 winit `exiting`을 지나 세션이 저장된다.
- 알림의 ×·위로 밀기는 그 단계 동안 알림을 숨긴다(찾은 버전이면 [나중에]). [나중에]는 받은 버전은 Sparkle 설치기가 쥐고 있다가 다음 정상 종료 때 설치한다(다시 켜지는 않는다). 「업데이트 확인」을 누르면 받은 버전을
  다시 받지 않고 「준비됐어요」로 다시 묻는다.
- **기다리는 동안 더 새 버전이 나오면 그것으로 갈아탄다.** Sparkle 은 찾았거나 받아 둔 버전의 답을 받을 때까지 다음 확인을 열지 않고, 다시 확인해도 받아 둔 것을
  다시 내민다. 그대로 두면 다시 켠 뒤에야 더 새 버전을 알고 또 다시 켜야 한다(0.2.394 를 받아 둔 맥이 0.2.395 가 나온 뒤에도 0.2.394 를 권했다). 그래서 앱이
  10분마다(`NEWER_EVERY`), 그리고 「업데이트 확인」을 누를 때 피드를 직접 읽는다. 더 새것이면 받아 둔 설치를 거두고(`SPUUserUpdateChoiceSkip` — 미루기만
  하면 끌 때 옛 버전이 깔린다) Sparkle 로 새로 확인한다. 받는 중·설치 중은 끝까지 둔다. 자동 받기를 끈 기기가 받아 둔 것은 사람이 고른 것이라 확인을
  누를 때만 본다. Windows 는 한 시간마다의 확인이 같은 판정(`update_card::gives_way`)으로 바꾼다.
- 자동 받기를 켠 기기는 찾은 버전을 앱이 스스로 받는다(버전마다 한 번 — 받다 실패하면 같은 버전을 되풀이해 받지 않는다).
- **저절로 다시 켜기(맥)** — 준비된 버전은 자동 받기를 켠 기기이거나 그 버전에 「쉴 때 다시 켜기」를 고른 때, 아래가 모두 맞으면 앱이 [다시 켜기]를 누른다.
  - 카사텀을 5분(`update_card::UNUSED`) 동안 안 썼다(2026-12-26 「조작이 5분간 없으면」) — 둘 중 하나:
    - 창이 하나도 안 보인 지 5분 — 본창·별도창·설정 창이 모두 가려졌거나 내렸거나 다른 데스크톱·앱 숨김이다(본창은 winit `Occluded`,
      나머지는 NSWindow `occlusionState`). 그동안 다른 앱을 쓰고 있어도 된다.
    - 창이 보이면 이 맥의 자판·마우스·트랙패드를 5분 동안 아무도 안 만졌다(`CGEventSourceSecondsSinceLastEventType`). 카사텀은 늘 앞에
      띄워 두는 앱이라 창이 안 보일 때가 거의 없어 받은 버전이 몇 시간씩 기다렸다.
    - 다른 기기의 미러에서 이 맥의 칸에 친 지 5분이 안 됐으면(`kasa_http::since_remote_typing`) 둘 다 기다린다. 이 맥 앞에 아무도 없어도
      밖에서 쓰는 중이면 다시 켜는 2초 사이 친 글자가 사라진다.
    셸은 앱 밖 프로세스가 쥐어 다시 켜도 그대로라 보던 화면이 2초쯤 다시 서는 것만 남는다.
  - 끊길 일이 없다(2초마다 다시 잼): 앱이 직접 쥔 셸에서 일하거나 사람을 기다리는(승인·질문) 학생·뒤에서 도는 학생 일·학생이 아닌 창에서 도는
    명령, 저장 안 한 문서, 세션 복원 중. 앱 밖 프로세스가 쥔 셸([pty-holder.md](pty-holder.md))은 다시 켜도 그대로 돌아 세지 않는다.
    누르기 직전에 한 번 더 잰다.
  - 덮개가 닫혀 있지 않다(외부 화면 없이)·주 화면이 잠들어 있지 않다 — 그 사이 다시 켠 앱은 그릴 화면이 없어 열었을 때 칸이 멈춰 보인다.
  전체 화면은 막지 않는다 — 전체 화면이었던 본창은 다시 켜면 전체 화면으로 돌아온다(`window.json` 의 `fullscreen`).
  자리를 비웠는데 끊길 일 때문에 못 켰으면, 사람이 돌아왔을 때 위쪽 알림이 무엇이 끊기는지 이름을 싣고 [쉴 때 다시 켜기][그래도 다시 켜기]로
  묻는다. 덮개·화면 잠은 알림 없이 기다린다. 기다리는 동안 앱은 2초마다 깨어 다시 잰다(`update_deadline`).
  다시 켜기 직전 설정 파일 옆에 `update-relaunch` 표식을 두고, 다음 실행은 그 표식(15분 안)을 보면 「복원할까요」를 묻지 않고
  복원한다. 사람이 [다시 켜기]를 눌러도 같다.
  > 바뀜(2026-12-17): 그 전에는 끊길 일이 없고 이 맥을 아무도 10분 넘게 안 만졌을 때(`CGEventSourceSecondsSinceLastEventType`) 켰고,
  > 덮개·화면 잠·전체 화면은 보지 않았다.
  > 바뀜(2026-12-22): 창이 안 보일 때만 켰고, 전체 화면 창이 있으면 기다렸으며, 일하는 학생은 앱 밖 프로세스가 쥔 셸이어도 기다렸다.
  > 바뀜(2026-12-26): 창이 3초 안 보이거나 1분 동안 손을 안 대면 켰고, 다른 기기에서 치는 것은 보지 않았다.
- 자동 받기를 끈 기기도 같은 드라이버와 정식 피드를 쓴다. 확인 주기는 Info.plist 그대로다.

### Windows

MSI 로 설치한 버전(`C:\Program Files\kasaterm`)만 스스로 받는다. 휴대용 버전은 업데이터가 없어 릴리스 페이지로 안내한다.

- 확인은 켠 지 10초 뒤, 그 뒤 자동 받기를 켠 기기는 한 시간·끈 기기는 하루마다다(맥과 같은 간격). 앱이 피드를 직접 읽어 버전을 견주고, 새 버전이면
  맥과 같은 단계를 설정 줄·하단바에 싣는다(`win_update.rs`). 자동 받기(기본 켬)면 묻지 않고 받고, 끈 기기는 창 위쪽 알림(wgpu)이 받을지 묻는다.
  WinSparkle 은 걷었다 — 그 창은 OS 모양으로 고정이라 앱 화면과 맞출 수 없었다.
- **저절로 다시 켜기**: 맥과 같은 때(5분 동안 안 씀·끊길 일 없음)에 앱이 스스로 바꾼다. 손을 뗀 시간은 `GetLastInputInfo`, 창이 안 보임은 모두 내려 둔 때다.
  MSI 는 기기 전체 설치라 앱이 직접 깔면 관리자 확인(UAC)을 사람이 눌러야 하고, 아무도 없으면 앱이 꺼진 채 멈춘다. 그래서 LocalSystem 으로 도는
  화면 서비스 `KasatermScreen` 이 깐다([screen-service-split.md](screen-service-split.md) 「새 버전 설치」). 앱은 그동안 그대로 돌고, 깔리면 다시 켜기만
  남는다(`RestartPending`). 설치하는 사이 사람이 돌아왔으면 다시 자리를 비울 때까지 기다리고 알림이 「설치는 끝났어요」라고 말한다.
- 서비스가 설치를 모르는 이전 버전이거나(`hello` 의 `install`) 맡겼다가 실패했으면 그 실행에서는 저절로 다시 켜지 않는다. 준비되면 알림이 「다시 켜기 뒤 관리자
  확인을 누르면 바뀌어요」로 묻고, 사람이 누르면 아래 도우미 길로 간다.
- [받기]는 `curl.exe` 로 `%LOCALAPPDATA%\kasaterm\updates\self\` 에 `.part` 로 받고, 크기와 EdDSA 서명(맥 Sparkle 과 같은 공개키)을 확인한 것만
  `.msi` 로 옮긴다. [건너뛰기]는 그 버전을 설정 `update_notice_dismissed` 에 적어 더 새 버전까지 다시 묻지 않는다(사람이 누른 확인은 다시 보인다).
- 다시 켜기는 도우미를 띄우고 앱이 정상 종료(`UpdateExit`)한다. 이미 깔렸으면 도우미는 앱이 꺼지길 기다렸다 새 버전을 띄우기만 한다(`relaunch_powershell`).
  아직이면 원격 업데이트 창구와 같은 MSI 도우미(`swap_powershell`)가 MSI 해시를 다시 재고 `msiexec /passive` 로 설치한 뒤(관리자 확인 UAC 는 사람이 누른다) 앱을 다시 띄운다.
  다시 뜬 앱은 도우미 기록에 `booted` 를 적고 「새 버전으로 바뀌었어요」 알림을 세운다. MSI 가 실패하면 Windows Installer 가 이전 버전을 두고 도우미가 그 버전을 다시 띄운다.
- MSI 설치기 화면은 한국어(`ko-kr.wxl`)·앱 그림이다([design.md](design.md) 「설치 화면」).

### 0.2.18~0.2.27 에서 넘어오기

이 버전들은 자체 알림 「새 버전 있어요 [업데이트]」를 띄웠다. [업데이트]는 이 프로세스에 자동 받기를 켜고 확인을 다시 돌렸지만, Sparkle 은 자동 받기 대신 표준 창 경로를 골랐다(2026-10-02 `scripts/update-rig.py` 리그 재현). 표준 창은 일반 앱이면 다시 활성화될 때까지 미뤄져, 앱 안에서 누른 사람에겐 진행 표시 없이 아무 일도 없었다.

넘어오는 길: [업데이트]를 누른 뒤 표준 「새 버전 있음」 창이 안 보이면 다른 앱을 한 번 눌렀다 kasaterm 으로 돌아온다. 그 창에서 [업데이트 설치]를 누르면 받고 풀고 **묻지 않고 바로** 다시 켠다(옛 위임이 즉시 설치한다). 학생 일이 끝난 뒤에 누른다. 「앞으로 자동으로 받기」 칸은 꺼도 되고 켜도 새 버전에선 무시된다.

최초 전달은 `python3 -m tools.release.bootstrap stage --app <설치본> --source <검증한 새 번들> --expected-machine <기기 id> --expected-sha256 <실행파일 SHA-256> --expected-version <버전>`으로 준비한다. 이 단계는 실행 중인 설치본을 바꾸지 않는다. 반환된 id를 `arm --plan <id> --python <Desktop 밖의 절대 Python 경로>`에 주면 전용 LaunchAgent가 프로세스 종료를 기다린다.

기기 id·bundle id·실행파일명·버전·서명 팀·해시를 다시 확인하고 macOS 원자 교환으로 두 번들을 바꾼다. 이전 번들은 전용 backup으로 보존하며 앱을 강제 종료하거나 재실행하지 않는다. `status --plan <id>`로 설치 여부를 확인한다. 등록 응답이 불확실하면 새 helper를 중복 등록하지 않고, `rollback_required`는 원본과 신규 번들을 보존한 채 운영자가 확인한다. Kasaterm의 정상 종료 후에만 자동 받기 설정(`update_channel: "preview"` · `automatic_update_on_quit: true`)을 기존 설정에 병합한다. Viewer만 갱신할 때는 공통 설정을 바꾸지 않는다.

자동 받기 업데이터를 시작한 프로세스에서는 Sparkle이 설치를 전담한다. 새 버전 줄·위쪽 알림·다시 켜기 확인을 바꿨으면 `docs/verify-app.md` 「업데이트 리그」로 실제 Sparkle 흐름을 돌려 본다. 로컬 dist 자기설치와 기존 원격 app-update 도우미를 함께 실행하지 않는다. 개발 실행·격리 검증·Lite는 이 자동 설치를 켜지 않는다. 자동 받기를 끈 기기는 기존 업데이트 선택을 유지한다.

## 안정 버전 보호

- `.github/release-channel.json`은 버전 커밋의 채널·태그·부모 SHA·플랫폼을 고정한다. CI는 그 태그의 파일을 검증하고 분기한다.
- 승격 표식이 없는 preview 태그(v0.2.335 까지)는 GitHub prerelease·`latest=false`·preview 피드만 쓴다. `feed_publish` 가 채널로 피드 자리를 정하고, 승격(`--promote`)이 아니면 preview 가 안정 버전 자리를 가리킬 때 거절한다. 승격 표식이 있는 태그는 위 「정식 승격」대로 검증·공개 피드 확인을 마친 뒤에만 안정 버전 피드·Latest 를 바꾼다.
- 나쵸 단발 승인 길([fast-patch-release.md](fast-patch-release.md))은 코드로 남아 있지만 정식 버전은 자동 줄이 낸다. 두 허가를 같은 작업에서 섞지 않는다.
- 버전·태그·파일 해시·서명·공증 검사를 낮추지 않는다. main이 움직이면 preview는 위 합침 커밋으로, stable은 재계획으로, 피드는 검증한 피드 커밋을 비교 후 다시 제출한다. 강제 push는 하지 않는다.
- 모바일 바이너리는 이 Mac 경로의 대상이 아니다. 폰 앱은 설치 링크 버전(`mobile/tool/adhoc.sh`, [절차](ios-adhoc-install.md))으로 따로 올린다. TestFlight는 2026-10-01부터 쓰지 않는다.
