//! 쥐는 프로세스 본체. 제어는 같은 사용자만 여는 통로(유닉스 0600 소켓·Windows named pipe, `conn`)에 한 줄 JSON,
//! 옛 앱을 위한 화면은 루프백 `/term/ws` 다. 칸을 띄울 때 환경을 받으므로 제어 통로는 같은 사용자만 열 수 있어야
//! 한다. 셸이 하나도 없이 1분이 지나면 끝난다.

use std::io::{BufRead, BufReader, Write};
use std::sync::Arc;

use super::conn::Stream;

/// 셸이 하나도 없을 때 이만큼 기다렸다 끝난다. 앱 재시작 사이(수 초)보다 넉넉해야 한다.
const IDLE_EXIT: std::time::Duration = std::time::Duration::from_secs(60);

/// 칸 하나의 스크롤백 예산. 긴 스크롤백은 앱이 들고, 여기 것은 앱이 다시 켜질 때 처음 채울 화면이다 —
/// 폭 80칸이면 약 1만 7천 줄, 200칸이면 약 7천 줄(직접 쥔 칸의 재시작 복원은 500줄이다). 앱과 같은 10만 줄을
/// 들면 출력 2백만 줄 뒤 이 프로세스만 약 250MB 였다.
const SCROLLBACK_MB: usize = 32;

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
    // 프록시·인증서 설정은 칸의 API 연결(`relay`)이 상류에 닿는 데 쓴다. 가짜 상류는 격리 시험만 준다(루프백만 받는다).
    const KEEP: &[&str] = &[
        "HOME", "USER", "LOGNAME", "SHELL", "PATH", "TMPDIR", "LANG", "KASATERM_SESSION_FILE", "KASATERM_PROXY_UPSTREAM",
        "HTTPS_PROXY", "https_proxy", "HTTP_PROXY", "http_proxy", "ALL_PROXY", "all_proxy", "NO_PROXY", "no_proxy",
        "SSL_CERT_FILE", "SSL_CERT_DIR",
    ];
    // Windows 는 시스템 값이 없으면 셸·OpenConsole 이 제대로 서지 않는다. 동봉 ConPTY 끄기(`KASATERM_CONPTY`)도 따른다.
    const KEEP_WINDOWS: &[&str] = &[
        "SystemRoot", "SystemDrive", "windir", "ComSpec", "PATHEXT", "USERPROFILE", "USERNAME", "USERDOMAIN", "HOMEDRIVE",
        "HOMEPATH", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP", "ProgramData", "ProgramFiles", "ProgramFiles(x86)",
        "ProgramW6432", "CommonProgramFiles", "CommonProgramFiles(x86)", "CommonProgramW6432", "COMPUTERNAME",
        "PROCESSOR_ARCHITECTURE", "NUMBER_OF_PROCESSORS", "OS", "KASATERM_CONPTY",
    ];
    let kept = |k: &str| {
        KEEP.iter().chain(if cfg!(windows) { KEEP_WINDOWS } else { &[] }).any(|keep| {
            if cfg!(windows) { keep.eq_ignore_ascii_case(k) } else { *keep == k }
        })
    };
    let drop: Vec<String> = std::env::vars_os()
        .filter_map(|(k, _)| k.into_string().ok())
        .filter(|k| !kept(k) && !k.starts_with("LC_"))
        .collect();
    for k in drop {
        std::env::remove_var(k);
    }
}

/// 버전 전환 동안 제어 요청을 한 줄로 세운다 — 넘기는 사이에 새로 띄운 셸이 목록에서 빠지면 옛 프로세스와
/// 함께 죽는다.
static CONTROL: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// 칸의 API 연결을 받는 중계(`kasa_students::proxy::held`). 붙은 칸의 `ANTHROPIC_BASE_URL` 이 이 포트다.
static RELAY: std::sync::OnceLock<kasa_students::proxy::held::RelayHandle> = std::sync::OnceLock::new();

/// 버전을 넘긴 뒤 옛 중계가 흐르던 응답을 마저 흘리는 한도. 긴 생각을 거치는 응답도 몇 분이면 끝난다.
#[cfg(unix)]
const DRAIN_LIMIT: std::time::Duration = std::time::Duration::from_secs(15 * 60);

/// `take_over` 면 같은 자리의 옛 쥐는 프로세스에서 자리를 이어받는다 — 유닉스는 셸을 fd 째 넘겨받고, Windows 는
/// 이전 버전을 물려 새 칸만 맡는다.
pub(super) fn run(control: std::path::PathBuf, take_over: bool) {
    scrub_env();
    // 판별로 복사해 둔 실행 파일 옆의 동봉 ConPTY 를 싣는다 — 앱이 직접 쥔 칸과 같은 OpenConsole 이어야 칸 안 그림이 같다.
    #[cfg(windows)]
    crate::bootstrap::preload_bundled_conpty();
    if !take_over && Stream::connect(&control).is_ok() {
        eprintln!("[pty-holder] {} 에 이미 떠 있다", control.display());
        return;
    }
    let last_login_dir = control.parent().map(|d| d.to_path_buf());
    kasa_pty::set_clipboard_read_policy(|_| false);
    kasa_pty::set_host_policy(kasa_pty::HostPolicy {
        term_program: Some(("kasaterm".into(), env!("CARGO_PKG_VERSION").into())),
        last_login_dir,
        clipboard: Some(Arc::new(NoClipboard)),
        scrollback_mb: Some(SCROLLBACK_MB),
        // Windows 는 붙은 앱이 ConPTY 입력 파이프에 키를 바로 쓰도록 그 핸들을 넘길 수 있게 띄운다.
        shared_input: cfg!(windows),
    });
    let key = uuid::Uuid::new_v4().simple().to_string();
    let port = match kasa_http::spawn_term_ws_server(Arc::new(HolderBackend), key.clone()) {
        Ok(port) => port,
        Err(e) => {
            eprintln!("[pty-holder] /term/ws 를 못 열었다: {e}");
            return;
        }
    };
    let Some(mut bound) = Bound::open(&control, take_over) else { return };
    // 칸 환경의 API 주소는 셸이 뜰 때 박힌다. 넘겨받은 소켓이면 같은 포트라 옛 칸의 주소가 그대로 맞는다.
    let api_listener = bound.api.take().or_else(|| std::net::TcpListener::bind(("127.0.0.1", 0)).ok());
    if let (Some(listener), Some(dir)) = (api_listener, control.parent()) {
        let link = kasa_students::proxy::held::Link {
            dir: dir.to_path_buf(),
            upstream: kasa_students::proxy::upstream_base(),
        };
        match kasa_students::proxy::held::spawn_relay(listener, link) {
            Ok(relay) => {
                let _ = RELAY.set(relay);
            }
            Err(e) => eprintln!("[pty-holder] API 중계를 못 열었다: {e}"),
        }
    }
    bound.took_over();
    let _ = std::fs::write(control.with_file_name("pty-holder.pid"), std::process::id().to_string());
    eprintln!("[pty-holder] pid {} proto {} build {} port {port}", std::process::id(), super::PROTO, super::build_id());
    let still_ours = bound.ownership();
    std::thread::Builder::new()
        .name("pty-holder-idle".into())
        .spawn(move || {
            let mut empty_since: Option<std::time::Instant> = Some(std::time::Instant::now());
            loop {
                std::thread::sleep(std::time::Duration::from_secs(2));
                if kasa_pty::kept_sessions().is_empty() {
                    let since = *empty_since.get_or_insert_with(std::time::Instant::now);
                    if since.elapsed() >= IDLE_EXIT {
                        // 이전 버전의 셸을 찾아 주는 것은 이 버전뿐이다. 먼저 끝나면 다음 앱이 그 셸을 못 찾아 같은 대화를 또 연다.
                        #[cfg(windows)]
                        if elders_hold_shells() {
                            empty_since = None;
                            continue;
                        }
                        let _guard = CONTROL.lock().unwrap_or_else(|e| e.into_inner());
                        eprintln!("[pty-holder] 셸이 없어 끝낸다");
                        still_ours();
                        std::process::exit(0);
                    }
                } else {
                    empty_since = None;
                }
            }
        })
        .ok();
    #[allow(unused_mut)]
    let mut hello = serde_json::json!({
        "proto": super::PROTO,
        "pid": std::process::id(),
        "port": port,
        "key": key,
        "version": env!("CARGO_PKG_VERSION"),
        "build": super::build_id(),
        "api_port": RELAY.get().map(|relay| relay.port()),
    });
    // 유닉스는 셸을 fd 째 넘기고(`handoff`), Windows 는 의사 콘솔을 다른 프로세스로 옮길 수 없어 세대를 쌓는다(`generations`).
    #[cfg(unix)]
    {
        hello["handoff"] = HANDOFF.into();
    }
    #[cfg(windows)]
    {
        hello["generations"] = GENERATIONS.into();
        hello["pipe"] = bound.private_name.clone().into();
    }
    bound.serve(hello);
}

