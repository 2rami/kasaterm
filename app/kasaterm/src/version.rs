//! 버전 확인 — 지금 도는 판과 배포 피드의 최신판을 견준다.
//!
//! 확인은 **계정 메뉴를 열 때만** 돈다. 상시 폴링을 안 하는 이유는 이 값이
//! 급하지 않아서다. 새 판이 나왔다는 사실은 30분 늦게 알아도 잃는 게 없는데,
//! 상시 폴링은 아무도 안 보는 동안에도 바깥으로 요청을 내보낸다.
//!
//! 상태줄과 Windows 업데이터는 같은 `curl` 요청 경로를 쓴다.
//!
//! 화면은 여기서 안 그린다. 결과를 읽는 자리는 상태줄 버전 조각과 계정 메뉴
//! 바닥 줄(둘 다 `render.rs`)이고, 스레드가 끝난 뒤의 다시 그리기는 커서 깜빡임
//! 타이머가 어차피 반 주기마다 루프를 깨우므로 따로 깨울 필요가 없다.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// 지금 도는 판. 워크스페이스 `Cargo.toml` 이 단일 소스다.
pub(crate) const CURRENT: &str = env!("CARGO_PKG_VERSION");

/// 마지막 릴리스 태그에서 몇 커밋 앞인가(빌드 때 박힌다). 판정 근거가 없으면 빈 값.
const AHEAD: &str = env!("KASATERM_GIT_AHEAD");
/// 그 커밋의 시각 `MM-DD HH:MM`.
pub(crate) const BUILT: &str = env!("KASATERM_GIT_DATE");

fn ahead() -> u32 {
    AHEAD.parse().unwrap_or(0)
}

/// 빌드 당시 워킹트리에 미커밋 변경이 있었나 — `git_rev` 가 붙이는 꼬리 `+`.
fn dirty() -> bool {
    env!("KASATERM_GIT_REV").ends_with('+')
}

/// **손수 구운 판인가.** 릴리스 태그 위에 정확히 서 있고 워킹트리도 깨끗했을 때만
/// 아니다.
///
/// 이 구별이 없으면 버전 확인이 거짓말을 한다. 판 번호는 태그를 올릴 때만 바뀌므로
/// 그 사이에 구운 수백 개의 판이 전부 릴리스와 같은 번호를 말하고, 그것을 피드와
/// 견주면 「최신」이라는 답이 나온다 — 실제로는 릴리스보다 750 커밋 앞인 판이었다
/// (2026-08-29 지적: "릴리스말고 나만 빌드해서 쓰는버전도있지않나").
pub(crate) fn is_local_build() -> bool {
    ahead() > 0 || dirty()
}

