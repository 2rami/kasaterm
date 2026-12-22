# 맥(Apple Silicon)에서 kasaterm Windows 실제 실행 테스트

목적: wgpu 렌더·한글 IME·웹 작업공간를 **Windows에서 직접 띄워 눈으로 확인**한다.
Apple Silicon은 x86_64 Windows를 네이티브로 못 돌린다 → Windows 11 **ARM64**를
VM으로 띄우고, 그 안에서 kasaterm를 **네이티브(aarch64-pc-windows-msvc)로 소스 빌드**한다.

CI(`.github/workflows/release.yml`)는 x86_64 MSI와 portable ZIP을 만든다. 그건 배포용이고,
여기 스크립트는 "지금 작업 중인 코드"를 VM에서 빠르게 돌려보는 용도다.

---

## 1. VM 준비

| VM | 비용 | wgpu 적합성 |
|---|---|---|
| Parallels Desktop | 유료(14일 체험) | 매끄러움. 렌더 체감 신뢰 가능 — **권장** |
| VMware Fusion | 개인 무료 | 중간 |
| UTM (QEMU) | 무료 | 가상 GPU 약함. wgpu가 느리거나 소프트웨어 fallback |

kasaterm는 wgpu 셀 렌더러라 **VM 가상 GPU 성능 = 테스트 신뢰도**다. UTM은 무료지만
스크롤·입력 지연이 VM 탓인지 코드 탓인지 구분이 안 돼 체감 판단이 오염된다.

Parallels 기준: 새 VM → "Windows 11 설치" 선택 시 ARM64 ISO를 자동으로 받아준다.

---

## 2. 소스를 VM에 넣기 (둘 중 하나)

- **git clone** (깔끔, push된 것만): VM 안에서
  ```powershell
  git clone https://github.com/2rami/kasaterm.git
  ```
  미커밋 변경은 안 들어온다. 커밋/푸시 후 VM에서 `git pull`.

- **공유폴더 → VM 로컬 복사** (미커밋 코드 테스트): Parallels가 맥 홈을 `\\Mac\Home`에
  마운트한다. `target`·`node_modules`를 빼고 VM 로컬 디스크로 복사한다(공유폴더에서
  바로 `cargo build`하면 매우 느리고 심링크·권한 문제):
  ```powershell
  robocopy \\Mac\Home\Desktop\momewomo\kasaterm C:\kasaterm /MIR /XD target node_modules .git
  ```

---

## 3. 툴체인 설치 (VM 안, 1회)

관리자 PowerShell:
```powershell
cd C:\kasaterm
powershell -ExecutionPolicy Bypass -File scripts\windows\setup.ps1
```
MSVC 빌드툴 + Rust(rustup) + Node + Git + Python 3.12를 winget으로 깐다. 끝나면 새 창을 열고 확인한다
(아무것도 안 깔고 보기만 한다):
```powershell
powershell -ExecutionPolicy Bypass -File scripts\windows\setup.ps1 -Check
```
`rustc -vV`의 host가 `aarch64-pc-windows-msvc`면 네이티브다.

### 앱이 실행 중에 빌리는 것 (설치본도 같다)

| 무엇 | 왜 | 앱이 찾는 법 |
|---|---|---|
| Git for Windows 의 `sh.exe` | 칸 훅·`.cmd` 짝을 돌리는 POSIX sh, 셸 고르기의 Git Bash | `Program Files\Git\bin\bash.exe` 옆 `sh.exe` |
| Python 3 (실물) | 훅·`kasacollab`·하네스 신원 확인 | `python3` → `python` → `py` 중 `--version` 이 `Python 3` 인 첫 것 |

`WindowsApps` 의 `python3.exe`·`python.exe` 는 스토어 바로가기 껍데기라 실행이 실패한다 — 그것만 있으면 훅이 소리
없이 멈춘다. 실물을 깔거나 설정 → 앱 → 앱 실행 별칭에서 둘을 끈다. `-Check` 가 껍데기를 따로 표시한다.

---

## 4. 빌드 + 실행 (반복)

```powershell
cd C:\kasaterm
scripts\windows\build-run.ps1
```
- `web/workspace-ui`를 먼저 빌드해 dist를 만들고(개발 실행은 설치 번들 밖이므로),
- `cargo build --release -p kasaterm` 후,
- `KASATERM_WORKSPACE_UI_DIR`를 잡고 exe를 실행한다.

반복 빌드에서 웹뷰를 안 고쳤으면 `-SkipUi`로 npm 단계를 건너뛴다.

---

## 5. 트러블슈팅

- **창이 안 뜨거나 wgpu 에러** — VM 가상 GPU가 DX12를 못 받는 경우. 백엔드를 강제:
  ```powershell
  scripts\windows\build-run.ps1 -SkipUi -WgpuBackend dx12   # 안 되면 vulkan, gl 순서로
  ```
