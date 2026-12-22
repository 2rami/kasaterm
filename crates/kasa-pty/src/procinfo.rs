//! 남의 프로세스 argv·환경 — macOS 는 커널(`KERN_PROCARGS2`)에 바로 묻는다.
//!
//! `ps` 를 띄우던 자리다. board(`/term/panes`)는 pane 마다 환경을 한 번, 명령줄 표를 한 번 읽는데,
//! 그게 폴 하나에 `ps` 를 pane 수만큼 낳아 응답 178ms 의 절반 가까이를 먹었다(2026-10-02 `sample`
//! 실측 — 폰 허브가 목록을 받을 때마다 이 값을 기다린다). `ps` 도 같은 sysctl 을 부르므로 답이 같다.
//! 커널이 환경을 빼고 주는 것도 같다 — 플랫폼 바이너리(`/bin/zsh`·`/bin/sleep`)의 환경은 `ps` 에도
//! 안 보인다. 커널이 거절하면(이미 죽었거나 남의 프로세스) 예전 `ps` 길로 간다.

#[cfg(target_os = "macos")]
fn procargs(pid: u32) -> Option<(Vec<String>, Vec<String>)> {
    with_procargs(pid, parse_procargs)
}

/// `KERN_PROCARGS2` 를 스레드마다 하나인 버퍼에 받아 `read` 에 넘긴다. 커널이 거절하면 `None`.
#[cfg(target_os = "macos")]
fn with_procargs<R>(pid: u32, read: impl FnOnce(&[u8]) -> Option<R>) -> Option<R> {
    use std::cell::RefCell;
    use std::sync::OnceLock;

    static ARGMAX: OnceLock<usize> = OnceLock::new();
    let argmax = *ARGMAX.get_or_init(|| {
        let mut mib = [libc::CTL_KERN, libc::KERN_ARGMAX];
        let mut value: libc::c_int = 0;
        let mut size = std::mem::size_of::<libc::c_int>();
        let ok = unsafe {
            libc::sysctl(
                mib.as_mut_ptr(),
                2,
                (&mut value as *mut libc::c_int).cast(),
                &mut size,
                std::ptr::null_mut(),
                0,
            )
        } == 0;
        if ok && value > 0 { value as usize } else { 1 << 20 }
    });
    thread_local! {
        static BUF: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    }
    BUF.with(|buf| {
        let mut buf = buf.borrow_mut();
        buf.resize(argmax, 0);
        let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid as libc::c_int];
        let mut size = buf.len();
        let ok = unsafe {
            libc::sysctl(mib.as_mut_ptr(), 3, buf.as_mut_ptr().cast(), &mut size, std::ptr::null_mut(), 0)
        } == 0;
        if !ok {
            return None;
        }
        read(&buf[..size.min(buf.len())])
    })
}

/// `KERN_PROCARGS2` 의 모양: `argc(i32)` · 실행 경로 · NUL 채움 · argv 들 · 환경 들(빈 문자열에서 끝).
#[cfg(any(target_os = "macos", test))]
fn parse_procargs(raw: &[u8]) -> Option<(Vec<String>, Vec<String>)> {
    let argc = i32::from_ne_bytes(raw.get(..4)?.try_into().ok()?);
    let rest = raw.get(4..)?;
    let rest = &rest[rest.iter().position(|&b| b == 0)?..];
    let rest = &rest[rest.iter().position(|&b| b != 0)?..];
    let mut parts = rest.split(|&b| b == 0);
    let argv = (0..argc.max(0))
        .map(|_| parts.next().map(|s| String::from_utf8_lossy(s).into_owned()))
        .collect::<Option<Vec<_>>>()?;
    let env = parts
        .take_while(|s| !s.is_empty())
        .map(|s| String::from_utf8_lossy(s).into_owned())
        .collect();
    Some((argv, env))
}

/// argv[0] 만 — 프로세스 표가 이름을 뽑는 자리라 환경까지 펼칠 필요가 없다.
#[cfg(any(target_os = "macos", test))]
fn parse_argv0(raw: &[u8]) -> Option<String> {
    let argc = i32::from_ne_bytes(raw.get(..4)?.try_into().ok()?);
    if argc < 1 {
        return None;
    }
    let rest = raw.get(4..)?;
    let rest = &rest[rest.iter().position(|&b| b == 0)?..];
    let rest = &rest[rest.iter().position(|&b| b != 0)?..];
    let first = rest.split(|&b| b == 0).next()?;
    Some(String::from_utf8_lossy(first).into_owned())
}