/// 화면에 쓰는 판 이름 — 릴리스는 `v0.1.19`, 손수 구운 판은 `v0.1.19+750`.
pub(crate) fn label() -> String {
    match ahead() {
        0 => format!("v{CURRENT}"),
        n => format!("v{CURRENT}+{n}"),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Channel {
    #[default]
    Stable,
    Preview,
}

impl Channel {
    pub(crate) const fn key(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Preview => "preview",
        }
    }

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Stable => "안정판",
            Self::Preview => "미리보기",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct UpdatePolicy {
    pub(crate) channel: Channel,
    pub(crate) automatic: bool,
}

impl UpdatePolicy {
    pub(crate) fn resolve(settings: &serde_json::Value, launcher: Option<Channel>) -> Self {
        let consent = settings["automatic_update_on_quit"].as_bool();
        let channel = launcher.unwrap_or_else(|| {
            if consent.is_some() && settings["update_channel"].as_str() == Some("preview") {
                Channel::Preview
            } else {
                Channel::Stable
            }
        });
        Self { channel, automatic: channel == Channel::Preview && consent == Some(true) }
    }
}

fn launcher_path() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let base = kasa_socket::home_dir()?.join("Library/Application Support");
    #[cfg(windows)]
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    #[cfg(not(any(target_os = "macos", windows)))]
    return None;
    #[cfg(any(target_os = "macos", windows))]
    base.is_absolute().then(|| base.join("KasaLauncher/channels.json"))
}

fn launcher_channel(path: &Path) -> Option<Channel> {
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    match data["kasaterm"].as_str()? {
        "stable" => Some(Channel::Stable),
        "preview" => Some(Channel::Preview),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct UpdateSettings {
    pub(crate) launcher: Option<Channel>,
    pub(crate) policy: UpdatePolicy,
}

impl UpdateSettings {
    pub(crate) fn read(settings: &serde_json::Value) -> Self {
        let isolated = crate::verification_run() || isolated_environment(|key| std::env::var_os(key).is_some());
        let launcher = if isolated { None } else { launcher_path().as_deref().and_then(launcher_channel) };
        Self { launcher, policy: UpdatePolicy::resolve(settings, launcher) }
    }
}

/// Snapshot once for every check and install in this process. The launcher can
/// change its selection for the next launch without switching a staged update.
pub(crate) fn update_policy() -> UpdatePolicy {
    static POLICY: OnceLock<UpdatePolicy> = OnceLock::new();
    *POLICY.get_or_init(|| UpdateSettings::read(&crate::socket::read_settings()).policy)
}

#[derive(Clone, Copy)]
pub(crate) struct FeedUrls {
    pub(crate) primary: &'static str,
    pub(crate) fallback: &'static str,
}

#[cfg(not(windows))]
pub(crate) const MAC_STABLE_FEEDS: FeedUrls = FeedUrls {
    primary: "https://update.kasa.page/kasaterm/stable/macos.xml",
    fallback: "https://2rami.github.io/kasaterm/appcast.xml",
};

impl FeedUrls {
    pub(crate) fn fetch<T>(self, timeout: &str, parse: impl Fn(&str) -> Option<T>) -> Option<T> {
        #[cfg(windows)]
        let curl = "curl.exe";
        #[cfg(not(windows))]
        let curl = "curl";
        self.try_each(|url| {
            let out = crate::proc::command(curl)
                .args(["-fsSL", "--proto", "=https", "--proto-redir", "=https", "--max-time", timeout, url])
                .output()
                .ok()?;
            if !out.status.success() {
                return None;
            }
            parse(std::str::from_utf8(&out.stdout).ok()?)
        })
    }

    fn try_each<T>(self, mut attempt: impl FnMut(&str) -> Option<T>) -> Option<T> {
        attempt(self.primary).or_else(|| attempt(self.fallback))
    }
}

fn latest_version() -> Option<String> {
    #[cfg(windows)]
    return crate::win_sparkle::fetch_item(update_policy().channel, "8").map(|item| item.version);
    #[cfg(target_os = "macos")]
    let urls = crate::macos_sparkle::feeds(update_policy().channel);
    #[cfg(not(any(target_os = "macos", windows)))]
    let urls = MAC_STABLE_FEEDS;
    #[cfg(not(windows))]
    urls.fetch("8", crate::win_sparkle::parse_appcast_version)
}

/// 성공한 확인을 다시 하기까지. 릴리스는 하루에 몇 번 나오는 것이 아니다.
const RECHECK: Duration = Duration::from_secs(30 * 60);
/// 실패는 더 짧게 다시 본다 — 잠깐 끊긴 망 때문에 30분을 「모름」으로 보내면
/// 정작 새 판이 나온 날 그것을 못 본다.
const RETRY: Duration = Duration::from_secs(60);

#[derive(Clone, PartialEq)]
pub(crate) enum Check {
    /// 아직 한 번도 확인하지 않았다.
    Idle,
    /// 확인 중.
    Busy,
    /// 피드의 최신판이 지금 판과 같거나 더 낮다.
    Latest,
    /// 피드에 더 새 판이 있다.
    Newer(String),
    /// 확인 실패(오프라인·피드 접근 불가). 사유는 화면에 쓰지 않는다 — 사용자가
    /// 할 수 있는 일이 어차피 「나중에 다시」 하나뿐이다.
    Failed,
}

fn cell() -> &'static Mutex<(Check, Option<Instant>)> {
    static C: OnceLock<Mutex<(Check, Option<Instant>)>> = OnceLock::new();
    C.get_or_init(|| Mutex::new((Check::Idle, None)))
}

pub(crate) fn state() -> Check {
    cell().lock().map(|g| g.0.clone()).unwrap_or(Check::Idle)
}

/// 확인이 오래됐으면 백그라운드로 한 바퀴 돌린다. 그리는 자리에서 매 프레임
/// 불러도 되도록 안에서 스스로 걸러낸다.
pub(crate) fn ensure_check() {
    // 손수 구운 판은 견줄 대상이 아니다 — 번호가 같아도 내용이 수백 커밋 앞이라
    // 어떤 답이 나오든 뜻이 없다. 요청도 내보내지 않는다.
    if is_local_build()
        || crate::lite_mode()
        || crate::verification_run()
        || isolated_environment(|key| std::env::var_os(key).is_some())
    {
        return;
    }
    {
        let Ok(mut g) = cell().lock() else { return };
        if g.0 == Check::Busy {
            return;
        }
        let wait = if g.0 == Check::Failed { RETRY } else { RECHECK };
        if g.1.is_some_and(|t| t.elapsed() < wait) {
            return;
        }
        g.0 = Check::Busy;
        g.1 = Some(Instant::now());
    }
    std::thread::spawn(|| {
        let next = match latest_version() {
            Some(v) if crate::win_sparkle::version_newer(&v, CURRENT) => Check::Newer(v),
            Some(_) => Check::Latest,
            None => Check::Failed,
        };
        if let Ok(mut g) = cell().lock() {
            g.0 = next;
            g.1 = Some(Instant::now());
        }
    });
}

/// 업데이터가 없는 판이 새 판을 받는 곳 — CI 가 서명해 올린 릴리스 파일. 소스·빌드 환경이 없어도 된다.
pub(crate) const RELEASES: &str = "https://github.com/2rami/kasaterm/releases/latest";

/// 판 번호 줄을 눌렀을 때 쓰는 길. 업데이터가 있으면 그 창이 확인·받기·설치를 사람에게 묻는다
/// (EdDSA 서명 확인도 업데이터 몫이고, 설치·재실행은 거기서 사람이 고른다 — 여기서 끄지 않는다).
/// 두 업데이터 다 화면은 앱의 새 판 카드다(`update_card.rs`).
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum UpdateEntry {
    Sparkle,
    Windows,
    /// 업데이터가 없다 — 까닭을 말하고 릴리스 페이지를 연다.
    Download(&'static str),
}

/// 검증 리그가 설정·세션·창 파일을 옮겨 띄운 격리 실행인가. 업데이터(맥 Sparkle·Windows 자체 받기)는
/// 사용자 기본값(NSUserDefaults)과 설치본을 건드리니, 격리판이 얹으면 리그 밖으로 샌다.
pub(crate) fn isolated_environment(has: impl Fn(&str) -> bool) -> bool {
    ["KASATERM_SETTINGS_FILE", "KASATERM_SESSION_FILE", "KASATERM_WINDOW_FILE",
        "KASATERM_AUTOQUIT_MS", "KASATERM_LITE_ROOT", "KASATERM_UPDATE_RIG_FEED"].iter().any(|key| has(key))
}

pub(crate) fn update_entry(sparkle: bool, win_updater: bool, windows: bool) -> UpdateEntry {
    match (sparkle, win_updater, windows) {
        (true, _, false) => UpdateEntry::Sparkle,
        (_, true, true) => UpdateEntry::Windows,
        (_, _, true) => UpdateEntry::Download("MSI 로 설치한 판이 아니라 업데이터가 없어요 — 릴리스 페이지에서 받아 주세요"),
        _ => UpdateEntry::Download("이 판은 .app 번들이 아니라 업데이터가 없어요 — 릴리스 페이지에서 받아 주세요"),
    }
}

impl crate::App {
    pub(crate) fn check_for_updates_now(&mut self) {
        #[cfg(target_os = "macos")]
        let sparkle = self.sparkle_updater.is_some();
        #[cfg(not(target_os = "macos"))]
        let sparkle = false;
        match update_entry(sparkle, crate::win_update::available(), cfg!(windows)) {
            UpdateEntry::Sparkle => {
                #[cfg(target_os = "macos")]
                if let Some(c) = self.sparkle_updater.as_ref() {
                    crate::macos_sparkle::check_for_updates(c);
                }
            }
            UpdateEntry::Windows => crate::win_update::check_now(),
            UpdateEntry::Download(why) => {
                self.set_toast(why.to_string());
                crate::chrome::open_url_in_browser(RELEASES);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_row_uses_the_updater_the_install_has() {
        assert_eq!(update_entry(true, false, false), UpdateEntry::Sparkle);
        assert_eq!(update_entry(false, true, true), UpdateEntry::Windows);
        // 업데이터가 없으면 조용히 아무것도 안 하지 않는다 — 까닭과 서명된 릴리스 파일로 가는 길.
        for (s, w, win) in [(false, false, false), (false, false, true), (false, true, false)] {
            let UpdateEntry::Download(why) = update_entry(s, w, win) else {
                panic!("업데이터 없는 판이 다운로드 안내를 못 받음: {s} {w} {win}");
            };
            assert!(why.contains("업데이터가 없어요"));
        }
        assert!(RELEASES.starts_with("https://github.com/2rami/kasaterm/releases"));
    }

    #[test]
    fn local_preview_requires_both_keys_and_accepts_manual_download() {
        let both = serde_json::json!({"update_channel":"preview", "automatic_update_on_quit":true});
        assert_eq!(UpdatePolicy::resolve(&both, None), UpdatePolicy { channel: Channel::Preview, automatic: true });
        for settings in [serde_json::json!({}), serde_json::json!({"update_channel":"preview"}),
            serde_json::json!({"update_channel":"stable", "automatic_update_on_quit":true}),
            serde_json::json!({"update_channel":"preview", "automatic_update_on_quit":"true"})] {
            assert_eq!(UpdatePolicy::resolve(&settings, None), UpdatePolicy { channel: Channel::Stable, automatic: false });
        }
    }

    #[test]
    fn manual_preview_keeps_the_preview_feed_with_automatic_download_off() {
        let settings = serde_json::json!({"update_channel":"preview", "automatic_update_on_quit":false});
        assert_eq!(UpdatePolicy::resolve(&settings, None), UpdatePolicy { channel: Channel::Preview, automatic: false });
    }

    #[test]
    fn launcher_channel_and_automatic_consent_are_independent() {
        for old_channel in ["stable", "preview"] {
            for consent in [false, true] {
                let settings = serde_json::json!({
                    "update_channel": old_channel, "automatic_update_on_quit": consent
                });
                let stable = UpdatePolicy::resolve(&settings, Some(Channel::Stable));
                assert_eq!(stable, UpdatePolicy { channel: Channel::Stable, automatic: false });
                let preview = UpdatePolicy::resolve(&settings, Some(Channel::Preview));
                assert_eq!(preview, UpdatePolicy { channel: Channel::Preview, automatic: consent });
            }
        }
        let preview = UpdatePolicy::resolve(&serde_json::json!({}), Some(Channel::Preview));
        assert_eq!(preview, UpdatePolicy { channel: Channel::Preview, automatic: false });
    }

    #[test]
    fn launcher_channel_uses_only_the_explicit_kasaterm_entry() {
        let dir = std::env::temp_dir().join(format!("kasaterm-channel-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("channels.json");
        assert_eq!(launcher_channel(&path), None);
        for (json, expected) in [
            (r#"{"kasaterm":"preview","kasadesk":"stable"}"#, Some(Channel::Preview)),
            (r#"{"kasaterm":"stable"}"#, Some(Channel::Stable)),
            (r#"{"kasadesk":"preview"}"#, None),
            (r#"{"kasaterm":"beta"}"#, None),
            (r#"{"kasaterm":true}"#, None),
            (r#"{"kasaterm":"preview"#, None),
        ] {
            let pending = dir.join("pending.json");
            std::fs::write(&pending, json).unwrap();
            std::fs::rename(&pending, &path).unwrap();
            assert_eq!(launcher_channel(&path), expected, "{json}");
        }
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn appcast_fallback_runs_only_when_the_primary_cannot_supply_a_result() {
        let pair = FeedUrls { primary: "central", fallback: "legacy" };
        let mut attempts = Vec::new();
        let result = pair.try_each(|url| {
            attempts.push(url.to_owned());
            (url == "legacy").then_some("legacy result")
        });
        assert_eq!(result, Some("legacy result"));
        assert_eq!(attempts, ["central", "legacy"]);
        attempts.clear();
        let result = pair.try_each(|url| {
            attempts.push(url.to_owned());
            Some("central result")
        });
        assert_eq!(result, Some("central result"));
        assert_eq!(attempts, ["central"]);
    }

    #[test]
    fn rig_redirects_mark_an_isolated_run() {
        assert!(!isolated_environment(|_| false));
        for key in ["KASATERM_SETTINGS_FILE", "KASATERM_SESSION_FILE", "KASATERM_WINDOW_FILE",
            "KASATERM_AUTOQUIT_MS", "KASATERM_LITE_ROOT", "KASATERM_UPDATE_RIG_FEED"] {
            assert!(isolated_environment(|candidate| candidate == key));
        }
    }
}
