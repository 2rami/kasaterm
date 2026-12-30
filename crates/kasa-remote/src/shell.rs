//! 카사셸 — 다른 기기에서 명령 하나 돌리기. 설계와 틀은 `docs/kasa-shell.md`.
//!
//! 받는 쪽: 앱 HTTP 서버의 `/shell/run` 웹소켓이 셸 하나를 띄워 표준입력·출력·오류를 갈래째 잇고 종료 코드를 돌려준다. 칸을
//! 만들지 않는다. 문은 `/net/tcp` 와 같다(`origin_guard_mw` + 손님·교차 출처 거절) — 이 문을 지나는 상대는 이미 칸을 열어
//! 타자를 칠 수 있어 새 권한이 생기지 않는다. 대신 화면에 안 보이므로 누가 무엇을 돌렸는지 적는다(`log`).
//! 보내는 쪽: CLI 가 앱에 길을 청하면(`shell.open`) 앱이 `127.0.0.1` 에 한 번 쓰는 문을 열고 상대 `/shell/run` 과 잇는다 —
//! 기기로 가는 길(카사넷·터널)과 그 열쇠는 앱만 안다.
//!
//! 틀: 첫 말은 텍스트 JSON([`Start`]), 그 뒤는 바이너리 = 종류 한 바이트 + 내용. CLI 와 앱 사이는 TCP 라 앞에 길이 네 바이트가
//! 더 붙는다(`kasa_socket::shell_wire`).

pub mod log;

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{anyhow, bail, Context as _, Result};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::{IntoResponse, Response};
use bytes::Bytes;
use futures_util::{SinkExt, StreamExt};
use kasa_socket::shell_wire::{kind, Start, What, MAX_FRAME};
use serde_json::{json, Value};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message as WsMessage;

const MAX_RUNNING: usize = 32;
const START_TIMEOUT: Duration = Duration::from_secs(10);
const DIAL_TIMEOUT: Duration = Duration::from_secs(10);
/// 관문은 조용한 웹소켓을 100초쯤에 끊는다.
const PING_EVERY: Duration = Duration::from_secs(30);
/// 명령은 끝났는데 뒤에 남긴 일(`nohup … &`)이 출력을 쥐고 있으면 이만큼만 더 듣는다 — ssh 는 여기서 멎었다.
const DRAIN: Duration = Duration::from_millis(400);
const CHUNK: usize = 32 * 1024;

static RUNNING: AtomicUsize = AtomicUsize::new(0);

struct Slot;

impl Slot {
    fn take() -> Option<Self> {
        RUNNING.fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| (n < MAX_RUNNING).then_some(n + 1)).ok().map(|_| Self)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        RUNNING.fetch_sub(1, Ordering::AcqRel);
    }
}

// ── 받는 쪽 ──────────────────────────────────────────────────────────────────

/// `GET /shell/run` — 원격 토큰은 `origin_guard_mw` 가 이미 봤다.
pub async fn run_handler(req: axum::extract::Request) -> Response {
    if let Some(denied) = kasa_device::access::guest_denied(&req) {
        return denied;
    }
    if !kasa_device::access::ws_origin_ok(req.headers()) {
        return (axum::http::StatusCode::FORBIDDEN, "cross-origin websocket refused").into_response();
    }
    let Some(slot) = Slot::take() else {
        return (axum::http::StatusCode::TOO_MANY_REQUESTS, "too many commands are running").into_response();
    };
    use axum::extract::FromRequestParts as _;
    let (mut parts, _body) = req.into_parts();
    match WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
        Ok(ws) => ws.max_message_size(MAX_FRAME + 1).on_upgrade(move |socket| async move {
            let _slot = slot;
            serve(socket).await;
        }),
        Err(e) => e.into_response(),
    }
}

/// `GET /shell/log?limit=N` — 이 기기에서 다른 기기가 돌린 것, 최근 것부터.
pub async fn log_handler(req: axum::extract::Request) -> Response {
    if let Some(denied) = kasa_device::access::guest_denied(&req) {
        return denied;
    }
    let limit = req.uri().query().unwrap_or("").split('&').find_map(|kv| kv.strip_prefix("limit=")?.parse().ok()).unwrap_or(50usize);
    axum::Json(json!({ "runs": log::recent(limit.min(500)) })).into_response()
}

