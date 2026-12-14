//! 입력 파이프를 다른 프로세스에 넘길 수 있는 ConPTY. portable-pty 의 ConPTY 는 입력 파이프를 `Box<dyn Write>`
//! 로만 내줘서 그 핸들을 꺼낼 길이 없다. 쥐는 프로세스(`HostPolicy::shared_input`)는 붙은 앱이 그 파이프에 키를
//! 바로 쓰도록 `DuplicateHandle` 로 넘겨야 해서, 의사 콘솔·파이프·셸 띄우기를 여기서 직접 한다. 셸을 띄우는 규칙
//! (실행 파일 찾기·인자 따옴표·환경 블록·폴더)은 portable-pty 의 Windows 길과 같게 맞췄다 — 같은 `CommandBuilder`
//! 로 앱이 직접 쥔 칸과 같은 셸이 떠야 한다.

use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::{ensure, Context, Result};
use portable_pty::{Child, ChildKiller, CommandBuilder, ExitStatus, MasterPty, PtyPair, PtySize, PtySystem, SlavePty};
use windows_sys::Win32::Foundation::{
    CloseHandle, DuplicateHandle, GetLastError, DUPLICATE_SAME_ACCESS, HANDLE, INVALID_HANDLE_VALUE, STILL_ACTIVE,
    WAIT_OBJECT_0,
};
use windows_sys::Win32::System::Console::{COORD, HPCON};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CreateProcessW, DeleteProcThreadAttributeList, GetCurrentProcess, GetExitCodeProcess,
    InitializeProcThreadAttributeList, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
    CREATE_UNICODE_ENVIRONMENT, EXTENDED_STARTUPINFO_PRESENT, INFINITE, LPPROC_THREAD_ATTRIBUTE_LIST,
    PROCESS_INFORMATION, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, STARTF_USESTDHANDLES, STARTUPINFOEXW,
};

/// portable-pty 와 같은 깃발 — 앱이 직접 쥔 칸과 커서 상속·크기 바꾸기 버릇·Win32 입력 모드가 같아야 한다.
const FLAGS: u32 = 0x1 | 0x2 | 0x4;

type Create = unsafe extern "system" fn(COORD, HANDLE, HANDLE, u32, *mut HPCON) -> i32;
type Resize = unsafe extern "system" fn(HPCON, COORD) -> i32;
type Close = unsafe extern "system" fn(HPCON);
type Proc = unsafe extern "system" fn() -> isize;

struct Api {
    create: Create,
    resize: Resize,
    close: Close,
}

/// 앱(쥐는 프로세스)이 동봉 `conpty.dll` 을 미리 실었으면 그것을, 아니면 시스템 것을 쓴다 — portable-pty 가
/// 이름으로 싣는 것과 같은 고르기다(bootstrap.rs `preload_bundled_conpty`).
fn api() -> Result<&'static Api> {
    static API: std::sync::OnceLock<Option<Api>> = std::sync::OnceLock::new();
    API.get_or_init(|| unsafe {
        let load = |dll: &str| {
            let name: Vec<u16> = dll.encode_utf16().chain(Some(0)).collect();
            let module = GetModuleHandleW(name.as_ptr());
            if module.is_null() {
                return None;
            }
            Some(Api {
                create: std::mem::transmute::<Proc, Create>(GetProcAddress(module, c"CreatePseudoConsole".as_ptr().cast())?),
                resize: std::mem::transmute::<Proc, Resize>(GetProcAddress(module, c"ResizePseudoConsole".as_ptr().cast())?),
                close: std::mem::transmute::<Proc, Close>(GetProcAddress(module, c"ClosePseudoConsole".as_ptr().cast())?),
            })
        };
        load("conpty.dll").or_else(|| load("kernel32.dll"))
    })
    .as_ref()
    .context("ConPTY 를 못 찾았다(Windows 10 1809 이상이 필요하다)")
}

fn coord(cols: u16, rows: u16) -> COORD {
    COORD { X: cols.min(i16::MAX as u16) as i16, Y: rows.min(i16::MAX as u16) as i16 }
}

