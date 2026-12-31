# 집 컴퓨터의 관문

`kasa-relay` 를 빌린 서버 대신 집에서 늘 켜 두는 맥에 두는 구성. 밖에서 들어오는 문을 열지 않고 Cloudflare 터널로만 나간다. 서버에 둔 구성은
[seoul-gateway.md](seoul-gateway.md), 기기끼리의 길은 [kasanet.md](kasanet.md)·[home-base.md](home-base.md).

```
폰·데스크톱 ─► Cloudflare ─► cloudflared(집) ─► kasa-relay 127.0.0.1:8790
```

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
- `tools/kasa-gateway-home/setup.sh` 를 그 맥에서 사람이 한 번 `sudo` 로 돌린다. 비밀번호 없이 되는 sudo 는 `ctl` 하나다. `ctl` 은 자료를 늘 잠가서(age) 내고,
  이미 있는 자료를 덮지 않는다.
- `run.sh` 는 자료·`device-sources.json`·`sync-deny.json` 가운데 하나라도 없으면 켜지 않는다. 빈 관문이 진짜 주소에 물리면 앱들이 로그인을 버리고, 목록이 빠지면 막아 둔
  기기가 풀린다.

## 옮기기 (`move.sh`)

`check`(설정 옮기기·잰 값) → 사람이 때를 정함 → `go` → 안 되면 `back`. `--dry` 는 할 일만 보여 준다.

- `go`: 서울을 끄고 재부팅해도 안 뜨게 막는다 → 자료 복사(설치 폴더·비밀번호 금고·대화 보관은 빼고 2MB 남짓) → 집에서 켜기 → 주소 돌리기 → 설치 폴더 복사.
  주소의 보관 시간을 한 시간 전에 60초로 낮춰 두면 멈추는 시간은 1~2분이다.
- `back`: 옛 사본이 아니라 **집에서 쓰던 자료**를 가져간다. 하루라도 돌았으면 Claude·Codex 갱신 토큰이 바뀌어 있어, 옛 사본으로 켜면 로그아웃된다.
- 관문 둘을 같은 자료로 동시에 켜지 않는다. `ctl stop` 은 컴퓨터를 다시 켜도 안 뜨게 해 둔다.

## 달라지는 것

- 그 맥이 꺼지거나 잠들면 로그인·기기 찾기·폰 알림이 멈춘다. 이미 이어진 기기끼리는 직통으로 계속 된다.
- 디스크 암호화(FileVault)를 켠 맥은 다시 켜진 뒤 사람이 비밀번호를 넣기 전까지 아무것도 안 뜬다. 자동 재부팅을 부르는 macOS 업데이트는 꺼 둔다.
- 관문을 거치는 통신의 TLS 가 Cloudflare 에서 풀린다. 직통과 본진은 끝에서 끝까지 잠겨 있다.
- Cloudflare 는 접속자를 IPv6 로도 넘긴다. 정해 둔 주소에서만 받는 기기(`KASA_RELAY_DEVICE_SOURCES`)가 IPv6 로 붙으면 503 으로 막히니 그 주소도 적는다.
- 폰 앱 놓기는 `ctl install-app <토큰> <sha256>`, 백업은 `ctl snapshot`, 관문 업데이트는 `ctl upgrade` 다.