fn frame(kind: u8, body: &[u8]) -> Message {
    let mut out = Vec::with_capacity(body.len() + 1);
    out.push(kind);
    out.extend_from_slice(body);
    Message::Binary(out.into())
}

async fn serve(mut socket: WebSocket) {
    let start = match tokio::time::timeout(START_TIMEOUT, socket.next()).await {
        Ok(Some(Ok(Message::Text(text)))) => serde_json::from_str::<Start>(&text).map_err(|e| anyhow!("시작 말을 못 읽었어요: {e}")),
        _ => Err(anyhow!("시작 말이 안 왔어요")),
    };
    let outcome = match start {
        Ok(start) => run(&mut socket, start).await,
        Err(error) => Err(error),
    };
    let last = match outcome {
        Ok(done) => frame(kind::EXIT, done.to_string().as_bytes()),
        Err(error) => frame(kind::ERROR, format!("{error:#}").as_bytes()),
    };
    let _ = socket.send(last).await;
    let _ = socket.close().await;
}

/// 받는 폴더 풀기는 옆 자리에 다 푼 뒤 이름을 바꾼다 — 끊겨도 반쯤 온 폴더가 제 이름으로 남지 않게.
struct Unpack {
    staging: PathBuf,
    dest: PathBuf,
    names: Vec<String>,
    merge: bool,
}

impl Unpack {
    fn open(dest: &str, names: &[String], merge: bool) -> Result<Self> {
        let dest = from_home(dest)?;
        for name in names {
            anyhow::ensure!(!name.is_empty() && name != ".." && name != "." && !name.contains(['/', '\\']), "이름이 이상해요: {name}");
            let held = dest.join(name);
            anyhow::ensure!(merge || !held.is_dir(), "{} 폴더가 이미 있어요. 덮어서 합치려면 --merge 를 붙이세요", held.display());
        }
        let staging = if merge { dest.clone() } else { dest.join(format!(".kasa-받는중-{}", uuid::Uuid::new_v4().simple())) };
        std::fs::create_dir_all(&staging).with_context(|| format!("{} 폴더를 못 만들었어요", staging.display()))?;
        Ok(Self { staging, dest, names: names.to_vec(), merge })
    }

    fn settle(&self) -> Result<()> {
        if self.merge {
            return Ok(());
        }
        for entry in std::fs::read_dir(&self.staging)? {
            let entry = entry?;
            let to = self.dest.join(entry.file_name());
            std::fs::rename(entry.path(), &to).with_context(|| format!("{} 에 못 놓았어요", to.display()))?;
        }
        Ok(())
    }
}

impl Drop for Unpack {
    fn drop(&mut self) {
        if !self.merge {
            let _ = std::fs::remove_dir_all(&self.staging);
        }
    }
}

async fn run(socket: &mut WebSocket, start: Start) -> Result<Value> {
    match &start.what {
        What::Line(_) | What::Words(_) => run_command(socket, start).await,
        What::Unpack { dest, names, merge } => {
            let place = Unpack::open(dest, names, *merge)?;
            let entry = log::Run::begin(&start, &place.dest);
            let done = take_folder(socket, place).await;
            entry.end(Some(i32::from(done.is_err())));
            done
        }
        What::Pack { paths } => {
            anyhow::ensure!(!paths.is_empty(), "가져올 것이 없어요");
            let paths = paths.iter().map(|path| {
                let path = from_home(path)?;
                anyhow::ensure!(path.symlink_metadata().is_ok(), "{} 이(가) 없어요", path.display());
                Ok(path)
            }).collect::<Result<Vec<_>>>()?;
            let entry = log::Run::begin(&start, &from_home("~")?);
            let done = give_folder(socket, paths).await;
            entry.end(Some(i32::from(done.is_err())));
            done
        }
    }
}

