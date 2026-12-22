//! `machines connect ssh://[user@]host[:port]` — 카사텀이 없는 기기에 창 없는 서버를 놓고 붙는다.
//!
//! 사람의 ssh(열쇠·에이전트·`~/.ssh/config`)를 그대로 부른다. 설정·열쇠는 읽기만 하고, 열쇠로 안 들어가는
//! 기기는 이 칸에서 ssh 가 직접 비밀번호·호스트 확인을 묻는다(앱은 비밀번호를 받지 않는다). 그 연결은
//! 마스터로 남겨 앱의 터널이 이어 쓴다(`ssh_host::control_path`).
//!
//! 걸음: 들어가 OS·CPU·홈·설치 버전·도는 서버를 묻고 → 맞는 실행 파일을 `~/.local/bin` 에 올리고(없거나 버전이
//! 다를 때) → 사용자 권한으로 띄우고(sudo 없음) → 명부에 올린 뒤 → 그 기기에 셸을 연다.

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};

use crate::protocol::{Request, Response};
use crate::ssh_host::{self, SshAddress};


const PROBE: &str = r#"
printf 'os=%s\n' "$(uname -s)"
printf 'arch=%s\n' "$(uname -m)"
printf 'home=%s\n' "$HOME"
printf 'host=%s\n' "$(uname -n)"
b="$HOME/.local/bin/kasa-serve-web"
s="$HOME/.local/state/kasaterm/serve.sock"
if [ -x "$b" ]; then
  printf 'installed=%s\n' "$("$b" --version 2>/dev/null | head -n 1)"
  printf 'running=%s\n' "$("$b" --ping "$s" 2>/dev/null | head -n 1)"
fi
if command -v loginctl >/dev/null 2>&1; then
  printf 'linger=%s\n' "$(loginctl show-user "$(id -un)" -p Linger 2>/dev/null | sed 's/^Linger=//')"
fi
"#;

#[derive(Default)]
struct Opts {
    address: String,
    name: Option<String>,
    cwd: Option<String>,
    run: Option<String>,
    here: bool,
    reinstall: bool,
    restart: bool,
}

impl Opts {
    fn parse(args: &[String]) -> Result<Self> {
        let mut o = Opts::default();
        let mut it = args.iter();
        while let Some(a) = it.next() {
            let mut value = || it.next().cloned().ok_or_else(|| anyhow!("{a} 뒤에 값이 필요해요"));
            match a.as_str() {
                "--name" => o.name = Some(value()?),
                "--cwd" => o.cwd = Some(value()?),
                "--run" => o.run = Some(value()?),
                "--here" => o.here = true,
                "--reinstall" => o.reinstall = true,
                "--restart" => o.restart = true,
                s if s.starts_with("ssh://") && o.address.is_empty() => o.address = s.to_string(),
                s if s.starts_with('%') => {}
                other => bail!("모르는 인자: {other}"),
            }
        }
        Ok(o)
    }
}

#[derive(Default, Debug)]
struct Probe {
    os: String,
    arch: String,
    home: String,
    host: String,
    installed: String,
    running: Option<Value>,
    linger: Option<String>,
}

impl Probe {
    fn parse(text: &str) -> Self {
        let mut p = Probe::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim().to_string();
            match k {
                "os" => p.os = v,
                "arch" => p.arch = v,
                "home" => p.home = v,
                "host" => p.host = v,
                "installed" => p.installed = v,
                "running" => p.running = serde_json::from_str::<Value>(&v).ok().filter(|r| r["ok"] == true),
                "linger" if !v.is_empty() => p.linger = Some(v),
                _ => {}
            }
        }
        p
    }

    /// `kasa-serve-web 0.2.315 abcd1234` 의 버전.
    fn installed_version(&self) -> Option<&str> {
        let mut words = self.installed.split_whitespace();
        (words.next() == Some("kasa-serve-web")).then(|| words.next()).flatten()
    }
}