struct Console(HPCON);

unsafe impl Send for Console {}

impl Drop for Console {
    fn drop(&mut self) {
        if let Ok(api) = api() {
            unsafe { (api.close)(self.0) };
        }
    }
}

struct Inner {
    console: Console,
    output: Option<std::fs::File>,
    input: Option<std::fs::File>,
    size: PtySize,
}

/// `HostPolicy::shared_input` 일 때 `PtySession::start` 가 쓰는 PtySystem.
pub(crate) struct SharedConPty;

pub(crate) struct SharedMaster {
    inner: Arc<Mutex<Inner>>,
    /// 입력 파이프 쓰기 끝의 복제. 세션의 writer 가 언제 놓이든 이 값이 다른 핸들로 다시 쓰이지 않게 master 가 쥔다.
    input_share: OwnedHandle,
}

struct SharedSlave {
    inner: Arc<Mutex<Inner>>,
}

fn pipe() -> Result<(OwnedHandle, OwnedHandle)> {
    let (mut read, mut write): (HANDLE, HANDLE) = (std::ptr::null_mut(), std::ptr::null_mut());
    ensure!(unsafe { CreatePipe(&mut read, &mut write, std::ptr::null(), 0) } != 0, "CreatePipe: {}", std::io::Error::last_os_error());
    Ok(unsafe { (OwnedHandle::from_raw_handle(read as RawHandle), OwnedHandle::from_raw_handle(write as RawHandle)) })
}

fn duplicate(handle: RawHandle) -> std::io::Result<OwnedHandle> {
    let mut out: HANDLE = std::ptr::null_mut();
    let ok = unsafe {
        DuplicateHandle(GetCurrentProcess(), handle as HANDLE, GetCurrentProcess(), &mut out, 0, 0, DUPLICATE_SAME_ACCESS)
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(out as RawHandle) })
}

impl PtySystem for SharedConPty {
    fn openpty(&self, size: PtySize) -> Result<PtyPair> {
        let api = api()?;
        let (in_read, in_write) = pipe()?;
        let (out_read, out_write) = pipe()?;
        let mut hpc: HPCON = 0;
        let hr = unsafe {
            (api.create)(coord(size.cols, size.rows), in_read.as_raw_handle() as HANDLE, out_write.as_raw_handle() as HANDLE, FLAGS, &mut hpc)
        };
        ensure!(hr == 0, "CreatePseudoConsole HRESULT {hr:#x}");
        // 의사 콘솔이 자기 몫을 복제해 가졌으므로 이쪽 끝(콘솔 쪽 입력 읽기·출력 쓰기)은 닫는다 — 남겨 두면 셸이
        // 끝나도 출력 읽기가 EOF 를 못 받는다.
        drop((in_read, out_write));
        let input_share = duplicate(in_write.as_raw_handle())?;
        let inner = Arc::new(Mutex::new(Inner {
            console: Console(hpc),
            output: Some(std::fs::File::from(out_read)),
            input: Some(std::fs::File::from(in_write)),
            size,
        }));
        Ok(PtyPair {
            slave: Box::new(SharedSlave { inner: inner.clone() }),
            master: Box::new(SharedMaster { inner, input_share }),
        })
    }
}

impl SharedMaster {
    /// 붙은 앱이 `DuplicateHandle` 로 가져갈 입력 파이프(이 프로세스 안의 핸들 값).
    pub(crate) fn input_handle(&self) -> RawHandle {
        self.input_share.as_raw_handle()
    }
}

impl MasterPty for SharedMaster {
    fn resize(&self, size: PtySize) -> Result<()> {
        let mut inner = self.inner.lock().unwrap();
        let hr = unsafe { (api()?.resize)(inner.console.0, coord(size.cols, size.rows)) };
        ensure!(hr == 0, "ResizePseudoConsole {}x{} HRESULT {hr:#x}", size.cols, size.rows);
        inner.size = size;
        Ok(())
    }

    fn get_size(&self) -> Result<PtySize> {
        Ok(self.inner.lock().unwrap().size)
    }

