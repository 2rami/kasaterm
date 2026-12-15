use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock, RwLock};

use serde::{Deserialize, Serialize};

use crate::native_settings::device_account::op::{decision_sheet, SheetSpec};
use crate::{App, UserEvent};

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Mode {
    #[default]
    Ask,
    Allow,
    Deny,
}

impl Mode {
    pub(crate) const ALL: [Self; 3] = [Self::Ask, Self::Allow, Self::Deny];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Ask => "묻기",
            Self::Allow => "항상",
            Self::Deny => "안 함",
        }
    }
}

#[derive(Clone, Default)]
pub(crate) struct Prefs {
    pub(crate) clipboard_read: Mode,
    pub(crate) external_links: Mode,
    pub(crate) trusted_link_schemes: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Clipboard(Mode),
    Links(Mode),
    ClearTrusted,
    Trust(String),
}

const CLIPBOARD: &str = "clipboard_read";
const LINKS: &str = "external_links";
const TRUSTED: &str = "trusted_link_schemes";

fn from_json(settings: &serde_json::Value) -> Prefs {
    let mode = |key: &str| serde_json::from_value(settings[key].clone()).unwrap_or_default();
    Prefs {
        clipboard_read: mode(CLIPBOARD),
        external_links: mode(LINKS),
        trusted_link_schemes: serde_json::from_value(settings[TRUSTED].clone()).unwrap_or_default(),
    }
}

fn current() -> &'static RwLock<Prefs> {
    static PREFS: OnceLock<RwLock<Prefs>> = OnceLock::new();
    PREFS.get_or_init(|| RwLock::new(from_json(&crate::socket::read_settings())))
}

pub(crate) fn prefs() -> Prefs {
    current().read().unwrap_or_else(|e| e.into_inner()).clone()
}

pub(crate) fn save(change: Change) -> Result<(), String> {
    let path = crate::socket::settings_file_path().ok_or("설정 파일 위치를 찾을 수 없어요")?;
    let saved = kasa_device::account_sync::local::edit_json(&path, serde_json::json!({}), |settings| {
        let mut prefs = from_json(settings);
        match change {
            Change::Clipboard(mode) => settings[CLIPBOARD] = serde_json::json!(mode),
            Change::Links(mode) => settings[LINKS] = serde_json::json!(mode),
            Change::ClearTrusted => settings[TRUSTED] = serde_json::json!([]),
            Change::Trust(scheme) => {
                prefs.trusted_link_schemes.insert(scheme);
                settings[TRUSTED] = serde_json::json!(prefs.trusted_link_schemes);
            }
        }
        Ok(from_json(settings))
    })?;
    *current().write().unwrap_or_else(|e| e.into_inner()) = saved;
    Ok(())
}

static CLIPBOARD_FOCUS: RwLock<Option<Arc<kasa_pty::ClipboardRead>>> = RwLock::new(None);

pub(crate) fn set_clipboard_focus(pty: Option<&Arc<kasa_pty::PtySession>>) {
    let next = pty.and_then(|pty| pty.clipboard_read());
    let mut focused = CLIPBOARD_FOCUS.write().unwrap_or_else(|err| err.into_inner());
    if !focused.as_ref().zip(next).is_some_and(|(old, next)| Arc::ptr_eq(old, next)) {
        *focused = next.cloned();
    }
}

pub(crate) fn install_clipboard(proxy: winit::event_loop::EventLoopProxy<UserEvent>) {
    let _ = current();
    let proxy = std::sync::Mutex::new(proxy);
    kasa_pty::set_clipboard_read_policy(move |request| {
        let focused = CLIPBOARD_FOCUS.try_read().is_ok_and(|slot| {
            slot.as_ref().is_some_and(|active| Arc::ptr_eq(active, request))
        });
        if !focused { return false; }
        let mode = current().read().unwrap_or_else(|e| e.into_inner()).clipboard_read;
        match mode {
            Mode::Allow => true,
            Mode::Deny => false,
            Mode::Ask => {
                if request.take_grant() {
                    return true;
                }
                if request.should_ask() {
                    if let Ok(proxy) = proxy.try_lock() {
                        let _ = proxy.send_event(UserEvent::ClipboardPermission(request.clone()));
                    }
                }
                false
            }
        }
    });
}

