//! 본창 안에 떠 있는 칸 — 칸 머리의 띄우기 단추가 칸을 트리에서 들어 본창 위에 띄운다.
//!
//! 칸은 별도창(`AuxTerminal`)과 같은 길로 그리고 받는다. 다른 것은 창의 자리뿐이다: 제목 띠 없는 창을 본창의
//! 자식 창으로 붙여 본창과 함께 움직이고 늘 그 위에 서게 한다. 접으면 창을 숨기고 본창 칸 자리 오른쪽 아래에
//! 알약을 세운다. 맥 전용이다 — 자식 창 접착은 AppKit 의 것이고, 다른 OS 는 옛 별도 창으로 연다.
use super::*;

/// 접힌 칸 알약의 높이·최대 폭·칸 자리 모서리에서 떨어진 거리·알약 사이.
const CAPSULE_H: f32 = 28.0;
const CAPSULE_MAX_W: f32 = 220.0;
const CAPSULE_INSET: f32 = 12.0;
const CAPSULE_GAP: f32 = 6.0;
/// 새로 띄운 칸이 앞서 띄운 칸을 고스란히 덮지 않게 밀어 두는 거리.
const CASCADE: f32 = 28.0;

impl App {
    pub(super) fn floating_attributes(attrs: WindowAttributes) -> WindowAttributes {
        let attrs = attrs.with_min_inner_size(LogicalSize::new(AUX_MIN_W, AUX_MIN_H));
        #[cfg(target_os = "macos")]
        let attrs = {
            use winit::platform::macos::WindowAttributesExtMacOS;
            attrs
                .with_titlebar_transparent(true)
                .with_title_hidden(true)
                .with_titlebar_buttons_hidden(true)
                .with_fullsize_content_view(true)
                .with_has_shadow(true)
        };
        attrs
    }

    /// 본창 칸 자리의 화면 좌표(물리 px).
    fn main_pane_area_px(&self) -> Option<(f32, f32, f32, f32)> {
        let main = self.window.as_ref()?;
        let origin = main.inner_position().ok()?;
        let scale = main.scale_factor() as f32;
        let area = self.pane_area().bounds();
        Some((origin.x as f32 + area.x * scale, origin.y as f32 + area.y * scale, area.w * scale, area.h * scale))
    }

    /// 처음 띄우는 자리 — 칸 자리 오른쪽에 넓이 45%·높이 60%, 위에서 30% 내려온 곳. 앞서 뜬 칸이 있으면
    /// 그만큼 왼쪽 아래로 민다.
    pub(super) fn floating_default_frame(&self) -> Option<crate::auxwin::FrameRecord> {
        let (ax, ay, aw, ah) = self.main_pane_area_px()?;
        let scale = self.window.as_ref()?.scale_factor() as f32;
        let w = (aw * 0.45).max(AUX_MIN_W * scale).min(aw);
        let h = (ah * 0.6).max(AUX_MIN_H * scale).min(ah);
        let shift = CASCADE * scale * self.aux.terminals.iter().filter(|t| t.floating && t.home_window == self.active_window).count() as f32;
        let x = (ax + aw - w - CAPSULE_INSET * scale - shift).max(ax);
        let y = (ay + (ah - h) * 0.3 + shift).min(ay + ah - h).max(ay);
        Some(crate::auxwin::FrameRecord { x: x as i32, y: y as i32, width: w as u32, height: h as u32 })
    }

    /// 틀을 본창 칸 자리 안으로 민다. 본창보다 크면 칸 자리에 맞춰 줄인다.
    pub(super) fn floating_frame_inside(&self, f: crate::auxwin::FrameRecord) -> crate::auxwin::FrameRecord {
        let Some((ax, ay, aw, ah)) = self.main_pane_area_px() else { return f };
        let w = (f.width as f32).min(aw).max(1.0);
        let h = (f.height as f32).min(ah).max(1.0);
        let x = (f.x as f32).clamp(ax, (ax + aw - w).max(ax));
        let y = (f.y as f32).clamp(ay, (ay + ah - h).max(ay));
        crate::auxwin::FrameRecord { x: x as i32, y: y as i32, width: w as u32, height: h as u32 }
    }

    pub(super) fn show_floating(&mut self, idx: usize) {
        let Some(main) = self.window.clone() else { return };
        let Some(t) = self.aux.terminals.get_mut(idx) else { return };
        if t.shown {
            return;
        }
        t.window.set_visible(true);
        crate::webpane::attach_child(&main, &t.window);
        t.shown = true;
        t.redraw();
    }