    fn try_clone_reader(&self) -> Result<Box<dyn std::io::Read + Send>> {
        let inner = self.inner.lock().unwrap();
        Ok(Box::new(inner.output.as_ref().context("출력 파이프가 없다")?.try_clone()?))
    }

    fn take_writer(&self) -> Result<Box<dyn std::io::Write + Send>> {
        Ok(Box::new(self.inner.lock().unwrap().input.take().context("writer already taken")?))
    }
}

impl SlavePty for SharedSlave {
    fn spawn_command(&self, cmd: CommandBuilder) -> Result<Box<dyn Child + Send + Sync>> {
        let inner = self.inner.lock().unwrap();
        Ok(Box::new(spawn(inner.console.0, &cmd)?))
    }
}

struct Attributes(Vec<u8>);

impl Attributes {
    fn pseudo_console(hpc: &HPCON) -> Result<Self> {
        let mut size = 0usize;
        unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size) };
        let mut list = Self(vec![0u8; size]);
        ensure!(
            unsafe { InitializeProcThreadAttributeList(list.ptr(), 1, 0, &mut size) } != 0,
            "InitializeProcThreadAttributeList: {}",
            std::io::Error::last_os_error()
        );
        let ok = unsafe {
            UpdateProcThreadAttribute(
                list.ptr(),
                0,
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize,
                *hpc as *const std::ffi::c_void,
                std::mem::size_of::<HPCON>(),
                std::ptr::null_mut(),
                std::ptr::null(),
            )
        };
        ensure!(ok != 0, "UpdateProcThreadAttribute: {}", std::io::Error::last_os_error());
        Ok(list)
    }

    fn ptr(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        self.0.as_mut_ptr().cast()
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        unsafe { DeleteProcThreadAttributeList(self.ptr()) };
    }
}

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}

fn spawn(hpc: HPCON, cmd: &CommandBuilder) -> Result<ShellProcess> {
    let (exe, mut cmdline) = command_line(cmd)?;
    let exe = wide(&exe);
    let mut env = environment_block(cmd);
    let cwd = current_directory(cmd).map(|dir| wide(dir.as_os_str()));
    let mut attrs = Attributes::pseudo_console(&hpc)?;
    let mut si: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    si.StartupInfo.cb = std::mem::size_of::<STARTUPINFOEXW>() as u32;
    // 표준 핸들을 비워 두지 않으면 셸이 이 프로세스의 로그 파일 출력을 물려받는다(쥐는 프로세스는 출력이 로그다).
    si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    si.StartupInfo.hStdInput = INVALID_HANDLE_VALUE;
    si.StartupInfo.hStdOutput = INVALID_HANDLE_VALUE;
    si.StartupInfo.hStdError = INVALID_HANDLE_VALUE;
    si.lpAttributeList = attrs.ptr();
    let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let ok = unsafe {
        CreateProcessW(
            exe.as_ptr(),
            cmdline.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
            env.as_mut_ptr().cast(),
            cwd.as_ref().map_or(std::ptr::null(), |c| c.as_ptr()),
            &si.StartupInfo,
            &mut pi,
        )
    };
    if ok == 0 {
        let err = std::io::Error::last_os_error();
        anyhow::bail!("CreateProcessW {:?}: {err}", String::from_utf16_lossy(&cmdline[..cmdline.len().saturating_sub(1)]));
    }
    unsafe { CloseHandle(pi.hThread) };
    Ok(ShellProcess {
        handle: Arc::new(unsafe { OwnedHandle::from_raw_handle(pi.hProcess as RawHandle) }),
        pid: pi.dwProcessId,
    })
}

/// portable-pty `CommandBuilder::cmdline` 과 같다 — 기본 프로그램이면 `ComSpec`, 아니면 PATH·PATHEXT 로 찾는다.
fn command_line(cmd: &CommandBuilder) -> Result<(OsString, Vec<u16>)> {
    let argv = cmd.get_argv();
    let exe: OsString = if cmd.is_default_prog() || argv.is_empty() {
        cmd.get_env("ComSpec").unwrap_or(OsStr::new("cmd.exe")).into()
    } else {
        search_path(cmd, &argv[0])
    };
    let mut line = Vec::new();
    append_quoted(&exe, &mut line);
    for arg in argv.iter().skip(1) {
        ensure!(!arg.encode_wide().any(|c| c == 0), "인자에 NUL 이 있다: {arg:?}");
        line.push(b' ' as u16);
        append_quoted(arg, &mut line);
    }
    line.push(0);
    Ok((exe, line))
}