/// 제어 통로를 열고(버전 전환이면 이전 버전에서 자리를 이어받고) 요청을 받는다.
#[cfg(unix)]
struct Bound {
    control: std::path::PathBuf,
    listener: std::os::unix::net::UnixListener,
    /// 넘겨준 옛 쥐는 프로세스 — 자리를 이은 뒤 `exported` 를 보낸다.
    old: Option<Stream>,
    api: Option<std::net::TcpListener>,
}

#[cfg(unix)]
impl Bound {
    fn open(control: &std::path::Path, take_over: bool) -> Option<Self> {
        // 새 자리에 먼저 열어 두고 이름만 바꿔 끼운다 — 옛 프로세스가 끝나는 사이에도 앱의 연결이 늘 받는 쪽을 만난다.
        let staged = control.with_extension(format!("sock.{}", std::process::id()));
        let _ = std::fs::remove_file(&staged);
        let listener = match std::os::unix::net::UnixListener::bind(&staged) {
            Ok(l) => l,
            Err(e) => {
                eprintln!("[pty-holder] {} 를 못 열었다: {e}", staged.display());
                return None;
            }
        };
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o600));
        }
        let mut api = None;
        let old = if take_over {
            match take_over_from(control) {
                Ok((n, old, taken)) => {
                    eprintln!("[pty-holder] 옛 쥐는 프로세스에서 셸 {n}개를 넘겨받았다(API 소켓 {})", if taken.is_some() { "이어받음" } else { "없음" });
                    api = taken;
                    Some(old)
                }
                Err(e) => {
                    // 옛 프로세스는 셸을 도로 쥐고 계속 돈다. 이 프로세스는 자리를 뺏지 않고 물러난다.
                    eprintln!("[pty-holder] 넘겨받기 실패 — 옛 쥐는 프로세스를 그대로 둔다: {e:#}");
                    let _ = std::fs::remove_file(&staged);
                    return None;
                }
            }
        } else {
            None
        };
        if let Err(e) = std::fs::rename(&staged, control) {
            eprintln!("[pty-holder] {} 로 옮기지 못했다: {e}", control.display());
            let _ = std::fs::remove_file(&staged);
            return None;
        }
        Some(Self { control: control.to_path_buf(), listener, old, api })
    }

    /// 자리를 이은 뒤에야 옛 프로세스를 보낸다 — 먼저 보내면 그 사이 앱의 hello 가 빈 자리를 만나 셸을 버린다.
    fn took_over(&mut self) {
        if let Some(mut old) = self.old.take() {
            let _ = writeln!(old, "{}", serde_json::json!({ "method": "exported", "params": {} }));
        }
    }

    /// 끝날 때 소켓 파일을 치운다. 그 사이 다음 버전이 자리를 이었으면 그 소켓은 남의 것이다.
    fn ownership(&self) -> impl Fn() + Send + 'static {
        let (control, owned) = (self.control.clone(), socket_inode(&self.control));
        move || {
            if owned.is_some() && socket_inode(&control) == owned {
                let _ = std::fs::remove_file(&control);
            }
        }
    }

    fn serve(self, hello: serde_json::Value) {
        for stream in self.listener.incoming() {
            let Ok(stream) = stream else { continue };
            let hello = hello.clone();
            let _ = std::thread::Builder::new()
                .name("pty-holder-ctl".into())
                .spawn(move || serve(stream, &hello));
        }
    }
}

/// Windows: 공용 이름(세션 폴더에서 지은 파이프)과 이 프로세스만의 파이프 둘을 연다. 버전 전환 때 공용 이름은 새
/// 버전에 넘어가고, 이전 버전은 자기 셸이 다 끝날 때까지 개인 파이프로 붙기·닫기를 받는다.
#[cfg(windows)]
struct Bound {
    shared: Arc<super::pipe::PipeListener>,
    private: super::pipe::PipeListener,
    private_name: String,
    api: Option<std::net::TcpListener>,
}

