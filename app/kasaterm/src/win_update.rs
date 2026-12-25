//! Windows 새 버전 — 피드를 보고 MSI 를 받아 EdDSA 서명을 확인한다. 「다시 켜기」면 화면 서비스(LocalSystem)에 설치를 맡기고, 깔리면 앱을
//! 다시 띄운다 — 관리자 확인(UAC)이 없어 아무도 없을 때도 끝난다. 서비스가 설치를 모르거나 못 했으면 예전처럼 도우미에 넘겨 앱이 정상
//! 종료한 뒤 `msiexec /passive` 로 설치하고, 사람이 관리자 확인을 누른다. 피드·확인 주기는 `win_sparkle.rs`, 서명 확인과
//! 갈아 끼우기 도우미는 원격 업데이트 창구(`kasa_socket::app_update`)와 같은 것을 쓴다.
//!
//! WinSparkle 을 걷은 까닭: 그 창은 OS 모양으로 고정이라 새 버전 카드(`update_card.rs`)와 겉모습을 맞출 수 없었다.
//! 받은 MSI 는 확인을 마친 것만 `.msi` 이름을 갖는다 — 확인 전 파일(`.part`)은 다시 켜기에 쓰이지 않는다.

use crate::update_card::Action;

#[cfg(not(windows))]
pub(crate) fn available() -> bool {
    false
}

#[cfg(not(windows))]
pub(crate) fn tick() {}

/// 사람이 누른 「업데이트 확인」 — 업데이터가 없는 버전은 부르는 쪽이 먼저 거른다.
#[cfg(not(windows))]
pub(crate) fn check_now() {}

#[cfg(not(windows))]
pub(crate) fn respond(_action: Action, _proxy: &winit::event_loop::EventLoopProxy<crate::UserEvent>) {}

/// 「건너뛰기」한 버전 — 그 버전이거나 더 이전 버전이면 다시 알리지 않는다.
#[cfg(windows)]
const SKIPPED_KEY: &str = "update_notice_dismissed";

#[cfg(any(windows, test))]
fn should_offer(found: &str, skipped: Option<&str>) -> bool {
    match skipped {
        Some(closed) => closed != found && !crate::win_sparkle::version_newer(closed, found),
        None => true,
    }
}

/// 받은 파일 이름 — 확인 전은 `.part`, 확인을 마치면 `.msi`.
#[cfg(any(windows, test))]
fn file_names(version: &str) -> (String, String) {
    (format!("kasaterm-{version}.msi.part"), format!("kasaterm-{version}.msi"))
}

/// 도우미 작업 id — `app_restart::valid_job_id` 를 지키는 글자만.
#[cfg(any(windows, test))]
fn job_id(version: &str, now_ms: u64) -> String {
    let safe: String = version.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    format!("self-{safe}-{now_ms}")
}

#[cfg(windows)]
pub(crate) use imp::{available, by_itself, check_now, init, respond, service_installs, take_hurry, tick};

