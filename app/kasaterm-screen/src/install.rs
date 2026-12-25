//! 새 버전 설치 — 앱이 받아 둔 MSI 를 이 LocalSystem 서비스가 창 없이 깐다. 기기 전체 설치라 앱이 직접 깔면 관리자 확인(UAC)을
//! 사람이 눌러야 하고, 아무도 없으면 앱이 꺼진 채 멈춘다(2026-12-26).
//!
//! 앱의 말은 믿지 않는다. 파일은 앱 사용자의 권한으로 열어 읽고, 관리자만 쓰는 자리(이 실행 파일 곁)에 옮겨 적은 **그 바이트**의
//! 서명을 이 실행 파일에 박힌 공개키로 확인한다. 서명은 버전을 말하지 않으므로, 옮겨 적은 MSI 가 카사텀(`UpgradeCode`)이고 지금 깔린
//! 것보다 새 버전인지도 여기서 본다 — 옛 공식 버전으로 되돌리는 길을 막는다.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{json, Value};

/// `hello` 의 `install` — 앱은 이 값을 말하는 서비스에만 설치를 맡긴다.
pub const CAPABILITY: u32 = if cfg!(windows) { 1 } else { 0 };
/// 업데이트 서명 공개키(`scripts/build-app.sh` 의 `SUPublicEDKey`).
const PUBLIC_KEY: &str = "fAsuzPdlDwfTuNd+tzsWbwpO3w7fOfN0aqtZsc3+Sb8=";
/// 카사텀 MSI 의 신원(`app/kasaterm/wix/main.wxs`).
const UPGRADE_CODE: &str = "{A1542FC9-61D1-49B9-86EE-48C2EEE0485D}";
const MAX_MSI: u64 = 512 * 1024 * 1024;

static BUSY: AtomicBool = AtomicBool::new(false);

/// 설치하는 동안 쥔다 — 답을 보낼 때까지 서비스가 새 버전으로 갈아타지 않고, 두 설치가 겹치지 않는다.
pub struct Busy;

impl Busy {
    fn take() -> Option<Self> {
        (!BUSY.swap(true, Ordering::SeqCst)).then_some(Self)
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::SeqCst);
    }
}

pub fn busy() -> bool {
    BUSY.load(Ordering::SeqCst)
}

#[derive(Debug, PartialEq)]
struct Order {
    path: PathBuf,
    signature: String,
    version: String,
}

fn parts(version: &str) -> Option<[u32; 3]> {
    let parts: Vec<u32> = version.split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
    parts.try_into().ok()
}

impl Order {
    /// 드라이브 글자로 시작하는 경로만 — `\\서버\…` 를 열면 이 기기의 신원이 그 서버로 간다.
    fn from_json(v: &Value) -> Option<Self> {
        let text = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_owned);
        let (path, signature, version) = (text("path")?, text("signature")?, text("version")?);
        let local = matches!(path.as_bytes(), [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic());
        (local && parts(&version).is_some()).then(|| Self { path: path.into(), signature, version })
    }
}

#[derive(Clone, Debug)]
struct Package {
    upgrade_code: String,
    version: String,
}

/// 이 기기의 Windows Installer.
trait Machine {
    fn package(&self, msi: &Path) -> Result<Package, String>;
    fn installed(&self) -> Option<String>;
    fn install(&self, msi: &Path, log: &Path) -> Result<i32, String>;
}

fn signed(key: &str, signature: &str, bytes: &[u8]) -> bool {
    use base64::Engine;
    let engine = base64::engine::general_purpose::STANDARD;
    let (Ok(key), Ok(signature)) = (engine.decode(key), engine.decode(signature)) else { return false };
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, key).verify(bytes, &signature).is_ok()
}

fn check(package: &Package, wanted: &str, installed: &str) -> Result<(), String> {
    if !package.upgrade_code.eq_ignore_ascii_case(UPGRADE_CODE) {
        return Err("카사텀 설치 파일이 아니다".into());
    }
    if package.version != wanted {
        return Err(format!("설치 파일은 {} 인데 {wanted} 라고 했다", package.version));
    }
    match (parts(&package.version), parts(installed)) {
        (Some(new), Some(now)) if new > now => Ok(()),
        _ => Err(format!("깔린 버전 {installed} 보다 새 버전이 아니다")),
    }
}

