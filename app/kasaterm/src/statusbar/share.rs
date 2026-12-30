//! 링크로 보기 판(Windows·리눅스). 맥은 `appkit` 이 같은 `share::cards` 를 말풍선으로 옮긴다.

use super::*;
use crate::native_controls as controls;

const HEAD: f32 = 44.0;
const TITLE_H: f32 = 48.0;
const SWITCH_H: f32 = 34.0;
const BUTTONS_H: f32 = 44.0;

fn card_h(card: &crate::share::Card) -> f32 {
    TITLE_H + card.switches.len() as f32 * SWITCH_H + BUTTONS_H
}

pub(super) fn paint(g: &mut gpu::GpuRenderer, sb: &mut state::StatusbarState, cursor: (f32, f32), anchor: (f32, f32, f32, f32), viewport: (f32, f32)) {
    let cards = crate::share::cards();
    let w = 320.0_f32.min((viewport.0 - 16.0).max(1.0));
    let body: f32 = cards.iter().map(card_h).sum();
    let h = (HEAD + body).min(crate::layer::room_beside(anchor, viewport.1).min(viewport.1 - 16.0).max(1.0));
    let x = (anchor.0 + anchor.2 - w).clamp(8.0, (viewport.0 - w - 8.0).max(8.0));
    let y = crate::layer::top_beside(anchor, h, viewport.1);
    sb.popover_rect = Some((x, y, w, h));
    panel_rect_outlined(g, x, y, w, h, theme::radius_md(), theme::bg());
    let text = |g: &mut gpu::GpuRenderer, xx, yy, value: &str, size, color, bold| {
        let value = crate::info::fit_text(g, &crate::native_strings::text(value), w - 28.0, size, bold);
        g.draw_text(xx, yy, &value, gpu::DrawOpts { font_size: size, color, bold, italic: false });
    };
    text(g, x + 14.0, y + 14.0, "링크로 보기", 13.0, theme::text(), true);
    let inner = (h - HEAD).max(0.0);
    sb.popover_scroll = sb.popover_scroll.clamp(0.0, (body - inner).max(0.0));
    g.push_clip(x + 1.0, y + HEAD, (w - 2.0).max(0.0), inner);
    let mut ry = y + HEAD - sb.popover_scroll;
    for card in cards {
        g.rect(x + 14.0, ry, w - 28.0, 1.0, theme::border());
        text(g, x + 14.0, ry + 9.0, &card.title, 12.0, theme::text(), true);
        text(g, x + 14.0, ry + 28.0, &card.detail, 10.5, theme::text_dim(), false);
        ry += TITLE_H;
        for (label, on, press) in card.switches {
            text(g, x + 14.0, ry + 9.0, label, 12.0, theme::text(), false);
            let slot = (x + w - 50.0, ry + 7.0, 36.0, 20.0);
            crate::settings::toggle(g, slot, on, cursor);
            if let Some(rect) = g.clip_hit(slot) { sb.popover_hits.push((state::StatusbarHit::Share(press), rect)); }
            ry += SWITCH_H;
        }
        let mut right = x + w - 14.0;
        for (label, press) in card.buttons.into_iter().rev() {
            let bw = controls::button_width(g, label, 30.0, false);
            right -= bw;
            let rect = controls::content_button(g, (right, ry + 5.0, bw, 30.0), cursor, label, Default::default());
            if let Some(rect) = g.clip_hit(rect) { sb.popover_hits.push((state::StatusbarHit::Share(press), rect)); }
            right -= 6.0;
        }
        ry += BUTTONS_H;
    }
    g.pop_clip();
}