#[cfg(windows)]
mod imp {
    use super::*;
    use crate::update_card::{self, Stage};
    use crate::version;
    use crate::win_sparkle::fetch_item;
    use kasa_socket::app_update::{self as update, FeedItem};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, OnceLock};

    static STARTED: AtomicBool = AtomicBool::new(false);
    /// 피드의 최신 항목 — 체커가 쓰고 카드의 「받기」가 읽는다.
    static LATEST: Mutex<Option<FeedItem>> = Mutex::new(None);
    /// 확인을 마친 받은 버전.
    static READY: Mutex<Option<Staged>> = Mutex::new(None);
    /// 화면 서비스가 깔아 둔 버전 — 이 앱은 아직 옛 버전으로 돈다.
    static INSTALLED: Mutex<Option<String>> = Mutex::new(None);
    /// 화면 서비스가 설치를 맡아 준다고 했나, 맡겼다가 실패했나. 실패하면 이 실행에서는 관리자 확인 길로 돌아간다.
    static SERVICE: AtomicBool = AtomicBool::new(false);
    static SERVICE_FAILED: AtomicBool = AtomicBool::new(false);
    /// 지금 「다시 켜기」는 앱이 스스로 누른 것이다(`by_itself` 가 세우고 `respond` 가 읽으며 걷는다).
    static ITSELF: AtomicBool = AtomicBool::new(false);
    /// 사람이 눌러 맡긴 설치가 끝났다 — 기다리지 않고 바로 다시 켠다.
    static HURRY: AtomicBool = AtomicBool::new(false);
    /// 받는 curl — 「취소」가 끈다.
    static DOWNLOAD: Mutex<Option<std::process::Child>> = Mutex::new(None);
    static CANCELLED: AtomicBool = AtomicBool::new(false);

    #[derive(Clone)]
    struct Staged {
        version: String,
        msi: PathBuf,
        sha256: String,
        signature: String,
    }

    fn staged(version: &str) -> Option<Staged> {
        READY.lock().ok().and_then(|r| r.clone()).filter(|r| r.version == version && r.msi.is_file())
    }

    /// 화면 서비스가 `hello` 에서 설치를 맡는다고 했는지 적는다.
    pub(crate) fn service_installs(on: bool) {
        SERVICE.store(on, Ordering::Release);
        settle();
    }

    fn settle() {
        update_card::set_unattended(available() && SERVICE.load(Ordering::Acquire) && !SERVICE_FAILED.load(Ordering::Acquire));
    }

    pub(crate) fn by_itself() {
        ITSELF.store(true, Ordering::Release);
    }

    pub(crate) fn take_hurry() -> bool {
        matches!(update_card::current(), Some(Stage::RestartPending { .. })) && HURRY.swap(false, Ordering::AcqRel)
    }

    fn install_root() -> Option<String> {
        let exe = std::env::current_exe().ok()?;
        let root = exe.ancestors().nth(2)?.display().to_string();
        kasa_socket::app_restart::valid_app_path("windows", &root).then_some(root)
    }

    fn cache() -> Option<PathBuf> {
        crate::app_update::cache_dir().ok().map(|d| d.join("self"))
    }

    /// MSI 로 Program Files 에 설치한 버전만 — 휴대용 zip 버전이 MSI 를 돌리면 설치본이 하나 더 생긴다.
    pub(crate) fn available() -> bool {
        STARTED.load(Ordering::Acquire)
    }

    pub(crate) fn init() {
        if !crate::win_sparkle::may_start(crate::verification_run(), crate::lite_mode(), |key| std::env::var_os(key).is_some()) {
            return;
        }
        if install_root().is_none() || STARTED.swap(true, Ordering::SeqCst) {
            return;
        }
        if let Some(dir) = cache() {
            mark_booted(&dir);
        }
        let policy = version::update_policy();
        update_card::set_automatic(policy.automatic);
        settle();
        std::thread::Builder::new()
            .name("update-probe".into())
            .spawn(move || {
                std::thread::sleep(crate::win_sparkle::FIRST_PROBE);
                loop {
                    probe();
                    std::thread::sleep(policy.probe_every());
                }
            })
            .ok();
    }

    /// 지난 버전이 띄운 도우미가 이 프로세스를 기다린다 — 떴다고 적어 주고, 갈아 끼운 버전이면 「바뀌었어요」를 세운다.
    fn mark_booted(dir: &Path) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "events") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            if text.lines().any(|l| l.split_whitespace().nth(1) == Some("booted")) {
                continue;
            }
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let _ = std::fs::OpenOptions::new().append(true).open(&path)
                .and_then(|mut f| std::io::Write::write_all(&mut f, format!("{now} booted {}\n", std::process::id()).as_bytes()));
            if text.lines().any(|l| l.split_whitespace().nth(1) == Some("swapped")) {
                update_card::post(Some(Stage::Installed { version: crate::version::CURRENT.to_string() }));
            }
        }
    }

    /// 주기 확인 — 건너뛴 버전은 거르고, 받는 중인 것은 덮지 않는다. 받아 둔 버전보다 새것이면 갈아탄다.
    fn probe() {
        let Some(item) = fetch_item("15") else { return };
        update_card::mark_checked();
        if !crate::win_sparkle::version_newer(&item.version, crate::version::CURRENT) {
            return;
        }
        let settings = crate::socket::read_settings();
        if !should_offer(&item.version, settings[SKIPPED_KEY].as_str()) || !update_card::gives_way(update_card::current().as_ref(), &item.version) {
            return;
        }
        offer(item);
    }

    fn offer(item: FeedItem) {
        let version = item.version.clone();
        if let Ok(mut l) = LATEST.lock() {
            *l = Some(item);
        }
        update_card::post(Some(if INSTALLED.lock().is_ok_and(|i| i.as_deref() == Some(&version)) {
            Stage::RestartPending { version }
        } else if staged(&version).is_some() {
            Stage::Ready { version }
        } else {
            Stage::Found { version, note: None }
        }));
    }

    /// 사람이 누른 확인 — 건너뛴 버전도 다시 보이고, 없으면 「최신」, 못 받으면 까닭을 남긴다.
    pub(crate) fn check_now() {
        if matches!(update_card::current(), Some(Stage::Downloading { .. } | Stage::Installing { .. } | Stage::RestartPending { .. })) {
            return;
        }
        update_card::post(Some(Stage::Checking));
        std::thread::Builder::new()
            .name("update-check".into())
            .spawn(|| match fetch_item("15") {
                Some(item) if crate::win_sparkle::version_newer(&item.version, crate::version::CURRENT) => offer(item),
                Some(_) => update_card::post(Some(Stage::Latest)),
                None => update_card::post(Some(Stage::Failed { message: "새 버전 목록을 받지 못했어요. 망을 확인해 주세요.".into() })),
            })
            .ok();
    }

    /// 1초마다 받은 크기를 카드에 옮긴다 — curl 은 따로 진행을 안 알린다.
    pub(crate) fn tick() {
        static LAST: OnceLock<Mutex<std::time::Instant>> = OnceLock::new();
        let last = LAST.get_or_init(|| Mutex::new(std::time::Instant::now()));
        let Ok(mut at) = last.lock() else { return };
        if at.elapsed() < std::time::Duration::from_millis(250) {
            return;
        }
        *at = std::time::Instant::now();
        let Some(Stage::Downloading { version, total, .. }) = update_card::current() else { return };
        let Some(dir) = cache() else { return };
        let got = std::fs::metadata(dir.join(file_names(&version).0)).map(|m| m.len()).unwrap_or(0);
        if DOWNLOAD.lock().is_ok_and(|d| d.is_some()) {
            update_card::post(Some(Stage::Downloading { version, got, total }));
        }
    }

    pub(crate) fn respond(action: Action, proxy: &winit::event_loop::EventLoopProxy<crate::UserEvent>) {
        let version = match update_card::current() {
            Some(Stage::Found { version, .. } | Stage::Ready { version } | Stage::Downloading { version, .. } | Stage::RestartPending { version }) => version,
            _ => {
                update_card::post(None);
                return;
            }
        };
        match action {
            Action::Download => download(version),
            Action::Skip => {
                let _ = crate::socket::write_settings_patch_atomic(&[(SKIPPED_KEY, serde_json::json!(version))]);
                update_card::post(None);
            }
            Action::Cancel => {
                CANCELLED.store(true, Ordering::Release);
                if let Some(mut child) = DOWNLOAD.lock().ok().and_then(|mut d| d.take()) {
                    let _ = child.kill();
                }
                update_card::post(None);
            }
            Action::Relaunch => {
                let by_hand = !ITSELF.swap(false, Ordering::AcqRel);
                if matches!(update_card::current(), Some(Stage::RestartPending { .. })) {
                    restart(&version, None, proxy);
                } else if update_card::unattended() {
                    install_by_service(version, by_hand);
                } else {
                    install_by_hand(&version, proxy);
                }
            }
            _ => update_card::post(None),
        }
    }

    fn download(version: String) {
        let Some(item) = LATEST.lock().ok().and_then(|l| l.clone()).filter(|i| i.version == version) else {
            update_card::post(Some(Stage::Failed { message: "피드에서 그 버전을 다시 찾지 못했어요.".into() }));
            return;
        };
        let Some(dir) = cache() else {
            update_card::post(Some(Stage::Failed { message: "받을 자리(LOCALAPPDATA)를 찾지 못했어요.".into() }));
            return;
        };
        CANCELLED.store(false, Ordering::Release);
        update_card::post(Some(Stage::Downloading { version: version.clone(), got: 0, total: item.length }));
        std::thread::Builder::new()
            .name("update-download".into())
            .spawn(move || {
                let outcome = fetch_and_verify(&dir, &item);
                if CANCELLED.load(Ordering::Acquire) {
                    return;
                }
                match outcome {
                    Ok((msi, sha256)) => {
                        if let Ok(mut r) = READY.lock() {
                            *r = Some(Staged { version: item.version.clone(), msi, sha256, signature: item.signature.clone() });
                        }
                        update_card::post(Some(Stage::Ready { version: item.version }));
                    }
                    Err(message) => update_card::post(Some(Stage::Failed { message })),
                }
            })
            .ok();
    }

    /// 받고 크기·EdDSA 서명을 확인한 뒤에만 `.msi` 로 옮긴다.
    fn fetch_and_verify(dir: &Path, item: &FeedItem) -> Result<(PathBuf, String), String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("받을 자리를 못 만들었어요: {e}"))?;
        let (part_name, msi_name) = file_names(&item.version);
        let (part, msi) = (dir.join(part_name), dir.join(msi_name));
        let _ = std::fs::remove_file(&part);
        let child = crate::proc::command("curl.exe")
            .args(["-fsSL", "--max-time", "1800", "-o"])
            .arg(&part)
            .arg(&item.url)
            .spawn()
            .map_err(|e| format!("받기를 시작하지 못했어요: {e}"))?;
        if let Ok(mut d) = DOWNLOAD.lock() {
            *d = Some(child);
        }
        let status = loop {
            let done = DOWNLOAD.lock().ok().and_then(|mut d| d.as_mut().map(|c| c.try_wait()));
            match done {
                Some(Ok(Some(status))) => break Some(status),
                Some(Ok(None)) => std::thread::sleep(std::time::Duration::from_millis(200)),
                _ => break None,
            }
        };
        if let Ok(mut d) = DOWNLOAD.lock() {
            d.take();
        }
        if !status.is_some_and(|s| s.success()) {
            let _ = std::fs::remove_file(&part);
            return Err("받다가 끊겼어요. 망을 확인하고 다시 받아 주세요.".into());
        }
        let bytes = std::fs::read(&part).map_err(|e| format!("받은 파일을 못 읽었어요: {e}"))?;
        if bytes.len() as u64 != item.length
            || !update::ed25519_ok(crate::win_sparkle::ED_PUBLIC_KEY, &item.signature, &bytes)
        {
            let _ = std::fs::remove_file(&part);
            return Err("받은 파일의 서명이 맞지 않아 설치하지 않았어요.".into());
        }
        std::fs::rename(&part, &msi).map_err(|e| format!("받은 파일을 옮기지 못했어요: {e}"))?;
        let sha = update::sha256_file(&msi)?;
        Ok((msi, sha.trim_start_matches("sha256:").to_string()))
    }

    const LOST: &str = "받은 버전을 찾지 못했어요. 다시 받아 주세요.";

    fn fail(message: impl Into<String>) {
        update_card::post(Some(Stage::Failed { message: message.into() }));
    }

    /// 화면 서비스에 설치를 맡긴다. 앱은 그동안 그대로 돌고, 깔리면 다시 켜기만 남는다(`RestartPending`).
    fn install_by_service(version: String, by_hand: bool) {
        let Some(ready) = staged(&version) else { return fail(LOST) };
        update_card::post(Some(Stage::Installing { version: version.clone() }));
        std::thread::Builder::new()
            .name("update-install".into())
            .spawn(move || match crate::screen_service::install(&ready.msi, &ready.signature, &version) {
                Ok(()) => {
                    eprintln!("[update] 화면 서비스가 {version} 을 깔았다");
                    if let Ok(mut i) = INSTALLED.lock() {
                        *i = Some(version.clone());
                    }
                    HURRY.store(by_hand, Ordering::Release);
                    update_card::post(Some(Stage::RestartPending { version }));
                }
                Err(why) => {
                    eprintln!("[update] 화면 서비스로 못 깔았다: {why}");
                    SERVICE_FAILED.store(true, Ordering::Release);
                    settle();
                    update_card::post(Some(Stage::Ready { version }));
                }
            })
            .ok();
    }

    /// 앱을 끄고 도우미가 설치한다 — 사람이 관리자 확인을 눌러야 끝난다.
    fn install_by_hand(version: &str, proxy: &winit::event_loop::EventLoopProxy<crate::UserEvent>) {
        let Some(ready) = staged(version) else { return fail(LOST) };
        restart(version, Some(update::Installer { program: update::msiexec_path(), msi: ready.msi, sha256: ready.sha256, timeout_s: 900 }), proxy);
    }

    /// 도우미를 띄우고 앱은 정상 종료(`UpdateExit`, 세션 저장)한다 — 도우미가 앱이 꺼지길 기다렸다 깔 것이 있으면 MSI 해시를 다시 재고
    /// 설치한 뒤 다시 띄운다.
    fn restart(version: &str, installer: Option<update::Installer>, proxy: &winit::event_loop::EventLoopProxy<crate::UserEvent>) {
        let (Some(root), Some(dir)) = (install_root(), cache()) else { return fail(LOST) };
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
        let spec = (|| -> Result<update::SwapSpec, String> {
            Ok(update::SwapSpec {
                dir: dir.clone(),
                job_id: job_id(version, now),
                old_pid: std::process::id(),
                installed: PathBuf::from(&root),
                launch: kasa_socket::app_restart::launch_command("windows", &root).map_err(|e| e.to_string())?,
                exit_timeout_s: 60,
                boot_timeout_s: 90,
                installer,
            })
        })();
        let started = spec.and_then(|spec| update::spawn_swap(&spec).map(|_| spec.job_id).map_err(|e| e.to_string()));
        match started {
            Ok(job) => {
                update_card::post(Some(Stage::Installing { version: version.to_string() }));
                let _ = proxy.send_event(crate::UserEvent::UpdateExit(job));
            }
            Err(why) => fail(format!("설치 도우미를 띄우지 못했어요: {why}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skipped_version_stays_skipped_until_a_newer_one() {
        assert!(should_offer("0.2.18", None));
        assert!(!should_offer("0.2.18", Some("0.2.18")));
        assert!(!should_offer("0.2.17", Some("0.2.18")));
        assert!(should_offer("0.2.19", Some("0.2.18")));
    }

    #[test]
    fn only_a_verified_download_gets_the_installer_name_and_job_ids_stay_safe() {
        let (part, msi) = file_names("0.2.300");
        assert!(part.ends_with(".part") && msi.ends_with(".msi") && part.starts_with(&msi));
        let id = job_id("0.2.300", 1_794_000_000_000);
        assert!(kasa_socket::app_restart::valid_job_id(&id), "{id}");
        assert!(kasa_socket::app_restart::valid_job_id(&job_id("1.0.0-rc.1+x", 1)));
    }
}