#[derive(Clone, Debug)]
pub(crate) enum Decision {
    Clipboard(Arc<kasa_pty::ClipboardRead>, bool),
    Link(url::Url, Option<usize>),
}

impl App {
    fn permission_sheet(
        &mut self, spec: &SheetSpec<'_>,
        result: impl Fn(Option<usize>) -> Decision + 'static,
    ) {
        if self.terminal_permission_open { return; }
        let Some(window) = self.window.as_deref() else { return };
        let proxy = self.proxy.clone();
        self.terminal_permission_open = decision_sheet(window, spec, move |choice| {
            let _ = proxy.send_event(UserEvent::TerminalPermission(result(choice)));
        }).is_some();
    }

    fn clipboard_request_is_current(&self, request: &Arc<kasa_pty::ClipboardRead>) -> bool {
        if self.settings_window_focused() { return false; }
        let ws = self.ws.lock().unwrap();
        ws.active_pane.as_ref().is_some_and(|pane| ws.active_tab_pid(pane) == request.pane())
            && self.pty.get(request.pane()).and_then(|pty| pty.clipboard_read())
                .is_some_and(|active| Arc::ptr_eq(active, request))
    }

    pub(crate) fn ask_clipboard_read(&mut self, request: Arc<kasa_pty::ClipboardRead>) {
        if self.lite || !self.window_focused || prefs().clipboard_read != Mode::Ask
            || !self.clipboard_request_is_current(&request) {
            return;
        }
        let info = format!("칸 {}의 프로그램이 클립보드의 글을 읽으려고 했어요. 허용한 뒤 프로그램에서 다시 요청해 주세요.", request.pane());
        self.permission_sheet(&SheetSpec {
            title: "클립보드 읽기를 허용할까요?",
            info: &info,
            body: None,
            buttons: &["한 번 허용", "거절"],
            primary_enabled: true,
        }, move |choice| Decision::Clipboard(request.clone(), choice == Some(0)));
    }

    pub(crate) fn open_external_terminal_link(&mut self, url: url::Url) {
        let prefs = prefs();
        match prefs.external_links {
            Mode::Deny => {}
            Mode::Allow => open_link(&url),
            Mode::Ask if prefs.trusted_link_schemes.contains(url.scheme()) => open_link(&url),
            Mode::Ask => {
                let info = format!("{} 링크를 이 기기의 기본 연결 앱에서 엽니다.", url.scheme());
                let address = url.as_str().to_owned();
                self.permission_sheet(&SheetSpec {
                    title: "다른 앱에서 링크를 열까요?",
                    info: &info,
                    body: Some(&address),
                    buttons: &["한 번 열기", "취소", "이 종류는 항상 열기"],
                    primary_enabled: true,
                }, move |choice| Decision::Link(url.clone(), choice));
            }
        }
    }

    pub(crate) fn complete_terminal_permission(&mut self, decision: Decision) {
        self.terminal_permission_open = false;
        match decision {
            Decision::Clipboard(request, true) if prefs().clipboard_read == Mode::Ask
                && self.clipboard_request_is_current(&request) => request.grant_once(),
            Decision::Link(url, Some(choice @ (0 | 2))) if prefs().external_links != Mode::Deny => {
                if choice == 2 && prefs().external_links == Mode::Ask {
                    if let Err(err) = save(Change::Trust(url.scheme().to_owned())) {
                        self.set_toast(format!("항상 열기 설정을 저장하지 못했어요: {err}"));
                    }
                }
                open_link(&url);
            }
            _ => {}
        }
    }
}

pub(crate) fn app_link(url: &url::Url) -> bool {
    match url.scheme() {
        "mailto" => url.path().contains('@'),
        "http" | "https" | "file" | "data" | "javascript" | "about" | "blob" | "view-source" => false,
        _ => url.as_str().split_once("://").is_some_and(|(_, rest)| !rest.is_empty()),
    }
}

fn open_link(url: &url::Url) {
    if crate::verification_run() { return; }
    crate::chrome::open_url_in_browser(url.as_str());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_links_distinguish_app_schemes_from_web_and_file() {
        for (value, expected) in [
            ("ssh://name@host.example", true), ("vscode://file/tmp/a", true),
            ("mailto:name@example.com", true), ("https://example.com", false),
            ("file:///tmp/a", false), ("javascript://example.com", false),
        ] {
            assert_eq!(app_link(&url::Url::parse(value).unwrap()), expected, "{value}");
        }
    }
}
