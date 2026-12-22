//! 다른 터미널의 색 파일 하나를 새 테마로 — Ghostty 테마 파일과 iTerm 색 파일(`.itermcolors`).
//! 온보딩의 가져오기(`onboarding`)는 그 터미널이 지금 쓰는 설정을 읽고, 여기는 사람이 고른 파일을 읽는다.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// 색 파일은 수십 KB 를 넘지 않는다. 잘못 고른 큰 파일을 읽지 않는다.
const MAX_BYTES: u64 = 1 << 20;

/// 배경·글자·ANSI 16 이 다 있어야 테마가 된다. 17번째부터는 있는 것만.
#[derive(Debug, PartialEq)]
pub(crate) struct Colors {
    pub background: String,
    pub foreground: String,
    pub ansi: [String; 16],
    pub extended: Vec<Option<String>>,
}

fn parse(text: &str) -> Option<Colors> {
    if text.contains("<plist") { parse_iterm(text) } else { crate::onboarding::ghostty_theme(text) }
}

/// `<key>Ansi 0 Color</key><dict>…<key>Red Component</key><real>0.1</real>…</dict>` 의 늘어놓음이라 XML 읽개를 들이지 않는다.
fn parse_iterm(text: &str) -> Option<Colors> {
    let color = |name: &str| -> Option<String> {
        let dict = text.split_once(&format!("<key>{name} Color</key>"))?.1.split_once("<dict>")?.1.split_once("</dict>")?.0;
        let part = |channel: &str| -> Option<u8> {
            let after = dict.split_once(&format!("<key>{channel} Component</key>"))?.1;
            let value = after.split_once('>')?.1.split_once('<')?.0.trim().parse::<f32>().ok()?;
            Some((value.clamp(0.0, 1.0) * 255.0).round() as u8)
        };
        Some(crate::theme::hex_str([part("Red")?, part("Green")?, part("Blue")?]))
    };
    let ansi: Vec<String> = (0..16).map(|i| color(&format!("Ansi {i}"))).collect::<Option<_>>()?;
    Some(Colors { background: color("Background")?, foreground: color("Foreground")?, ansi: ansi.try_into().ok()?, extended: Vec::new() })
}

type Picked = Result<Option<(String, Colors)>, String>;
static PICKING: AtomicBool = AtomicBool::new(false);
static PICKED: Mutex<Option<Picked>> = Mutex::new(None);

fn read(path: &std::path::Path) -> Picked {
    let small = std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= MAX_BYTES);
    let text = small.then(|| std::fs::read_to_string(path).ok()).flatten().ok_or("고른 파일을 읽지 못했어요")?;
    let colors = parse(&text).ok_or("배경·글자·기본 16색이 다 있는 테마 파일이 아니에요")?;
    let label = path.file_stem().map_or_else(|| "가져온 테마".into(), |name| name.to_string_lossy().into_owned());
    Ok(Some((label, colors)))
}

fn pick() -> Picked {
    const PROMPT: &str = "Ghostty 테마 또는 iTerm 색 파일 선택";
    #[cfg(windows)]
    let path = crate::win_dialog::pick_file(PROMPT, &[("iTerm", "*.itermcolors"), ("*", "*.*")], None)
        .map_err(|_| "파일 선택 창을 열지 못했어요")?;
    #[cfg(not(windows))]
    let path = {
        #[cfg(target_os = "macos")]
        let output = crate::proc::command("osascript")
            .args(["-e", &format!("try\nPOSIX path of (choose file with prompt \"{PROMPT}\")\non error number -128\nreturn \"\"\nend try")])
            .output();
        #[cfg(not(target_os = "macos"))]
        let output = crate::proc::command("zenity").args(["--file-selection", &format!("--title={PROMPT}")]).output();
        let output = output.map_err(|_| "파일 선택 창을 열지 못했어요")?;
        let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
        (!path.is_empty()).then(|| std::path::PathBuf::from(path))
    };
    path.map_or(Ok(None), |path| read(&path))
}

/// 파일 고르기는 답이 올 때까지 기다리므로 GUI 밖에서 연다. 결과는 `poll_theme_import` 가 받는다.
pub(crate) fn begin() -> Result<(), String> {
    if PICKING.swap(true, Ordering::SeqCst) {
        return Err("열려 있는 파일 선택 창에서 골라 주세요".into());
    }
    std::thread::spawn(|| {
        let picked = pick();
        if let Ok(mut slot) = PICKED.lock() { *slot = Some(picked); }
    });
    Ok(())
}

impl crate::App {
    pub(crate) fn poll_theme_import(&mut self) {
        let Some(picked) = PICKED.lock().ok().and_then(|mut slot| slot.take()) else { return };
        PICKING.store(false, Ordering::SeqCst);
        match picked {
            Ok(Some((label, colors))) => {
                let key = crate::settings::add_imported_theme(&label, &colors);
                let light = crate::theme::palette_of(&crate::socket::read_settings(), &key).is_some_and(|p| p.is_light());
                self.settings_apply(crate::SettingsAction::PickTheme(light, key));
                self.settings_scene.refresh_palette_cache();
                self.set_toast(format!("「{label}」 테마를 가져왔어요"));
            }
            Ok(None) => {}
            Err(error) => self.set_toast(error),
        }
        self.chrome_dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn iterm(names: &[String]) -> String {
        let dicts: String = names.iter().enumerate().map(|(i, name)| format!(
            "<key>{name} Color</key>\n<dict><key>Alpha Component</key><real>1</real><key>Blue Component</key>\n<real>{}</real>\
             <key>Green Component</key><real>0.5</real><key>Red Component</key><integer>1</integer></dict>\n", i as f32 / 20.0)).collect();
        format!("<?xml version=\"1.0\"?><plist version=\"1.0\"><dict>{dicts}</dict></plist>")
    }

    #[test]
    fn an_iterm_file_needs_background_foreground_and_all_sixteen_colors() {
        let mut names: Vec<String> = (0..16).map(|i| format!("Ansi {i}")).collect();
        names.extend(["Background".into(), "Foreground".into()]);
        let colors = parse(&iterm(&names)).expect("complete file");
        assert_eq!(colors.ansi[0], "#ff8000");
        assert_eq!(colors.ansi[10], "#ff8080", "Ansi 1 과 Ansi 10 을 헷갈리지 않는다");
        assert_eq!(colors.background, "#ff80cc");
        names.remove(3);
        assert_eq!(parse(&iterm(&names)), None);
    }

    #[test]
    fn a_ghostty_theme_file_reads_as_colors_and_a_plain_config_does_not() {
        let mut text = String::from("background = #101820\nforeground = e0e6ee\ncursor-color = #fff000\n");
        for i in 0..16 { text += &format!("palette = {i}=#0000{i:02x}\n"); }
        text += "palette = 20=#abcdef\n";
        let colors = parse(&text).expect("theme");
        assert_eq!((colors.background.as_str(), colors.ansi[15].as_str()), ("#101820", "#00000f"));
        assert_eq!(colors.extended[4].as_deref(), Some("#abcdef"));
        assert_eq!(parse("font-size = 14\nbackground = #101820\n"), None);
    }
}
