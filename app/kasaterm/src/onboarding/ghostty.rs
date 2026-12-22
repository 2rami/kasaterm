//! Ghostty 설정(색 테마·글꼴)을 온보딩 가져오기 꼴로 — 맥 Terminal·iTerm2 가져오기와 같은 `ImportSource` 를 낸다.
//!
//! Ghostty 와 같은 차례로 겹쳐 읽는다: `theme` 이 가리키는 테마 파일 → `$XDG_CONFIG_HOME/ghostty` →
//! `~/Library/Application Support/com.mitchellh.ghostty`. 뒤에 읽은 값이 이긴다. 사람이 아무것도 바꾸지 않은
//! 설정 파일에는 가져올 값이 없으므로 「바꾼 색·글꼴이 없어요」로 둔다 — Ghostty 의 내장 기본값을 여기 옮겨
//! 적지 않는다. `config-file` 로 끼운 파일은 따라가지 않는다. 원본 설정은 읽기만 한다.
//!
//! 읽는 규칙은 순수 함수라 어디서나 시험이 돈다. 파일 자리 찾기만 macOS 전용이다.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use super::ImportSource;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
struct Config {
    theme: Option<String>,
    font_family: Option<String>,
    font_size: Option<f32>,
    background: Option<String>,
    foreground: Option<String>,
    cursor: Option<String>,
    palette: [Option<String>; 256],
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: None, font_family: None, font_size: None, background: None,
            foreground: None, cursor: None, palette: std::array::from_fn(|_| None),
        }
    }
}

impl Config {
    fn has_look(&self) -> bool {
        self.font_family.is_some() || self.font_size.is_some() || self.background.is_some()
            || self.foreground.is_some() || self.cursor.is_some() || self.palette.iter().any(Option::is_some)
    }

    /// `other` 에 적힌 값만 덮는다 — 설정 파일이 테마 위에 앉는 차례.
    fn overlay(&mut self, other: Config) {
        let Config { theme, font_family, font_size, background, foreground, cursor, palette } = other;
        for (slot, value) in [
            (&mut self.theme, theme),
            (&mut self.font_family, font_family),
            (&mut self.background, background),
            (&mut self.foreground, foreground),
            (&mut self.cursor, cursor),
        ] {
            if value.is_some() {
                *slot = value;
            }
        }
        if font_size.is_some() {
            self.font_size = font_size;
        }
        for (slot, value) in self.palette.iter_mut().zip(palette) {
            if value.is_some() {
                *slot = value;
            }
        }
    }
}

fn hex_color(value: &str) -> Option<String> {
    let hex = value.trim().trim_start_matches('#');
    (hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit())).then(|| format!("#{}", hex.to_ascii_lowercase()))
}

fn unquote(value: &str) -> &str {
    let value = value.trim();
    value.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(value)
}

/// `key = value` 줄을 읽는다. 같은 키는 뒤가 이기되, `font-family` 는 처음 것이 주 글꼴이고 뒤는 폴백이다
/// (빈 값은 목록을 비운다). 색 이름(`black` 같은 X11 이름)은 읽지 않는다.
fn parse(text: &str) -> Config {
    let mut config = Config::default();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let value = unquote(value);
        match key.trim() {
            "theme" => config.theme = (!value.is_empty()).then(|| value.to_string()),
            "font-family" if value.is_empty() => config.font_family = None,
            "font-family" if config.font_family.is_none() => config.font_family = Some(value.to_string()),
            "font-size" => config.font_size = value.parse::<f32>().ok().filter(|s| (4.0..=96.0).contains(s)),
            "background" => config.background = hex_color(value),
            "foreground" => config.foreground = hex_color(value),
            "cursor-color" => config.cursor = hex_color(value),
            "palette" => {
                let Some((index, color)) = value.split_once('=') else { continue };
                if let (Ok(index), Some(color)) = (index.trim().parse::<usize>(), hex_color(color)) {
                    if let Some(slot) = config.palette.get_mut(index) {
                        *slot = Some(color);
                    }
                }
            }
            _ => {}
        }
    }
    config
}

