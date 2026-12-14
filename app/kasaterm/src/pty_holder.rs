//! 실험(기본 꺼짐): 로컬 칸의 PTY 를 앱 밖 프로세스가 쥔다. 앱을 업데이트·재시작해도 셸과 그 안의
//! 프로그램이 산다. 쥐는 프로세스는 같은 실행 파일을 `--pty-holder <소켓>` 으로 띄운 것이고 PTY 와
//! 화면(스크롤백)만 가진다. 칸 배치·방·이름·협업은 계속 앱 혼자 쥔다 — 6월 데몬이 배치까지 쥐어 두 주인이
//! 다퉜던 길을 피한다. 앱은 원격 칸과 같은 `/term/ws` 로 붙되 원격 칸 명부에는 올리지 않는다.
//! 계약·측정·남은 위험은 docs/pty-holder.md.

#[cfg(unix)]
mod holder;

use std::sync::{Arc, Mutex, Weak};

/// 제어 소켓 규약의 판. 다르면 새 칸은 이 프로세스에 맡기지 않고 앱이 직접 쥔다(넘겨받기로 판을 맞추지 못할 때).
const PROTO: u64 = 1;
#[cfg(unix)]
const ARG: &str = "--pty-holder";
#[cfg(unix)]
const TAKE_OVER: &str = "--take-over";

/// 이 실행 파일의 판. 쥐는 프로세스와 다르면 PTY·VT 고침이 붙은 칸에 들어가지 않으므로 넘겨받기로 갈아탄다.
pub(crate) fn build_id() -> String {
    format!("{}+{}", env!("CARGO_PKG_VERSION"), env!("KASATERM_GIT_REV"))
}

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
    let take_over = args.get(2).is_some_and(|a| a.as_os_str() == std::ffi::OsStr::new(TAKE_OVER));
    match args.get(1) {
        Some(sock) => holder::run(std::path::PathBuf::from(sock), take_over),
        None => eprintln!("usage: kasaterm {ARG} <control socket> [{TAKE_OVER}]"),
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
    pid: u32,
    port: u16,
    key: String,
    proto: u64,
    build: String,
    /// 옛 판이 `export` 로 셸을 넘길 수 있는가.
    handoff: bool,
    /// 칸의 API 연결을 받는 중계 포트. 옛 판엔 없다 — 그러면 칸은 예전처럼 앱 프록시로 간다.
    api_port: Option<u16>,
}

impl HolderInfo {
    fn from_hello(v: &serde_json::Value) -> anyhow::Result<Self> {
        Ok(Self {
            pid: v["pid"].as_u64().ok_or_else(|| anyhow::anyhow!("pid 가 없다"))? as u32,
            port: v["port"].as_u64().ok_or_else(|| anyhow::anyhow!("포트가 없다"))? as u16,
            key: v["key"].as_str().ok_or_else(|| anyhow::anyhow!("열쇠가 없다"))?.to_string(),
            proto: v["proto"].as_u64().unwrap_or_default(),
            build: v["build"].as_str().unwrap_or_default().to_string(),
            handoff: v["handoff"].as_u64() == Some(1),
            api_port: v["api_port"].as_u64().and_then(|p| u16::try_from(p).ok()),
        })
    }
}

struct HeldEntry {
    holder_id: String,
    /// 붙을 때의 쥐는 프로세스. 칸이 끝났을 때 이 프로세스가 아직 그 자리에 있는지로 「셸이 끝남」과
    /// 「쥐는 프로세스가 죽음」을 가른다.
    holder_pid: u32,
    session: Weak<kasa_pty::PtySession>,
    /// 마지막 세션 저장이 이 칸에 실은 것 — 쥐는 프로세스가 죽은 뒤엔 셸·프로그램이 없어 다시 잴 수 없다.
    record: Option<serde_json::Value>,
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
    let info = current_holder(false).ok().filter(|info| info.proto == PROTO)?;
    let listed = request(&control_path()?, "list", serde_json::json!({})).ok()?;
    let row = listed.as_array()?.iter().find(|r| r["id"].as_str() == Some(holder_id))?;
    if row["alive"].as_bool() != Some(true) {
        return None;
    }
    point_app_alias();
    match attach(&info, pane, holder_id, cols, rows, held_process(row)) {
        Ok(session) => {
            // 앱이 꺼져 있던 동안 온 보고는 바이트로 다시 오지 않는다 — 쥐는 쪽이 받아 둔 것을 이어받는다.
            session.seed_resume_records(records_from_json(&row["resume"]));
            Some(session)
        }
        Err(e) => {
            eprintln!("[pty-holder] {pane} 다시 붙기 실패: {e:#}");
            None
        }
    }
}

