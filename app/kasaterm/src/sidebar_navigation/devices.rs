//! 기기 줄 — 사이드바 맨 위에 기기를 동그라미로 세우고 고른 기기의 방만 그 아래에 편다(design.md 「사이드바 기기 줄」).
//! 기기마다 묶음을 쌓아 두던 때는 어디서 다른 기기가 시작하는지 스크롤하며 찾아야 했다. 다른 기기에서 부르는 칸은 그 탭의 점이 말한다.

use super::*;
use super::device_order::Order;
use crate::sidebar_menu::{Item, Menu};

pub(super) const LOCAL_GAP: f32 = 6.0;
/// 기기 줄 아래에서 고른 기기의 이름과 보기 스위치가 서는 줄.
pub(super) const BAR_H: f32 = 38.0;
/// 기기 하나가 차지하는 폭. 몇 대든 같다 — 폭을 대수로 나누면 늘 때마다 이름이 잘리고 줄이 바뀌었다. 넘치면 옆으로 민다.
const STEP: f32 = 54.0;
const FACE: f32 = 36.0;
const TAB_H: f32 = 62.0;
/// 좁은 사이드바는 이름 없이 그림만 세운다.
const STEP_BARE: f32 = 38.0;
const FACE_BARE: f32 = 30.0;
const TAB_BARE_H: f32 = 42.0;
const TAB_INSET: f32 = 8.0;
/// 칸을 끌어 탭 위에 이만큼 머물면 그 기기가 펴져, 그 안의 방·칸에 바로 놓을 수 있다.
const SPRING: std::time::Duration = std::time::Duration::from_millis(500);

pub(super) struct DeviceDrag {
    pub(super) label: String,
    pub(super) start: (f32, f32),
    pub(super) active: bool,
}

impl DeviceDrag {
    pub(super) fn new(label: String, start: (f32, f32)) -> Self {
        Self { label, start, active: false }
    }
}

impl NavigationState {
    pub(crate) fn from_settings(settings: &serde_json::Value) -> Self {
        let keys = |name: &str| settings[name].as_array().into_iter().flatten()
            .filter_map(|v| v.as_str().map(str::to_string)).collect::<Vec<_>>();
        Self {
            device_order: Order::new(keys("sidebar_device_order")),
            open_device: settings["sidebar_device"].as_str().unwrap_or_default().to_string(),
            hidden_devices: keys("sidebar_hidden_devices").into_iter().collect(),
            ..Default::default()
        }
    }
}

/// 탭으로 서는 기기 — 이 기기(빈 문자열)와 숨기지 않은 다른 기기, 고른 차례대로.
pub(super) fn tab_keys(nav: &NavigationState, machines: &[state::MachinesColMachine]) -> Vec<String> {
    let live: Vec<String> = std::iter::once(String::new())
        .chain(machines.iter().map(|m| m.label.clone()).filter(|label| !nav.hidden_devices.contains(label)))
        .collect();
    nav.device_order.visible(&live)
}

/// 지금 펴 둔 기기. 고른 기기가 명부에서 빠졌거나 숨었으면 이 기기다 — 고른 것은 기억해 두어 다시 붙으면 돌아온다.
pub(crate) fn shown_device<'a>(nav: &'a NavigationState, machines: &[state::MachinesColMachine]) -> &'a str {
    let there = machines.iter().any(|m| m.label == nav.open_device) && !nav.hidden_devices.contains(&nav.open_device);
    if there { &nav.open_device } else { "" }
}

/// 화면에 쓰는 기기 이름. 이 기기는 빈 문자열.
pub(super) fn shown_name(key: &str) -> String {
    if key.is_empty() {
        crate::render::pane_identity::local_device_name().filter(|n| !n.is_empty()).unwrap_or_else(|| "이 기기".into())
    } else {
        crate::render::pane_identity::device_name(key)
    }
}

/// 이름까지 서는 폭인가.
pub(super) fn tabs_named(width: f32) -> bool {
    width >= 180.0
}

/// 동그라미 아래 이름. 다 안 들어가면 같은 집 기기마다 되풀이되는 주인 이름과 뒤 낱말부터 뺀다.
fn short_name(g: &mut gpu::GpuRenderer, name: &str, room: f32, size: f32) -> String {
    let mut name = name.split_once("의 ").map_or(name, |(_, own)| own).trim();
    while g.measure_chrome_text(name, size, true) > room {
        let Some((front, _)) = name.rsplit_once(' ') else { break };
        name = front.trim_end();
    }
    crate::screenread::clip_px(g, name, size, true, room)
}

/// 사이드바와 창 바탕에 번질 색 — 펴 둔 기기의 것이다. 끊긴 기기는 색 없이 둔다.
pub(crate) fn wash(info: &state::InfoState) -> Option<[u8; 4]> {
    if tab_keys(&info.navigation, &info.machines_col.machines).len() < 2 { return None; }
    let key = shown_device(&info.navigation, &info.machines_col.machines);
    if info.machines_col.machines.iter().any(|m| m.label == key && !m.online) { return None; }
    Some(crate::render::pane_identity::machine_tint(if key.is_empty() { crate::info::local_machine_name() } else { key }))
}

fn step(named: bool) -> f32 {
    if named { STEP } else { STEP_BARE }
}

/// 기기 줄이 먹는 높이. 기기가 하나뿐이면 고를 것이 없어 줄도 없다.
pub(super) fn tabs_height(count: usize, width: f32) -> f32 {
    if count < 2 || width <= 0.0 { return 0.0; }
    tab_h(tabs_named(width))
}