/// 테마 파일 하나의 색. 바탕·글자·기본 16색이 다 있어야 한다.
pub(super) fn theme_colors(text: &str) -> Option<crate::theme_import::Colors> {
    let Config { background, foreground, palette, .. } = parse(text);
    let mut palette = palette.into_iter();
    let ansi: Vec<String> = palette.by_ref().take(16).collect::<Option<_>>()?;
    let mut extended: Vec<Option<String>> = palette.collect();
    extended.truncate(extended.iter().rposition(Option::is_some).map_or(0, |index| index + 1));
    Some(crate::theme_import::Colors { background: background?, foreground: foreground?, ansi: ansi.try_into().ok()?, extended })
}

/// `light:이름,dark:이름` 짝이면 지금 OS 모드에 맞는 쪽을 고른다.
fn theme_name(value: &str, light: bool) -> String {
    let want = if light { "light:" } else { "dark:" };
    let mut other = None;
    for part in value.split(',').map(str::trim) {
        if let Some(name) = part.strip_prefix(want) {
            return name.trim().to_string();
        }
        other = other.or_else(|| part.split_once(':').map(|(_, name)| name.trim()));
    }
    other.unwrap_or(value.trim()).to_string()
}

fn theme_file(name: &str, config_dirs: &[PathBuf], bundled: &Path) -> Option<PathBuf> {
    let direct = Path::new(name);
    if direct.is_absolute() {
        return direct.is_file().then(|| direct.to_path_buf());
    }
    if name.contains(['/', '\\']) || name.starts_with('.') {
        return None;
    }
    config_dirs.iter().map(|dir| dir.join("themes").join(name))
        .chain(std::iter::once(bundled.join(name)))
        .find(|path| path.is_file())
}

/// 설정 폴더들(앞이 먼저 읽힌다)과 앱에 실린 테마 폴더로 한 벌을 만든다.
fn read(config_dirs: &[PathBuf], bundled_themes: &Path, light: bool) -> (Config, bool) {
    let mut found = false;
    let mut config = Config::default();
    for dir in config_dirs {
        for name in ["config", "config.ghostty"] {
            if let Ok(text) = std::fs::read_to_string(dir.join(name)) {
                found = true;
                config.overlay(parse(&text));
            }
        }
    }
    let Some(theme) = config.theme.as_deref().map(|value| theme_name(value, light)) else { return (config, found) };
    let mut merged = theme_file(&theme, config_dirs, bundled_themes)
        .and_then(|path| std::fs::read_to_string(path).ok())
        .map(|text| parse(&text))
        .unwrap_or_default();
    merged.overlay(config);
    merged.theme = Some(theme);
    (merged, found)
}

fn source(config: Config, found: bool, app_available: bool) -> ImportSource {
    if !found {
        return ImportSource::unavailable("ghostty", "Ghostty", app_available, "저장된 Ghostty 설정이 없어요");
    }
    let has_look = config.has_look();
    let theme = config.theme.clone();
    let ansi16: Vec<String> = config.palette[..16].iter().flatten().cloned().collect();
    let mut ansi_extended = config.palette[16..].to_vec();
    ansi_extended.truncate(ansi_extended.iter().rposition(Option::is_some).map_or(0, |index| index + 1));
    let font_path = config.font_family.as_deref().and_then(super::resolve_font_family)
        .map(|f| f.path.to_string_lossy().into_owned());
    ImportSource {
        id: "ghostty".to_string(),
        label: "Ghostty".to_string(),
        available: true,
        detected: false,
        profile: Some(theme.clone().unwrap_or_else(|| "설정 파일".to_string())),
        font_family: config.font_family,
        font_path,
        font_size: config.font_size,
        theme_label: Some(theme.unwrap_or_else(|| "Ghostty".to_string())),
        background: config.background,
        foreground: config.foreground,
        cursor: config.cursor,
        ansi16: if ansi16.len() == 16 { ansi16 } else { Vec::new() },
        ansi_extended,
        support: String::new(),
        reason: (!has_look).then(|| "설정 파일에 바꾼 색·글꼴이 없어요".to_string()),
    }
    .finish_support()
}

