//! cmux-compatible Unix-socket JSON-RPC server.
//!
//! This crate intentionally mirrors cmux's wire format (line-delimited
//! JSON over a Unix socket at `$CMUX_SOCKET_PATH` / `$KASATERM_SOCKET_PATH`)
//! so any agent that speaks the cmux protocol — currently Claude Code's
//! teammateMode proposal in anthropics/claude-code#36926 — can drive a
//! kasaterm session with no protocol shim. The cmux project's own CLI
//! (`cmux notify`, `cmux split`, etc.) also targets the same socket
//! contract.
//!
//! The crate stays renderer- and runtime-agnostic. It owns the listener
//! thread, the line-delimited JSON framing, and the request/response
//! routing. Concrete command behavior (split this pane, send these
//! bytes, list workspaces) lives behind the `Backend` trait — host apps
//! plug in whatever data source they have (tmux-bridge today,
//! portable-pty later) without the protocol layer caring.
//!
//! Frames are line-delimited JSON objects. Each request carries an `id`,
//! a `method` (e.g. `surface.split`), and a `params` object. Responses
//! echo the `id` and carry either `ok: true` with a `result` value or
//! `ok: false` with an `error` object. See `protocol.rs` for the exact
//! shapes.

/// `kasaterm-cli` 본체. 바이너리와 `kasa tui`(멀티콜)가 같이 부른다.
pub mod cli;
pub mod process;
#[cfg(any(test, feature = "test-support"))]
pub mod test_support;
/// 실행마다 싣는 짧은 시작 안내와 `kasaterm-cli guide` 주제별 원문.
pub mod guidance;
pub mod inline_results;
pub mod inline_media;
pub mod inline_outputs;
pub mod backend;
pub mod app_control;
pub mod agent_choice;
pub mod board;
pub mod claims;
pub mod claude_trust;
pub mod methods;
pub mod peers;
pub mod pkill;
pub mod protocol;
pub mod server;
pub mod sessions;
pub mod session_storage;
pub mod shared_rooms;
/// 재시작 복원 도우미 `kasaterm-cli resume-exec` — 소유자 전용 표를 읽고 지운 뒤 argv 그대로 exec.
pub mod resume_exec;
pub mod roster;
/// 칸에 쳐 넣는 명령 줄을 그 칸 셸(POSIX·fish·PowerShell·cmd) 문법으로.
pub mod shell_line;
pub mod shell_wire;
pub mod folder_tar;
pub mod ssh_host;
pub mod transport;
pub mod ultracode;
pub mod transfer;
pub mod tell;
/// Windows 소유자 전용 저장소(tell 장부·관문 보관함) — Unix 0700/0600 의 대응.
#[cfg(windows)]
pub mod private_store;
#[cfg(target_os = "macos")]
pub mod lid_away;
pub mod disk_guard;
pub mod memo;
pub mod session_end;
#[cfg(feature = "app-update")]
pub mod app_restart;
#[cfg(feature = "app-update")]
pub mod app_update;

pub use backend::{Backend, SplitDirection};
pub use protocol::{ErrorObj, Request, Response};
pub use server::Server;

/// 홈 디렉토리 — HOME(unix·Git bash) → USERPROFILE(Windows GUI 프로세스는 HOME
/// 미설정) 순. 둘 다 없으면 None — 호출부가 빈 PathBuf 로 폴백하면 종전 동작과 동일.
/// `std::env::var("HOME")` 의 자리 — Windows 는 HOME 이 없고 USERPROFILE 만 있다.
/// 명부(machines.json)·터널·페르소나가 이걸 안 거치고 HOME 만 보다가 Windows 에서
/// 「명부를 저장하지 못했어요」로 기계 추가가 막혔다(2026-09-13).
pub fn home_var() -> Result<String, std::env::VarError> {
    match std::env::var("HOME") {
        Ok(h) if !h.is_empty() => Ok(h),
        _ => std::env::var("USERPROFILE"),
    }
}

pub fn home_dir() -> Option<std::path::PathBuf> {
    std::env::var("HOME")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("USERPROFILE").ok().filter(|s| !s.is_empty()))
        .map(std::path::PathBuf::from)
}

