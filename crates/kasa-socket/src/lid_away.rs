//! 「덮어도 마저 하기」가 남긴 것 걷기. 그 기능은 `pmset disablesleep` 로 맥북 잠자기를 막아 두고, 앱이 죽으면
//! LaunchAgent 감시가 풀게 했다. 기능은 없앴지만 그 값은 재부팅 뒤에도 남으므로, 막아 둔 채 새 버전으로 넘어온
//! 맥을 앱이 켜질 때 한 번 풀어 준다. sudoers 규칙만은 비밀번호가 있어야 지울 수 있어 사람이
//! `kasaterm-cli lid-away uninstall` 로 지운다(설치된 규칙 파일의 머리말도 그 명령을 가리킨다).

use anyhow::{anyhow, bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

const SUDOERS_PATH: &str = "/etc/sudoers.d/kasaterm-lid-away";
const LAUNCH_LABEL: &str = "com.kasaterm.lid-away-watchdog";
const PMSET: &str = "/usr/bin/pmset";

/// 이전 버전이 잠자기를 막아 둔 동안 고쳐 쓰던 파일 — 있으면 아직 막혀 있을 수 있다.
fn armed(home: &Path) -> PathBuf {
    home.join(".config/kasaterm/lid-away.armed")
}

fn script(home: &Path) -> PathBuf {
    home.join(".config/kasaterm/lid-away-watchdog.sh")
}

fn plist(home: &Path) -> PathBuf {
    home.join(format!("Library/LaunchAgents/{LAUNCH_LABEL}.plist"))
}

fn allow_sleep() -> Result<()> {
    let output = Command::new("/usr/bin/sudo")
        .args(["-n", PMSET, "-a", "disablesleep", "0"])
        .output()
        .context("pmset 실행 실패")?;
    if !output.status.success() {
        bail!("잠자기 막음을 못 풀었어요: {}", String::from_utf8_lossy(&output.stderr).trim());
    }
    Ok(())
}

fn stop_watchdog() {
    // SAFETY: getuid 는 실패하지 않는다.
    let uid = unsafe { libc::getuid() };
    let _ = Command::new("/bin/launchctl").args(["bootout", &format!("gui/{uid}/{LAUNCH_LABEL}")]).output();
}

/// 막음을 풀고 감시를 걷는다. 못 풀었으면 감시를 남긴다 — 90초 뒤 감시가 풀고, 다음에 켜질 때 다시 걷는다.
fn retire_in(home: &Path, allow_sleep: impl FnOnce() -> Result<()>, stop_watchdog: impl FnOnce()) -> Result<()> {
    let (armed, script, plist) = (armed(home), script(home), plist(home));
    if armed.exists() {
        allow_sleep()?;
        std::fs::remove_file(&armed)?;
    }
    if plist.exists() || script.exists() {
        stop_watchdog();
        for path in [plist, script] {
            let _ = std::fs::remove_file(path);
        }
    }
    Ok(())
}

/// 앱이 켜질 때 부른다. 남은 것이 없으면 파일 셋을 보고 끝난다.
pub fn retire() {
    let Some(home) = crate::home_dir() else { return };
    if let Err(error) = retire_in(&home, allow_sleep, stop_watchdog) {
        eprintln!("[lid-away] {error:#}");
    }
}

/// 사람의 터미널에서 돈다 — sudo 가 비밀번호를 묻는다.
pub fn uninstall() -> Result<String> {
    let home = crate::home_dir().ok_or_else(|| anyhow!("HOME 을 모르겠어요"))?;
    retire_in(&home, allow_sleep, stop_watchdog)?;
    if !Path::new(SUDOERS_PATH).exists() {
        return Ok("남은 것이 없어요".into());
    }
    let removed = Command::new("/usr/bin/sudo").args(["rm", "-f", SUDOERS_PATH]).status();
    if !removed.is_ok_and(|s| s.success()) {
        bail!("{SUDOERS_PATH} 를 못 지웠어요");
    }
    Ok("지웠어요 — 이 맥은 덮으면 바로 잠들어요".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn home(name: &str) -> PathBuf {
        let home = std::env::temp_dir().join(format!("kasaterm-lid-away-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        for path in [armed(&home), script(&home), plist(&home)] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        home
    }

    #[test]
    fn a_mac_left_unable_to_sleep_is_released_before_the_watchdog_goes() {
        let home = home("released");
        let stopped = Cell::new(false);
        retire_in(&home, || { assert!(!stopped.get()); Ok(()) }, || stopped.set(true)).unwrap();
        assert!(stopped.get());
        for path in [armed(&home), script(&home), plist(&home)] {
            assert!(!path.exists(), "{}", path.display());
        }
        retire_in(&home, || panic!("막은 적 없으면 pmset 을 부르지 않는다"), || panic!("감시도 없다")).unwrap();
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn the_watchdog_stays_when_sleep_cannot_be_released() {
        let home = home("stuck");
        assert!(retire_in(&home, || bail!("sudo 없음"), || panic!("감시까지 걷으면 아무도 못 푼다")).is_err());
        assert!(armed(&home).exists() && plist(&home).exists() && script(&home).exists());
        std::fs::remove_dir_all(home).unwrap();
    }
}