/// 칸의 출력이 끝났을 때, 셸이 스스로 끝난 것이 아니라 그 칸을 쥔 프로세스가 죽은 것인가. 그 프로세스가 빠진
/// 자리를 제어 소켓으로 본다 — 죽은 프로세스는 소켓을 받지 못하고, 그 사이 새로 뜬 쥐는 프로세스는 pid 가 다르다.
/// pid 만 보면 아직 거두지 않은 좀비가 살아 있는 것처럼 보인다.
pub(crate) fn holder_lost(pane: &str, session: &Arc<kasa_pty::PtySession>) -> bool {
    let pid = {
        let map = held().lock().unwrap();
        match map.get(pane) {
            Some(entry) if entry.session.upgrade().is_some_and(|s| Arc::ptr_eq(&s, session)) => entry.holder_pid,
            _ => return false,
        }
    };
    let Some(path) = control_path() else { return true };
    match request_within(&path, "hello", serde_json::json!({}), std::time::Duration::from_secs(1)) {
        Ok(v) => v["pid"].as_u64() != Some(u64::from(pid)),
        Err(_) => true,
    }
}

/// 세션 저장이 칸 기록을 만들 때마다 붙은 칸 것만 남겨 둔다. 스크롤백은 되살릴 때 앱 쪽 사본에서 다시 뜬다.
pub(crate) fn note_record(pane: &str, record: &serde_json::Map<String, serde_json::Value>) {
    if !record.contains_key("held") {
        return;
    }
    if let Some(entry) = held().lock().unwrap().get_mut(pane) {
        let mut kept = record.clone();
        kept.remove("scrollback");
        entry.record = Some(serde_json::Value::Object(kept));
    }
}

/// 쥐는 프로세스가 죽어 그 칸을 다시 세울 때 쓸 마지막 기록을 꺼내고 칸을 명부에서 뺀다.
pub(crate) fn take_lost(pane: &str) -> Option<serde_json::Value> {
    held().lock().unwrap().remove(pane).and_then(|entry| entry.record)
}

/// 다시 붙지 않을 세션을 끝낸다 — 복원이 다른 길을 고르면 쥐는 쪽 셸이 주인 없이 남는다.
pub(crate) fn discard(holder_id: &str) {
    if let Some(path) = control_path() {
        let _ = request(&path, "close", serde_json::json!({ "id": holder_id }));
    }
}

fn spawn_held(opts: &kasa_pty::PtyOptions) -> anyhow::Result<Arc<kasa_pty::PtySession>> {
    let info = current_holder(true)?;
    anyhow::ensure!(info.proto == PROTO, "쥐는 프로세스 판이 다르다({})", info.proto);
    point_app_alias();
    let reply = request(
        &control_path().ok_or_else(|| anyhow::anyhow!("세션 폴더를 모른다"))?,
        "spawn",
        serde_json::json!({
            "shell": opts.shell,
            "cwd": opts.cwd,
            "cols": opts.cols,
            "rows": opts.rows,
            "env": shell_env(opts, info.api_port),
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
        resume_token: row["resume_token"].as_str().map(str::to_string),
    }
}

/// 제어 소켓·`export` 로 오가는 OSC 7577 기록.
fn records_json(records: &[kasa_pty::ResumeRecord]) -> serde_json::Value {
    records
        .iter()
        .map(|r| {
            serde_json::json!({
                "pid": r.pid, "started": r.started, "argv": r.argv, "cwd": r.cwd, "time": r.time, "depth": r.depth,
            })
        })
        .collect()
}

fn records_from_json(v: &serde_json::Value) -> Vec<kasa_pty::ResumeRecord> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            Some(kasa_pty::ResumeRecord {
                pid: r["pid"].as_u64()? as u32,
                started: r["started"].as_u64(),
                argv: serde_json::from_value(r["argv"].clone()).ok().filter(|a: &Vec<String>| !a.is_empty())?,
                cwd: r["cwd"].as_str().map(str::to_string),
                time: r["time"].as_u64()?,
                depth: r["depth"].as_u64()? as u32,
            })
        })
        .collect()
}

