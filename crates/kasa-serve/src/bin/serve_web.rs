//! `kasa-serve-web` — 창 없는 카사텀 서버. 두 갈래로 쓴다.
//!
//! - 웹뷰 받침(`--port`, 기본 8766): kasaterm 이 꺼져도 workspace-ui 가 `claude agents` 배경 세션과
//!   대화 기록을 계속 보게 같은 HTTP 서버를 띄운다. workspace-ui 의 BASE 가 8765 가 죽으면 이 포트로 내려온다.
//! - ssh 로 붙는 기기(`--socket`): 다른 기기의 앱이 `machines connect ssh://…` 로 이 실행 파일을
//!   `~/.local/bin` 에 놓고 띄운다. 셸(PTY)은 이 프로세스가 쥐고, 앱은 ssh `-L` 로 이 소켓을 끌어가 붙는다.
//!
//!   kasa-serve-web [--cwd <dir>] [--port <n>]
//!   kasa-serve-web --socket <path> [--cwd <dir>] [--detach]
//!   kasa-serve-web --ping <path> | --stop <path> | --version

use std::path::PathBuf;
use std::sync::Arc;

use kasa_backend::standalone::StandaloneBackend;

const DEFAULT_PORT: u16 = 8766;

fn main() -> anyhow::Result<()> {
    #[cfg(target_os = "linux")]
    kasa_socket::cli::run_browser_opener_if_invoked();
    // claude pane 안에서 손으로 띄우는 경우가 실제로 있다(이사 리허설·수동 배포).
    // 그 env 의 claude 마커를 물려받으면 이 데몬이 낳는 **모든 셸**의 claude 가
    // transcript 저장을 끈다 — 이사(migrate)로 옮겨 온 대화가 그 순간부터 안 남는다.
    // kasaterm 부팅 첫 줄(scrub_inherited_claude_markers, main.rs 목록과 동기)과 같다.
    for k in [
        "CLAUDE_CODE_CHILD_SESSION",
        "CLAUDE_CODE_TEAMMATE_MODE",
        "CLAUDE_CODE_FORK_SUBAGENT",
        "CLAUDE_CODE_SESSION_ID",
        "CLAUDE_CODE_ENTRYPOINT",
        "CLAUDE_CODE_EXECPATH",
        "CLAUDE_PID",
        "CLAUDECODE",
    ] {
        std::env::remove_var(k);
    }
    // pane 안에서 띄운 데몬은 그 pane 의 kasaterm 정체(env)도 물려받는다 — 그대로
    // 두면 이 데몬이 낳는 모든 셸이 **띄운 사람의 페르소나·계정 프록시·pane id** 를
    // 달고 태어난다(2026-08-27 실측: 원격 pane 의 claude 가 이토 페르소나 + 남의
    // 계정 프록시 포트로 떴다). 데몬 셸은 평범한 로그인 셸로 태어나야 한다.
    // 설정 덮어쓰기 둘은 남긴다 — 정체(pane id·페르소나·계정)가 아니라 **이 데몬
    // 자신이 어느 명부·유저 파일을 볼지**라, 검증 리그가 사용자 파일을 안 건드리고
    // 가짜 기계·가짜 유저를 가리키는 유일한 손이다(machines.rs·mobile.rs 머리말).
    const KEEP: [&str; 3] = ["KASATERM_MACHINES", "KASATERM_MOBILE_USERS", "KASATERM_GATEWAY"];
    let stale: Vec<String> = std::env::vars()
        .map(|(k, _)| k)
        .filter(|k| !KEEP.contains(&k.as_str()))
        .filter(|k| {
            k.starts_with("KASATERM_")
                || k == "CMUX_SOCKET_PATH"
                || k == "KASASPACE_MCP_PORT"
                || k == "ANTHROPIC_BASE_URL"
        })
        .collect();
    for k in stale {
        std::env::remove_var(&k);
    }
    let opts = Opts::parse();
    if opts.version {
        println!("kasa-serve-web {} {}", env!("CARGO_PKG_VERSION"), build());
        return Ok(());
    }
    #[cfg(unix)]
    if let Some(sock) = opts.ping.as_deref() {
        return match host::status(sock) {
            Ok(v) => {
                println!("{v}");
                Ok(())
            }
            Err(e) => {
                eprintln!("kasa-serve-web: {e:#}");
                std::process::exit(1);
            }
        };
    }
    #[cfg(unix)]
    if let Some(sock) = opts.stop.as_deref() {
        return host::stop(sock);
    }
    #[cfg(unix)]
    if opts.detach {
        let sock = opts.socket.as_deref().ok_or_else(|| anyhow::anyhow!("--detach needs --socket <path>"))?;
        return host::detach(sock, opts.cwd.as_deref());
    }
    kasa_device::machines::set_build_id(build());
    let (cwd, port) = (opts.cwd.clone(), opts.port);
    let root = cwd
        .or_else(|| opts.socket.as_ref().and_then(|_| kasa_socket::home_dir()))
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    // 웹 셸도 본판 칸과 같은 이름·「Last login」 파일을 쓴다.
    kasa_pty::set_host_policy(kasa_pty::HostPolicy {
        term_program: Some(("kasaterm".into(), env!("CARGO_PKG_VERSION").into())),
        last_login_dir: kasa_socket::home_dir().map(|h| h.join(".config").join("kasaterm")),
        clipboard: None,
        scrollback_mb: None,
        shared_input: false,
    });
    let backend = StandaloneBackend::new(root.clone());
    #[cfg(target_os = "linux")]
    let (_browser_shim, backend) = {
        // 칸의 `kasaterm-open` 이 이 서버를 찾는 길 — 소켓으로 떴으면 포트가 없다.
        match opts.socket.as_ref() {
            Some(sock) => std::env::set_var("KASATERM_SERVE_SOCKET", sock),
            None => std::env::set_var("KASASPACE_MCP_PORT", port.to_string()),
        }
        let shim = install_browser_default().unwrap_or_else(|error| {
            eprintln!("kasa-serve-web: browser shim unavailable: {error}");
            None
        });
        (shim, backend.with_url_opener(open_url_in_viewer))
    };
    let backend = Arc::new(backend);
    // Scheduler OFF: firing/consuming ~/.config/kasaterm/schedule.json is kasaterm's
    // job — a headless run bails on delivery yet would still persist items as consumed.
    #[cfg(unix)]
    if let Some(sock) = opts.socket.clone() {
        kasa_http::spawn_http_server_at(backend, kasa_http::Ingress::Unix(sock.clone()), false)?;
        eprintln!("kasa-serve-web {} ({}): ssh host on {} (root {})", env!("CARGO_PKG_VERSION"), build(), sock.display(), root.display());
        loop {
            std::thread::park();
        }
    }
    let bound = kasa_http::spawn_http_server_opts(backend, port, false)?;
    // workspace-ui probes a FIXED fallback port (VITE_MCP_FALLBACK_PORT, default 8766) with
    // no runtime discovery, so silently landing on an OS-assigned port (spawn_http_server's
    // conflict fallback) would leave the webview blind. Refuse rather than phantom-bind.
    if bound != port {
        eprintln!(
            "kasa-serve-web: port {port} is taken (bound {bound} instead) — workspace-ui can't discover that. Free {port} or pass --port <n> matching the webview's fallback port."
        );
        std::process::exit(1);
    }
    eprintln!(
        "kasa-serve-web: standalone webview backend on http://127.0.0.1:{bound}/workspace-ui/  (root {})",
        root.display()
    );
    // Park forever — loop because park() is documented to wake spuriously without
    // an unpark; a bare park() could return and tear down the detached http thread.
    loop {
        std::thread::park();
    }
}

