use std::path::Path;

use kasa_cells::Shaper;
use kasa_gridview::renderer::Typography;
use serde_json::{json, Value};

use crate::onboarding::{self, FontChoice};

pub(crate) const LINE_HEIGHT: std::ops::RangeInclusive<i32> = 80..=180;
pub(crate) const LETTER_SPACING: std::ops::RangeInclusive<i32> = -2..=8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Styles {
    #[default]
    Both,
    Bold,
    Italic,
    Neither,
}

impl Styles {
    pub(crate) const OPTIONS: [(&'static str, Styles); 4] = [
        ("둘 다", Self::Both), ("굵게만", Self::Bold), ("기울임만", Self::Italic), ("안 함", Self::Neither),
    ];

    fn key(self) -> &'static str {
        match self {
            Self::Both => "both", Self::Bold => "bold", Self::Italic => "italic", Self::Neither => "none",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Preferences {
    pub(crate) line_height: i32,
    pub(crate) letter_spacing: i32,
    pub(crate) ligatures: bool,
    pub(crate) style: Option<String>,
    pub(crate) weight: Option<f32>,
    pub(crate) styles: Styles,
    pub(crate) fake_bold: bool,
    pub(crate) fake_italic: bool,
    pub(crate) bold_bright: bool,
    pub(crate) extended_palette: bool,
    pub(crate) force_palette: bool,
    pub(crate) fallbacks: Vec<String>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self::from_settings(&Value::Null)
    }
}

impl Preferences {
    pub(crate) fn from_settings(settings: &Value) -> Self {
        let number = |key: &str, default, bounds: &std::ops::RangeInclusive<i32>| {
            settings[key].as_i64().unwrap_or(default).clamp(i64::from(*bounds.start()), i64::from(*bounds.end())) as i32
        };
        let toggle = |key: &str, default| settings[key].as_bool().unwrap_or(default);
        let styles = Styles::OPTIONS.into_iter().map(|(_, style)| style)
            .find(|style| settings["font_render_styles"].as_str() == Some(style.key())).unwrap_or_default();
        let mut fallbacks = Vec::new();
        for name in settings["font_fallbacks"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if !name.trim().is_empty() && !fallbacks.iter().any(|other: &String| other == name) {
                fallbacks.push(name.to_string());
            }
        }
        Self {
            line_height: number("line_height", 100, &LINE_HEIGHT),
            letter_spacing: number("letter_spacing", 0, &LETTER_SPACING),
            ligatures: toggle("terminal_ligatures", false),
            style: settings["font_style"].as_str().map(str::to_owned),
            weight: settings["font_weight"].as_f64().map(|weight| weight as f32).filter(|weight| weight.is_finite()),
            styles,
            fake_bold: toggle("font_synthetic_bold", true),
            fake_italic: toggle("font_synthetic_italic", true),
            bold_bright: toggle("bold_bright_ansi", false),
            extended_palette: toggle("use_extended_theme_palette", false),
            force_palette: toggle("force_theme_palette_for_text", false),
            fallbacks,
        }
    }

    pub(crate) fn geometry(&self) -> Typography {
        Typography {
            line_height: self.line_height as f32 / 100.0,
            letter_spacing: self.letter_spacing as f32,
            bold: matches!(self.styles, Styles::Both | Styles::Bold),
            italic: matches!(self.styles, Styles::Both | Styles::Italic),
        }
    }

    pub(crate) fn selected_face<'a>(&self, faces: &'a [FontChoice]) -> Option<&'a FontChoice> {
        self.style.as_ref().and_then(|style| faces.iter().find(|face| &face.style == style))
            .or_else(|| faces.first())
    }

    pub(crate) fn weight_control(&self, faces: &[FontChoice]) -> Option<(f32, f32, f32)> {
        let (min, default, max) = self.selected_face(faces)?.weight_axis?;
        Some((min, self.weight.unwrap_or(default).clamp(min, max), max))
    }

    pub(crate) fn font_differs(&self, old: &Self) -> bool {
        self.style != old.style || self.weight != old.weight || self.fake_bold != old.fake_bold
            || self.fake_italic != old.fake_italic || self.fallbacks != old.fallbacks
    }