fn install(machine: &dyn Machine, key: &str, room: &Path, order: &Order, bytes: &[u8]) -> Result<i32, String> {
    if !signed(key, &order.signature, bytes) {
        return Err("서명이 맞지 않는다".into());
    }
    std::fs::create_dir_all(room).map_err(|e| format!("설치 자리를 못 만들었다: {e}"))?;
    let msi = room.join("kasaterm.msi");
    std::fs::write(&msi, bytes).map_err(|e| format!("설치 파일을 못 옮겼다: {e}"))?;
    let outcome = (|| {
        let installed = machine.installed().ok_or("깔린 카사텀을 못 찾았다")?;
        check(&machine.package(&msi)?, &order.version, &installed)?;
        machine.install(&msi, &room.join("install.log"))
    })();
    let _ = std::fs::remove_file(&msi);
    match outcome? {
        // 3010 은 설치는 됐고 재부팅하면 묵은 파일까지 걷힌다는 뜻이다.
        code @ (0 | 3010) => Ok(code),
        code => Err(format!("msiexec 종료 {code}")),
    }
}

fn answer(outcome: Result<i32, String>) -> Value {
    match outcome {
        Ok(code) => json!({ "t": "installed", "code": code }),
        Err(why) => {
            eprintln!("[screen-service] 새 버전을 설치하지 않았다: {why}");
            json!({ "t": "error", "why": why })
        }
    }
}

/// 앱의 `install {path, signature, version}` 한 건. 돌려준 `Busy` 는 답을 보낸 뒤에 놓는다.
#[cfg(windows)]
pub fn serve(pipe: windows::Win32::Foundation::HANDLE, req: &Value) -> (Value, Option<Busy>) {
    let Some(order) = Order::from_json(req) else { return (answer(Err("요청 모양이 다르다".into())), None) };
    let Some(busy) = Busy::take() else { return (answer(Err("이미 설치하는 중이다".into())), None) };
    let outcome = (|| {
        let bytes = win::read_as_caller(pipe, &order.path)?;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let room = exe.parent().ok_or("실행 파일 자리를 모른다")?.join("install");
        eprintln!("[screen-service] 새 버전 {} 설치를 맡았다", order.version);
        install(&win::Installer, PUBLIC_KEY, &room, &order, &bytes)
    })();
    (answer(outcome), Some(busy))
}

#[cfg(windows)]
mod win {
    use std::io::Read;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    use windows::core::{w, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE};
    use windows::Win32::Security::RevertToSelf;
    use windows::Win32::System::ApplicationInstallationAndServicing::{
        MsiCloseHandle, MsiDatabaseOpenViewW, MsiEnumRelatedProductsW, MsiGetProductInfoW, MsiOpenDatabaseW, MsiRecordGetStringW,
        MsiViewExecute, MsiViewFetch, MSIHANDLE,
    };
    use windows::Win32::System::Pipes::ImpersonateNamedPipeClient;
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

    use super::{Machine, Package, MAX_MSI, UPGRADE_CODE};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const TIMEOUT: Duration = Duration::from_secs(10 * 60);

    fn wide(s: &std::ffi::OsStr) -> Vec<u16> {
        s.encode_wide().chain(Some(0)).collect()
    }

    /// 앱 사용자의 권한으로 읽는다 — SYSTEM 으로 열면 그 사용자가 못 보는 파일도 대신 열어 주게 된다.
    pub fn read_as_caller(pipe: HANDLE, path: &Path) -> Result<Vec<u8>, String> {
        unsafe { ImpersonateNamedPipeClient(pipe) }.map_err(|e| format!("부른 쪽 권한을 못 빌렸다: {e}"))?;
        let read = (|| -> std::io::Result<Vec<u8>> {
            let file = std::fs::File::open(path)?;
            let meta = file.metadata()?;
            if !meta.is_file() || meta.len() > MAX_MSI {
                return Err(std::io::Error::other("설치 파일로 볼 수 없는 크기나 종류다"));
            }
            let mut bytes = Vec::with_capacity(meta.len() as usize);
            file.take(MAX_MSI).read_to_end(&mut bytes)?;
            Ok(bytes)
        })();
        if unsafe { RevertToSelf() }.is_err() {
            // 남의 권한을 쥔 채 이어 가면 뒤의 모든 일이 그 권한으로 돈다.
            std::process::abort();
        }
        read.map_err(|e| format!("받은 파일을 못 읽었다: {e}"))
    }

    struct Msi(MSIHANDLE);

    impl Drop for Msi {
        fn drop(&mut self) {
            unsafe { MsiCloseHandle(self.0) };
        }
    }