    /// 본창에서 떼고 숨긴다. AppKit 은 자식인 채로 숨기면 다음에 보일 때 엉뚱한 겹 순서로 돌아온다.
    pub(super) fn hide_floating(&mut self, idx: usize) {
        let Some(main) = self.window.clone() else { return };
        let Some(t) = self.aux.terminals.get_mut(idx) else { return };
        if !t.floating || !t.shown {
            return;
        }
        crate::webpane::detach_child(&main, &t.window);
        t.window.set_visible(false);
        t.shown = false;
    }

    pub(crate) fn minimize_floating(&mut self, idx: usize) {
        let Some(t) = self.aux.terminals.get_mut(idx) else { return };
        if !t.floating {
            return;
        }
        t.minimized = true;
        self.hide_floating(idx);
        if let Some(main) = &self.window {
            main.focus_window();
            main.request_redraw();
        }
        self.chrome_dirty = true;
    }

    pub(crate) fn restore_floating(&mut self, idx: usize) {
        let Some(t) = self.aux.terminals.get_mut(idx) else { return };
        if !t.floating {
            return;
        }
        t.minimized = false;
        let home = t.home_window;
        if home < self.windows.len() && home != self.active_window {
            self.switch_window(home);
        }
        self.show_floating(idx);
        if let Some(t) = self.aux.terminals.get(idx) {
            t.window.focus_window();
        }
        self.chrome_dirty = true;
        if let Some(main) = &self.window {
            main.request_redraw();
        }
    }

    /// 틱마다 — 떠 있는 칸은 제 방이 보일 때만 서고, 본창 크기가 바뀌거나 끌어 놓은 자리가 칸 자리를 벗어나면
    /// 안으로 들인다. 바뀐 것이 없으면 AppKit 을 부르지 않는다.
    pub(crate) fn sync_floating_terminals(&mut self) {
        if !self.aux.terminals.iter().any(|t| t.floating) {
            return;
        }
        for idx in 0..self.aux.terminals.len() {
            let t = &self.aux.terminals[idx];
            if !t.floating {
                continue;
            }
            let want = !t.minimized && (t.home_window == self.active_window || t.home_window >= self.windows.len());
            match (want, t.shown) {
                (true, false) => self.show_floating(idx),
                (false, true) => self.hide_floating(idx),
                _ => {}
            }
        }
        if mouse_held() {
            return;
        }
        for t in self.aux.terminals.iter().filter(|t| t.floating && t.shown) {
            let (Ok(pos), size) = (t.window.outer_position(), t.window.inner_size()) else { continue };
            let now = crate::auxwin::FrameRecord { x: pos.x, y: pos.y, width: size.width, height: size.height };
            let fit = self.floating_frame_inside(now.clone());
            if (fit.x, fit.y) != (now.x, now.y) {
                t.window.set_outer_position(winit::dpi::PhysicalPosition::new(fit.x, fit.y));
            }
            if (fit.width, fit.height) != (now.width, now.height) {
                let _ = t.window.request_inner_size(winit::dpi::PhysicalSize::new(fit.width, fit.height));
            }
        }
    }

    /// 떠 있는 칸 머리의 빈 자리를 누르면 창을 끈다(그 아래 본문은 셸 몫이다).
    pub(super) fn drag_floating_header(&mut self, idx: usize) {
        let Some(t) = self.aux.terminals.get(idx) else { return };
        if t.floating && t.cursor_px.1 <= AUX_HEADER_H {
            let _ = t.window.drag_window();
        }
    }

    /// 떠 있는 칸 머리의 이름 — 본창 칸 머리처럼 「학생 · 작업」.
    pub(super) fn floating_label(&self, pane_id: &str) -> String {
        let ws = self.ws.lock().unwrap();
        let student = self.display_pane_char(&ws, pane_id);
        let task = ws
            .panes
            .get(pane_id)
            .and_then(|p| self.pane_tab_labels(&ws, pane_id, p).get(p.active_tab).cloned())
            .filter(|s| !s.trim().is_empty());
        match (student, task) {
            (Some(c), Some(t)) => format!("{c} · {t}"),
            (Some(c), None) => c,
            (None, Some(t)) => t,
            (None, None) => pane_id.to_string(),
        }
    }

