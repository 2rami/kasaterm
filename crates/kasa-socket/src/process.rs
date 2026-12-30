/// `Command` with the console window suppressed on Windows. kasaterm is a GUI
/// (non-console) process, so spawning a console program (git, etc.) flashes a
/// fresh console window each call — and a polled spawn flashes it on a loop.
/// CREATE_NO_WINDOW keeps it hidden. No-op on other platforms.
pub fn no_window_command<S: AsRef<std::ffi::OsStr>>(program: S) -> std::process::Command {
    // `mut` 는 아래 windows 블록이 쓴다 — 떼면 그쪽 빌드가 깨지므로
    // 다른 플랫폼에서만 나는 경고를 끈다.
    #[allow(unused_mut)]
    let mut c = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

/// 자식이 `limit` 안에 끝났을 때만 그 출력. 느린 디스크·잠긴 git 이 부른 쪽을 붙들지 않게 넘으면 끝낸다.
/// 출력이 파이프 버퍼(64KB)보다 작은 명령에만 쓴다.
pub fn output_within(mut command: std::process::Command, limit: std::time::Duration) -> Option<std::process::Output> {
    let mut child = command.stdout(std::process::Stdio::piped()).spawn().ok()?;
    let deadline = std::time::Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return child.wait_with_output().ok(),
            Ok(None) if std::time::Instant::now() < deadline => std::thread::sleep(std::time::Duration::from_millis(4)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}
