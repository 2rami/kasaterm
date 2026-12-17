# 개인 기기의 빠른 업데이트

일반 사용자는 기존 안정판을 받는다. 빠른 업데이트에 참여한 기기(Mac·Windows)만 별도 preview 피드를 확인한다. 새 판이 있으면 두 OS 모두 앱 안 오른쪽 아래에 새 판 카드(`update_card.rs`: 찾음 → 받기 → 진행 막대 → 다시 켜기)가 선다. 참여 기기는 사람의 「내 기기」라 묻지 않고 받는다. 맥은 받은 판을 아무도 안 쓰고 끊길 일도 없을 때 저절로 다시 켜고 칸·세션을 복원한다. Windows 는 받아만 두고 [다시 켜기]와 관리자 확인(UAC)을 사람이 누른다(2026-11-20 사람이 골랐다).

## 작업 완료와 발행

1. 에이전트는 수정·검사·커밋을 끝내고 정확한 커밋을 `origin/main`에 올린다. 다른 작업자의 미완성 변경은 포함하지 않는다.
2. 같은 저장소에서 `python3 -m tools.release.auto enqueue <40자리 커밋 SHA>`를 실행한다. 이것은 `preview-ready/<SHA>` 원격 태그 하나만 멱등 등록한다. 임의 브랜치나 아직 main에 없는 커밋은 발행하지 않는다.
3. 전용 controller가 대기열을 직렬 처리한다. 깨끗한 별도 checkout에서 검사 → 패치 버전 증가 → Developer ID 서명 → 공증 → 태그·prerelease → CI 검증·EdDSA → preview 피드 순서다.
   정책이 Windows 를 허가하면 같은 판의 Windows MSI 가 아래 「Windows 덤」으로 뒤따른다.
4. 완료는 명령 종료 코드가 아니라 `feed` 단계까지 검증된 상태다. CI 대기 중인 작업을 성공으로 보고하지 않는다. 실패·대기는 상태와 원인을 남긴다.

검사는 앱과 기반 크레이트·화면 서비스 18개를 한 Cargo 호출에 함께 넣는다. 호출마다 합쳐지는 macOS 의존성 기능이 제품 빌드와
같도록 유지하며, 각 패키지의 시험을 이름 필터 없이 전부 실행한다. 실패·시간 초과는 그대로 발행을 막는다.

### 검사 자리 — 사용량을 보고 고른다

검사(시험만, 결과물 없음)는 controller 와 ssh 로 닿는 맥 가운데 지금 일꾼을 더 많이 낼 수 있는 곳에서 돈다
(`tools/release/verify_hosts.py`). 서명·공증은 열쇠고리·공증 프로필이 있는 controller 에서만 한다. Rust 굽기는 아래 「굽기 자리」.

- 일꾼 수 = min(코어 − 5분 부하, 메모리 여유 ÷ 3GB, 8). 메모리 여유는 `kern.memorystatus_level`(Activity Monitor 의 메모리 여유)이다.
  스왑 사용량은 지난 흔적이라 보지 않는다.
- 원격 후보는 `KASATERM_VERIFY_HOSTS`(쉼표·공백 목록, 비우면 원격 없음), 기본은 미니 ssh 설정의 `macbook-hifumi`(회사 맥북, 미니로 오는 역터널)와
  `homehub-wan`(모묘모 맥북, 서울 관문 역터널)이다. 모묘모 맥북은 미니 `homepc` 열쇠를 `restrict,from="127.0.0.1,::1"` 로만 받는다.
  Windows 집 PC 는 맥 시험을 못 돌려 후보가 아니다. 후보끼리 일꾼 수가 같으면 목록 앞쪽이다.
  사람이 쓰는 기기라 코어 둘을 남기고, 전원에 꽂혀 있고 디스크 여유가 40GB 이상일 때만 맡기며, `nice 10` 으로 돌린다.
  controller 보다 일꾼이 많을 때만 원격을 고른다. controller 는 늘 1개 이상이고, `CARGO_BUILD_JOBS` 가 있으면 그 값으로 고정한다.
- 원격은 그 기기의 `~/.local/share/kasaterm-verify` 에 전용 사본(`repo/`)과 이어 쓰는 `target/` 을 두고, 계획 커밋을 checkout 해
  controller 와 같은 rust 판(`cargo +<판>`, 없으면 `--no-self-update` 로 깐다)으로 같은 명령을 돌린다. 한 기기에 자리는 하나라
  다른 계획의 검사가 남아 있으면 멈추고 새로 띄운다.
- 띄운 뒤에는 tick 마다 상태만 읽는다. 그동안 verify 단계는 `waiting` 이고 대기열 항목도 `waiting`(까닭에 「… 에서 검사 중 · N분째」)이다.
  미니에서만 검사하던 때처럼 새 등록이 와도 검사가 끝날 때까지 기다린다 — 등록이 잦은 날 검사가 끝나지 못하는 일을 막는다.
- 준비(clone·fetch·LFS·rust 판)가 실패하거나 20분 넘게 닿지 않으면 그 계획은 controller 에서 검사한다. 시험이 실패하면
  한 번 더 돌리고, 또 실패하면 새 계획이 올 때까지 그 실패를 그대로 둔다. 2시간이 넘으면 멈추고 시간 초과로 막는다.
- 고른 자리와 기기마다의 판정은 verify 단계 기록(`place`·`seen`)에, 원격 진행은 계획 `work/verify-remote.json` 에 남는다.
- 원격 상태를 손으로 볼 때: 그 기기의 `~/.local/share/kasaterm-verify/run/`(`plan`·`commit`·`exit`·`why`·`test.log`).

### 굽기 자리 — Rust 바이너리는 맥북에서

controller(미니)는 굽기를 일꾼 하나(`CARGO_BUILD_JOBS` 기본 1)로, 계획마다 새 워크트리에서 해 release 굽기만 40분을 넘겼다
(2026-12-10 0.2.312). 그래서 공증에 낼 판의 Rust 바이너리(`kasaterm`·`kasaterm-cli`·`kasa-acp`·`kasaterm-screen`)는 원격 맥에서 굽고,
번들·서명·dmg·공증은 controller 가 한다(`tools/release/build_hosts.py`). 처음 굽기(빈 target)가 이 맥북 일꾼 4개로 8분이었다.

- 후보와 재기는 검사와 같다(`KASATERM_VERIFY_HOSTS`, 전원·디스크·`nice 10`). 다만 굽기는 원격이 controller 만큼만 낼 수 있어도
  원격이고, 부하가 높아도 메모리가 허락하면 일꾼 4개까지는 쓴다 — 사람 맥북은 늘 5분 부하가 10 안팎이라 검사 규칙으로는 하나뿐이다.