/// 웹소켓으로 오는 조각을 푸는 일꾼이 읽는 꼴로. 끝을 못 듣고 줄이 끊기면 오류다 — 반쯤 온 묶음을 다 온 것으로 읽지 않게.
struct Arriving {
    rx: std::sync::mpsc::Receiver<Option<Bytes>>,
    held: Bytes,
    ended: bool,
}

impl std::io::Read for Arriving {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        while self.held.is_empty() && !self.ended {
            match self.rx.recv() {
                Ok(Some(bytes)) => self.held = bytes,
                Ok(None) => self.ended = true,
                Err(_) => return Err(std::io::Error::other("도중에 끊겼어요")),
            }
        }
        let n = buf.len().min(self.held.len());
        buf[..n].copy_from_slice(&self.held.split_to(n));
        Ok(n)
    }
}

async fn take_folder(socket: &mut WebSocket, place: Unpack) -> Result<Value> {
    let (tx, rx) = std::sync::mpsc::sync_channel(16);
    let mut work = tokio::task::spawn_blocking(move || {
        let mut from = Arriving { rx, held: Bytes::new(), ended: false };
        kasa_socket::folder_tar::unpack(&mut from, &place.staging, &place.names)?;
        // 풀기는 끝 표시에서 멈춘다. 보낸 쪽이 끝까지 묶었다는 말까지 들어야 제 이름을 준다.
        std::io::copy(&mut from, &mut std::io::sink())?;
        place.settle()?;
        Ok::<_, anyhow::Error>(place.dest.to_string_lossy().into_owned())
    });
    let mut tx = Some(tx);
    loop {
        tokio::select! {
            done = &mut work => return Ok(json!({ "code": 0, "path": done?? })),
            said = socket.next(), if tx.is_some() => {
                let piece = match said {
                    Some(Ok(Message::Binary(b))) if b.first() == Some(&kind::STDIN) => Some(b.slice(1..)),
                    Some(Ok(Message::Binary(b))) if b.first() == Some(&kind::EOF) => None,
                    Some(Ok(Message::Close(_)) | Err(_)) | None => { tx = None; continue; }
                    Some(Ok(_)) => continue,
                };
                let last = piece.is_none();
                let sender = tx.take().expect("guarded");
                // 디스크가 느리면 여기서 기다려 보내는 쪽도 늦춘다.
                let sender = tokio::task::spawn_blocking(move || sender.send(piece).is_ok().then_some(sender)).await?;
                tx = sender.filter(|_| !last);
            }
        }
    }
}

struct Leaving(tokio::sync::mpsc::Sender<Bytes>);