#[cfg(windows)]
impl Bound {
    fn open(control: &std::path::Path, take_over: bool) -> Option<Self> {
        let shared_name = super::conn::pipe_name(control);
        let private_name = super::conn::private_pipe(control, std::process::id());
        let private = match super::pipe::PipeListener::bind(&private_name, true) {
            Ok(l) => l,
            Err(e) => {
                eprintln!("[pty-holder] {private_name} 를 못 열었다: {e}");
                return None;
            }
        };
        // 이전 버전의 개인 파이프는 공용 이름에 이쪽 인스턴스를 더하기 전에 묻는다 — 더한 뒤엔 공용 이름으로 보낸 요청이 아직
        // 받지 않는 이쪽 인스턴스에 붙을 수 있다.
        let elder = if take_over {
            match super::request_within(control, "hello", serde_json::json!({}), std::time::Duration::from_secs(10)) {
                Ok(hello) => hello["pipe"].as_str().map(str::to_string),
                Err(e) => {
                    eprintln!("[pty-holder] 옛 쥐는 프로세스가 답하지 않는다 — 혼자 자리를 잇는다: {e:#}");
                    None
                }
            }
        } else {
            None
        };
        // 새 버전은 이전 버전이 아직 받는 공용 이름에 인스턴스를 더한 뒤 이전 버전을 물린다 — 그 사이에도 앱의 연결은 받는 쪽을 만난다.
        let shared = match super::pipe::PipeListener::bind(&shared_name, elder.is_none()) {
            Ok(l) => Arc::new(l),
            Err(e) => {
                eprintln!("[pty-holder] {shared_name} 를 못 열었다: {e}");
                return None;
            }
        };
        if let Some(elder) = elder {
            match retire_elder(&elder) {
                Ok(n) => eprintln!("[pty-holder] 옛 쥐는 프로세스를 물렸다 — 그 셸 {n}개는 끝날 때까지 그쪽에 남는다"),
                Err(e) => {
                    eprintln!("[pty-holder] 옛 쥐는 프로세스를 물리지 못했다 — 자리를 잇지 않는다: {e:#}");
                    shared.retire();
                    return None;
                }
            }
        }
        adopt_left_behind(control);
        let _ = SHARED.set(shared.clone());
        let _ = PRIVATE_NAME.set(private_name.clone());
        Some(Self { shared, private, private_name, api: None })
    }

    fn took_over(&mut self) {}

    fn ownership(&self) -> impl Fn() + Send + 'static {
        || {}
    }

    fn serve(self, hello: serde_json::Value) {
        let shared = self.shared.clone();
        let shared_hello = hello.clone();
        // 공용 이름은 버전 전환으로 물러나면 그만 받는다. 개인 파이프는 끝날 때까지 받는다.
        let _ = std::thread::Builder::new().name("pty-holder-shared".into()).spawn(move || accept_loop(&shared, &shared_hello));
        accept_loop(&self.private, &hello);
    }
}