fn say(line: impl AsRef<str>) {
    let _ = writeln!(std::io::stderr().lock(), "{}", line.as_ref());
}

fn ssh(target: &str, batch: bool) -> Command {
    let mut c = Command::new("ssh");
    c.args(ssh_host::control_args());
    if batch {
        c.args(["-o", "BatchMode=yes"]);
    }
    c.args(["-o", "ConnectTimeout=10", target]);
    c
}

/// 한 줄 명령. 성공이면 stdout, 실패면 stderr 마지막 줄.
fn remote(target: &str, command: &str, stdin: Option<&[u8]>) -> Result<String, String> {
    let mut c = ssh(target, true);
    c.arg(command).stdout(Stdio::piped()).stderr(Stdio::piped());
    c.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = c.spawn().map_err(|e| format!("ssh 를 못 띄웠어요: {e}"))?;
    if let (Some(data), Some(mut pipe)) = (stdin, child.stdin.take()) {
        pipe.write_all(data).map_err(|e| format!("ssh 로 보내다 끊겼어요: {e}"))?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(err.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("**")).last().unwrap_or("ssh 실패").to_string())
    }
}

fn needs_human(why: &str) -> bool {
    ["Permission denied", "Host key verification failed", "No more authentication methods", "Too many authentication failures"]
        .iter()
        .any(|m| why.contains(m))
}

/// 열쇠로 먼저 들어가 보고, 안 되면 이 칸에서 사람이 답하게 한다. 그 연결은 마스터로 남아 뒤 걸음과 앱 터널이 쓴다.
fn probe(target: &str) -> Result<Probe> {
    let script = PROBE.as_bytes();
    match remote(target, "sh -s", Some(script)) {
        Ok(out) => return Ok(Probe::parse(&out)),
        Err(why) if needs_human(&why) && std::io::stdin().is_terminal() => {
            say(format!("열쇠만으로는 들어가지 못했어요({why})."));
            say("아래에서 ssh 가 묻는 것(호스트 확인·비밀번호)에 답해 주세요. 비밀번호는 카사텀이 받지 않습니다.");
        }
        Err(why) if needs_human(&why) => {
            bail!("{target} 에 열쇠로 들어가지 못했어요({why}) — 터미널 칸에서 다시 실행하면 ssh 가 비밀번호·호스트 확인을 묻습니다")
        }
        Err(why) => bail!("{target} 에 닿지 않아요: {why}"),
    }
    if ssh_host::control_path().is_none() {
        bail!("ssh 연결을 이어 쓸 자리(/tmp/kasaterm-ssh-<uid>)를 만들지 못했어요");
    }
    let status = Command::new("ssh")
        .args(ssh_host::control_args())
        .args(["-o", "ControlMaster=yes", "-o", "ControlPersist=yes", "-o", "ConnectTimeout=15", "-fN", target])
        .status()
        .context("ssh 를 못 띄웠어요")?;
    if !status.success() {
        bail!("{target} 로그인에 실패했어요");
    }
    // 호스트 확인만 필요했던 기기는 이제 열쇠로 들어간다 — 그러면 마스터를 남길 까닭이 없다.
    let keys_work = Command::new("ssh")
        .args(["-o", "ControlPath=none", "-o", "BatchMode=yes", "-o", "ConnectTimeout=10", target, "exit 0"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    let out = remote(target, "sh -s", Some(script)).map_err(|why| anyhow!("{target} 에서 확인하지 못했어요: {why}"));
    if keys_work {
        let _ = Command::new("ssh").args(ssh_host::control_args()).args(["-O", "exit", target]).stderr(Stdio::null()).status();
    } else {
        say("이 기기는 비밀번호로 들어갑니다 — 이번 연결을 살려 두고 앱이 이어 씁니다. 연결이 끊기면 이 명령을 다시 실행해 주세요.");
    }
    Ok(Probe::parse(&out?))
}

fn host_triple() -> Option<&'static str> {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("aarch64-apple-darwin")
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("x86_64-unknown-linux-musl")
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Some("aarch64-unknown-linux-musl")
    } else {
        None
    }
}