impl std::io::Write for Leaving {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.blocking_send(Bytes::copy_from_slice(buf)).map_err(|_| std::io::Error::other("도중에 끊겼어요"))?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

async fn give_folder(socket: &mut WebSocket, paths: Vec<PathBuf>) -> Result<Value> {
    let (tx, mut rx) = tokio::sync::mpsc::channel(16);
    let work = tokio::task::spawn_blocking(move || {
        kasa_socket::folder_tar::pack(&paths, std::io::BufWriter::with_capacity(CHUNK, Leaving(tx)))
    });
    while let Some(bytes) = rx.recv().await {
        socket.send(frame(kind::STDOUT, &bytes)).await.map_err(|_| anyhow!("부른 쪽이 끊겨서 멈췄어요"))?;
    }
    work.await??;
    Ok(json!({ "code": 0 }))
}

async fn run_command(socket: &mut WebSocket, start: Start) -> Result<Value> {
    let mut command = match &start.what {
        What::Line(line) => {
            anyhow::ensure!(!line.trim().is_empty(), "돌릴 명령이 비었어요");
            shell(line)
        }
        What::Words(words) => shell(&quoted(words)),
        _ => bail!("명령이 아니에요"),
    };
    let cwd = match &start.cwd {
        Some(dir) => {
            let dir = from_home(dir)?;
            anyhow::ensure!(dir.is_dir(), "{} 폴더가 없어요", dir.display());
            dir
        }
        None => from_home("~")?,
    };
    command.current_dir(&cwd).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    let entry = log::Run::begin(&start, &cwd);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            entry.end(None);
            return Err(anyhow!(error).context("명령을 못 띄웠어요"));
        }
    };
    let pid = child.id();
    let mut stdin = child.stdin.take();
    let (tx, mut out) = tokio::sync::mpsc::channel::<(u8, Bytes)>(16);
    tokio::spawn(read_into(child.stdout.take(), kind::STDOUT, tx.clone()));
    tokio::spawn(read_into(child.stderr.take(), kind::STDERR, tx));

    let mut ping = tokio::time::interval(PING_EVERY);
    let mut status = None;
    let mut open = true;
    // 끝났어도 남은 출력은 다 보낸다. 받는 쪽이 끊기면 명령도 함께 끝낸다 — 볼 사람 없는 일이 남지 않게.
    let code = loop {
        let drain = tokio::time::sleep(DRAIN);
        tokio::select! {
            piece = out.recv(), if open => match piece {
                Some((which, bytes)) => if socket.send(frame(which, &bytes)).await.is_err() { stop(pid, &mut child).await; break None; },
                None => open = false,
            },
            _ = drain, if status.is_some() && open => open = false,
            done = child.wait(), if status.is_none() => status = Some(done?),
            _ = ping.tick() => if socket.send(Message::Ping(Bytes::new())).await.is_err() { stop(pid, &mut child).await; break None; },
            said = socket.next() => match said {
                Some(Ok(Message::Binary(b))) => match b.first() {
                    Some(&kind::STDIN) => if let Some(pipe) = stdin.as_mut() {
                        // 명령이 입력을 안 읽고 끝나면 파이프가 닫힌다 — 그것은 실패가 아니다.
                        if pipe.write_all(&b[1..]).await.is_err() { stdin = None; }
                    },
                    Some(&kind::EOF) => stdin = None,
                    _ => {}
                },
                Some(Ok(Message::Close(_)) | Err(_)) | None => { stop(pid, &mut child).await; break None; }
                Some(Ok(_)) => {}
            },
        }
        if let (Some(done), false) = (&status, open) {
            break Some(exit_code(done));
        }
    };
    entry.end(code);
    code.map(|code| json!({ "code": code })).context("부른 쪽이 끊겨서 멈췄어요")
}

async fn read_into(pipe: Option<impl AsyncRead + Unpin>, which: u8, tx: tokio::sync::mpsc::Sender<(u8, Bytes)>) {
    let Some(mut pipe) = pipe else { return };
    let mut buf = vec![0u8; CHUNK];
    while let Ok(n) = pipe.read(&mut buf).await {
        if n == 0 || tx.send((which, Bytes::copy_from_slice(&buf[..n]))).await.is_err() {
            return;
        }
    }
}

#[cfg(unix)]
fn exit_code(status: &std::process::ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt as _;
    status.code().or_else(|| status.signal().map(|s| 128 + s)).unwrap_or(1)
}

#[cfg(not(unix))]
fn exit_code(status: &std::process::ExitStatus) -> i32 {
    status.code().unwrap_or(1)
}