/// 이 실행 파일의 빌드 표식 — git 이 없던 굽기(빈 컨테이너)는 크레이트 버전으로 물러선다.
fn build() -> &'static str {
    match env!("KASA_SERVE_BUILD") {
        "" => env!("CARGO_PKG_VERSION"),
        rev => rev,
    }
}

#[derive(Default)]
#[cfg_attr(not(unix), allow(dead_code))]
struct Opts {
    cwd: Option<PathBuf>,
    port: u16,
    socket: Option<PathBuf>,
    detach: bool,
    ping: Option<PathBuf>,
    stop: Option<PathBuf>,
    version: bool,
}

impl Opts {
    fn parse() -> Self {
        let mut o = Opts { port: DEFAULT_PORT, ..Default::default() };
        let mut it = std::env::args().skip(1);
        while let Some(a) = it.next() {
            match a.as_str() {
                "--cwd" => o.cwd = it.next().map(PathBuf::from),
                "--port" => {
                    if let Some(p) = it.next().and_then(|s| s.parse().ok()) {
                        o.port = p;
                    }
                }
                "--socket" => o.socket = it.next().map(PathBuf::from),
                "--detach" => o.detach = true,
                "--ping" => o.ping = it.next().map(PathBuf::from),
                "--stop" => o.stop = it.next().map(PathBuf::from),
                "--version" | "-V" => o.version = true,
                "-h" | "--help" => {
                    eprintln!("usage: kasa-serve-web [--cwd <dir>] [--port <n>]\n       kasa-serve-web --socket <path> [--cwd <dir>] [--detach]\n       kasa-serve-web --ping <path> | --stop <path> | --version");
                    std::process::exit(0);
                }
                _ => {}
            }
        }
        o
    }
}