- 버전 커밋은 controller 의 격리 워크트리에만 있어 `git bundle`(`HEAD ^계획커밋`)로, 레포가 무시하는 `Cargo.lock` 은 controller 의
  것을 scp 로 보내 `--locked` 로 같은 의존성 판을 굽는다. 원격은 `~/.local/share/kasaterm-build` 의 전용 사본(`repo/`)·`target/`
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
키로 서명해 `docs/appcast-win-preview.xml` 하나만 게시한다. 게시는 mac 과 같은 `feed_publish` 다 — 태그 커밋·채널·플랫폼,
판·주소·크기·산출물 해시, 저장소 공개키로 서명 확인, main CAS, Pages 빌드와 공개 피드 대조.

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
  20분 굽기를 버리게 하지 않는다. 판 번호는 원격 태그로 오르니 Windows 피드가 판을 되돌리지 못한다.
- Windows 덤이 실패하면 그 판의 Windows 만 빠진다. 고친 뒤 `gh workflow run release.yml --repo 2rami/kasaterm --ref main -f tag=vX.Y.Z -f platforms=windows`
  로 다시 부른다. 늦은 판이 이미 나갔으면 `feed_publish` 가 옛 판으로 덮기를 거절한다.
- 안정판은 예전대로 한 실행에서 두 피드를 한 커밋으로 낸다. `windows` 실행은 Windows 를 싣는 preview 태그에만 열린다.
- Windows 굽기는 `kasaterm.pdb`·`kasaterm_cli.pdb`·`kasa_acp.pdb` 를 릴리스 자산이 아니라 그 실행의 산출물
  `kasaterm-windows-pdb`(보존 90일)로만 남긴다. controller 는 tick 마다 끝난 release.yml 실행에서 그것을 받아
  `<상태폴더>/symbols/<태그>/` 에 계속 둔다(`tools/release/symbols.py`). 받지 못해도 출시는 그대로 가고, 산출물이 없던 실행은
  `symbols/.no-artifact.json` 에 적어 다시 묻지 않는다. 집 PC 덤프의 `kasaterm.exe + 오프셋` 을 함수로 바꿀 때 그 판의 PDB 를 쓴다.

CI의 피드 push만으로는 GitHub Pages가 다시 빌드되지 않는다. appcast job에만 `pages: write`를 주고,
검증된 피드 커밋 뒤 기존 `main:/docs` 사이트에 빌드를 한 번 요청한다. 게시 커밋을 포함한 Pages 빌드 성공과
공개 피드의 버전·주소·서명·크기를 최대 60회(확인 사이 10초) 대조한다. 실패·시간 초과는 CI 실패이며,
이미 올라간 피드 커밋·태그·산출물을 되돌리거나 새 릴리스를 만들지 않는다. 사이트 설정도 자동 변경하지 않는다.
원인을 해결한 뒤 해당 appcast job만 명시적으로 재실행하면 같은 검증 피드를 확인하고 Pages 게시를 재시도한다.