fn tab_h(named: bool) -> f32 {
    if named { TAB_H } else { TAB_BARE_H }
}

/// 옆으로 밀 수 있는 거리.
pub(super) fn tabs_overflow(count: usize, width: f32, named: bool) -> f32 {
    (count as f32 * step(named) - (width - 2.0 * TAB_INSET)).max(0.0)
}

pub(super) fn tab_rects(keys: &[String], (left, top): (f32, f32), named: bool, scroll: f32) -> Vec<(String, Rect)> {
    if keys.len() < 2 { return Vec::new(); }
    let (w, h) = (step(named), tab_h(named));
    keys.iter().enumerate().map(|(i, key)| (key.clone(), (left + TAB_INSET + i as f32 * w - scroll, top, w, h))).collect()
}

/// 고른 기기의 방·숨긴 방·창 밖 셸까지의 높이.
fn body_height(info: &state::InfoState, folds: bool, width: f32, local_content_h: f32) -> f32 {
    let nav = &info.navigation;
    let shown = shown_device(nav, &info.machines_col.machines);
    match info.machines_col.machines.iter().find(|m| m.label == shown) {
        Some(machine) => content_height(machine, Folds { on: folds, collapsed: &nav.collapsed_rooms, kept: &nav.room_cards.open_remote(), viewing: nav.viewing.as_ref() }, width, &nav.room_cards, &nav.glide)
            + web_block_h(&machine.web_shells, nav.web_open.contains(shown), width),
        None => LOCAL_GAP + local_content_h + nav.room_cards.hidden_height("", nav.room_cards.local_hidden.len())
            + web_block_h(&info.machines_col.local_web_shells, nav.web_open.contains(""), width),
    }
}

/// 그 기기에서 사람을 부르는 가장 급한 상태 — 탭 그림 옆의 점.
fn call(info: &state::InfoState, label: &str) -> Option<PaneSignal> {
    let Some(machine) = info.machines_col.machines.iter().find(|m| m.label == label) else { return info.navigation.local_call };
    if !machine.online { return None; }
    let rows = rows(machine);
    most_urgent(decks(&rows).iter().filter_map(|deck| deck_signal(machine, deck, deck_done(&info.machines_col.done_marks, label, deck))))
}

pub(crate) fn most_urgent(signals: impl Iterator<Item = PaneSignal>) -> Option<PaneSignal> {
    let rank = |s: &PaneSignal| match s {
        PaneSignal::Yours => 0,
        PaneSignal::Trouble => 1,
        PaneSignal::Done => 2,
        _ => 3,
    };
    signals.filter(|s| rank(s) < 3).min_by_key(rank)
}

/// `named` 이 거짓이면 이름 없이 그림만 — 좁은 사이드바이거나, 칸을 끄는 동안 이름 줄 자리에 잠깐 설 때다.
pub(super) fn draw_tabs(g: &mut gpu::GpuRenderer, info: &mut state::InfoState, cursor: (f32, f32), (left, top, width): (f32, f32, f32), named: bool) {
    let keys = tab_keys(&info.navigation, &info.machines_col.machines);
    if keys.len() < 2 { return; }
    let height = tab_h(named);
    let shown = shown_device(&info.navigation, &info.machines_col.machines).to_string();
    let view = (left, top, width, height);
    let limit = tabs_overflow(keys.len(), width, named);
    let nav = &mut info.navigation;
    if std::mem::take(&mut nav.device_reveal) {
        // 고른 기기가 밀려나 있으면 보이는 데까지만 민다.
        if let Some(i) = keys.iter().position(|key| *key == shown) {
            let (from, room) = (i as f32 * step(named), width - 2.0 * TAB_INSET - step(named));
            // 앞뒤 기기가 살짝 걸리게 두어 더 있음을 말한다.
            let peek = step(named) * 0.4;
            nav.device_scroll = nav.device_scroll.clamp((from - room + peek).min(from), (from - peek).max(0.0));
        }
    }
    if nav.device_drag.as_ref().is_some_and(|drag| drag.active) && limit > 0.0 && hit(cursor, view) {
        let push = if cursor.0 < left + 18.0 { -5.0 } else if cursor.0 > left + width - 18.0 { 5.0 } else { 0.0 };
        if push != 0.0 {
            nav.device_scroll += push;
            crate::sprites::chrome_changes_in(16.0);
        }
    }
    nav.device_scroll = nav.device_scroll.clamp(0.0, limit);
    let size = if named { FACE } else { FACE_BARE };
    let base = theme::rooms_bg();
    let mut seen_tabs = Vec::new();
    g.push_clip(view.0, view.1 - 4.0, view.2, view.3 + 4.0);
    for (key, r) in tab_rects(&keys, (left, view.1), named, info.navigation.device_scroll) {
        let Some(seen) = clipped(r, view) else { continue };
        let machine = info.machines_col.machines.iter().find(|m| m.label == key);
        let label = if key.is_empty() { crate::info::local_machine_name() } else { key.as_str() };
        let online = machine.is_none_or(|m| m.online);
        let on = key == shown;
        let hover = hit(cursor, seen);
        g.hover_pointer |= hover;
        let tint = crate::render::pane_identity::device_shade(theme::surface(), label);
        let ground = if on { if online { tint } else { theme::surface_active() } }
            // 안 고른 기기도 제 색을 옅게 깐다 — 아이콘 선에만 색이 있으면 네 대가 다 같은 회색 동그라미로 보인다.
            else if online { theme::lerp(base, tint, if hover { 0.42 } else { 0.28 }) }
            else { theme::lerp(base, theme::text(), if hover { 0.16 } else { 0.09 }) };
        let (x, y) = (r.0 + (r.2 - size) * 0.5, r.1 + 4.0);
        g.round_rect_fill(x, y, size, size, if on { size / 3.0 } else { size * 0.5 }, ground);
        let mark = if on { theme::foreground_on(ground) } else if online { theme::enforce_contrast_at(tint, ground, 3.0) } else { theme::text_mute() };
        let icon = size * 0.5;
        g.queue_icon(&crate::device_icons::icon(label), x + icon * 0.5, y + icon * 0.5, icon, mark);
        if named {
            let name = short_name(g, &shown_name(&key), r.2 - 2.0, 10.5);
            let w = g.measure_chrome_text(&name, 10.5, on);
            let ink = if !online { theme::text_mute() } else if on { theme::text() } else { theme::text_dim() };
            g.draw_text(r.0 + (r.2 - w) * 0.5, y + size + 4.0, &name, gpu::DrawOpts { font_size: 10.5, color: ink, bold: on, italic: false });
        }
        if let Some(signal) = call(info, &key) {
            let (x, y) = (x + size - 8.0, y - 1.0);
            round_rect(g, x - 1.5, y - 1.5, 11.0, 11.0, 5.5, base);
            round_rect(g, x, y, 8.0, 8.0, 4.0, signal.tone());
        }
        info.navigation.hits.push((Action::Section(key.clone()), seen));
        if key.is_empty() { info.navigation.home = Some(seen); }
        if machine.is_some() { info.navigation.heads.push((key.clone(), seen)); }
        seen_tabs.push((key, seen));
    }
    g.pop_clip();
    info.navigation.device_tabs = seen_tabs;
}