#[cfg(target_os = "macos")]
pub(super) fn ghostty_source() -> ImportSource {
    let Some(home) = kasa_socket::home_dir() else {
        return ImportSource::unavailable("ghostty", "Ghostty", false, "홈 폴더를 찾지 못했어요");
    };
    let xdg = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".config"));
    let dirs = [xdg.join("ghostty"), home.join("Library/Application Support/com.mitchellh.ghostty")];
    let app = Path::new("/Applications/Ghostty.app");
    let light = crate::theme::system_is_light().unwrap_or(false);
    let (config, found) = read(&dirs, &app.join("Contents/Resources/ghostty/themes"), light);
    source(config, found, app.exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_first_font_family_and_the_last_of_everything_else() {
        let config = parse(
            "# comment\nfont-family = \"JetBrains Mono\"\nfont-family = D2Coding\nfont-size = 14\n\
             background = 1e1e2e\nbackground = #282A36\ncursor-color = black\npalette = 3=#f1fa8c\npalette = 99=#ffffff\n",
        );
        assert_eq!(config.font_family.as_deref(), Some("JetBrains Mono"));
        assert_eq!(config.font_size, Some(14.0));
        assert_eq!(config.background.as_deref(), Some("#282a36"));
        assert_eq!(config.cursor, None, "X11 색 이름은 읽지 않는다");
        assert_eq!(config.palette[3].as_deref(), Some("#f1fa8c"));
        let imported = source(config, true, true);
        assert_eq!(imported.ansi_extended[99 - 16].as_deref(), Some("#ffffff"));
        assert_eq!(imported.ansi_extended[0], None);
        let reset = parse("font-family = A\nfont-family =\nfont-family = B\n");
        assert_eq!(reset.font_family.as_deref(), Some("B"));
    }

    #[test]
    fn picks_the_theme_half_for_the_current_mode() {
        assert_eq!(theme_name("light:Paper,dark:Ink", true), "Paper");
        assert_eq!(theme_name("dark:Ink,light:Paper", false), "Ink");
        assert_eq!(theme_name("Dracula", true), "Dracula");
    }

    #[test]
    fn the_config_file_wins_over_its_theme() {
        let root = std::env::temp_dir().join(format!("kasaterm-ghostty-{}", std::process::id()));
        let config_dir = root.join("ghostty");
        let bundled = root.join("bundled");
        std::fs::create_dir_all(&config_dir).unwrap();
        std::fs::create_dir_all(&bundled).unwrap();
        let palette: String = (0..16).map(|i| format!("palette = {i}=#0000{i:02x}\n")).collect();
        std::fs::write(bundled.join("Night"), format!("{palette}background = #101010\nforeground = #eeeeee\ncursor-color = #ff0000\n")).unwrap();
        std::fs::write(config_dir.join("config"), "theme = Night\nforeground = #ffffff\nfont-size = 15\n").unwrap();
        let (config, found) = read(&[config_dir.clone()], &bundled, false);
        let imported = source(config, found, true);
        assert_eq!(imported.background.as_deref(), Some("#101010"));
        assert_eq!(imported.foreground.as_deref(), Some("#ffffff"));
        assert_eq!(imported.ansi16.len(), 16);
        assert_eq!(imported.theme_label.as_deref(), Some("Night"));
        assert!(imported.detected);

        std::fs::write(config_dir.join("config"), "# 아무것도 안 바꾼 기본 파일\n").unwrap();
        let (config, found) = read(&[config_dir], &bundled, false);
        let untouched = source(config, found, true);
        assert!(!untouched.detected);
        assert_eq!(untouched.reason.as_deref(), Some("설정 파일에 바꾼 색·글꼴이 없어요"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