    fn ok(code: u32, what: &str) -> Result<(), String> {
        if code == ERROR_SUCCESS.0 { Ok(()) } else { Err(format!("{what} 오류 {code}")) }
    }

    fn property(database: &Msi, name: &str) -> Result<String, String> {
        let query = wide(std::ffi::OsStr::new(&format!("SELECT `Value` FROM `Property` WHERE `Property`='{name}'")));
        let mut view = Msi(MSIHANDLE::default());
        ok(unsafe { MsiDatabaseOpenViewW(database.0, PCWSTR(query.as_ptr()), &mut view.0) }, "MSI 표 열기")?;
        ok(unsafe { MsiViewExecute(view.0, MSIHANDLE::default()) }, "MSI 표 읽기")?;
        let mut record = Msi(MSIHANDLE::default());
        ok(unsafe { MsiViewFetch(view.0, &mut record.0) }, name)?;
        let mut buf = [0u16; 128];
        let mut len = buf.len() as u32;
        ok(unsafe { MsiRecordGetStringW(record.0, 1, Some(PWSTR(buf.as_mut_ptr())), Some(&mut len)) }, name)?;
        Ok(String::from_utf16_lossy(&buf[..len as usize]))
    }

    pub struct Installer;

    impl Machine for Installer {
        fn package(&self, msi: &Path) -> Result<Package, String> {
            let path = wide(msi.as_os_str());
            let mut database = Msi(MSIHANDLE::default());
            // 여는 방식 자리의 널은 읽기 전용(MSIDBOPEN_READONLY)이다.
            ok(unsafe { MsiOpenDatabaseW(PCWSTR(path.as_ptr()), PCWSTR::null(), &mut database.0) }, "MSI 열기")?;
            Ok(Package { upgrade_code: property(&database, "UpgradeCode")?, version: property(&database, "ProductVersion")? })
        }

