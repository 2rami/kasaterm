//! 화면 서비스(`kasaterm-screen`)와 잇는 앱 쪽 — 명부 기기·주인 폰을 넘기고, 서비스 카사넷 노드 주소를 받아 `/version` 의
//! `kasanet.screen_node` 로 싣는다(`docs/screen-service-split.md` 「앱 ↔ 서비스 제어 길」). 새 보는 쪽은 그 노드로 붙어 이 앱이 다시
//! 떠도 화면이 이어진다. 서비스가 없거나 규약 버전이 다르면 싣지 않고, 보는 쪽은 지금처럼 이 앱으로 붙는다.
//!
//! 길: Windows 는 서비스의 이름 파이프, macOS 는 상태 폴더의 유닉스 소켓. macOS 는 앱이 번들 안 도우미를 `SMAppService` 로 등록한다.
//! `KASATERM_SCREEN_SERVICE=off` 면 서비스를 안 쓴다. 서비스 설정은 설정 파일의 `screen_service`
//! (`{enabled, input, audio, source_mute, logon_screen}`, 없는 칸은 켬)를 넘긴다 — `enabled: false` 면 맥 도우미 등록을 푼다.

use std::io::{Read, Write};
use std::time::Duration;

use kasa_cast::service::{ask, PROTO};
use serde_json::{json, Value};

const RETRY: Duration = Duration::from_secs(5);
const EVERY: Duration = Duration::from_secs(2);

/// 받아 둔 MSI 를 서비스에 맡겨 관리자 확인 없이 깐다. 서비스가 서명·버전을 스스로 확인한다(`kasaterm-screen` 의 `install.rs`).
/// 끝날 때까지 기다리니 따로 연 스레드에서 부른다.
#[cfg(windows)]
pub(crate) fn install(msi: &std::path::Path, signature: &str, version: &str) -> Result<(), String> {
    let mut pipe = kasa_cast_host::service::connect_ctl().ok_or("화면 서비스가 없다")?;
    let order = json!({ "t": "install", "path": msi.display().to_string(), "signature": signature, "version": version });
    let reply = ask(&mut pipe, &order).map_err(|e| format!("화면 서비스와 끊겼다: {e}"))?;
    match reply.get("t").and_then(Value::as_str) {
        Some("installed") => Ok(()),
        _ => Err(reply.get("why").and_then(Value::as_str).unwrap_or("화면 서비스가 설치를 모른다").to_string()),
    }
}

/// 부팅 때 한 번 — 카사넷 노드가 선 뒤.
pub(crate) fn spawn() {
    if std::env::var("KASATERM_SCREEN_SERVICE").is_ok_and(|v| matches!(v.trim(), "0" | "off" | "false")) {
        return;
    }
    let enabled = screen_settings().and_then(|s| s.get("enabled").and_then(Value::as_bool)).unwrap_or(true);
    #[cfg(target_os = "macos")]
    mac::register(enabled);
    if !enabled {
        return;
    }
    #[cfg(any(windows, target_os = "macos"))]
    let _ = std::thread::Builder::new().name("screen-service-client".into()).spawn(run);
}

#[cfg(any(windows, target_os = "macos"))]
fn run() {
    let mut said_missing = false;
    loop {
        #[cfg(windows)]
        let stream = kasa_cast_host::service::connect_ctl();
        #[cfg(target_os = "macos")]
        let stream = mac::connect();
        match stream {
            Some(mut stream) => {
                said_missing = false;
                let why = session(&mut stream);
                kasa_device::kasanet::set_screen_node(None);
                eprintln!("[screen-service] 화면 서비스와 끊김: {why}");
            }
            None if !said_missing => {
                said_missing = true;
                eprintln!("[screen-service] 화면 서비스가 없다 — 보는 쪽은 이 앱으로 붙는다");
            }
            None => {}
        }
        std::thread::sleep(RETRY);
    }
}