/// `ps -o comm=` 한 칸을 표 이름으로 — 공백을 하나로 접고 마지막 경로 조각만 남긴다.
#[cfg(unix)]
pub(crate) fn comm_name(comm: &str) -> String {
    let comm = comm.split_whitespace().collect::<Vec<_>>().join(" ");
    let path = std::path::Path::new(&comm);
    if is_claude_release(path) {
        return "claude".to_string();
    }
    path.file_name().and_then(|s| s.to_str()).unwrap_or(&comm).to_string()
}

/// Claude Code 설치본의 실제 실행 파일(`…/claude/versions/2.1.346`). 사람이 치는 `claude` 는 이것을 가리키는
/// 링크라 이름이 `claude` 로 남지만, Agent 도구의 팀원은 리더가 제 실행 파일 경로를 그대로 띄워 이름이 버전 번호다 —
/// 그대로 두면 하네스 판정이 팀원 칸을 셸로 보고 보드·미니맵에서 claude 를 놓친다(2026-12-14 팀원 칸 셋).
#[cfg(unix)]
fn is_claude_release(path: &std::path::Path) -> bool {
    fn name(p: Option<&std::path::Path>) -> Option<&str> {
        p?.file_name()?.to_str()
    }
    let versions = path.parent();
    name(versions) == Some("versions")
        && name(versions.and_then(|v| v.parent())) == Some("claude")
        && name(Some(path)).is_some_and(|v| v.starts_with(|c: char| c.is_ascii_digit()) && v.contains('.'))
}

/// 프로세스 표(pid, ppid, 이름)를 커널에 바로 묻는다 — `ps -A -o pid=,ppid=,comm=` 를 띄우던 자리.
///
/// `ps` 한 번이 프로세스 1,600개 남짓인 기계에서 CPU 68ms 였고, 렌더가 300ms 캐시로 부르는 데다
/// 프로세스 표가 필요한 자리마다 따로 불러 초당 여러 번 떴다(2026-10-06 실측, 학생 12명 작업 중
/// 초당 8번 이상). 같은 일을 프로세스 안에서 하면 10ms 남짓이다 — 비싼 것은 `ps` 의 fork·exec 가
/// 아니라 프로세스마다 argv 를 복사해 오는 커널 일이라, 그것은 **내 프로세스에만** 한다.
///
/// 이름 규칙은 `ps` 의 `comm` 과 같다: 내 프로세스는 argv[0] 의 마지막 조각(`node` 가 제목을
/// `npm run dev` 로 바꾸면 그것)이고 실측으로 내 프로세스 824개가 전부 일치했다. 남의
/// 프로세스는 커널이 argv 를 안 주므로 실행 파일 경로, 그것도 없으면 커널이 아는 짧은 이름이다.
/// 커널이 아예 답을 안 하는 남의 시스템 프로세스는 표에서 빠진다(학생·셸·도구는 전부 내 것이다).
#[cfg(target_os = "macos")]
pub(crate) fn process_table() -> Option<Vec<(u32, u32, String)>> {
    use std::time::Instant;
    let count = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
    if count <= 0 {
        return None;
    }
    // 두 번 묻는 사이에 생긴 프로세스 몫으로 여유를 둔다.
    let mut pids = vec![0 as libc::c_int; count as usize + 64];
    let bytes = (pids.len() * std::mem::size_of::<libc::c_int>()) as libc::c_int;
    let count = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
    if count <= 0 {
        return None;
    }
    pids.truncate(count as usize);
    let me = unsafe { libc::getuid() };
    let mut path = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let mut out = Vec::with_capacity(pids.len());
    let now = Instant::now();
    let mut known = ARGV0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut kept = std::collections::HashMap::with_capacity(known.len());
    for pid in pids {
        if pid <= 0 {
            continue;
        }
        let mut info: libc::proc_bsdshortinfo = unsafe { std::mem::zeroed() };
        let size = std::mem::size_of::<libc::proc_bsdshortinfo>() as libc::c_int;
        let got = unsafe {
            libc::proc_pidinfo(pid, libc::PROC_PIDT_SHORTBSDINFO, 0, (&mut info as *mut libc::proc_bsdshortinfo).cast(), size)
        };
        if got != size {
            continue;
        }
        let own = (info.pbsi_uid == me)
            .then(|| {
                let prev = known
                    .remove(&(pid as u32))
                    .filter(|k: &Argv0| k.ppid == info.pbsi_ppid && k.comm == info.pbsi_comm);
                let first_seen = prev.as_ref().map_or(now, |k| k.first_seen);
                let settled = |k: &Argv0| {
                    now.duration_since(k.first_seen) >= ARGV0_YOUNG && now.duration_since(k.read_at) < ARGV0_RECHECK
                };
                let (name, read_at) = match prev.filter(settled) {
                    Some(k) => (k.name, k.read_at),
                    None => (with_procargs(pid as u32, parse_argv0), now),
                };
                kept.insert(
                    pid as u32,
                    Argv0 { ppid: info.pbsi_ppid, comm: info.pbsi_comm, first_seen, read_at, name: name.clone() },
                );
                name
            })
            .flatten();
        let name = own.or_else(|| {
            let n = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
            (n > 0).then(|| String::from_utf8_lossy(&path[..n as usize]).into_owned())
        });
        let name = match name {
            Some(name) => comm_name(&name),
            None => {
                let raw: Vec<u8> = info.pbsi_comm.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
                String::from_utf8_lossy(&raw).into_owned()
            }
        };
        out.push((pid as u32, info.pbsi_ppid, name));
    }
    *known = kept;
    Some(out)
}

