//! 기기 줄 — 사이드바 맨 위에 기기를 동그라미로 세우고 고른 기기의 방만 그 아래에 편다(design.md 「사이드바 기기 줄」).
//! 기기마다 묶음을 쌓아 두던 때는 어디서 다른 기기가 시작하는지 스크롤하며 찾아야 했다. 다른 기기에서 부르는 칸은 그 탭의 점이 말한다.

use super::*;
use super::device_order::Order;

pub(super) const LOCAL_GAP: f32 = 6.0;
/// 기기 줄 아래에서 고른 기기의 이름과 보기 스위치가 서는 줄.
pub(super) const BAR_H: f32 = 34.0;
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

/// 동그라미 아래 이름. 다 안 들어가면 같은 집 기기마다 되풀이되는 주인 이름과 뒤 낱말부터 뺀다.
fn short_name(g: &mut gpu::GpuRenderer, name: &str, room: f32, bold: bool) -> String {
    let mut name = name.split_once("의 ").map_or(name, |(_, own)| own).trim();
    while g.measure_chrome_text(name, 10.5, bold) > room {
        let Some((front, _)) = name.rsplit_once(' ') else { break };
        name = front.trim_end();
    }
    crate::screenread::clip_px(g, name, 10.5, bold, room)
}

fn step(width: f32) -> f32 {
    if tabs_named(width) { STEP } else { STEP_BARE }
}

/// 기기 줄이 먹는 높이. 기기가 하나뿐이면 고를 것이 없어 줄도 없다.
pub(super) fn tabs_height(count: usize, width: f32) -> f32 {
    if count < 2 || width <= 0.0 { return 0.0; }
    if tabs_named(width) { TAB_H } else { TAB_BARE_H }
}

/// 옆으로 밀 수 있는 거리.
pub(super) fn tabs_overflow(count: usize, width: f32) -> f32 {
    (count as f32 * step(width) - (width - 2.0 * TAB_INSET)).max(0.0)
}

pub(super) fn tab_rects(keys: &[String], left: f32, top: f32, width: f32, scroll: f32) -> Vec<(String, Rect)> {
    if keys.len() < 2 { return Vec::new(); }
    let (w, h) = (step(width), tabs_height(keys.len(), width));
    keys.iter().enumerate().map(|(i, key)| (key.clone(), (left + TAB_INSET + i as f32 * w - scroll, top, w, h))).collect()
}