- **웹 작업공간가 빈 화면** — `web\workspace-ui\dist\index.html`이 있는지 확인. 없으면
  `-SkipUi` 없이 다시 실행해 dist를 만든다.
- **link.exe / rc.exe 못 찾음** — VS Build Tools 설치가 덜 됨. "x64 Native Tools /
  ARM64 Native Tools Command Prompt"에서 실행하거나 새 로그인으로 PATH 반영.
- **호스트 크레이트 최적화에서 STATUS_ACCESS_VIOLATION** — 예전 MCP 크레이트의 rmcp·schemars 를
  최적화하던 Windows LLVM 이 죽어 호스트 크레이트 12개를 `opt-level=0` 으로 묶었었다. 쪼갠 뒤에는
  그 의존이 없고, 묶음이 기기 목록·거울 연결·HTTP JSON 을 Windows 버전에서만 최적화 없이 돌려 메인
  스레드를 잡아먹었다. 2026-11-18 rustc 1.95(x64)로 12개 모두 기본 최적화에서 구워져 묶음을 걷었다.
  다시 죽으면 죽는 크레이트 하나만 `[profile.release.package.<이름>]` 으로 묶는다.
- **자동 업데이트** — `C:\Program Files\kasaterm` 의 MSI 설치본에서만 켜진다(`win_update.rs`). 개발 빌드는
  새 버전 카드가 안 서고, 모양은 `KASATERM_FAKE_UPDATE=<버전>` 으로 본다.
