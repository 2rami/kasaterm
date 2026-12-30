//! 보는 기기의 색을 앱에 입히는 정도 — 어디까지, 얼마나 진하게, 얼마나 밝게. 색 계산은 `theme::grounds_of` 가 한다.
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Reach {
    Off,
    Sidebar,
    /// 사이드바만 물들이면 창의 색과 따로 놀아, 처음 값은 창까지다.
    #[default]
    Window,
}

impl Reach {
    pub(crate) const CHOICES: [(Self, &'static str, &'static str); 3] =
        [(Self::Off, "off", "안 입히기"), (Self::Sidebar, "sidebar", "사이드바만"), (Self::Window, "window", "창까지")];
}

/// 눈금은 0..=100 이고 50 이 처음 값이다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DeviceTint {
    pub reach: Reach,
    pub depth: u8,
    pub pane: u8,
    pub light: u8,
}

impl Default for DeviceTint {
    fn default() -> Self { Self { reach: Reach::default(), depth: 50, pane: 50, light: 50 } }
}

pub(crate) const KEYS: [&str; 4] = ["device_tint", "device_tint_depth", "device_tint_pane", "device_tint_light"];

impl DeviceTint {
    pub(crate) fn load(settings: &Value) -> Self {
        let level = |key: &str| settings[key].as_u64().map_or(50, |n| n.min(100) as u8);
        let reach = settings[KEYS[0]].as_str();
        Self {
            reach: Reach::CHOICES.iter().find(|(_, key, _)| Some(*key) == reach).map_or_else(Reach::default, |(reach, ..)| *reach),
            depth: level(KEYS[1]),
            pane: level(KEYS[2]),
            light: level(KEYS[3]),
        }
    }

    pub(crate) fn packed(self) -> u32 {
        // 0 은 「아직 안 정함」이라 처음 값으로 읽힌다.
        1 << 31 | (self.reach as u32) << 24 | u32::from(self.depth) << 16 | u32::from(self.pane) << 8 | u32::from(self.light)
    }

    pub(crate) fn unpacked(packed: u32) -> Self {
        if packed == 0 { return Self::default(); }
        let reach = [Reach::Off, Reach::Sidebar, Reach::Window][((packed >> 24) & 3).min(2) as usize];
        Self { reach, depth: (packed >> 16) as u8, pane: (packed >> 8) as u8, light: packed as u8 }
    }

    /// 눈금 → 색 배수. 위쪽 절반은 화면이 못 내는 색까지 가지 않게 덜 가파르다.
    pub(crate) fn strength(level: u8) -> f32 {
        let t = (f32::from(level) - 50.0) / 50.0;
        1.0 + if t < 0.0 { t } else { t * 0.7 }
    }

    /// 밝기 눈금 → -1..=1.
    pub(crate) fn shade(self) -> f32 { (f32::from(self.light) - 50.0) / 50.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_fresh_install_tints_the_window_and_a_broken_value_falls_back() {
        assert_eq!(DeviceTint::load(&json!({})), DeviceTint::default());
        assert_eq!(DeviceTint::load(&json!({"device_tint": "moon", "device_tint_depth": 900})), DeviceTint { depth: 100, ..Default::default() });
        assert_eq!(DeviceTint::unpacked(0), DeviceTint::default());
    }

    #[test]
    fn every_choice_survives_packing() {
        for (reach, ..) in Reach::CHOICES {
            let tint = DeviceTint { reach, depth: 0, pane: 100, light: 7 };
            assert_eq!(DeviceTint::unpacked(tint.packed()), tint);
        }
        assert_eq!([0, 50, 100].map(DeviceTint::strength), [0.0, 1.0, 1.7]);
    }
}