fn session(io: &mut (impl Read + Write)) -> String {
    let hello = match ask(io, &json!({ "t": "hello", "proto": PROTO, "app": env!("CARGO_PKG_VERSION") })) {
        Ok(v) => v,
        Err(e) => return format!("hello: {e}"),
    };
    if hello.get("proto").and_then(Value::as_u64) != Some(u64::from(PROTO)) {
        // 버전이 다른 서비스와는 말을 섞지 않는다 — 업데이트가 맞춰 줄 때까지 이 앱이 보낸다.
        std::thread::sleep(Duration::from_secs(60));
        return format!("규약 버전이 다르다: {}", hello.get("proto").cloned().unwrap_or(Value::Null));
    }
    eprintln!(
        "[screen-service] 화면 서비스 {} 붙음 — 노드 {}",
        hello.get("version").and_then(Value::as_str).unwrap_or("?"),
        hello.pointer("/node/id").and_then(Value::as_str).map_or("?", |id| &id[..id.len().min(10)])
    );
    #[cfg(windows)]
    crate::win_update::service_installs(hello.get("install").and_then(Value::as_u64).unwrap_or(0) > 0);
    let mut sent = None;
    let mut sent_settings = None;
    loop {
        let settings = screen_settings();
        if settings.is_some() && sent_settings != settings {
            let mut body = settings.clone().unwrap_or_default();
            body["t"] = json!("settings");
            if let Err(e) = ask(io, &body) {
                return format!("settings: {e}");
            }
            sent_settings = settings;
        }
        let viewers = kasa_device::kasanet::screen_viewers();
        if sent.as_ref() != Some(&viewers) {
            let (machines, phones) = &viewers;
            let body = json!({
                "t": "allow",
                "machines": machines,
                "phones": phones.iter().map(|(id, until)| json!([id, until])).collect::<Vec<_>>(),
            });
            if let Err(e) = ask(io, &body) {
                return format!("allow: {e}");
            }
            sent = Some(viewers);
        }
        match ask(io, &json!({ "t": "status" })) {
            Ok(status) => kasa_device::kasanet::set_screen_node(status.get("node").cloned().filter(|n| n.get("id").is_some())),
            Err(e) => return format!("status: {e}"),
        }
        std::thread::sleep(EVERY);
    }
}

/// 설정 파일의 `screen_service` 칸 — 없으면 None(서비스가 쥔 값 그대로).
fn screen_settings() -> Option<Value> {
    let path = crate::socket::settings_file_path()?;
    let v: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    v.get("screen_service").filter(|s| s.is_object()).cloned()
}

#[cfg(target_os = "macos")]
mod mac {
    use std::os::unix::net::UnixStream;
    use std::path::PathBuf;

    use objc2_foundation::ns_string;
    use objc2_service_management::{SMAppService, SMAppServiceStatus};

    /// 앱 번들 안 LaunchAgent 정의(`Contents/Library/LaunchAgents/`) — `scripts/build-app.sh` 가 넣는다.
    const PLIST: &str = "com.kasa.kasaterm.screen.plist";