    /// 이 방의 접힌 칸 — (칸, 머리 이름). 본창 그리기가 알약으로 세운다.
    pub(crate) fn floating_capsules(&self) -> Vec<(String, String)> {
        self.aux
            .terminals
            .iter()
            .filter(|t| t.floating && t.minimized && t.home_window == self.active_window)
            .map(|t| (t.pane_id.clone(), self.floating_label(&t.pane_id)))
            .collect()
    }

    /// 접힌 칸 알약을 눌렀으면 펼친다.
    pub(crate) fn floating_capsule_click(&mut self, x: f32, y: f32) -> bool {
        let Some(pane) = self
            .aux
            .capsule_hits
            .iter()
            .find(|(_, (rx, ry, rw, rh))| x >= *rx && x <= rx + rw && y >= *ry && y <= ry + rh)
            .map(|(pane, _)| pane.clone())
        else {
            return false;
        };
        if let Some(idx) = self.aux_terminal_index(&pane) {
            self.restore_floating(idx);
        }
        true
    }

    /// 저장할 떠 있는 칸 상태 — 접어 두었는지. 옛 별도 창이면 None.
    pub(crate) fn floating_state(&self, pane_id: &str) -> Option<bool> {
        self.aux.terminals.iter().find(|t| t.pane_id == pane_id && t.floating).map(|t| t.minimized)
    }
}

/// 마우스 단추를 쥔 채인가 — 창을 끄는 동안 자리를 들이면 손과 싸운다.
fn mouse_held() -> bool {
    #[cfg(target_os = "macos")]
    {
        objc2_app_kit::NSEvent::pressedMouseButtons() != 0
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// 본창 칸 자리 오른쪽 아래에 접힌 칸 알약을 오른쪽에서 왼쪽으로 세운다. 누를 자리를 돌려준다.
pub(crate) fn paint_capsules(
    g: &mut gpu::GpuRenderer,
    capsules: &[(String, String)],
    area: crate::pane_geometry::PaneRect,
    corner: crate::pane_options::Spot,
    cursor: (f32, f32),
) -> Vec<(String, (f32, f32, f32, f32))> {
    const ICON: f32 = 13.0;
    const PAD: f32 = 10.0;
    let mut hits = Vec::new();
    let from_left = corner.side == crate::pane_options::Side::Left;
    // 구석에서 안쪽으로 하나씩 늘어선다.
    let mut edge = if from_left { area.x + CAPSULE_INSET } else { area.x + area.w - CAPSULE_INSET };
    // 위 구석은 칸 머리를 가리지 않게 그 아래에 선다.
    let y = if corner.bottom { area.y + area.h - CAPSULE_INSET - CAPSULE_H } else { area.y + crate::PANE_HEADER_HEIGHT + CAPSULE_INSET };
    for (pane, label) in capsules {
        let text_w = g.measure_chrome_text(label, 12.0, false);
        let w = (PAD * 2.0 + ICON + 6.0 + text_w).min(CAPSULE_MAX_W);
        let x = if from_left { edge } else { edge - w };
        if x < area.x || x + w > area.x + area.w {
            break;
        }
        let hover = cursor.0 >= x && cursor.0 <= x + w && cursor.1 >= y && cursor.1 <= y + CAPSULE_H;
        crate::round_rect(g, x - 1.0, y - 1.0, w + 2.0, CAPSULE_H + 2.0, theme::radius_md() + 1.0, theme::border());
        crate::round_rect(g, x, y, w, CAPSULE_H, theme::radius_md(), if hover { theme::surface_hover() } else { theme::surface() });
        let ink = if hover { theme::text() } else { theme::text_dim() };
        g.queue_icon("terminal", x + PAD, y + (CAPSULE_H - ICON) / 2.0, ICON, ink);
        let shown = crate::info::fit_text(g, label, w - PAD * 2.0 - ICON - 6.0, 12.0, false);
        g.draw_text(
            x + PAD + ICON + 6.0,
            y + (CAPSULE_H - 12.0) / 2.0 - 1.0,
            &shown,
            gpu::DrawOpts { font_size: 12.0, color: ink, bold: false, italic: false },
        );
        g.icon_tip((x, y, w, CAPSULE_H), crate::icon_tooltip::Tip::name("펼치기"));
        hits.push((pane.clone(), (x, y, w, CAPSULE_H)));
        edge = if from_left { x + w + CAPSULE_GAP } else { x - CAPSULE_GAP };
    }
    hits
}
