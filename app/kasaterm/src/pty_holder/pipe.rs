//! Windows 의 제어·붙기 통로 — 현재 사용자만 열 수 있는 named pipe. 붙은 칸의 연결 하나에서 화면 읽기와 크기·닫기
//! 쓰기가 동시에 오가므로 overlapped 로 연다. 동기 핸들은 같은 파일 객체에 걸린 읽기가 끝날 때까지 쓰기를 세운다.
//! 메서드 이름은 `UnixStream` 과 맞춰 위 층이 플랫폼을 가르지 않게 했다.

use std::io::{self, Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use windows_sys::Win32::Foundation::{
    CloseHandle, DuplicateHandle, GetLastError, LocalFree, DUPLICATE_SAME_ACCESS, ERROR_BROKEN_PIPE,
    ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_OPERATION_ABORTED, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED,
    ERROR_PIPE_NOT_CONNECTED, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    EqualSid, GetTokenInformation, TokenUser, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, OPEN_EXISTING,
    PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, WaitNamedPipeW, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, OpenProcess, OpenProcessToken, WaitForSingleObject, PROCESS_DUP_HANDLE,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

/// 직접 쥔 칸이 64KB 씩 읽는 것과 맞추고도 남게 — 몰아치는 출력에서 양쪽이 몇 KB 마다 번갈아 깨지 않게.
const BUFFER: u32 = 512 * 1024;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

struct Event(HANDLE);

impl Event {
    fn new() -> io::Result<Self> {
        let h = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(h))
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

/// overlapped 요청 하나를 걸고 끝날 때까지(또는 `timeout` 까지) 기다린다. 시간이 넘으면 걸어 둔 요청을 거두고 그 끝을
/// 기다린 뒤에야 돌아간다 — OVERLAPPED 는 커널이 다 쓸 때까지 살아 있어야 한다.
fn overlapped(handle: HANDLE, timeout: Option<Duration>, start: impl FnOnce(*mut OVERLAPPED) -> i32) -> io::Result<u32> {
    let event = Event::new()?;
    let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
    ov.hEvent = event.0;
    if start(&mut ov) == 0 {
        let code = unsafe { GetLastError() };
        if code != ERROR_IO_PENDING {
            return Err(io::Error::from_raw_os_error(code as i32));
        }
        if let Some(limit) = timeout {
            let ms = limit.as_millis().min(u128::from(u32::MAX - 1)) as u32;
            if unsafe { WaitForSingleObject(event.0, ms) } == WAIT_TIMEOUT {
                let mut n = 0u32;
                unsafe { CancelIoEx(handle, &ov) };
                // 거두는 사이 끝났으면 받은 바이트를 버리지 않는다.
                if unsafe { GetOverlappedResult(handle, &ov, &mut n, 1) } != 0 && n > 0 {
                    return Ok(n);
                }
                return Err(io::ErrorKind::TimedOut.into());
            }
        }
    }
    let mut n = 0u32;
    if unsafe { GetOverlappedResult(handle, &ov, &mut n, 1) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(n)
}

struct Shared {
    handle: RwLock<Option<OwnedHandle>>,
    closed: AtomicBool,
    read_timeout: Mutex<Option<Duration>>,
}

/// 연결 하나. `try_clone` 은 같은 핸들을 나눠 쥐고, `shutdown` 은 모든 사본의 걸린 요청을 거두고 핸들을 닫는다 —
/// 상대는 끊김을 받는다(유닉스 소켓의 shutdown 과 같은 뜻).
pub(crate) struct Pipe(Arc<Shared>);

impl Pipe {
    fn from_handle(handle: OwnedHandle) -> Self {
        Self(Arc::new(Shared {
            handle: RwLock::new(Some(handle)),
            closed: AtomicBool::new(false),
            read_timeout: Mutex::new(None),
        }))
    }

    /// 다른 사용자가 같은 이름을 먼저 만들어 칸 환경(토큰)을 가로채지 못하게, 파이프의 소유자가 이 사용자인지 본다.
    /// 서버 pid(`GetNamedPipeServerProcessId`)로 보지 않는다 — 버전 전환으로 두 프로세스가 같은 이름의 인스턴스를 열면
    /// 실제로 받는 쪽이 아닌 pid 가 나왔다(러너 실측).
    pub(crate) fn connect(endpoint: &std::path::Path) -> io::Result<Self> {
        let name = wide(&super::conn::pipe_name(endpoint));
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let h = unsafe {
                CreateFileW(
                    name.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    0,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                    std::ptr::null_mut(),
                )
            };
            if h != INVALID_HANDLE_VALUE {
                let pipe = Self::from_handle(unsafe { OwnedHandle::from_raw_handle(h as RawHandle) });
                if !owned_by_us(pipe.raw()?)? {
                    return Err(io::Error::new(io::ErrorKind::PermissionDenied, "pipe is owned by another user"));
                }
                return Ok(pipe);
            }
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_PIPE_BUSY as i32) || std::time::Instant::now() >= deadline {
                return Err(error);
            }
            unsafe { WaitNamedPipeW(name.as_ptr(), 250) };
        }
    }

    fn raw(&self) -> io::Result<HANDLE> {
        let guard = self.0.handle.read().unwrap_or_else(|e| e.into_inner());
        guard.as_ref().map(|h| h.as_raw_handle() as HANDLE).ok_or_else(|| io::ErrorKind::NotConnected.into())
    }

    pub(crate) fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        *self.0.read_timeout.lock().unwrap_or_else(|e| e.into_inner()) = timeout;
        Ok(())
    }

    pub(crate) fn try_clone(&self) -> io::Result<Self> {
        Ok(Self(self.0.clone()))
    }

    pub(crate) fn shutdown(&self, _how: std::net::Shutdown) -> io::Result<()> {
        self.0.closed.store(true, Ordering::SeqCst);
        // 걸린 요청은 읽기 잠금을 쥐고 기다린다. 거둔 뒤에 막 걸린 요청이 있을 수 있어 쓰기 잠금을 얻을 때까지 되풀이한다.
        loop {
            if let Ok(mut guard) = self.0.handle.try_write() {
                guard.take();
                return Ok(());
            }
            if let Ok(h) = self.raw() {
                unsafe { CancelIoEx(h, std::ptr::null()) };
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn io(&self, read: bool, ptr: *mut u8, len: usize) -> io::Result<usize> {
        let guard = self.0.handle.read().unwrap_or_else(|e| e.into_inner());
        let handle = match guard.as_ref() {
            Some(h) if !self.0.closed.load(Ordering::SeqCst) => h.as_raw_handle() as HANDLE,
            _ => return Err(io::ErrorKind::BrokenPipe.into()),
        };
        let len = len.min(u32::MAX as usize) as u32;
        let timeout = if read { *self.0.read_timeout.lock().unwrap_or_else(|e| e.into_inner()) } else { None };
        let n = overlapped(handle, timeout, |ov| unsafe {
            if read {
                ReadFile(handle, ptr.cast(), len, std::ptr::null_mut(), ov)
            } else {
                WriteFile(handle, ptr.cast_const().cast(), len, std::ptr::null_mut(), ov)
            }
        })?;
        Ok(n as usize)
    }

    fn read_into(&self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        match self.io(true, buf.as_mut_ptr(), buf.len()) {
            Ok(n) => Ok(n),
            // 상대가 닫음·이쪽 shutdown 은 유닉스 소켓처럼 EOF 로 본다 — 줄 읽기가 깨끗이 끝난다.
            Err(e)
                if matches!(
                    e.raw_os_error().map(|c| c as u32),
                    Some(ERROR_BROKEN_PIPE | ERROR_PIPE_NOT_CONNECTED | ERROR_NO_DATA | ERROR_OPERATION_ABORTED)
                ) || e.kind() == io::ErrorKind::BrokenPipe =>
            {
                Ok(0)
            }
            Err(e) => Err(e),
        }
    }

    fn write_from(&self, buf: &[u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        self.io(false, buf.as_ptr().cast_mut(), buf.len())
    }
}

impl Read for Pipe {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.read_into(buf)
    }
}

impl Read for &Pipe {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.read_into(buf)
    }
}

impl Write for Pipe {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.write_from(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Write for &Pipe {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.write_from(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// 현재 사용자만 쓸 수 있는 보안 설명자(소유자도 명시 — 관리자 토큰의 기본 소유자는 Administrators 일 수 있다).
struct OwnerOnly(PSECURITY_DESCRIPTOR);

unsafe impl Send for OwnerOnly {}
unsafe impl Sync for OwnerOnly {}

impl OwnerOnly {
    fn new() -> io::Result<Self> {
        let sid = user_sid_string(unsafe { GetCurrentProcess() })?;
        let sddl = wide(&format!("O:{sid}D:P(A;;GA;;;{sid})"));
        let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), SDDL_REVISION_1, &mut sd, std::ptr::null_mut())
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(sd))
    }
}

impl Drop for OwnerOnly {
    fn drop(&mut self) {
        unsafe { LocalFree(self.0 as _) };
    }
}

/// 이름 하나의 받는 쪽. 받은 연결마다 다음 인스턴스를 미리 세워 둬, 받는 사이에 붙는 쪽이 「없는 파이프」를 만나지
/// 않는다. `retire` 하면 이 이름에서 물러난다 — 버전 전환에서 새 버전이 같은 이름을 이어받는다.
pub(crate) struct PipeListener {
    name: Vec<u16>,
    security: OwnerOnly,
    ready: Mutex<Option<OwnedHandle>>,
    /// 지금 연결을 기다리는 인스턴스(거둘 때 그 기다림을 취소한다).
    waiting: Mutex<Option<usize>>,
    retired: AtomicBool,
}

impl PipeListener {
    /// `first` 면 이 이름이 이미 있을 때 실패한다 — 남이 먼저 만든 이름을 이어 쓰지 않는다.
    pub(crate) fn bind(name: &str, first: bool) -> io::Result<Self> {
        let listener = Self {
            name: wide(name),
            security: OwnerOnly::new()?,
            ready: Mutex::new(None),
            waiting: Mutex::new(None),
            retired: AtomicBool::new(false),
        };
        let instance = listener.instance(first)?;
        *listener.ready.lock().unwrap() = Some(instance);
        Ok(listener)
    }

    fn instance(&self, first: bool) -> io::Result<OwnedHandle> {
        let attrs = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.security.0,
            bInheritHandle: 0,
        };
        let h = unsafe {
            CreateNamedPipeW(
                self.name.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { 0 },
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                PIPE_UNLIMITED_INSTANCES,
                BUFFER,
                BUFFER,
                0,
                &attrs,
            )
        };
        if h == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        Ok(unsafe { OwnedHandle::from_raw_handle(h as RawHandle) })
    }

    pub(crate) fn accept(&self) -> io::Result<Pipe> {
        let retired = || io::Error::new(io::ErrorKind::NotConnected, "pipe listener retired");
        if self.retired.load(Ordering::SeqCst) {
            return Err(retired());
        }
        let instance = match self.ready.lock().unwrap().take() {
            Some(h) => h,
            None => self.instance(false)?,
        };
        let raw = instance.as_raw_handle() as HANDLE;
        *self.waiting.lock().unwrap() = Some(raw as usize);
        let connected = overlapped(raw, None, |ov| {
            let started = unsafe { ConnectNamedPipe(raw, ov) };
            // 걸고 난 뒤에 물러남을 본다 — `retire` 는 표시를 먼저 하고 거두므로 어느 순서든 기다림이 남지 않는다.
            if started == 0 && self.retired.load(Ordering::SeqCst) && unsafe { GetLastError() } == ERROR_IO_PENDING {
                unsafe { CancelIoEx(raw, ov) };
                unsafe { windows_sys::Win32::Foundation::SetLastError(ERROR_IO_PENDING) };
            }
            started
        });
        *self.waiting.lock().unwrap() = None;
        match connected {
            Ok(_) => {}
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_CONNECTED as i32) => {}
            Err(e) => return Err(if self.retired.load(Ordering::SeqCst) { retired() } else { e }),
        }
        // 물러나는 순간에 막 붙은 연결도 받는다 — 다음 인스턴스만 세우지 않는다.
        if !self.retired.load(Ordering::SeqCst) {
            *self.ready.lock().unwrap() = Some(self.instance(false)?);
        }
        Ok(Pipe::from_handle(instance))
    }

    pub(crate) fn is_retired(&self) -> bool {
        self.retired.load(Ordering::SeqCst)
    }

    pub(crate) fn retire(&self) {
        self.retired.store(true, Ordering::SeqCst);
        if let Some(raw) = *self.waiting.lock().unwrap() {
            unsafe { CancelIoEx(raw as HANDLE, std::ptr::null()) };
        }
        self.ready.lock().unwrap().take();
    }
}

/// 토큰 사용자 SID 를 문자열로(`S-1-5-21-…`).
fn user_sid_string(process: HANDLE) -> io::Result<String> {
    let user = token_user(process)?;
    let sid = unsafe { (*(user.as_ptr() as *const TOKEN_USER)).User.Sid };
    let mut text: *mut u16 = std::ptr::null_mut();
    if unsafe { ConvertSidToStringSidW(sid, &mut text) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let len = (0..).take_while(|&i| unsafe { *text.add(i) } != 0).count();
    let out = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(text, len) });
    unsafe { LocalFree(text as _) };
    Ok(out)
}

/// `TOKEN_USER` 를 담은 버퍼(u64 로 정렬).
fn token_user(process: HANDLE) -> io::Result<Vec<u64>> {
    let mut token: HANDLE = std::ptr::null_mut();
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let token = unsafe { OwnedHandle::from_raw_handle(token as RawHandle) };
    let mut len = 0u32;
    unsafe { GetTokenInformation(token.as_raw_handle() as HANDLE, TokenUser, std::ptr::null_mut(), 0, &mut len) };
    let mut buf = vec![0u64; (len as usize).div_ceil(8).max(1)];
    if unsafe { GetTokenInformation(token.as_raw_handle() as HANDLE, TokenUser, buf.as_mut_ptr().cast(), len, &mut len) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(buf)
}

/// 커널 객체의 소유자가 이 프로세스의 토큰 사용자인가.
fn owned_by_us(handle: HANDLE) -> io::Result<bool> {
    use windows_sys::Win32::Security::Authorization::{GetSecurityInfo, SE_KERNEL_OBJECT};
    use windows_sys::Win32::Security::{OWNER_SECURITY_INFORMATION, PSID};
    let (mut owner, mut sd): (PSID, PSECURITY_DESCRIPTOR) = (std::ptr::null_mut(), std::ptr::null_mut());
    let status = unsafe {
        GetSecurityInfo(
            handle,
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut sd,
        )
    };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    let ours = token_user(unsafe { GetCurrentProcess() })?;
    let same = unsafe { EqualSid(owner, (*(ours.as_ptr() as *const TOKEN_USER)).User.Sid) } != 0;
    unsafe { LocalFree(sd as _) };
    Ok(same)
}

pub(crate) fn same_user(pid: u32) -> io::Result<bool> {
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return Err(io::Error::last_os_error());
    }
    let process = unsafe { OwnedHandle::from_raw_handle(process as RawHandle) };
    let theirs = token_user(process.as_raw_handle() as HANDLE)?;
    let ours = token_user(unsafe { GetCurrentProcess() })?;
    let sid = |buf: &[u64]| unsafe { (*(buf.as_ptr() as *const TOKEN_USER)).User.Sid };
    Ok(unsafe { EqualSid(sid(&theirs), sid(&ours)) } != 0)
}

/// 쥐는 프로세스 안의 핸들(`value`)을 이 프로세스로 복제한다 — 붙은 칸이 ConPTY 입력 파이프에 키를 바로 쓴다.
pub(crate) fn take_handle(pid: u32, value: usize) -> io::Result<OwnedHandle> {
    let process = unsafe { OpenProcess(PROCESS_DUP_HANDLE, 0, pid) };
    if process.is_null() {
        return Err(io::Error::last_os_error());
    }
    let process = unsafe { OwnedHandle::from_raw_handle(process as RawHandle) };
    let mut out: HANDLE = std::ptr::null_mut();
    let ok = unsafe {
        DuplicateHandle(
            process.as_raw_handle() as HANDLE,
            value as HANDLE,
            GetCurrentProcess(),
            &mut out,
            0,
            0,
            DUPLICATE_SAME_ACCESS,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(out as RawHandle) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(tag: &str) -> String {
        format!(r"\\.\pipe\kasaterm-pty-holder-test-{tag}-{}", uuid::Uuid::new_v4().simple())
    }

    #[test]
    fn a_blocked_read_does_not_hold_up_a_write_on_the_same_connection() {
        let name = name("duplex");
        let listener = Arc::new(PipeListener::bind(&name, true).unwrap());
        let server = {
            let listener = listener.clone();
            std::thread::spawn(move || listener.accept().unwrap())
        };
        let client = Pipe::connect(std::path::Path::new(&name)).unwrap();
        let server = server.join().unwrap();
        let reader = client.try_clone().unwrap();
        let waiting = std::thread::spawn(move || {
            let mut buf = [0u8; 16];
            let n = (&reader).read(&mut buf).unwrap();
            buf[..n].to_vec()
        });
        std::thread::sleep(Duration::from_millis(100));
        // 동기 핸들이면 위 읽기가 끝날 때까지 이 쓰기가 막힌다.
        (&client).write_all(b"ping\n").unwrap();
        let mut line = [0u8; 5];
        (&server).read_exact(&mut line).unwrap();
        assert_eq!(&line, b"ping\n");
        (&server).write_all(b"pong").unwrap();
        assert_eq!(waiting.join().unwrap(), b"pong");
        server.shutdown(std::net::Shutdown::Both).unwrap();
        let mut rest = Vec::new();
        assert_eq!((&client).read_to_end(&mut rest).unwrap(), 0, "상대가 닫으면 EOF");
    }

    #[test]
    fn shutdown_wakes_a_blocked_reader_on_another_clone() {
        let name = name("wake");
        let listener = Arc::new(PipeListener::bind(&name, true).unwrap());
        let server = {
            let listener = listener.clone();
            std::thread::spawn(move || listener.accept().unwrap())
        };
        let client = Pipe::connect(std::path::Path::new(&name)).unwrap();
        let _server = server.join().unwrap();
        let reader = client.try_clone().unwrap();
        let blocked = std::thread::spawn(move || (&reader).read(&mut [0u8; 8]).unwrap());
        std::thread::sleep(Duration::from_millis(100));
        client.shutdown(std::net::Shutdown::Both).unwrap();
        assert_eq!(blocked.join().unwrap(), 0);
    }

    #[test]
    fn a_read_timeout_gives_up_without_losing_the_connection() {
        let name = name("timeout");
        let listener = Arc::new(PipeListener::bind(&name, true).unwrap());
        let server = {
            let listener = listener.clone();
            std::thread::spawn(move || listener.accept().unwrap())
        };
        let client = Pipe::connect(std::path::Path::new(&name)).unwrap();
        let server = server.join().unwrap();
        client.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
        let err = (&client).read(&mut [0u8; 4]).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        (&server).write_all(b"late").unwrap();
        let mut buf = [0u8; 4];
        (&client).read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"late");
    }

    #[test]
    fn the_pipe_is_closed_to_everyone_but_this_user() {
        use windows_sys::Win32::Security::Authorization::{GetSecurityInfo, SE_KERNEL_OBJECT};
        use windows_sys::Win32::Security::{
            GetAce, ACCESS_ALLOWED_ACE, ACL, DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, PSID,
        };
        let name = name("acl");
        let listener = PipeListener::bind(&name, true).unwrap();
        let handle = listener.ready.lock().unwrap().as_ref().unwrap().as_raw_handle() as HANDLE;
        let (mut owner, mut dacl, mut sd): (PSID, *mut ACL, PSECURITY_DESCRIPTOR) =
            (std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
        let status = unsafe {
            GetSecurityInfo(
                handle,
                SE_KERNEL_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                &mut owner,
                std::ptr::null_mut(),
                &mut dacl,
                std::ptr::null_mut(),
                &mut sd,
            )
        };
        assert_eq!(status, 0);
        let ours = token_user(unsafe { GetCurrentProcess() }).unwrap();
        let user = unsafe { (*(ours.as_ptr() as *const TOKEN_USER)).User.Sid };
        assert!(unsafe { EqualSid(owner, user) } != 0, "소유자는 이 사용자");
        assert!(!dacl.is_null(), "NULL DACL 은 모두에게 열린다");
        assert_eq!(unsafe { (*dacl).AceCount }, 1, "허용 항목은 이 사용자 하나");
        let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
        assert!(unsafe { GetAce(dacl, 0, &mut ace) } != 0);
        let allowed = ace as *const ACCESS_ALLOWED_ACE;
        let sid = unsafe { std::ptr::addr_of!((*allowed).SidStart) } as PSID;
        assert!(unsafe { EqualSid(sid, user) } != 0);
        unsafe { LocalFree(sd as _) };
        assert!(PipeListener::bind(&name, true).is_err(), "있는 이름을 첫 인스턴스로 다시 만들지 않는다");
    }

    #[test]
    fn retire_stops_waiting_and_leaves_the_name_to_the_next_holder() {
        let name = name("retire");
        let old = Arc::new(PipeListener::bind(&name, true).unwrap());
        let waiting = {
            let old = old.clone();
            std::thread::spawn(move || old.accept().map(|_| ()))
        };
        std::thread::sleep(Duration::from_millis(100));
        let next = Arc::new(PipeListener::bind(&name, false).unwrap());
        old.retire();
        assert!(waiting.join().unwrap().is_err(), "물러난 쪽은 더 받지 않는다");
        let served = {
            let next = next.clone();
            std::thread::spawn(move || next.accept().map(|_| ()))
        };
        let _client = Pipe::connect(std::path::Path::new(&name)).unwrap();
        served.join().unwrap().unwrap();
    }

    #[test]
    fn a_handle_taken_from_another_process_writes_into_the_same_pipe() {
        let (read, write) = {
            let (mut r, mut w): (HANDLE, HANDLE) = (std::ptr::null_mut(), std::ptr::null_mut());
            assert!(unsafe { windows_sys::Win32::System::Pipes::CreatePipe(&mut r, &mut w, std::ptr::null(), 0) } != 0);
            unsafe { (OwnedHandle::from_raw_handle(r as RawHandle), OwnedHandle::from_raw_handle(w as RawHandle)) }
        };
        let taken = take_handle(std::process::id(), write.as_raw_handle() as usize).unwrap();
        drop(write);
        std::fs::File::from(taken).write_all(b"keys").unwrap();
        let mut buf = [0u8; 4];
        std::fs::File::from(read).read_exact(&mut buf).unwrap();
        assert_eq!(&buf, b"keys");
    }
}
