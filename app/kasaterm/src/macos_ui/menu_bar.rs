//! 화면 위 메뉴 막대. 항목·이름·키는 `app_actions` 표에서 온다.
//!
//! 파일·보기·칸·이동·도움말 메뉴는 키를 **보여 주기만** 한다. NSMenu 가 키를 먼저 채 가면 확인 창·이름 칸·다른 창(설정·문서)이
//! 받을 ⌘W·⌘D 가 본창의 칸을 닫고 나눈다 — 키는 예전처럼 창마다 제 처리로 간다. 앱·편집·창 메뉴는 OS 표준대로 채 간다.

use std::cell::RefCell;
use std::collections::HashSet;

use muda::accelerator::Accelerator;
use muda::{CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{ClassType, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSApplication, NSEvent, NSMenu};
use objc2_foundation::MainThreadMarker;

use crate::{App, app_actions};

const PREFIX: &str = "act:";
const MEMO: &str = "memo:";

enum Line {
    Act(&'static str),
    /// 켜짐을 체크로 보이는 동작.
    Check(&'static str),
    /// 하위 메뉴 안의 동작 — 위 메뉴가 이미 말한 낱말을 뺀 이름으로 보인다. `true` 면 체크도 보인다.
    Named(&'static str, &'static str, bool),
    Sep,
    Sub(&'static str, &'static [Line]),
}
use Line::{Act, Check, Named, Sep, Sub};

const FILE: &[Line] = &[
    Act("room.new"), Act("tab.new"), Sep,
    Act("pane.reopen"), Sep,
    Act("tab.close"), Act("pane.close"), Act("room.close"),
];
const EDIT: &[Line] = &[Sep, Act("find.open"), Act("find.next"), Act("find.previous")];
const VIEW: &[Line] = &[
    Check("view.sidebar"), Check("view.activity"), Check("view.files"), Check("view.toolbar"), Sep,
    Sub("사이드바 위치", &[Named("view.place.left", "왼쪽", true), Named("view.place.right", "오른쪽", true), Named("view.place.top", "위에 탭으로", true)]),
    Sub("화면 밝기", &[Named("view.look.system", "시스템", true), Named("view.look.light", "밝게", true), Named("view.look.dark", "어둡게", true)]),
    Sub("칸 머리", &[
        Named("view.header.bar", "항상", true), Named("view.header.hover", "마우스를 올릴 때", true),
        Named("view.header.hidden", "숨김", true), Named("view.header.handle", "점 세 개", true),
    ]),
    Act("settings.themes"), Sep,
    Act("view.bigger"), Act("view.smaller"), Act("view.actual"),
    Sub("칸 글자", &[Named("pane.bigger", "크게", false), Named("pane.smaller", "작게", false), Named("pane.actual", "원래 크기", false)]), Sep,
    Act("renderer.refresh"), Act("window.fullscreen"),
];
const PANE: &[Line] = &[
    Act("pane.split.right"), Act("pane.split.down"), Act("pane.split.auto"), Sep,
    Check("pane.zoom"), Act("pane.balance"), Sep,
    Act("pane.float"), Act("float.minimize_all"), Act("float.restore_all"), Sep,
    Act("pane.next"), Act("pane.previous"),
    Sub("그쪽 칸으로", &[
        Named("pane.focus.left", "왼쪽", false), Named("pane.focus.right", "오른쪽", false),
        Named("pane.focus.up", "위", false), Named("pane.focus.down", "아래", false),
    ]),
    Sub("칸 자리 바꾸기", &[
        Named("pane.swap.left", "왼쪽과", false), Named("pane.swap.right", "오른쪽과", false),
        Named("pane.swap.up", "위와", false), Named("pane.swap.down", "아래와", false),
    ]),
];
const GO: &[Line] = &[
    Act("palette.places"), Act("palette.commands"), Sep,
    Act("room.next"), Act("room.previous"), Act("room.rename"), Sep,
    Act("tab.next"), Act("tab.previous"),
];
const MEMOS: &[Line] = &[Act(app_actions::MEMO), Act("memo.front"), Act("memo.close_all")];
const HELP: &[Line] = &[Act("settings.shortcuts"), Act("version.copy"), Act("config.reload")];

enum Entry {
    Plain(MenuItem),
    Check(CheckMenuItem),
}

/// 메뉴가 먼저 받아도 되는 동작 — 어느 창이 앞이든 뜻이 같다. 나머지는 창마다 뜻이 달라 키를 보여 주기만 한다.
const TAKEN: [&str; 6] = ["update.check", "settings.toggle", "memory.open", app_actions::QUICK, app_actions::SUMMON, app_actions::MEMO];

/// 표에서 온 항목들과, 지금 메뉴에 실어 둔 키·체크.
pub(crate) struct MenuBar {
    entries: Vec<(&'static str, Entry)>,
    shown: Vec<(Option<String>, bool)>,
    _menu: Menu,
    pub(crate) copy: MenuItem,
    pub(crate) paste: MenuItem,
    /// 「메모」 메뉴 — [`MEMOS`] 아래는 적어 둔 메모를 따라 다시 짓는다.
    memos: Option<Submenu>,
}

thread_local! {
    /// 보여 주기만 하는 키들(`shift+cmd+d`).
    static SHOWN_ONLY: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

define_class!(
    // SAFETY: NSMenu 는 서브클래싱을 허용하고, 이 클래스는 새 ivar 도 Drop 도 두지 않는다 — 이미 선 메뉴의 클래스만 바꾼다.
    #[unsafe(super(NSMenu, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermMainMenu"]
    struct MainMenu;

    impl MainMenu {
        // delegate 의 `menuHasKeyEquivalent:` 에 NO 로 답해도 AppKit 은 항목을 찾아 실행한다(macOS 27 실측) — 막대가 키를
        // 받는 여기서 거른다.
        #[unsafe(method(performKeyEquivalent:))]
        fn key_equivalent(&self, event: &NSEvent) -> bool {
            let ours = super::settings::event_chord(event).is_some_and(|chord| SHOWN_ONLY.with(|keys| keys.borrow().contains(&chord)));
            !ours && unsafe { msg_send![super(self), performKeyEquivalent: event] }
        }
    }
);

/// `shift+cmd+d` → muda 의 `Shift+Cmd+D`.
fn accelerator(id: &str) -> Option<Accelerator> {
    let chord = app_actions::chord(id)?;
    let text = app_actions::chord_text(&chord);
    let (mods, _) = text.split_at(text.len() - chord.key.len());
    let key = match chord.key.as_str() {
        "left" => "ArrowLeft",
        "right" => "ArrowRight",
        "up" => "ArrowUp",
        "down" => "ArrowDown",
        key => key,
    };
    format!("{mods}{key}").parse().ok()
}

fn fill(menu: &Submenu, lines: &[Line], entries: &mut Vec<(&'static str, Entry)>) {
    for line in lines {
        match line {
            Sep => { let _ = menu.append(&PredefinedMenuItem::separator()); }
            Sub(title, lines) => {
                let sub = Submenu::new(title, true);
                fill(&sub, lines, entries);
                let _ = menu.append(&sub);
            }
            Act(id) | Check(id) | Named(id, _, _) => {
                let label = match line {
                    Named(_, short, _) => (*short).to_string(),
                    // 창을 여는 동작에는 맥 관례대로 말줄임표를 붙인다.
                    _ if id.starts_with("settings.") => format!("{}…", label(id)),
                    _ => label(id).to_string(),
                };
                let entry = if matches!(line, Check(_) | Named(_, _, true)) {
                    let item = CheckMenuItem::with_id(format!("{PREFIX}{id}"), label, true, false, None);
                    let _ = menu.append(&item);
                    Entry::Check(item)
                } else {
                    let item = MenuItem::with_id(format!("{PREFIX}{id}"), label, true, None);
                    let _ = menu.append(&item);
                    Entry::Plain(item)
                };
                entries.push((id, entry));
            }
        }
    }
}

fn label(id: &str) -> &'static str {
    app_actions::find(id).map_or("", |action| action.label)
}

impl MenuBar {
    /// lite 는 앱·편집 메뉴뿐이다.
    pub(crate) fn build(lite: bool) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let name = if lite { "KasaLite" } else { "kasaterm" };
        let menu = Menu::new();
        let mut entries = Vec::new();
        let sep = PredefinedMenuItem::separator;
        let key = |text: &str| text.parse::<Accelerator>().ok();

        let app = Submenu::new(name, true);
        let _ = app.append(&PredefinedMenuItem::about(Some(&format!("{name} 정보")), None));
        if !lite {
            fill(&app, &[Act("update.check")], &mut entries);
        }
        let _ = app.append(&sep());
        let settings = MenuItem::with_id(format!("{PREFIX}settings.toggle"), "설정…", true, None);
        let _ = app.append(&settings);
        entries.push(("settings.toggle", Entry::Plain(settings)));
        let quit = MenuItem::with_id("app-quit", format!("{name} 종료"), true, key("CmdOrCtrl+Q"));
        let _ = app.append_items(&[
            &sep(),
            &PredefinedMenuItem::services(Some("서비스")),
            &sep(),
            &PredefinedMenuItem::hide(Some(&format!("{name} 가리기"))),
            &PredefinedMenuItem::hide_others(Some("다른 앱 가리기")),
            &PredefinedMenuItem::show_all(Some("모두 보기")),
            &sep(),
            &quit,
        ]);

        // 복사·붙여넣기는 커스텀 항목이다 — 표준 항목은 ⌘C·⌘V 를 채 가서 터미널까지 안 내려온다.
        let copy = MenuItem::new("복사", true, key("CmdOrCtrl+C"));
        let paste = MenuItem::new("붙여넣기", true, key("CmdOrCtrl+V"));
        let edit = Submenu::new("편집", true);
        let _ = edit.append_items(&[
            &PredefinedMenuItem::undo(Some("실행 취소")),
            &PredefinedMenuItem::redo(Some("다시 실행")),
            &sep(),
            &PredefinedMenuItem::cut(Some("오려두기")),
            &copy,
            &paste,
            &PredefinedMenuItem::select_all(Some("전체 선택")),
        ]);

        if !lite {
            fill(&edit, EDIT, &mut entries);
        }
        let mut tops: Vec<Submenu> = vec![app];
        let mut memos = None;
        if !lite {
            let mut add = |title: &str, lines: &[Line]| {
                let sub = Submenu::new(title, true);
                fill(&sub, lines, &mut entries);
                sub
            };
            let (file, view, pane, go, memo, help) =
                (add("파일", FILE), add("보기", VIEW), add("칸", PANE), add("이동", GO), add("메모", MEMOS), add("도움말", HELP));
            let window = Submenu::new("창", true);
            fill(&window, &[Check(app_actions::QUICK), Act(app_actions::SUMMON), Act("memory.open"), Sep], &mut entries);
            let _ = window.append_items(&[
                &PredefinedMenuItem::minimize(Some("최소화")),
                &PredefinedMenuItem::maximize(Some("확대/축소")),
                &sep(),
                &PredefinedMenuItem::bring_all_to_front(Some("모두 앞으로 가져오기")),
            ]);
            window.set_as_windows_menu_for_nsapp();
            help.set_as_help_menu_for_nsapp();
            memos = Some(memo.clone());
            tops.extend([file, edit, view, pane, go, memo, window, help]);
        } else {
            tops.push(edit);
        }
        let tops: Vec<&dyn IsMenuItem> = tops.iter().map(|top| top as &dyn IsMenuItem).collect();
        let _ = menu.append_items(&tops);
        menu.init_for_nsapp();

        if let Some(bar) = NSApplication::sharedApplication(mtm).mainMenu() {
            let bar: *const NSMenu = &*bar;
            // SAFETY: `MainMenu` 는 ivar 없는 NSMenu 서브클래스라 크기와 배치가 같고, 막대는 방금 만든 순정 NSMenu 다.
            unsafe { objc2::ffi::object_setClass(bar.cast::<AnyObject>().cast_mut(), MainMenu::class()) };
        }
        Some(Self { shown: vec![(None, false); entries.len()], entries, _menu: menu, copy, paste, memos })
    }
}

/// 메뉴에서 고른 표의 동작.
pub(crate) fn action_of(id: &muda::MenuId) -> Option<&str> {
    id.as_ref().strip_prefix(PREFIX)
}

/// 메뉴에서 고른 메모.
pub(crate) fn memo_of(id: &muda::MenuId) -> Option<u64> {
    id.as_ref().strip_prefix(MEMO)?.parse().ok()
}

/// 메뉴 한 줄에 드는 메모의 첫 줄.
fn memo_line(memo: &kasa_socket::memo::Memo, now: u64) -> String {
    let title: String = memo.title().chars().take(28).collect();
    let more = if title.len() < memo.title().len() { "…" } else { "" };
    memo.alarm_label(now).filter(|_| memo.live()).map_or(format!("{title}{more}"), |alarm| format!("{title}{more}  ·  {alarm}"))
}

impl MenuBar {
    pub(crate) fn sync_memos(&self) {
        use kasa_socket::memo;
        const SHOWN: usize = 20;
        let Some(menu) = &self.memos else { return };
        while menu.items().len() > MEMOS.len() {
            menu.remove_at(MEMOS.len());
        }
        let now = memo::now_secs();
        let live = memo::list();
        if !live.is_empty() {
            let _ = menu.append(&PredefinedMenuItem::separator());
        }
        for memo in live.iter().take(SHOWN) {
            let _ = menu.append(&CheckMenuItem::with_id(format!("{MEMO}{}", memo.id), memo_line(memo, now), true, memo.open, None));
        }
        let finished = memo::finished();
        if finished.is_empty() { return; }
        let sub = Submenu::new("끝낸 메모 되돌리기", true);
        for memo in finished.iter().take(SHOWN) {
            let _ = sub.append(&MenuItem::with_id(format!("{MEMO}{}", memo.id), memo_line(memo, now), true, None));
        }
        let _ = menu.append_items(&[&PredefinedMenuItem::separator(), &sub]);
    }
}

pub(crate) fn is_quit(id: &muda::MenuId) -> bool {
    id.as_ref() == "app-quit"
}

impl App {
    /// 메모가 바뀌었다 — 화면의 메모 창과 「메모」 메뉴를 맞춘다.
    pub(crate) fn sync_memos(&mut self) {
        if self.lite || self.viewer_only { return; }
        super::memo_window::sync();
        if let Some(bar) = &self.menu_bar {
            bar.sync_memos();
        }
    }

    /// 바뀐 키와 체크만 메뉴에 옮긴다.
    pub(crate) fn sync_menu_bar(&mut self) {
        let Some(mut bar) = self.menu_bar.take() else { return };
        let mut moved = false;
        for ((id, entry), shown) in bar.entries.iter().zip(&mut bar.shown) {
            let on = matches!(entry, Entry::Check(_)) && self.action_on(id);
            if on != shown.1 {
                if let Entry::Check(item) = entry {
                    item.set_checked(on);
                }
                shown.1 = on;
            }
            let chord = app_actions::chord(id).map(|chord| app_actions::chord_text(&chord));
            if chord != shown.0 {
                let _ = match entry {
                    Entry::Plain(item) => item.set_accelerator(accelerator(id)),
                    Entry::Check(item) => item.set_accelerator(accelerator(id)),
                };
                shown.0 = chord;
                moved = true;
            }
        }
        if moved {
            let keys = bar.entries.iter().zip(&bar.shown).filter(|((id, _), _)| !TAKEN.contains(id)).filter_map(|(_, shown)| shown.0.clone()).collect();
            SHOWN_ONLY.with(|held| *held.borrow_mut() = keys);
        }
        self.menu_bar = Some(bar);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walk(lines: &[Line], out: &mut Vec<&'static str>) {
        for line in lines {
            match line {
                Act(id) | Check(id) | Named(id, _, _) => out.push(id),
                Sub(_, lines) => walk(lines, out),
                Sep => {}
            }
        }
    }

    #[test]
    fn every_menu_line_names_an_action_and_its_key_parses() {
        let mut ids = Vec::new();
        for lines in [FILE, EDIT, VIEW, PANE, GO, MEMOS, HELP] {
            walk(lines, &mut ids);
        }
        for (i, id) in ids.iter().enumerate() {
            assert!(!label(id).is_empty(), "{id}");
            assert!(!ids[..i].contains(id), "{id} 가 두 번");
            assert_eq!(app_actions::chord(id).is_some(), accelerator(id).is_some(), "{id}");
        }
    }
}
