use std::borrow::Cow;
use std::time::{Duration, Instant};

use crate::shortcuts::Shortcut;

type Rect = (f32, f32, f32, f32);
const DELAY: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Tip {
    name: &'static str,
    shortcut: Option<Shortcut>,
}

impl Tip {
    pub(crate) const fn name(name: &'static str) -> Self {
        Self { name, shortcut: None }
    }

    pub(crate) const fn shortcut(name: &'static str, shortcut: Shortcut) -> Self {
        Self { name, shortcut: Some(shortcut) }
    }

    pub(crate) const fn with_shortcut(self, shortcut: Option<Shortcut>) -> Self {
        Self { shortcut, ..self }
    }

    #[cfg(target_os = "macos")]
    pub(crate) const fn label(self) -> &'static str {
        self.name
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn shortcut_label(self) -> Option<String> {
        self.shortcut.map(Shortcut::label)
    }

    pub(crate) fn text(self) -> Cow<'static, str> {
        match self.shortcut {
            Some(shortcut) => format!("{} {}", self.name, shortcut.label()).into(),
            None => self.name.into(),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Target {
    rect: Rect,
    tip: Tip,
}

#[derive(Default)]
pub(crate) struct IconTooltips {
    targets: Vec<Target>,
    hovered: Option<Target>,
    deadline: Option<Instant>,
    /// 맥: 자리 없이 글만 온 툴팁과 그때의 커서. 시스템 툴팁이 띄운다(`macos_ui::tooltip`).
    #[cfg(target_os = "macos")]
    hover: Option<((f32, f32), String)>,
}

impl IconTooltips {
    pub(crate) fn begin_frame(&mut self) {
        self.targets.clear();
        #[cfg(target_os = "macos")]
        {
            self.hover = None;
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn offer_hover(&mut self, cursor: (f32, f32), text: String) {
        self.hover = Some((cursor, text));
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn hover(&self) -> Option<((f32, f32), &str)> {
        self.hover.as_ref().map(|(cursor, text)| (*cursor, text.as_str()))
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn regions(&self) -> impl Iterator<Item = (Rect, Cow<'static, str>)> + '_ {
        self.targets.iter().map(|target| (target.rect, target.tip.text()))
    }

    pub(crate) fn add(&mut self, rect: Rect, tip: Tip) {
        if rect.2 > 0.0 && rect.3 > 0.0 {
            self.targets.push(Target { rect, tip });
        }
    }

    pub(crate) fn cover(&mut self, (x, y, w, h): Rect) {
        self.targets.retain(|target| {
            let (tx, ty, tw, th) = target.rect;
            tx >= x + w || tx + tw <= x || ty >= y + h || ty + th <= y
        });
    }

    pub(crate) fn hit(&self, cursor: (f32, f32)) -> bool {
        self.target(cursor).is_some()
    }

    fn target(&self, (cx, cy): (f32, f32)) -> Option<Target> {
        self.targets.iter().rev().find(|target| {
            let (x, y, w, h) = target.rect;
            cx >= x && cx < x + w && cy >= y && cy < y + h
        }).copied()
    }

    pub(crate) fn pointer_changed(&mut self, cursor: (f32, f32), now: Instant) -> bool {
        self.set_target(self.target(cursor), now)
    }

    pub(crate) fn dismiss(&mut self) -> bool {
        self.deadline = None;
        self.hovered.take().is_some()
    }

    fn set_target(&mut self, target: Option<Target>, now: Instant) -> bool {
        if self.hovered == target { return false; }
        self.hovered = target;
        self.deadline = target.map(|_| now + DELAY);
        true
    }

    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    pub(crate) fn advance(&mut self, now: Instant) -> bool {
        if self.deadline.is_some_and(|deadline| now >= deadline) {
            self.deadline = None;
            true
        } else {
            false
        }
    }

    // 맥은 시스템 툴팁이 띄워서 그리는 쪽이 묻지 않는다.
    #[cfg(any(test, not(target_os = "macos")))]
    pub(crate) fn visible(&self) -> Option<(Rect, Tip)> {
        if self.deadline.is_some() { return None; }
        self.hovered.map(|target| (target.rect, target.tip))
    }
}

pub(crate) fn position(
    (mx, my): (f32, f32),
    (w, h): (f32, f32),
    (win_w, win_h): (f32, f32),
) -> (f32, f32) {
    let x = (mx + 12.0).clamp(4.0, (win_w - w - 4.0).max(4.0));
    let below = my + 18.0;
    let y = if below + h <= win_h - 4.0 { below } else { my - 12.0 - h };
    (x, y.clamp(4.0, (win_h - h - 4.0).max(4.0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltip_flips_above_the_bottom_bar_and_stays_in_the_viewport() {
        let viewport = (800.0, 500.0);
        let size = (120.0, 30.0);
        assert_eq!(position((20.0, 20.0), size, viewport), (32.0, 38.0));
        assert_eq!(position((792.0, 489.0), size, viewport), (676.0, 447.0));
        assert_eq!(position((795.0, 50.0), (792.0, 492.0), viewport), (4.0, 4.0));
    }

    #[test]
    fn hover_waits_for_deadline_and_switching_targets_restarts_it() {
        let mut tips = IconTooltips::default();
        let start = Instant::now();
        tips.add((0.0, 0.0, 24.0, 24.0), Tip::name("목록"));
        tips.add((24.0, 0.0, 24.0, 24.0), Tip::name("배치도"));
        assert!(tips.pointer_changed((2.0, 2.0), start));
        assert!(!tips.pointer_changed((3.0, 2.0), start + DELAY / 2));
        assert!(!tips.advance(start + DELAY / 2));
        assert!(tips.visible().is_none());
        assert!(tips.advance(start + DELAY));
        assert_eq!(tips.visible().unwrap().1.text(), "목록");
        assert_eq!(tips.deadline(), None);
        assert!(tips.pointer_changed((24.0, 2.0), start + DELAY));
        assert!(tips.visible().is_none());
        assert!(tips.advance(start + 2 * DELAY));
        assert_eq!(tips.visible().unwrap().1.text(), "배치도");
        tips.begin_frame();
        assert!(tips.pointer_changed((24.0, 2.0), start + 2 * DELAY));
        assert!(tips.visible().is_none());
    }
}