/// 고른 기기의 방·숨긴 방·창 밖 셸까지의 높이.
fn body_height(info: &state::InfoState, width: f32, local_content_h: f32) -> f32 {
    let nav = &info.navigation;
    let shown = shown_device(nav, &info.machines_col.machines);
    match info.machines_col.machines.iter().find(|m| m.label == shown) {
        Some(machine) => content_height(machine, Folds { collapsed: &nav.collapsed_rooms, kept: &nav.room_cards.open_remote(), viewing: nav.viewing.as_ref() }, &nav.list_rooms, width, &nav.room_cards, &nav.glide)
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
    let shown = shown_device(&info.navigation, &info.machines_col.machines).to_string();
    let view = (left, bottom - height, width, height);
    let limit = tabs_overflow(keys.len(), width);
    let nav = &mut info.navigation;
    if std::mem::take(&mut nav.device_reveal) {
        // 고른 기기가 밀려나 있으면 보이는 데까지만 민다.
        if let Some(i) = keys.iter().position(|key| *key == shown) {
            let (from, room) = (i as f32 * step(width), width - 2.0 * TAB_INSET - step(width));
            // 앞뒤 기기가 살짝 걸리게 두어 더 있음을 말한다.
            let peek = step(width) * 0.4;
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
    let named = tabs_named(width);
    let size = if named { FACE } else { FACE_BARE };
    let base = theme::panel_bg();
    let mut seen_tabs = Vec::new();
    g.push_clip(view.0, view.1 - 4.0, view.2, view.3 + 4.0);
    for (key, r) in tab_rects(&keys, left, view.1, width, info.navigation.device_scroll) {
        let Some(seen) = clipped(r, view) else { continue };
        let machine = info.machines_col.machines.iter().find(|m| m.label == key);
        let label = if key.is_empty() { crate::info::local_machine_name() } else { key.as_str() };
        let online = machine.is_none_or(|m| m.online);
        let on = key == shown;
        let hover = hit(cursor, seen);
        g.hover_pointer |= hover;
        let tint = crate::render::pane_identity::device_shade(theme::surface(), label);
        let ground = if on { if online { tint } else { theme::surface_active() } }
            else { theme::lerp(base, theme::text(), if hover { 0.16 } else { 0.09 }) };
        let (x, y) = (r.0 + (r.2 - size) * 0.5, r.1 + 4.0);
        g.round_rect_fill(x, y, size, size, if on { size / 3.0 } else { size * 0.5 }, ground);
        let mark = if on { theme::foreground_on(ground) } else if online { theme::enforce_contrast_at(tint, ground, 3.0) } else { theme::text_mute() };
        let icon = size * 0.5;
        g.queue_icon(&crate::device_icons::icon(label), x + icon * 0.5, y + icon * 0.5, icon, mark);
        if named {
            let name = short_name(g, &shown_name(&key), r.2 - 2.0, on);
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

/// 「목록 | 배치도」 — 둘 중 하나를 고르는 것이라 여닫는 단추와 모양이 다르다. 좁으면 지금과 다른 보기로 가는 단추 하나만 선다.
pub(super) fn draw_switch(g: &mut gpu::GpuRenderer, nav: &mut NavigationState, right: &mut f32, top: f32, narrow: bool, cursor: (f32, f32), viewport: Rect) {
    let list = nav.list_rooms.default_list;
    let fill = |t: f32| theme::lerp(theme::panel_bg(), theme::text(), t);
    const W: f32 = 28.0;
    const H: f32 = 24.0;
    let views = [(true, "list", "목록"), (false, "layout-grid", "배치도")];
    let shown: Vec<_> = views.into_iter().filter(|(want, ..)| !narrow || *want != list).collect();
    let w = W * shown.len() as f32;
    *right -= w;
    let (x, y) = (*right, top + 5.0);
    g.round_rect_fill(x, y, w, H, H * 0.5, fill(0.07));
    let mut rects = [None; 2];
    for (i, (want, icon, name)) in shown.into_iter().enumerate() {
        let r = (x + i as f32 * W, y, W, H);
        let Some(seen) = clipped(r, viewport) else { continue };
        let (on, hover) = (want == list, hit(cursor, seen));
        if on || hover { g.round_rect_fill(r.0 + 2.0, r.1 + 2.0, W - 4.0, H - 4.0, H * 0.5 - 2.0, fill(if on { 0.24 } else { 0.12 })); }
        g.hover_pointer |= hover;
        g.queue_icon(icon, r.0 + 7.5, r.1 + 5.5, 13.0, if on || hover { theme::text() } else { theme::text_dim() });
        g.icon_tip(seen, Tip::name(name));
        nav.hits.push((Action::Body(want), seen));
        rects[usize::from(!want)] = Some(seen);
    }
    nav.switch = rects;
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

    /// 기기 줄 위에서 굴리면 옆으로 민다. 넘치지 않으면 세로 굴림을 그대로 둔다.
    pub(crate) fn sidebar_devices_wheel(&mut self, (dx, dy): (f32, f32)) -> bool {
        if self.activity.on || !self.sidebar_device_header_at(self.cursor_px) { return false; }
        let count = tab_keys(&self.info.navigation, &self.info.machines_col.machines).len();
        let limit = tabs_overflow(count, self.tab_strip_w());
        if limit <= 0.0 { return false; }
        let by = if dx.abs() > dy.abs() { dx } else { dy };
        self.info.navigation.device_scroll = (self.info.navigation.device_scroll - by).clamp(0.0, limit);
        self.chrome_dirty = true;
        true
    }

    /// 새 방 단추 — 제목 띠의 오른쪽 끝. 여닫는 단추나 창 단추가 그 자리에 있으면 `None` 이고 이름 줄에 선다.
    pub(crate) fn sidebar_new_room_rect(&self) -> Option<Rect> {
        if self.lite || self.tabs_on_top || !self.sidebar_visible || self.sidebar_slide.is_some() || self.activity.on { return None; }
        // Windows 는 창 단추나 여닫는 단추가 그 끝을 쓴다.
        if cfg!(windows) { return None; }
        let machine = self.info.machines_col.machines.iter().find(|m| m.label == shown_device(&self.info.navigation, &self.info.machines_col.machines));
        if machine.is_some_and(|m| !m.online) { return None; }
        let size = crate::native_controls::TOOLBAR_SIZE;
        let x = self.tab_strip_x() + self.tab_strip_w() - 10.0 - size;
        let (tx, _, tw, _) = self.file_tree_toggle_rect();
        let free = if self.sidebar_on_right() { x >= self.tab_strip_x() + SIDEBAR_TAB_INSET } else { x >= tx + tw + 8.0 };
        free.then(|| (x, crate::band_y(size), size, size))
    }

    pub(crate) fn sidebar_new_room_click(&mut self, cursor: (f32, f32)) -> bool {
        if !self.info.navigation.band_plus.is_some_and(|r| hit(cursor, r)) || self.sidebar_new_room_rect().is_none() { return false; }
        let shown = shown_device(&self.info.navigation, &self.info.machines_col.machines).to_string();
        self.sidebar_action(if shown.is_empty() { Action::NewLocalRoom } else { Action::NewRoom(shown) });
        true
    }

    /// 이 기기 방들이 사이드바에 서 있나.
    pub(crate) fn sidebar_local_rooms_shown(&self) -> bool {
        shown_device(&self.info.navigation, &self.info.machines_col.machines).is_empty()
    }

    pub(super) fn open_sidebar_device(&mut self, label: &str) {
        if self.info.navigation.open_device == label { return; }
        self.info.navigation.open_device = label.to_string();
        self.info.navigation.device_reveal = true;
        self.info.navigation.spring = None;
        self.sidebar_scroll_px = 0.0;
        self.close_freeze.thaw();
        self.chrome_dirty = true;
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
        if !self.info.navigation.room_cards.sprung.is_empty() && !self.carrying_cell() {
            self.info.navigation.room_cards.sprung.clear();
            self.chrome_dirty = true;
            return;
        }
        if !self.carrying_cell() { self.info.navigation.spring_room = None; return; }
        let at = self.cursor_px;
        let local = self.window_tab_rects.iter().find(|(_, r)| hit(at, *r)).map(|(i, _)| *i)
            .filter(|i| self.room_foldable(*i) && !self.room_open(*i)).map(RoomId::Local);
        let over = local.or_else(|| self.info.navigation.hits.iter().find(|(_, r)| hit(at, *r)).and_then(|(action, _)| match action {
            Action::Open { label, window, room, focus: None } => Some(RoomId::Remote(room_key(label, *window, room))),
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
            self.enter_sidebar_device(&drag.label);
        }
        if let Some(window) = &self.window {
            window.set_cursor(if self.sidebar_device_header_at(cursor) { CursorIcon::Pointer } else { CursorIcon::Default });
        }
        self.chrome_dirty = true;
        true
    }
}

/// 제목 띠의 새 방 단추. 그린 자리를 적어 두어 안 그린 장에서는 눌리지 않는다.
pub(super) fn draw_new_room(g: &mut gpu::GpuRenderer, nav: &mut NavigationState, rect: Option<Rect>, cursor: (f32, f32), new_room_key: bool) {
    nav.band_plus = rect;
    let Some(r) = rect else { return };
    let hover = hit(cursor, r);
    g.hover_pointer |= hover;
    g.round_rect_fill(r.0, r.1, r.2, r.3, r.3 * 0.5, theme::lerp(theme::panel_bg(), theme::text(), if hover { 0.2 } else { 0.1 }));
    g.queue_icon("plus", r.0 + 6.0, r.1 + 6.0, r.2 - 12.0, theme::text());
    g.icon_tip(r, Tip::name("새 방").with_shortcut(new_room_key.then_some(crate::shortcuts::Shortcut::NewRoom)));
}

/// 그 기기의 방 이름과 원본 방 번호, 목록 차례대로.
fn rooms_of(machine: &state::MachinesColMachine) -> Vec<(String, Option<u64>)> {
    rooms(machine).into_iter().map(|(room, list)| (room, list[0].window)).collect()
}