/// 제어 소켓의 `attach` 로 붙는다(holder.rs `attach`). 키는 넘겨받은 PTY fd 에 바로 쓰고, 출력은 쥐는 쪽 읽기
/// 스레드가 소켓에 쓴 것을 이 칸의 읽기 스레드가 바로 읽는다. 웹소켓 길은 키 하나·출력 한 조각마다 스레드를 여러 번
/// 건너고 프레임을 감싸, 쥐는 쪽 CPU 의 절반 가까이가 전달이었다. `attach` 를 모르는 옛 쥐는 프로세스면 None.
#[cfg(unix)]
fn attach_stream(
    pane: &str,
    holder_id: &str,
    cols: u16,
    rows: u16,
    process: &kasa_remote::remote::Held,
) -> anyhow::Result<Option<Arc<kasa_pty::PtySession>>> {
    let path = control_path().ok_or_else(|| anyhow::anyhow!("세션 폴더를 모른다"))?;
    attach_over(std::os::unix::net::UnixStream::connect(path)?, pane, holder_id, cols, rows, process)
}

#[cfg(unix)]
fn attach_over(
    stream: std::os::unix::net::UnixStream,
    pane: &str,
    holder_id: &str,
    cols: u16,
    rows: u16,
    process: &kasa_remote::remote::Held,
) -> anyhow::Result<Option<Arc<kasa_pty::PtySession>>> {
    use std::io::{Read, Write};
    stream.set_read_timeout(Some(std::time::Duration::from_secs(10)))?;
    let request = serde_json::json!({
        "method": "attach",
        "params": { "id": holder_id, "cols": cols, "rows": rows },
    });
    (&stream).write_all(format!("{request}\n").as_bytes())?;
    // 답 줄 바로 뒤에 fd 를 실은 한 바이트가 온다. 그 바이트를 보통 read 로 먼저 읽으면 fd 가 버려지므로 줄은
    // 한 바이트씩 읽는다.
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    while byte[0] != b'\n' {
        anyhow::ensure!((&stream).read(&mut byte)? == 1, "쥐는 프로세스가 답 없이 끊었다");
        line.push(byte[0]);
    }
    let reply: serde_json::Value = serde_json::from_slice(&line)?;
    if reply["ok"].as_bool() != Some(true) {
        let error = reply["error"].as_str().unwrap_or("쥐는 프로세스 오류");
        if error.starts_with("unknown method") {
            return Ok(None);
        }
        anyhow::bail!("{error}");
    }
    let input = holder::recv_fd(&stream)?;
    stream.set_read_timeout(None)?;
    stream_buffers(&stream);
    let size = |k: &str| reply["result"][k].as_u64().map(|n| n as u16);
    let (snap_cols, snap_rows) = (size("cols").unwrap_or(cols), size("rows").unwrap_or(rows));
    let control = Arc::new(Mutex::new(stream.try_clone()?));
    let send = move |frame: serde_json::Value| {
        let _ = control.lock().unwrap().write_all(format!("{frame}\n").as_bytes());
    };
    let on_close: Arc<dyn Fn() + Send + Sync> = {
        let send = send.clone();
        Arc::new(move || send(serde_json::json!({ "t": "close" })))
    };
    // 이 칸이 놓이면(앱이 다른 셸로 갈아 끼움·칸을 걷음) 연결을 닫아 읽기 스레드와 쥐는 쪽 구독을 함께 끝낸다.
    // 셸은 산다 — 끝내는 것은 `on_close` 뿐이다.
    let detach = Detach(stream.try_clone()?);
    let on_resize: Arc<dyn Fn(u16, u16) + Send + Sync> = Arc::new(move |cols, rows| {
        let _ = &detach;
        send(serde_json::json!({ "t": "resize", "cols": cols, "rows": rows }));
    });
    let session = kasa_pty::PtySession::start_held_stream(
        kasa_pty::PtyOptions {
            cols: snap_cols,
            rows: snap_rows,
            pane_id: pane.to_string(),
            shell: process.shell.clone(),
            ..Default::default()
        },
        Box::new(stream),
        Box::new(std::fs::File::from(input)),
        on_resize,
        kasa_pty::HeldProcess {
            shell_pid: process.shell_pid,
            tty: process.tty.clone(),
            on_close,
            resume_token: process.resume_token.clone(),
        },
    )?;
    Ok(Some(Arc::new(session)))
}

