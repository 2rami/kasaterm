//! 쥐는 프로세스 본체. 제어는 0600 유닉스 소켓(한 줄 JSON), 화면은 루프백 `/term/ws` 다. 칸을 띄울 때
//! 환경을 받으므로 제어 소켓은 같은 사용자만 열 수 있어야 한다. 셸이 하나도 없이 1분이 지나면 끝난다.

use std::io::{BufRead, BufReader, Write};
use std::sync::Arc;

/// 셸이 하나도 없을 때 이만큼 기다렸다 끝난다. 앱 재시작 사이(수 초)보다 넉넉해야 한다.
const IDLE_EXIT: std::time::Duration = std::time::Duration::from_secs(60);

struct NoClipboard;

/// OSC 52 쓰기는 붙은 앱의 파서 사본이 같은 바이트로 처리한다. 여기서도 쓰면 앱이 없는 동안 남의
/// 클립보드를 덮고, 격리 리그에선 사람 클립보드를 덮는다. 읽기 요청은 빈 글로 답한다.
impl kasa_pty::ClipboardSink for NoClipboard {
    fn load(&self) -> String {
        String::new()
    }
    fn store(&self, _text: &str) {}
}

/// `/term/ws` 만 받는 백엔드. 칸 배치는 앱이 쥐므로 여기엔 없다.
struct HolderBackend;

impl kasa_socket::backend::Backend for HolderBackend {
    fn list_workspaces(&self) -> anyhow::Result<Vec<kasa_socket::backend::WorkspaceInfo>> {
        Ok(Vec::new())
    }
    fn current_workspace(&self) -> anyhow::Result<Option<kasa_socket::backend::WorkspaceInfo>> {
        Ok(None)
    }
    fn list_surfaces(&self) -> anyhow::Result<Vec<kasa_socket::backend::SurfaceInfo>> {
        Ok(Vec::new())
    }
    fn focus_surface(&self, _: &str) -> anyhow::Result<()> {
        anyhow::bail!("pty holder has no layout")
    }
    fn split_surface(
        &self,
        _: kasa_socket::SplitDirection,
        _: bool,
        _: Option<&str>,
    ) -> anyhow::Result<kasa_socket::backend::SurfaceInfo> {
        anyhow::bail!("pty holder has no layout")
    }
    fn send_text(&self, _: Option<&str>, _: &str) -> anyhow::Result<()> {
        anyhow::bail!("pty holder takes input over /term/ws")
    }
    fn send_key(&self, _: Option<&str>, _: &str) -> anyhow::Result<()> {
        anyhow::bail!("pty holder takes input over /term/ws")
    }
}

/// 앱이 띄운 실행이 물려준 환경 가운데 여기서 쓰는 것만 남긴다. 칸 셸의 환경은 앱이 칸마다 넘긴다 —
/// 남겨 두면 그것을 넘기지 않은 이름이 옛 앱 값으로 셸에 샌다. 스레드를 띄우기 전이라 지워도 안전하다.
fn scrub_env() {
    const KEEP: &[&str] = &["HOME", "USER", "LOGNAME", "SHELL", "PATH", "TMPDIR", "LANG", "KASATERM_SESSION_FILE"];
    let drop: Vec<String> = std::env::vars_os()
        .filter_map(|(k, _)| k.into_string().ok())
        .filter(|k| !KEEP.contains(&k.as_str()) && !k.starts_with("LC_"))
        .collect();
    for k in drop {
        std::env::remove_var(k);
    }
}