/// 내 프로세스의 argv[0] 을 pid 마다 기억한다. 표는 렌더가 300ms 마다, 다른 기기의 기기 스냅샷은 요청마다
/// 새로 뜨는데, 그때마다 내 프로세스 전부(실측 800여 개)의 argv·환경을 `KERN_PROCARGS2` 로 복사해 왔다 — 맥북
/// 표본(2026-11-18, 칸 13)에서 표 갱신 스레드·tokio 일꾼의 `__sysctl` 이 그것이었다.
///
/// `node` 처럼 뜬 직후 제목을 바꾸는 것이 있어 처음 본 지 [`ARGV0_YOUNG`] 안에는 매번 읽고, 그 뒤로는
/// [`ARGV0_RECHECK`] 마다 읽는다. 실행 파일(comm)이나 부모가 바뀌면(exec·pid 재사용) 그 자리에서 다시 읽는다.
#[cfg(target_os = "macos")]
struct Argv0 {
    ppid: u32,
    comm: [libc::c_char; libc::MAXCOMLEN],
    first_seen: std::time::Instant,
    read_at: std::time::Instant,
    name: Option<String>,
}

#[cfg(target_os = "macos")]
const ARGV0_YOUNG: std::time::Duration = std::time::Duration::from_secs(2);

#[cfg(target_os = "macos")]
const ARGV0_RECHECK: std::time::Duration = std::time::Duration::from_secs(5);

#[cfg(target_os = "macos")]
static ARGV0: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<u32, Argv0>>> =
    std::sync::LazyLock::new(Default::default);

/// pid 의 명령줄(argv 를 공백으로 이은 것, `ps -o args=` 와 같은 모양).
pub fn process_cmdline(pid: u32) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        if let Some((argv, _)) = procargs(pid) {
            let line = argv.join(" ");
            return (!line.trim().is_empty()).then_some(line);
        }
        // 내 프로세스를 커널이 거절했다면 이미 죽은 것이다 — `ps` 표를 떠 봐야 같은 답이다.
        if !foreign(pid) {
            return None;
        }
    }
    crate::state::process_cmdline(pid)
}

/// 살아 있는 남의 프로세스인가(커널이 argv 를 안 주는 쪽).
#[cfg(target_os = "macos")]
fn foreign(pid: u32) -> bool {
    let mut info: libc::proc_bsdshortinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdshortinfo>() as libc::c_int;
    let got = unsafe {
        libc::proc_pidinfo(pid as libc::c_int, libc::PROC_PIDT_SHORTBSDINFO, 0, (&mut info as *mut libc::proc_bsdshortinfo).cast(), size)
    };
    got == size && info.pbsi_uid != unsafe { libc::getuid() }
}

