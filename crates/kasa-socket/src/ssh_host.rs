//! ssh 주소(`ssh://[user@]host[:port]`)로 붙는 기기의 약속 — 처음 붙이는 CLI(`machines connect ssh://…`)와
//! 그 뒤 길을 지키는 앱(명부 터널)이 같은 자리·같은 명령을 써야 한쪽이 띄운 서버를 다른 쪽이 찾는다.
//!
//! 저쪽 서버는 `~/.local/bin/kasa-serve-web` 이고 `~/.local/state/kasaterm/serve.sock` 하나만 연다.
//! 네트워크 포트는 열지 않는다 — 앱은 ssh `-L <로컬 포트>:<소켓>` 으로 끌어온다.

/// 저쪽 홈 기준 실행 파일 자리. sudo 없이 쓸 수 있는 사용자 자리다.
pub const REMOTE_BIN: &str = ".local/bin/kasa-serve-web";
/// 저쪽 홈 기준 서버 소켓. 폴더는 서버가 0700 으로 만든다.
pub const REMOTE_SOCKET: &str = ".local/state/kasaterm/serve.sock";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SshAddress {
    pub user: Option<String>,
    pub host: String,
    pub port: Option<u16>,
}

impl SshAddress {
    /// `ssh://[user@]host[:port]` 만 받는다. 경로·질의·비밀번호는 받지 않는다 — 비밀번호는 ssh 가 칸에서 묻는다.
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let rest = text
            .strip_prefix("ssh://")
            .ok_or_else(|| "ssh://[user@]host[:port] 꼴이어야 해요".to_string())?;
        let rest = rest.strip_suffix('/').unwrap_or(rest);
        if rest.is_empty() || rest.contains(['/', '?', '#']) {
            return Err("ssh 주소에는 [user@]host[:port] 만 넣어 주세요".into());
        }
        if rest.chars().any(|c| c.is_control() || c.is_whitespace())
            || rest.contains([';', '|', '&', '$', '`', '\'', '"', '<', '>', '\\'])
        {
            return Err("ssh 주소에 공백·따옴표·셸 기호를 넣을 수 없어요".into());
        }
        let (user, hostport) = match rest.rsplit_once('@') {
            Some((u, h)) => {
                if u.is_empty() || u.contains(':') {
                    return Err("사용자 이름이 비었거나 비밀번호가 들어 있어요 — 비밀번호는 접속할 때 칸에서 쳐요".into());
                }
                (Some(u.to_string()), h)
            }
            None => (None, rest),
        };
        let (host, port) = if let Some(inner) = hostport.strip_prefix('[') {
            let (h, after) = inner.split_once(']').ok_or_else(|| "IPv6 주소의 ] 가 없어요".to_string())?;
            let port = match after {
                "" => None,
                p => Some(parse_port(p.strip_prefix(':').ok_or_else(|| "IPv6 주소 뒤에는 :포트만 와요".to_string())?)?),
            };
            (h.to_string(), port)
        } else {
            match hostport.split_once(':') {
                Some((h, p)) => (h.to_string(), Some(parse_port(p)?)),
                None => (hostport.to_string(), None),
            }
        };
        if host.is_empty() || host.starts_with('-') {
            return Err("호스트가 비었거나 - 로 시작해요".into());
        }
        if user.as_deref().is_some_and(|u| u.starts_with('-')) {
            return Err("사용자 이름이 - 로 시작해요".into());
        }
        Ok(Self { user, host, port })
    }

    /// 명부에 적고 ssh 에 그대로 넘기는 꼴. OpenSSH 7.7 부터 대상 자리에 이 URI 를 받는다.
    pub fn uri(&self) -> String {
        let host = if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        let user = self.user.as_deref().map(|u| format!("{u}@")).unwrap_or_default();
        let port = self.port.map(|p| format!(":{p}")).unwrap_or_default();
        format!("ssh://{user}{host}{port}")
    }
}

fn parse_port(text: &str) -> Result<u16, String> {
    text.parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(|| format!("포트 「{text}」를 읽지 못했어요"))
}

pub fn remote_bin(home: &str) -> String {
    format!("{}/{REMOTE_BIN}", home.trim_end_matches('/'))
}

pub fn remote_socket(home: &str) -> String {
    format!("{}/{REMOTE_SOCKET}", home.trim_end_matches('/'))
}

/// 저쪽 셸이 sh·bash·zsh·fish 어느 것이든 한 낱말로 읽는 작은따옴표 꼴.
pub fn quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\\''"))
}

