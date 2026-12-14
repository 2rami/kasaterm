//! 실험(기본 꺼짐): 로컬 칸의 PTY 를 앱 밖 프로세스가 쥔다. 앱을 업데이트·재시작해도 셸과 그 안의
//! 프로그램이 산다. 쥐는 프로세스는 같은 실행 파일을 `--pty-holder <소켓>` 으로 띄운 것이고 PTY 와
//! 화면(스크롤백)만 가진다. 칸 배치·방·이름·협업은 계속 앱 혼자 쥔다 — 6월 데몬이 배치까지 쥐어 두 주인이
//! 다퉜던 길을 피한다. 앱은 원격 칸과 같은 `/term/ws` 로 붙되 원격 칸 명부에는 올리지 않는다.
//! 계약·측정·남은 위험은 docs/pty-holder.md.

#[cfg(unix)]
mod holder;

use std::sync::{Arc, Mutex, Weak};

/// 제어 소켓 규약의 판. 다르면 새 칸은 이 프로세스에 맡기지 않고 앱이 직접 쥔다.
const PROTO: u64 = 1;
#[cfg(unix)]
const ARG: &str = "--pty-holder";

/// 설정 `pty_holder`(기본 false). 리그는 `KASATERM_PTY_HOLDER=1|0` 으로 덮는다.
pub(crate) fn enabled() -> bool {
    if !cfg!(unix) {
        return false;
    }
    match std::env::var("KASATERM_PTY_HOLDER").ok().as_deref() {
        Some("1") => return true,
        Some("0") => return false,
        _ => {}
    }
    crate::socket::read_settings().get("pty_holder").and_then(serde_json::Value::as_bool) == Some(true)
}

/// 이 실행이 쥐는 프로세스로 불렸으면 끝까지 돌고 true. 로그·설정·셰임을 건드리기 전에 부른다.
#[cfg(unix)]
pub(crate) fn run_if_invoked(args: &[std::ffi::OsString]) -> bool {
    if args.first().map(|a| a.as_os_str()) != Some(std::ffi::OsStr::new(ARG)) {
        return false;
    }
    match args.get(1) {
        Some(sock) => holder::run(std::path::PathBuf::from(sock)),
        None => eprintln!("usage: kasaterm {ARG} <control socket>"),
    }
    true
}

/// 쥐는 프로세스는 세션 저장 폴더마다 하나다 — 붙은 칸은 그 폴더의 `session.json` 이 되살리므로.
/// 격리 리그는 저장 폴더가 달라 사용자 것과 섞이지 않는다.
fn holder_dir() -> Option<std::path::PathBuf> {
    crate::socket::session_file_path()?.parent().map(|d| d.to_path_buf())
}

fn control_path() -> Option<std::path::PathBuf> {
    holder_dir().map(|d| d.join("pty-holder.sock"))
}

/// 붙은 셸이 앱을 부르는 소켓의 고정 이름. 앱 소켓은 pid 로 이름이 바뀌어 다시 켠 뒤엔 옛 셸의
/// `KASATERM_SOCKET_PATH` 가 죽은 자리를 가리킨다 — 앱이 붙을 때마다 이 링크를 자기 소켓으로 돌린다.
fn app_alias_path() -> Option<std::path::PathBuf> {
    holder_dir().map(|d| d.join("pty-holder-app.sock"))
}

#[derive(Clone)]
struct HolderInfo {
    port: u16,
    key: String,
}

struct HeldEntry {
    holder_id: String,
    session: Weak<kasa_pty::PtySession>,
}

/// 앱 칸 번호 → 쥐는 쪽 세션. 세션 저장이 읽는다.
fn held() -> &'static Mutex<std::collections::HashMap<String, HeldEntry>> {
    static M: std::sync::OnceLock<Mutex<std::collections::HashMap<String, HeldEntry>>> = std::sync::OnceLock::new();
    M.get_or_init(Default::default)
}

/// 저장할 쥐는 쪽 세션 id — 그 칸이 지금도 같은 세션일 때만.
pub(crate) fn saved_id(pane: &str, session: &Arc<kasa_pty::PtySession>) -> Option<String> {
    let map = held().lock().unwrap();
    let entry = map.get(pane)?;
    entry.session.upgrade().filter(|s| Arc::ptr_eq(s, session)).map(|_| entry.holder_id.clone())
}

/// 같은 칸 번호로 셸을 갈아 끼울 때 옛 셸을 끝낸다. 직접 쥔 PTY 는 놓기만 해도 죽지만, 쥐는 쪽 셸은
/// 놓으면 떼기만 되어 그대로 산다.
pub(crate) fn end_replaced(pane: &str, old: &Arc<kasa_pty::PtySession>) {
    if saved_id(pane, old).is_some() {
        old.terminate_local();
    }
}