- **칸 안 그림(kitty)이 안 보임** — 개발 빌드엔 동봉 ConPTY가 없어 시스템 ConPTY로 돈다.
  시스템 ConPTY는 kitty 그림을 걸러 낸다. 보려면 `package.ps1`이 받는 `conpty.dll`과
  `OpenConsole.exe`를 exe 옆 `conpty\`에 둔다. 동봉본을 끄려면 `KASATERM_CONPTY=system`.

---

## 참고: 체감이 이상하면 타깃을 의심

aarch64 네이티브는 CI에서 검증된 적 없는 경로다(CI는 x86_64-msvc만). wgpu/wry/
windows-sys는 aarch64-windows를 정식 지원하지만, 특정 크레이트가 깨지면 x86_64로
폴백할 수 있다(Windows 11 ARM의 x64 에뮬레이션은 꽤 좋다):
```powershell
rustup target add x86_64-pc-windows-msvc
cargo build --release -p kasaterm --target x86_64-pc-windows-msvc
# 실행 파일은 target\x86_64-pc-windows-msvc\release\kasaterm.exe
```

---

## 6. x64 배포 패키지 만들기

x64 Windows의 PowerShell에서 실행한다. Rust MSVC 툴체인과 Node만 미리 있으면 되고,
WiX 3.14.1, ConPTY(NuGet `Microsoft.Windows.Console.ConPTY`)는 고정된 SHA-256을
확인한 뒤 `target\package-tools`에 받는다.

```powershell
scripts\windows\package.ps1
```

다음 네 파일이 `dist`에 생긴다.

- `kasaterm-vX.Y.Z-windows-x86_64.msi`
- `kasaterm-vX.Y.Z-windows-x86_64.msi.sha256`
- `kasaterm-vX.Y.Z-windows-x86_64-portable.zip`
- `kasaterm-vX.Y.Z-windows-x86_64-portable.zip.sha256`

스크립트는 MSI를 다시 추출해 앱, CLI, ConPTY, 웹 작업공간, 학생 로스터와 협업 훅이
모두 들어갔는지 확인한다. 이미 최신 release 빌드와 UI dist가 있으면 조립만 다시 할 수 있다.

```powershell
scripts\windows\package.ps1 -SkipBuild -SkipUi
```

---

## 7. 수동 회귀 검사

push·PR마다 도는 Windows 전용 CI는 사용하지 않는다. 필요할 때 Windows 기계에서 아래 검사를
직접 실행한다(x64, 레포 루트에서). 배포 패키지를 만드는 `release.yml`의 Windows 빌드는 별개로 유지한다.

```powershell
scripts\windows\verify.ps1 -GenerateLockfile             # 경계·check·test·굽기·smoke·조립 전부
scripts\windows\verify.ps1 -Stage boundaries,check       # 빠른 것만
scripts\windows\smoke.ps1                                # 이미 구운 target\release 만 띄워 본다
scripts\windows\smoke.ps1 -PortableZip dist\kasaterm-v<버전>-windows-x86_64-portable.zip -Label portable -UserProfileOnly -NoRedirect
scripts\windows\holder-restart.ps1                      # PTY 쥐는 프로세스: 앱 재시작 뒤 같은 셸·쥐는 프로세스 죽음 뒤 다시 서기
```

- 병렬은 `-Jobs 2`, 테스트 스레드는 `-TestThreads 2` 가 기본이다(코어 많은 기계에서 rustc 가 메모리 경합으로 죽는다).
- smoke 는 `docs/verify-app.md` 의 격리 키에 더해 HOME·USERPROFILE·APPDATA·LOCALAPPDATA·TEMP 를 이번 실행 폴더로
  옮기고, 소켓은 실행마다 다른 named pipe 를 쓴다. 창(GPU)·첫 칸과 쪼갠 칸의 ConPTY 입출력·`kasaterm-cli`·
  HTTP `/version`·자동 캡처·자동 종료·사용자 파일/레지스트리(`HKCU\Software\momewomo`) 무변경·종료 뒤 자식 정리를
  확인하고, 이번에 띄운 PID 와 그 자손만 거둔다. 결과는 `target\windows-smoke\<라벨>-<시각>-<id>\`
  (로그·`window.png`·`summary.json`·`processes.json`) — 있던 결과는 지우지 않는다.
- holder-restart 는 smoke 와 같은 격리로 앱을 `KASATERM_PTY_HOLDER=1` 로 두 번 띄운다. 첫 칸 셸에 표식을 남기고 앱이 정상
  종료된 뒤 셸·쥐는 프로세스가 살았는지, 다시 띄운 앱이 같은 셸 pid 에 다시 붙고 옛 셸의 `kasaterm-cli` 가 새 앱에
  닿는지, 쥐는 프로세스를 죽이면 같은 칸에 새 셸이 서는지 본다. 리그 폴더(`%TEMP%\kt-holder-restart-<id>`)는 지우지 않는다.
  GitHub 러너에서는 `.github/workflows/pty-holder-windows.yml` 이 돌린다(`docs/pty-holder.md` 「Windows」).
- `holder-rig\` 는 사람 앱이 켜진 PC 에서 PTY 쥐는 프로세스를 실기로 보는 리그다(ASCII PowerShell, 관리자 ssh 세션 0 에서 돌면 창이
  안 뜬다). `claude-restart.ps1 -AppDir <target\release>`(실제 claude haiku 칸의 앱 재시작 생존, 로그인된 사용자 프로필을 그대로 쓴다),
  `relay-update.ps1 -AppDir …`(가짜 상류로 흐르던 응답·앱 없는 동안의 요청, 앱이 꺼진 뒤 설치 폴더 사본을 Restart Manager 로 묻고 바꿔
  끼우기), `bench.ps1 -Root <target 를 가진 폴더>`(동봉·시스템 ConPTY 로 직접/붙음 측정, `cargo test --release --no-run` 뒤). 리그 HTTP
  는 `KASATERM_BIND=127.0.0.1`·`KASATERM_HTTP_PORT=0` 로 사람 앱의 8765 를 피하고, 결과는 `%TEMP%\kt-holder-rig\<이름>-<id>\results.txt`.
  ssh 세션이 끝나면 그 세션의 프로세스가 모두 끝나므로 한 스크립트를 ssh 호출 하나로 돌린다. 결과는 `docs/pty-holder.md` 「Windows」.
- 자식 판정은 PID뿐 아니라 생성 시각을 모든 부모·자식 연결에서 확인한다. PID가 재사용돼 부모보다 먼저 생긴
  다른 프로세스는 자식으로 세거나 종료하지 않는다([Win32_Process 계약](https://learn.microsoft.com/en-us/windows/win32/cimwin32prov/win32-process)).
  `process-tree.Tests.ps1`의 가짜 목록 시험은 PowerShell 7·5.1에서 모두 돌며, 실제 자식은 이름과 관계없이 종료 검사를 받는다.
- `verify.ps1 -Stage smoke` 는 앱 기본 셸과 Windows PowerShell 5.1·cmd·Git Bash 를 명시 경로로 한 번씩 띄워
  칸 셸이 정말 그 셸인지까지 본다. 없는 셸은 건너뛰지 않고 실패하니 빼려면 `-SmokeShells default,cmd` 처럼 적는다.
- `-UserProfileOnly` 는 HOME 을 빼고(탐색기로 뜬 GUI 와 같다) `-NoRedirect` 는 표준 핸들 없이 띄워 앱이 stderr 를
  격리 TEMP 의 `kasaterm-app.log` 로 돌리는 갈래를 본다. 위 portable smoke 예제는 둘 다 쓴다.

자동 smoke 가 **증명하지 않는 것** — 실기기에서 사람이 따로 본다.
- 한글 IME 조합: smoke 의 입력은 `tell --raw` 로 PTY 에 바로 넣는 글자라 IME 조합 경로를 안 지난다.
- NTFS 링크 권한: 진짜 심볼릭 링크는 개발자 모드·관리자에서만 걸리고, 없으면 폴더는 정션·파일은 하드 링크로
  물러선다. Codex 계정 슬롯의 `auth.json` 처럼 대상이 아직 없는 링크는 하드 링크로 못 거니 권한 없는 사용자
  계정·임시 폴더가 NTFS 가 아닌 경우는 러너(관리자)에서 재현되지 않는다.
- Codex·Claude 로그인과 토큰 갱신: 러너에는 계정이 없다.
