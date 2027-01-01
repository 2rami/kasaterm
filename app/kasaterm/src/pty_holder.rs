//! 실험(기본 꺼짐): 로컬 칸의 PTY 를 앱 밖 프로세스가 쥔다. 앱을 업데이트·재시작해도 셸과 그 안의
//! 프로그램이 산다. 쥐는 프로세스는 같은 실행 파일을 `--pty-holder <소켓>` 으로 띄운 것이고 PTY 와
//! 화면(스크롤백)만 가진다. 칸 배치·방·이름·협업은 계속 앱 혼자 쥔다 — 6월 데몬이 배치까지 쥐어 두 주인이
//! 다퉜던 길을 피한다. 앱은 제어 통로의 `attach` 스트림으로 붙되 원격 칸 명부에는 올리지 않는다.
//! 계약·측정·남은 위험은 docs/pty-holder.md(Windows 는 그 문서의 「Windows」 절).

mod conn;
mod holder;
#[cfg(windows)]
mod pipe;

use std::sync::{Arc, Mutex, Weak};

/// 제어 소켓 규약의 버전. 다르면 새 칸은 이 프로세스에 맡기지 않고 앱이 직접 쥔다(넘겨받기로 버전을 맞추지 못할 때).
const PROTO: u64 = 1;
const ARG: &str = kasa_socket::app_restart::HOLDER_ARG;
const TAKE_OVER: &str = "--take-over";

/// 이 실행 파일의 버전. 쥐는 프로세스와 다르면 PTY·VT 고침이 붙은 칸에 들어가지 않으므로 넘겨받기로 갈아탄다.
pub(crate) fn build_id() -> String {
    format!("{}+{}", env!("CARGO_PKG_VERSION"), env!("KASATERM_GIT_REV"))
}

/// 로컬 칸은 늘 쥐는 프로세스에 맡긴다. `KASATERM_PTY_HOLDER=1|0` 으로 덮는다.
/// 검증 실행과 단위 시험은 기본으로 끈다 — 리그를 거둬도 쥐는 프로세스와 셸은 남으므로, 켜 두면 띄울 때마다 앱 밖
/// 프로세스가 쌓인다. 쥐는 길을 보는 리그는 `=1` 로 켜고 그 PID 를 직접 거둔다(`docs/verify-app.md`).
pub(crate) fn enabled() -> bool {
    if !cfg!(any(unix, windows)) || cfg!(test) {
        return false;
    }
    match std::env::var("KASATERM_PTY_HOLDER").ok().as_deref() {
        Some("1") => true,
        Some("0") => false,
        _ => !crate::verification_run(),
    }
}

/// 이 실행이 쥐는 프로세스로 불렸으면 끝까지 돌고 true. 로그·설정·셰임을 건드리기 전에 부른다.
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
#[cfg(unix)]
fn app_alias_path() -> Option<std::path::PathBuf> {
    holder_dir().map(|d| d.join("pty-holder-app.sock"))
}

/// 붙은 셸이 받는 고정 이름인가(`app_alias_path`).
pub(crate) fn is_app_alias(path: &str) -> bool {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    if cfg!(windows) { name.starts_with("kasaterm-held-") } else { name == "pty-holder-app.sock" }
}

/// Windows 는 링크 대신 앱이 이 이름의 파이프를 하나 더 연다(`serve_app_alias`). 앱 소켓은 경로의 마지막 조각이 파이프
/// 이름이라 세션 폴더의 해시를 넣는다. 열지 못했으면 None — 셸은 앱 소켓을 그대로 받는다. 없는 이름을 주면 CLI 가
/// 다른 앱에 붙는다.
#[cfg(windows)]
fn app_alias_path() -> Option<std::path::PathBuf> {
    ALIAS_SERVED.get().cloned()
}

