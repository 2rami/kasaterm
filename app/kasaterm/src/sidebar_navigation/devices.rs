//! 기기 탭 — 사이드바 맨 위에 기기를 탭으로 세우고 고른 기기의 방만 그 아래에 편다(design.md 「사이드바 기기 탭」).
//! 기기마다 묶음을 쌓아 두던 때는 어디서 다른 기기가 시작하는지 스크롤하며 찾아야 했다. 다른 기기에서 부르는 칸은 그 탭의 점이 말한다.

use super::*;
use super::device_order::Order;

pub(super) const LOCAL_GAP: f32 = 6.0;
/// 탭 줄 아래에서 고른 기기의 상태와 새 방·메뉴 단추가 서는 줄.
pub(super) const BAR_H: f32 = 32.0;
const TAB_H: f32 = 46.0;
/// 좁은 사이드바는 이름 없이 그림만 세운다.
const TAB_ICON_H: f32 = 34.0;
const TAB_MIN: f32 = 54.0;
const TAB_INSET: f32 = 8.0;
const TAB_PAD: f32 = 3.0;
const TABS_GAP: f32 = 6.0;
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
pub(super) fn shown_device<'a>(nav: &'a NavigationState, machines: &[state::MachinesColMachine]) -> &'a str {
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

fn tab_height(width: f32) -> f32 {
    if tabs_named(width) { TAB_H } else { TAB_ICON_H }
}

fn tab_columns(count: usize, width: f32) -> usize {
    let room = width - 2.0 * (TAB_INSET + TAB_PAD);
    let min = if tabs_named(width) { TAB_MIN } else { 34.0 };
    ((room / min) as usize).clamp(1, count.max(1))
}

/// 탭 줄이 먹는 높이. 기기가 하나뿐이면 고를 것이 없어 줄도 없다.
pub(super) fn tabs_height(count: usize, width: f32) -> f32 {
    if count < 2 || width <= 0.0 { return 0.0; }
    count.div_ceil(tab_columns(count, width)) as f32 * tab_height(width) + 2.0 * TAB_PAD + TABS_GAP
}

pub(super) fn tab_rects(keys: &[String], left: f32, top: f32, width: f32) -> Vec<(String, Rect)> {
    if keys.len() < 2 { return Vec::new(); }
    let columns = tab_columns(keys.len(), width);
    let (w, h) = ((width - 2.0 * (TAB_INSET + TAB_PAD)) / columns as f32, tab_height(width));
    keys.iter().enumerate().map(|(i, key)| (key.clone(), (
        left + TAB_INSET + TAB_PAD + (i % columns) as f32 * w,
        top + TAB_PAD + (i / columns) as f32 * h,
        w, h,
    ))).collect()
}