#[cfg(not(unix))]
fn attach_stream(
    _pane: &str,
    _holder_id: &str,
    _cols: u16,
    _rows: u16,
    _process: &kasa_remote::remote::Held,
) -> anyhow::Result<Option<Arc<kasa_pty::PtySession>>> {
    Ok(None)
}

#[cfg(unix)]
struct Detach(std::os::unix::net::UnixStream);

#[cfg(unix)]
impl Drop for Detach {
    fn drop(&mut self) {
        let _ = self.0.shutdown(std::net::Shutdown::Both);
    }
}

/// 화면 스트림의 소켓 버퍼. macOS 유닉스 소켓 기본(8KB)이면 출력이 몰릴 때 8KB 마다 양쪽이 번갈아 깨어난다 —
/// 직접 쥔 칸이 64KB 씩 읽는 것과 맞춘다. 막히면 셸이 기다리는 것은 그대로다.
#[cfg(unix)]
fn stream_buffers(stream: &std::os::unix::net::UnixStream) {
    use std::os::fd::AsRawFd;
    let size: libc::c_int = 512 * 1024;
    for option in [libc::SO_SNDBUF, libc::SO_RCVBUF] {
        unsafe {
            libc::setsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                option,
                &size as *const _ as *const libc::c_void,
                std::mem::size_of::<libc::c_int>() as libc::socklen_t,
            );
        }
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
    let session = match attach_stream(pane, holder_id, cols, rows, &process)? {
        Some(session) => session,
        None => kasa_remote::remote::connect_held(spec, pane, cols, rows, process)?.session,
    };
    held().lock().unwrap().insert(
        pane.to_string(),
        HeldEntry {
            holder_id: holder_id.to_string(),
            holder_pid: info.pid,
            session: Arc::downgrade(&session),
            record: None,
        },
    );
    Ok(session)
}

/// 앱이 직접 띄웠을 때 셸이 받았을 환경을 그대로 만든다. `PtySession::start` 는 띄우는 **프로세스의**
/// 환경에서 PATH 앞 shim·ZDOTDIR·칸 번호를 정하는데, 쥐는 프로세스의 환경은 그를 띄운 옛 앱 것이라
/// 앱이 여기서 정해 넘긴다. TERM·TERM_PROGRAM 처럼 PTY 층이 스스로 정하는 이름은 넘기지 않는다.
fn shell_env(opts: &kasa_pty::PtyOptions, api_port: Option<u16>) -> Vec<(String, String)> {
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
    if let Some(port) = api_port {
        held_api_base(&mut env, port);
    }
    env
}

/// 앱 프록시를 가리키던 칸의 API 주소(`http://127.0.0.1:<앱 포트>/p/<칸>`)를 쥐는 프로세스의 중계로 돌린다. 앱 포트는 앱을
/// 다시 켤 때마다 바뀔 수 있고 그 사이엔 아무도 받지 않는다 — 중계는 쥐는 프로세스와 함께 살아 진행 중인 턴이 끊기지
/// 않는다. 사람이 손수 준 다른 주소는 건드리지 않는다.
fn held_api_base(env: &mut [(String, String)], port: u16) {
    for (_, value) in env.iter_mut().filter(|(k, _)| k == "ANTHROPIC_BASE_URL") {
        let pane = value.strip_prefix("http://127.0.0.1:").and_then(|rest| rest.split_once("/p/")).map(|(_, pane)| pane.to_string());
        if let Some(pane) = pane {
            *value = format!("http://127.0.0.1:{port}/p/{pane}");
        }
    }
}