/// 새 기기의 목록이 들어오는 시간.
const TURN: std::time::Duration = std::time::Duration::from_millis(260);

impl NavigationState {
    /// 새 목록이 아직 밀려난 정도 — 1(또는 -1)에서 0 으로.
    pub(crate) fn device_turned(&self) -> f32 {
        let Some((side, at)) = self.device_turn else { return 0.0 };
        let t = at.elapsed().as_secs_f32() / TURN.as_secs_f32();
        if t >= 1.0 { 0.0 } else { side * (1.0 - crate::motion::ease_out(t, 3)) }
    }

    pub(crate) fn device_turning(&self) -> bool {
        self.device_turn.is_some_and(|(_, at)| at.elapsed() < TURN)
    }
}

/// `mark` 뒤에 그린 방 목록을 옆에서 미끄러져 들어오게 한다.
pub(crate) fn slide_in(g: &mut gpu::GpuRenderer, mark: (usize, usize, usize), turn: f32, width: f32) {
    if turn == 0.0 { return; }
    g.slide_since(mark, turn * width * 0.6);
    g.fade_since(mark, 1.0 - turn.abs());
}

fn drop_at(nav: &NavigationState, cursor: (f32, f32)) -> Option<(Order, Rect)> {
    let drag = nav.device_drag.as_ref().filter(|drag| drag.active)?;
    let (target, side, rect) = device_order::insertion(&nav.device_tabs, &drag.label, cursor)?;
    let live = nav.device_tabs.iter().map(|(key, _)| key.clone()).collect::<Vec<_>>();
    let order = nav.device_order.moved(&live, &drag.label, &target, side)?;
    let x = if side == device_order::Side::Before { rect.0 } else { rect.0 + rect.2 };
    Some((order, (x - 1.5, rect.1 + 4.0, 3.0, rect.3 - 8.0)))
}

pub(super) fn draw_drag(g: &mut gpu::GpuRenderer, info: &state::InfoState, cursor: (f32, f32)) {
    let nav = &info.navigation;
    let Some(drag) = nav.device_drag.as_ref().filter(|drag| drag.active) else { return };
    if let Some((_, r)) = nav.device_tabs.iter().find(|(key, _)| *key == drag.label) {
        g.round_rect_stroke(r.0 + 1.0, r.1, r.2 - 2.0, r.3 - 2.0, 11.0, 2.0, theme::accent());
    }
    if let Some((_, r)) = drop_at(nav, cursor) { g.rect(r.0, r.1, r.2, r.3, theme::accent()); }
    let name = shown_name(&drag.label);
    let w = (g.measure_chrome_text(&name, 12.0, true) + 24.0).min(220.0);
    let (x, y) = (cursor.0 + 10.0, cursor.1 + 12.0);
    g.round_rect_fill(x, y, w, 30.0, 8.0, theme::surface_active());
    g.round_rect_stroke(x, y, w, 30.0, 8.0, 1.0, theme::accent());
    text(g, &name, x + 12.0, y + 8.0, w - 20.0, 12.0, theme::text(), true);
}

impl App {
    pub(crate) fn sidebar_tool_rect(&self, item: Item) -> Option<Rect> {
        self.info.navigation.hits.iter().find(|(action, _)| matches!(action, Action::Tool(of) if *of == item)).map(|(_, r)| *r)
    }