#[cfg(windows)]
fn accept_loop(listener: &super::pipe::PipeListener, hello: &serde_json::Value) {
    loop {
        match listener.accept() {
            Ok(stream) => {
                let hello = hello.clone();
                let _ = std::thread::Builder::new()
                    .name("pty-holder-ctl".into())
                    .spawn(move || serve(stream, &hello));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotConnected => return,
            Err(e) => {
                eprintln!("[pty-holder] 연결을 받지 못했다: {e}");
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
    }
}

/// `retire` 의 모양과 세대 쌓기의 버전. 버전이 바뀌어도 이 모양은 그대로 둔다 — 이전 버전이 내놓은 것을 새 버전이 읽어야 한다.
#[cfg(windows)]
const GENERATIONS: u64 = 1;

#[cfg(windows)]
static SHARED: std::sync::OnceLock<Arc<super::pipe::PipeListener>> = std::sync::OnceLock::new();
#[cfg(windows)]
static PRIVATE_NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// 물러난 이전 버전들(개인 파이프·pid). 그쪽 셸이 다 끝나면 스스로 끝나고, 답이 없으면 여기서 뺀다.
#[cfg(windows)]
static ELDERS: std::sync::Mutex<Vec<(String, u32)>> = std::sync::Mutex::new(Vec::new());

/// 공용 이름을 쥔 이전 버전에 (그 버전의 개인 파이프로) 물러나 달라고 한다. 이전 버전은 공용 이름에서 새 연결을 그만 받고, 자기와
/// 그 위 이전 버전들의 개인 파이프를 알려 준다 — 그 셸들의 목록·닫기는 이 버전이 이어 준다.
#[cfg(windows)]
fn retire_elder(pipe: &str) -> anyhow::Result<usize> {
    let reply =
        super::request_within(std::path::Path::new(pipe), "retire", serde_json::json!({}), std::time::Duration::from_secs(10))?;
    let elder = |v: &serde_json::Value| Some((v["pipe"].as_str()?.to_string(), v["pid"].as_u64()? as u32));
    let mut elders = vec![elder(&reply).ok_or_else(|| anyhow::anyhow!("이전 버전이 개인 파이프를 알려 주지 않았다"))?];
    elders.extend(reply["elders"].as_array().into_iter().flatten().filter_map(elder));
    let shells = reply["sessions"].as_u64().unwrap_or_default() as usize;
    *ELDERS.lock().unwrap_or_else(|e| e.into_inner()) = elders;
    Ok(shells)
}

/// 공용 이름을 쥔 버전이 먼저 사라져 아무 목록에도 안 보이는 이전 버전들을 명부에 올린다. 그 버전이 갑자기 죽었거나,
/// 자기 셸이 없다고 먼저 끝나던 0.2.389 까지의 버전이었던 경우다.
#[cfg(windows)]
fn adopt_left_behind(control: &std::path::Path) {
    let known = ELDERS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    for (pipe, pid) in super::conn::private_pipes(control) {
        if pid == std::process::id() || known.iter().any(|(k, _)| k == &pipe) {
            continue;
        }
        let shells = super::request_within(
            std::path::Path::new(&pipe),
            "list",
            serde_json::json!({ "local": true }),
            std::time::Duration::from_secs(1),
        );
        if let Some(rows) = shells.ok().as_ref().and_then(|v| v.as_array()).filter(|rows| !rows.is_empty()) {
            eprintln!("[pty-holder] 홀로 남은 이전 버전(pid {pid})의 셸 {}개를 명부에 올렸다", rows.len());
            ELDERS.lock().unwrap_or_else(|e| e.into_inner()).push((pipe, pid));
        }
    }
}

/// 이 버전이 끝나면 찾을 길이 없어지는 셸이 이전 버전에 남아 있나. 다음 버전에 공용 이름을 넘긴 뒤에는 그 버전이 같은
/// 명부를 이어 쥐므로 아니다. 답이 늦는 이전 버전은 셸이 있는 것으로 본다.
#[cfg(windows)]
fn elders_hold_shells() -> bool {
    if SHARED.get().is_some_and(|shared| shared.is_retired()) {
        return false;
    }
    let answered = ask_elders("list", serde_json::json!({ "local": true }));
    let silent = ELDERS.lock().unwrap_or_else(|e| e.into_inner()).len() > answered.len();
    silent || answered.iter().any(|(_, rows)| rows.as_array().is_some_and(|rows| !rows.is_empty()))
}

/// 이전 버전들에 같은 요청을 보낸다. 파이프가 없어진 버전만 끝난 것으로 보고 명부에서 뺀다 — 답이 늦은 버전을 빼면 그
/// 셸을 다시 찾을 길이 없다.
#[cfg(windows)]
fn ask_elders(method: &str, params: serde_json::Value) -> Vec<((String, u32), serde_json::Value)> {
    let elders = ELDERS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let mut answered = Vec::new();
    let mut gone = Vec::new();
    for elder in elders {
        match super::request_within(std::path::Path::new(&elder.0), method, params.clone(), std::time::Duration::from_secs(2)) {
            Ok(reply) => answered.push((elder, reply)),
            Err(e) if super::nobody_listens(&e) => gone.push(elder),
            Err(_) => {}
        }
    }
    if !gone.is_empty() {
        ELDERS.lock().unwrap_or_else(|e| e.into_inner()).retain(|e| !gone.contains(e));
    }
    answered
}

/// `export` 의 모양. 버전이 바뀌어도 이 모양은 그대로 둔다 — 이전 버전이 내놓은 것을 새 버전이 읽어야 한다.
#[cfg(unix)]
const HANDOFF: u64 = 1;

#[cfg(unix)]
fn socket_inode(path: &std::path::Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(path).ok().map(|m| (m.dev(), m.ino()))
}

fn serve(stream: Stream, hello: &serde_json::Value) {
    let Ok(mut out) = stream.try_clone() else { return };
    let mut reader = BufReader::new(stream);
    loop {
        let mut line = String::new();
        if !matches!(reader.read_line(&mut line), Ok(n) if n > 0) {
            return;
        }
        let req = serde_json::from_str::<serde_json::Value>(&line);
        if let Ok(req) = &req {
            if req["method"].as_str() == Some("attach") {
                return attach(reader, out, &req["params"]);
            }
        }
        let guard = CONTROL.lock().unwrap_or_else(|e| e.into_inner());
        let reply = match req {
            #[cfg(unix)]
            Ok(req) if req["method"].as_str() == Some("export") => {
                match export(&mut out, &mut reader, kept(), RELAY.get().map(|relay| relay.raw_fd())) {
                    // 셸은 넘겨받은 쪽이 쥔다. 소멸자를 돌리지 않고 끝내야 셸에 EOF 가 가지 않는다. API 소켓도 넘겼으니
                    // 새 연결은 다음 버전이 받고, 이쪽은 흐르던 응답만 마저 흘린다.
                    Ok(n) => {
                        eprintln!("[pty-holder] 셸 {n}개를 다음 버전에 넘겼다 — 흐르던 API 응답을 마저 흘리고 끝낸다");
                        if let Some(relay) = RELAY.get() {
                            relay.drain(DRAIN_LIMIT);
                        }
                        std::process::exit(0);
                    }
                    Err(e) => {
                        eprintln!("[pty-holder] 넘기기 실패 — 셸을 도로 쥔다: {e:#}");
                        return;
                    }
                }
            }
            Ok(req) => match handle(req["method"].as_str().unwrap_or_default(), &req["params"], hello) {
                Ok(result) => serde_json::json!({ "ok": true, "result": result }),
                Err(e) => serde_json::json!({ "ok": false, "error": format!("{e:#}") }),
            },
            Err(e) => serde_json::json!({ "ok": false, "error": format!("bad request: {e}") }),
        };
        drop(guard);
        if writeln!(out, "{reply}").is_err() {
            return;
        }
    }
}

#[cfg(unix)]
/// 쥔 셸을 모두 다음 버전에 넘긴다: 읽기를 세우고, 화면·정체를 한 줄로, master fd 를 하나씩 SCM_RIGHTS 로 보낸 뒤
/// 받은 쪽이 자리를 이었다는 답(`exported`)을 기다린다. 답이 안 오면 같은 fd 로 셸을 도로 쥔다 — 읽기 스레드는
/// 다시 세울 수 없어 입양 길로 새 세션을 만든다.
fn kept() -> Vec<(String, Arc<kasa_pty::PtySession>)> {
    kasa_pty::kept_sessions()
        .into_iter()
        .filter_map(|id| kasa_pty::lookup_session(&id).filter(|s| !s.output_closed()).map(|s| (id, s)))
        .collect()
}

#[cfg(unix)]
fn export(
    out: &mut std::os::unix::net::UnixStream,
    reader: &mut BufReader<std::os::unix::net::UnixStream>,
    sessions: Vec<(String, Arc<kasa_pty::PtySession>)>,
    api: Option<std::os::fd::RawFd>,
) -> anyhow::Result<usize> {
    let fds = sessions
        .iter()
        .map(|(id, s)| s.master_raw_fd().ok_or_else(|| anyhow::anyhow!("{id} 의 master fd 가 없다")))
        .collect::<anyhow::Result<Vec<_>>>()?;
    for (_, s) in &sessions {
        s.stop_reader();
    }
    // 읽기 스레드는 다음 poll 틱(≤250ms)에 물러난다. 그 뒤 화면을 떠야 마지막 출력까지 담긴다.
    std::thread::sleep(std::time::Duration::from_millis(400));
    let rows: Vec<serde_json::Value> = sessions.iter().map(|(id, s)| exported_row(id, s)).collect();
    let sent = (|| -> anyhow::Result<()> {
        let result = serde_json::json!({ "handoff": HANDOFF, "sessions": rows, "api": api.is_some() });
        writeln!(out, "{}", serde_json::json!({ "ok": true, "result": result }))?;
        for fd in fds.iter().chain(&api) {
            send_fd(out, *fd)?;
        }
        out.set_read_timeout(Some(std::time::Duration::from_secs(20)))?;
        let mut ack = String::new();
        reader.read_line(&mut ack)?;
        let ack: serde_json::Value = serde_json::from_str(&ack).unwrap_or_default();
        anyhow::ensure!(ack["method"].as_str() == Some("exported"), "다음 버전이 자리를 잇지 못했다");
        Ok(())
    })();
    match sent {
        Ok(()) => {
            for (_, s) in &sessions {
                s.disarm_kill();
            }
            Ok(sessions.len())
        }
        Err(e) => {
            for ((id, s), row) in sessions.iter().zip(&rows) {
                if let Err(e) = readopt(id, s, row) {
                    eprintln!("[pty-holder] {id} 를 도로 쥐지 못했다: {e:#}");
                }
            }
            Err(e)
        }
    }
}

#[cfg(unix)]
fn exported_row(id: &str, s: &kasa_pty::PtySession) -> serde_json::Value {
    use base64::Engine as _;
    let (screen, (cols, rows)) = s.sized_snapshot_bytes();
    serde_json::json!({
        "id": id,
        "shell": s.shell_program(),
        "shell_pid": s.shell_pid(),
        "tty": s.tty(),
        "cols": cols,
        "rows": rows,
        "resume_token": s.resume_token(),
        "resume": super::records_json(&s.resume_records()),
        "screen": base64::engine::general_purpose::STANDARD.encode(screen),
    })
}

#[cfg(unix)]
fn readopt(id: &str, old: &Arc<kasa_pty::PtySession>, row: &serde_json::Value) -> anyhow::Result<()> {
    let fd = old.master_raw_fd().ok_or_else(|| anyhow::anyhow!("master fd 가 없다"))?;
    let dup = unsafe { libc::dup(fd) };
    anyhow::ensure!(dup >= 0, "dup 실패");
    let owned = unsafe { <std::os::fd::OwnedFd as std::os::fd::FromRawFd>::from_raw_fd(dup) };
    adopt(row, owned)?;
    old.disarm_kill();
    eprintln!("[pty-holder] {id} 를 도로 쥐었다");
    Ok(())
}

#[cfg(unix)]
/// 넘겨받은 한 줄과 fd 로 같은 id 의 세션을 세운다. 이전 버전과 새 버전 어느 쪽이 불러도 같은 길이다.
fn adopt(row: &serde_json::Value, fd: std::os::fd::OwnedFd) -> anyhow::Result<Arc<kasa_pty::PtySession>> {
    use base64::Engine as _;
    let id = row["id"].as_str().ok_or_else(|| anyhow::anyhow!("id 가 없다"))?.to_string();
    let screen = row["screen"]
        .as_str()
        .map(|b| base64::engine::general_purpose::STANDARD.decode(b))
        .transpose()?
        .unwrap_or_default();
    let text = |k: &str| row[k].as_str().map(str::to_string);
    let session = Arc::new(kasa_pty::PtySession::adopt_live(
        kasa_pty::PtyOptions {
            shell: text("shell"),
            cols: row["cols"].as_u64().unwrap_or(80).clamp(2, u16::MAX as u64) as u16,
            rows: row["rows"].as_u64().unwrap_or(24).clamp(1, u16::MAX as u64) as u16,
            pane_id: id.clone(),
            ..Default::default()
        },
        fd,
        kasa_pty::Adoption {
            child_pid: row["shell_pid"].as_u64().map(|p| p as u32),
            tty: text("tty"),
            screen,
            resume_token: text("resume_token"),
        },
    )?);
    session.seed_resume_records(super::records_from_json(&row["resume"]));
    session.set_headless();
    kasa_pty::register_session(&id, &session);
    kasa_pty::keep_session(&id, session.clone());
    Ok(session)
}

#[cfg(unix)]
/// 옛 쥐는 프로세스에 `export` 를 청해 셸을 모두 넘겨받는다. 돌려주는 연결로 자리를 이었다는 답을 보낸다.
fn take_over_from(
    control: &std::path::Path,
) -> anyhow::Result<(usize, std::os::unix::net::UnixStream, Option<std::net::TcpListener>)> {
    let mut stream = std::os::unix::net::UnixStream::connect(control)?;
    stream.set_read_timeout(Some(std::time::Duration::from_secs(20)))?;
    writeln!(stream, "{}", serde_json::json!({ "method": "export", "params": {} }))?;
    let line = read_line_before_fd(&stream)?;
    let reply: serde_json::Value = serde_json::from_slice(&line)?;
    anyhow::ensure!(reply["ok"].as_bool() == Some(true), "{}", reply["error"].as_str().unwrap_or("export 실패"));
    let rows = reply["result"]["sessions"].as_array().cloned().unwrap_or_default();
    let mut adopted = Vec::new();
    let taken = rows.iter().try_for_each(|row| -> anyhow::Result<()> {
        adopted.push(adopt(row, recv_fd(&stream)?)?);
        Ok(())
    });
    if let Err(e) = taken {
        // 답을 못 받은 옛 프로세스가 셸을 도로 쥔다. 여기서 읽거나 놓으면 출력을 가로채거나 셸에 끊김(SIGHUP)이 간다.
        for session in &adopted {
            session.stop_reader();
            session.disarm_kill();
        }
        return Err(e);
    }
    let api = match reply["result"]["api"].as_bool() {
        Some(true) => Some(std::net::TcpListener::from(recv_fd(&stream)?)),
        _ => None,
    };
    Ok((adopted.len(), stream, api))
}

/// 줄 하나만 읽는다. 줄 뒤에 fd 를 실은 바이트가 따라오므로 그 너머를 일반 읽기로 삼키면 fd 를 잃는다 — 먼저 들여다보고
/// (`MSG_PEEK`) 줄 끝까지만 가져온다. 한 바이트씩 읽으면 셸 화면을 실은 수 MB 줄에서 보내는 쪽이 늘 앞서가, 고치기 전
/// 버전의 [`send_fd`] 가 꽉 찬 소켓에 fd 를 못 싣고 넘기기를 접는다.
#[cfg(unix)]
fn read_line_before_fd(mut sock: &std::os::unix::net::UnixStream) -> anyhow::Result<Vec<u8>> {
    use std::io::Read;
    use std::os::fd::AsRawFd;
    let mut line = Vec::new();
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        let seen = unsafe { libc::recv(sock.as_raw_fd(), chunk.as_mut_ptr().cast(), chunk.len(), libc::MSG_PEEK) };
        if seen < 0 {
            let e = std::io::Error::last_os_error();
            if e.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e.into());
        }
        anyhow::ensure!(seen > 0, "옛 쥐는 프로세스가 답 없이 닫았다");
        let seen = &chunk[..seen as usize];
        let end = seen.iter().position(|b| *b == b'\n').map(|i| i + 1);
        let take = end.unwrap_or(seen.len());
        sock.read_exact(&mut chunk[..take])?;
        line.extend_from_slice(&chunk[..take]);
        if end.is_some() {
            return Ok(line);
        }
    }
}

/// fd 하나를 1바이트에 실어 보낸다. 맥은 받는 쪽이 아직 안 읽은 만큼 보내는 쪽 한도를 줄이고, fd 를 실을 자리가 없으면
/// 기다리지 않고 `EMSGSIZE` 로 돌려준다. 앞서 보낸 긴 줄을 상대가 다 읽을 때까지 다시 한다.
#[cfg(unix)]
pub(super) fn send_fd(sock: &std::os::unix::net::UnixStream, fd: std::os::fd::RawFd) -> std::io::Result<()> {
    const PATIENCE: std::time::Duration = std::time::Duration::from_secs(20);
    let started = std::time::Instant::now();
    loop {
        match try_send_fd(sock, fd) {
            Err(e)
                if matches!(e.raw_os_error(), Some(libc::EMSGSIZE | libc::ENOBUFS | libc::EINTR))
                    && started.elapsed() < PATIENCE =>
            {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            done => return done,
        }
    }
}

#[cfg(unix)]
fn try_send_fd(sock: &std::os::unix::net::UnixStream, fd: std::os::fd::RawFd) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    let mut byte = [0u8; 1];
    let mut iov = libc::iovec { iov_base: byte.as_mut_ptr().cast(), iov_len: 1 };
    let space = unsafe { libc::CMSG_SPACE(std::mem::size_of::<std::os::fd::RawFd>() as u32) } as usize;
    let mut control = vec![0u8; space];
    let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
    msg.msg_iov = &mut iov;
    msg.msg_iovlen = 1;
    msg.msg_control = control.as_mut_ptr().cast();
    msg.msg_controllen = space as _;
    unsafe {
        let cmsg = libc::CMSG_FIRSTHDR(&msg);
        (*cmsg).cmsg_level = libc::SOL_SOCKET;
        (*cmsg).cmsg_type = libc::SCM_RIGHTS;
        (*cmsg).cmsg_len = libc::CMSG_LEN(std::mem::size_of::<std::os::fd::RawFd>() as u32) as _;
        std::ptr::write_unaligned(libc::CMSG_DATA(cmsg).cast::<std::os::fd::RawFd>(), fd);
        if libc::sendmsg(sock.as_raw_fd(), &msg, 0) != 1 {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}

#[cfg(unix)]
pub(super) fn recv_fd(sock: &std::os::unix::net::UnixStream) -> anyhow::Result<std::os::fd::OwnedFd> {
    use std::os::fd::{AsRawFd, FromRawFd};
    let mut byte = [0u8; 1];
    let mut iov = libc::iovec { iov_base: byte.as_mut_ptr().cast(), iov_len: 1 };
    let space = unsafe { libc::CMSG_SPACE(std::mem::size_of::<std::os::fd::RawFd>() as u32) } as usize;
    let mut control = vec![0u8; space];
    let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
    msg.msg_iov = &mut iov;
    msg.msg_iovlen = 1;
    msg.msg_control = control.as_mut_ptr().cast();
    msg.msg_controllen = space as _;
    let fd = unsafe {
        let n = libc::recvmsg(sock.as_raw_fd(), &mut msg, 0);
        anyhow::ensure!(n == 1, "fd 를 못 받았다({})", std::io::Error::last_os_error());
        let cmsg = libc::CMSG_FIRSTHDR(&msg);
        anyhow::ensure!(
            !cmsg.is_null() && (*cmsg).cmsg_level == libc::SOL_SOCKET && (*cmsg).cmsg_type == libc::SCM_RIGHTS,
            "fd 가 실리지 않았다"
        );
        std::ptr::read_unaligned(libc::CMSG_DATA(cmsg).cast::<std::os::fd::RawFd>())
    };
    // 이 프로세스가 띄우는 셸에 넘겨받은 master 가 새지 않게.
    unsafe {
        libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
    }
    Ok(unsafe { std::os::fd::OwnedFd::from_raw_fd(fd) })
}

/// 앱이 이 칸의 주인으로 붙는다. 이 연결은 그 칸 전용이 된다:
/// - 답 한 줄 `{ok, result: {cols, rows}}` 뒤에 그 PTY 의 입력 길을 건넨다. 유닉스는 master fd 를 이어서 보내고(`send_fd`),
///   Windows 는 답에 ConPTY 입력 파이프의 핸들 값과 이 프로세스 pid 를 싣는다(앱이 `DuplicateHandle` 로 가져간다).
///   앱은 키를 거기 바로 쓴다 — 이쪽 것은 그대로 쥐므로 앱이 꺼져도 PTY 는 닫히지 않는다.
/// - 이어서 그 크기의 화면(스크롤백 포함)과 그 뒤 PTY 출력이 가공 없이 흐른다. 이쪽 읽기 스레드가 바로 쓴다.
/// - 앱 → 이쪽은 한 줄 JSON 제어다: `{"t":"resize","cols","rows"}`·`{"t":"close"}`.
///
/// 연결이 끊기면(앱 종료) 구독만 떼고 셸은 둔다. 웹소켓(`/term/ws`)과 달리 거울 규칙·재접속이 없다 — 주인은 앱
/// 하나이고, 크기는 앱이 스스로 접은 뒤 알린다.
fn attach(mut lines: BufReader<Stream>, out: Stream, params: &serde_json::Value) {
    let id = params["id"].as_str().unwrap_or_default().to_string();
    // 붙이는 동안은 버전 전환와 줄을 세운다 — 넘기는 중인 셸에 붙으면 그 구독은 옛 프로세스와 함께 끊긴다.
    let guard = CONTROL.lock().unwrap_or_else(|e| e.into_inner());
    let found = kasa_pty::lookup_session(&id)
        .filter(|_| kasa_pty::kept_sessions().contains(&id))
        .and_then(|session| Some((input_of(&session)?, session)));
    let Some((input, session)) = found else {
        let _ = writeln!(&out, "{}", serde_json::json!({ "ok": false, "error": format!("no held session {id}") }));
        return;
    };
    let size = |v: &serde_json::Value| Some((v["cols"].as_u64()? as u16, v["rows"].as_u64()? as u16));
    // 앱의 칸 크기로 먼저 접어야 아래 스냅샷이 앱 격자에 맞는다. 붙은 뒤 크기를 바꾸면 그 사이 출력이 어긋난다.
    if let Some((cols, rows)) = size(params) {
        let _ = session.resize(cols, rows);
    }
    let Ok(sink) = out.try_clone() else { return };
    super::stream_buffers(&out);
    let attached = session.attach_sink(Box::new(Sink(sink)), |(cols, rows), screen| {
        #[allow(unused_mut)]
        let mut result = serde_json::json!({ "cols": cols, "rows": rows });
        #[cfg(windows)]
        {
            result["input"] = (input as usize).into();
            result["pid"] = std::process::id().into();
        }
        writeln!(&out, "{}", serde_json::json!({ "ok": true, "result": result }))?;
        #[cfg(unix)]
        send_fd(&out, input)?;
        (&out).write_all(screen)
    });
    drop(guard);
    let Ok(sink_id) = attached else { return };
    let mut line = String::new();
    while matches!(lines.read_line(&mut line), Ok(n) if n > 0) {
        let v: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
        line.clear();
        match v["t"].as_str() {
            Some("resize") => {
                if let Some((cols, rows)) = size(&v) {
                    let _ = session.resize(cols, rows);
                }
            }
            Some("close") => {
                kasa_pty::release_session(&id);
                session.terminate_local();
                break;
            }
            _ => {}
        }
    }
    session.detach_sink(sink_id);
}

/// 붙은 앱이 키를 바로 쓸 입력 길 — 유닉스는 PTY master fd, Windows 는 ConPTY 입력 파이프 핸들.
#[cfg(unix)]
fn input_of(session: &kasa_pty::PtySession) -> Option<std::os::fd::RawFd> {
    session.master_raw_fd()
}

#[cfg(windows)]
fn input_of(session: &kasa_pty::PtySession) -> Option<std::os::windows::io::RawHandle> {
    session.input_handle()
}

/// 앱에 붙은 화면 스트림. 구독이 떨어지면(셸 끝·떼기) 연결을 닫는다 — 앱의 읽기와 이쪽 제어 읽기가 같은 연결의
/// 다른 사본을 쥐고 있어, 하나를 놓는 것만으로는 둘 다 끝나지 않는다.
struct Sink(Stream);

impl Write for Sink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.write(buf)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Drop for Sink {
    fn drop(&mut self) {
        let _ = self.0.shutdown(std::net::Shutdown::Both);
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
            session.set_headless();
            kasa_pty::register_session(&id, &session);
            kasa_pty::keep_session(&id, session.clone());
            Ok(serde_json::json!({
                "id": id, "shell": session.shell_program(), "shell_pid": session.shell_pid(), "tty": session.tty(),
                "resume_token": session.resume_token(),
            }))
        }
        // 카사런처도 이 목록을 묻는다(`alive` 수) — `docs/design.md` 「창 닫기와 트레이」.
        "list" => {
            #[allow(unused_mut)]
            let mut rows: Vec<serde_json::Value> = kasa_pty::kept_sessions()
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
                        "resume_token": session.resume_token(),
                        "resume": super::records_json(&session.resume_records()),
                    }))
                })
                .collect();
            // 물러난 이전 버전의 셸도 이 버전의 목록으로 보인다. 앱은 `via` 의 개인 파이프로 그 셸에 바로 붙는다.
            #[cfg(windows)]
            if params["local"].as_bool() != Some(true) {
                for ((pipe, pid), elder) in ask_elders("list", serde_json::json!({ "local": true })) {
                    for mut row in elder.as_array().cloned().unwrap_or_default() {
                        row["via"] = pipe.clone().into();
                        row["holder_pid"] = pid.into();
                        rows.push(row);
                    }
                }
            }
            Ok(rows.into())
        }
        "close" => {
            let id = params["id"].as_str().unwrap_or_default();
            let session = kasa_pty::lookup_session(id);
            kasa_pty::release_session(id);
            match session {
                Some(session) => session.terminate_local(),
                #[cfg(windows)]
                None => {
                    ask_elders("close", serde_json::json!({ "id": id }));
                }
                #[cfg(not(windows))]
                None => {}
            }
            Ok(serde_json::json!({}))
        }
        // 새 버전이 공용 이름을 이어받는다. 이쪽은 새 연결을 그만 받고, 지금 쥔 셸은 끝날 때까지 개인 파이프로 둔다.
        #[cfg(windows)]
        "retire" => {
            if let Some(shared) = SHARED.get() {
                shared.retire();
            }
            let elders: Vec<serde_json::Value> = ELDERS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .map(|(pipe, pid)| serde_json::json!({ "pipe": pipe, "pid": pid }))
                .collect();
            eprintln!("[pty-holder] 다음 버전에 공용 이름을 넘겼다 — 셸 {}개가 끝날 때까지 개인 파이프로 남는다", kasa_pty::kept_sessions().len());
            Ok(serde_json::json!({
                "pid": std::process::id(),
                "pipe": PRIVATE_NAME.get(),
                "elders": elders,
                "sessions": kasa_pty::kept_sessions().len(),
            }))
        }
        other => anyhow::bail!("unknown method {other}"),
    }
}