fn cache_dir() -> Option<PathBuf> {
    let home = crate::home_dir()?;
    Some(if cfg!(target_os = "macos") {
        home.join("Library/Caches/kasaterm/remote-serve")
    } else {
        std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".cache")).join("kasaterm/remote-serve")
    })
}

/// 올릴 실행 파일. 손으로 구운 폴더(`KASATERM_REMOTE_SERVE_DIR`) → 같은 OS·CPU 면 이 CLI 옆의 것 → 받아 둔 것 →
/// 이 버전의 릴리스에서 받기(sha256 확인) 순이다.
fn local_binary(triple: &str, version: &str) -> Result<PathBuf> {
    let name = ssh_host::asset_name(triple);
    if let Some(dir) = std::env::var_os("KASATERM_REMOTE_SERVE_DIR").filter(|d| !d.is_empty()) {
        let path = Path::new(&dir).join(&name);
        if path.is_file() {
            return Ok(path);
        }
        bail!("KASATERM_REMOTE_SERVE_DIR 에 {name} 이 없어요");
    }
    if host_triple() == Some(triple) {
        if let Some(beside) = std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.join("kasa-serve-web"))) {
            if beside.is_file() {
                return Ok(beside);
            }
        }
    }
    let dir = cache_dir().ok_or_else(|| anyhow!("홈 폴더를 몰라 받을 자리가 없어요"))?.join(format!("v{version}"));
    let path = dir.join(&name);
    if path.is_file() {
        return Ok(path);
    }
    download(version, &name, &dir)?;
    Ok(path)
}

fn download(version: &str, name: &str, dir: &Path) -> Result<()> {
    let url = format!("{}v{version}/{name}", ssh_host::RELEASE_DOWNLOAD);
    say(format!("{name} 을 받아요({url})"));
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{name}.part"));
    let fetch = |url: &str, out: &Path| {
        Command::new("curl").args(["-fsSL", "--retry", "2", "-o"]).arg(out).arg(url).status().is_ok_and(|s| s.success())
    };
    let sums = dir.join(format!(".{name}.sha256"));
    if !fetch(&url, &tmp) || !fetch(&format!("{url}.sha256"), &sums) {
        let _ = std::fs::remove_file(&tmp);
        bail!(
            "이 버전(v{version})의 {name} 을 받지 못했어요 — 아직 릴리스에 안 붙었을 수 있어요. 손으로 구운 것은 \
             KASATERM_REMOTE_SERVE_DIR 로 줄 수 있어요(scripts/build-remote-serve.sh)"
        );
    }
    let want = std::fs::read_to_string(&sums)?.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
    let _ = std::fs::remove_file(&sums);
    let got = sha256_file(&tmp)?;
    if want.len() != 64 || got != want {
        let _ = std::fs::remove_file(&tmp);
        bail!("{name} 의 sha256 이 맞지 않아요(받은 것 {got}, 릴리스 {want})");
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
    }
    std::fs::rename(&tmp, dir.join(name))?;
    Ok(())
}

fn sha256_file(path: &Path) -> Result<String> {
    use sha2::{Digest, Sha256};
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher)?;
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn upload(target: &str, file: &Path, home: &str) -> Result<()> {
    let bin = ssh_host::remote_bin(home);
    let dir = bin.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
    let tmp = format!("{dir}/.kasa-serve-web.new");
    let q = ssh_host::quote;
    let command = format!(
        "umask 077; mkdir -p {} && cat > {} && chmod 755 {} && mv -f {} {}",
        q(&dir), q(&tmp), q(&tmp), q(&tmp), q(&bin)
    );
    let data = std::fs::read(file).with_context(|| format!("{} 을 못 읽었어요", file.display()))?;
    say(format!("{} 에 올려요({:.1}MB)", bin, data.len() as f64 / 1_048_576.0));
    remote(target, &command, Some(&data)).map_err(|why| anyhow!("올리지 못했어요: {why}"))?;
    Ok(())
}