    pub(super) fn run_sidebar_tool(&mut self, item: Item) {
        let at = self.sidebar_tool_rect(item).unwrap_or_default();
        match item {
            Item::Find => self.toggle_palette(crate::palette::Mode::Places),
            Item::Bell => self.toggle_statusbar_popover(state::StatusbarPopover::Notes, at),
            Item::Screens => self.toggle_statusbar_popover(state::StatusbarPopover::Link, at),
            Item::Settings => { let _ = self.proxy.send_event(UserEvent::OpenSettings(None, None)); }
            Item::AddDevice => { let _ = self.proxy.send_event(UserEvent::OpenSettings(Some(SettingsCat::Machines), None)); }
            Item::Activity => self.toggle_activity(),
            Item::NewRoom => self.request_new_window(),
        }
    }

    /// 우클릭한 단추. 단추가 선 줄의 빈 자리면 숨긴 것을 꺼낼 수 있게 그 줄도 받는다.
    pub(super) fn sidebar_tool_spot(&self, cursor: (f32, f32)) -> Option<super::ToolSpot> {
        use super::ToolSpot;
        let tools = &self.info.navigation.tools;
        if let Some((item, _)) = tools.slots.iter().find(|(_, r)| hit(cursor, *r)) { return Some(ToolSpot::Item(*item)); }
        if self.tray_icons() && self.statusbar.usage_rect.is_some_and(|r| hit(cursor, r)) { return Some(ToolSpot::Usage); }
        (tools.rows.iter().any(|r| hit(cursor, *r)) && !self.info.navigation.hits.iter().any(|(_, r)| hit(cursor, *r))).then_some(ToolSpot::Empty)
    }

    /// 그리기 전에 이름 줄 메뉴의 켜짐과 볼 것을 모은다.
    pub(crate) fn refresh_sidebar_tools(&mut self, alert: Option<&crate::statusbar::AlertSummary>, settings_open: bool) {
        let bar = &self.statusbar;
        let popover = |kind| matches!(bar.popover, Some((open, _)) if open == kind);
        let mut open = Vec::new();
        if popover(state::StatusbarPopover::Notes) { open.push(Item::Bell); }
        if popover(state::StatusbarPopover::Link) { open.push(Item::Screens); }
        if settings_open { open.push(Item::Settings); }
        if self.activity.on { open.push(Item::Activity); }
        let notes = crate::statusbar::notes::count();
        let letters = if notes > 0 { format!("새 쪽지 {notes}개") } else { "새 쪽지 없음".into() };
        let bell = match alert { Some(alert) => format!("{} · {letters}", alert.tip()), None => letters };
        let tone = alert.and_then(crate::statusbar::AlertSummary::tone).or((notes > 0).then(theme::attention));
        let mut news = vec![(Item::Bell, tone, bell)];
        let links = crate::machinescol::status_links();
        let off = links.iter().filter(|link| !link.online()).count();
        news.push((Item::Screens, if crate::render::status_bar::update_waiting().is_some() { Some(theme::accent()) } else if off > 0 { Some(theme::attention()) } else { None },
            if off > 0 { format!("{}대 중 {off}대 끊김", links.len()) } else { String::new() }));
        self.info.navigation.tools = Tools { open, news, carrying: self.carrying_cell(), tip: None, slots: Vec::new(), rows: Vec::new(),
            menu: self.pane_options.sidebar_menu, usage_on: self.pane_options.sidebar_usage,
            usage_of: [("claude", "Claude 사용량"), ("codex", "Codex 사용량")].map(|(id, label)| (id, label, self.set_statusbar.visible(id))) };
    }

    /// 기기 고르기 목록 — 기기들, 그 아래 보던 기기의 화면·업데이트와 기기 추가.
    #[cfg(target_os = "macos")]
    pub(crate) fn device_list_menu(&self) -> crate::macos_ui::menus::NativeMenu {
        use crate::macos_ui::menu::Item;
        let mut native = crate::macos_ui::menus::NativeMenu::new();
        let machines = &self.info.machines_col.machines;
        let shown = shown_device(&self.info.navigation, machines).to_string();
        for key in tab_keys(&self.info.navigation, machines) {
            let machine = machines.iter().find(|m| m.label == key);
            let off = machine.is_some_and(|m| !m.online);
            let call = call(&self.info, &key).filter(|_| key != shown).map(|s| match s { PaneSignal::Yours => " · 확인", PaneSignal::Trouble => " · 오류", _ => " · 완료" }).unwrap_or_default();
            let mut item = Item::new("", &format!("{}{}{call}", shown_name(&key), if off { " · 꺼짐" } else { "" })).checked(key == shown);
            item.symbol = Some(if crate::device_icons::icon(if key.is_empty() { crate::info::local_machine_name() } else { &key }).contains("laptop") { "laptopcomputer" } else { "desktopcomputer" });
            native.item(item, move |app, _| { app.open_sidebar_device(&key); app.enter_sidebar_device(&key); });
        }
        native.separator();
        // 다른 기기를 보는 동안에는 그 기기에 할 일(화면 보기·숨기기·거울)이 하위 메뉴로 붙는다.
        if let Some(items) = crate::info::machine_menu_items(&self.info, &shown) {
            native.submenu(shown_name(&shown), Some("ellipsis.circle"), |native| crate::info::fill_machine_menu(native, items));
        }
        let mut screens = Item::new("", "기기 화면 · 업데이트…");
        screens.symbol = Some("display");
        native.item(screens, |app, _| {
            let at = app.info.navigation.home.unwrap_or_default();
            app.toggle_statusbar_popover(state::StatusbarPopover::Link, at);
        });
        let mut add = Item::new("", "기기 추가…");
        add.symbol = Some("plus");
        native.item(add, |app, _| { let _ = app.proxy.send_event(UserEvent::OpenSettings(Some(SettingsCat::Machines), None)); });
        native
    }

