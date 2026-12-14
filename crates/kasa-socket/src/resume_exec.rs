//! 재시작 복원의 마지막 걸음 — `kasaterm-cli resume-exec <id>`.
//!
//! 앱은 되살릴 argv 를 소유자 전용 표(0600)로 남기고 칸에는 이 명령 한 줄만 친다. 도우미가 표를 읽고 **먼저 지운
//! 뒤** 그 argv 를 그대로 exec 한다. argv 를 셸 문법으로 바꿔 치지 않는 까닭은 OSC 7577 명세의 MUST 다 — 따옴표
//! 해석·셸 함수·별칭이 끼어들 틈이 없다. 셸의 전경 작업으로 돌고, 끝나면 칸은 원래 셸로 돌아온다. 표를 먼저
//! 지우므로 실패한 복원은 다시 돌지 않는다(명세: 실패한 재개는 되풀이하지 않는다).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};

/// 앱이 표를 쓰고 칸에 명령을 치기까지는 몇 초다. 그보다 훨씬 오래된 표는 다른 재시작의 찌꺼기다.
const TTL_SECS: u64 = 600;
const MAX_TICKET: u64 = 256 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ticket {
    argv: Vec<String>,
    #[serde(default)]
    cwd: Option<String>,
    created: u64,
}

/// 앱과 칸이 같이 보는 자리. 칸은 앱의 환경(TMPDIR)을 물려받으므로 같은 폴더가 나온다.
pub fn dir() -> PathBuf {
    #[cfg(unix)]
    let name = format!("kasaterm-resume-{}", unsafe { libc::getuid() });
    #[cfg(not(unix))]
    let name = "kasaterm-resume".to_string();
    std::env::temp_dir().join(name)
}

/// 표 번호 — 32자 소문자 hex. 경로 조각으로 쓰므로 다른 모양은 받지 않는다.
pub fn valid_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// 앱 쪽 — 표를 소유자 전용으로 새로 쓴다.
pub fn write_ticket(id: &str, argv: &[String], cwd: Option<&str>) -> Result<()> {
    ensure!(valid_id(id), "resume ticket id must be 32 lowercase hex digits");
    ensure!(!argv.is_empty(), "resume ticket needs a program");
    let dir = dir();
    let _guard = private_dir(&dir)?;
    let body = serde_json::to_vec(&Ticket { argv: argv.to_vec(), cwd: cwd.map(str::to_owned), created: now() })?;
    let mut file = create_private(&dir.join(format!("{id}.json")))?;
    file.write_all(&body)?;
    file.sync_all()?;
    Ok(())
}

/// 도우미 쪽. 성공하면 돌아오지 않는다(유닉스는 exec, Windows 는 자식 종료 코드로 끝낸다).
pub fn run(args: &[String]) -> anyhow::Error {
    match exec(args) {
        Ok(never) => match never {},
        Err(error) => error.context("다시 켜지 못했어요"),
    }
}

fn exec(args: &[String]) -> Result<std::convert::Infallible> {
    let [id] = args else { bail!("usage: kasaterm-cli resume-exec <id>") };
    ensure!(valid_id(id), "잘못된 번호예요");
    let dir = dir();
    let _guard = private_dir(&dir)?;
    let path = dir.join(format!("{id}.json"));
    let mut raw = Vec::new();
    open_private(&path)?.take(MAX_TICKET).read_to_end(&mut raw)?;
    std::fs::remove_file(&path).context("기록을 지우지 못해 실행하지 않았어요")?;
    let ticket: Ticket = serde_json::from_slice(&raw).context("기록을 읽지 못했어요")?;
    let age = now().checked_sub(ticket.created).filter(|age| *age <= TTL_SECS);
    ensure!(age.is_some(), "오래된 기록이에요");
    let (program, rest) = ticket.argv.split_first().ok_or_else(|| anyhow!("실행할 프로그램이 없어요"))?;
    ensure!(
        ticket.argv.iter().chain(&ticket.cwd).all(|s| !s.chars().any(char::is_control)),
        "기록에 제어 문자가 있어요"
    );
    if let Some(cwd) = ticket.cwd.as_deref() {
        ensure!(Path::new(cwd).is_absolute() && Path::new(cwd).is_dir(), "폴더가 없어요: {cwd}");
        std::env::set_current_dir(cwd).with_context(|| format!("폴더로 가지 못했어요: {cwd}"))?;
    }
    let resolved = resolve(program).ok_or_else(|| anyhow!("PATH 에서 {program} 을 찾지 못했어요"))?;
    let mut command = std::process::Command::new(&resolved);
    command.args(rest);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.arg0(program);
        Err(command.exec().into())
    }
    #[cfg(not(unix))]
    {
        let status = command.status().with_context(|| format!("{program} 을 띄우지 못했어요"))?;
        std::process::exit(status.code().unwrap_or(1));
    }
}