fn search_path(cmd: &CommandBuilder, exe: &OsStr) -> OsString {
    let Some(path) = cmd.get_env("PATH") else { return exe.to_owned() };
    let extensions = cmd.get_env("PATHEXT").unwrap_or(OsStr::new(".EXE"));
    for dir in std::env::split_paths(path) {
        let candidate = dir.join(exe);
        if candidate.exists() {
            return candidate.into_os_string();
        }
        for ext in std::env::split_paths(extensions) {
            let Some(ext) = ext.to_str().and_then(|e| e.strip_prefix('.')) else { continue };
            let candidate = dir.join(exe).with_extension(ext);
            if candidate.exists() {
                return candidate.into_os_string();
            }
        }
    }
    exe.to_owned()
}

/// MSVC 런타임이 argv 를 가르는 규칙의 반대(역슬래시는 따옴표 앞에서만 두 배).
fn append_quoted(arg: &OsStr, line: &mut Vec<u16>) {
    let units: Vec<u16> = arg.encode_wide().collect();
    let needs = units.is_empty() || units.iter().any(|&c| c == b' ' as u16 || c == b'\t' as u16 || c == b'\n' as u16 || c == 0x0b || c == b'"' as u16);
    if !needs {
        line.extend_from_slice(&units);
        return;
    }
    line.push(b'"' as u16);
    let mut i = 0;
    while i < units.len() {
        let mut slashes = 0;
        while i < units.len() && units[i] == b'\\' as u16 {
            slashes += 1;
            i += 1;
        }
        if i == units.len() {
            line.extend(std::iter::repeat_n(b'\\' as u16, slashes * 2));
            break;
        }
        if units[i] == b'"' as u16 {
            line.extend(std::iter::repeat_n(b'\\' as u16, slashes * 2 + 1));
        } else {
            line.extend(std::iter::repeat_n(b'\\' as u16, slashes));
        }
        line.push(units[i]);
        i += 1;
    }
    line.push(b'"' as u16);
}

/// `CommandBuilder` 의 환경은 키를 대문자로 묶은 정렬 지도라 이 순서가 CreateProcess 가 바라는 정렬과 같다.
fn environment_block(cmd: &CommandBuilder) -> Vec<u16> {
    let mut block = Vec::new();
    for (key, value) in cmd.iter_full_env_as_str() {
        block.extend(key.encode_utf16());
        block.push(b'=' as u16);
        block.extend(value.encode_utf16());
        block.push(0);
    }
    if block.is_empty() {
        block.push(0);
    }
    block.push(0);
    block
}

fn current_directory(cmd: &CommandBuilder) -> Option<std::path::PathBuf> {
    let is_dir = |p: &&OsStr| Path::new(p).is_dir();
    let dir = cmd.get_cwd().map(OsString::as_os_str).filter(is_dir).or_else(|| cmd.get_env("USERPROFILE").filter(is_dir))?;
    let dir = Path::new(dir);
    Some(if dir.is_relative() { std::env::current_dir().map(|c| c.join(dir)).unwrap_or_else(|_| dir.to_path_buf()) } else { dir.to_path_buf() })
}

#[derive(Debug, Clone)]
struct ShellProcess {
    handle: Arc<OwnedHandle>,
    pid: u32,
}

impl ChildKiller for ShellProcess {
    fn kill(&mut self) -> std::io::Result<()> {
        unsafe { TerminateProcess(self.handle.as_raw_handle() as HANDLE, 1) };
        Ok(())
    }

    fn clone_killer(&self) -> Box<dyn ChildKiller + Send + Sync> {
        Box::new(self.clone())
    }
}