/// pid 의 제어 터미널이 `tty`(칸의 짧은 이름, `ttys004`)인가. 판정을 못 하면 `None`.
///
/// 칸의 환경을 물려받은 채 다른 터미널(tmux 등)에서 뜬 하네스를 가른다 — 프로세스 조상으로는
/// 못 가른다. tmux 서버는 launchd 아래로 떨어져 나가 그 아래 claude 가 칸 하네스의 자손이 아니다.
pub fn runs_on_tty(pid: u32, tty: &str) -> Option<bool> {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::fs::MetadataExt;
        let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
        let got = unsafe {
            libc::proc_pidinfo(pid as libc::c_int, libc::PROC_PIDTBSDINFO, 0, (&mut info as *mut libc::proc_bsdinfo).cast(), size)
        };
        if got != size {
            return None;
        }
        let dev = std::fs::metadata(format!("/dev/{tty}")).ok()?.rdev();
        Some(u64::from(info.e_tdev) == dev)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (pid, tty);
        None
    }
}

/// 여러 환경 변수를 한 번에. 빈 값은 없는 것으로 친다.
pub fn process_env_vars(pid: u32, keys: &[&str]) -> std::collections::HashMap<String, String> {
    #[cfg(target_os = "macos")]
    if let Some((_, env)) = procargs(pid) {
        return env
            .iter()
            .filter_map(|kv| kv.split_once('='))
            .filter(|(k, v)| !v.is_empty() && keys.contains(k))
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
    }
    crate::state::process_env_vars(pid, keys)
}

pub fn process_env_var(pid: u32, key: &str) -> Option<String> {
    process_env_vars(pid, &[key]).remove(key)
}

/// 프로세스 하나의 짧은 신원 — 재시작 복원이 보고의 주인과 칸의 전경 작업을 가릴 때 쓴다.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProcBrief {
    pub ppid: u32,
    /// 주인 uid. 모르는 플랫폼(Windows)은 None.
    pub uid: Option<u32>,
    /// 시작 시각(플랫폼 단위 그대로). 같은 pid 를 다른 프로세스가 물려받았는지 가른다.
    pub started: Option<u64>,
    /// 커널이 아는 짧은 실행 이름.
    pub name: String,
    pub pgid: Option<u32>,
    /// 이 프로세스가 붙은 터미널의 전경 프로세스 묶음.
    pub tpgid: Option<u32>,
}

#[cfg(target_os = "macos")]
pub fn proc_brief(pid: u32) -> Option<ProcBrief> {
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    let got = unsafe {
        libc::proc_pidinfo(pid as libc::c_int, libc::PROC_PIDTBSDINFO, 0, (&mut info as *mut libc::proc_bsdinfo).cast(), size)
    };
    if got != size {
        return None;
    }
    let raw: Vec<u8> = info.pbi_comm.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
    Some(ProcBrief {
        ppid: info.pbi_ppid,
        uid: Some(info.pbi_uid),
        started: Some(info.pbi_start_tvsec.saturating_mul(1_000_000).saturating_add(info.pbi_start_tvusec)),
        name: String::from_utf8_lossy(&raw).into_owned(),
        pgid: Some(info.pbi_pgid),
        tpgid: (info.e_tpgid > 0).then_some(info.e_tpgid),
    })
}

#[cfg(target_os = "linux")]
pub fn proc_brief(pid: u32) -> Option<ProcBrief> {
    use std::os::unix::fs::MetadataExt;
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let (open, close) = (stat.find('(')?, stat.rfind(')')?);
    // 괄호 뒤는 3번째 칸(상태)부터다 — ppid 4, pgrp 5, tpgid 8, starttime 22.
    let rest: Vec<&str> = stat.get(close + 1..)?.split_whitespace().collect();
    Some(ProcBrief {
        ppid: rest.get(1)?.parse().ok()?,
        uid: Some(std::fs::metadata(format!("/proc/{pid}")).ok()?.uid()),
        started: rest.get(19).and_then(|s| s.parse().ok()),
        name: stat.get(open + 1..close)?.to_string(),
        pgid: rest.get(2).and_then(|s| s.parse().ok()),
        tpgid: rest.get(5).and_then(|s| s.parse::<i64>().ok()).filter(|v| *v > 0).map(|v| v as u32),
    })
}