/// 고른 기기의 방·숨긴 방·창 밖 셸까지의 높이.
fn body_height(info: &state::InfoState, width: f32, local_content_h: f32) -> f32 {
    let nav = &info.navigation;
    let shown = shown_device(nav, &info.machines_col.machines);
    match info.machines_col.machines.iter().find(|m| m.label == shown) {
        Some(machine) => content_height(machine, &nav.collapsed_rooms, &nav.list_rooms, width, &nav.room_cards, &nav.glide)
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

pub(super) fn draw_tabs(g: &mut gpu::GpuRenderer, info: &mut state::InfoState, cursor: (f32, f32), left: f32, bottom: f32, width: f32) {
    let keys = tab_keys(&info.navigation, &info.machines_col.machines);
    let height = tabs_height(keys.len(), width);
    let tabs = tab_rects(&keys, left, bottom - height, width);
    let shown = shown_device(&info.navigation, &info.machines_col.machines).to_string();
    if !tabs.is_empty() {
        g.round_rect_fill(left + TAB_INSET, bottom - height, width - 2.0 * TAB_INSET, height - TABS_GAP, 11.0, theme::surface());
    }
    for (key, r) in &tabs {
        let machine = info.machines_col.machines.iter().find(|m| m.label == *key);
        let label = if key.is_empty() { crate::info::local_machine_name() } else { key.as_str() };
        let online = machine.is_none_or(|m| m.online);
        let on = *key == shown;
        let hover = hit(cursor, *r);
        g.hover_pointer |= hover;
        let tint = crate::render::pane_identity::device_shade(theme::surface(), label);
        let ground = if on { if online { tint } else { theme::surface_active() } } else { theme::surface() };
        if on || hover {
            g.round_rect_fill(r.0 + 1.0, r.1 + 1.0, r.2 - 2.0, r.3 - 2.0, 9.0, if on { ground } else { theme::surface_hover() });
        }
        let ink = if on { theme::foreground_on(ground) } else if online { theme::text() } else { theme::text_mute() };
        let mark = if on { ink } else if online { theme::enforce_contrast_at(tint, ground, 3.0) } else { theme::text_mute() };
        let named = r.3 >= TAB_H;
        let (ix, iy) = (r.0 + r.2 * 0.5 - 8.0, if named { r.1 + 7.0 } else { r.1 + (r.3 - 16.0) * 0.5 });
        g.queue_icon(&crate::device_icons::icon(label), ix, iy, 16.0, mark);
        if named {
            crate::sidebar_map::with_fitted(g, &shown_name(key), r.2 - 8.0, 10.5, on, 0, |g, fit| {
                for (line, w) in fit {
                    g.draw_text(r.0 + (r.2 - w) * 0.5, r.1 + 28.0, line, gpu::DrawOpts { font_size: 10.5, color: ink, bold: on, italic: false });
                }
            });
        }
        if let Some(signal) = call(info, key) {
            let (x, y) = (ix + 13.0, iy - 3.0);
            round_rect(g, x - 1.5, y - 1.5, 11.0, 11.0, 5.5, ground);
            round_rect(g, x, y, 8.0, 8.0, 4.0, signal.tone());
        }
        info.navigation.hits.push((Action::Section(key.clone()), *r));
        if key.is_empty() { info.navigation.home = Some(*r); }
        if machine.is_some() { info.navigation.heads.push((key.clone(), *r)); }
    }
    info.navigation.device_tabs = tabs;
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
        g.round_rect_stroke(r.0 + 1.0, r.1 + 1.0, r.2 - 2.0, r.3 - 2.0, 9.0, 2.0, theme::accent());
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
    /// 탭 줄 높이 — 방 목록은 이만큼 아래에서 시작하고 탭은 함께 스크롤되지 않는다.
    pub(crate) fn sidebar_device_tabs_h(&self) -> f32 {
        if self.activity.on || self.tabs_on_top { return 0.0; }
        tabs_height(tab_keys(&self.info.navigation, &self.info.machines_col.machines).len(), self.tab_strip_w())
    }

    pub(crate) fn sidebar_devices_content_h(&self) -> f32 {
        BAR_H + body_height(&self.info, self.tab_strip_w(), self.sidebar_local_content_h())
            + super::hidden_devices::height(&self.info.navigation, &self.info.machines_col.machines)
    }

    pub(crate) fn sidebar_local_body_offset(&self) -> f32 {
        BAR_H + LOCAL_GAP
    }

    /// 이 기기 방들이 사이드바에 서 있나.
    pub(crate) fn sidebar_local_rooms_shown(&self) -> bool {
        shown_device(&self.info.navigation, &self.info.machines_col.machines).is_empty()
    }

    pub(super) fn open_sidebar_device(&mut self, label: &str) {
        if self.info.navigation.open_device == label { return; }
        self.info.navigation.open_device = label.to_string();
        self.info.navigation.spring = None;
        self.sidebar_scroll_px = 0.0;
        self.close_freeze.thaw();
        self.chrome_dirty = true;
    }

    /// 보는 방이 바뀌면 그 방의 기기로 탭이 따라간다. 탭만 눌러 다른 기기를 들여다보는 동안은 그대로 둔다.
    pub(crate) fn follow_sidebar_device(&mut self) {
        let at = self.remote_view_of_window(self.active_window).map_or(String::new(), |(label, _)| label);
        let seat = (self.active_window, at.clone());
        let moved = self.info.navigation.followed.as_ref().is_some_and(|was| *was != seat);
        self.info.navigation.followed = Some(seat);
        if moved { self.open_sidebar_device(&at); }
    }

    /// 칸을 끌어 다른 기기 탭 위에 머물면 그 기기를 편다.
    pub(crate) fn spring_sidebar_device(&mut self) {
        let carrying = self.info.navigation.cell_drag.as_ref().is_some_and(|d| d.active)
            || self.tab_drag.as_ref().is_some_and(|d| d.active)
            || self.header_drag.as_ref().is_some_and(|d| d.active)
            || self.sidebar_row_drag.as_ref().is_some_and(|d| d.active);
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
            let room = self.info.navigation.room_cards.cancel_resize();
            if device || room {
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
        }
        if let Some(window) = &self.window {
            window.set_cursor(if self.sidebar_device_header_at(cursor) { CursorIcon::Pointer } else { CursorIcon::Default });
        }
        self.chrome_dirty = true;
        true
    }
}