/// 셸이 띄운 것까지 함께 끝낸다. 말로 끝낼 틈을 주고, 안 들으면 바로 끝낸다.
async fn stop(pid: Option<u32>, child: &mut tokio::process::Child) {
    #[cfg(unix)]
    if let Some(pid) = pid {
        let tell = |signal| unsafe {
            // SAFETY: `process_group(0)` 으로 띄워 이 pid 가 그 무리의 번호다. 무리에 남은 것이 있는 동안 번호는 재사용되지 않는다.
            libc::kill(-(pid as i32), signal)
        };
        tell(libc::SIGTERM);
        let _ = tokio::time::timeout(Duration::from_secs(3), child.wait()).await;
        // 신호가 닿는 순간 막 갈라져 나오던 자식은 그것을 놓친다 — 셸이 끝난 뒤에도 남은 것이 있으면 마저 끝낸다.
        for _ in 0..5 {
            if tell(0) != 0 { break; }
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
        tell(libc::SIGKILL);
    }
    #[cfg(windows)]
    if let Some(pid) = pid {
        let _ = kasa_socket::process::no_window_command("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]).output();
    }
    let _ = child.kill().await;
}

/// 부른 쪽 낱말을 이 기기 셸이 다시 쪼개거나 펼치지 않게 감싼다. 기록에도 이 줄이 남는다.
fn quoted(words: &[String]) -> String {
    #[cfg(unix)]
    let kind = kasa_socket::shell_line::ShellKind::from_process_name(login_shell().rsplit('/').next().unwrap_or("sh")).unwrap_or(kasa_socket::shell_line::ShellKind::Posix);
    #[cfg(windows)]
    let kind = kasa_socket::shell_line::ShellKind::PowerShell;
    let bare = |w: &str| !w.is_empty() && w.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_./:=@%+,".contains(&b));
    let line = words.iter().map(|w| if bare(w) { w.clone() } else { kind.quote(w) }).collect::<Vec<_>>().join(" ");
    // PowerShell 은 따옴표로 시작하는 줄을 명령이 아니라 글로 읽는다.
    if cfg!(windows) { format!("& {line}") } else { line }
}

/// 앱이 물려받은 환경에는 이 기기 칸의 열쇠와 다른 세션의 표지가 섞일 수 있다. 로그인 셸이 스스로 세울 것만 준다.
#[cfg(unix)]
fn plain(program: &str) -> Command {
    let mut c = Command::new(program);
    let keep: Vec<(String, String)> = ["USER", "LOGNAME", "LANG", "LC_ALL", "LC_CTYPE", "TMPDIR", "TZ"].iter()
        .filter_map(|key| Some((key.to_string(), std::env::var(key).ok()?))).collect();
    let home = kasa_socket::home_dir().unwrap_or_else(|| PathBuf::from("/"));
    let path: Vec<String> = [home.join(".local/bin").to_string_lossy().into_owned(), "/opt/homebrew/bin".into(), "/usr/local/bin".into()].into_iter()
        .filter(|dir| Path::new(dir).is_dir()).chain(["/usr/bin", "/bin", "/usr/sbin", "/sbin"].map(String::from)).collect();
    c.env_clear().envs(keep).env("HOME", &home).env("SHELL", login_shell()).env("PATH", path.join(":")).process_group(0);
    if std::env::var_os("LANG").is_none() {
        c.env("LANG", "en_US.UTF-8");
    }
    c
}

#[cfg(windows)]
fn plain(program: &str) -> Command {
    let mut c = Command::new(program);
    for (key, _) in std::env::vars_os() {
        let name = key.to_string_lossy().to_ascii_uppercase();
        if ["KASATERM_", "CLAUDE", "ANTHROPIC_", "CODEX_"].iter().any(|p| name.starts_with(p)) {
            c.env_remove(&key);
        }
    }
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    c
}

#[cfg(unix)]
fn login_shell() -> String {
    static SHELL: OnceLock<String> = OnceLock::new();
    SHELL.get_or_init(|| {
        let listed = || {
            // SAFETY: 돌려받은 줄은 다음 getpw* 호출까지만 유효하다 — 곧바로 복사하고 한 번만 부른다.
            unsafe {
                let entry = libc::getpwuid(libc::geteuid());
                if entry.is_null() || (*entry).pw_shell.is_null() { return None; }
                std::ffi::CStr::from_ptr((*entry).pw_shell).to_str().ok().map(str::to_owned)
            }
        };
        std::env::var("SHELL").ok().or_else(listed).filter(|s| Path::new(s).is_file()).unwrap_or_else(|| "/bin/sh".into())
    }).clone()
}

/// 로그인 셸로 돌린다 — `.zprofile` 의 PATH 가 서서 그 기기에서 치던 명령이 그대로 돈다.
#[cfg(unix)]
fn shell(line: &str) -> Command {
    let mut c = plain(&login_shell());
    c.args(["-l", "-c", line]);
    c
}

#[cfg(windows)]
fn shell(line: &str) -> Command {
    let mut c = plain("powershell.exe");
    let line = format!("[Console]::OutputEncoding=[Text.Encoding]::UTF8; $LASTEXITCODE=0; {line}; if (-not $? -and $LASTEXITCODE -eq 0) {{ exit 1 }}; exit $LASTEXITCODE");
    c.args(["-NoProfile", "-NonInteractive", "-Command", &line]);
    c
}

/// `~/…`·상대 경로는 이 기기 홈 기준이다(scp 와 같다).
fn from_home(path: &str) -> Result<PathBuf> {
    let home = kasa_socket::home_dir().ok_or_else(|| anyhow!("홈 폴더를 모르겠어요"))?;
    let rest = path.strip_prefix("~/").or_else(|| (path == "~").then_some("")).unwrap_or(path);
    Ok(if rest.is_empty() { home } else { home.join(rest) })
}

// ── 보내는 쪽 ────────────────────────────────────────────────────────────────

fn rt() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("kasa-shell").enable_all().build().expect("shell runtime"))
}