    /// 번들 안 도우미를 로그인 항목(백그라운드)으로 등록한다 — 등록하면 launchd 가 바로 띄우고 로그인마다 띄운다. 검증 실행·번들
    /// 밖(개발 실행)·macOS 13 이전은 건드리지 않는다(앱 안에서 보낸다).
    pub(super) fn register(enabled: bool) {
        // 도우미 등록은 기기에 하나뿐인 launchd 작업(`com.kasa.kasaterm.screen`)을 바꾼다. 다른 번들 id 의 사본(업데이트
        // 리그 `com.kasa.kasaterm.updaterig`)이 등록하면 그 작업의 부모 번들이 /tmp 사본으로 바뀐다(2026-12-21).
        let real_app = objc2_foundation::NSBundle::mainBundle().bundleIdentifier().is_some_and(|id| id.to_string() == "com.kasa.kasaterm");
        if crate::verification_run() || !real_app {
            return;
        }
        let in_bundle = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent()?.parent().map(|c| c.join("Library/LaunchAgents").join(PLIST)))
            .is_some_and(|p| p.is_file());
        if !in_bundle || objc2::runtime::AnyClass::get(c"SMAppService").is_none() {
            return;
        }
        let service = unsafe { SMAppService::agentServiceWithPlistName(ns_string!("com.kasa.kasaterm.screen.plist")) };
        let status = unsafe { service.status() };
        if !enabled {
            if status == SMAppServiceStatus::Enabled || status == SMAppServiceStatus::RequiresApproval {
                if let Err(e) = unsafe { service.unregisterAndReturnError() } {
                    eprintln!("[screen-service] 도우미 등록을 못 풀었다: {e}");
                }
            }
            return;
        }
        if status == SMAppServiceStatus::Enabled {
            let Some(elsewhere) = helper_outside_bundle() else { return };
            // 등록이 다른 번들(옛 사본·Sparkle 설치 임시 사본)을 가리킨다 — 그 도우미는 이 앱을 남으로 보고 화면 기록 권한도
            // 없어 바탕화면만 보낸다(2026-12-10). 이 번들로 다시 등록하면 launchd 가 여기 도우미를 띄운다.
            eprintln!("[screen-service] 화면 도우미가 이 번들 밖({})에서 돈다 — 이 번들로 다시 등록한다", elsewhere.display());
            if let Err(e) = unsafe { service.unregisterAndReturnError() } {
                eprintln!("[screen-service] 도우미 등록을 못 풀었다: {e}");
                return;
            }
        } else if status == SMAppServiceStatus::RequiresApproval {
            eprintln!("[screen-service] 화면 도우미가 「로그인 항목」에서 허용을 기다린다 — 시스템 설정 › 일반 › 로그인 항목");
            return;
        }
        match unsafe { service.registerAndReturnError() } {
            Ok(()) => eprintln!("[screen-service] 화면 도우미를 등록했다"),
            Err(e) => eprintln!("[screen-service] 화면 도우미를 등록 못 했다: {e}"),
        }
    }

    /// 돌고 있는 도우미의 실행 파일이 이 앱 번들 밖이면 그 경로. 도우미가 없거나 경로를 모르면 None — 그때는 손대지 않는다.
    fn helper_outside_bundle() -> Option<PathBuf> {
        use std::os::fd::AsRawFd;
        let contents = std::fs::canonicalize(std::env::current_exe().ok()?).ok()?.parent()?.parent()?.to_path_buf();
        let stream = connect()?;
        let mut pid: libc::pid_t = 0;
        let mut len = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
        let got = unsafe {
            libc::getsockopt(stream.as_raw_fd(), libc::SOL_LOCAL, libc::LOCAL_PEERPID, (&mut pid as *mut libc::pid_t).cast(), &mut len)
        };
        if got != 0 || pid <= 0 {
            return None;
        }
        let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
        let exe = PathBuf::from(String::from_utf8_lossy(&buf[..usize::try_from(n).ok().filter(|n| *n > 0)?]).into_owned());
        outside(&exe, &contents).then_some(exe)
    }

    pub(super) fn outside(helper: &std::path::Path, contents: &std::path::Path) -> bool {
        !helper.starts_with(contents.join("Library/LoginItems"))
    }

    #[cfg(test)]
    mod tests {
        use std::path::Path;

        #[test]
        fn a_helper_from_another_copy_of_the_app_is_outside() {
            let contents = Path::new("/Users/k/Applications/kasaterm.app/Contents");
            let mine = Path::new("/Users/k/Applications/kasaterm.app/Contents/Library/LoginItems/KasatermScreen.app/Contents/MacOS/kasaterm-screen");
            let staged = Path::new("/Users/k/Library/Caches/com.kasa.kasaterm/org.sparkle-project.Sparkle/Installation/a/b/kasaterm.app/Contents/Library/LoginItems/KasatermScreen.app/Contents/MacOS/kasaterm-screen");
            let old = Path::new("/Users/k/Applications/kasaterm.app.old-20261123/Contents/Library/LoginItems/KasatermScreen.app/Contents/MacOS/kasaterm-screen");
            assert!(!super::outside(mine, contents));
            assert!(super::outside(staged, contents));
            assert!(super::outside(old, contents), "a sibling copy shares the prefix as a string but not as a path");
        }
    }

    /// 상태 폴더의 제어 소켓 — 도우미와 같은 자리(`KASATERM_SCREEN_STATE` 가 있으면 거기).
    pub(super) fn connect() -> Option<UnixStream> {
        let dir = match std::env::var_os("KASATERM_SCREEN_STATE").filter(|d| !d.is_empty()) {
            Some(d) => PathBuf::from(d),
            None => PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support/kasaterm/screen"),
        };
        let stream = UnixStream::connect(dir.join("ctl.sock")).ok()?;
        stream.set_read_timeout(Some(std::time::Duration::from_secs(10))).ok()?;
        Some(stream)
    }
}
