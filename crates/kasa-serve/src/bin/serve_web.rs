//! `kasa-serve-web` — the standalone webview backend.
//!
//! kasaterm serves the workspace-ui webview + daemon-session endpoints off 8765
//! through `spawn_http_server`; when the terminal exits, the webview loses its
//! backend. This bin runs the SAME http server against a headless
//! `StandaloneBackend`, so the webview keeps showing `claude agents`
//! background sessions and their transcripts with no terminal running.
//!
//!   kasa-serve-web [--cwd <dir>] [--port <n>]   (default port 8766)
//!
//! workspace-ui's BASE falls back to this port when 8765 (kasaterm) is down.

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
    let mut cwd: Option<PathBuf> = None;
    let mut port: u16 = DEFAULT_PORT;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--cwd" => cwd = it.next().map(PathBuf::from),
            "--port" => {
                if let Some(p) = it.next().and_then(|s| s.parse().ok()) {
                    port = p;
                }
            }
            "-h" | "--help" => {
                eprintln!("usage: kasa-serve-web [--cwd <dir>] [--port <n>]");
                return Ok(());
            }
            _ => {}
        }
    }

    let root = cwd
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    // 웹 셸도 본판 칸과 같은 이름·「Last login」 파일을 쓴다.
    kasa_pty::set_host_policy(kasa_pty::HostPolicy {
        term_program: Some(("kasaterm".into(), env!("CARGO_PKG_VERSION").into())),
        last_login_dir: kasa_socket::home_dir().map(|h| h.join(".config").join("kasaterm")),
        clipboard: None,
    });
    let backend = StandaloneBackend::new(root.clone());
    #[cfg(target_os = "linux")]
    let (_browser_shim, backend) = {
        std::env::set_var("KASASPACE_MCP_PORT", port.to_string());
        let shim = install_browser_default().unwrap_or_else(|error| {
            eprintln!("kasa-serve-web: browser shim unavailable: {error}");
            None
        });
        (shim, backend.with_url_opener(open_url_in_viewer))
    };
    let backend = Arc::new(backend);
    // Scheduler OFF: firing/consuming ~/.config/kasaterm/schedule.json is kasaterm's
    // job — a headless run bails on delivery yet would still persist items as consumed.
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