    /// 탭 줄 높이 — 방 목록은 이만큼 아래에서 시작하고 탭은 함께 스크롤되지 않는다.
    pub(crate) fn sidebar_device_tabs_h(&self) -> f32 {
        if self.tabs_on_top { return 0.0; }
        BAR_H + if self.pane_options.device_row || self.info.navigation.row_open { tabs_height(tab_keys(&self.info.navigation, &self.info.machines_col.machines).len(), self.tab_strip_w()) } else { 0.0 }
    }

    pub(crate) fn sidebar_devices_content_h(&self) -> f32 {
        body_height(&self.info, self.pane_options.rooms_fold, self.tab_strip_w(), self.sidebar_local_content_h())
            + super::hidden_devices::height(&self.info.navigation, &self.info.machines_col.machines)
    }

    pub(crate) fn sidebar_local_body_offset(&self) -> f32 {
        LOCAL_GAP
    }

    /// 기기 줄 위에서 굴리면 옆으로 민다. 넘치지 않으면 세로 굴림을 그대로 둔다.
    pub(crate) fn sidebar_devices_wheel(&mut self, (dx, dy): (f32, f32)) -> bool {
        if self.activity.on || !self.sidebar_device_header_at(self.cursor_px) { return false; }
        let count = tab_keys(&self.info.navigation, &self.info.machines_col.machines).len();
        let limit = tabs_overflow(count, self.tab_strip_w(), tabs_named(self.tab_strip_w()));
        if limit <= 0.0 { return false; }
        let by = if dx.abs() > dy.abs() { dx } else { dy };
        self.info.navigation.device_scroll = (self.info.navigation.device_scroll - by).clamp(0.0, limit);
        self.chrome_dirty = true;
        true
    }

    /// 이 기기 방들이 사이드바에 서 있나.
    pub(crate) fn sidebar_local_rooms_shown(&self) -> bool {
        shown_device(&self.info.navigation, &self.info.machines_col.machines).is_empty()
    }

    pub(super) fn open_sidebar_device(&mut self, label: &str) {
        if self.info.navigation.open_device == label { return; }
        let keys = tab_keys(&self.info.navigation, &self.info.machines_col.machines);
        let seat = |of: &str| keys.iter().position(|key| key == of);
        let from = shown_device(&self.info.navigation, &self.info.machines_col.machines).to_string();
        self.info.navigation.device_turn = seat(&from).zip(seat(label)).filter(|(from, to)| from != to && !crate::motion::still())
            .map(|(from, to)| (if to > from { 1.0 } else { -1.0 }, Instant::now()));
        self.info.navigation.open_device = label.to_string();
        self.info.navigation.device_reveal = true;
        self.info.navigation.spring = None;
        self.sidebar_scroll_px = 0.0;
        self.close_freeze.thaw();
        self.chrome_dirty = true;
    }

    /// 옆 기기로 — 폰에서 화면을 미는 것과 같다. 끝에서는 멈춘다.
    pub(crate) fn step_sidebar_device(&mut self, by: isize) {
        let keys = tab_keys(&self.info.navigation, &self.info.machines_col.machines);
        let shown = shown_device(&self.info.navigation, &self.info.machines_col.machines);
        let Some(at) = keys.iter().position(|key| key == shown) else { return };
        if let Some(next) = at.checked_add_signed(by) { self.goto_sidebar_device(next); }
    }

    /// 기기 줄의 `index` 번째 기기로 간다.
    /// 골라 갈 수 있는 기기 수. 하나뿐이면 0.
    pub(crate) fn sidebar_device_count(&self) -> usize {
        let count = tab_keys(&self.info.navigation, &self.info.machines_col.machines).len();
        if count > 1 { count } else { 0 }
    }

    pub(crate) fn goto_sidebar_device(&mut self, index: usize) {
        let keys = tab_keys(&self.info.navigation, &self.info.machines_col.machines);
        let Some(key) = keys.get(index).filter(|_| keys.len() > 1).cloned() else { return };
        socket::write_setting("sidebar_device", serde_json::json!(key));
        self.open_sidebar_device(&key);
        self.enter_sidebar_device(&key);
        self.chrome_dirty = true;
        if let Some(window) = &self.window { window.request_redraw(); }
    }

    /// 사이드바 위에서 옆으로 쓸거나(트랙패드·기울이는 휠·Shift 휠) 기기 줄 위에서 휠을 굴리면 옆 기기로 간다.
    pub(crate) fn sidebar_device_swipe(&mut self, delta: &winit::event::MouseScrollDelta, started: bool) -> bool {
        use winit::event::MouseScrollDelta;
        let over = self.sidebar_visible && !self.lite && !self.tabs_on_top && !self.activity.on && self.over_tab_strip(self.cursor_px.0) && self.cursor_px.1 > title_h();
        let count = tab_keys(&self.info.navigation, &self.info.machines_col.machines).len();
        if !over || count < 2 { return false; }
        let on_row = self.sidebar_device_header_at(self.cursor_px);
        // 넘치는 기기 줄 위에서는 줄이 옆으로 밀린다.
        if on_row && tabs_overflow(count, self.tab_strip_w(), tabs_named(self.tab_strip_w())) > 0.0 { return false; }
        let (dx, dy) = match delta {
            MouseScrollDelta::PixelDelta(p) => (p.x as f32, p.y as f32),
            MouseScrollDelta::LineDelta(x, y) => {
                let sideways = if self.modifiers.shift_key() && *x == 0.0 { *y } else { *x };
                let by = if on_row && sideways == 0.0 { *y } else { sideways };
                if by == 0.0 { return false; }
                (by * crate::chrome::slide::NOTCH, 0.0)
            }
        };
        let Some(crossed) = self.device_travel.add((dx, dy), started, Instant::now()) else { return false };
        if let Some(right) = crossed { self.step_sidebar_device(if right { -1 } else { 1 }); }
        true
    }