#[cfg(windows)]
pub fn proc_brief(pid: u32) -> Option<ProcBrief> {
    let (_, ppid, name) = crate::state::fresh_process_table().into_iter().find(|(p, _, _)| *p == pid)?;
    Some(ProcBrief { ppid, name, ..ProcBrief::default() })
}

#[cfg(all(unix, not(any(target_os = "macos", target_os = "linux"))))]
pub fn proc_brief(_pid: u32) -> Option<ProcBrief> {
    None
}

/// pid 의 argv 를 낱낱으로. 모르는 플랫폼(Windows 는 명령줄이 한 줄뿐이다)은 None.
pub fn process_argv(pid: u32) -> Option<Vec<String>> {
    #[cfg(target_os = "macos")]
    {
        procargs(pid).map(|(argv, _)| argv).filter(|argv| !argv.is_empty())
    }
    #[cfg(target_os = "linux")]
    {
        let raw = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
        let raw = raw.strip_suffix(&[0]).unwrap_or(&raw);
        let argv: Vec<String> = raw.split(|&b| b == 0).map(|s| String::from_utf8_lossy(s).into_owned()).collect();
        (!raw.is_empty()).then_some(argv)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        let _ = pid;
        None
    }
}

/// pid 가 아직 살아 있나. 0 은 늘 거짓이다 — 유닉스 `kill(0, 0)` 은 내 프로세스 묶음 전체에 묻는 꼴이라 참이 된다.
pub fn pid_alive(pid: u32) -> bool {
    pid != 0 && !wait_exit(pid, std::time::Duration::ZERO)
}

/// pid 가 끝나기를 `timeout` 까지 기다린다. 끝났거나 처음부터 없었으면 참.
#[cfg(unix)]
pub fn wait_exit(pid: u32, timeout: std::time::Duration) -> bool {
    let deadline = std::time::Instant::now() + timeout;
    // SAFETY: 신호 0 은 보내지 않고 존재만 묻는다.
    while unsafe { libc::kill(pid as libc::pid_t, 0) } == 0 {
        if std::time::Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    true
}

/// 종료 코드로 살았나를 보면 259(STILL_ACTIVE)로 끝난 프로세스가 산 것으로 읽힌다 — 핸들의 신호 상태가 정본이다.
#[cfg(windows)]
pub fn wait_exit(pid: u32, timeout: std::time::Duration) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ACCESS_DENIED, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
    let ms = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX - 1);
    unsafe {
        let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if handle.is_null() {
            // 남의 권한 프로세스는 열리지 않을 뿐 살아 있다. 없는 pid 는 ERROR_INVALID_PARAMETER 다.
            return GetLastError() != ERROR_ACCESS_DENIED;
        }
        let waited = WaitForSingleObject(handle, ms);
        CloseHandle(handle);
        waited != WAIT_TIMEOUT
    }
}

/// 프로세스가 끝나기를 기다릴 핸들. 띄운 자리에서 바로 잡아야 한다 — 기다릴 스레드에서 열면 그 사이
/// 끝난 pid 를 다른 프로세스가 물려받아 엉뚱한 것을 기다릴 수 있다.
#[cfg(windows)]
pub(crate) struct ExitWait(isize);

#[cfg(windows)]
impl ExitWait {
    pub(crate) fn open(pid: u32) -> Option<Self> {
        use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE};
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        (!handle.is_null()).then_some(Self(handle as isize))
    }

    pub(crate) fn wait(self) {
        use windows_sys::Win32::System::Threading::{WaitForSingleObject, INFINITE};
        unsafe { WaitForSingleObject(self.0 as _, INFINITE) };
    }
}

#[cfg(windows)]
impl Drop for ExitWait {
    fn drop(&mut self) {
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0 as _) };
    }
}

/// pid 하나를 곧바로 끝낸다(자식은 건드리지 않는다). 곱게 끄기가 실패했고 사람이 강행을 고른 뒤에만 부른다.
pub fn terminate_pid(pid: u32) -> std::io::Result<()> {
    if pid == 0 {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "pid 0"));
    }
    #[cfg(unix)]
    {
        // SAFETY: 대상 pid 하나에만 보낸다.
        if unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) } == 0 {
            Ok(())
        } else {
            Err(std::io::Error::last_os_error())
        }
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::CloseHandle;
        use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
        unsafe {
            let handle = OpenProcess(PROCESS_TERMINATE, 0, pid);
            if handle.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let ok = TerminateProcess(handle, 1) != 0;
            let err = std::io::Error::last_os_error();
            CloseHandle(handle);
            if ok { Ok(()) } else { Err(err) }
        }
    }
}

