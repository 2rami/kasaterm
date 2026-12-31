# 집 컴퓨터의 관문

`kasa-relay` 를 빌린 서버 대신 집에서 늘 켜 두는 맥에 두는 구성. 밖에서 들어오는 문을 열지 않고 Cloudflare 터널로만 나간다. 서버에 둔 구성은
[seoul-gateway.md](seoul-gateway.md), 기기끼리의 길은 [kasanet.md](kasanet.md)·[home-base.md](home-base.md).

```
폰·데스크톱 ─► pages.dev 통로(서울 지점) ─► 터널 ─► cloudflared(집) ─► kasa-relay 127.0.0.1:8790
```

**통로**(`tools/kasa-gateway-home/front/_worker.js`)를 앞에 두는 까닭은 속도다. 프록시를 켠 이름은 국내 통신사에서 홍콩이나 미국 지점으로 붙지만, 프록시를 끄고
pages.dev 를 가리킨 이름은 서울 지점으로 붙는다. 2026-12-31 실측, 관문까지 이어진 연결의 왕복:

| 어디서 | 빌린 서버(서울) | 터널만 | 통로 + 터널 |
|---|---|---|---|
| SK 회선 | 13ms | 149ms (홍콩) | 43ms (서울) |
| KT 회선 | 4ms | 870ms, 한 번 (로스앤젤레스) | 28ms (서울) |

통로는 접속자 주소를 `x-kasa-client-ip`, 부른 이름을 `x-kasa-host` 로 넘기고, 관문은 나눠 가진 열쇠 `KASA_RELAY_FRONT_KEY` 가 맞을 때만 믿는다(`front.rs`). 이름을
넘기지 않으면 관문이 통로 뒤의 주소를 `Host` 로 보고 소셜 로그인을 거절한다. 통로를 지나는 요청은 Cloudflare 의
하루 한도(무료 10만 건, 계정 전체)를 쓴다 — 넘으면 관문 전체가 안 열린다.

앞단(nginx·Caddy)이 없다. 전에 Caddy 가 답하던 둘은 관문이 스스로 답한다: `/.well-known/apple-app-site-association`, 그리고
`KASA_RELAY_LOGIN_VAULT=closed` 면 `/relay/login-vault*` 전부 503.

## 자리

| 것 | 곳 | 누가 읽나 |
|---|---|---|
| 자료 | `/var/db/kasa-gateway` | `_kasagate` 만(0700) |
| 설정·터널 열쇠 | `/usr/local/kasa-gateway/etc` | root 와 `_kasagate` |
| 실행 파일·`ctl`·`run.sh` | `/usr/local/kasa-gateway/bin` | 모두(고치는 것은 root) |
| 자동 실행 | `/Library/LaunchDaemons/page.kasa.gateway{,-tunnel}.plist` | |
| 기록 | `/Library/Logs/kasa-gateway` | |

- 로그인할 수 없는 사용자 `_kasagate` 로 돈다. 같은 맥에서 사람의 계정으로 도는 프로그램은 자료와 열쇠를 읽지 못한다.
- `tools/kasa-gateway-home/setup.sh` 를 그 맥에서 사람이 한 번 `sudo` 로 돌린다. 비밀번호 없이 되는 sudo 는 `ctl` 하나다. 사람의 계정으로 도는 프로그램은
  누구나 `ctl` 을 부를 수 있으므로, 자료는 설치 때 놓은 열쇠로 잠가서만 내고, 실행 파일은 우리 팀이 `page.kasa.gateway` 로 서명한 것만 받고, 설정·자료를 넣는 명령은
  옮긴 뒤 잠근다(`seal`). 다시 여는 `ctl unseal` 은 비밀번호를 묻는다.
- `run.sh` 는 자료·`device-sources.json`·`sync-deny.json` 가운데 하나라도 없으면 켜지 않는다. 빈 관문이 진짜 주소에 물리면 앱들이 로그인을 버리고, 목록이 빠지면 막아 둔
  기기가 풀린다.

## 옮기기 (`move.sh`)

`check`(설정 옮기기·잰 값) → 사람이 때를 정함 → `go` → 안 되면 `back`. `--dry` 는 할 일만 보여 준다.

- 먼저 할 것: 앱이 쓰는 이름을 통로로 돌리고 통로 뒤는 빌린 서버로 둔다. 이름을 Pages 에 등록하고 프록시를 끈 CNAME 으로 바꾸면 90초쯤 522 가 나온다(실측 89초) — 이어진
  연결은 그대로다. 그 뒤로는 이름을 다시 건드리지 않고 통로가 부를 자리만 바꾼다.
- `go`: 서울을 끄고 재부팅해도 안 뜨게 막는다 → 자료 복사(설치 폴더·비밀번호 금고·대화 보관은 빼고 2MB 남짓)와 통로 돌리기를 함께 → 집에서 켜기 → 설치 폴더 복사.
- `back`: 옛 사본이 아니라 **집에서 쓰던 자료**를 가져간다. 하루라도 돌았으면 Claude·Codex 갱신 토큰이 바뀌어 있어, 옛 사본으로 켜면 로그아웃된다.
- 관문 둘을 같은 자료로 동시에 켜지 않는다. `ctl stop` 은 컴퓨터를 다시 켜도 안 뜨게 해 둔다.

## 달라지는 것

- 그 맥이 꺼지거나 잠들면 로그인·기기 찾기·폰 알림이 멈춘다. 이미 이어진 기기끼리는 직통으로 계속 된다.
- 디스크 암호화(FileVault)를 켠 맥은 다시 켜진 뒤 사람이 비밀번호를 넣기 전까지 아무것도 안 뜬다. 자동 재부팅을 부르는 macOS 업데이트는 꺼 둔다.
- 관문을 거치는 통신의 TLS 가 Cloudflare 에서 풀린다. 직통과 본진은 끝에서 끝까지 잠겨 있다.
- Cloudflare 는 접속자를 IPv6 로도 넘긴다. 정해 둔 주소에서만 받는 기기(`KASA_RELAY_DEVICE_SOURCES`)가 IPv6 로 붙으면 503 으로 막히니 그 주소도 적는다.
- 국내 중계의 계정 기기 허용 목록은 관문이 같은 서버의 파일로 쓰던 것이다. 관문만 옮기면 목록이 굳어 새로 로그인한 기기가 중계를 못 쓴다. 중계 서버가 1분마다
  `GET /relay/kasanet/allow` 로 받아 간다(`tools/kasanet-relay/relay.sh pull`, 나눠 가진 열쇠 `KASA_RELAY_KASANET_KEY`).
- 폰 앱 놓기는 `mobile/tool/adhoc.sh`(`ctl install-app`), 매일 백업은 다른 맥에서 도는 `backup.sh`(`ctl snapshot`), 관문 업데이트는 `ctl upgrade` 다.
- Apple 로그인 열쇠는 root 소유에 `_kasagate` 그룹만 읽는 0640 이다. 관문은 그룹 읽기를 root 가 놓은 파일에만 받아 준다(`oauth_accounts/apple.rs`).