    /// 보는 방이 바뀌면 그 방의 기기로 기기 줄이 따라간다. 갈 방이 없는 기기(끊긴 기기)를 들여다보는 동안은 그대로 둔다.
    pub(crate) fn follow_sidebar_device(&mut self) {
        let at = self.remote_view_of_window(self.active_window).map_or(String::new(), |(label, _)| label);
        if let Some(pane) = self.target_pane() { self.info.navigation.last_seen.insert(at.clone(), pane); }
        let seat = (self.active_window, at.clone());
        let moved = self.info.navigation.followed.as_ref().is_some_and(|was| *was != seat);
        self.info.navigation.followed = Some(seat);
        if moved { self.open_sidebar_device(&at); }
    }

    /// 그 창이 어느 기기의 방인가. 이 기기는 빈 문자열.
    fn device_of_window(&self, i: usize) -> String {
        self.remote_view_of_window(i).map_or(String::new(), |(label, _)| label)
    }

    /// 고른 기기로 창까지 간다 — 그 기기에서 마지막으로 보던 칸, 없으면 이미 연 방, 그것도 없으면 첫 방을 연다. 끊겼거나 방이 없는
    /// 기기면 갈 데가 없어 목록만 바뀐다.
    fn enter_sidebar_device(&mut self, label: &str) {
        if self.device_of_window(self.active_window) == label { return; }
        let rooms: Vec<usize> = (0..self.windows.len()).filter(|i| self.device_of_window(*i) == label).collect();
        if let Some(pane) = self.info.navigation.last_seen.get(label).cloned() {
            if rooms.iter().any(|i| self.window_leaves(*i).contains(&pane)) && self.focus_pane(&pane) { return; }
        }
        let shown = |i: &&usize| !label.is_empty() || !self.sidebar_room_hidden(**i);
        if let Some(i) = rooms.iter().find(shown).or(rooms.first()).copied() {
            self.switch_window(i);
            return;
        }
        let first = self.info.machines_col.machines.iter().find(|m| m.label == label && m.online).and_then(|m| {
            rooms_of(m).into_iter().find(|(room, window)| !self.info.navigation.room_cards.hidden(&RoomId::Remote(room_key(label, *window, room))))
        });
        if let Some((room, window)) = first {
            self.sidebar_action(Action::Open { label: label.to_string(), window, room, focus: None });
        }
    }

    /// 칸을 끌고 있나.
    fn carrying_cell(&self) -> bool {
        self.info.navigation.cell_drag.as_ref().is_some_and(|d| d.active)
            || self.tab_drag.as_ref().is_some_and(|d| d.active)
            || self.header_drag.as_ref().is_some_and(|d| d.active)
            || self.sidebar_row_drag.as_ref().is_some_and(|d| d.active)
    }

    /// 칸을 끌어 접힌 방 위에 머물면 그 방을 펴 칸 옆에 놓을 수 있게 한다. 끌기가 끝나면 도로 접힌다.
    pub(crate) fn spring_sidebar_room(&mut self) {
        if !self.pane_options.rooms_fold { return; }
        if !self.info.navigation.room_cards.sprung.is_empty() && !self.carrying_cell() {
            self.info.navigation.room_cards.sprung.clear();
            self.chrome_dirty = true;
            return;
        }
        if !self.carrying_cell() { self.info.navigation.spring_room = None; return; }
        let at = self.cursor_px;
        let local = self.window_tab_rects.iter().find(|(_, r)| hit(at, *r)).map(|(i, _)| *i)
            .filter(|i| !self.room_open(*i)).map(RoomId::Local);
        let over = local.or_else(|| self.info.navigation.hits.iter().find(|(_, r)| hit(at, *r)).and_then(|(action, _)| match action {
            Action::Open { label, window, room, focus: None } => Some(RoomId::Remote(room_key(label, *window, room))),
            Action::Room(key, _) => Some(RoomId::Remote(key.clone())),
            _ => None,
        }).filter(|id| !self.info.navigation.room_cards.kept_open(id)));
        let Some(room) = over else { self.info.navigation.spring_room = None; return };
        let since = match &self.info.navigation.spring_room {
            Some((was, at)) if *was == room => *at,
            _ => Instant::now(),
        };
        self.info.navigation.spring_room = Some((room.clone(), since));
        match SPRING.checked_sub(since.elapsed()) {
            Some(left) if !left.is_zero() => crate::sprites::chrome_changes_in(left.as_secs_f32() * 1000.0),
            _ => {
                self.info.navigation.room_cards.sprung.push(room);
                self.chrome_dirty = true;
            }
        }
    }