        fn installed(&self) -> Option<String> {
            let family = wide(std::ffi::OsStr::new(UPGRADE_CODE));
            let mut product = [0u16; 39];
            let found = unsafe { MsiEnumRelatedProductsW(PCWSTR(family.as_ptr()), None, 0, PWSTR(product.as_mut_ptr())) };
            if found != ERROR_SUCCESS.0 {
                return None;
            }
            let mut buf = [0u16; 64];
            let mut len = buf.len() as u32;
            let got = unsafe { MsiGetProductInfoW(PCWSTR(product.as_ptr()), w!("VersionString"), Some(PWSTR(buf.as_mut_ptr())), Some(&mut len)) };
            (got == ERROR_SUCCESS.0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
        }

        fn install(&self, msi: &Path, log: &Path) -> Result<i32, String> {
            let mut dir = [0u16; 260];
            let len = unsafe { GetSystemDirectoryW(Some(&mut dir)) } as usize;
            if len == 0 || len > dir.len() {
                return Err("시스템 폴더를 모른다".into());
            }
            let msiexec = PathBuf::from(String::from_utf16_lossy(&dir[..len])).join("msiexec.exe");
            let mut child = std::process::Command::new(msiexec)
                .arg("/i")
                .arg(msi)
                .args(["/qn", "/norestart", "/l*v"])
                .arg(log)
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map_err(|e| format!("msiexec 를 못 띄웠다: {e}"))?;
            let started = Instant::now();
            loop {
                match child.try_wait() {
                    Ok(Some(status)) => return Ok(status.code().unwrap_or(-1)),
                    Ok(None) if started.elapsed() < TIMEOUT => std::thread::sleep(Duration::from_millis(200)),
                    // 도중에 끊으면 반쯤 바뀐 채 남는다 — 그대로 두고 실패로만 답한다.
                    Ok(None) => return Err("설치가 10분 안에 안 끝났다".into()),
                    Err(e) => return Err(format!("msiexec 를 못 기다렸다: {e}")),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use ring::signature::KeyPair;
    use std::cell::RefCell;

    struct Fake {
        package: Package,
        installed: Option<&'static str>,
        code: i32,
        ran: RefCell<Vec<Vec<u8>>>,
    }

    impl Machine for Fake {
        fn package(&self, _msi: &Path) -> Result<Package, String> {
            Ok(self.package.clone())
        }
        fn installed(&self) -> Option<String> {
            self.installed.map(str::to_owned)
        }
        fn install(&self, msi: &Path, _log: &Path) -> Result<i32, String> {
            self.ran.borrow_mut().push(std::fs::read(msi).unwrap());
            Ok(self.code)
        }
    }

    fn fake(version: &str) -> Fake {
        Fake { package: Package { upgrade_code: UPGRADE_CODE.to_lowercase(), version: version.into() }, installed: Some("0.2.400"), code: 0, ran: RefCell::default() }
    }

    fn pair() -> (ring::signature::Ed25519KeyPair, String) {
        let pair = ring::signature::Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let public = base64::engine::general_purpose::STANDARD.encode(pair.public_key().as_ref());
        (pair, public)
    }

    fn try_install(machine: &Fake, version: &str, tamper: bool) -> Result<i32, String> {
        let (pair, public) = pair();
        let mut bytes = b"msi bytes".to_vec();
        let signature = base64::engine::general_purpose::STANDARD.encode(pair.sign(&bytes).as_ref());
        if tamper {
            bytes.push(b'!');
        }
        let room = std::env::temp_dir().join(format!("kasa-install-{}-{:?}", std::process::id(), std::thread::current().id()));
        let order = Order { path: PathBuf::new(), signature, version: version.into() };
        let outcome = install(machine, &public, &room, &order, &bytes);
        assert!(!room.join("kasaterm.msi").exists(), "옮겨 적은 파일은 남기지 않는다");
        let _ = std::fs::remove_dir_all(room);
        outcome
    }

    #[test]
    fn a_signed_newer_version_is_installed_from_the_private_copy() {
        let machine = fake("0.2.401");
        assert_eq!(try_install(&machine, "0.2.401", false), Ok(0));
        assert_eq!(*machine.ran.borrow(), [b"msi bytes".to_vec()]);
        assert_eq!(try_install(&Fake { code: 3010, ..fake("0.2.401") }, "0.2.401", false), Ok(3010));
        assert!(try_install(&Fake { code: 1603, ..fake("0.2.401") }, "0.2.401", false).unwrap_err().contains("1603"));
    }

    #[test]
    fn nothing_runs_unless_signature_identity_and_version_all_hold() {
        let refused = |machine: Fake, version: &str, tamper: bool, why: &str| {
            let said = try_install(&machine, version, tamper).unwrap_err();
            assert!(said.contains(why), "{said}");
            assert!(machine.ran.borrow().is_empty(), "{why}");
        };
        refused(fake("0.2.401"), "0.2.401", true, "서명");
        refused(fake("0.2.400"), "0.2.400", false, "새 버전이 아니다");
        refused(fake("0.2.99"), "0.2.99", false, "새 버전이 아니다");
        refused(fake("0.2.401"), "0.2.402", false, "0.2.402");
        refused(Fake { installed: None, ..fake("0.2.401") }, "0.2.401", false, "못 찾았다");
        let mut other = fake("0.2.401");
        other.package.upgrade_code = "{00000000-0000-0000-0000-000000000000}".into();
        refused(other, "0.2.401", false, "카사텀 설치 파일이 아니다");
    }

    #[test]
    fn an_order_names_a_local_file_and_a_plain_version() {
        let order = |path: &str, version: &str| Order::from_json(&json!({ "t": "install", "path": path, "signature": "s", "version": version }));
        assert!(order(r"C:\Users\k\AppData\Local\kasaterm\updates\self\kasaterm-0.2.401.msi", "0.2.401").is_some());
        for path in [r"\\server\share\a.msi", r"\\.\pipe\x", r"\\?\C:\a.msi", "a.msi", "/tmp/a.msi", "C:a.msi", ""] {
            assert!(order(path, "0.2.401").is_none(), "{path}");
        }
        for version in ["", "0.2", "0.2.401.1", "0.2.x"] {
            assert!(order(r"C:\a.msi", version).is_none(), "{version}");
        }
    }

    #[test]
    fn one_install_at_a_time() {
        let first = Busy::take().unwrap();
        assert!(busy() && Busy::take().is_none());
        drop(first);
        assert!(!busy());
    }

    #[test]
    fn the_key_and_the_product_are_the_ones_the_release_ships() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let read = |path: &str| std::fs::read_to_string(root.join(path)).unwrap();
        assert!(read("scripts/build-app.sh").contains(&format!("<string>{PUBLIC_KEY}</string>")));
        assert!(read("app/kasaterm/wix/main.wxs").contains(&format!("UpgradeCode='{}'", UPGRADE_CODE.trim_matches(['{', '}']))));
    }
}