legacy Pages 빌드는 가끔 까닭 없이 실패하거나 15분씩 「빌드 중」에 머문다(2026-10-02 v0.2.28: 피드 커밋 빌드가 15분 뒤 실패,
다음 빌드는 20초). 그래서 게시 커밋을 품은 빌드가 실패했거나 같은 빌드가 3분(`PAGES_STALL` 18회) 넘게 대기·빌드 중이면 빌드를
두 번까지 다시 요청한다(`PAGES_REBUILDS`). 그래도 못 끝내면 `KASATERM_APPCAST_PAGES_UNFINISHED` 표식을 남기고 실패한다.
controller 는 게시 job 만 실패하고 표식이 `KASATERM_APPCAST_CAS_EXHAUSTED`·`KASATERM_APPCAST_PAGES_UNFINISHED` 중 하나면 그 job 만
실행 시도 번호 2까지 스스로 다시 돌린다(`APPCAST_AUTO_RERUNS`, `gh run rerun <run> --job <job>`) — 같은 서명 피드를 다시 확인할
뿐 새 릴리스·태그는 만들지 않는다. 세 번째 시도도 실패하면 막힌 채 로그에 재실행 명령을 남긴다. v0.2.28 은 이 장치 전에 나흘
막혀 있다가 2026-10-06 그 job 을 손으로 다시 돌려 풀었다.
근거: [Pages의 GITHUB_TOKEN 제한](https://docs.github.com/en/pages/getting-started-with-github-pages/configuring-a-publishing-source-for-your-github-pages-site#troubleshooting-publishing-from-a-branch),
[Pages 빌드 요청과 권한](https://docs.github.com/en/rest/pages/pages#request-a-github-pages-build).

일반적인 `build-app.sh` 실행이나 자유문구 `done`만으로 공개 발행을 승인하지 않는다. 새 커밋을 검증하고 위 대기열에 등록하는 것까지가 빠른 업데이트 작업의 완료 기준이다.

### 리눅스 kasa-host — 판마다 붙는 덤

판 태그마다 `.github/workflows/kasa-host-linux.yml`이 리눅스 kasa-host를 굽어 그 릴리스에 `kasa-host-x86_64-linux-gnu`와
`.sha256`을 붙인다. VM 가재(sionic-ai/gajae-launcher)는 이것을 판과 sha256으로 고정해 업데이트 묶음에 싣는다.

- controller 흐름과 따로 돈다. 릴리스를 만들지 않고 controller가 만든 릴리스를 기다렸다 붙인다. 실패해도 맥·Windows 게시와 피드는
  그대로 나간다.
- 굽는 자리는 GitHub 러너의 `rust:1.98.1-bookworm` 컨테이너(glibc 2.36)다. 미니의 열쇠·공증과 상관없다.
- 이미 붙은 자산은 덮어쓰지 않는다. 받는 쪽이 해시를 고정하므로, 다시 구운 다른 바이트로 바꾸면 그쪽 빌드가 깨진다.
- 이 워크플로가 생기기 전의 판이나 붙이기가 멈춘 판은 `gh workflow run kasa-host-linux.yml -f tag=vX.Y.Z`로 다시 붙인다.

### 끝난 계획 거두기

계획마다 `plans/<id>/work/` 에 격리 워크트리·dmg·자산(판마다 0.9GB 남짓)이 남는다. 지우는 곳이 없어 맥미니에 38개 29GB 가
쌓였다(2026-11-13). tick 끝에 `plan_sweep.py` 가 최근 5개와 아직 안 끝난 요청(지금 굽는 것·`cancelled_plans` 포함)이
가리키는 계획은 두고 나머지의 `work/` 를 지운다 — 워크트리는 checkout 에서 `git worktree remove` 로 떼고 `prune` 한다.
`plan.json`·`state.json` 은 남긴다. 실패해도 그 tick 의 결과는 그대로다(`symbols` 와 같은 꼴).

tick 들이 같이 쓰는 `<상태폴더>/target` 도 판마다 워크스페이스 버전이 올라 우리 크레이트가 새 해시로 다시 구워지면서
옛 해시가 하루 2GB 남짓씩 쌓였다(2026-12-17, 11GB). 그 볼륨은 읽어도 atime 이 안 바뀌어 「마지막으로 쓴 때」를 볼 수 없으므로,
tick 끝에 `target_sweep.py` 가 워크스페이스 크레이트 가운데 target 의 가장 새 산출물보다 하루 넘게 먼저 만든 해시만
`.fingerprint`·`deps`·`build`·`examples` 에서 지운다. 바깥 크레이트는 오래돼도 매 굽기에 쓰이므로 두고, 기준이 지금이 아니라서
며칠 굽지 않아도 캐시가 비지 않는다. 멤버 이름은 `<상태폴더>/checkout/Cargo.toml` 에서 읽고, 못 읽으면 아무것도 안 지운다.

### 무엇을 굽나 — 등록된 커밋 그대로

controller는 마지막 발행 뒤 main에 들어온 등록 커밋 가운데 가장 새 것을 **그 커밋 그대로** 굽는다. main 끝이 아니다.
1번의 「정확한 커밋」·「미완성 변경 제외」가 등록의 뜻이라, 등록 안 된 커밋은 판에 싣지 않는 것이 정책에 맞는다.

- main 끝이 등록 안 된 커밋(폰·문서·관문만 바꾼 것 등)이어도 기다리지 않는다. 그 아래 가장 새 등록 커밋이 나간다.
- 그 판이 품은 더 오래된 등록은 「이미 나간 판에 포함」으로 끝낸다. 마지막 발행을 품지 않은 곁가지 커밋은 내지 않는다(앞 판에 실린 변경이 빠진 판이 되므로).
- 검사가 실패해 아직 굽지 못한 계획은 더 새 등록이 오면 양보한다. 다 구운 계획은 더 새 등록이 와도 먼저 낸다.

### 굽는 사이 main 이 움직이면

굽기가 20분 남짓이고 그 사이 여러 학생이 main 에 push 한다. 그래서 태그 직전 판정은 「main 이 계획 커밋 그대로인가」가 아니라
다음 셋이다(`policy.untagged_stale`).

- origin/main 이 계획 커밋을 품는다(조상이거나 같다).
- 계획 판 이상의 `v*` 태그가 원격에 없다.
- preview 피드가 계획 때 그대로다.

셋 중 하나라도 어긋나면 그 계획은 태그 없이 버리고 다음 tick 이 새 계획을 잡는다. 통과하면 태그는 계획 커밋에 판 번호·채널 기록만
바꾼 버전 커밋에 선다. main 이 계획 커밋 그대로면 그 버전 커밋을 main 에 올리고, 앞서 갔으면 **main 끝 + 버전 커밋 합침 커밋**
(트리는 main 끝 그대로에 `Cargo.toml` 판 번호 줄과 `.github/release-channel.json` 만 바꾼 것)을 태그와 `--atomic` 으로 함께 올린다.
판에 실리는 것은 태그 커밋이고, 그 사이 들어온 남의 변경은 main 에만 남는다. push 하는 사이 main 이 또 움직이면 원격이 태그 없이
그대로이므로 새 끝에 다시 합쳐 5번까지 올린다. 판 번호는 계속 오르고, 나가는 커밋은 모두 main 에 있다.

이 완화는 preview 만이다. stable(나쵸 단발 승인)은 예전대로 main 이 계획 커밋일 때만 태그를 올린다.

### controller 소스 갱신

`tools/release` 를 고쳐 main 에 올렸으면 controller 가 도는 소스 checkout 을 그 커밋으로 옮긴다. LaunchAgent 의 `WorkingDirectory` 가
그 폴더다(미니는 `~/.local/share/kasaterm-preview-controller`).

```sh
export PATH="$HOME/.local/bin:$PATH" GIT_LFS_SKIP_SMUDGE=1   # git-lfs 위치(미니). 소스는 파이썬 도구만 쓰니 그림은 안 받는다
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

controller는 Mac 한 대다. 소스와 상태, LFS 캐시는 Desktop·Documents·Downloads 밖에 둔다. 상시 정책 파일은 저장소 밖의 소유자 전용 0600 파일이고 저장소·기계 id·preview 피드·Mac·현재 minor의 패치 증가·서명 팀·공증 프로필·LFS 경로에 결속된다.

LFS 경로는 미니 LFS 서버의 저장소(`~/.local/share/kasaterm-lfs`)를 그대로 쓴다([fast-patch-release.md](fast-patch-release.md) 「미니 LFS 서버」). 사람이 올린 그림이 곧 controller 의 로컬 캐시라 격리 워크트리가 네트워크 없이 선다. 2026-09-29 GitHub LFS 예산 초과로 controller 가 멈춘 뒤 합쳤다(정책 revision 4).

직렬 controller는 상태 폴더의 0700 `target/`에 컴파일 캐시를 재사용한다. 계획별 소스·검사 결과·서명 산출물은 계속 분리하며, 새 커밋의 검증을 캐시가 대신하지 않는다.

```sh
python3 -m tools.release.auto --state-dir /절대/상태폴더 enable \
  --controller 기계_ID --minor 0.2 \
  --lfs-storage ~/.local/share/kasaterm-lfs --unlock-signing
python3 -m tools.release.auto --state-dir /절대/상태폴더 install \
  --source /절대/controller소스 --python /절대/python3 --apply
```

`install`은 `--apply`가 없으면 LaunchAgent 내용을 보여줄 뿐이다. 서명 키·비밀번호·공증 자격 내용은 정책이나 로그에 넣지 않는다. 기존 키체인과 이름 있는 공증 프로필을 쓴다.

알림 배너의 큰 아이콘을 학생 얼굴로 그리는 대화 알림 권한은 Developer ID 프로파일이 있어야 실린다. App ID `com.kasa.kasaterm`에 Communication Notifications를 켜고 `MAC_APP_DIRECT` 프로파일을 controller의 `~/.config/kasaterm/signing/kasaterm-developer-id.provisionprofile`(또는 `KASATERM_MAC_PROFILE`)에 둔다. 프로파일이 없거나 팀·번들 id·서명 인증서가 안 맞으면 `scripts/mac-provision.py`가 까닭을 남기고, 판은 권한 없이 서명돼 앱 아이콘 배너로 돌아간다. 인증서를 새로 받으면 프로파일도 새로 받는다.

`enable` 은 정책의 `platforms` 를 `["macos","windows"]` 로 봉인한다. 그 전에 봉인한 `["macos"]` 정책은 그대로 유효하고 mac 만
낸다 — 코드가 주인이 허가한 범위를 넓히지 않는다. Windows 를 싣으려면 controller 에서 `enable` 을 다시 친다(같은 인자, 정책 revision 이
오른다). 진행 중인 계획은 옛 정책 해시에 묶여 있으니 `status` 의 `queue.active` 가 비었을 때 친다. 계획은 정책이 허가하고 그 커밋의
Windows 앱이 preview 피드를 알 때만(`win_sparkle.rs` 에 `appcast-win-preview.xml`) Windows 를 싣는다.

```sh
python3 -m tools.release.auto --state-dir /절대/상태폴더 status
python3 -m tools.release.auto --state-dir /절대/상태폴더 disable
python3 -m tools.release.auto --state-dir /절대/상태폴더 observe
```

`disable`은 미착수 controller 작업을 막는다. 이미 외부 태그·DMG 업로드가 시작된 트랜잭션은 CI가 검증 후 피드 게시를 마무리할 수 있다. 이미 시작한 외부 작업을 취소했다고 보고하지 않는다. 이 경계는 `publication.commit_point`와 `ci_may_finish_after_disable`에 기록한다.

정책을 껐다 다시 켠 뒤에는 같은 범위의 정확한 계획만 `reauthorize <plan_id>`로 재허가한다. 태그가 없는 계획만 `replan <plan_id>`로 새 검사·계획을 요청할 수 있다. 이미 태그가 있는 계획을 버리고 다른 릴리스를 만들어 우회하지 않는다. 예외는 같은 판 번호를 다른 길(수동 태그·Windows 먼저 내기)이 먼저 낸 경우 하나다 — 이 계획의 태그 단계 기록이 없고 원격 태그 커밋이 이 계획이 구운 버전 커밋과 다르면, 이 계획의 dmg 는 그 태그에 붙을 수 없어 `blocked`(원격 태그가 구운 판의 커밋이 아니다)에서 영영 못 나온다. 그때는 `replan` 이 받아 줘 다음 판 번호로 넘어가고, 그 판은 먼저 낸 쪽 플랫폼만 남는다(2026-11-18 v0.2.245).

## 처음 한 번: 받는 기기

기기별 `settings.json`(Mac `~/.config/kasaterm/settings.json`, Windows `%USERPROFILE%\.config\kasaterm\settings.json`)에서
다음 두 항목을 명시한다. 계정 공통 설정 동기화에는 포함하지 않는다. 앱은 켤 때 한 번 읽는다 — 바꾼 뒤 한 번 껐다 켠다.

```json
{"update_channel":"preview","automatic_update_on_quit":true}
```

「앱 일반」에서도 두 값을 고를 수 있다. `automatic_update_on_quit`는 미리보기 자동 받기 동의 값이다. `false`로 저장해도 채널이 `preview`면 그 피드를 확인하고 직접 받을 수 있다. 카사런처가 채널을 정한 경우 앱은 런처의 채널을 사용한다.

이 동작을 지원하는 앱을 처음 한 번 전달해야 한다. 이후 정식 설치본은 켠 지 10초 뒤와 한 시간마다 `https://2rami.github.io/kasaterm/appcast-preview.xml`을 확인한다(`checkForUpdatesInBackground`). 이 프로세스에서만 Sparkle 자동 확인·자동 받기를 꺼 두므로(`NSArgumentDomain`) 확인은 판을 찾기만 하고 받지 않는다.

- 화면은 앱이 그린다 — `SPUStandardUpdaterController` 대신 `SPUUpdater` 에 앱의 사용자 드라이버(`KasatermUserDriver`, `macos_sparkle.rs`)를 넘긴다.
  Sparkle 이 부르는 단계(찾음·받는 중·푸는 중·준비됨·설치 중·최신·오류)가 새 판 카드로 서고, 카드의 단추가 쥐고 있던 Sparkle 의 답을
  부른다. 피드·EdDSA 확인·설치·다시 켜기는 그대로 Sparkle 몫이다. 표준 창일 때는 일반 앱이면 「앱이 다시 활성화될 때」까지 창이 미뤄졌다 — 카드는
  늘 그 자리에 서고, 키보드로는 못 누른다(타자 중 Return 이 「다시 켜기」를 누르지 않게).
- 찾음 카드는 [건너뛰기][나중에][받기]다. [받기]는 받고(진행 막대) 서명을 확인하고 풀어 「준비됐어요」로 간다. 계정 메뉴 판 번호 줄의 「업데이트 확인」은
  「찾는 중」 카드를 세우고, 없으면 「최신 판이에요」로 답한다(4초 뒤 걷힌다).
- 준비된 카드는 지금 다시 켜면 끊길 일(일하거나 사람을 기다리는 학생, 학생이 아닌 창에서 도는 명령, 저장 안 한 문서)을 2초마다 다시 재 주의 색으로
  보이고, 그때 주 단추는 「그래도 다시 켜기」가 된다 — 누르는 것이 확인이라 따로 OS 시트를 띄우지 않는다. 종료는 winit `exiting`을 지나 세션이 저장된다.
- [나중에]는 카드를 걷는다. 받은 판은 Sparkle 설치기가 쥐고 있다가 다음 정상 종료 때 설치한다(다시 켜지는 않는다). 「업데이트 확인」을 누르면 받은 판을
  다시 받지 않고 「준비됐어요」로 다시 묻는다.
- 참여 기기는 찾음 카드에서 앱이 스스로 [받기]를 누른다(판마다 한 번 — 받다 실패하면 같은 판을 되풀이해 받지 않는다).
  준비된 뒤에는 끊길 일이 없고 이 맥을 아무도 10분 넘게 안 만졌으면(`CGEventSourceSecondsSinceLastEventType`) 앱이 [다시 켜기]를 누른다.
  다시 켜기 직전 설정 파일 옆에 `update-relaunch` 표식을 두고, 다음 실행은 그 표식(15분 안)을 보면 「복원할까요」를 묻지 않고
  복원한다. 사람이 [다시 켜기]를 눌러도 같다. 맥 앱이 백그라운드에서 대기 중이면 업데이트 확인 시각과 유휴 만기에 스스로 깨어난다.
  자동 재시작 직전에 백그라운드 작업, 미답 질문, 세션 복원, 실행 중인 명령과 미저장 문서를 다시 확인한다.
- 안정판도 같은 드라이버를 단다. 피드·확인 주기는 Info.plist 그대로다.

### Windows 덤 — mac 을 기다리게 하지 않는다

preview 태그의 채널 기록(`.github/release-channel.json`)이 `platforms: ["macos","windows"]` 이면 CI 는 Windows 를 그 태그
실행에서 굽지 않는다. mac 피드를 게시한 뒤 `windows-followup` job 이 같은 태그로 `release vX.Y.Z (windows)` 실행을 부르고,
그 실행이 MSI 를 굽고 mac 실행이 만든 prerelease 에 붙인 뒤(만들지도·채널을 바꾸지도·있는 파일을 덮지도 않는다) 같은 EdDSA
키로 서명해 `docs/appcast-win-preview.xml` 하나만 게시한다. 게시는 mac 과 같은 `feed_publish` 다 — 태그 커밋·채널·플랫폼,
판·주소·크기·산출물 해시, 저장소 공개키로 서명 확인, main CAS, Pages 빌드와 공개 피드 대조.

- 따로 도는 실행이라 Windows 굽기(CI 에서 수십 분)의 시간·실패가 mac preview 와 controller 를 늦추거나 막지 않는다. controller 는
  mac 실행만 기다리고(`backend.tag_run_platforms`), `(windows)` 실행은 controller 의 실행 찾기에 걸리지 않는다.
- 같은 이유로 Windows preview 피드는 계획의 기준 해시(`feed_base`)에 넣지 않는다. 늦게 나간 Windows 피드가 다음 계획을 낡게 만들어
  20분 굽기를 버리게 하지 않는다. 판 번호는 원격 태그로 오르니 Windows 피드가 판을 되돌리지 못한다.
- Windows 덤이 실패하면 그 판의 Windows 만 빠진다. 고친 뒤 `gh workflow run release.yml --repo 2rami/kasaterm --ref main -f tag=vX.Y.Z -f platforms=windows`
  로 다시 부른다. 늦은 판이 이미 나갔으면 `feed_publish` 가 옛 판으로 덮기를 거절한다.
- 안정판은 예전대로 한 실행에서 두 피드를 한 커밋으로 낸다. `windows` 실행은 Windows 를 싣는 preview 태그에만 열린다.
- Windows 굽기는 `kasaterm.pdb`·`kasaterm_cli.pdb`·`kasa_acp.pdb` 를 릴리스 자산이 아니라 그 실행의 산출물
  `kasaterm-windows-pdb`(보존 90일)로만 남긴다. controller 는 tick 마다 끝난 release.yml 실행에서 그것을 받아
  `<상태폴더>/symbols/<태그>/` 에 계속 둔다(`tools/release/symbols.py`). 받지 못해도 출시는 그대로 가고, 산출물이 없던 실행은
  `symbols/.no-artifact.json` 에 적어 다시 묻지 않는다. 집 PC 덤프의 `kasaterm.exe + 오프셋` 을 함수로 바꿀 때 그 판의 PDB 를 쓴다.

CI의 피드 push만으로는 GitHub Pages가 다시 빌드되지 않는다. appcast job에만 `pages: write`를 주고,
검증된 피드 커밋 뒤 기존 `main:/docs` 사이트에 빌드를 한 번 요청한다. 게시 커밋을 포함한 Pages 빌드 성공과
공개 피드의 버전·주소·서명·크기를 최대 60회(확인 사이 10초) 대조한다. 실패·시간 초과는 CI 실패이며,
이미 올라간 피드 커밋·태그·산출물을 되돌리거나 새 릴리스를 만들지 않는다. 사이트 설정도 자동 변경하지 않는다.
원인을 해결한 뒤 해당 appcast job만 명시적으로 재실행하면 같은 검증 피드를 확인하고 Pages 게시를 재시도한다.

legacy Pages 빌드는 가끔 까닭 없이 실패하거나 15분씩 「빌드 중」에 머문다(2026-10-02 v0.2.28: 피드 커밋 빌드가 15분 뒤 실패,
다음 빌드는 20초). 그래서 게시 커밋을 품은 빌드가 실패했거나 같은 빌드가 3분(`PAGES_STALL` 18회) 넘게 대기·빌드 중이면 빌드를
두 번까지 다시 요청한다(`PAGES_REBUILDS`). 그래도 못 끝내면 `KASATERM_APPCAST_PAGES_UNFINISHED` 표식을 남기고 실패한다.
controller 는 게시 job 만 실패하고 표식이 `KASATERM_APPCAST_CAS_EXHAUSTED`·`KASATERM_APPCAST_PAGES_UNFINISHED` 중 하나면 그 job 만
실행 시도 번호 2까지 스스로 다시 돌린다(`APPCAST_AUTO_RERUNS`, `gh run rerun <run> --job <job>`) — 같은 서명 피드를 다시 확인할
뿐 새 릴리스·태그는 만들지 않는다. 세 번째 시도도 실패하면 막힌 채 로그에 재실행 명령을 남긴다. v0.2.28 은 이 장치 전에 나흘
막혀 있다가 2026-10-06 그 job 을 손으로 다시 돌려 풀었다.
근거: [Pages의 GITHUB_TOKEN 제한](https://docs.github.com/en/pages/getting-started-with-github-pages/configuring-a-publishing-source-for-your-github-pages-site#troubleshooting-publishing-from-a-branch),
[Pages 빌드 요청과 권한](https://docs.github.com/en/rest/pages/pages#request-a-github-pages-build).

일반적인 `build-app.sh` 실행이나 자유문구 `done`만으로 공개 발행을 승인하지 않는다. 새 커밋을 검증하고 위 대기열에 등록하는 것까지가 빠른 업데이트 작업의 완료 기준이다.

### 끝난 계획 거두기

계획마다 `plans/<id>/work/` 에 격리 워크트리·dmg·자산(판마다 0.9GB 남짓)이 남는다. 지우는 곳이 없어 맥미니에 38개 29GB 가
쌓였다(2026-11-13). tick 끝에 `plan_sweep.py` 가 최근 5개와 아직 안 끝난 요청(지금 굽는 것·`cancelled_plans` 포함)이
가리키는 계획은 두고 나머지의 `work/` 를 지운다 — 워크트리는 checkout 에서 `git worktree remove` 로 떼고 `prune` 한다.
`plan.json`·`state.json` 은 남긴다. 실패해도 그 tick 의 결과는 그대로다(`symbols` 와 같은 꼴).

tick 들이 같이 쓰는 `<상태폴더>/target` 도 판마다 워크스페이스 버전이 올라 우리 크레이트가 새 해시로 다시 구워지면서
옛 해시가 하루 2GB 남짓씩 쌓였다(2026-12-17, 11GB). 그 볼륨은 읽어도 atime 이 안 바뀌어 「마지막으로 쓴 때」를 볼 수 없으므로,
tick 끝에 `target_sweep.py` 가 워크스페이스 크레이트 가운데 target 의 가장 새 산출물보다 하루 넘게 먼저 만든 해시만
`.fingerprint`·`deps`·`build`·`examples` 에서 지운다. 바깥 크레이트는 오래돼도 매 굽기에 쓰이므로 두고, 기준이 지금이 아니라서
며칠 굽지 않아도 캐시가 비지 않는다. 멤버 이름은 `<상태폴더>/checkout/Cargo.toml` 에서 읽고, 못 읽으면 아무것도 안 지운다.

### 무엇을 굽나 — 등록된 커밋 그대로

controller는 마지막 발행 뒤 main에 들어온 등록 커밋 가운데 가장 새 것을 **그 커밋 그대로** 굽는다. main 끝이 아니다.
1번의 「정확한 커밋」·「미완성 변경 제외」가 등록의 뜻이라, 등록 안 된 커밋은 판에 싣지 않는 것이 정책에 맞는다.

- main 끝이 등록 안 된 커밋(폰·문서·관문만 바꾼 것 등)이어도 기다리지 않는다. 그 아래 가장 새 등록 커밋이 나간다.
- 그 판이 품은 더 오래된 등록은 「이미 나간 판에 포함」으로 끝낸다. 마지막 발행을 품지 않은 곁가지 커밋은 내지 않는다(앞 판에 실린 변경이 빠진 판이 되므로).
- 검사가 실패해 아직 굽지 못한 계획은 더 새 등록이 오면 양보한다. 다 구운 계획은 더 새 등록이 와도 먼저 낸다.

### 굽는 사이 main 이 움직이면

굽기가 20분 남짓이고 그 사이 여러 학생이 main 에 push 한다. 그래서 태그 직전 판정은 「main 이 계획 커밋 그대로인가」가 아니라
다음 셋이다(`policy.untagged_stale`).

- origin/main 이 계획 커밋을 품는다(조상이거나 같다).
- 계획 판 이상의 `v*` 태그가 원격에 없다.
- preview 피드가 계획 때 그대로다.

셋 중 하나라도 어긋나면 그 계획은 태그 없이 버리고 다음 tick 이 새 계획을 잡는다. 통과하면 태그는 계획 커밋에 판 번호·채널 기록만
바꾼 버전 커밋에 선다. main 이 계획 커밋 그대로면 그 버전 커밋을 main 에 올리고, 앞서 갔으면 **main 끝 + 버전 커밋 합침 커밋**
(트리는 main 끝 그대로에 `Cargo.toml` 판 번호 줄과 `.github/release-channel.json` 만 바꾼 것)을 태그와 `--atomic` 으로 함께 올린다.
판에 실리는 것은 태그 커밋이고, 그 사이 들어온 남의 변경은 main 에만 남는다. push 하는 사이 main 이 또 움직이면 원격이 태그 없이
그대로이므로 새 끝에 다시 합쳐 5번까지 올린다. 판 번호는 계속 오르고, 나가는 커밋은 모두 main 에 있다.

이 완화는 preview 만이다. stable(나쵸 단발 승인)은 예전대로 main 이 계획 커밋일 때만 태그를 올린다.

### controller 소스 갱신

`tools/release` 를 고쳐 main 에 올렸으면 controller 가 도는 소스 checkout 을 그 커밋으로 옮긴다. LaunchAgent 의 `WorkingDirectory` 가
그 폴더다(미니는 `~/.local/share/kasaterm-preview-controller`).

```sh
export PATH="$HOME/.local/bin:$PATH" GIT_LFS_SKIP_SMUDGE=1   # git-lfs 위치(미니). 소스는 파이썬 도구만 쓰니 그림은 안 받는다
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

controller는 Mac 한 대다. 소스와 상태, LFS 캐시는 Desktop·Documents·Downloads 밖에 둔다. 상시 정책 파일은 저장소 밖의 소유자 전용 0600 파일이고 저장소·기계 id·preview 피드·Mac·현재 minor의 패치 증가·서명 팀·공증 프로필·LFS 경로에 결속된다.

LFS 경로는 미니 LFS 서버의 저장소(`~/.local/share/kasaterm-lfs`)를 그대로 쓴다([fast-patch-release.md](fast-patch-release.md) 「미니 LFS 서버」). 사람이 올린 그림이 곧 controller 의 로컬 캐시라 격리 워크트리가 네트워크 없이 선다. 2026-09-29 GitHub LFS 예산 초과로 controller 가 멈춘 뒤 합쳤다(정책 revision 4).

직렬 controller는 상태 폴더의 0700 `target/`에 컴파일 캐시를 재사용한다. 계획별 소스·검사 결과·서명 산출물은 계속 분리하며, 새 커밋의 검증을 캐시가 대신하지 않는다.

```sh
python3 -m tools.release.auto --state-dir /절대/상태폴더 enable \
  --controller 기계_ID --minor 0.2 \
  --lfs-storage ~/.local/share/kasaterm-lfs --unlock-signing
python3 -m tools.release.auto --state-dir /절대/상태폴더 install \
  --source /절대/controller소스 --python /절대/python3 --apply
```

`install`은 `--apply`가 없으면 LaunchAgent 내용을 보여줄 뿐이다. 서명 키·비밀번호·공증 자격 내용은 정책이나 로그에 넣지 않는다. 기존 키체인과 이름 있는 공증 프로필을 쓴다.

알림 배너의 큰 아이콘을 학생 얼굴로 그리는 대화 알림 권한은 Developer ID 프로파일이 있어야 실린다. App ID `com.kasa.kasaterm`에 Communication Notifications를 켜고 `MAC_APP_DIRECT` 프로파일을 controller의 `~/.config/kasaterm/signing/kasaterm-developer-id.provisionprofile`(또는 `KASATERM_MAC_PROFILE`)에 둔다. 프로파일이 없거나 팀·번들 id·서명 인증서가 안 맞으면 `scripts/mac-provision.py`가 까닭을 남기고, 판은 권한 없이 서명돼 앱 아이콘 배너로 돌아간다. 인증서를 새로 받으면 프로파일도 새로 받는다.

`enable` 은 정책의 `platforms` 를 `["macos","windows"]` 로 봉인한다. 그 전에 봉인한 `["macos"]` 정책은 그대로 유효하고 mac 만
낸다 — 코드가 주인이 허가한 범위를 넓히지 않는다. Windows 를 싣으려면 controller 에서 `enable` 을 다시 친다(같은 인자, 정책 revision 이
오른다). 진행 중인 계획은 옛 정책 해시에 묶여 있으니 `status` 의 `queue.active` 가 비었을 때 친다. 계획은 정책이 허가하고 그 커밋의
Windows 앱이 preview 피드를 알 때만(`win_sparkle.rs` 에 `appcast-win-preview.xml`) Windows 를 싣는다.

```sh
python3 -m tools.release.auto --state-dir /절대/상태폴더 status
python3 -m tools.release.auto --state-dir /절대/상태폴더 disable
python3 -m tools.release.auto --state-dir /절대/상태폴더 observe
```

`disable`은 미착수 controller 작업을 막는다. 이미 외부 태그·DMG 업로드가 시작된 트랜잭션은 CI가 검증 후 피드 게시를 마무리할 수 있다. 이미 시작한 외부 작업을 취소했다고 보고하지 않는다. 이 경계는 `publication.commit_point`와 `ci_may_finish_after_disable`에 기록한다.

정책을 껐다 다시 켠 뒤에는 같은 범위의 정확한 계획만 `reauthorize <plan_id>`로 재허가한다. 태그가 없는 계획만 `replan <plan_id>`로 새 검사·계획을 요청할 수 있다. 이미 태그가 있는 계획을 버리고 다른 릴리스를 만들어 우회하지 않는다. 예외는 같은 판 번호를 다른 길(수동 태그·Windows 먼저 내기)이 먼저 낸 경우 하나다 — 이 계획의 태그 단계 기록이 없고 원격 태그 커밋이 이 계획이 구운 버전 커밋과 다르면, 이 계획의 dmg 는 그 태그에 붙을 수 없어 `blocked`(원격 태그가 구운 판의 커밋이 아니다)에서 영영 못 나온다. 그때는 `replan` 이 받아 줘 다음 판 번호로 넘어가고, 그 판은 먼저 낸 쪽 플랫폼만 남는다(2026-11-18 v0.2.245).

## 처음 한 번: 받는 기기

기기별 `settings.json`(Mac `~/.config/kasaterm/settings.json`, Windows `%USERPROFILE%\.config\kasaterm\settings.json`)에서
다음 두 항목을 명시한다. 계정 공통 설정 동기화에는 포함하지 않는다. 앱은 켤 때 한 번 읽는다 — 바꾼 뒤 한 번 껐다 켠다.

```json
{"update_channel":"preview","automatic_update_on_quit":true}
```

「앱 일반」에서도 두 값을 고를 수 있다. `automatic_update_on_quit`는 미리보기 자동 받기 동의 값이다. `false`로 저장해도 채널이 `preview`면 그 피드를 확인하고 직접 받을 수 있다. 카사런처가 채널을 정한 경우 앱은 런처의 채널을 사용한다.

이 동작을 지원하는 앱을 처음 한 번 전달해야 한다. 이후 정식 설치본은 켠 지 10초 뒤와 한 시간마다 `https://2rami.github.io/kasaterm/appcast-preview.xml`을 확인한다(`checkForUpdatesInBackground`). 이 프로세스에서만 Sparkle 자동 확인·자동 받기를 꺼 두므로(`NSArgumentDomain`) 확인은 판을 찾기만 하고 받지 않는다.

- 새 판이 있으면 Sparkle 표준 「새 판 있음」 창을 띄운다. 띄우는 때는 앱이 고른다 — 이 앱이 앞에 있고 키 입력이 2초 멈춘 틈이다. Sparkle 기본값은 일반 앱이면 「앱이 다시 활성화될 때」까지 미뤄, 앱 안에 있는 사람에겐 끝내 안 뜬다. 타자 중에 띄우면 키 창을 빼앗아 Return 이 「업데이트 설치」를 누른다. 다른 앱에 있으면 돌아왔을 때 뜬다.
- 표준 창의 단추는 [이 버전 건너뛰기][업데이트 설치] 둘이다. Sparkle 은 자동 확인이 꺼진 앱에서 「나중에 알림」을 숨긴다 — 창을 닫으면 같은 뜻이고(`Dismiss`) 한 시간 뒤 확인에서 다시 뜬다. 「앞으로 자동으로 받기」 칸도 자동 확인을 따라 숨는다. 예전 판의 창에서 그 칸을 켰어도 이 프로세스에선 꺼진다.
- [업데이트 설치]를 누르면 Sparkle 이 받고(진행 막대) 풀고 「설치 후 다시 시작」을 묻는다. 계정 메뉴 판 번호 줄의 「업데이트 확인」은 표준 확인 창을 띄우고, 없으면 Sparkle 이 「최신 판」이라고 답한다.
- 「설치 후 다시 시작」을 누르면 다시 켜기 직전에 Sparkle 위임(`shouldPostponeRelaunchForUpdate`)으로 한 번 멈춘다. 일하거나 사람을 기다리는 학생, 학생이 아닌 창에서 도는 명령, 저장 안 한 문서가 있으면 OS 시트로 「지금 다시 켜면 끊겨요 · 일하는 창: …」을 묻는다. Return 은 [나중에], [그래도 다시 켜기]는 위험 표시다. 끊길 것이 없으면 묻지 않고 다시 켠다. 종료는 winit `exiting`을 지나 세션이 저장된다. Sparkle의 종료는 ⌘Q의 확인을 지나지 않으므로 여기서 묻는다.
- [나중에]는 표준 창을 걷고 「새 판은 다음에 끌 때 설치돼요」를 알린다. 받은 판은 Sparkle 설치기가 쥐고 있다가 다음 정상 종료 때 설치한다(다시 켜지는 않는다). 「업데이트 확인」을 누르면 다시 켤지를 다시 묻는다.
- 참여 기기는 찾음 카드에서 앱이 스스로 [받기]를 누른다(판마다 한 번 — 받다 실패하면 같은 판을 되풀이해 받지 않는다).
  준비된 뒤에는 끊길 일이 없고 이 맥을 아무도 10분 넘게 안 만졌으면(`CGEventSourceSecondsSinceLastEventType`) 앱이 [다시 켜기]를 누른다.
  다시 켜기 직전 설정 파일 옆에 `update-relaunch` 표식을 두고, 다음 실행은 그 표식(15분 안)을 보면 「복원할까요」를 묻지 않고
  복원한다. 사람이 [다시 켜기]를 눌러도 같다. 사람이 앉아 있으면 다시 켜지 않는다 — 모르는 때에 화면이 사라지지 않게.
- 안정판도 같은 위임을 단다(표준 창을 띄우는 때, 다시 켜기 전 확인). 피드·확인 주기·자동 받기 선택은 Info.plist 와 사람이 고른 값 그대로다.

### Windows

preview 피드를 아는 MSI 설치본(`C:\Program Files\kasaterm`)이 처음 한 번 있어야 한다. 그 전 판은 안정판 피드(`appcast-win.xml`)만
보고, 그 피드는 preview 가 바꾸지 않는다 — 첫 preview MSI 는 그 판의 prerelease 에서 받아 사람이 설치한다.

- 확인은 켠 지 10초 뒤, 그 뒤 참여 기기는 한 시간·안정판은 하루마다다(맥과 같은 간격). 앱이 피드를 직접 읽어 판을 견주고, 새 판이면
  맥과 같은 새 판 카드를 세운다(`win_update.rs`). WinSparkle 은 걷었다 — 그 창은 OS 모양으로 고정이라 카드와 맞출 수 없었다.
- [받기]는 `curl.exe` 로 `%LOCALAPPDATA%\kasaterm\updates\self\` 에 `.part` 로 받고, 크기와 EdDSA 서명(맥 Sparkle 과 같은 공개키)을 확인한 것만
  `.msi` 로 옮긴다. [건너뛰기]는 그 판을 설정 `update_notice_dismissed` 에 적어 더 새 판까지 다시 묻지 않는다(사람이 누른 확인은 다시 보인다).
- [다시 켜기]는 원격 업데이트 창구와 같은 MSI 도우미(`kasa_socket::app_update::swap_powershell`)를 띄우고 앱이 정상 종료(`UpdateExit`)한다.
  도우미는 앱이 꺼지길 기다렸다 MSI 해시를 다시 재고 `msiexec /passive` 로 설치한 뒤(관리자 확인 UAC 는 사람이 누른다) 앱을 다시 띄운다.
  다시 뜬 앱은 도우미 기록에 `booted` 를 적고 「새 판으로 바뀌었어요」 카드를 세운다. MSI 가 실패하면 Windows Installer 가 이전 판을 두고 도우미가 그 판을 다시 띄운다.
- MSI 설치기 화면은 한국어(`ko-kr.wxl`)·앱 그림이다([design.md](design.md) 「설치 화면」).

### 0.2.18~0.2.27 에서 넘어오기

이 판들은 자체 알림 「새 판 있어요 [업데이트]」를 띄웠다. [업데이트]는 이 프로세스에 자동 받기를 켜고 확인을 다시 돌렸지만, Sparkle 은 자동 받기 대신 표준 창 경로를 골랐다(2026-10-02 `scripts/update-rig.py` 리그 재현). 표준 창은 일반 앱이면 다시 활성화될 때까지 미뤄져, 앱 안에서 누른 사람에겐 진행 표시 없이 아무 일도 없었다.

넘어오는 길: [업데이트]를 누른 뒤 표준 「새 판 있음」 창이 안 보이면 다른 앱을 한 번 눌렀다 kasaterm 으로 돌아온다. 그 창에서 [업데이트 설치]를 누르면 받고 풀고 **묻지 않고 바로** 다시 켠다(옛 위임이 즉시 설치한다). 학생 일이 끝난 뒤에 누른다. 「앞으로 자동으로 받기」 칸은 꺼도 되고 켜도 새 판에선 무시된다.

최초 전달은 `python3 -m tools.release.bootstrap stage --app <설치본> --source <검증한 새 번들> --expected-machine <기기 id> --expected-sha256 <실행파일 SHA-256> --expected-version <버전>`으로 준비한다. 이 단계는 실행 중인 설치본을 바꾸지 않는다. 반환된 id를 `arm --plan <id> --python <Desktop 밖의 절대 Python 경로>`에 주면 전용 LaunchAgent가 프로세스 종료를 기다린다.

기기 id·bundle id·실행파일명·버전·서명 팀·해시를 다시 확인하고 macOS 원자 교환으로 두 번들을 바꾼다. 이전 번들은 전용 backup으로 보존하며 앱을 강제 종료하거나 재실행하지 않는다. `status --plan <id>`로 설치 여부를 확인한다. 등록 응답이 불확실하면 새 helper를 중복 등록하지 않고, `rollback_required`는 원본과 신규 번들을 보존한 채 운영자가 확인한다. Kasaterm의 정상 종료 후에만 위 두 설정을 기존 설정에 병합한다. Viewer만 갱신할 때는 공통 설정을 바꾸지 않는다.

preview 업데이터를 시작한 프로세스에서는 Sparkle이 설치를 전담한다. 새 판 카드·진행 막대·다시 켜기 확인을 바꿨으면 `docs/verify-app.md` 「업데이트 리그」로 실제 Sparkle 흐름을 돌려 본다. 로컬 dist 자기설치와 기존 원격 app-update 도우미를 함께 실행하지 않는다. 개발 실행·격리 검증·Lite는 이 자동 설치를 켜지 않는다. 기본 stable 사용자는 기존 업데이트 선택을 유지한다.

## 안정판 보호

- `.github/release-channel.json`은 버전 커밋의 채널·태그·부모 SHA·플랫폼을 고정한다. CI는 그 태그의 파일을 검증하고 분기한다.
- preview는 Mac DMG(정책이 허가하면 Windows MSI 도), GitHub prerelease, `latest=false`, `appcast-preview.xml`·`appcast-win-preview.xml`만 사용한다. 안정판 피드(`appcast.xml`·`appcast-win.xml`)·일반 latest는 바꾸지 않는다 — `feed_publish` 가 채널로 피드 자리를 정하고 preview 가 안정판 자리를 가리키면 거절한다.
- 기존 나쵸 단발 승인 방식은 그대로다. 자동 publisher는 별도 정책 허가이며 두 허가를 같은 작업에서 섞지 않는다.
- 버전·태그·파일 해시·서명·공증 검사를 낮추지 않는다. main이 움직이면 preview는 위 합침 커밋으로, stable은 재계획으로, 피드는 검증한 피드 커밋을 비교 후 다시 제출한다. 강제 push는 하지 않는다.
- 모바일 바이너리는 이 Mac 경로의 대상이 아니다. 폰 앱은 설치 링크 판(`mobile/tool/adhoc.sh`, [절차](ios-adhoc-install.md))으로 따로 올린다. TestFlight는 2026-10-01부터 쓰지 않는다.