    /// 칸을 끌어 다른 기기 탭 위에 머물면 그 기기를 편다.
    pub(crate) fn spring_sidebar_device(&mut self) {
        let carrying = self.carrying_cell();
        let over = carrying.then(|| self.info.navigation.device_tabs.iter()
            .find(|(_, r)| hit(self.cursor_px, *r)).map(|(key, _)| key.clone())).flatten()
            .filter(|key| *key != shown_device(&self.info.navigation, &self.info.machines_col.machines));
        let Some(key) = over else { self.info.navigation.spring = None; return };
        let since = match &self.info.navigation.spring {
            Some((was, at)) if *was == key => *at,
            _ => Instant::now(),
        };
        self.info.navigation.spring = Some((key.clone(), since));
        match SPRING.checked_sub(since.elapsed()) {
            Some(left) if !left.is_zero() => crate::sprites::chrome_changes_in(left.as_secs_f32() * 1000.0),
            _ => self.open_sidebar_device(&key),
        }
    }

    pub(crate) fn sidebar_device_header_at(&self, cursor: (f32, f32)) -> bool {
        !self.tabs_on_top && self.sidebar_visible && self.info.navigation.device_tabs.iter().any(|(_, rect)| hit(cursor, *rect))
    }

    pub(crate) fn sidebar_navigation_drag_event(&mut self, event: &WindowEvent) -> bool {
        let escape = matches!(event, WindowEvent::KeyboardInput { event, .. }
            if event.state == ElementState::Pressed && event.logical_key == winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape));
        let right = matches!(event, WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Right, .. });
        if escape || right || matches!(event, WindowEvent::Focused(false) | WindowEvent::CursorLeft { .. }) {
            let device = self.info.navigation.device_drag.take().is_some();
            if device {
                self.chrome_dirty = true;
                if let Some(window) = &self.window {
                    let height = window.inner_size().height as f32 / self.effective_scale();
                    self.sidebar_scroll_px = self.sidebar_scroll_px.clamp(0.0, self.sidebar_max_scroll(height));
                    window.set_cursor(CursorIcon::Default);
                    window.request_redraw();
                }
                return escape || right;
            }
        }
        false
    }

    pub(super) fn sidebar_device_release(&mut self, cursor: (f32, f32)) -> bool {
        let next = drop_at(&self.info.navigation, cursor);
        let Some(drag) = self.info.navigation.device_drag.take() else { return false };
        if drag.active {
            if let Some((order, _)) = next {
                socket::write_setting("sidebar_device_order", serde_json::json!(order.keys));
                self.info.navigation.device_order = order;
            }
        } else if self.info.navigation.device_tabs.iter().any(|(label, rect)| *label == drag.label && hit(cursor, *rect)) {
            socket::write_setting("sidebar_device", serde_json::json!(drag.label));
            self.open_sidebar_device(&drag.label);
            self.enter_sidebar_device(&drag.label);
        }
        if let Some(window) = &self.window {
            window.set_cursor(if self.sidebar_device_header_at(cursor) { CursorIcon::Pointer } else { CursorIcon::Default });
        }
        self.chrome_dirty = true;
        true
    }
}

/// 이름 줄 메뉴가 켜졌는지와 볼 것이 있는지.
#[derive(Clone, Debug, Default)]
pub(crate) struct Tools {
    /// 판이나 창이 열려 있는 메뉴.
    pub open: Vec<Item>,
    /// 볼 것이 있다는 점의 색과 툴팁에 덧붙일 말.
    pub news: Vec<(Item, Option<[u8; 4]>, String)>,
    /// 칸을 끌고 있다 — 이름 줄이 놓을 기기들로 바뀐다.
    pub carrying: bool,
    /// 올려 둔 메뉴의 지금 상태 글과 그 자리.
    pub tip: Option<(f32, f32, String)>,
    /// 이번 장에 선 단추와 그 줄 — 우클릭이 짚는다.
    pub slots: Vec<(Item, Rect)>,
    pub rows: Vec<Rect>,
    pub menu: Menu,
    pub usage_on: bool,
    pub usage_of: [(&'static str, &'static str, bool); 2],
}

/// 이름 줄 메뉴 단추 하나.
fn draw_tool(g: &mut gpu::GpuRenderer, nav: &mut NavigationState, item: Item, r: Rect, action: Action, shortcut: Option<crate::shortcuts::Shortcut>, cursor: (f32, f32)) {
    let hover = hit(cursor, r);
    let open = nav.tools.open.contains(&item);
    if hover || open { g.round_rect_fill(r.0, r.1, r.2, r.3, 7.0, if hover { theme::surface_hover() } else { theme::surface_active() }); }
    g.hover_pointer |= hover;
    g.queue_icon(item.icon(), r.0 + (r.2 - 15.0) * 0.5, r.1 + (r.3 - 15.0) * 0.5, 15.0, if hover || open { theme::text() } else { theme::text_dim() });
    let news = nav.tools.news.iter().find(|(of, ..)| *of == item);
    if let Some(color) = news.and_then(|(_, color, _)| *color) { round_rect(g, r.0 + r.2 - 9.0, r.1 + 4.0, 6.0, 6.0, 3.0, color); }
    let said = news.filter(|(.., said)| !said.is_empty()).map(|(.., said)| format!("{} — {said}", item.label()));
    match said {
        Some(said) => if hover { nav.tools.tip = Some((cursor.0, r.1 + r.3 + 6.0, said)); },
        None => g.icon_tip(r, Tip::name(item.label()).with_shortcut(shortcut)),
    }
    nav.hits.push((action, r));
    nav.tools.slots.push((item, r));
}