/// 서버가 없으면 띄우고 있으면 그대로 두는 명령. 답은 JSON 한 줄(`started`·`version`·`sessions`).
pub fn ensure_command(home: &str) -> String {
    format!("{} --socket {} --detach", quote(&remote_bin(home)), quote(&remote_socket(home)))
}

/// 사람이 칸에서 비밀번호로 한 번 들어온 연결(마스터)을 앱의 터널이 이어 쓰는 자리. 열쇠로 들어가는 기기는
/// 마스터가 없어 ssh 가 이 자리를 지나 평소처럼 붙는다. macOS 의 소켓 경로 한도(104)와 ssh 가 붙이는
/// 임시 꼬리(17자)를 같이 넣으려고 짧은 /tmp 에 둔다. 남이 먼저 만든 폴더·링크면 쓰지 않는다.
#[cfg(unix)]
pub fn control_path() -> Option<String> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    let uid = unsafe { libc::getuid() };
    let dir = std::path::PathBuf::from(format!("/tmp/kasaterm-ssh-{uid}"));
    let _ = std::fs::DirBuilder::new().mode(0o700).create(&dir);
    let meta = std::fs::symlink_metadata(&dir).ok()?;
    if !meta.is_dir() || meta.uid() != uid || meta.permissions().mode() & 0o077 != 0 {
        return None;
    }
    Some(format!("{}/%C", dir.display()))
}

#[cfg(not(unix))]
pub fn control_path() -> Option<String> {
    None
}

pub fn control_args() -> Vec<String> {
    control_path().map(|p| vec!["-o".to_string(), format!("ControlPath={p}")]).unwrap_or_default()
}

/// 저쪽 OS·CPU → 올릴 실행 파일 이름의 꼬리. 첫 버전은 macOS(arm64)·Linux(x86_64·aarch64)다.
pub fn target_triple(os: &str, arch: &str) -> Option<&'static str> {
    match (os.trim(), arch.trim()) {
        ("Darwin", "arm64" | "aarch64") => Some("aarch64-apple-darwin"),
        ("Linux", "x86_64" | "amd64") => Some("x86_64-unknown-linux-musl"),
        ("Linux", "aarch64" | "arm64") => Some("aarch64-unknown-linux-musl"),
        _ => None,
    }
}

/// 버전마다의 서버 실행 파일이 붙는 곳 — 받는 쪽은 `v<버전>/<이름>` 과 그 `.sha256` 을 받는다.
pub const RELEASE_DOWNLOAD: &str = "https://github.com/2rami/kasaterm/releases/download/";

/// 릴리스에 붙는 실행 파일 이름(`.github/workflows/kasa-serve-remote.yml`).
pub fn asset_name(triple: &str) -> String {
    format!("kasa-serve-web-{triple}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_addresses() {
        let a = SshAddress::parse("ssh://alice@build.example.com:2222").unwrap();
        assert_eq!(a, SshAddress { user: Some("alice".into()), host: "build.example.com".into(), port: Some(2222) });
        assert_eq!(a.uri(), "ssh://alice@build.example.com:2222");
        let b = SshAddress::parse("ssh://mini/").unwrap();
        assert_eq!(b.uri(), "ssh://mini");
        let c = SshAddress::parse("ssh://me@[::1]:22").unwrap();
        assert_eq!((c.host.as_str(), c.port), ("::1", Some(22)));
        assert_eq!(c.uri(), "ssh://me@[::1]:22");
    }

    #[test]
    fn rejects_unsafe_addresses() {
        for bad in [
            "mini",
            "ssh://",
            "ssh://-oProxyCommand=x",
            "ssh://a b",
            "ssh://u:pw@host",
            "ssh://host:0",
            "ssh://host:99999",
            "ssh://host/path",
            "ssh://host?x=1",
            "ssh://h;reboot",
            "ssh://-u@host",
        ] {
            assert!(SshAddress::parse(bad).is_err(), "accepted {bad}");
        }
    }

    #[test]
    fn ensure_command_quotes_paths() {
        assert_eq!(
            ensure_command("/home/o'neil/"),
            "'/home/o'\\''neil/.local/bin/kasa-serve-web' --socket '/home/o'\\''neil/.local/state/kasaterm/serve.sock' --detach"
        );
    }

    #[test]
    fn maps_targets() {
        assert_eq!(target_triple("Linux", "x86_64"), Some("x86_64-unknown-linux-musl"));
        assert_eq!(target_triple("Linux", "aarch64"), Some("aarch64-unknown-linux-musl"));
        assert_eq!(target_triple("Darwin", "arm64"), Some("aarch64-apple-darwin"));
        assert_eq!(target_triple("Darwin", "x86_64"), None);
        assert_eq!(target_triple("FreeBSD", "amd64"), None);
    }
}