    pub(crate) fn shaper(
        &self, path: &str, index: u32, faces: &[FontChoice], bundled: &[&'static [u8]],
    ) -> anyhow::Result<Shaper> {
        let selected = self.selected_face(faces);
        let mut shaper = if let Some(face) = selected {
            Shaper::from_path(&face.path.to_string_lossy(), face.index).or_else(|_| Shaper::from_path(path, index))?
        } else {
            Shaper::from_path(path, index)?
        };
        if let Some((_, weight, _)) = self.weight_control(faces) {
            shaper.set_variation_weight(weight);
        }
        if let Some(face) = selected {
            let bold_weight = face.weight.max(400).saturating_add(300).min(900);
            let nearest = |slanted: bool, weight: u16, bold: bool| {
                faces.iter().filter(|f| f.slanted == slanted && (!bold || f.weight >= 600))
                    .min_by_key(|f| f.weight.abs_diff(weight))
            };
            if !face.slanted && face.weight_axis.is_none() {
                if let Some(bold) = nearest(false, bold_weight, true) {
                    shaper.set_bold_face_path(0, &bold.path.to_string_lossy(), bold.index);
                }
            }
            if face.slanted && face.weight_axis.is_none() {
                if let Some(bold_italic) = nearest(true, bold_weight, true) {
                    shaper.set_bold_face_path(0, &bold_italic.path.to_string_lossy(), bold_italic.index);
                }
            }
            if !face.slanted {
                if let Some(italic) = nearest(true, face.weight, false) {
                    shaper.set_italic_face_path(0, &italic.path.to_string_lossy(), italic.index);
                }
                if let Some(bold_italic) = nearest(true, bold_weight, true) {
                    shaper.set_bold_italic_face_path(0, &bold_italic.path.to_string_lossy(), bold_italic.index);
                }
            }
        }
        for name in &self.fallbacks {
            let Some(face) = onboarding::terminal_fallback_face(name) else { continue };
            if face.path == Path::new(path) && face.index == index {
                continue;
            }
            let bold = face.bold.map(|(path, index)| (path.to_string_lossy().into_owned(), index));
            shaper.add_fallback_with_bold(&face.path.to_string_lossy(), face.index, bold);
        }
        kasa_gridview::fonts::attach_fallback_chain(&mut shaper, bundled);
        shaper.set_synthetic_styles(self.fake_bold, self.fake_italic);
        Ok(shaper)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    LineHeight(i32),
    LetterSpacing(i32),
    Ligatures(bool),
    Face(String),
    Weight(i32),
    Styles(Styles),
    SyntheticBold(bool),
    SyntheticItalic(bool),
    BrightAnsi(bool),
    ExtendedPalette(bool),
    ForcePalette(bool),
    AddFallback(String),
    MoveFallback(String, isize),
    RemoveFallback(String),
}

impl Change {
    pub(crate) fn save(self) -> Result<Preferences, String> {
        let path = crate::socket::settings_file_path().ok_or_else(|| "설정 파일을 찾지 못했어요".to_string())?;
        kasa_device::account_sync::local::edit_json(&path, json!({}), |settings| {
            if !settings.is_object() {
                return Err("설정 파일은 JSON 객체여야 해요".to_string());
            }
            self.update(settings);
            Ok(Preferences::from_settings(settings))
        })
    }

    fn update(self, settings: &mut Value) {
        let (key, value) = match self {
            Self::LineHeight(value) => ("line_height", json!(value)),
            Self::LetterSpacing(value) => ("letter_spacing", json!(value)),
            Self::Ligatures(on) => ("terminal_ligatures", json!(on)),
            Self::Face(name) => {
                settings["font_weight"] = Value::Null;
                ("font_style", json!(name))
            }
            Self::Weight(weight) => ("font_weight", json!(weight)),
            Self::Styles(style) => ("font_render_styles", json!(style.key())),
            Self::SyntheticBold(on) => ("font_synthetic_bold", json!(on)),
            Self::SyntheticItalic(on) => ("font_synthetic_italic", json!(on)),
            Self::BrightAnsi(on) => ("bold_bright_ansi", json!(on)),
            Self::ExtendedPalette(on) => ("use_extended_theme_palette", json!(on)),
            Self::ForcePalette(on) => ("force_theme_palette_for_text", json!(on)),
            change => {
                let mut fonts = Preferences::from_settings(settings).fallbacks;
                match change {
                    Self::AddFallback(name) if !fonts.contains(&name) => fonts.push(name),
                    Self::RemoveFallback(name) => fonts.retain(|font| *font != name),
                    Self::MoveFallback(name, delta) => {
                        if let Some(from) = fonts.iter().position(|font| *font == name) {
                            let to = from.saturating_add_signed(delta).min(fonts.len() - 1);
                            fonts.swap(from, to);
                        }
                    }
                    _ => {}
                }
                ("font_fallbacks", json!(fonts))
            }
        };
        settings[key] = value;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ligatures_are_opt_in_and_preserve_character_spacing() {
        let mut settings = json!({"letter_spacing": 2});
        assert!(!Preferences::from_settings(&settings).ligatures);
        Change::Ligatures(true).update(&mut settings);
        let enabled = Preferences::from_settings(&settings);
        assert!(enabled.ligatures);
        assert_eq!(enabled.letter_spacing, 2);
        Change::Ligatures(false).update(&mut settings);
        assert!(!Preferences::from_settings(&settings).ligatures);
    }

    #[test]
    fn settings_keep_defaults_and_reorder_only_the_selected_family() {
        let mut settings = json!({"font_fallbacks": ["A", "B", "C"], "font_size": 16});
        let previous = Preferences::from_settings(&settings);
        assert_eq!(previous.geometry(), Typography::default());
        Change::MoveFallback("C".into(), -1).update(&mut settings);
        Change::RemoveFallback("B".into()).update(&mut settings);
        Change::LineHeight(125).update(&mut settings);
        Change::LetterSpacing(2).update(&mut settings);
        let prefs = Preferences::from_settings(&settings);
        assert_eq!(prefs.fallbacks, ["A", "C"]);
        assert_eq!((prefs.geometry().line_height, prefs.geometry().letter_spacing), (1.25, 2.0));
        assert_eq!(settings["font_size"], 16);
    }
}