pub(super) fn run(control: std::path::PathBuf) {
    scrub_env();
    if std::os::unix::net::UnixStream::connect(&control).is_ok() {
        eprintln!("[pty-holder] {} 에 이미 떠 있다", control.display());
        return;
    }
    let _ = std::fs::remove_file(&control);
    let listener = match std::os::unix::net::UnixListener::bind(&control) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("[pty-holder] {} 를 못 열었다: {e}", control.display());
            return;
        }
    };
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&control, std::fs::Permissions::from_mode(0o600));
    }
    let last_login_dir = control.parent().map(|d| d.to_path_buf());
    kasa_pty::set_host_policy(kasa_pty::HostPolicy {
        term_program: Some(("kasaterm".into(), env!("CARGO_PKG_VERSION").into())),
        last_login_dir,
        clipboard: Some(Arc::new(NoClipboard)),
    });
    let key = uuid::Uuid::new_v4().simple().to_string();
    let port = match kasa_http::spawn_term_ws_server(Arc::new(HolderBackend), key.clone()) {
        Ok(port) => port,
        Err(e) => {
            eprintln!("[pty-holder] /term/ws 를 못 열었다: {e}");
            let _ = std::fs::remove_file(&control);
            return;
        }
    };
    let _ = std::fs::write(control.with_file_name("pty-holder.pid"), std::process::id().to_string());
    eprintln!("[pty-holder] pid {} proto {} port {port}", std::process::id(), super::PROTO);
    let idle_control = control.clone();
    std::thread::Builder::new()
        .name("pty-holder-idle".into())
        .spawn(move || {
            let mut empty_since: Option<std::time::Instant> = Some(std::time::Instant::now());
            loop {
                std::thread::sleep(std::time::Duration::from_secs(2));
                if kasa_pty::kept_sessions().is_empty() {
                    let since = *empty_since.get_or_insert_with(std::time::Instant::now);
                    if since.elapsed() >= IDLE_EXIT {
                        eprintln!("[pty-holder] 셸이 없어 끝낸다");
                        let _ = std::fs::remove_file(&idle_control);
                        std::process::exit(0);
                    }
                } else {
                    empty_since = None;
                }
            }
        })
        .ok();
    let hello = serde_json::json!({
        "proto": super::PROTO,
        "pid": std::process::id(),
        "port": port,
        "key": key,
        "version": env!("CARGO_PKG_VERSION"),
    });
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let hello = hello.clone();
        let _ = std::thread::Builder::new()
            .name("pty-holder-ctl".into())
            .spawn(move || serve(stream, &hello));
    }
}

fn serve(stream: std::os::unix::net::UnixStream, hello: &serde_json::Value) {
    let Ok(mut out) = stream.try_clone() else { return };
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { return };
        let reply = match serde_json::from_str::<serde_json::Value>(&line) {
            Ok(req) => match handle(req["method"].as_str().unwrap_or_default(), &req["params"], hello) {
                Ok(result) => serde_json::json!({ "ok": true, "result": result }),
                Err(e) => serde_json::json!({ "ok": false, "error": format!("{e:#}") }),
            },
            Err(e) => serde_json::json!({ "ok": false, "error": format!("bad request: {e}") }),
        };
        if writeln!(out, "{reply}").is_err() {
            return;
        }
    }
}