/// 명부 파일 경로. env `KASATERM_MACHINES_FILE` 이 있으면 그 파일(검증용 인스턴스가
/// 설정 화면의 쓰기까지 격리하려고 준다). env `KASATERM_MACHINES`(JSON 본문)만 걸린
/// 인스턴스는 None — 그런 버전은 사용자 명부를 읽지도 쓰지도 않는다.
pub fn machines_path() -> Option<std::path::PathBuf> {
    if let Some(path) = std::env::var_os("KASATERM_MACHINES_FILE").filter(|p| !p.is_empty()) {
        return Some(path.into());
    }
    if std::env::var_os("KASATERM_MACHINES").is_some() {
        return None;
    }
    Some(std::path::Path::new(&home_var().ok()?).join(".config/kasaterm/machines.json"))
}

/// 닫혀서 되살리기를 기다리는 칸의 표식 파일. 있으면 그 칸은 새 일을 받지 않는다.
pub fn closing_marker(pane: &str) -> Option<std::path::PathBuf> {
    let id = pane.strip_prefix('%').filter(|id| !id.is_empty() && id.bytes().all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c)))?;
    let socket = std::env::var("KASATERM_SOCKET_PATH").ok()?;
    Some(std::path::PathBuf::from(format!("{socket}.closing")).join(id))
}

/// collab 마커·메시지 루트. unix 는 `/tmp/kasaterm-collab` 리터럴 유지 — sh 훅·
/// statusline 등 스크립트가 같은 리터럴을 참조한다. Windows 는 `%TEMP%` 기준 —
/// Git bash 가 `/tmp` 를 `%TEMP%` 로 마운트하므로 스크립트와 같은 디렉토리로 만난다.
pub fn collab_root() -> std::path::PathBuf {
    if let Some(root) = isolated_collab_root() { return root; }
    if cfg!(windows) {
        std::env::temp_dir().join("kasaterm-collab")
    } else {
        std::path::PathBuf::from("/tmp/kasaterm-collab")
    }
}

/// Native verification apps must not write, sweep or unlink the production
/// character registry, even when their TMPDIR/socket is different.
pub fn isolated_collab_root() -> Option<std::path::PathBuf> {
    if let Some(root) = std::env::var_os("KASATERM_COLLAB_ROOT").filter(|v| !v.is_empty()) {
        return Some(root.into());
    }
    let verification = std::env::var_os("KASATERM_WINDOW_SIZE").is_some()
        || std::env::var_os("KASATERM_WINDOW_POS").is_some();
    verification_collab_root(verification, std::env::var_os("KASATERM_SESSION_FILE").as_deref(), std::process::id())
}

fn verification_collab_root(verification: bool, session: Option<&std::ffi::OsStr>, pid: u32) -> Option<std::path::PathBuf> {
    let session = session.filter(|v| verification && !v.is_empty())?;
    Some(std::path::Path::new(session).parent()?.join(format!("kasaterm-collab-verify-{pid}")))
}

/// pane↔sid bind 마커(`kasaterm-bound-<safe id>`). `collab_root` 과 같은 이유로
/// 플랫폼마다 갈린다 — 쓰는 쪽은 sh 훅(`kasaterm-bind-transcript.sh`)이라 리터럴
/// `/tmp` 를 쓰고, Windows 의 Git bash 에선 그게 `%TEMP%` 다. 지우는 쪽(GUI)이
/// 리터럴을 그대로 따라 하면 Windows 에서 영영 못 지운다.
pub fn bound_marker_path(safe_id: &str) -> std::path::PathBuf {
    let name = format!("kasaterm-bound-{safe_id}");
    if let Some(root) = isolated_collab_root() { return root.join(name); }
    if cfg!(windows) {
        std::env::temp_dir().join(name)
    } else {
        std::path::PathBuf::from("/tmp").join(name)
    }
}

#[cfg(test)]
mod collab_isolation_tests {
    use super::*;

    #[test]
    fn verification_registry_never_shares_production_or_another_probe() {
        let session = Some(std::ffi::OsStr::new("/probe/session.json"));
        let one = verification_collab_root(true, session, 101).unwrap();
        assert_eq!(one, std::path::PathBuf::from("/probe/kasaterm-collab-verify-101"));
        assert_ne!(one, verification_collab_root(true, session, 102).unwrap());
        assert!(verification_collab_root(false, session, 101).is_none());
        assert!(verification_collab_root(true, None, 101).is_none());
    }
}