/// 소켓 `shell.open` — CLI 하나가 쓸 문을 연다. `{port, key, machine}`. 문은 `key` 를 아는 첫 연결 하나만 받고 10초 뒤 닫힌다.
/// 그 기기까지 길을 먼저 연다. 못 닿으면 `{unreached, machine}` 이고 아직 아무 명령도 가지 않아, CLI 가 표준입력을 읽기 전에
/// ssh 로 돌아설 수 있다. 그 기기가 거절한 것은 오류다 — ssh 로 돌아가 거절을 넘지 않는다.
pub fn open(label: &str, start: Start) -> Result<Value> {
    let machine = kasa_device::machines::find_route(label).ok_or_else(|| anyhow!("명부에 「{label}」 기기가 없어요"))?;
    let unreached = |why: String| Ok(json!({ "unreached": why, "machine": machine.label }));
    if machine.base.trim().is_empty() {
        return unreached("가는 길이 아직 없어요(터널이 서는 중이거나 꺼져 있음)".into());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let base = machine.base.clone();
    rt().spawn(async move { let _ = tx.send(dial(&base).await); });
    let far = match rx.recv_timeout(DIAL_TIMEOUT + Duration::from_secs(1)) {
        Ok(Ok(far)) => far,
        Ok(Err(NoWay::Refused(why))) => bail!("{}: {why}", machine.label),
        Ok(Err(NoWay::Unreached(why))) => return unreached(why),
        Err(_) => return unreached("그 기기가 답하지 않았어요".into()),
    };
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    let key = uuid::Uuid::new_v4().simple().to_string();
    let (secret, name) = (key.clone(), machine.label.clone());
    rt().spawn(async move {
        let Ok(listener) = tokio::net::TcpListener::from_std(listener) else { return };
        let Ok(Ok((tcp, _))) = tokio::time::timeout(START_TIMEOUT, listener.accept()).await else { return };
        drop(listener);
        let _ = tcp.set_nodelay(true);
        if let Err(error) = bridge(tcp, &secret, far, &name, start).await {
            eprintln!("[shell] {name}: {error:#}");
        }
    });
    Ok(json!({ "port": port, "key": key, "machine": machine.label }))
}

/// 다른 기기에 남은 기록(`GET /shell/log`).
pub fn log_of(label: &str, limit: usize) -> Result<Value> {
    let machine = kasa_device::machines::find_route(label).ok_or_else(|| anyhow!("명부에 「{label}」 기기가 없어요"))?;
    let url = format!("{}/shell/log?limit={limit}", kasa_device::kasanet::route_base(&machine.base).trim_end_matches('/'));
    let token = crate::remote::connection_auth_token(&machine.base);
    let (tx, rx) = std::sync::mpsc::channel();
    rt().spawn(async move {
        let ask = async {
            let mut request = reqwest::Client::builder().timeout(DIAL_TIMEOUT).build()?.get(url);
            if let Some(token) = token { request = request.header("x-kasa-token", token); }
            let answer = request.send().await?;
            anyhow::ensure!(answer.status() != 404, "그 기기 카사텀이 이전 버전이라 아직 카사셸을 몰라요");
            Ok(answer.error_for_status()?.json::<Value>().await?)
        };
        let _ = tx.send(ask.await);
    });
    rx.recv_timeout(DIAL_TIMEOUT + Duration::from_secs(1)).map_err(|_| anyhow!("그 기기가 답하지 않았어요"))?
}

async fn bridge(tcp: tokio::net::TcpStream, secret: &str, far: Far, name: &str, start: Start) -> Result<()> {
    let (mut from_cli, mut to_cli) = tcp.into_split();
    let mut offered = vec![0u8; secret.len()];
    tokio::time::timeout(START_TIMEOUT, from_cli.read_exact(&mut offered)).await??;
    // 한 번 틀리면 문이 닫혀, 견주는 시간으로 열쇠를 알아낼 틈이 없다.
    anyhow::ensure!(offered == secret.as_bytes(), "문 열쇠가 달라요");
    let (mut tx, mut rx) = far.split();
    tx.send(WsMessage::Text(serde_json::to_string(&start)?.into())).await?;
    let up = async {
        loop {
            let mut head = [0u8; 5];
            if from_cli.read_exact(&mut head).await.is_err() { break; }
            let len = u32::from_be_bytes([head[1], head[2], head[3], head[4]]) as usize;
            if len > MAX_FRAME { break; }
            let mut body = vec![0u8; len + 1];
            body[0] = head[0];
            if from_cli.read_exact(&mut body[1..]).await.is_err() || tx.send(WsMessage::Binary(body.into())).await.is_err() { break; }
        }
    };
    let down = async {
        while let Some(Ok(message)) = rx.next().await {
            let WsMessage::Binary(b) = message else { continue };
            let Some((which, body)) = b.split_first() else { continue };
            write_frame(&mut to_cli, *which, body).await?;
            if matches!(*which, kind::EXIT | kind::ERROR) { return Ok(true); }
        }
        Ok::<bool, anyhow::Error>(false)
    };
    // CLI 가 끊기면(Ctrl-C) 웹소켓도 닫혀 받는 쪽이 명령을 멈춘다.
    let ended = tokio::select! { ended = down => ended?, _ = up => return Ok(()) };
    if !ended {
        write_frame(&mut to_cli, kind::ERROR, format!("{name}: 도중에 끊겼어요. 명령이 끝났는지는 몰라요").as_bytes()).await?;
    }
    Ok(())
}

async fn write_frame(to: &mut tokio::net::tcp::OwnedWriteHalf, which: u8, body: &[u8]) -> Result<()> {
    let mut head = [which, 0, 0, 0, 0];
    head[1..].copy_from_slice(&(body.len() as u32).to_be_bytes());
    to.write_all(&head).await?;
    to.write_all(body).await?;
    Ok(())
}

type Far = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

#[derive(Debug)]
enum NoWay {
    /// 못 닿았거나 카사셸을 모른다.
    Unreached(String),
    /// 닿았는데 그 기기가 안 받았다.
    Refused(String),
}

async fn dial(base: &str) -> Result<Far, NoWay> {
    let entry = kasa_device::kasanet::route_base(base);
    let mut req = format!("{}/shell/run", crate::netfwd::ws_base(&entry)).into_client_request().map_err(|e| NoWay::Unreached(format!("주소를 못 만들었어요: {e}")))?;
    if let Some(token) = crate::remote::connection_auth_token(base).and_then(|t| t.parse().ok()) {
        req.headers_mut().insert("x-kasa-token", token);
    }
    match tokio::time::timeout(DIAL_TIMEOUT, tokio_tungstenite::connect_async_with_config(req, None, true)).await {
        Ok(Ok((ws, _))) => Ok(ws),
        Ok(Err(tokio_tungstenite::tungstenite::Error::Http(r))) => Err(match r.status().as_u16() {
            404 => NoWay::Unreached("그 기기 카사텀이 이전 버전이라 아직 카사셸을 몰라요".into()),
            401 | 403 => NoWay::Refused("그 기기가 거부했어요".into()),
            429 => NoWay::Refused("그 기기에서 도는 명령이 너무 많아요".into()),
            s => NoWay::Unreached(format!("그 기기가 HTTP {s} 로 답했어요")),
        }),
        Ok(Err(e)) => Err(NoWay::Unreached(format!("그 기기에 못 닿았어요: {e}"))),
        Err(_) => Err(NoWay::Unreached("그 기기가 10초 안에 답하지 않았어요".into())),
    }
}

#[cfg(test)]
mod tests;