/// 앱이 직접 띄우던 자리를 대신한다. 실험이 꺼졌거나 쥐는 프로세스가 안 되면 예전처럼 직접 띄운다.
pub(crate) fn start_local(opts: kasa_pty::PtyOptions) -> anyhow::Result<Arc<kasa_pty::PtySession>> {
    if enabled() {
        match spawn_held(&opts) {
            Ok(session) => return Ok(session),
            Err(e) => eprintln!("[pty-holder] {} 직접 띄움으로 물러남: {e:#}", opts.pane_id),
        }
    }
    Ok(Arc::new(kasa_pty::PtySession::start(opts)?))
}

/// 재시작 복원 — 저장된 쥐는 쪽 세션이 살아 있으면 다시 붙는다. 없으면 None 이고 복원은 예전 길로 간다.
pub(crate) fn reattach(pane: &str, holder_id: &str, cols: u16, rows: u16) -> Option<Arc<kasa_pty::PtySession>> {
    let info = match control_path().map(|p| request(&p, "hello", serde_json::json!({}))) {
        Some(Ok(v)) if v["proto"].as_u64() == Some(PROTO) => HolderInfo {
            port: v["port"].as_u64()? as u16,
            key: v["key"].as_str()?.to_string(),
        },
        _ => return None,
    };
    let listed = request(&control_path()?, "list", serde_json::json!({})).ok()?;
    let row = listed.as_array()?.iter().find(|r| r["id"].as_str() == Some(holder_id))?;
    if row["alive"].as_bool() != Some(true) {
        return None;
    }
    point_app_alias();
    match attach(&info, pane, holder_id, cols, rows, held_process(row)) {
        Ok(session) => Some(session),
        Err(e) => {
            eprintln!("[pty-holder] {pane} 다시 붙기 실패: {e:#}");
            None
        }
    }
}

/// 다시 붙지 않을 세션을 끝낸다 — 복원이 다른 길을 고르면 쥐는 쪽 셸이 주인 없이 남는다.
pub(crate) fn discard(holder_id: &str) {
    if let Some(path) = control_path() {
        let _ = request(&path, "close", serde_json::json!({ "id": holder_id }));
    }
}

fn spawn_held(opts: &kasa_pty::PtyOptions) -> anyhow::Result<Arc<kasa_pty::PtySession>> {
    let info = ensure_holder()?;
    point_app_alias();
    let reply = request(
        &control_path().ok_or_else(|| anyhow::anyhow!("세션 폴더를 모른다"))?,
        "spawn",
        serde_json::json!({
            "shell": opts.shell,
            "cwd": opts.cwd,
            "cols": opts.cols,
            "rows": opts.rows,
            "env": shell_env(opts),
            "scrollback": opts.initial_scrollback,
        }),
    )?;
    let id = reply["id"].as_str().ok_or_else(|| anyhow::anyhow!("세션 id 가 없다"))?.to_string();
    attach(&info, &opts.pane_id, &id, opts.cols, opts.rows, held_process(&reply)).inspect_err(|_| discard(&id))
}

fn held_process(row: &serde_json::Value) -> kasa_remote::remote::Held {
    kasa_remote::remote::Held {
        shell: row["shell"].as_str().map(str::to_string),
        shell_pid: row["shell_pid"].as_u64().map(|p| p as u32),
        tty: row["tty"].as_str().map(str::to_string),
    }
}

fn attach(
    info: &HolderInfo,
    pane: &str,
    holder_id: &str,
    cols: u16,
    rows: u16,
    process: kasa_remote::remote::Held,
) -> anyhow::Result<Arc<kasa_pty::PtySession>> {
    let spec = kasa_remote::remote::RemoteSpec {
        base: format!("http://127.0.0.1:{}", info.port),
        pane: Some(holder_id.to_string()),
        cwd: None,
        token: Some(info.key.clone()),
        identity: Default::default(),
    };
    let remote = kasa_remote::remote::connect_held(spec, pane, cols, rows, process)?;
    held().lock().unwrap().insert(
        pane.to_string(),
        HeldEntry { holder_id: holder_id.to_string(), session: Arc::downgrade(&remote.session) },
    );
    Ok(remote.session)
}

/// 앱이 직접 띄웠을 때 셸이 받았을 환경을 그대로 만든다. `PtySession::start` 는 띄우는 **프로세스의**
/// 환경에서 PATH 앞 shim·ZDOTDIR·칸 번호를 정하는데, 쥐는 프로세스의 환경은 그를 띄운 옛 앱 것이라
/// 앱이 여기서 정해 넘긴다. TERM·TERM_PROGRAM 처럼 PTY 층이 스스로 정하는 이름은 넘기지 않는다.
fn shell_env(opts: &kasa_pty::PtyOptions) -> Vec<(String, String)> {
    const PTY_OWNED: &[&str] = &[
        "TERM", "TERM_PROGRAM", "TERM_PROGRAM_VERSION", "COLORTERM", "KASATERM_INLINE_IMAGE_SLOTS",
        "KASATERM_KITTY_IMAGES", "CLAUDE_CODE_FORCE_TERMINAL_IMAGES", "ITERM_SESSION_ID", "ITERM_PROFILE",
        "LC_TERMINAL", "LC_TERMINAL_VERSION", "WEZTERM_PANE", "WEZTERM_EXECUTABLE", "ALACRITTY_LOG",
        "ALACRITTY_WINDOW_ID",
    ];
    let mut env: Vec<(String, String)> = std::env::vars()
        .filter(|(k, _)| !PTY_OWNED.contains(&k.as_str()) && k != kasa_pty::RESUME_TOKEN_ENV)
        .collect();
    if let Ok(shim) = std::env::var("KASATERM_TMUX_SHIM_DIR") {
        let path = std::env::var("PATH").unwrap_or_default();
        env.push(("PATH".into(), format!("{shim}:{path}")));
        env.push(("ZDOTDIR".into(), shim));
    }
    env.push(("KASATERM_PANE_ID".into(), opts.pane_id.clone()));
    if let Some(alias) = app_alias_path() {
        let alias = alias.to_string_lossy().into_owned();
        env.push(("KASATERM_SOCKET_PATH".into(), alias.clone()));
        env.push(("CMUX_SOCKET_PATH".into(), alias));
    }
    env.extend(opts.env.iter().cloned());
    env
}