fn running_version(running: &Value) -> &str {
    running["version"].as_str().unwrap_or_default()
}

fn default_label(probe: &Probe, addr: &SshAddress) -> String {
    let host = if probe.host.is_empty() { addr.host.as_str() } else { probe.host.as_str() };
    let short = host.split('.').next().filter(|s| !s.is_empty() && s.parse::<u8>().is_err()).unwrap_or(host);
    short.to_string()
}

fn call(socket_path: &str, method: &str, params: Value) -> Result<Value> {
    let resp = super::roundtrip(socket_path, &Request { id: json!(method), method: method.into(), params })?;
    if !resp.ok {
        bail!("{}", resp.error.map(|e| e.message).unwrap_or_else(|| format!("{method} 실패")));
    }
    Ok(resp.result.unwrap_or(Value::Null))
}

pub(super) fn run(socket_path: &str, args: &[String]) -> Result<Response> {
    let opts = Opts::parse(args)?;
    let addr = SshAddress::parse(&opts.address).map_err(|e| anyhow!(e))?;
    let target = addr.uri();
    let version = env!("CARGO_PKG_VERSION");
    say(format!("{target} 에 들어가요"));
    let probe = probe(&target)?;
    if probe.home.is_empty() {
        bail!("{target} 의 홈 폴더를 알아내지 못했어요");
    }
    let triple = ssh_host::target_triple(&probe.os, &probe.arch)
        .ok_or_else(|| anyhow!("{} {} 기기는 아직 못 붙여요 — macOS(arm64)·Linux(x86_64·aarch64)만 돼요", probe.os, probe.arch))?;
    let bin = ssh_host::remote_bin(&probe.home);
    let sock = ssh_host::remote_socket(&probe.home);
    let installed = probe.installed_version();
    if opts.reinstall || installed != Some(version) {
        let file = local_binary(triple, version)?;
        upload(&target, &file, &probe.home)?;
        let now = remote(&target, &format!("{} --version", ssh_host::quote(&bin)), None)
            .map_err(|why| anyhow!("올린 서버가 돌지 않아요: {why}"))?;
        say(format!("깔았어요: {now}{}", installed.map(|v| format!(" (이전 버전 {v})")).unwrap_or_default()));
    }
    if let Some(running) = probe.running.as_ref() {
        let stale = running_version(running) != version || opts.reinstall;
        let sessions = running["sessions"].as_u64().unwrap_or(0);
        if stale && (sessions == 0 || opts.restart) {
            say(format!("돌던 서버(버전 {})를 새 버전으로 갈아 끼워요{}", running_version(running),
                if sessions > 0 { format!(" — 셸 {sessions}개가 닫혀요") } else { String::new() }));
            remote(&target, &format!("{} --stop {}", ssh_host::quote(&bin), ssh_host::quote(&sock)), None)
                .map_err(|why| anyhow!("돌던 서버를 멈추지 못했어요: {why}"))?;
        } else if stale {
            say(format!(
                "돌던 서버(버전 {})가 셸 {sessions}개를 쥐고 있어 그대로 둡니다. 새 버전은 깔아 두었고, 칸을 다 닫은 뒤나 --restart 로 갈아 끼워요",
                running_version(running)
            ));
        }
    }
    let started = remote(&target, &ssh_host::ensure_command(&probe.home), None)
        .map_err(|why| anyhow!("서버를 띄우지 못했어요: {why}"))?;
    let state: Value = serde_json::from_str(started.lines().last().unwrap_or_default()).unwrap_or(Value::Null);
    say(format!(
        "서버 {}: 버전 {} · 셸 {}개 · {}",
        if state["started"] == true { "띄움" } else { "이미 도는 중" },
        state["version"].as_str().unwrap_or("?"),
        state["sessions"].as_u64().unwrap_or(0),
        sock
    ));
    if probe.os == "Linux" && probe.linger.as_deref().is_some_and(|l| l != "yes") {
        say("안내: 이 기기는 로그아웃하면 사용자 프로세스를 거둘 수 있어요(systemd). 서버와 셸을 남기려면 그 기기에서 \
             `loginctl enable-linger` 를 한 번 실행해 주세요. 카사텀은 자동으로 켜지 않습니다.");
    }
    let label = opts.name.clone().unwrap_or_else(|| default_label(&probe, &addr));
    let registered = call(socket_path, "machine.add_ssh", json!({ "label": label, "ssh": target, "serve_socket": sock }))?;
    let label = registered["label"].as_str().unwrap_or(&label).to_string();
    say(format!("기기 「{label}」 로 올렸어요 — 다음부터는 `kasaterm-cli machines connect {label}`"));
    let from = std::env::var("KASATERM_PANE_ID").ok().filter(|s| !s.is_empty());
    let deadline = Instant::now() + Duration::from_secs(40);
    loop {
        let list = call(socket_path, "machine.list", json!({ "from": from }))?;
        let online = list["machines"].as_array().into_iter().flatten().any(|m| m["label"] == label.as_str() && m["online"] == true);
        if online {
            break;
        }
        if Instant::now() > deadline {
            bail!("「{label}」 을 명부에 올렸지만 40초 안에 연결되지 않았어요 — `kasaterm-cli machines --json` 의 roster 에서 끊긴 이유를 보세요");
        }
        std::thread::sleep(Duration::from_millis(700));
    }
    super::roundtrip(
        socket_path,
        &Request {
            id: json!("machines"),
            method: "surface.remote".into(),
            params: json!({ "base": label, "cwd": opts.cwd, "from": from, "here": opts.here, "run": opts.run }),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_parses_fields() {
        let p = Probe::parse(
            "os=Linux\narch=aarch64\nhome=/home/kasa\nhost=build.example\ninstalled=kasa-serve-web 0.2.315 abcd1234\n\
             running={\"ok\":true,\"version\":\"0.2.314\",\"sessions\":2}\nlinger=no\n",
        );
        assert_eq!((p.os.as_str(), p.arch.as_str(), p.home.as_str()), ("Linux", "aarch64", "/home/kasa"));
        assert_eq!(p.installed_version(), Some("0.2.315"));
        assert_eq!(p.running.as_ref().map(running_version), Some("0.2.314"));
        assert_eq!(p.linger.as_deref(), Some("no"));
        let empty = Probe::parse("os=Darwin\narch=arm64\nhome=/Users/a\nrunning=\nlinger=\n");
        assert!(empty.running.is_none() && empty.linger.is_none() && empty.installed_version().is_none());
    }

    #[test]
    fn opts_take_address_and_flags() {
        let args: Vec<String> = ["ssh://u@h:2", "--name", "빌드", "--here", "--reinstall"].iter().map(|s| s.to_string()).collect();
        let o = Opts::parse(&args).unwrap();
        assert_eq!((o.address.as_str(), o.name.as_deref(), o.here, o.reinstall), ("ssh://u@h:2", Some("빌드"), true, true));
        assert!(Opts::parse(&["ssh://h".to_string(), "--bogus".to_string()]).is_err());
    }

    #[test]
    fn default_label_uses_short_hostname() {
        let addr = SshAddress::parse("ssh://u@10.0.0.5").unwrap();
        let p = Probe { host: "build-01.lab.example".into(), ..Default::default() };
        assert_eq!(default_label(&p, &addr), "build-01");
        assert_eq!(default_label(&Probe::default(), &addr), "10.0.0.5");
    }
}