/// ssh 로 붙는 기기의 서버 다루기 — 앱이 ssh 명령 한 줄로 부르므로 답은 JSON 한 줄이다.
#[cfg(unix)]
mod host {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;
    use std::path::Path;
    use std::time::Duration;

    use anyhow::{anyhow, bail, Context, Result};
    use serde_json::{json, Value};

    fn get(sock: &Path, path: &str) -> Result<Value> {
        let mut s = UnixStream::connect(sock).with_context(|| format!("no server on {}", sock.display()))?;
        s.set_read_timeout(Some(Duration::from_secs(5)))?;
        write!(s, "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")?;
        let mut raw = Vec::new();
        s.read_to_end(&mut raw)?;
        let text = String::from_utf8_lossy(&raw);
        let (head, body) = text.split_once("\r\n\r\n").ok_or_else(|| anyhow!("no HTTP reply"))?;
        if !head.starts_with("HTTP/1.1 200") {
            bail!("{}", head.lines().next().unwrap_or("bad reply"));
        }
        let start = body.find('{').ok_or_else(|| anyhow!("no JSON body"))?;
        let end = body.rfind('}').ok_or_else(|| anyhow!("no JSON body"))?;
        Ok(serde_json::from_str(&body[start..=end])?)
    }

    pub fn status(sock: &Path) -> Result<Value> {
        let v = get(sock, "/version")?;
        Ok(json!({
            "ok": true,
            "version": v["version"],
            "build": v["build"],
            "pid": v["pid"],
            "sessions": v["sessions"],
        }))
    }

    pub fn detach(sock: &Path, cwd: Option<&Path>) -> Result<()> {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        use std::os::unix::process::CommandExt;
        if let Ok(mut v) = status(sock) {
            v["started"] = json!(false);
            println!("{v}");
            return Ok(());
        }
        let dir = sock.parent().ok_or_else(|| anyhow!("socket path has no parent"))?;
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        let log_path = sock.with_extension("log");
        let log = std::fs::OpenOptions::new().create(true).write(true).truncate(true).mode(0o600).open(&log_path)?;
        let mut cmd = std::process::Command::new(std::env::current_exe()?);
        cmd.arg("--socket").arg(sock);
        if let Some(cwd) = cwd {
            cmd.arg("--cwd").arg(cwd);
        }
        cmd.stdin(std::process::Stdio::null()).stdout(log.try_clone()?).stderr(log);
        // ssh 세션이 끝나도 남는다 — 새 세션의 머리가 되어 그 세션의 끊김 신호를 받지 않는다.
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = cmd.spawn()?;
        for _ in 0..100 {
            if let Ok(mut v) = status(sock) {
                v["started"] = json!(true);
                println!("{v}");
                return Ok(());
            }
            if let Some(code) = child.try_wait()? {
                let tail = std::fs::read_to_string(&log_path).unwrap_or_default();
                bail!("server exited ({code}): {}", tail.lines().last().unwrap_or(""));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        bail!("server did not answer within 10 s — see {}", log_path.display())
    }

    pub fn stop(sock: &Path) -> Result<()> {
        let pid = get(sock, "/version")?["pid"].as_i64().filter(|p| *p > 1).ok_or_else(|| anyhow!("server reported no pid"))?;
        if unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) } != 0 {
            bail!("kill {pid}: {}", std::io::Error::last_os_error());
        }
        for _ in 0..50 {
            if UnixStream::connect(sock).is_err() {
                let _ = std::fs::remove_file(sock);
                println!("{}", json!({"ok": true, "stopped": pid}));
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        bail!("server {pid} still answers after SIGTERM")
    }
}

#[cfg(target_os = "linux")]
fn install_browser_default() -> std::io::Result<Option<tempfile::TempDir>> {
    if std::env::var_os("BROWSER").is_some() {
        return Ok(None);
    }
    let dir = tempfile::Builder::new().prefix("kasa-browser-").tempdir()?;
    let opener = dir.path().join("kasaterm-open");
    std::os::unix::fs::symlink(std::env::current_exe()?, &opener)?;
    std::env::set_var("BROWSER", opener);
    Ok(Some(dir))
}

#[cfg(target_os = "linux")]
fn open_url_in_viewer(url: &str, pane: Option<&str>) -> anyhow::Result<()> {
    let pane = pane.filter(|pane| kasa_pty::lookup_session(pane).is_some())
        .ok_or_else(|| anyhow::anyhow!("open_url requires a managed pane"))?;
    anyhow::ensure!(url.starts_with("https://") || url.starts_with("http://"), "HTTP(S) URL required");
    let message = serde_json::json!({"t":"open-url","url":url}).to_string();
    anyhow::ensure!(kasa_http::push_viewer_control(pane, &message) > 0, "no connected viewer");
    Ok(())
}
