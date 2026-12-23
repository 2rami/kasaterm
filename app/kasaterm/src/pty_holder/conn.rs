//! 제어·붙기 통로의 플랫폼 갈래. 유닉스는 세션 폴더의 0600 유닉스 소켓, Windows 는 그 폴더에서 이름을 지은
//! named pipe(현재 사용자만)다. 위 층은 같은 `Stream` 메서드(`connect`·`try_clone`·`set_read_timeout`·`shutdown`)만 쓴다.

#[cfg(unix)]
pub(crate) type Stream = std::os::unix::net::UnixStream;
#[cfg(windows)]
pub(crate) type Stream = super::pipe::Pipe;

#[cfg(windows)]
const PIPE_PREFIX: &str = r"\\.\pipe\";

/// 제어 「경로」(`<세션 폴더>\pty-holder.sock`)를 파이프 이름으로. 이미 파이프 이름이면(이전 버전의 개인 파이프 `via`)
/// 그대로다. 파이프 이름엔 폴더가 없으므로 세션 폴더를 해시해 넣는다 — 격리 리그와 사람 앱이 섞이지 않는다.
#[cfg(windows)]
pub(crate) fn pipe_name(endpoint: &std::path::Path) -> String {
    let text = endpoint.to_string_lossy();
    if text.starts_with(PIPE_PREFIX) {
        return text.into_owned();
    }
    format!("{PIPE_PREFIX}kasaterm-pty-holder-{}", dir_key(endpoint.parent().unwrap_or(endpoint)))
}

/// 세션 폴더마다 다른 짧은 이름. 대소문자만 다른 Windows 경로는 같은 폴더다.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn dir_key(dir: &std::path::Path) -> String {
    let text = dir.to_string_lossy().to_lowercase().replace('/', "\\");
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.trim_end_matches('\\').bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// 이 쥐는 프로세스만의 파이프. 버전 전환으로 공용 이름을 새 버전에 넘긴 뒤에도 자기 셸에 붙는 길이다.
#[cfg(windows)]
pub(crate) fn private_pipe(control: &std::path::Path, pid: u32) -> String {
    format!("{}-{pid}", pipe_name(control))
}

/// 이 세션 폴더에서 지금 열려 있는 개인 파이프와 그 주인 pid.
#[cfg(windows)]
pub(crate) fn private_pipes(control: &std::path::Path) -> Vec<(String, u32)> {
    let shared = pipe_name(control);
    let prefix = format!("{}-", shared.trim_start_matches(PIPE_PREFIX));
    std::fs::read_dir(PIPE_PREFIX)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let pid = name.strip_prefix(&prefix)?.parse().ok()?;
            Some((format!("{PIPE_PREFIX}{name}"), pid))
        })
        .collect()
}

/// 제어 통로를 받는 프로세스는 없는데 셸을 쥔 이전 버전이 남아 있나. 유닉스는 셸을 fd 째 넘겨 이전 버전이 남지 않는다.
pub(crate) fn left_behind(control: &std::path::Path) -> bool {
    #[cfg(windows)]
    return !private_pipes(control).is_empty();
    #[cfg(unix)]
    {
        let _ = control;
        false
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn each_session_folder_gets_its_own_short_name() {
        let a = super::dir_key(std::path::Path::new(r"C:\Users\me\.config\kasaterm"));
        assert_eq!(a, super::dir_key(std::path::Path::new(r"c:\users\ME\.config\kasaterm\")), "대소문자·끝 구분자만 다르면 같은 폴더");
        assert_ne!(a, super::dir_key(std::path::Path::new(r"C:\Users\me\AppData\Local\Temp\rig-1")));
        assert_eq!(a.len(), 16);
    }

    #[cfg(windows)]
    #[test]
    fn a_control_path_maps_to_a_pipe_and_a_pipe_stays_as_it_is() {
        let control = std::path::Path::new(r"C:\Users\me\.config\kasaterm\pty-holder.sock");
        let name = super::pipe_name(control);
        assert!(name.starts_with(r"\\.\pipe\kasaterm-pty-holder-"));
        assert_eq!(super::pipe_name(std::path::Path::new(&name)), name);
        assert_eq!(super::private_pipe(control, 42), format!("{name}-42"));
    }
}
