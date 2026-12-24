//! 맥 AppKit 폼 쪽들이 같이 쓰는 행 도우미.

use super::sketches::{art, Sketch};
use super::SettingsAction;
use crate::macos_ui::settings::{Choice, Control, Row};

pub(super) fn switch(label: &str, on: bool, toggle: SettingsAction) -> Row {
    Row::new(label, "", Some(Control::Switch { on, toggle }))
}

/// 차례 값 — 지금 값이 차례에 없으면(옛 설정·손으로 고친 값) 그 자리에 끼워 지금 값이 보이게 한다.
pub(super) fn stepper<T: Copy + Ord>(
    label: &str, current: T, values: impl IntoIterator<Item = T>, name: impl Fn(T) -> String, action: impl Fn(T) -> SettingsAction,
) -> Row {
    let mut values: Vec<T> = values.into_iter().collect();
    values.sort();
    values.dedup();
    if !values.contains(&current) {
        values.push(current);
        values.sort();
    }
    let choices = values.into_iter().map(|value| Choice::new(name(value), value == current, action(value))).collect();
    Row::new(label, "", Some(Control::Stepper(choices)))
}

/// 고르는 것마다 그림 하나.
pub(super) fn sketches<const N: usize>(label: &'static str, cells: [(&str, bool, SettingsAction, Sketch); N]) -> Row {
    Row::new(label, "", Some(Control::Sketches(cells.map(|(name, on, action, sketch)| (Choice::new(name, on, action), art(sketch))).to_vec())))
}