fn handle(method: &str, params: &serde_json::Value, hello: &serde_json::Value) -> anyhow::Result<serde_json::Value> {
    match method {
        "hello" => Ok(hello.clone()),
        "spawn" => {
            let id = format!("held-{}", uuid::Uuid::new_v4());
            let text = |k: &str| params[k].as_str().map(str::to_string);
            let env = params["env"]
                .as_array()
                .map(|pairs| {
                    pairs
                        .iter()
                        .filter_map(|p| Some((p.get(0)?.as_str()?.to_string(), p.get(1)?.as_str()?.to_string())))
                        .collect()
                })
                .unwrap_or_default();
            let scrollback = params["scrollback"]
                .as_array()
                .map(|lines| lines.iter().filter_map(|l| l.as_str().map(str::to_string)).collect())
                .unwrap_or_default();
            let session = Arc::new(kasa_pty::PtySession::start(kasa_pty::PtyOptions {
                shell: text("shell"),
                cwd: text("cwd"),
                cols: params["cols"].as_u64().unwrap_or(80).clamp(2, u16::MAX as u64) as u16,
                rows: params["rows"].as_u64().unwrap_or(24).clamp(1, u16::MAX as u64) as u16,
                env,
                pane_id: id.clone(),
                initial_scrollback: scrollback,
            })?);
            kasa_pty::register_session(&id, &session);
            kasa_pty::keep_session(&id, session.clone());
            Ok(serde_json::json!({
                "id": id, "shell": session.shell_program(), "shell_pid": session.shell_pid(), "tty": session.tty(),
            }))
        }
        "list" => Ok(kasa_pty::kept_sessions()
            .into_iter()
            .filter_map(|id| {
                let session = kasa_pty::lookup_session(&id)?;
                Some(serde_json::json!({
                    "id": id,
                    "shell": session.shell_program(),
                    "shell_pid": session.shell_pid(),
                    "tty": session.tty(),
                    "alive": !session.output_closed(),
                    "size": session.size(),
                }))
            })
            .collect()),
        "close" => {
            let id = params["id"].as_str().unwrap_or_default();
            let session = kasa_pty::lookup_session(id);
            kasa_pty::release_session(id);
            if let Some(session) = session {
                session.terminate_local();
            }
            Ok(serde_json::json!({}))
        }
        other => anyhow::bail!("unknown method {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while std::time::Instant::now() < deadline {
            if f() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("{what}");
    }

    #[test]
    fn attached_pane_types_into_the_held_shell_and_only_a_close_ends_it() {
        let key = uuid::Uuid::new_v4().simple().to_string();
        let port = kasa_http::spawn_term_ws_server(Arc::new(HolderBackend), key.clone()).unwrap();
        let hello = serde_json::json!({});
        let spawn = |pane: &str| {
            let reply = handle(
                "spawn",
                &serde_json::json!({
                    "shell": "/bin/sh", "cols": 60, "rows": 10,
                    "env": [["KASATERM_PANE_ID", pane], ["PS1", "$ "]],
                }),
                &hello,
            )
            .unwrap();
            reply["id"].as_str().unwrap().to_string()
        };
        let attach = |pane: &str, id: &str, key: &str| {
            kasa_remote::remote::connect_held(
                kasa_remote::remote::RemoteSpec {
                    base: format!("http://127.0.0.1:{port}"),
                    pane: Some(id.to_string()),
                    cwd: None,
                    token: Some(key.to_string()),
                    identity: Default::default(),
                },
                pane,
                60,
                10,
                kasa_remote::remote::Held { shell: Some("/bin/sh".into()), shell_pid: None, tty: None },
            )
        };
        let status = |query: &str| {
            use std::io::Read;
            let mut c = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(c, "GET /term/ws?{query} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").unwrap();
            let mut head = String::new();
            let _ = c.take(64).read_to_string(&mut head);
            head
        };
        assert!(status("own=1").contains(" 403 "), "열쇠가 없으면 빈 pane 으로 셸을 띄울 수 없다");
        assert!(status("own=1&t=wrong").contains(" 403 "), "열쇠가 틀리면 막는다");

        let id = spawn("%91");
        let pane = attach("%91", &id, &key).unwrap().session;
        assert_eq!(pane.shell_program(), Some("/bin/sh"), "저장본이 셸 종류를 남긴다");
        pane.send_bytes(b"echo pane=$KASATERM_PANE_ID\r").unwrap();
        wait_for("붙은 칸에 셸 출력이 와야 한다", || pane.visible_text(10).contains("pane=%91"));
        assert!(!kasa_remote::remote::is_remote_pane("%91"), "원격 칸 명부에 오르지 않는다");

        drop(pane);
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(kasa_pty::kept_sessions().contains(&id), "앱이 떨어져도 셸은 산다");
        let again = attach("%91", &id, &key).unwrap().session;
        wait_for("다시 붙으면 쥐는 쪽 화면을 받는다", || again.visible_text(10).contains("pane=%91"));

        again.terminate_local();
        wait_for("닫으면 쥐는 쪽 셸이 끝난다", || !kasa_pty::kept_sessions().contains(&id));
    }
}