/// 칸 ConPTY 가 동봉 OpenConsole 인가 — 호스트 앱이 칸을 열기 전에 그 `conpty.dll` 을 실어 둔다. 시스템 ConPTY 는
/// kernel32 안이라 이 이름의 모듈이 없다. 동봉 버전만 kitty 그림(APC)을 칸 밖으로 그대로 넘긴다.
pub fn bundled_conpty_loaded() -> bool {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        let name: Vec<u16> = "conpty.dll".encode_utf16().chain(Some(0)).collect();
        !unsafe { GetModuleHandleW(name.as_ptr()) }.is_null()
    }
    #[cfg(not(windows))]
    false
}

/// `pids` 가 지금 열어 둔 디스크 파일들 — `lsof -p` 의 Windows 버전. 시스템 핸들 표를 한 번 떠서 그 pid 들의
/// 핸들만 이쪽으로 복제해 경로를 묻는다. 파이프·콘솔 핸들은 이름을 묻다 멎을 수 있어 디스크 파일만 묻는다.
/// 같은 사용자 프로세스만 열린다(PROCESS_DUP_HANDLE).
#[cfg(windows)]
pub fn open_files(pids: &[u32]) -> Vec<std::path::PathBuf> {
    use std::ffi::c_void;
    use windows_sys::Wdk::System::SystemInformation::NtQuerySystemInformation;
    use windows_sys::Win32::Foundation::{CloseHandle, DuplicateHandle, DUPLICATE_SAME_ACCESS, HANDLE};
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileType, GetFinalPathNameByHandleW, FILE_NAME_NORMALIZED, FILE_TYPE_DISK,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcess, PROCESS_DUP_HANDLE};
    const SYSTEM_EXTENDED_HANDLE_INFORMATION: i32 = 64;
    const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;
    // SYSTEM_HANDLE_TABLE_ENTRY_INFO_EX — windows-sys 에 없어 공개 배치대로 적는다.
    #[repr(C)]
    struct Entry {
        object: *mut c_void,
        pid: usize,
        handle: usize,
        access: u32,
        trace: u16,
        type_index: u16,
        attributes: u32,
        reserved: u32,
    }
    let mut out = Vec::new();
    let processes: Vec<(u32, HANDLE)> = pids
        .iter()
        .filter_map(|&pid| {
            let handle = unsafe { OpenProcess(PROCESS_DUP_HANDLE, 0, pid) };
            (!handle.is_null()).then_some((pid, handle))
        })
        .collect();
    if processes.is_empty() {
        return out;
    }
    // 머리(개수·예약 두 칸) 뒤에 항목이 이어진다. u64 로 잡아 머리·항목을 정렬된 채 읽는다.
    let mut buf: Vec<u64> = vec![0; 1 << 19];
    let filled = loop {
        let mut need = 0u32;
        let status = unsafe {
            NtQuerySystemInformation(
                SYSTEM_EXTENDED_HANDLE_INFORMATION,
                buf.as_mut_ptr().cast(),
                (buf.len() * 8) as u32,
                &mut need,
            )
        };
        if status == STATUS_INFO_LENGTH_MISMATCH && buf.len() < (64 << 20) {
            buf = vec![0; (need as usize / 8 + 4096).max(buf.len() * 2)];
            continue;
        }
        break status >= 0;
    };
    if filled {
        let count = (buf[0] as usize).min((buf.len() - 2) * 8 / std::mem::size_of::<Entry>());
        let entries = unsafe { std::slice::from_raw_parts(buf.as_ptr().add(2).cast::<Entry>(), count) };
        for entry in entries {
            let Some(&(_, process)) = processes.iter().find(|(pid, _)| *pid as usize == entry.pid) else {
                continue;
            };
            unsafe {
                let mut dup: HANDLE = std::ptr::null_mut();
                if DuplicateHandle(process, entry.handle as HANDLE, GetCurrentProcess(), &mut dup, 0, 0, DUPLICATE_SAME_ACCESS) == 0 {
                    continue;
                }
                if GetFileType(dup) == FILE_TYPE_DISK {
                    let mut name = [0u16; 1024];
                    let n = GetFinalPathNameByHandleW(dup, name.as_mut_ptr(), name.len() as u32, FILE_NAME_NORMALIZED) as usize;
                    if n > 0 && n < name.len() {
                        let path = String::from_utf16_lossy(&name[..n]);
                        let path = match path.strip_prefix(r"\\?\UNC\") {
                            Some(rest) => format!(r"\\{rest}"),
                            None => path.strip_prefix(r"\\?\").map(str::to_string).unwrap_or(path),
                        };
                        out.push(std::path::PathBuf::from(path));
                    }
                }
                CloseHandle(dup);
            }
        }
    }
    for (_, handle) in processes {
        unsafe { CloseHandle(handle) };
    }
    out
}