/// 이름 줄 오른쪽의 메뉴들. 이름이 쓸 오른쪽 끝을 돌려준다.
pub(super) fn draw_tools(g: &mut gpu::GpuRenderer, info: &mut state::InfoState, menu: Menu, (left, top, width): (f32, f32, f32), new_room_key: bool, cursor: (f32, f32)) -> f32 {
    info.navigation.tools.rows.push((left, top, width, BAR_H));
    let slots = crate::sidebar_menu::slots(menu, left, top, width);
    let end = slots.first().map_or(left + width - 9.0, |(_, r)| r.0 - 4.0);
    draw_slots(g, info, slots, new_room_key, cursor);
    end
}

/// 새 방은 고른 기기에 만들고, 끊긴 기기에는 만들 수 없어 빠진다.
pub(super) fn draw_slots(g: &mut gpu::GpuRenderer, info: &mut state::InfoState, slots: Vec<(Item, Rect)>, new_room_key: bool, cursor: (f32, f32)) {
    use crate::shortcuts::Shortcut;
    let shown = shown_device(&info.navigation, &info.machines_col.machines).to_string();
    let machine = info.machines_col.machines.iter().find(|m| m.label == shown);
    let (local, online) = (machine.is_none(), machine.is_none_or(|m| m.online));
    for (item, r) in slots {
        let (action, shortcut) = match item {
            Item::NewRoom if !online => continue,
            Item::NewRoom if local => (Action::NewLocalRoom, new_room_key.then_some(Shortcut::NewRoom)),
            Item::NewRoom => (Action::NewRoom(shown.clone()), None),
            Item::Settings => (Action::Tool(item), Some(Shortcut::Settings)),
            _ => (Action::Tool(item), None),
        };
        draw_tool(g, &mut info.navigation, item, r, action, shortcut, cursor);
    }
}

/// 기기 이름과 여닫는 꺾쇠. 기기가 하나뿐이면 고를 것이 없어 이름만 선다. 다른 기기가 부르면 그 수가 옆에 붙는다.
pub(super) fn draw_name(g: &mut gpu::GpuRenderer, info: &mut state::InfoState, (x, y, w, h): Rect, row: bool, cursor: (f32, f32)) {
    let keys = tab_keys(&info.navigation, &info.machines_col.machines);
    let shown = shown_device(&info.navigation, &info.machines_col.machines).to_string();
    // 이사는 몇 초뿐이라 자리를 새로 만들지 않고 이름 자리에서 말한다.
    if let Some((toward, stage)) = crate::drag_transfer::moving() {
        text(g, &format!("{}(으)로 옮기는 중 · {stage}", shown_name(&toward)), x + 6.0, y + (h - 12.0) * 0.5 - 0.5, (w - 8.0).max(0.0), 12.0, theme::accent(), true);
        return;
    }
    // 기기를 한 줄로 늘어놓으면 이름은 위의 줄이 이미 말한다. 방 수를 세워 두던 자리는 비운다 — 아래에 방이 다 보인다.
    if row && keys.len() > 1 { return; }
    let many = keys.len() > 1;
    let calls: Vec<PaneSignal> = keys.iter().filter(|key| **key != shown).filter_map(|key| call(info, key)).collect();
    let tail = if many { 15.0 } else { 0.0 } + if calls.is_empty() { 0.0 } else { 22.0 };
    let name = short_name(g, &shown_name(&shown), (w - tail - 8.0).max(0.0), 15.0);
    let nw = g.measure_chrome_text(&name, 15.0, true);
    let seat = (x, y + 5.0, (nw + tail + 12.0).min(w), 26.0);
    let hover = many && hit(cursor, seat);
    if hover { g.round_rect_fill(seat.0, seat.1, seat.2, seat.3, 7.0, theme::surface_hover()); g.hover_pointer = true; }
    let off = info.machines_col.machines.iter().any(|m| m.label == shown && !m.online);
    g.draw_text(x + 6.0, y + (h - 15.0) * 0.5 - 1.0, &name, gpu::DrawOpts { font_size: 15.0, color: if off { theme::text_dim() } else { theme::text() }, bold: true, italic: false });
    if many { g.queue_icon("chevron-down", x + 8.0 + nw, y + (h - 12.0) * 0.5 + 0.5, 12.0, theme::text_dim()); }
    if let Some(signal) = most_urgent(calls.iter().copied()) {
        let (tone, n) = (signal.tone(), calls.len().to_string());
        let (cx, cy) = (x + 25.0 + nw, y + (h - 15.0) * 0.5);
        g.round_rect_fill(cx, cy, 16.0, 15.0, 7.5, tone);
        let tw = g.measure_chrome_text(&n, 10.0, true);
        g.draw_text(cx + (16.0 - tw) * 0.5, cy + 2.0, &n, gpu::DrawOpts { font_size: 10.0, color: theme::foreground_on(tone), bold: true, italic: false });
    }
    if many { info.navigation.hits.push((Action::Devices, seat)); }
    if let Some(machine) = info.machines_col.machines.iter().find(|m| m.label == shown) { info.navigation.heads.push((machine.label.clone(), seat)); }
    info.navigation.home = Some(seat);
}

/// 그 기기의 방 이름과 원본 방 번호, 목록 차례대로.
fn rooms_of(machine: &state::MachinesColMachine) -> Vec<(String, Option<u64>)> {
    rooms(machine).into_iter().map(|(room, list)| (room, list[0].window)).collect()
}
