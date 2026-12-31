# 서울 관문 — kasaterm.debimarlene.com 을 네이버 클라우드 서울에서

> 관문(`kasa-relay`)은 2026-12-31 집 컴퓨터로 옮겼다 — 지금 구성과 되돌리는 법은 [home-gateway.md](home-gateway.md). 빌린 서버의 관문은 꺼 두었고
> `/etc/kasa-relay/moved` 가 있는 동안 다시 뜨지 않는다. 손으로 켜지 않는다. 국내 중계와 웹 주소는 아직 이 서버에 있다.

폰·데스크톱이 지나는 관문(`kasa-relay`)을 맥미니 + Cloudflare 터널에서 서울 서버(국내 중계와 같은 기계)로 옮겼다(2026-10-02).
설치 링크는 2026-12-26 부터 서울 관문이 내주고, macOS 키체인이 필요한 앱 재서명만 맥에서 한다.
2026-10-08 에는 Cloudflare 를 거치던 나머지(뎁마 웹·나쵸 웹·디자인 미리보기·geono·집 기계 ssh)도 이 서버 경유로 옮겼다 —
[Cloudflare 에서 옮기기](#cloudflare-에서-옮기기-2026-10-08).

## 왜

Cloudflare 무료 요금제가 한국 회선을 홍콩·도쿄 edge 로 보내, 폰 → 관문 → 데스크톱 한 번에 한국↔홍콩을 네 번 건넜다
같은 맥북에서 같은 시각에 측정한 앱 경로:

| 길 | 데스크톱 요청 왕복 | 학생 화면 첫 장 | 키→화면 반향 p50 |
|---|---|---|---|
| 전 — Cloudflare 터널 + 미니 관문 | 254~261ms | 399~440ms | 184~194ms |
| 뒤 — 서울 관문, 지금 맥북 앱(업링크 Nagle 켜짐) | 63~67ms | 63~84ms | 14~20ms |
| 서울 시험 관문 + 업링크 Nagle 끈 데스크톱(61aae23e) | 19ms | 52~54ms | 17~20ms |

관문만 따뜻한 HTTPS 왕복은 91ms → 8ms.

### 업링크 Nagle

관문을 거치는 HTTP 는 웹소켓 프레임 여럿(머리·몸·끝)으로 쪼개 가는데, 업링크(데스크톱 `connect_async`)와 관문 소켓(axum)의
Nagle 이 프레임마다 상대의 지연 ACK(40ms)를 기다리게 해 요청 하나가 80ms 늘었다. 관문 안에서 루프백으로 재도 90ms 였다.
둘 다 끈다(`uplink.rs` `connect_async_tls_with_config(.., disable_nagle = true, ..)`, `relay.rs` `tap_io(set_nodelay)`).
키 반향은 프레임 하나라 이 영향이 없었다.

## 구성

```
폰·데스크톱 ── 443 ─► nginx stream(SNI, TLS 안 풂)
                       ├─ relay-kr.kasa.page, relay-kr.debimarlene.com ─► 127.0.0.1:8442(PROXY 벗김) ─► iroh-relay 127.0.0.1:8443
                       └─ 그 밖 ─ PROXY ─► Caddy :9443(TLS, Let's Encrypt TLS-ALPN)
                                           ├─ kasaterm·gw-kr(설치 링크도) ─► kasa-relay 127.0.0.1:8790
                                           └─ 웹 주소(sites/web.caddy) ─► 역터널 18890·18891·18892 ─ 「웹 주소」
      ── 80 ──► nginx http: relay-kr 두 이름은 iroh-relay 127.0.0.1:8480(사로잡힌 포털), 나머지 301 https
```

- **80/tcp** 는 nginx(`nginx-http.conf`)가 받아 http → https 로 돌린다 — Cloudflare 가장자리가 하던 일. 중계의 사로잡힌 포털
  확인(`/generate_204`)은 relay-kr 두 이름에서 iroh-relay(`127.0.0.1:8480`)에 넘긴다. Caddy 는 HTTP 챌린지를 끄고 TLS-ALPN 만 쓴다.
- **실제 접속자 주소**: nginx 가 Caddy 에 PROXY 프로토콜을 싣고, Caddy 가 관문에 `CF-Connecting-IP` 를 덮어써 넘긴다.
  관문은 루프백 상대면 그 머리를 접속자로 본다 — 로그인·OAuth·피드백 횟수 제한이 접속자마다 걸린다. 접속자가 보낸 값은 덮인다.
- **기기 접속 주소 정하기**: 관문은 `KASA_RELAY_DEVICE_SOURCES` 가 가리키는 파일(`{"<기기 id>": ["<IP>", …]}`)에 적힌 기기의 토큰을 그
  주소들에서 온 요청에서만 받는다. 늘 같은 망에 있는 기기의 토큰을 그 망에서만 통하게 하는 것이다. 변수나 파일이 없으면 아무도 가리지
  않고, 파일이 바뀌면 3초 안에 붙어 있는 연결까지 다시 본다(재시작 없음). 거절은 503 `source_not_allowed` 다 — 401·403 이면 앱이 로그인을
  버린다. 유선이 끊기면 Wi-Fi 로 나가는 기기는 두 주소를 모두 적는다. 기기 id 와 주소는 서버에만 두고 저장소에 적지 않는다.
- **새 기기 허락**: `KASA_RELAY_JOIN_APPROVAL=on` 이면 새로 로그인한 기기가 쓰던 기기의 「허락」을 기다린다([device-join.md](device-join.md)). 허락 단추가 있는 앱이
  깔린 뒤에 켠다 — 옛 버전만 쓰는 계정은 눌러 줄 자리가 없다.
- **미니 역터널** 미니 launchd `com.geono.kasa-seoul-tunnel`(`ssh -N -R 127.0.0.1:18790:… -R 127.0.0.1:18794:… -R 127.0.0.1:18722:127.0.0.1:22`).
  서울 쪽 사용자 `kasa-tunnel` 의 키는 `restrict,port-forwarding,permitlisten=…,command="/bin/false"` 로 그 세 포트 열기만 된다
  (`/var/lib/kasa-tunnel/.ssh/authorized_keys`). 포트를 더하면 키의 `permitlisten` 도 같이 더한다 — 빠지면 `ExitOnForwardFailure`
  로 역터널 전체가 내려가 미니 ssh 까지 끊긴다. 포트를 뺄 때는 거꾸로 미니 plist 의 `-R` 부터 빼고 `permitlisten` 을 나중에 뺀다.
  18794 는 걷은 LFS 저장소의 자리라 받는 것이 없다.
- **미니 ssh**: 18722 는 서울 루프백에만 열린 미니 22 번이다. 다른 기기는 `ProxyJump` 로 서울 운영 계정을 거쳐 붙는다
  (`HostName 127.0.0.1`·`Port 18722`·`HostKeyAlias` 로 미니 호스트키를 따로 둔다). Cloudflare `access ssh` 길이 흔들릴 때 쓰는 기본 길.
  Cloudflare 터널 주소 `kasaterm-mini.debimarlene.com`(미니 터널 ingress 맨 위)도 같은 곳을 가리키지만 서울(ICN)에서 미니
  커넥터까지 0.5MB/s 라 안 쓴다(역터널 100MB/s, 폰 설치 파일 8MB/s). 역터널이 죽으면 Caddyfile 두 곳을 그 주소로 바꿔 넘긴다.
- **설치 링크는 서울 관문이 내준다**(2026-12-26 부터). 폰 앱은 빌드한 맥에서 서명까지 끝내 서울에 바로 놓고(`mobile/tool/adhoc_seoul.py` — 등록된 기기가 서명에 다 들었는지와 올라간 파일의 해시를 본다), 설치 페이지·
  매니페스트·ipa·새 버전 알림(`/relay/install/latest`)이 모두 거기서 나간다. 새 기기를 스스로 등록하는 단계는 프로파일을 다시 서명할
  macOS 키체인이 있어야 해서 서울에서는 꺼져 있다. 미니의 설치 전용 관문(8790)은 아직 돌지만 바깥에서 닿지 않는다.
- **서울 관문**: systemd `kasa-relay`(사용자 `kasa-relay`, `--bind 127.0.0.1 --port 8790 --state /var/lib/kasa-relay/relay-state.json`),
  환경 `/etc/kasa-relay/env`(미니 plist 에서 옮김, 서명기는 뺌, Jev 는 `/usr/bin/node` + `/opt/kasa-relay/jev/client.mjs`,
  피드백은 `/etc/kasa-relay/feedback.env`). Caddy 는 공식 2.11.6(우분투 2.6.2 는 PROXY 프로토콜 리스너가 없다), systemd `kasa-edge`.
  원격 승인 폰 알림용 APNs 열쇠는 `/etc/kasa-relay/apns/AuthKey_<id>.p8`(디렉터리 root:kasa-relay 750, 파일 kasa-relay 0600),
  env 에 `KASATERM_APNS_KEY_ID`·`KASATERM_APNS_TEAM_ID`·`KASATERM_APNS_KEY_PATH`([remote-approval.md](remote-approval.md)).
  관문이 새로 쓰는 파일은 상태 옆 `relay-push.json`(폰 푸시 토큰)·`relay-approvals-audit.jsonl`(승인 감사)·
  `relay-push-faces.json` + `relay-push-faces/<id>.png`(알림 아이콘 자리의 학생 얼굴, 계정마다 64장·2MB·30일).
  계정 폰의 끝냄·대기·막힘 알림도 같은 열쇠로 관문이 쏜다(`POST /relay/push/alert`) — 이 창구가 없는 옛 관문이면 데스크톱이
  404 를 받고 조용히 넘어가니, 그 알림이 오려면 관문을 새 버전으로 갈아 끼워야 한다(`gateway.sh build` → `upgrade`). 얼굴·막힘
  종류를 모르는 옛 관문에도 알림은 얼굴 없이·끝냄으로 간다([remote-approval.md](remote-approval.md)).
- 운영 `tools/kasa-gateway-seoul/gateway.sh`(이 맥): `build`(도커 교차 컴파일) · `upgrade <바이너리>` · `install` · `env` ·
  `state` · `sync-install` · `edge`(Caddy·nginx 설정만, 재시작) · `allow <이름>`(on-demand 인증서 허가) · `status`.
  중계는 `tools/kasanet-relay/relay.sh`.

## 계정 저장소 SQLite 전환

계정·OAuth 신원·프로필과 프사·기기 토큰 해시·slug·기기 에이전트 목록은 `relay.sqlite3`에 보관한다.
진행 중인 OAuth 교환과 로그인 시도 제한은 관문을 재시작하면 초기화된다. 봉인함·동기화·설치 버전 등 다른 상태는
`--state` 옆의 기존 저장소에 있으므로 서버 전체를 복구할 때는 그 상태도 보관한다.

### 서울 전환

1. [구성과 기존 교체 절차](#구성)를 확인하고 복구용 바이너리·systemd 유닛·env를 root 전용 경로에 백업한다.
   새 바이너리를 별도 이름에 준비해 버전과 체크섬을 기록한다. 관문 중단과 상태 이전은 운영 승인 뒤에 시작한다.
2. `sudo systemctl stop kasa-relay`로 마지막 쓰기를 끝낸 뒤 `/var/lib/kasa-relay` 전체를 보호된 별도 경로에 백업한다.
   계정 파일을 편집하는 CLI도 전환 동안 멈춘다.
3. 새 바이너리를 `kasa-relay` 사용자로 실행해 가져오고 검사한다. 다음 명령에서 `/path/to/new/kasa-relay`는 준비한 바이너리다.
   원본 JSON은 보관하며 오류가 있으면 DB가 생성되지 않는다.

   ```sh
   sudo -u kasa-relay /path/to/new/kasa-relay database import \
     --from /var/lib/kasa-relay --database /var/lib/kasa-relay/relay.sqlite3
   sudo -u kasa-relay /path/to/new/kasa-relay database check \
     --database /var/lib/kasa-relay/relay.sqlite3
   ```

4. 준비한 바이너리를 설치하고 `/etc/systemd/system/kasa-relay.service.d/database.conf`에 아래 내용을 넣는다.
   `sudo systemctl daemon-reload` 뒤에 관문을 켠다. 이후 `kasa-relay account` 명령도 `--database /var/lib/kasa-relay/relay.sqlite3`를 사용한다.

   ```ini
   [Service]
   Environment=KASA_RELAY_DATABASE=/var/lib/kasa-relay/relay.sqlite3
   ```

5. 두 서비스 주소에서 health·OAuth 공급자 목록과 기존 기기의 whoami를 확인한다. 기존 로그인·연결 사진도 확인하고,
   로그와 기기 재연결을 확인한다. 운영 계정·토큰과 확인 응답은 출력하지 않는다.
6. `age` 복구 열쇠는 비밀번호 관리자에만 두고, 공개 수신자만 백업 맥북의
   `~/.local/share/kasa-relay-backup/recipients.txt`에 둔다. 서울에는 `age`를 설치한다. 백업 맥북에는 서울 SSH와
   비대화형 sudo가 필요하고, `backup-database.sh`를 같은 디렉터리에 설치한다. 스냅샷은 서울의 메모리(`/dev/shm`)에서
   공개 수신자로 잠근 뒤 보내므로 맥북과 전송 길에 평문이 없다. 수동 실행으로 `~/.local/share/kasa-relay-backups/`에
   받은 첫 사본을 파일로 남기지 않고 풀어, 무결성과 표마다의 줄 수가 서울 DB와 같은지 확인한다.
7. 백업 맥북의 `~/Library/LaunchAgents/`에 `kasa-relay-backup.plist`를 설치하고 로그인 사용자의
   `gui/$(id -u)` 도메인에 `launchctl bootstrap`한다. 서울에서 무결성 검사를 마친 온라인 스냅샷을
   맥북이 매일 04:20에 당겨 30일간 보관한다. 그때 잠들어 있으면 깨어난 뒤에 받고, 네트워크가 늦으면 1분 간격으로 다시 시도한다.
   최초 예약 실행의 종료 상태와 암호화된 사본을 확인한다.

### SQLite 도입 되돌리기

1. 관문을 정지하고 현재 SQLite 스냅샷을 별도 보관한다. 중단 전까지 쓰기가 있었다면 새 바이너리로
   `database export --database /var/lib/kasa-relay/relay.sqlite3 --to <새 비공개 디렉터리>`를 실행해 최신 상태를 내보낸다.
2. 기존 JSON과 프사 디렉터리를 별도로 보관한 뒤 내보낸 `relay-accounts.json`, `relay-oauth-identities.json`,
   `relay-profiles.json`, `relay-state.json`, `relay-avatars/`를 제자리에 설치한다. 소유자는 `kasa-relay`이고
   파일은 0600, 디렉터리는 0700이다. 다른 상태 디렉터리는 그대로 이어서 쓴다.
3. 현재 SQLite 파일을 복구용 디렉터리로 옮기고 이전 바이너리·env·유닛을 복구한다. SQLite용 systemd drop-in을
   별도로 보관한 뒤 제거하고 `daemon-reload`와 `start`를 실행한다. 백업 잡은 백업 맥북에서 `launchctl bootout`으로 멈춘다.
4. 서울 전환과 같은 health·로그인·기기 검사를 한다. 서비스에서 쓰기가 시작되기 전에 실패했다면 2단계에서 전환 직전
   JSON 백업을 바로 복구할 수 있다.

### 탈퇴 기능과 백업

탈퇴 기능이 있는 관문은 SQLite를 열 때 스키마 1을 2로 올린다. 운영 교체 전에 온라인 스냅샷을 보관한다.
스키마 2를 읽을 수 있는 바이너리로 복구한다. 이전 시점의 스냅샷을 복구할 때는 운영에서 접수한
삭제를 먼저 반영한 뒤 서비스를 연다.

서울 상태 폴더에 SQLite 이전용 JSON·프사 원본이 남아 있으면 전환 직전 암호화 아카이브의 복호화
검증을 확인하고 활성 상태 폴더에서 거둔다. 계정 탈퇴의 상세 동작은 [계정 문서](account-oauth.md#account-deletion)에 있다.

## Cloudflare 에서 옮기기 (2026-10-08)

Cloudflare 터널·`access ssh` 로 닿던 길을 전부 이 서버 경유로 옮겼다. 각 기계가 서울로 ssh 역터널을 걸고(기계마다 제한 키),
웹은 서울 Caddy 가, ssh 는 `ProxyJump` 가 그 포트로 넘긴다. DNS 는 Cloudflare 에 두고 레코드만 A `211.233.212.132`
(DNS only)로 바꿨다. Cloudflare 터널은 하루 예비로 그대로 돈다(되돌리기 = 레코드를 터널 CNAME 으로).

### 무엇이 어디로

| 주소·길 | 전(Cloudflare) | 뒤(서울 루프백 포트 ← 거는 것) | 옮긴 때 |
|---|---|---|---|
| 미니 ssh `nachoneko` | `macmini` ingress(미니 kasaterm 터널) | 18722 ← 미니 `com.geono.kasa-seoul-tunnel` | 10-08 오전 |
| 거점 맥북 ssh `homehub-wan` | 거점 LaunchDaemon `com.geono.homehub-tunnel` | 18723 ← 거점 LaunchAgent `com.geono.kasa-seoul-tunnel` | 18:36 |
| 집 데스크톱 ssh `windesk-wan` | 윈도우 서비스 `cloudflared` | 18724 ← 예약 작업 `kasa-seoul-tunnel`(SYSTEM, 부팅 때) | 18:38 |
| `debimarlene.com`·`www`·`panel`(뎁마 봇 웹), `nacho`, `mm` | 미니 터널 `debimarlene`(LaunchDaemon) → 미니 Caddy 8090 | 18890 ← 미니 LaunchAgent `com.geono.kasa-seoul-web-tunnel` | 18:54~19:06 |
| 디자인 미리보기 `<이름>-<4자>` | 미니 터널 `design-preview` → 문지기 4791 | 18891 ← 같은 웹 터널 | 18:58~19:03 |
| `geono` | 맥북 터널 `geono-hub` → 4749 | 18892 ← 미니 웹 터널(운영 서버 4749 도 미니). 처음엔 맥북 LaunchAgent `com.geono.kasa-seoul-tunnel` 이 걸었다 | 18:53, 미니로 10-09 |
| `kasaterm-mini` | 미니 kasaterm 터널 → 관문·LFS | 안 옮김 — 서울이 역터널 18790·18794 로 직접 닿는다. 그 역터널의 예비라 Cloudflare 를 끌 때 같이 없어진다 | — |

DNS 레코드는 `homehub`·`homepc`·`macmini`·`kasaterm-mini` 만 터널 CNAME 으로 남았다. ssh 는 DNS 를 안 보므로(127.0.0.1 로 간다)
안 바꿨다. 옮기기 전 레코드 전부는 맥북 `~/.config/kasa-seoul/cf-dns-debimarlene-20261008-before.json`.
그 밖에 서울 쪽 내부 포트: 18899(Caddy on-demand 허가 질의), 8480(iroh-relay http).

### 역터널 키

서울 `/var/lib/kasa-tunnel/.ssh/authorized_keys` 한 줄에 한 기계, 모두 `restrict,port-forwarding,permitlisten="127.0.0.1:<자기 포트>",
permitopen="127.0.0.1:1",command="/bin/false"`. 미니 키만 permitlisten 이 여럿(18790·18794·18722·18890·18891·18892)이고 permitopen 이
18723·18724 다 — 미니가 집 기계로 ssh 할 때 이 키로 `ProxyJump`(미니 `~/.ssh/config` 의 `kasa-seoul-jump`)한다.
맥북 키(18892)는 geono 를 미니로 옮긴 뒤에도 되돌리기용으로 남겨 두었다 — 맥북 터널은 plist 를 `.disabled-20261009` 로 바꿔 꺼 두었고,
두 기계가 18892 를 함께 잡으면 늦게 건 쪽 터널이 통째로 내려가니 되돌릴 땐 미니 웹 터널에서 그 줄을 먼저 뺀다(geono-hub README 「바깥 주소」).

- ⚠️ authorized_keys 의 `permitopen` 은 `none` 을 못 받는다 — 쓰면 그 키 줄이 통째로 무효가 되어 「Permission denied (publickey)」만
  남는다(sshd_config 의 PermitOpen 은 받는다). -L 을 막으려면 아무도 안 듣는 `127.0.0.1:1` 을 준다.
- 개인 키는 그 기계 밖으로 안 나간다: 거점·맥북·미니 `~/.ssh/kasa_seoul_tunnel`, 집 데스크톱 `C:\ProgramData\kasa-seoul-tunnel\id_ed25519`
  (폴더와 키를 SYSTEM·Administrators 만 — SYSTEM 이 돌리는 `run.ps1` 을 다른 사용자가 못 고치게, 윈도우 OpenSSH 는 키에 다른 사용자
  권한이 있으면 거부한다). 서울 호스트키는 각 기계 known_hosts 에 미리 넣고 `StrictHostKeyChecking=yes`.
- 확인한 제한(거점 키): 다른 포트 `-R` 거부, `-W 127.0.0.1:18722` 「administratively prohibited」, 셸 「not available」.

### ssh

- 맥북 `~/.ssh/config`: `homehub-wan`·`windesk-wan` = `HostName 127.0.0.1`, `Port 18723`/`18724`, `ProxyJump kasanet-relay`,
  `HostKeyAlias homehub.debimarlene.com`/`homepc.debimarlene.com` — 옛 주소를 별칭으로 두어 이미 아는 호스트키로 검사한다.
  `windesk-hub`(거점 경유 랜)는 `homehub-wan` 을 거치므로 같이 서울로 간다. 옛 길은 `homehub-cf`·`windesk-cf`.
- 미니 `~/.ssh/config`: 같은 별칭, `ProxyJump kasa-seoul-jump`. 미니 카사텀의 집 데스크톱 기계 연결과 나쵸 homepc 도구가 쓴다.
  이미 붙어 있던 연결은 끊겨 다시 붙을 때까지 Cloudflare 로 남는다.
- 집 기계가 꺼져 있으면 길이 없다(전과 같다). 거점 맥북·미니의 터널은 LaunchAgent(두 기계 다 sudo 가 없다)라 재부팅 뒤 GUI 로그인
  전에는 안 뜬다 — 옛 cloudflared 는 LaunchDaemon 이었다. 집 데스크톱은 SYSTEM 예약 작업이라 로그인 없이 뜬다.
- 미니 → 거점 맥북(`homehub-wan`, 사용자 `momyomoui`)은 옮기기 전부터 거부된다 — 거점에 그 계정이 없고 미니 키가 거점 `kasa`
  authorized_keys 에 없다. 길만 옮겼다.

### 로그인 뒤에 둔 주소 (2026-12-30)

혼자 쓰는 화면 셋은 Cloudflare Access 뒤에 있다. 로그인하지 않은 요청이 뒤의 앱(Next·Flask·Node)에 아예 닿지 않게 하려는 것이다.
손님이 보는 주소는 그대로 서울이 바로 받는다 — 무료 요금제 가장자리는 국내에서도 홍콩·도쿄·LA 로 가서 응답이 0.03~0.06초에서
0.3~0.6초로 는다(같은 날 측정).

| 주소 | 뒤 | 로그인 없이 되는 것 |
|---|---|---|
| `panel.debimarlene.com` | 봇 관리 패널 | 봇이 메시지에 거는 그림 세 장(`/assets/debi.png`·`marlen.png`·`profile.webp`) |
| `hub.2rami.dev` | 허브. `2rami.dev`·`geono.*` 의 화면은 여기로 302 | `/file` 읽기(서명이나 허브 로그인을 허브가 확인) |
| `debut-admin.kasa.page` | 상점 관리 화면. `debut.kasa.page/admin.html` 은 여기로 302, `/api/admin/*` 는 404 | 없음 |

```
브라우저 ─► Cloudflare(Access 로그인) ─► cloudflared(서울, systemd kasa-access, 나가는 연결만)
          ─► Caddy 127.0.0.1:9081(로그인 확인된 것) · 9082(로그인 없이 되는 것) ─► 역터널 18890·18892
```

- `sites/access.caddy` 가 두 안쪽 입구다. cloudflared 설정(주소마다 Access `audTag`)과 터널 열쇠는 서버 `/etc/kasa-access/` 에만 둔다.
  cloudflared 가 Access 서명을 한 번 더 확인하므로, Access 앱이 지워져도 문이 열리지 않고 닫힌다.
- 서울 443 으로 바로 오는 `panel` 은 끊는다. `web.caddy` 에서 이 줄을 되돌리면 로그인 문을 건너뛰는 길이 생긴다.
- 주소를 더하는 순서: Access 앱 → `/etc/kasa-access/config.yml` → `sites/access.caddy` → DNS. 거꾸로 하면 잠시 열린다.
- `geono.*` 의 `/api/drawer/pub/*`(kasaframe 기본 서랍)은 로그인 없이 읽기만 된다.
- 허브 패스키는 허용 출처 목록에 새 주소가 들어가고 허브를 다시 띄워야 된다. 그 전에는 비밀번호로 들어간다.
- ⚠️ **Caddy 설정을 다시 읽히면(`SIGUSR1`) 관문 웹소켓이 모두 끊긴다.** 기기마다 1~40초 뒤 다시 붙는다(세 번 측정). 여러 곳을
  고칠 때는 모아서 한 번에 한다.

### 웹 주소

- 서울 Caddy `sites/web.caddy`: 18890(미니 Caddy 가 Host 로 가른다), 다른 사이트에 안 걸린 이름 전부 18891(미리보기 문지기),
  `geono` 18892. `CF-Connecting-IP` 를 접속자 주소로 덮어쓴다 — 대시보드 포트폴리오 챗봇·문지기 로그인·geono 로그인의 횟수 제한이
  그 값을 본다(Cloudflare 가 하던 일, 접속자가 보낸 값은 버린다).
- 나쵸 웹(kasa-serve-web)의 토큰 관문은 그대로다: 미니 Caddy 가 붙이는 `X-Forwarded-For` 로 원격 판정 → 무토큰 403, 로컬 헤더를
  위조해도 403, 토큰이면 200(미니 로컬과 같은 응답).
- 인증서는 on-demand 다. 고정 이름은 서울 `/etc/kasa-edge/on-demand/<이름>` 이 있을 때(`gateway.sh allow`), 미리보기는 미니
  문지기 `/__dp/ask` 가 등록 목록으로 답할 때만 받는다. 첫 접속이 발급을 기다렸다 붙는다(4~7초). 미리보기 DNS 는 와일드카드
  `*.debimarlene.com` A 하나라 `dp up` 은 더 이상 DNS 를 안 붙인다(dotfiles `design-preview` 스킬).
- ⚠️ **미리보기 사이트를 `*.debimarlene.com` 으로 쓰면 관문이 깨진다.** 그 on-demand 정책이 `kasaterm`·`gw-kr` 까지 덮어, 저장된
  인증서를 안 읽고 허가 질의로 가서 거절된다 — 18:44:15 에 관문 TLS 가 통째로 끊겼고 20초 만에 되돌렸다(데스크톱 둘은 30초 뒤
  재접속). 주소 없는 `https://` 사이트로 받으면 다른 사이트에 안 걸린 이름만 그 정책을 탄다. Caddy 설정을 바꿀 때는 운영 반영
  전에 서울에서 인증서 저장소 사본으로 다른 포트에 따로 띄워 `kasaterm`·`gw-kr` 이 200 인지 본다(사본은 개인키라 끝나면 지운다).
- ⚠️ **프록시(주황) 레코드를 DNS only 로 바꾸면 옛 Cloudflare IP 를 캐시한 접속자는 최대 5분 리다이렉트 루프에 빠진다** — 가장자리가
  더는 프록시하지 않는 이름에 같은 주소로 301 을 돌려준다. 프록시 레코드 TTL 은 300초로 고정이라 미리 낮출 수 없다. 뎁마 웹은
  19:04~19:11 사이 캐시가 남은 접속자에게 그렇게 보였다. 다음에 운영 주소를 옮길 때는 이용이 적은 시간에 한다.
- 미니 웹 터널도 LaunchAgent 라 미니 재부팅 뒤 GUI 로그인 전에는 웹이 안 뜬다(뎁마 봇 dockbot 도 LaunchAgent 라 어차피 그때는
  안 돈다). 미니에서 sudo 로 plist 를 `/Library/LaunchDaemons`(`UserName nachoneko`)로 옮기면 로그인 없이 뜬다.

### DNS 를 하나 더 옮길 때

1. 그 기계가 역터널 포트를 열게 하고(서울 키 `permitlisten` 먼저 — 빠지면 `ExitOnForwardFailure` 로 그 터널 전체가 내려간다),
   `sites/web.caddy` 에 사이트를 더해 `gateway.sh edge`(재시작 — 관문 업링크가 30초쯤 끊겼다 붙는다).
2. `gateway.sh allow <이름>` — DNS 를 돌리는 그때. 먼저 열면 누가 그 이름으로 여기 붙을 때 발급이 실패해 Let's Encrypt 실패
   한도(이름당 시간 5회)를 먹는다.
3. Cloudflare 대시보드에서 레코드를 A `211.233.212.132`·DNS only 로(편집 칸에서 종류를 바꾸면 지우고 새로 만든다고 경고하고 그대로
   된다). 대시보드 API 를 직접 부르면 쓰기는 403 이다 — 화면으로 한다.
4. `dig @heather.ns.cloudflare.com` 으로 바뀐 것을 보고 `curl --resolve <이름>:443:211.233.212.132` 로 첫 접속(발급)·응답을 본다.

### 되돌리기

- 웹 DNS: 그 레코드를 지우고 이 맥에서 `cloudflared tunnel --config /dev/null route dns <터널> <이름>` — 터널은 뎁마·나쵸·mm 이
  `debimarlene`, 미리보기 `design-preview`, geono `geono-hub`(대시보드에서는 CNAME `<터널 id>.cfargotunnel.com`·프록시 켬, id 는
  위 백업 파일에). 와일드카드 `*` 레코드는 지우면 된다. 터널이 아직 도는 하루 안에만 바로 된다. 되돌릴 때도 위 5분 루프가 거꾸로 난다.
- ssh: `*-cf` 별칭을 쓰거나 `~/.ssh/config.bak-20261008-seoul-home`(맥북·미니 같은 이름)으로. 집 기계 역터널을 걷으려면 거점
  `launchctl bootout gui/$(id -u)/com.geono.kasa-seoul-tunnel`, 집 데스크톱 `Unregister-ScheduledTask kasa-seoul-tunnel`, 서울 키 줄 삭제.
- 서울: Caddy 는 `/etc/kasa-edge.bak-20261008-184357`(옮기기 전)으로 `/etc/kasa-edge` 를 바꾸고 `systemctl restart kasa-edge`.
  80 은 `/etc/nginx/conf.d/kasa-http.conf` 를 지우고 nginx reload 뒤 `relay.toml.in` 의 `http_bind_addr` 를 `0.0.0.0:80` 으로 돌려
  `relay.sh apply`(서버 백업 `/etc/kasanet-relay/relay.toml.bak-20261008-http`). 키는 `authorized_keys.bak-20261008-*`.

### Cloudflare 끄기 — DNS 다 옮기고 하루 뒤, 소유자 확인 뒤

미니 LaunchDaemon `com.geono.debimarlene-tunnel`(sudo)·LaunchAgent `com.geono.design-preview-tunnel`·`com.geono.kasaterm-gateway-tunnel`,
거점 LaunchDaemon `com.geono.homehub-tunnel`(sudo), 집 데스크톱 서비스 `cloudflared`, 맥북 geono-hub `scripts/serve-public.sh` 의
cloudflared 줄. 그 뒤 남은 터널 CNAME 네 개를 지운다. 앱 안의 cloudflared(폰 빠른 터널 trycloudflare·옛 바깥주소 `tunnel.rs`)는
이 일 밖이다.

## 전환 기록 (2026-10-02)

1. 13:43:14 미니 관문을 설치 전용으로 다시 띄움(운영 상태가 더 안 바뀌게) → `gateway.sh state` → 13:43:41 서울 관문 켬.
2. 13:45:01 Cloudflare DNS `kasaterm` 을 터널 CNAME(프록시) → A `211.233.212.132`(DNS only). 6초 뒤 Caddy 가 인증서를 받음.
3. 13:45:44 미니 터널에 `kasaterm-mini` 를 더하고 다시 켬. 뒤이어 역터널로 바꿈.
4. 데스크톱 셋(맥북·모묘모의 MacBook Pro·맥미니)이 서울에 다시 붙음. 설치 페이지·manifest·ipa·LFS 배치 API·객체 받기(해시 일치) 확인.

⚠️ **1 과 2 사이에 DNS 가 아직 터널을 가리켜 데스크톱이 설치 전용(빈 상태) 관문에 붙었다.** 기기 토큰이 `device_token_invalid` 로
거절됐고, 앱은 그 토큰을 메모리에 「거절됨」으로 들고 토큰 없이(폰 주소만) 붙는다 — 서울 상태에는 토큰이 멀쩡하지만 **앱을 다시
켜기 전까지 계정 없이 붙어 있다**(계정 길로 보는 폰 기계 목록·계정 동기화가 빈다). 다음 전환에서는 설치 전용 인스턴스를 DNS 를
바꾼 뒤에 띄우거나, 그 사이 관문을 아예 내려 둔다.

## 원격 승인 교체 기록 (2026-10-05)

8c185712 관문으로 교체(sha256 6dd6d12d…), APNs 열쇠·env 셋 추가. 교체 전 백업: `/usr/local/bin/kasa-relay.bak-20261005`,
`/etc/kasa-relay/env.bak-20261005`, `/var/lib/kasa-relay-bak-20261005.tar`. 되돌리기는 그 바이너리·env 를 제자리로 놓고
`sudo systemctl restart kasa-relay`(열쇠 파일은 지워도 되고 남겨도 옛 관문은 안 읽는다).

## 연결 한 번에 교체 기록 (2026-10-05)

99337a7b 관문으로 교체(sha256 a9bad99a…, Google·GitHub 연결 한 번에 로그인과 일 권한). 8c185712 에서 관문 쪽 변경은 이것뿐, env 변경 없음.
교체 전 백업 `/usr/local/bin/kasa-relay.bak-20261005b`(=8c185712). 되돌리기는 그 파일을 제자리로 놓고 `sudo systemctl restart kasa-relay`.
확인: `/relay/health` 200, `providers` 의 `connect` 둘 다 참, 무토큰 `/relay/connections` 401, 맥미니·맥북 재접속.

## Gmail 걷기 교체 기록 (2026-10-07)

472d2b9d 관문으로 교체(13:53:13, sha256 f69933a2…, Gmail 일 권한 걷기 — [account-connections.md](account-connections.md)). env 변경 없음.
켜면서 봉인함의 Google 연결 1개를 Google 에서 철회·삭제했다(로그 `gmail connections retired=1 revoked=1`, 감사 `gmail.retire`).
교체 전 백업 `/usr/local/bin/kasa-relay.bak-20261007`(sha256 73c25cc0…), `/var/lib/kasa-relay-bak-20261007-connections.tar`
(철회된 토큰이라 되살려도 메일은 안 열린다). 되돌리기는 그 바이너리를 제자리로 놓고 `sudo systemctl restart kasa-relay`.
확인: `/relay/health` 200, `providers` 의 `connect` google 거짓·github 참, 무토큰 `/relay/connections` 401, 메일 기능을 실은
`oauth/start` 400, 설정 Google 연결의 동의 URL scope `openid email profile` 뿐(교체 전엔 `gmail.readonly`·`gmail.send` 가 함께),
기기 whoami·GitHub 연결 정상, 맥미니·맥북 재접속.

## Claude 사슬 관문 갱신 교체 기록 (2026-10-07)

ee19de7b 관문으로 교체(15:05:52, sha256 f82c1c78…, Claude 로그인 사슬 맡기기·1분 갱신·끊김/막힘 폰 푸시 —
[agent-chains.md](agent-chains.md)). env 변경 없음. 켜면서 상태 옆에 `agent-chains/`(봉인 저장소·`audit.jsonl`)가 생긴다.
교체 전 백업 `/usr/local/bin/kasa-relay.bak-20261007b`(=472d2b9d, sha256 f69933a2…, 옆에 `.info`). 되돌리기는 그 파일을
제자리로 놓고 `sudo systemctl restart kasa-relay`(옛 관문은 `agent-chains/` 를 안 읽는다. 맡긴 사슬이 있었다면 기기들은
그 계정을 다시 로그인해야 한다).
전후 같음: `/relay/health` 200, 무토큰 whoami·connections 401, 기기 whoami 200, 없는 계정 로그인 401, `providers` connect
github 참·google 거짓, GitHub 연결 ok, 폰 `/u/<slug>/` 200, 맥미니·맥북 재접속(계정 2rami). 새 창구 `/relay/agent-chains` 는
404 → 200(빈 목록), 무토큰 401. 서울 IP 에서 토큰 창구는 가짜 갱신 토큰에 400 `invalid_grant`(막힘 없음 — curl 기본
UA 만 429, 관문은 `KASA-AgentChains/1`), 프로필 창구는 무토큰 401.
첫 사슬은 새 앱 버전(ee19de7b 이상)을 받은 기기가 맡기고, 첫 실제 갱신은 그 뒤 0~5시간 안이다 — 확인 방법은
[agent-chains.md](agent-chains.md) 「첫 실제 갱신 확인」.

## 계정 차례 공유 키 교체 기록 (2026-11-16)

운영 버전(b71213c9 로 추정 — 그 커밋 2분 뒤 기동, sha256 0a1c2172…)에 계정 동기화 파일 넷(`account_sync/{order,schema,choice,mod}.rs`,
opt-in 키 `claude_account_order`)만 얹어 지은 관문으로 교체했다(15:37:18, sha256 4933d7dc…). 그 사이 main 의 다른 크레이트
변경은 싣지 않았다. 도커 엔진이 응답하지 않아 `cargo zigbuild --release -p kasa-gateway --bin kasa-relay --target
x86_64-unknown-linux-gnu.2.36`(도커 빌드와 같은 glibc 기준)으로 지었다. 교체 전 백업 `/usr/local/bin/kasa-relay.bak-20261116`
(옆에 `.info`). 되돌리기는 그 파일을 제자리로 놓고 `sudo systemctl restart kasa-relay`(옛 관문은 그 키를 모를 뿐, 기기는 키를 빼고
다시 보낸다). 확인: `/relay/health` 200, 무토큰 whoami·connections·account-sync 401(전후 같음), 2R4MI·맥북 재접속, 관문 기록 오류 0.

## 로그인 금고 교체 기록 (2026-11-16)

bd51029b 관문으로 교체(18:09:35, sha256 902a0ee6…, `/relay/login-vault` 와 「로그인 금고」 승인 종류). env 변경 없음.
도커 엔진이 여전히 응답하지 않아 위와 같은 `cargo zigbuild` 로 지었다(서버 glibc 2.39). 교체 전 백업
`/usr/local/bin/kasa-relay.bak-20261116b`(=4933d7dc…, 옆에 `.info`). 되돌리기는 그 파일을 제자리로 놓고
`sudo systemctl restart kasa-relay`. 확인: `/relay/login-vault` 무토큰 404 → 401, `/relay/health` 200, 무토큰 whoami·connections
401(전후 같음), 데스크톱 넷 재접속, 교체 뒤 관문 기록 error·panic 0. 같은 때 폰 Ad Hoc 1.0.0(2611161806)을 올려 서울 `latest` 도 그 버전이다.
⚠️ `kasa-relay --help` 는 도움말이 아니라 기본값으로 켜지려 한다 — 서버에서 바이너리가 뜨는지만 보려다 「Address already in use」로 끝났다.

## 설치 페이지 겉모습 교체 기록 (2026-11-18)

폰 설치 페이지(`/relay/install/<token>/`·등록 상태)를 앱 겉모습으로 바꾼 관문은 **미니 설치 전용 관문만** 갈아 끼웠다 — 서울 Caddy 가
`/relay/install/*`(latest 제외)를 미니로 넘기니 서울 관문(bd51029b)은 그대로다. 운영 기준과 같게 bd51029b 에 9f2c91ef 만 얹어 이 맥에서
`MACOSX_DEPLOYMENT_TARGET=13.0 cargo build --release -p kasa-gateway --bin kasa-relay` 로 지었다(sha256 989be5d1…, 옆에 `kasa-relay.info`).
교체 전 미니 버전은 10-02 빌드였고 `~/.local/bin/kasa-relay.bak-20261118` 로 남겼다. 되돌리기는 그 파일을 제자리로 놓고
`launchctl kickstart -k gui/$(id -u)/com.geono.kasa-relay`. 확인: 공개 주소의 설치 페이지 200(진행표·QR 카드), manifest 전후 바이트 같음,
ipa 200, 서울 `latest` 무토큰 401(전후 같음), 관문 기록 error·panic 0.

## 금고 열쇠 맡기기 교체 기록 (2026-11-20)

7c9330be 관문으로 교체(08:49:15, sha256 1814c2ff…, `/relay/login-vault/escrow` 생김·`/relay/login-vault/joins` 와 승인 종류
`login-vault.join` 걷음). env 변경 없음. 도커 엔진이 응답하지 않아 `cargo zigbuild --release -p kasa-gateway --bin kasa-relay --target
x86_64-unknown-linux-gnu.2.36` 으로 지었다. 교체 전 운영 버전(11-18 17:53 교체분, 기록 없음, sha256 dda61107…)은
`/usr/local/bin/kasa-relay.bak-20261120`(옆에 `.info`). 되돌리기는 그 파일을 제자리로 놓고 `sudo systemctl restart kasa-relay` —
옛 관문에는 맡기기 창구가 없어 새 버전 기기는 열쇠를 못 받고(「이 관문은 … 지원하지 않아요」) 열쇠를 가진 기기는 다음 바퀴에 다시 맡겨
본다. 확인: `/relay/health` 200, 무토큰 `/relay/login-vault/escrow` 404 → 401, `/relay/login-vault/joins` 401 → 404, 무토큰
whoami·login-vault·browser-sync 401(전후 같음), 맥미니·2R4MI 재접속, 교체 뒤 관문 기록 error·panic 0.

## 카사런처 기기 묶음 교체 기록 (2026-11-28)

012550d7 관문으로 교체(20:59:31, sha256 571517df…, `/relay/launcher/*` 와 기기 종류 `launcher`). `gateway.sh build`(도커)로 지었고 서비스
파일·env 변경 없음. 교체 전 운영 버전(11-27 11:07 기동, 기록 없음 — a27071d1 커밋 9분 뒤라 그 버전으로 추정, sha256 4ccfb7ed…)은
`/usr/local/bin/kasa-relay.bak-20261128-205931`(옆에 `.info`). 되돌리기는 그 파일을 제자리로 놓고 `sudo systemctl restart kasa-relay` —
옛 관문은 launcher 토큰을 다른 길에서 거르지 않으니 되돌린 뒤엔 `/relay/devices` 에서 kind `launcher` 기기를 폐기한다. 확인: `/relay/health`
200, 무토큰 whoami·devices·account-sync 401(전후 같음), `/relay/launcher/sync` 404 → 401, 데스크톱 다섯 30초 안에 재접속, 관문 기록
error·panic 0. 실제 GitHub 되돌아오기 로그인으로 받은 런처 토큰은 whoami 만 통하고 devices·account-sync·profile 은 401 이었다.

## 카사런처 창구 열쇠 교체 기록 (2026-11-28)

e275f7bb 관문으로 교체(21:15:08, sha256 1a0755f2…, `/relay/launcher/channels`). 같은 때 상태 폴더에 `relay-launcher-channels.json`
(0600, kasa-relay 소유 — 카사브라우저 창구 주소·토큰·허락 계정 `2rami`)을 놓았다. 토큰은 미니 창구 폴더의 `token` 첫 줄을 ssh 로
이어 옮겨 화면·기록에 안 나왔다. 허락을 고치려면 그 파일만 고친다(요청마다 읽는다). 교체 전 버전(012550d7)은
`/usr/local/bin/kasa-relay.bak-20261128-211508`(옆에 `.info`). 확인: 무토큰 `/relay/launcher/channels` 401, 데스크톱 재접속,
error·panic 0, 허락된 계정의 런처가 창구에서 카사브라우저 최신 버전을 읽고 맥·Windows 격리 폴더에 깔았다.

## 카사런처 모바일 교체 기록 (2026-11-29)

3fb7c023 관문으로 교체(01:57:08, `/relay/launcher/ios-apps` 와 OAuth 되돌아오기 스킴 `kasalauncher:`). 서비스 파일·env 변경 없음.
교체 전 버전(e275f7bb, sha256 1a0755f2…)은 `/usr/local/bin/kasa-relay.bak-20261129-015708`(옆에 `.info`). 되돌리기는 그 파일을 제자리로
놓고 `sudo systemctl restart kasa-relay` — 옛 관문에선 아이폰 런처 로그인이 `invalid_redirect_uri` 로 막힌다. 확인: `/relay/health` 200,
무토큰 `/relay/launcher/ios-apps` 401, `kasalauncher://oauth` 로 oauth/start 가 authorization_url 을 줌, 데스크톱 넷 재접속, error·panic 0,
관리자 계정 런처 토큰으로 ios-apps 가 latest·latest-<번들> 버전 다섯을 줌. 같은 때 아이폰 런처(`com.debimarlene.kasalauncher`)
App ID 를 등록하고 맥미니에서 Ad Hoc 버전을 올린 뒤 `gateway.sh sync-install` 로 서울에도 놓았다(이번엔 3분 남짓 걸렸다).

## Codex 로그인 사슬 교체 기록 (2026-12-02)

2189d1d4 관문으로 교체(15:46:05, sha256 778e519c…, `/relay/agent-chains/codex/seal` 과 목록의 `codex` 칸, 봉인 저장소
`agent-chains/codex/`). `gateway.sh build`(도커)로 지었고 서비스 파일·env 변경 없음. 운영 버전(3fb7c023) 뒤 main 에 들어온 관문 쪽
크레이트 변경은 기기 쪽 코드뿐이라 관문 동작의 차이는 Codex 사슬뿐이다. 교체 전 버전(3fb7c023, sha256 a29fa32b…)은
`/usr/local/bin/kasa-relay.bak-20261202-154551`(옆에 `.info`), 교체 직전 `agent-chains/` 사본은 `/var/lib/kasa-relay-chains-bak-20261202-154541`.
되돌리기는 그 바이너리를 제자리로 놓고 `sudo systemctl restart kasa-relay` — 옛 관문은 Codex 창구에 404 를 주고 기기는 Codex 사슬을
건너뛴다. 이미 관문 토큰을 받은 기기의 auth.json 은 갱신 토큰이 비어 있어 접근 토큰이 끝나면(길어야 열흘) 그 기기에서 다시 로그인해야
한다. 사본은 되돌릴 때 덮지 않는다(새 관문이 갱신한 Claude 사슬을 옛 것으로 되돌리게 된다). 확인: `/relay/health` 200, 무토큰
whoami·agent-chains·Claude seal·devices 401(전후 같음), Codex seal 404 → 401, 계정 토큰 목록 200 에 `codex` 칸, Claude 사슬 다섯의
상태·갱신 시각·세대·만료 전후 같음, 데스크톱 넷 재접속, 폰 `/u/<주인 slug>/` 200, 관문 기록 error·panic 0.

## Codex 폐기 사슬 감지 교체 기록 (2026-12-10)

8d81f62f 에 7530fdaa 의 관문 쪽 변경(`kasa-device`·`kasa-gateway` 의 Codex 사슬)만 얹어 지은 관문으로 교체했다(15:17:20,
sha256 8f1fbc02…, `/relay/agent-chains/codex/check` 와 「더 늦게 발급된 로그인이면 사슬 토큰이 살아 있는지 묻고 지키기」). 그 사이
main 의 다른 크레이트 변경(kasa-collab·kasa-pty·kasa-socket)은 싣지 않았다. `gateway.sh build`(도커), 서비스 파일·env 변경 없음.
교체 전 버전(8d81f62f, 12-04 교체분)은 `/usr/local/bin/kasa-relay.bak-20261210-151720`(옆에 `.info`), 교체 직전 `agent-chains/` 사본은
`/var/lib/kasa-relay-chains-bak-20261210-151717`. 되돌리기는 그 바이너리를 제자리로 놓고 `sudo systemctl restart kasa-relay` — 옛
관문은 check 창구에 404 를 주고 기기는 건너뛴다. 확인: `/relay/health` 200, 무토큰 whoami·agent-chains·Codex seal·check 401, 사슬
일곱의 상태·갱신 시각·세대·만료 전후 같음, 관문 기록 error·panic 0. 바로 뒤 폐기된 사이오닉팀 Codex 사슬에 check 를 불러
`reconnect_required` 로 바뀐 것을 보고, 다시 로그인한 것이 `sealed` 로 맡겨졌다.

## 설치 주소의 새 도메인 (2026-12-24)

설치 링크를 `kasaterm.kasa.page` 로 열어도 iOS 설치 창에는 옛 주소가 떴다. 매니페스트·앱 파일·기기 등록 주소를 모두
`KASA_OAUTH_PUBLIC_ORIGIN` 으로 지었는데, 이 값은 옛 앱의 로그인 되돌아오기 때문에 옛 주소로 남아 있다.

- 설치 페이지·매니페스트·등록(`/relay/install/*`)은 미니 관문이 내준다. 미니 관문은 설치만 맡고 OAuth 되돌아오기를 받지 않아
  plist 의 `KASA_OAUTH_PUBLIC_ORIGIN` 을 `https://kasaterm.kasa.page` 로 바꿨다(백업 `com.geono.kasa-relay.plist.bak-20261224-origin`,
  되돌리기는 그 파일을 제자리로 놓고 `launchctl bootout` → `bootstrap`).
- 앱 안 새 버전 알림의 설치 주소(`/relay/install/latest`)는 서울 관문이 내준다. 서울의 `KASA_OAUTH_PUBLIC_ORIGIN` 은 그대로 두고,
  설치 링크만 `KASA_OAUTH_SECONDARY_ORIGIN` 을 먼저 쓴다(`Config::link_origin`). 로그인·알림 얼굴 주소는 바뀌지 않는다.

서울은 돌던 버전 49f254df 에 이 수정(67327152)만 얹어 교체했다(17:28:20, sha256 5ff97278…). main 의 다른 관문 변경은 싣지 않았다.
Cargo.lock 이 저장소에 없어 새로 풀면 라이브러리가 달라지므로, 돌던 바이너리에 박힌 크레이트 버전 77개를 뽑아 맞췄다. 서비스 파일·env 변경 없음.
교체 전 버전은 `/usr/local/bin/kasa-relay.bak-20261224-172805`(옆에 `.info`). 되돌리기는 그 파일을 제자리로 놓고 `sudo systemctl restart kasa-relay`.
확인: 두 주소의 health·providers 200, 무토큰 보호 경로 401(전후 같음), 기기 토큰의 latest 가 새 주소, 데스크톱 셋이 34초 안에 재접속, 기록 error·panic 0.

## 화면 설정 동기화와 새 설치 페이지 (2026-12-25)

앱 아이콘을 바꿔도 다른 기기에 안 번졌다. 관문이 모르는 설정 이름을 거절했고, 기기는 거절된 값을 보낸 것으로 적었다. 관문이 화면 설정을
이름이 아니라 모양으로 받아 넘기게 하고(`account_sync::prefs::carried`), 받는 이름을 응답 머리말 `x-kasa-sync-keys` 로 알린다.
다음부터는 화면 설정이 늘어도 관문을 바꾸지 않는다.

eb4e4106 로 지은 관문으로 서울(sha256 446315c3…, 계정·동기화)과 미니(sha256 412a36c2…, `/relay/install/*` 새 설치 페이지)를 교체했다.
서비스 파일·env 변경 없음. 교체 전 버전은 서울 `/usr/local/bin/kasa-relay.bak-20261225-211629`(옆에 `.info`), 미니
`~/.local/bin/kasa-relay.bak-20261225` 이고, 교체 직전 서울 상태 사본은 `/var/lib/kasa-relay-state-20261225-2114.tgz` 다.
확인: health·providers 200, 무토큰 account-sync 401, 데스크톱 모두 재접속, 이 맥에서 고른 앱 아이콘이 다른 맥 두 대에 번짐, 설치 페이지·아이콘·
매니페스트·앱 파일 200, 무토큰 latest 401.

## 되돌리기

1. Cloudflare DNS `kasaterm` 을 A → 터널 CNAME 으로: 레코드를 지우고 이 맥에서
   `cloudflared tunnel --config /dev/null route dns 613e1da6-1ee5-4a78-ba55-90ad5b432875 kasaterm.debimarlene.com`.
   미니 터널 ingress 의 `kasaterm.debimarlene.com` 줄(/lfs·관문)은 그대로 남아 있다.
2. 서울 상태를 미니로: 서울 관문을 내리고(`sudo systemctl stop kasa-relay`) `/var/lib/kasa-relay` 의 같은 파일들을 미니
   `~/.config/kasaterm/` 로(봉인 저장소·account-sync 는 소유자·0700/0600). 전환 직전 미니 상태는 `relay-backup-20261002-seoul.tar`.
3. 미니 plist 를 `com.geono.kasa-relay.plist.bak-20261002-seoul` 로 되돌리고 `launchctl bootout` → `bootstrap`.

## 새 도메인 (2026-11-23)

debimarlene.com 은 뎁마 봇 몫으로 남기고, 카사 쪽은 `kasa.page`, 개발·미리보기·기계 쪽은 `2rami.dev` 로 옮기는 중이다.
DNS 는 같은 Cloudflare 계정에 A `211.233.212.132`(DNS only)로 걸었고, 서울 앞단은 새 이름을 **옛 이름과 같은 곳으로** 받는다 — 깔린 앱이 옛 주소로 붙으니 옛 이름은 지우지 않는다.

| 옛 | 새 | 앞단 |
|---|---|---|
| kasaterm.debimarlene.com | kasaterm.kasa.page | `sites/kasaterm.caddy` 같은 사이트 |
| gw-kr.debimarlene.com | gw-kr.kasa.page | `sites/gw-kr.caddy` 같은 사이트 |
| relay-kr.debimarlene.com | relay-kr.kasa.page | nginx SNI → 8442, HTTP → 8480, iroh-relay가 두 이름을 한 인증서로 자동 갱신 |
| face.debimarlene.com | face.kasa.page | nginx SNI → 19443(kasa-face-edge, 원본은 l2d-style-bench `studio/relay/deploy`) |
| nacho·mm.debimarlene.com | nacho·mm.2rami.dev | `web.caddy` `tunneled_as` — Host 를 옛 이름으로 바꿔 미니 Caddy 로 |
| geono.debimarlene.com·geono.2rami.dev(허브), debimarlene.com/whoami·/portfolio/* | 2rami.dev | `web.caddy` 길로 가른다 — 맨 앞은 허브(Host 그대로), 작업 목록·아이콘은 서울 정적 폴더 `/srv/2rami.dev`(2rami-dev `deploy.sh`), 자기소개·지원용 덱은 `dashboard_app`(Host debimarlene.com). 옛 허브 이름은 화면만 308, `/api/*` 는 그대로. www 는 맨 앞으로 308 |
| kasabrowser-update-zmpf.debimarlene.com | update.kasa.page | `web.caddy` — 문지기 미리보기로. `/kasaterm/*` 는 카사텀 GitHub Pages 로(런처 매니페스트) |
| (새 이름) | debut.kasa.page | `web.caddy` `tunneled 18890` — 미니 Caddy → 상점 서비스 `com.kasa.debut-shop`(4310) |
| `<이름>-<4자>.debimarlene.com` | `<이름>-<4자>.2rami.dev` | `https://` 사이트 + 문지기가 앞 이름으로 둘 다 찾는다 |
| geono.debimarlene.com | geono.2rami.dev | `web.caddy` 같은 사이트 — Host 를 그대로 넘겨 허브가 접속한 이름으로 패스키 RP ID 를 고른다(옛 이름에 등록한 패스키는 옛 이름에서만) |

SSH의 `HostKeyAlias`는 기존 이름을 유지한다. 앱 기본 주소(카사텀 관문 · LFS · 폰 앱 webcredentials · 카사브라우저 업데이트)는 각 저장소에서 새 버전으로.

### 계정 관문과 OAuth

1. Google 웹 클라이언트의 승인된 리디렉션 URI에 `https://kasaterm.kasa.page/relay/oauth/google/callback`을 더한다. 새 주소용 GitHub OAuth App의 콜백은 `https://kasaterm.kasa.page/relay/oauth/github/callback`이다. 기존 GitHub 작업 권한 App에도 이 콜백을 더한다. 두 공급자와 작업 권한 App의 옛 콜백은 기존 기기가 계속 사용한다.
2. 서울 `/etc/kasa-relay/env`의 `KASA_OAUTH_PUBLIC_ORIGIN=https://kasaterm.debimarlene.com`과 기존 공급자 설정을 유지하며, `KASA_OAUTH_SECONDARY_ORIGIN=https://kasaterm.kasa.page`와 새 OAuth App의 `KASA_OAUTH_SECONDARY_GITHUB_CLIENT_ID`, `KASA_OAUTH_SECONDARY_GITHUB_CLIENT_SECRET`을 더한다. Google과 GitHub 작업 권한 App은 각자의 기존 자격을 두 주소에서 함께 쓴다. 상세 설정은 [account-oauth.md](account-oauth.md)에 있다.
3. `gateway.sh build`로 만든 바이너리와 전환 전 env·systemd 유닛 백업을 준비한다. `gateway.sh upgrade`에서 관문 연결이 잠시 끊겼다가 다시 붙는다. 계정·기기·봉인 저장소는 기존 서버의 상태를 계속 쓴다.
4. 두 주소에서 `/relay/health`, `/relay/oauth/providers`, Google·GitHub의 승인 URL과 실제 콜백·기기 토큰 교환을 확인한다. 옛 앱의 확인 코드 경로와 기존 기기의 `/relay/whoami`도 확인한 뒤 데스크톱·폰의 기본 주소를 새 주소로 바꿔 배포한다.
5. 운영 교체를 되돌릴 때는 백업한 바이너리·env·systemd 유닛을 복구하고 `sudo systemctl daemon-reload`와 `sudo systemctl restart kasa-relay`를 실행한다. 공급자 콜백 등록은 다음 전환에서 다시 쓸 수 있다.

2026-11-23 서울 관문 교체 후 두 주소에서 Google과 GitHub의 콜백 및 기기 토큰 교환을 확인했다. 옛 주소는 확인 코드 방식, 새 주소는 PKCE 리디렉션 방식으로 검증했다. 같은 기존 데스크톱 토큰의 `/relay/whoami`가 두 주소에서 통과했고 기존 데스크톱 네 대가 다시 연결됐다. 폰 기기 기록 네 건도 유지됐다. 이 버전부터 새 설정의 기본 주소는 `https://kasaterm.kasa.page`다.

## 설치 링크의 서울 이전 기록 (2026-12-26)

Caddy 의 `/relay/install/*` 예외를 지워 설치 링크도 서울 관문(8790)으로 보냈다(03:50, USR1 로 다시 읽기 — 기기 연결은 끊겼다가 몇 초 안에 다시 붙는다). 되돌리기는
`/root/Caddyfile.bak-20261226-install` 을 제자리로 놓고 `sudo systemctl kill -s USR1 --kill-whom=main kasa-edge`.
확인: 밖에서 받은 설치 파일 9개의 해시, 설치 페이지·매니페스트가 바꾸기 전과 같음, 두 주소와 `gw-kr` 의 `/relay/health` 200.

## LFS 길 걷기 기록 (2026-12-26)

git LFS 를 걷어 Caddy 의 `/lfs/*` 를 지웠다(07:57, 네 관문 주소가 같은 묶음을 쓴다). 이제 그 길은 404 다. 되돌리기는
`/root/Caddyfile.bak-20261226-lfs` 를 제자리로 놓고 `sudo systemctl kill -s USR1 --kill-whom=main kasa-edge`.
확인: 설치 파일 9개의 해시·페이지·매니페스트, 업데이트 목록, 웹 주소의 응답이 바꾸기 전과 같음. 다시 읽을 때 데스크톱 다섯 대의
관문 연결이 끊겼다가 1~8초 뒤 모두 다시 붙었다.