impl Child for ShellProcess {
    fn try_wait(&mut self) -> std::io::Result<Option<ExitStatus>> {
        let mut code = 0u32;
        if unsafe { GetExitCodeProcess(self.handle.as_raw_handle() as HANDLE, &mut code) } == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok((code != STILL_ACTIVE as u32).then(|| ExitStatus::with_exit_code(code)))
    }

    fn wait(&mut self) -> std::io::Result<ExitStatus> {
        if unsafe { WaitForSingleObject(self.handle.as_raw_handle() as HANDLE, INFINITE) } != WAIT_OBJECT_0 {
            return Err(std::io::Error::from_raw_os_error(unsafe { GetLastError() } as i32));
        }
        self.try_wait()?.ok_or_else(|| std::io::Error::other("process still running after wait"))
    }

    fn process_id(&self) -> Option<u32> {
        Some(self.pid)
    }

    fn as_raw_handle(&self) -> Option<RawHandle> {
        Some(self.handle.as_raw_handle())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quoted(arg: &str) -> String {
        let mut line = Vec::new();
        append_quoted(OsStr::new(arg), &mut line);
        String::from_utf16(&line).unwrap()
    }

    #[test]
    fn arguments_are_quoted_like_the_msvc_runtime_reads_them() {
        assert_eq!(quoted("plain"), "plain");
        assert_eq!(quoted(""), "\"\"");
        assert_eq!(quoted("a b"), "\"a b\"");
        assert_eq!(quoted(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(quoted(r"C:\dir with space\"), r#""C:\dir with space\\""#);
        assert_eq!(quoted(r#"a\"b"#), r#""a\\\"b""#);
    }

    /// 쥐는 프로세스가 앱에 넘길 입력 파이프의 다른 핸들로 친 키가 셸에 닿고, 크기 바꾸기·끝내기가 된다.
    #[test]
    fn a_second_handle_to_the_input_pipe_types_into_the_shell() {
        use std::io::{Read, Write};
        let pair = SharedConPty.openpty(PtySize { rows: 12, cols: 70, ..Default::default() }).unwrap();
        let mut cmd = CommandBuilder::new("cmd.exe");
        cmd.args(["/Q", "/K", "prompt $G"]);
        let mut child = pair.slave.spawn_command(cmd).unwrap();
        let mut reader = pair.master.try_clone_reader().unwrap();
        let writer = Arc::new(Mutex::new(pair.master.take_writer().unwrap()));
        let master: &dyn MasterPty = &*pair.master;
        let shared = master.downcast_ref::<SharedMaster>().expect("SharedConPty 의 master");
        let mut other = std::fs::File::from(duplicate(shared.input_handle()).unwrap());
        let seen = Arc::new(Mutex::new(Vec::<u8>::new()));
        {
            let (seen, writer) = (seen.clone(), writer.clone());
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                while let Ok(n) = reader.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    // 커서 상속(깃발 1)이면 의사 콘솔이 먼저 커서 자리를 묻고 답을 기다린다 — 앱의 Term 이 하는 답을 대신한다.
                    if buf[..n].windows(4).any(|w| w == b"\x1b[6n") {
                        let _ = writer.lock().unwrap().write_all(b"\x1b[1;1R");
                    }
                    seen.lock().unwrap().extend_from_slice(&buf[..n]);
                }
            });
        }
        let saw = |needle: &str| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while std::time::Instant::now() < deadline {
                if String::from_utf8_lossy(&seen.lock().unwrap()).contains(needle) {
                    return true;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            false
        };
        other.write_all(b"echo dup-%OS:~0,0%ok\r").unwrap();
        assert!(saw("dup-ok"), "복제한 입력 핸들로 친 명령이 돌아야 한다: {}", String::from_utf8_lossy(&seen.lock().unwrap()));
        pair.master.resize(PtySize { rows: 20, cols: 100, ..Default::default() }).unwrap();
        assert_eq!(pair.master.get_size().unwrap().cols, 100);
        other.write_all(b"exit 7\r").unwrap();
        assert_eq!(child.wait().unwrap().exit_code(), 7);
    }
}