#[cfg(windows)]
static ALIAS_SERVED: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// 앱 소켓 서버를 고정 이름으로 하나 더 띄운다(Windows). 다시 켠 앱이 같은 이름을 열므로 옛 셸의 `kasaterm-cli`·훅이
/// 새 앱에 닿는다. 실험이 꺼져 있으면 열지 않는다.
#[cfg(windows)]
pub(crate) fn serve_app_alias(backend: Arc<dyn kasa_socket::Backend>, http_port: Option<u16>) {
    if !enabled() {
        return;
    }
    let Some(dir) = holder_dir() else { return };
    let alias = dir.join(format!("kasaterm-held-{}.sock", conn::dir_key(&dir)));
    match kasa_socket::Server::bind(&alias) {
        Ok(server) => {
            if let Some(port) = http_port {
                let _ = std::fs::write(crate::spawn_env::mcp_port_file_for(&alias.to_string_lossy()), port.to_string());
            }
            let _ = server.spawn(backend);
            let _ = ALIAS_SERVED.set(alias);
        }
        Err(e) => eprintln!("[pty-holder] 앱 별칭 {} 를 못 열었다 — 붙은 셸은 이 앱 소켓을 받는다: {e:#}", alias.display()),
    }
}

#[derive(Clone)]
struct HolderInfo {
    pid: u32,
    port: u16,
    key: String,
    proto: u64,
    build: String,
    /// 이전 버전이 `export` 로 셸을 넘길 수 있는가(유닉스).
    handoff: bool,
    /// 이전 버전이 물러나 새 칸을 새 버전에 맡길 수 있는가(Windows — 의사 콘솔은 다른 프로세스로 못 옮긴다).
    generations: bool,
    /// 칸의 API 연결을 받는 중계 포트. 이전 버전엔 없다 — 그러면 칸은 예전처럼 앱 프록시로 간다.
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
            generations: v["generations"].as_u64() == Some(1),
            api_port: v["api_port"].as_u64().and_then(|p| u16::try_from(p).ok()),
        })
    }
}

struct HeldEntry {
    holder_id: String,
    /// 붙을 때의 쥐는 프로세스. 칸이 끝났을 때 이 프로세스가 아직 그 자리에 있는지로 「셸이 끝남」과
    /// 「쥐는 프로세스가 죽음」을 가른다.
    holder_pid: u32,
    /// 물러난 이전 버전에 남은 셸이면 그 버전의 개인 파이프(Windows). 칸이 끝났을 때 그 버전이 아직 있는지 거기서 묻는다.
    via: Option<std::path::PathBuf>,
    session: Weak<kasa_pty::PtySession>,
    /// 마지막 세션 저장이 이 칸에 실은 것 — 쥐는 프로세스가 죽은 뒤엔 셸·프로그램이 없어 다시 잴 수 없다.
    record: Option<serde_json::Value>,
}

/// 앱 칸 번호 → 쥐는 쪽 세션. 세션 저장이 읽는다.
fn held() -> &'static Mutex<std::collections::HashMap<String, HeldEntry>> {
    static M: std::sync::OnceLock<Mutex<std::collections::HashMap<String, HeldEntry>>> = std::sync::OnceLock::new();
    M.get_or_init(Default::default)
}