#[cfg(unix)]
fn point_app_alias() {
    let (Some(alias), Ok(target)) = (app_alias_path(), std::env::var("KASATERM_SOCKET_PATH")) else { return };
    if std::fs::read_link(&alias).is_ok_and(|now| now == std::path::Path::new(&target)) {
        return;
    }
    let staged = alias.with_extension(format!("sock.{}", std::process::id()));
    let _ = std::fs::remove_file(&staged);
    if std::os::unix::fs::symlink(&target, &staged).is_ok() && std::fs::rename(&staged, &alias).is_err() {
        let _ = std::fs::remove_file(&staged);
    }
}

#[cfg(not(unix))]
fn point_app_alias() {}

fn ensure_holder() -> anyhow::Result<HolderInfo> {
    let path = control_path().ok_or_else(|| anyhow::anyhow!("세션 폴더를 모른다"))?;
    let hello = |path: &std::path::Path| -> anyhow::Result<HolderInfo> {
        let v = request(path, "hello", serde_json::json!({}))?;
        anyhow::ensure!(v["proto"].as_u64() == Some(PROTO), "쥐는 프로세스 판이 다르다({})", v["proto"]);
        Ok(HolderInfo {
            port: v["port"].as_u64().ok_or_else(|| anyhow::anyhow!("포트가 없다"))? as u16,
            key: v["key"].as_str().ok_or_else(|| anyhow::anyhow!("열쇠가 없다"))?.to_string(),
        })
    };
    if let Ok(info) = hello(&path) {
        return Ok(info);
    }
    launch_holder(&path)?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match hello(&path) {
            Ok(info) => return Ok(info),
            Err(e) if std::time::Instant::now() > deadline => return Err(e.context("쥐는 프로세스가 5초 안에 안 떴다")),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(20)),
        }
    }
}

#[cfg(unix)]
fn launch_holder(control: &std::path::Path) -> anyhow::Result<()> {
    use std::os::unix::process::CommandExt;
    let exe = std::env::current_exe()?;
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(control.with_file_name("pty-holder.log"))?;
    let mut cmd = crate::proc::command(exe);
    cmd.arg(ARG)
        .arg(control)
        .stdin(std::process::Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    // 앱의 세션·프로세스 묶음에서 떼어야 앱이 끝날 때 함께 신호를 받지 않는다.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = cmd.spawn()?;
    // 쥐는 프로세스가 앱보다 먼저 끝나면 좀비가 남지 않게 거둔다.
    std::thread::Builder::new().name("pty-holder-reap".into()).spawn(move || {
        let _ = child.wait();
    })?;
    Ok(())
}

#[cfg(not(unix))]
fn launch_holder(_control: &std::path::Path) -> anyhow::Result<()> {
    anyhow::bail!("쥐는 프로세스는 아직 유닉스만 된다")
}

#[cfg(unix)]
fn request(path: &std::path::Path, method: &str, params: serde_json::Value) -> anyhow::Result<serde_json::Value> {
    use std::io::{BufRead, Write};
    let mut stream = std::os::unix::net::UnixStream::connect(path)?;
    stream.set_read_timeout(Some(std::time::Duration::from_secs(10)))?;
    let line = serde_json::json!({ "method": method, "params": params }).to_string();
    stream.write_all(line.as_bytes())?;
    stream.write_all(b"\n")?;
    let mut reply = String::new();
    std::io::BufReader::new(&stream).read_line(&mut reply)?;
    let v: serde_json::Value = serde_json::from_str(&reply)?;
    if v["ok"].as_bool() != Some(true) {
        anyhow::bail!("{}", v["error"].as_str().unwrap_or("쥐는 프로세스 오류"));
    }
    Ok(v["result"].clone())
}

#[cfg(not(unix))]
fn request(_path: &std::path::Path, _method: &str, _params: serde_json::Value) -> anyhow::Result<serde_json::Value> {
    anyhow::bail!("쥐는 프로세스는 아직 유닉스만 된다")
}