#[cfg(all(test, unix))]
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
                kasa_remote::remote::Held { shell: Some("/bin/sh".into()), shell_pid: None, tty: None, resume_token: None },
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

    fn spawned(mark: &str) -> (String, Arc<kasa_pty::PtySession>, u32) {
        let reply = handle(
            "spawn",
            &serde_json::json!({ "shell": "/bin/sh", "cols": 60, "rows": 10, "env": [["PS1", "$ "]] }),
            &serde_json::json!({}),
        )
        .unwrap();
        let id = reply["id"].as_str().unwrap().to_string();
        assert!(reply["resume_token"].is_string(), "앱 쪽 사본이 7577 보고를 함께 받으려면 토큰이 와야 한다");
        let session = kasa_pty::lookup_session(&id).unwrap();
        session.send_bytes(format!("MARK={mark}; echo before-$MARK\r").as_bytes()).unwrap();
        wait_for("셸 출력이 와야 한다", || session.visible_text(10).contains(&format!("before-{mark}")));
        let pid = session.shell_pid().unwrap();
        (id, session, pid)
    }

    fn export_once(
        path: &std::path::Path,
        sessions: Vec<(String, Arc<kasa_pty::PtySession>)>,
        api: Option<std::os::fd::RawFd>,
    ) -> std::thread::JoinHandle<anyhow::Result<usize>> {
        let listener = std::os::unix::net::UnixListener::bind(path).unwrap();
        std::thread::spawn(move || {
            let (stream, _) = listener.accept()?;
            let mut out = stream.try_clone()?;
            let mut reader = BufReader::new(stream);
            let mut request = String::new();
            reader.read_line(&mut request)?;
            export(&mut out, &mut reader, sessions, api)
        })
    }

    fn reaped(pid: u32) -> bool {
        (0..60).any(|_| {
            let mut status = 0;
            let done = unsafe { libc::waitpid(pid as i32, &mut status, libc::WNOHANG) } == pid as i32;
            if !done {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            done
        })
    }

    /// 버전 전환: 돌던 셸이 같은 pid·같은 변수로 새 버전에 넘어가고, 화면도 다음 출력 전부터 그대로다.
    #[test]
    fn handoff_moves_a_live_shell_and_its_screen_to_the_next_holder() {
        let (id, before, pid) = spawned("handoff-7");
        let dir = std::env::temp_dir().join(format!("kt-handoff-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("c.sock");
        let api = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let api_port = api.local_addr().unwrap().port();
        let old = export_once(&path, vec![(id.clone(), before.clone())], Some(std::os::fd::AsRawFd::as_raw_fd(&api)));
        let (n, mut ack, taken) = take_over_from(&path).unwrap();
        assert_eq!(n, 1);
        let taken = taken.expect("API 소켓도 넘어와야 한다");
        assert_eq!(taken.local_addr().unwrap().port(), api_port, "칸 환경의 API 주소가 그대로 맞으려면 같은 포트여야 한다");
        drop(api);
        let _client = std::net::TcpStream::connect(("127.0.0.1", api_port)).unwrap();
        assert!(taken.accept().is_ok(), "옛 쪽이 소켓을 닫아도 넘겨받은 쪽이 같은 포트로 받는다");
        writeln!(ack, "{}", serde_json::json!({ "method": "exported" })).unwrap();
        assert_eq!(old.join().unwrap().unwrap(), 1);
        let after = kasa_pty::lookup_session(&id).unwrap();
        assert!(!Arc::ptr_eq(&after, &before), "새 버전의 세션이 같은 id 를 이어야 한다");
        assert!(after.visible_text(10).contains("before-handoff-7"), "넘겨받은 화면이 다음 출력 전에도 있어야 한다");
        assert!(after.resume_token().is_some(), "7577 토큰도 넘어와야 한다");
        drop(before);
        after.send_bytes(b"echo after-$MARK-$$\r").unwrap();
        wait_for("같은 셸이 새 버전에서 답해야 한다", || after.visible_text(10).contains(&format!("after-handoff-7-{pid}")));
        handle("close", &serde_json::json!({ "id": id }), &serde_json::json!({})).unwrap();
        assert!(reaped(pid), "넘겨받은 셸도 close 로 끝나야 한다");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// 셸 화면을 실은 줄은 수 MB 까지 간다. 상대가 그 줄을 아직 읽는 동안에도 뒤따르는 fd 가 넘어가야 한다.
    #[test]
    fn descriptors_follow_a_line_longer_than_the_socket_buffer() {
        use std::io::Read;
        let long = format!("{}\n", "x".repeat(300_000));
        for slow in [true, false] {
            for _ in 0..12 {
                let (old, new) = std::os::unix::net::UnixStream::pair().unwrap();
                let sent = long.clone();
                let sender = std::thread::spawn(move || {
                    (&old).write_all(sent.as_bytes())?;
                    for _ in 0..3 {
                        send_fd(&old, 0)?;
                    }
                    std::io::Result::Ok(())
                });
                let line = if slow {
                    let (mut line, mut byte) = (Vec::new(), [0u8; 1]);
                    while byte[0] != b'\n' {
                        assert_eq!((&new).read(&mut byte).unwrap(), 1);
                        line.push(byte[0]);
                    }
                    line
                } else {
                    read_line_before_fd(&new).unwrap()
                };
                assert_eq!(line.len(), long.len(), "줄 너머를 삼키지 않는다");
                for _ in 0..3 {
                    recv_fd(&new).unwrap();
                }
                sender.join().unwrap().unwrap();
            }
        }
    }

    /// 받는 쪽이 자리를 잇지 못하면(답 없이 끊김) 옛 쪽이 같은 fd 로 셸을 도로 쥔다 — 셸도 화면도 잃지 않는다.
    #[test]
    fn a_failed_handoff_leaves_the_shell_with_the_old_holder() {
        let (id, before, pid) = spawned("stays-3");
        let dir = std::env::temp_dir().join(format!("kt-handoff-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("c.sock");
        let old = export_once(&path, vec![(id.clone(), before.clone())], None);
        let (_, ack, _) = take_over_from(&path).unwrap();
        // 받는 쪽이 죽은 것과 같다 — 그 프로세스의 세션은 읽지도, 소멸자를 돌리지도 않고 사라진다.
        let dead = kasa_pty::lookup_session(&id).unwrap();
        dead.stop_reader();
        dead.disarm_kill();
        std::thread::sleep(std::time::Duration::from_millis(400));
        drop(dead);
        drop(ack);
        assert!(old.join().unwrap().is_err());
        let kept = kasa_pty::lookup_session(&id).unwrap();
        assert!(!Arc::ptr_eq(&kept, &before));
        drop(before);
        assert!(kept.visible_text(10).contains("before-stays-3"));
        kept.send_bytes(b"echo still-$MARK-$$\r").unwrap();
        wait_for("옛 쪽이 같은 셸을 계속 쥐어야 한다", || kept.visible_text(10).contains(&format!("still-stays-3-{pid}")));
        handle("close", &serde_json::json!({ "id": id }), &serde_json::json!({})).unwrap();
        assert!(reaped(pid));
        let _ = std::fs::remove_dir_all(dir);
    }

    fn attach_stream(pane: &str, id: &str, cols: u16, rows: u16) -> Arc<kasa_pty::PtySession> {
        let (app, holder) = std::os::unix::net::UnixStream::pair().unwrap();
        std::thread::spawn(move || serve(holder, &serde_json::json!({})));
        let process =
            kasa_remote::remote::Held { shell: Some("/bin/sh".into()), shell_pid: None, tty: None, resume_token: None };
        super::super::attach_over(app, pane, id, cols, rows, &process).unwrap().expect("이 쥐는 프로세스는 attach 를 안다")
    }

    #[test]
    fn a_stream_attached_pane_types_straight_into_the_pty_and_survives_a_detach() {
        let reply = handle(
            "spawn",
            &serde_json::json!({
                "shell": "/bin/sh", "cols": 60, "rows": 10,
                "env": [["KASATERM_PANE_ID", "%93"], ["PS1", "$ "]],
            }),
            &serde_json::json!({}),
        )
        .unwrap();
        let id = reply["id"].as_str().unwrap().to_string();
        let held = kasa_pty::lookup_session(&id).unwrap();
        let pane = attach_stream("%93", &id, 70, 12);
        assert_eq!(held.size(), (70, 12), "쥐는 쪽이 앱 칸 크기로 먼저 접는다");
        assert_eq!(pane.size(), (70, 12), "그 크기의 화면으로 시작한다");
        pane.send_bytes(b"echo pane=$KASATERM_PANE_ID\r").unwrap();
        wait_for("키가 PTY 에 바로 가고 출력이 소켓으로 온다", || pane.visible_text(12).contains("pane=%93"));
        pane.resize(50, 8).unwrap();
        wait_for("앱이 접은 크기를 쥐는 쪽이 따른다", || held.size() == (50, 8));

        drop(pane);
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(kasa_pty::kept_sessions().contains(&id), "앱이 떨어져도 셸은 산다");
        held.send_bytes(b"echo while-away\r").unwrap();
        let again = attach_stream("%93", &id, 50, 8);
        wait_for("다시 붙으면 떨어진 사이의 출력까지 화면으로 받는다", || {
            let text = again.visible_text(8);
            text.contains("pane=%93") && text.contains("while-away")
        });
        again.terminate_local();
        wait_for("닫으면 쥐는 쪽 셸이 끝난다", || !kasa_pty::kept_sessions().contains(&id));
        wait_for("셸이 끝나면 붙은 칸도 끝을 받는다", || again.output_closed());
    }

    #[test]
    fn an_old_holder_without_attach_falls_back_to_the_websocket() {
        let (app, holder) = std::os::unix::net::UnixStream::pair().unwrap();
        std::thread::spawn(move || {
            let mut line = String::new();
            let mut reader = BufReader::new(holder.try_clone().unwrap());
            reader.read_line(&mut line).unwrap();
            writeln!(&holder, "{}", serde_json::json!({ "ok": false, "error": "unknown method attach" })).unwrap();
        });
        let process = kasa_remote::remote::Held { shell: None, shell_pid: None, tty: None, resume_token: None };
        assert!(super::super::attach_over(app, "%94", "held-x", 80, 24, &process).unwrap().is_none());
    }
}

#[cfg(all(test, windows))]
#[path = "holder_windows_tests.rs"]
mod windows_tests;