#[cfg(all(test, windows))]
mod open_file_tests {
    /// 이 시험 프로세스가 연 파일이 제 핸들 목록에 경로째로 나온다 — 한글·공백 이름도.
    #[test]
    fn a_process_lists_the_files_it_holds_open() {
        let dir = std::env::temp_dir().join(format!("kasa-open-files-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("rollout 기록.jsonl");
        let held = std::fs::File::create(&path).unwrap();
        let open = super::open_files(&[std::process::id()]);
        let want = std::fs::canonicalize(&path).unwrap();
        let want = want.to_string_lossy();
        let want = want.strip_prefix(r"\\?\").unwrap_or(&want).to_lowercase();
        assert!(open.iter().any(|p| p.to_string_lossy().to_lowercase() == want), "{want} not in {open:?}");
        drop(held);
        assert!(super::open_files(&[u32::MAX]).is_empty(), "열 수 없는 pid 는 빈 목록");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(argc: i32, body: &[u8]) -> Vec<u8> {
        let mut v = argc.to_ne_bytes().to_vec();
        v.extend_from_slice(body);
        v
    }

    #[test]
    fn parse_skips_exec_path_padding_and_stops_at_env_end() {
        let r = raw(2, b"/bin/sleep\0\0\0\0sleep\0300\0A=1\0KASA_X=\xea\xb0\x80\0\0junk\0");
        let (argv, env) = parse_procargs(&r).unwrap();
        assert_eq!(argv, ["sleep", "300"]);
        assert_eq!(env, ["A=1", "KASA_X=가"]);
    }

    #[test]
    fn parse_refuses_truncated_argv() {
        assert!(parse_procargs(&raw(3, b"/bin/x\0\0x\0")).is_none());
        assert!(parse_procargs(&[1, 0]).is_none());
    }

    /// 커널 길이 `ps` 와 같은 답을 내는가. 대조 상대는 이 시험 프로세스 자신이다 — `/bin/sleep` 같은
    /// 플랫폼 바이너리는 환경이 양쪽 다 안 보여 비교가 안 된다.
    #[cfg(target_os = "macos")]
    #[test]
    fn matches_ps_for_this_process() {
        let pid = std::process::id();
        let keys = ["CARGO_PKG_NAME", "HOME", "PATH", "KASA_PROCINFO_ABSENT"];
        let native = process_env_vars(pid, &keys);
        assert_eq!(native, crate::state::process_env_vars(pid, &keys));
        assert_eq!(native.get("CARGO_PKG_NAME").map(String::as_str), Some("kasa-pty"));
        assert!(!native.contains_key("KASA_PROCINFO_ABSENT"));
        let ps_args = std::process::Command::new("ps")
            .args(["-p", &pid.to_string(), "-o", "args="])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
        assert_eq!(process_cmdline(pid), ps_args);
    }

    #[test]
    fn argv0_is_the_first_argument_not_the_exec_path() {
        let r = raw(2, b"/opt/homebrew/bin/node\0\0\0npm run dev\0--x\0A=1\0\0");
        assert_eq!(parse_argv0(&r).as_deref(), Some("npm run dev"));
        assert!(parse_argv0(&raw(0, b"/bin/x\0\0")).is_none());
    }

    /// `comm_name` 은 유닉스 프로세스 표만 쓴다 — 윈도우엔 함수가 없어 시험도 유닉스에서만 돈다.
    #[cfg(unix)]
    #[test]
    fn comm_name_keeps_the_last_path_piece() {
        assert_eq!(comm_name("/Users/k/.local/bin/claude"), "claude");
        assert_eq!(comm_name("postgres: checkpointer "), "postgres: checkpointer");
    }

    #[cfg(unix)]
    #[test]
    fn claude_release_binary_is_named_claude() {
        assert_eq!(comm_name("/Users/k/.local/share/claude/versions/2.1.346"), "claude");
        assert_eq!(comm_name("/opt/app/versions/2.1.346"), "2.1.346");
        assert_eq!(comm_name("/Users/k/.local/share/claude/versions/latest"), "latest");
    }

    /// 커널 표가 `ps -A -o pid=,ppid=,comm=` 와 같은 답을 내는가 — 내 프로세스 전부를 견준다.
    /// 두 표를 뜨는 사이에 생기고 죽는 것이 있어 둘 다에 있는 pid 만 본다.
    #[cfg(target_os = "macos")]
    #[test]
    fn table_matches_ps_for_own_processes() {
        let mut child = std::process::Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let native = process_table().expect("kernel table");
        let ps = std::process::Command::new("ps").args(["-A", "-o", "pid=,ppid=,comm="]).output().unwrap();
        let _ = child.kill();
        let _ = child.wait();
        let me = std::process::id();
        let sleep = native.iter().find(|(pid, _, _)| *pid == child.id()).expect("child in table");
        assert_eq!((sleep.1, sleep.2.as_str()), (me, "sleep"));
        let native: std::collections::HashMap<u32, (u32, String)> =
            native.into_iter().map(|(pid, ppid, name)| (pid, (ppid, name))).collect();
        let (mut same, mut differ) = (0, Vec::new());
        for line in String::from_utf8_lossy(&ps.stdout).lines() {
            let mut parts = line.split_whitespace();
            let (Some(pid), Some(ppid)) = (parts.next().and_then(|x| x.parse::<u32>().ok()), parts.next().and_then(|x| x.parse::<u32>().ok())) else {
                continue;
            };
            let Some((n_ppid, n_name)) = native.get(&pid) else { continue };
            if procargs(pid).is_none() {
                continue;
            }
            let want = comm_name(&parts.collect::<Vec<_>>().join(" "));
            if (*n_ppid, n_name.as_str()) == (ppid, want.as_str()) {
                same += 1;
            } else {
                differ.push((pid, want, n_name.clone()));
            }
        }
        assert!(same > 10, "too few own processes compared: {same}");
        assert!(differ.len() * 100 <= same, "names differ from ps: {differ:?}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn dead_pid_reads_nothing() {
        let mut child = std::process::Command::new("/usr/bin/true").spawn().unwrap();
        let pid = child.id();
        child.wait().unwrap();
        assert!(procargs(pid).is_none());
        assert!(process_env_vars(pid, &["PATH"]).is_empty());
    }

    /// argv[0] 을 기억한 뒤에도 새로 뜬 프로세스는 다음 표에 제 이름으로 선다.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_remembered_table_still_shows_a_new_process_by_name() {
        process_table().expect("kernel table");
        let mut child = std::process::Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let table = process_table().expect("kernel table");
        let row = table.iter().find(|(pid, _, _)| *pid == child.id()).cloned();
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(row.map(|(_, _, name)| name).as_deref(), Some("sleep"));
        let gone = process_table().expect("kernel table");
        assert!(!gone.iter().any(|(pid, _, _)| *pid == child.id()), "죽은 프로세스는 표에서 빠진다");
    }

    /// 처음 뜰 때와 기억한 뒤의 값 — 손으로 돌린다(`cargo test -p kasa-pty --lib process_table_cost -- --ignored --nocapture`).
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn process_table_cost_cold_and_remembered() {
        super::ARGV0.lock().unwrap().clear();
        let started = std::time::Instant::now();
        let count = process_table().expect("kernel table").len();
        let cold = started.elapsed();
        std::thread::sleep(super::ARGV0_YOUNG);
        let started = std::time::Instant::now();
        for _ in 0..10 {
            std::hint::black_box(process_table());
        }
        let remembered = started.elapsed() / 10;
        eprintln!("processes {count}: every argv read {cold:?} · remembered {remembered:?}");
    }
}