/// 쥐는 프로세스의 중계가 앱을 찾는 자리를 적는다 — 앱 HTTP 포트(8765 를 못 잡은 앱은 켤 때마다 다르다)와, 곁 기록
/// 요청이 이 앱의 쥐는 프로세스에서 왔다는 열쇠. 둘 다 세션 폴더의 0600 파일이다.
pub(crate) fn announce_app() {
    let (Some(dir), Ok(port)) = (holder_dir(), std::env::var("KASASPACE_MCP_PORT")) else { return };
    if !(enabled() || dir.join("pty-holder.sock").exists()) {
        return;
    }
    static SECRET: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let secret = SECRET.get_or_init(|| {
        let secret = uuid::Uuid::new_v4().simple().to_string();
        kasa_students::proxy::held::set_secret(&secret);
        secret
    });
    for (name, value) in [
        (kasa_students::proxy::held::SECRET_FILE, secret.as_str()),
        (kasa_students::proxy::held::APP_PORT_FILE, port.as_str()),
    ] {
        let path = dir.join(name);
        if std::fs::read_to_string(&path).is_ok_and(|now| now == value) {
            continue;
        }
        // 중계가 반쯤 쓴 파일을 읽지 않게 옆에 쓰고 이름을 바꿔 끼운다.
        let staged = path.with_extension(format!("{}.tmp", std::process::id()));
        if crate::socket::write_private_file(&staged, value.as_bytes()).is_ok() && std::fs::rename(&staged, &path).is_err() {
            let _ = std::fs::remove_file(&staged);
        }
    }
}

#[cfg(unix)]
fn point_app_alias() {
    announce_app();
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

/// 지금 이 세션 폴더의 쥐는 프로세스. 판이 다르고 옛 판이 넘길 줄 알면, 이 앱이 아직 아무 칸도 붙이지 않은 첫
/// 만남에 새 판으로 갈아탄다 — 붙은 칸이 있으면 그 연결이 끊겨 칸이 끝난 것으로 보인다. `launch` 면 없을 때 띄운다.
fn current_holder(launch: bool) -> anyhow::Result<HolderInfo> {
    static CHECKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let path = control_path().ok_or_else(|| anyhow::anyhow!("세션 폴더를 모른다"))?;
    let hello = |path: &std::path::Path| request(path, "hello", serde_json::json!({})).and_then(|v| HolderInfo::from_hello(&v));
    if let Ok(info) = hello(&path) {
        let first = !CHECKED.swap(true, std::sync::atomic::Ordering::AcqRel);
        if first && info.build != build_id() && info.handoff && attached_none() {
            match upgrade(&path, &info) {
                Ok(next) => {
                    eprintln!("[pty-holder] 판 갈아타기 {} → {} (pid {} → {})", info.build, next.build, info.pid, next.pid);
                    return Ok(next);
                }
                Err(e) => eprintln!("[pty-holder] 판 갈아타기 실패 — 옛 판을 그대로 쓴다: {e:#}"),
            }
        }
        return Ok(info);
    }
    anyhow::ensure!(launch, "쥐는 프로세스가 없다");
    CHECKED.store(true, std::sync::atomic::Ordering::Release);
    launch_holder(&path, false)?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match hello(&path) {
            Ok(info) => return Ok(info),
            Err(e) if std::time::Instant::now() > deadline => return Err(e.context("쥐는 프로세스가 5초 안에 안 떴다")),
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(20)),
        }
    }
}

fn attached_none() -> bool {
    held().lock().unwrap().values().all(|entry| entry.session.strong_count() == 0)
}