/// 맨 이름은 지금 셸 환경의 PATH 에서 찾는다(명세: 보고한 프로세스의 PATH 가 아니다). 상대 PATH 조각은
/// 현재 폴더의 같은 이름 파일을 집을 수 있어 건너뛴다. 절대 경로는 그대로.
fn resolve(program: &str) -> Option<PathBuf> {
    let path = Path::new(program);
    if path.is_absolute() {
        return path.is_file().then(|| path.to_path_buf());
    }
    if program.contains(['/', '\\']) {
        return None;
    }
    #[cfg(windows)]
    let exts: Vec<String> = std::iter::once(String::new())
        .chain(
            std::env::var("PATHEXT")
                .unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into())
                .split(';')
                .filter(|e| !e.is_empty())
                .map(str::to_owned),
        )
        .collect();
    #[cfg(not(windows))]
    let exts = [String::new()];
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .filter(|dir| dir.is_absolute())
        .flat_map(|dir| exts.iter().map(move |ext| dir.join(format!("{program}{ext}"))))
        .find(|candidate| executable(candidate))
}

#[cfg(unix)]
fn executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn executable(path: &Path) -> bool {
    path.is_file()
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(unix)]
struct DirGuard;

#[cfg(unix)]
fn private_dir(dir: &Path) -> Result<DirGuard> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    match std::fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error).with_context(|| format!("{} 를 만들지 못했어요", dir.display())),
    }
    let meta = std::fs::symlink_metadata(dir)?;
    ensure!(
        meta.file_type().is_dir() && meta.uid() == unsafe { libc::getuid() } && meta.mode() & 0o077 == 0,
        "{} 가 나만 쓰는 폴더가 아니에요",
        dir.display()
    );
    Ok(DirGuard)
}

#[cfg(unix)]
fn create_private(path: &Path) -> Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    Ok(std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?)
}

#[cfg(unix)]
fn open_private(path: &Path) -> Result<std::fs::File> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .context("기록이 없어요(이미 썼거나 다른 기기의 번호예요)")?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.uid() == unsafe { libc::getuid() } && meta.mode() & 0o077 == 0,
        "나만 읽는 기록이 아니라 실행하지 않았어요"
    );
    Ok(file)
}

#[cfg(windows)]
fn private_dir(dir: &Path) -> Result<crate::private_store::DirGuard> {
    Ok(crate::private_store::ensure_dir(dir)?)
}

#[cfg(windows)]
fn create_private(path: &Path) -> Result<std::fs::File> {
    Ok(crate::private_store::create_new(path)?)
}

#[cfg(windows)]
fn open_private(path: &Path) -> Result<std::fs::File> {
    crate::private_store::open_existing(path, false).context("기록이 없어요(이미 썼거나 다른 기기의 번호예요)")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_only_lowercase_hex_of_fixed_length() {
        assert!(valid_id("0123456789abcdef0123456789abcdef"));
        for bad in ["", "../../etc/passwd", "0123456789ABCDEF0123456789ABCDEF", "0123456789abcdef0123456789abcde"] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn ticket_is_owner_only_and_consumed_before_running() {
        use std::os::unix::fs::MetadataExt;
        let id = "feedfacefeedfacefeedfacefeedface";
        let _ = std::fs::remove_file(dir().join(format!("{id}.json")));
        write_ticket(id, &["definitely-not-a-real-program-7577".into()], None).unwrap();
        let path = dir().join(format!("{id}.json"));
        assert_eq!(std::fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
        let error = format!("{:#}", run(&[id.to_string()]));
        assert!(error.contains("PATH"), "{error}");
        assert!(!path.exists(), "a failed resume must not leave its ticket to run again");
        let again = format!("{:#}", run(&[id.to_string()]));
        assert!(again.contains("기록이 없어요"), "{again}");
    }

    #[test]
    fn bare_names_resolve_only_through_absolute_path_entries() {
        assert!(resolve("./x").is_none());
        assert!(resolve("a/b").is_none());
        #[cfg(unix)]
        assert_eq!(resolve("/bin/sh"), Some(PathBuf::from("/bin/sh")));
    }
}