impl crate::App {
    /// 이 칸의 셸이 앱을 꺼도 사는가 — 앱 밖 프로세스가 지금 그 셸을 쥐고 있다.
    pub(crate) fn outlives_app(&self, pane: &str) -> bool {
        self.pty.get(pane).is_some_and(|session| saved_id(pane, session).is_some())
    }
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

pub(crate) enum Reattach {
    Attached(Arc<kasa_pty::PtySession>),
    /// 그 셸은 이제 없거나 이 버전이 붙을 수 없다 — 대화 기록으로 새로 되살려도 된다.
    Gone,
    /// 셸이 살아 있을 수 있는데 지금 못 붙었다. 끝내거나 같은 대화를 또 열면 하던 일을 잃는다.
    Unreachable(anyhow::Error),
}

/// 재시작 복원 — 저장된 쥐는 쪽 세션이 살아 있으면 다시 붙는다.
pub(crate) fn reattach(pane: &str, holder_id: &str, cols: u16, rows: u16) -> Reattach {
    let Some(path) = control_path() else { return Reattach::Gone };
    let info = match current_holder(false) {
        Ok(info) if info.proto == PROTO => info,
        Ok(_) => return Reattach::Gone,
        Err(e) if nobody_listens(&e) => return Reattach::Gone,
        Err(e) => return Reattach::Unreachable(e),
    };
    let listed = match request(&path, "list", serde_json::json!({})) {
        Ok(listed) => listed,
        Err(e) => return Reattach::Unreachable(e),
    };
    let row = listed.as_array().into_iter().flatten().find(|r| r["id"].as_str() == Some(holder_id) && r["alive"].as_bool() == Some(true));
    let Some(row) = row else { return Reattach::Gone };
    point_app_alias();
    let elder = row["via"].as_str().map(|via| (std::path::PathBuf::from(via), row["holder_pid"].as_u64().unwrap_or_default() as u32));
    match attach(&info, elder, pane, holder_id, cols, rows, held_process(row)) {
        Ok(session) => {
            // 앱이 꺼져 있던 동안 온 보고는 바이트로 다시 오지 않는다 — 쥐는 쪽이 받아 둔 것을 이어받는다.
            session.seed_resume_records(records_from_json(&row["resume"]));
            Reattach::Attached(session)
        }
        Err(e) => Reattach::Unreachable(e),
    }
}

/// 제어 통로를 받는 프로세스가 아예 없다. 열린 파일 한도·응답 지연 같은 이쪽 사정은 여기 들지 않는다.
fn nobody_listens(error: &anyhow::Error) -> bool {
    use std::io::ErrorKind;
    error
        .chain()
        .filter_map(|cause| cause.downcast_ref::<std::io::Error>())
        .any(|io| matches!(io.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused))
}

/// 칸의 출력이 끝났을 때, 셸이 스스로 끝난 것이 아니라 그 칸을 쥔 프로세스가 죽은 것인가. 그 프로세스가 빠진
/// 자리를 제어 소켓으로 본다 — 죽은 프로세스는 소켓을 받지 못하고, 그 사이 새로 뜬 쥐는 프로세스는 pid 가 다르다.
/// pid 만 보면 아직 거두지 않은 좀비가 살아 있는 것처럼 보인다.
pub(crate) fn holder_lost(pane: &str, session: &Arc<kasa_pty::PtySession>) -> bool {
    let (pid, via) = {
        let map = held().lock().unwrap();
        match map.get(pane) {
            Some(entry) if entry.session.upgrade().is_some_and(|s| Arc::ptr_eq(&s, session)) => (entry.holder_pid, entry.via.clone()),
            _ => return false,
        }
    };
    let Some(path) = via.or_else(control_path) else { return true };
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

/// 못 붙은 채 남은 기록을 사용자가 지울 때 그 셸도 끝낸다. 다른 칸이 이미 그 셸에 붙어 있으면 그대로 둔다.
pub(crate) fn discard_unattached(record: &serde_json::Value) {
    let Some(id) = record.get("held").and_then(|v| v.as_str()) else { return };
    let attached = held().lock().unwrap().values().any(|entry| entry.holder_id == id && entry.session.strong_count() > 0);
    if !attached {
        discard(id);
    }
}

/// 다시 붙지 않을 세션을 끝낸다 — 복원이 다른 길을 고르면 쥐는 쪽 셸이 주인 없이 남는다.
pub(crate) fn discard(holder_id: &str) {
    if let Some(path) = control_path() {
        let _ = request(&path, "close", serde_json::json!({ "id": holder_id }));
    }
}

fn spawn_held(opts: &kasa_pty::PtyOptions) -> anyhow::Result<Arc<kasa_pty::PtySession>> {
    let info = current_holder(true)?;
    anyhow::ensure!(info.proto == PROTO, "쥐는 프로세스 버전이 다르다({})", info.proto);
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
    attach(&info, None, &opts.pane_id, &id, opts.cols, opts.rows, held_process(&reply)).inspect_err(|_| discard(&id))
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

/// 제어 통로의 `attach` 로 붙는다(holder.rs `attach`). 키는 넘겨받은 PTY 입력 길(유닉스 master fd·Windows ConPTY 입력
/// 파이프)에 바로 쓰고, 출력은 쥐는 쪽 읽기 스레드가 통로에 쓴 것을 이 칸의 읽기 스레드가 바로 읽는다. 웹소켓 길은 키
/// 하나·출력 한 조각마다 스레드를 여러 번 건너고 프레임을 감싸, 쥐는 쪽 CPU 의 절반 가까이가 전달이었다. `attach` 를
/// 모르는 옛 쥐는 프로세스면 None.
fn attach_stream(
    endpoint: &std::path::Path,
    pane: &str,
    holder_id: &str,
    cols: u16,
    rows: u16,
    process: &kasa_remote::remote::Held,
) -> anyhow::Result<Option<Arc<kasa_pty::PtySession>>> {
    attach_over(conn::Stream::connect(endpoint)?, pane, holder_id, cols, rows, process)
}

fn attach_over(
    stream: conn::Stream,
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
    // 답 줄 바로 뒤에 fd 를 실은 한 바이트(유닉스)나 화면 바이트가 온다. 버퍼로 읽으면 그 바이트를 삼키므로 줄은 한
    // 바이트씩 읽는다.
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
    let input = take_input(&stream, &reply["result"])?;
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

/// 답 줄 뒤에 따라온 master fd.
#[cfg(unix)]
fn take_input(stream: &conn::Stream, _result: &serde_json::Value) -> anyhow::Result<std::os::fd::OwnedFd> {
    holder::recv_fd(stream)
}

/// 쥐는 프로세스의 ConPTY 입력 파이프를 이 프로세스로 복제한다. 통로는 이미 이 사용자 소유로 확인했고, 답의 pid 도
/// 이 사용자의 프로세스여야 한다 — 남의 프로세스에서 핸들을 가져오지 않게.
#[cfg(windows)]
fn take_input(_stream: &conn::Stream, result: &serde_json::Value) -> anyhow::Result<std::os::windows::io::OwnedHandle> {
    let pid = result["pid"].as_u64().ok_or_else(|| anyhow::anyhow!("입력 파이프의 pid 가 없다"))? as u32;
    let value = result["input"].as_u64().ok_or_else(|| anyhow::anyhow!("입력 파이프가 없다"))? as usize;
    anyhow::ensure!(pipe::same_user(pid)?, "입력 파이프를 준 프로세스({pid})가 이 사용자가 아니다");
    Ok(pipe::take_handle(pid, value)?)
}

struct Detach(conn::Stream);

impl Drop for Detach {
    fn drop(&mut self) {
        let _ = self.0.shutdown(std::net::Shutdown::Both);
    }
}

/// 화면 스트림의 소켓 버퍼. macOS 유닉스 소켓 기본(8KB)이면 출력이 몰릴 때 8KB 마다 양쪽이 번갈아 깨어난다 —
/// 직접 쥔 칸이 64KB 씩 읽는 것과 맞춘다. 막히면 셸이 기다리는 것은 그대로다. Windows 파이프는 만들 때 정한다.
#[cfg(unix)]
fn stream_buffers(stream: &conn::Stream) {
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

#[cfg(windows)]
fn stream_buffers(_stream: &conn::Stream) {}

/// `elder` 는 물러난 이전 버전에 남은 셸일 때 그 버전의 개인 파이프와 pid 다(Windows) — 거기 바로 붙는다.
fn attach(
    info: &HolderInfo,
    elder: Option<(std::path::PathBuf, u32)>,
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
    let endpoint = match &elder {
        Some((via, _)) => via.clone(),
        None => control_path().ok_or_else(|| anyhow::anyhow!("세션 폴더를 모른다"))?,
    };
    let session = match attach_stream(&endpoint, pane, holder_id, cols, rows, &process)? {
        Some(session) => session,
        None => kasa_remote::remote::connect_held(spec, pane, cols, rows, process)?.session,
    };
    held().lock().unwrap().insert(
        pane.to_string(),
        HeldEntry {
            holder_id: holder_id.to_string(),
            holder_pid: elder.as_ref().map_or(info.pid, |(_, pid)| *pid),
            via: elder.map(|(via, _)| via),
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
        let sep = if cfg!(windows) { ';' } else { ':' };
        env.push(("PATH".into(), format!("{shim}{sep}{path}")));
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
    let mut files = vec![
        (dir.join(kasa_students::proxy::held::SECRET_FILE), secret.as_str()),
        (dir.join(kasa_students::proxy::held::APP_PORT_FILE), port.as_str()),
    ];
    // 붙은 셸의 훅·실행 도우미는 앱 소켓 옆 `.mcp_port` 로 포트를 찾는다. 그 셸의 소켓은 별칭이라 별칭 옆에도 적는다 —
    // 없으면 셸이 뜰 때 받은 옛 포트로 물러나, 다른 포트로 다시 켜진 앱에 못 닿는다.
    if let Some(alias) = app_alias_path() {
        files.push((crate::spawn_env::mcp_port_file_for(&alias.to_string_lossy()), port.as_str()));
    }
    for (path, value) in files {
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
fn point_app_alias() {
    announce_app();
}

/// 지금 이 세션 폴더의 쥐는 프로세스. 버전이 다르고 이전 버전이 넘길 줄 알면, 이 앱이 아직 아무 칸도 붙이지 않은 첫
/// 만남에 새 버전으로 갈아탄다 — 붙은 칸이 있으면 그 연결이 끊겨 칸이 끝난 것으로 보인다. `launch` 면 없을 때 띄운다.
/// 셸을 쥔 이전 버전만 홀로 남았으면 `launch` 가 아니어도 띄운다 — 새로 뜬 것이 그 셸을 목록에 올려야 다시 붙는다.
fn current_holder(launch: bool) -> anyhow::Result<HolderInfo> {
    static CHECKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let path = control_path().ok_or_else(|| anyhow::anyhow!("세션 폴더를 모른다"))?;
    let hello = |path: &std::path::Path| request(path, "hello", serde_json::json!({})).and_then(|v| HolderInfo::from_hello(&v));
    let error = match hello(&path) {
        Ok(info) => {
            let first = !CHECKED.swap(true, std::sync::atomic::Ordering::AcqRel);
            if first && info.build != build_id() && (info.handoff || info.generations) && attached_count() == 0 {
                match upgrade(&path, &info) {
                    Ok(next) => {
                        eprintln!("[pty-holder] 버전 전환 {} → {} (pid {} → {})", info.build, next.build, info.pid, next.pid);
                        return Ok(next);
                    }
                    Err(e) => eprintln!("[pty-holder] 버전 전환 실패 — 이전 버전을 그대로 쓴다: {e:#}"),
                }
            }
            return Ok(info);
        }
        Err(e) => e,
    };
    if !launch && !(nobody_listens(&error) && conn::left_behind(&path)) {
        return Err(error);
    }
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

/// 앱 밖 프로세스가 쥐어 앱을 꺼도 도는 셸 가운데 이 앱에 붙어 있는 수.
pub(crate) fn attached_count() -> usize {
    held().lock().unwrap().values().filter(|entry| entry.session.strong_count() > 0).count()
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

/// Windows: 판별로 복사한 실행 파일(`<세션 폴더>\holder\<버전>\`)로, 창 없이, 새 프로세스 그룹으로, 앱의 job 에서
/// 빠져나와 띄운다. 설치본 `kasaterm.exe` 로 돌면 MSI·업데이트 도우미가 그 파일을 못 바꾸고 도는 앱으로 센다.
#[cfg(windows)]
fn launch_holder(control: &std::path::Path, take_over: bool) -> anyhow::Result<std::sync::mpsc::Receiver<()>> {
    let dir = control.parent().ok_or_else(|| anyhow::anyhow!("세션 폴더를 모른다"))?;
    let exe = holder_bin::prepare(dir, &std::env::current_exe()?)?;
    let mut child = spawn_holder(&exe, control, take_over)?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new().name("pty-holder-reap".into()).spawn(move || {
        let _ = child.wait();
        let _ = tx.send(());
    })?;
    Ok(rx)
}

#[cfg(windows)]
fn spawn_holder(exe: &std::path::Path, control: &std::path::Path, take_over: bool) -> anyhow::Result<std::process::Child> {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    let breakaway = match job::breakaway()? {
        job::Breakaway::NotNeeded | job::Breakaway::Stay => 0,
        job::Breakaway::Allowed => CREATE_BREAKAWAY_FROM_JOB,
    };
    let log = std::fs::OpenOptions::new().create(true).append(true).open(control.with_file_name("pty-holder.log"))?;
    // `proc::command` 가 창 숨김을 걸고, 아래 `creation_flags` 는 그 값을 덮으므로 숨김을 다시 싣는다.
    let mut cmd = crate::proc::command(exe);
    cmd.arg(ARG).arg(control);
    if take_over {
        cmd.arg(TAKE_OVER);
    }
    cmd.stdin(std::process::Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .creation_flags(CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW | breakaway);
    Ok(cmd.spawn()?)
}

#[cfg(windows)]
mod job {
    use windows_sys::Win32::System::JobObjects::{
        IsProcessInJob, JobObjectExtendedLimitInformation, QueryInformationJobObject,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    pub(super) enum Breakaway {
        /// job 밖이거나 저절로 빠진다.
        NotNeeded,
        /// `CREATE_BREAKAWAY_FROM_JOB` 로 빠져나온다.
        Allowed,
        /// 빠져나올 수 없다 — job 안에 띄운다.
        Stay,
    }

    /// 앱이 job 안에서 돌면 쥐는 프로세스가 그 job 의 수명에 묶이지 않게 빠져나온다. 빠져나오기를 막는 job 이면 그
    /// 안에 띄운다 — `KILL_ON_JOB_CLOSE` 는 앱이 꺼질 때가 아니라 job 을 만든 쪽(앱을 띄운 터미널·러너)이 job 을 닫을 때
    /// 안의 프로세스를 끝내므로, 앱 재시작·업데이트는 그대로 견딘다. 그 job 이 닫히면 앱도 함께 꺼지므로 직접 쥔 칸보다
    /// 나빠지지 않는다.
    pub(super) fn breakaway() -> anyhow::Result<Breakaway> {
        let mut in_job = 0;
        if unsafe { IsProcessInJob(GetCurrentProcess(), std::ptr::null_mut(), &mut in_job) } == 0 || in_job == 0 {
            return Ok(Breakaway::NotNeeded);
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        let ok = unsafe {
            QueryInformationJobObject(
                std::ptr::null_mut(),
                JobObjectExtendedLimitInformation,
                (&mut info as *mut JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                std::ptr::null_mut(),
            )
        };
        anyhow::ensure!(ok != 0, "앱의 job 을 읽지 못했다: {}", std::io::Error::last_os_error());
        let flags = info.BasicLimitInformation.LimitFlags;
        let decided = decide(flags);
        if matches!(decided, Breakaway::Stay) && flags & JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE != 0 {
            eprintln!("[pty-holder] 앱의 job 이 빠져나오기를 막는다 — 쥐는 프로세스는 그 job 을 연 쪽이 닫힐 때까지만 산다");
        }
        Ok(decided)
    }

    pub(super) fn decide(flags: u32) -> Breakaway {
        if flags & JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK != 0 {
            Breakaway::NotNeeded
        } else if flags & JOB_OBJECT_LIMIT_BREAKAWAY_OK != 0 {
            Breakaway::Allowed
        } else {
            Breakaway::Stay
        }
    }
}

/// 쥐는 프로세스가 돌 실행 파일. 설치본을 그대로 쓰면 그 파일이 잠겨 MSI 가 못 바꾸고, 업데이트 도우미는 같은 경로의
/// 프로세스를 「아직 도는 앱」으로 세어 상한까지 기다린다. 그래서 버전마다 세션 폴더 아래로 복사해 그것으로 띄운다 —
/// 동봉 ConPTY(`conpty\`)도 함께. 이전 버전 폴더는 그 버전 쥐는 프로세스가 끝난 뒤(실행 파일이 안 잠긴 뒤) 지운다.
#[cfg(windows)]
mod holder_bin {
    pub(super) fn base(session_dir: &std::path::Path) -> std::path::PathBuf {
        session_dir.join("holder")
    }

    /// 폴더 이름에 쓸 버전 — 경로에 못 쓰는 글자는 바꾼다.
    pub(super) fn folder(build: &str) -> String {
        build.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+') { c } else { '_' }).collect()
    }

    fn same(a: &std::path::Path, b: &std::path::Path) -> bool {
        let (Ok(a), Ok(b)) = (std::fs::metadata(a), std::fs::metadata(b)) else { return false };
        a.len() == b.len() && a.modified().ok() == b.modified().ok()
    }

    /// 버전 폴더를 채우고 그 안의 실행 파일 경로를 돌려준다. 같은 버전이 이미 돌면(잠김) 그대로 쓴다.
    pub(super) fn prepare(session_dir: &std::path::Path, src: &std::path::Path) -> anyhow::Result<std::path::PathBuf> {
        let src = src.to_path_buf();
        let src_dir = src.parent().ok_or_else(|| anyhow::anyhow!("실행 파일 폴더를 모른다"))?;
        let name = src.file_name().ok_or_else(|| anyhow::anyhow!("실행 파일 이름을 모른다"))?;
        let base = base(session_dir);
        let mut dir = base.join(folder(&super::build_id()));
        if dir.join(name).is_file() && !same(&src, &dir.join(name)) && !remove_unlocked(&dir) {
            // 같은 버전 이름의 다른 빌드(개발판)가 돌고 있다 — 그 폴더는 두고 이 실행만의 폴더로.
            dir = base.join(format!("{}-{}", folder(&super::build_id()), std::process::id()));
        }
        let exe = dir.join(name);
        if !(exe.is_file() && same(&src, &exe)) {
            let staged = base.join(format!(".staging-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&staged);
            std::fs::create_dir_all(staged.join("conpty"))?;
            copy_keeping_time(&src, &staged.join(name))?;
            for file in ["conpty.dll", "OpenConsole.exe", "LICENSE.txt"] {
                let from = src_dir.join("conpty").join(file);
                if from.is_file() {
                    copy_keeping_time(&from, &staged.join("conpty").join(file))?;
                }
            }
            if let Err(e) = std::fs::rename(&staged, &dir) {
                let _ = std::fs::remove_dir_all(&staged);
                // 다른 앱(같은 세션 폴더)이 한발 먼저 채웠으면 그것을 쓴다.
                anyhow::ensure!(exe.is_file() && same(&src, &exe), "{} 를 채우지 못했다: {e}", dir.display());
            }
        }
        prune(&base, &dir);
        Ok(exe)
    }

    fn copy_keeping_time(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
        std::fs::copy(from, to)?;
        if let Ok(modified) = std::fs::metadata(from).and_then(|m| m.modified()) {
            let _ = std::fs::File::options().write(true).open(to).and_then(|f| f.set_modified(modified));
        }
        Ok(())
    }

    /// 지금 버전이 아닌 폴더를 지운다. 복사 중인 폴더(`.staging-…`)는 건드리지 않는다.
    fn prune(base: &std::path::Path, keep: &std::path::Path) {
        let Ok(entries) = std::fs::read_dir(base) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path == keep || !path.is_dir() || entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            remove_unlocked(&path);
        }
    }

    /// 실행 파일(쥐는 프로세스·OpenConsole)부터 지워 보고, 하나라도 잠겨 있으면(그 버전이 아직 셸을 쥐고 있다) 폴더를
    /// 통째로 둔다 — 반쯤 지우면 그 버전이 다음 셸을 띄울 OpenConsole 이 없어진다.
    pub(super) fn remove_unlocked(dir: &std::path::Path) -> bool {
        let exes: Vec<_> = walk(dir).into_iter().filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe"))).collect();
        exes.iter().all(|exe| std::fs::remove_file(exe).is_ok()) && std::fs::remove_dir_all(dir).is_ok()
    }

    fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
        let mut out = Vec::new();
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                out.extend(walk(&path));
            } else {
                out.push(path);
            }
        }
        out
    }
}

fn request(path: &std::path::Path, method: &str, params: serde_json::Value) -> anyhow::Result<serde_json::Value> {
    request_within(path, method, params, std::time::Duration::from_secs(10))
}

fn request_within(
    path: &std::path::Path,
    method: &str,
    params: serde_json::Value,
    wait: std::time::Duration,
) -> anyhow::Result<serde_json::Value> {
    use std::io::{BufRead, Write};
    let mut stream = conn::Stream::connect(path)?;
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

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    #[test]
    fn only_a_missing_holder_counts_as_nobody_listening() {
        let dir = std::env::temp_dir().join(format!("kasa-hold-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("h.sock");
        let hello = || super::request(&path, "hello", serde_json::json!({})).unwrap_err();
        assert!(super::nobody_listens(&hello()), "소켓 파일이 없다");
        let listener = std::os::unix::net::UnixListener::bind(&path).unwrap();
        let server = std::thread::spawn(move || drop(listener.accept().unwrap()));
        assert!(!super::nobody_listens(&hello()), "받는 쪽이 있는데 답을 못 들은 것은 셸이 없다는 뜻이 아니다");
        server.join().unwrap();
        assert!(super::nobody_listens(&hello()), "죽은 프로세스가 남긴 소켓");
        let starved = anyhow::Error::from(std::io::Error::from_raw_os_error(libc::EMFILE)).context("붙기");
        assert!(!super::nobody_listens(&starved), "열린 파일 한도는 이쪽 사정이다");
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(&dir).unwrap();
    }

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