/// 이 실행 파일로 새 쥐는 프로세스를 띄워 옛 것의 셸을 fd 째 넘겨받게 한다. 새 것이 자리를 이으면 hello 의 pid 가
/// 바뀐다. 넘겨받기가 실패하면 새 것은 그냥 끝나고 옛 것이 셸을 도로 쥔다.
fn upgrade(path: &std::path::Path, old: &HolderInfo) -> anyhow::Result<HolderInfo> {
    let exited = launch_holder(path, true)?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        if let Ok(info) = request(path, "hello", serde_json::json!({})).and_then(|v| HolderInfo::from_hello(&v)) {
            if info.pid != old.pid {
                return Ok(info);
            }
        }
        anyhow::ensure!(exited.try_recv().is_err(), "새 쥐는 프로세스가 넘겨받지 못하고 끝났다");
        anyhow::ensure!(std::time::Instant::now() < deadline, "새 쥐는 프로세스가 30초 안에 자리를 잇지 못했다");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// 띄운 쥐는 프로세스가 끝나면 신호가 오는 받는 쪽을 돌려준다.
#[cfg(unix)]
fn launch_holder(control: &std::path::Path, take_over: bool) -> anyhow::Result<std::sync::mpsc::Receiver<()>> {
    use std::os::unix::process::CommandExt;
    let exe = std::env::current_exe()?;
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(control.with_file_name("pty-holder.log"))?;
    let mut cmd = crate::proc::command(exe);
    cmd.arg(ARG).arg(control);
    if take_over {
        cmd.arg(TAKE_OVER);
    }
    cmd.stdin(std::process::Stdio::null())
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
    let (tx, rx) = std::sync::mpsc::channel();
    // 쥐는 프로세스가 앱보다 먼저 끝나면 좀비가 남지 않게 거둔다.
    std::thread::Builder::new().name("pty-holder-reap".into()).spawn(move || {
        let _ = child.wait();
        let _ = tx.send(());
    })?;
    Ok(rx)
}

#[cfg(not(unix))]
fn launch_holder(_control: &std::path::Path, _take_over: bool) -> anyhow::Result<std::sync::mpsc::Receiver<()>> {
    anyhow::bail!("쥐는 프로세스는 아직 유닉스만 된다")
}

fn request(path: &std::path::Path, method: &str, params: serde_json::Value) -> anyhow::Result<serde_json::Value> {
    request_within(path, method, params, std::time::Duration::from_secs(10))
}

#[cfg(unix)]
fn request_within(
    path: &std::path::Path,
    method: &str,
    params: serde_json::Value,
    wait: std::time::Duration,
) -> anyhow::Result<serde_json::Value> {
    use std::io::{BufRead, Write};
    let mut stream = std::os::unix::net::UnixStream::connect(path)?;
    stream.set_read_timeout(Some(wait))?;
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
fn request_within(
    _path: &std::path::Path,
    _method: &str,
    _params: serde_json::Value,
    _wait: std::time::Duration,
) -> anyhow::Result<serde_json::Value> {
    anyhow::bail!("쥐는 프로세스는 아직 유닉스만 된다")
}

#[cfg(test)]
mod tests {
    #[test]
    fn held_panes_send_api_calls_to_the_holder_relay_and_keep_a_hand_set_base() {
        let mut env = vec![
            ("ANTHROPIC_BASE_URL".to_string(), "http://127.0.0.1:53874/p/12".to_string()),
            ("OTHER".to_string(), "http://127.0.0.1:53874/p/12".to_string()),
        ];
        super::held_api_base(&mut env, 61002);
        assert_eq!(env[0].1, "http://127.0.0.1:61002/p/12");
        assert_eq!(env[1].1, "http://127.0.0.1:53874/p/12", "다른 이름은 건드리지 않는다");
        let mut custom = vec![("ANTHROPIC_BASE_URL".to_string(), "https://proxy.example/v1".to_string())];
        super::held_api_base(&mut custom, 61002);
        assert_eq!(custom[0].1, "https://proxy.example/v1", "사람이 준 주소는 그대로");
    }
}
