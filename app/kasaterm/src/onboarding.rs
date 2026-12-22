//! First-install onboarding state and host-terminal import.
//!
//! This module never owns credentials. Authentication is reported by the
//! provider CLIs / their existing stores in `settings.rs`; only the chosen
//! provider name (`claude` or `codex`) is persisted here.

use base64::Engine as _;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

mod ghostty;
mod windows_terminal;

pub(crate) const VERSION: u64 = 1;

static BOOT_PREPARED: AtomicBool = AtomicBool::new(false);
static SHOW: AtomicBool = AtomicBool::new(false);
static OPENED: AtomicBool = AtomicBool::new(false);
static FONT_RESTART_REQUIRED: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BootPlan {
    show: bool,
    mark_existing: bool,
}

fn boot_plan(settings_existed: bool, stored_version: u64, force: Option<&str>, isolated_settings: bool) -> BootPlan {
    let mark_existing = settings_existed && stored_version < VERSION;
    let show = match force {
        Some("show") => true,
        Some("hide") => false,
        _ if isolated_settings => false,
        _ => !settings_existed && stored_version < VERSION,
    };
    BootPlan { show, mark_existing }
}

/// Snapshot first-install state before shim installation creates config files.
pub(crate) fn prepare_boot() {
    let Some(path) = crate::socket::settings_file_path() else {
        BOOT_PREPARED.store(true, Ordering::Relaxed);
        SHOW.store(false, Ordering::Relaxed);
        return;
    };
    let existed = path.is_file();
    let settings = crate::socket::read_settings();
    let stored = settings.get("onboarding_version").and_then(|v| v.as_u64()).unwrap_or(0);
    let force = std::env::var("KASATERM_FORCE_ONBOARDING").ok();
    // KASATERM_SETTINGS_FILE is the documented scratch-settings seam used by
    // the screenshot/test rigs. A missing scratch file must not make every
    // unrelated verification launch an onboarding window; force=show is the
    // explicit onboarding rig.
    let isolated = std::env::var_os("KASATERM_SETTINGS_FILE").is_some() && force.is_none();
    let plan = boot_plan(existed, stored, force.as_deref(), isolated);
    if !existed {
        if let Err(error) = crate::agent_preferences::initialize_fresh_defaults() {
            eprintln!("[onboarding] could not save agent defaults: {error}");
        }
    }
    if plan.mark_existing {
        let _ = crate::socket::write_settings_patch_atomic(&[("onboarding_version", serde_json::json!(VERSION))]);
    }
    SHOW.store(plan.show, Ordering::Relaxed);
    OPENED.store(false, Ordering::Relaxed);
    BOOT_PREPARED.store(true, Ordering::Relaxed);
}

pub(crate) fn launch_pending() -> bool {
    BOOT_PREPARED.load(Ordering::Relaxed) && SHOW.load(Ordering::Relaxed) && !OPENED.load(Ordering::Relaxed)
}

pub(crate) fn mark_opened() {
    OPENED.store(true, Ordering::Relaxed);
}

pub(crate) fn completed() -> bool {
    if BOOT_PREPARED.load(Ordering::Relaxed) {
        return !SHOW.load(Ordering::Relaxed);
    }
    match std::env::var("KASATERM_FORCE_ONBOARDING").as_deref() {
        Ok("show") => false,
        Ok("hide") => true,
        _ => crate::socket::read_settings().get("onboarding_version").and_then(|v| v.as_u64()).is_some_and(|v| v >= VERSION),
    }
}

pub(crate) fn complete(preferred_agent: Option<&str>) -> Result<(), String> {
    let mut patch = vec![("onboarding_version", serde_json::json!(VERSION))];
    if let Some(agent) = preferred_agent {
        if !matches!(agent, "claude" | "codex") {
            return Err("모르는 에이전트예요".to_string());
        }
        patch.push(("preferred_agent", serde_json::json!(agent)));
    }
    crate::socket::write_settings_patch_atomic(&patch).map_err(|e| e.to_string())?;
    SHOW.store(false, Ordering::Relaxed);
    Ok(())
}

pub(crate) fn skip() -> Result<(), String> {
    complete(None)
}

pub(crate) fn font_restart_required() -> bool {
    FONT_RESTART_REQUIRED.load(Ordering::Relaxed)
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub(crate) struct ImportSource {
    pub id: String,
    pub label: String,
    pub available: bool,
    pub detected: bool,
    pub profile: Option<String>,
    pub font_family: Option<String>,
    pub font_path: Option<String>,
    pub font_size: Option<f32>,
    pub theme_label: Option<String>,
    pub background: Option<String>,
    pub foreground: Option<String>,
    pub cursor: Option<String>,
    pub ansi16: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ansi_extended: Vec<Option<String>>,
    /// `full` · `partial` · `unsupported` · `unavailable`.
    pub support: String,
    pub reason: Option<String>,
}

impl ImportSource {
    fn unavailable(id: &str, label: &str, available: bool, reason: &str) -> Self {
        Self {
            id: id.to_string(),
            label: label.to_string(),
            available,
            detected: false,
            profile: None,
            font_family: None,
            font_path: None,
            font_size: None,
            theme_label: None,
            background: None,
            foreground: None,
            cursor: None,
            ansi16: Vec::new(),
            ansi_extended: Vec::new(),
            support: if available { "unsupported" } else { "unavailable" }.to_string(),
            reason: Some(reason.to_string()),
        }
    }

    fn finish_support(mut self) -> Self {
        let colors = self.background.is_some() && self.foreground.is_some() && self.cursor.is_some() && self.ansi16.len() == 16;
        let font = self.font_family.is_some() && self.font_size.is_some();
        self.detected = colors || font;
        self.support = if colors && font {
            "full"
        } else if self.detected {
            "partial"
        } else {
            "unsupported"
        }
        .to_string();
        if self.support == "partial" && self.reason.is_none() {
            self.reason = Some("이 프로필에서 읽을 수 있는 항목만 가져와요".to_string());
        }
        if self.support == "unsupported" && self.reason.is_none() {
            self.reason = Some("기본 프로필의 색상과 폰트를 읽지 못했어요".to_string());
        }
        self
    }
}

#[derive(Debug, Clone)]
pub(crate) struct FontChoice {
    pub(crate) family: String,
    pub(crate) path: PathBuf,
    pub(crate) index: u32,
    pub(crate) style: String,
    pub(crate) weight: u16,
    pub(crate) slanted: bool,
    pub(crate) weight_axis: Option<(f32, f32, f32)>,
    /// 보통 굵기·바로 선 꼴 파일. 한 가족의 굵기·기울임 파일 가운데 이것을 대표로 고른다.
    upright: bool,
}

fn font_extension(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc"))
}

fn safe_font_path(path: &Path) -> Option<PathBuf> {
    let path = path.canonicalize().ok()?;
    let meta = std::fs::metadata(&path).ok()?;
    (meta.is_file() && meta.len() > 0 && meta.len() <= 128 * 1024 * 1024 && font_extension(&path)).then_some(path)
}

fn font_label(path: &Path) -> String {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Font");
    for suffix in ["-Regular", " Regular", "_Regular", "-Roman", " Roman", "-Book"] {
        if let Some(s) = stem.strip_suffix(suffix) {
            return s.to_string();
        }
    }
    stem.to_string()
}

fn font_key(s: &str) -> String {
    let mut key: String = s.chars().filter(|c| c.is_ascii_alphanumeric()).flat_map(char::to_lowercase).collect();
    for (from, to) in [("nerdfontmono", "nfm"), ("nerdfont", "nf"), ("regular", "")] {
        key = key.replace(from, to);
    }
    key
}

fn likely_terminal_font(path: &Path) -> bool {
    let k = font_key(path.file_stem().and_then(|s| s.to_str()).unwrap_or_default());
    // Windows 는 파일 이름이 줄임말이다 — Courier New 는 `cour*.ttf`, Lucida Console 은 `lucon.ttf`.
    ["mono", "code", "menlo", "consol", "cour", "lucon", "terminal", "d2coding", "cascadia", "hack", "fira", "iosevka", "sourcecode", "victor"].iter().any(|needle| k.contains(needle))
}

#[derive(Debug)]
struct FontFace {
    family: String,
    upright: bool,
    /// 고정폭 표시(`post.isFixedPitch`). 파일 이름으로만 고르면 `ArialUnicode` 가 「code」로 끼었다.
    monospace: bool,
    style: String,
    weight: u16,
    slanted: bool,
    weight_axis: Option<(f32, f32, f32)>,
}

/// 고정폭 표시를 안 해 둔 고정폭 글꼴(가변 글꼴·옛 Courier)도 있어 좁은 글자와 넓은 글자의 폭을 직접 잰다.
fn even_advances(font: &swash::FontRef) -> bool {
    let (charmap, glyphs) = (font.charmap(), font.glyph_metrics(&[]));
    let widths: Vec<f32> = ['i', 'm', 'W', '0']
        .into_iter()
        .map(|ch| charmap.map(ch))
        .filter(|&glyph| glyph != 0)
        .map(|glyph| glyphs.advance_width(glyph))
        .collect();
    widths.len() == 4 && widths.windows(2).all(|pair| (pair[0] - pair[1]).abs() < 0.5)
}

/// 글꼴 파일 안 이름표의 가족 이름과 꼴. 파일 이름(`consolab`·`AzeretMono-Italic-VariableFont_wght`)은
/// 사람이 고를 이름이 아니고, 그것으로 고르면 굵기·기울임 파일마다 칩이 따로 생겼다.
fn font_face(font: swash::FontRef<'_>) -> Option<FontFace> {
    let strings = font.localized_strings();
    let family = [swash::StringId::TypographicFamily, swash::StringId::Family]
        .into_iter()
        .find_map(|id| strings.find_by_id(id, Some("en")).or_else(|| strings.find_by_id(id, None)))
        .map(|name| name.to_string().trim().to_string())
        .filter(|name| !name.is_empty())?;
    let attributes = font.attributes();
    let slanted = attributes.style() != swash::Style::Normal;
    let weight = attributes.weight().0;
    let style = [swash::StringId::TypographicSubFamily, swash::StringId::SubFamily]
        .into_iter()
        .find_map(|id| strings.find_by_id(id, Some("en")).or_else(|| strings.find_by_id(id, None)))
        .map(|name| name.to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| attributes.weight().to_string());
    let weight_axis = font.variations().find_by_tag(swash::tag_from_bytes(b"wght"))
        .map(|axis| (axis.min_value(), axis.default_value(), axis.max_value()));
    Some(FontFace {
        family, style, weight, slanted, weight_axis,
        upright: !slanted && weight == 400,
        monospace: font.metrics(&[]).is_monospace || even_advances(&font),
    })
}

fn font_file_faces(path: &Path, monospace_only: bool) -> Vec<FontChoice> {
    let Some(path) = safe_font_path(path) else { return Vec::new() };
    let Ok(data) = std::fs::read(&path) else { return Vec::new() };
    let Some(fonts) = swash::FontDataRef::new(&data) else { return Vec::new() };
    fonts.fonts().enumerate().filter_map(|(index, font)| {
        let face = font_face(font)?;
        if (monospace_only && !face.monospace) || face.family.starts_with('.') {
            return None;
        }
        Some(FontChoice {
            family: face.family, style: face.style, path: path.clone(), index: index as u32,
            upright: face.upright, weight: face.weight, slanted: face.slanted, weight_axis: face.weight_axis,
        })
    }).collect()
}

pub(crate) fn terminal_font_faces(path: &Path, index: u32) -> Vec<FontChoice> {
    let canonical = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let mut from_file = Vec::new();
    let base = font_catalog().iter().find(|f| f.path == canonical && f.index == index).or_else(|| {
        from_file = font_file_faces(&canonical, false);
        from_file.iter().find(|f| f.index == index)
    });
    let Some(base) = base else { return Vec::new() };
    let key = font_key(&base.family);
    let mut faces = vec![base.clone()];
    for face in from_file.iter().chain(font_catalog()) {
        if font_key(&face.family) == key && !faces.iter().any(|old| old.style == face.style) {
            faces.push(face.clone());
        }
    }
    faces[1..].sort_by_key(|face| (face.slanted, face.weight));
    faces
}

pub(crate) fn terminal_fallback_fonts() -> Vec<String> {
    let mut names = font_families();
    names.extend(ui_font_families());
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup_by(|a, b| font_key(a) == font_key(b));
    names
}

pub(crate) fn terminal_fallback_face(value: &str) -> Option<UiFontChoice> {
    font_catalog().iter().find(|f| font_key(&f.family) == font_key(value)).map(|f| {
        let bold = terminal_font_faces(&f.path, f.index).into_iter()
            .find(|face| !face.slanted && face.weight == 700)
            .map(|face| (face.path, face.index));
        UiFontChoice { family: f.family.clone(), path: f.path.clone(), index: f.index, bold }
    }).or_else(|| resolve_ui_font(value))
}

fn collect_fonts(dir: &Path, depth: usize, out: &mut Vec<FontChoice>) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            collect_fonts(&path, depth - 1, out);
        } else if kind.is_file() && font_extension(&path) && likely_terminal_font(&path) {
            out.extend(font_file_faces(&path, true));
        }
    }
}

fn build_font_catalog() -> Vec<FontChoice> {
    let mut out = Vec::new();
    for dir in font_dirs() {
        collect_fonts(&dir, 4, &mut out);
    }
    out.sort_by_key(|f| (font_key(&f.family), !f.upright, f.slanted, f.weight.abs_diff(400)));
    out
}

fn font_catalog() -> &'static [FontChoice] {
    static CATALOG: std::sync::OnceLock<Vec<FontChoice>> = std::sync::OnceLock::new();
    CATALOG.get_or_init(build_font_catalog)
}

fn resolve_font_family(family: &str) -> Option<FontChoice> {
    let wanted = font_key(family);
    let fonts = font_catalog();
    fonts.iter().find(|f| font_key(&f.family) == wanted).cloned().or_else(|| {
        fonts
            .iter()
            .find(|f| {
                let have = font_key(&f.family);
                have.starts_with(&wanted) || wanted.starts_with(&have)
            })
            .cloned()
    })
}

// ── UI font catalog ──────────────────────────────────────────────────────
// 크롬 글꼴 후보. 터미널 카탈로그와 같은 폴더를 훑되 기준이 반대다 — 고정폭이
// 아니라 본문용 산세리프를 고른다. 이름표 목록으로 거른다: 설치 폴더에는
// 기호·장식·세리프가 수백 개 있어 전부 보여 주면 고를 수가 없다.
#[derive(Clone, Debug)]
pub(crate) struct UiFontChoice {
    pub family: String,
    pub path: PathBuf,
    pub index: u32,
    /// 같은 가족의 굵은 얼굴(파일, TTC 번호). 없으면 gpu 가 합성한다.
    pub bold: Option<(PathBuf, u32)>,
}

const UI_FONT_NEEDLES: &[&str] = &[
    "pretendard", "notosans", "applesdgothic", "applegothic", "nanumgothic", "nanumsquare",
    "nanumbarun", "spoqa", "ibmplexsans", "helvetica", "sfns", "sfpro", "avenir",
    "gmarket", "wanted", "freesentation", "galmuri", "malgun", "segoeui", "roboto",
    "opensans", "sourcesans", "sourcehansans", "lato", "dejavusans", "ubuntu", "cantarell",
];

/// 이름 앞에서만 맞춰야 하는 짧은 키. "inter" 를 어디서나 찾으면 SignPainter 가,
/// "suit" 는 다른 이름 속 글자에 걸린다.
const UI_FONT_PREFIXES: &[&str] = &["inter", "suit"];

/// 굵기·기울임을 파일 이름에 단 변형들. 카탈로그에는 정체(Regular)만 올린다.
const UI_FONT_VARIANT_TAGS: &[&str] = &[
    "bold", "italic", "oblique", "light", "thin", "medium", "black", "heavy", "extra",
    "semi", "demi", "ultra", "condensed", "narrow", "display", "text", "mono", "variable",
];

fn ui_font_stem(path: &Path) -> String {
    path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_string()
}

fn likely_ui_font(path: &Path) -> bool {
    let k = font_key(&ui_font_stem(path));
    if !UI_FONT_NEEDLES.iter().any(|needle| k.contains(needle))
        && !UI_FONT_PREFIXES.iter().any(|p| k.starts_with(p))
    {
        return false;
    }
    // "SFNSMono"·"NotoSansMono" 같은 고정폭과 "Inter-Bold" 같은 변형은 뺀다.
    // 단 TTC 는 한 파일에 전 굵기가 들어 있어 이름에 태그가 없다.
    if UI_FONT_VARIANT_TAGS.iter().any(|tag| k.contains(tag)) {
        return false;
    }
    // Noto Sans 는 문자 체계마다 파일이 따로다(Adlam·Armenian·… 수십 개). 본문에
    // 쓸 만한 것은 무표기(라틴)와 CJK 갈래뿐이다.
    if let Some(rest) = k.strip_prefix("notosans") {
        return matches!(rest, "" | "kr" | "cjk" | "cjkkr" | "cjkjp" | "cjksc" | "cjktc" | "jp" | "sc" | "tc");
    }
    true
}

/// 설치 파일 이름을 사람이 아는 이름으로. 시스템 파일은 이름이 뭉개져 있다.
fn ui_font_label(path: &Path) -> String {
    let stem = ui_font_stem(path);
    match stem.as_str() {
        "AppleSDGothicNeo" => "Apple SD Gothic Neo".to_string(),
        "AppleGothic" => "Apple Gothic".to_string(),
        "SFNS" => "SF Pro".to_string(),
        "SFNSRounded" => "SF Pro Rounded".to_string(),
        "HelveticaNeue" => "Helvetica Neue".to_string(),
        "malgun" => "맑은 고딕".to_string(),
        "segoeui" => "Segoe UI".to_string(),
        _ => font_label(path),
    }
}

/// 같은 폴더에서 굵은 얼굴을 찾는다. 파일 관례(`-Regular`→`-Bold`, `<이름>Bold`,
/// `<이름>bd`)를 먼저, TTC 는 알려진 번호표로.
fn ui_font_bold(path: &Path) -> Option<(PathBuf, u32)> {
    let stem = ui_font_stem(path);
    if stem == "AppleSDGothicNeo" {
        return Some((path.to_path_buf(), 6));
    }
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("ttf");
    let dir = path.parent()?;
    let mut names: Vec<String> = Vec::new();
    for suffix in ["-Regular", " Regular", "_Regular", "-Roman"] {
        if let Some(head) = stem.strip_suffix(suffix) {
            let sep = &suffix[..1];
            names.push(format!("{head}{sep}Bold"));
        }
    }
    names.push(format!("{stem}-Bold"));
    names.push(format!("{stem} Bold"));
    names.push(format!("{stem}Bold"));
    names.push(format!("{stem}bd"));
    names.push(format!("{stem}b"));
    names
        .into_iter()
        .map(|n| dir.join(format!("{n}.{ext}")))
        .find(|p| p.is_file())
        .map(|p| (p, 0))
}

fn collect_ui_fonts(dir: &Path, depth: usize, out: &mut Vec<UiFontChoice>) {
    if depth == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            collect_ui_fonts(&path, depth - 1, out);
        } else if kind.is_file() && font_extension(&path) && likely_ui_font(&path) {
            out.push(UiFontChoice { family: ui_font_label(&path), bold: ui_font_bold(&path), path, index: 0 });
        }
    }
}

fn build_ui_font_catalog() -> Vec<UiFontChoice> {
    let mut out = Vec::new();
    for dir in font_dirs() {
        collect_ui_fonts(&dir, 3, &mut out);
    }
    out.retain(|f| safe_font_path(&f.path).is_some());
    out.sort_by(|a, b| a.family.to_lowercase().cmp(&b.family.to_lowercase()));
    out.dedup_by(|a, b| font_key(&a.family) == font_key(&b.family));
    out
}

/// 터미널·UI 두 카탈로그가 훑는 폴더. 한 곳에 두어 둘이 어긋나지 않게.
fn font_dirs() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = kasa_socket::home_dir() {
            out.push(home.join("Library/Fonts"));
        }
        for root in ["/Library/Fonts", "/System/Library/Fonts", "/System/Library/Fonts/Supplemental"] {
            out.push(PathBuf::from(root));
        }
    }
    #[cfg(windows)]
    {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            out.push(PathBuf::from(local).join("Microsoft/Windows/Fonts"));
        }
        out.push(PathBuf::from(r"C:\Windows\Fonts"));
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        if let Some(home) = crate::kasa_socket::home_dir() {
            out.push(home.join(".local/share/fonts"));
        }
        out.push(PathBuf::from("/usr/share/fonts"));
    }
    out
}

fn ui_font_catalog() -> &'static [UiFontChoice] {
    static CATALOG: std::sync::OnceLock<Vec<UiFontChoice>> = std::sync::OnceLock::new();
    CATALOG.get_or_init(build_ui_font_catalog)
}

pub(crate) fn ui_font_families() -> Vec<String> {
    ui_font_catalog().iter().map(|f| f.family.clone()).collect()
}

/// 설정값(이름 또는 파일 경로)을 실을 파일로. 이름은 키가 같은 것을 먼저,
/// 그다음 앞부분이 맞는 것("Pretendard" ↔ "PretendardVariable").
pub(crate) fn resolve_ui_font(value: &str) -> Option<UiFontChoice> {
    let as_path = Path::new(value);
    if as_path.is_absolute() {
        let path = safe_font_path(as_path)?;
        return Some(UiFontChoice { family: ui_font_label(&path), bold: ui_font_bold(&path), path, index: 0 });
    }
    let wanted = font_key(value);
    if wanted.is_empty() {
        return None;
    }
    let fonts = ui_font_catalog();
    fonts.iter().find(|f| font_key(&f.family) == wanted).cloned().or_else(|| {
        fonts
            .iter()
            .find(|f| {
                let have = font_key(&f.family);
                have.starts_with(&wanted) || wanted.starts_with(&have)
            })
            .cloned()
    })
}

/// 두 설정값이 같은 글꼴을 가리키는지(설정 화면의 선택 표시용).
pub(crate) fn ui_font_matches(a: &str, b: &str) -> bool {
    font_key(a) == font_key(b)
}

pub(crate) fn font_families() -> Vec<String> {
    let mut fonts: Vec<_> = font_catalog().iter().map(|f| f.family.clone()).collect();
    fonts.dedup_by(|a, b| font_key(a) == font_key(b));
    fonts
}

pub(crate) fn current_font_family() -> Option<String> {
    crate::socket::read_settings().get("font_family").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(str::to_string).or_else(|| crate::socket::read_font_path().map(|p| font_label(&p)))
}

pub(crate) fn apply_font_family(family: &str) -> Result<(), String> {
    let choice = resolve_font_family(family).ok_or_else(|| "설치된 폰트를 찾지 못했어요".to_string())?;
    apply_font_choice(&choice.family, &choice.path, choice.index)
}

pub(crate) fn apply_font_path(path: &str) -> Result<(), String> {
    let path = safe_font_path(Path::new(path)).ok_or_else(|| "읽을 수 있는 폰트 파일이 아니에요".to_string())?;
    let family = font_label(&path);
    apply_font_choice(&family, &path, 0)
}

fn apply_font_choice(family: &str, path: &Path, index: u32) -> Result<(), String> {
    let previous = crate::socket::read_font_path();
    let settings = crate::socket::read_settings();
    let previous_index = settings["font_index"].as_u64().unwrap_or(0);
    if previous.as_deref() != Some(path) || previous_index != u64::from(index) {
        crate::socket::write_settings_patch_atomic(&[
            ("font_family", serde_json::json!(family)), ("font_path", serde_json::json!(path.to_string_lossy())),
            ("font_index", serde_json::json!(index)), ("font_style", serde_json::Value::Null),
            ("font_weight", serde_json::Value::Null),
        ]).map_err(|e| e.to_string())?;
        FONT_RESTART_REQUIRED.store(true, Ordering::Relaxed);
    }
    Ok(())
}

fn plutil_raw(path: &Path, key: &str) -> Option<String> {
    let out = crate::proc::command("/usr/bin/plutil").args(["-extract", key, "raw"]).arg(path).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn archive_xml(encoded: &str) -> Option<String> {
    use std::io::Write as _;
    use std::process::Stdio;
    let compact: String = encoded.chars().filter(|c| !c.is_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD.decode(compact).ok()?;
    let mut child = crate::proc::command("/usr/bin/plutil").args(["-convert", "xml1", "-o", "-", "--", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    child.stdin.take()?.write_all(&bytes).ok()?;
    let out = child.wait_with_output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

fn xml_tag_after_key<'a>(xml: &'a str, key: &str, tags: &[&str]) -> Option<&'a str> {
    let at = xml.find(&format!("<key>{key}</key>"))?;
    let tail = &xml[at..];
    tags.iter().find_map(|tag| {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        let start = tail.find(&open)? + open.len();
        let end = tail[start..].find(&close)? + start;
        Some(tail[start..end].trim())
    })
}

fn xml_strings(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<string>") {
        let tail = &rest[start + "<string>".len()..];
        let Some(end) = tail.find("</string>") else {
            break;
        };
        out.push(xml_unescape(tail[..end].trim()));
        rest = &tail[end + "</string>".len()..];
    }
    out
}

fn parse_terminal_font_archive_xml(xml: &str) -> Option<(String, f32)> {
    let size = xml_tag_after_key(xml, "NSSize", &["real", "integer"])?.parse().ok()?;
    let family = xml_strings(xml).into_iter().find(|s| !s.is_empty() && !matches!(s.as_str(), "$null" | "NSKeyedArchiver" | "NSFont" | "NSObject"))?;
    Some((family, size))
}

fn parse_terminal_color_archive_xml(xml: &str) -> Option<String> {
    let key = if xml.contains("<key>NSRGB</key>") { "NSRGB" } else { "NSWhite" };
    let encoded = xml_tag_after_key(xml, key, &["data"])?;
    let compact: String = encoded.chars().filter(|c| !c.is_whitespace()).collect();
    let raw = base64::engine::general_purpose::STANDARD.decode(compact).ok()?;
    let s = String::from_utf8_lossy(&raw);
    let vals: Vec<f32> = s.trim_matches(char::from(0)).split_whitespace().filter_map(|v| v.parse().ok()).collect();
    let rgb = if key == "NSWhite" {
        let v = *vals.first()?;
        [v, v, v]
    } else {
        [*vals.first()?, *vals.get(1)?, *vals.get(2)?]
    };
    Some(rgb_hex(rgb))
}

fn rgb_hex(rgb: [f32; 3]) -> String {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", byte(rgb[0]), byte(rgb[1]), byte(rgb[2]))
}

fn parse_iterm_font(s: &str) -> Option<(String, f32)> {
    let (family, size) = s.trim().rsplit_once(' ')?;
    let size = size.parse::<f32>().ok()?;
    (!family.trim().is_empty() && (4.0..=96.0).contains(&size)).then(|| (family.trim().to_string(), size))
}

#[cfg(target_os = "macos")]
fn apple_terminal_source() -> ImportSource {
    let home = match kasa_socket::home_dir() {
        Some(h) => h,
        None => return ImportSource::unavailable("apple-terminal", "Apple Terminal", false, "홈 폴더를 찾지 못했어요"),
    };
    let path = home.join("Library/Preferences/com.apple.Terminal.plist");
    let app_available = Path::new("/System/Applications/Utilities/Terminal.app").exists() || path.is_file();
    if !path.is_file() {
        return ImportSource::unavailable("apple-terminal", "Apple Terminal", app_available, "저장된 Terminal 프로필이 없어요");
    }
    let Some(profile) = plutil_raw(&path, "Default Window Settings").filter(|s| !s.is_empty()) else {
        return ImportSource::unavailable("apple-terminal", "Apple Terminal", true, "기본 Terminal 프로필을 찾지 못했어요");
    };
    // plutil's key-path syntax uses dots as separators. A profile containing a
    // literal dot cannot be addressed safely through this read-only seam.
    if profile.contains('.') {
        return ImportSource::unavailable("apple-terminal", "Apple Terminal", true, "이름에 점이 든 Terminal 프로필은 아직 가져올 수 없어요");
    }
    let prefix = format!("Window Settings.{profile}");
    let font = plutil_raw(&path, &format!("{prefix}.Font")).and_then(|v| archive_xml(&v)).and_then(|xml| parse_terminal_font_archive_xml(&xml));
    let color = |key: &str| plutil_raw(&path, &format!("{prefix}.{key}")).and_then(|v| archive_xml(&v)).and_then(|xml| parse_terminal_color_archive_xml(&xml));
    let ansi_keys = [
        "ANSIBlackColor",
        "ANSIRedColor",
        "ANSIGreenColor",
        "ANSIYellowColor",
        "ANSIBlueColor",
        "ANSIMagentaColor",
        "ANSICyanColor",
        "ANSIWhiteColor",
        "ANSIBrightBlackColor",
        "ANSIBrightRedColor",
        "ANSIBrightGreenColor",
        "ANSIBrightYellowColor",
        "ANSIBrightBlueColor",
        "ANSIBrightMagentaColor",
        "ANSIBrightCyanColor",
        "ANSIBrightWhiteColor",
    ];
    let ansi16: Vec<String> = ansi_keys.iter().filter_map(|key| color(key)).collect();
    let (font_family, font_size) = font.map_or((None, None), |(f, s)| (Some(f), Some(s)));
    let font_path = font_family.as_deref().and_then(resolve_font_family).map(|f| f.path.to_string_lossy().into_owned());
    ImportSource {
        id: "apple-terminal".to_string(),
        label: "Apple Terminal".to_string(),
        available: true,
        detected: false,
        profile: Some(profile.clone()),
        font_family,
        font_path,
        font_size,
        theme_label: Some(profile),
        background: color("BackgroundColor"),
        foreground: color("TextColor"),
        cursor: color("CursorColor"),
        ansi16,
        ansi_extended: Vec::new(),
        support: String::new(),
        reason: None,
    }
    .finish_support()
}

#[cfg(target_os = "macos")]
fn iterm_source() -> ImportSource {
    let home = match kasa_socket::home_dir() {
        Some(h) => h,
        None => return ImportSource::unavailable("iterm2", "iTerm2", false, "홈 폴더를 찾지 못했어요"),
    };
    let path = home.join("Library/Preferences/com.googlecode.iterm2.plist");
    let app_available = Path::new("/Applications/iTerm.app").exists() || path.is_file();
    if !path.is_file() {
        return ImportSource::unavailable("iterm2", "iTerm2", app_available, "저장된 iTerm2 프로필이 없어요");
    }
    let default_guid = plutil_raw(&path, "Default Bookmark Guid").unwrap_or_default();
    let mut picked = None;
    let mut first = None;
    for i in 0..512usize {
        let Some(guid) = plutil_raw(&path, &format!("New Bookmarks.{i}.Guid")) else {
            break;
        };
        first.get_or_insert(i);
        if guid == default_guid {
            picked = Some(i);
            break;
        }
    }
    let Some(index) = picked.or(first) else {
        return ImportSource::unavailable("iterm2", "iTerm2", true, "iTerm2 프로필을 찾지 못했어요");
    };
    let prefix = format!("New Bookmarks.{index}");
    let profile = plutil_raw(&path, &format!("{prefix}.Name")).unwrap_or_else(|| "Default".to_string());
    let font = plutil_raw(&path, &format!("{prefix}.Normal Font")).and_then(|s| parse_iterm_font(&s));
    let color = |key: &str| {
        let component = |name: &str| plutil_raw(&path, &format!("{prefix}.{key}.{name} Component"))?.parse::<f32>().ok();
        Some(rgb_hex([component("Red")?, component("Green")?, component("Blue")?]))
    };
    let ansi16: Vec<String> = (0..16).filter_map(|i| color(&format!("Ansi {i} Color"))).collect();
    let (font_family, font_size) = font.map_or((None, None), |(f, s)| (Some(f), Some(s)));
    let font_path = font_family.as_deref().and_then(resolve_font_family).map(|f| f.path.to_string_lossy().into_owned());
    ImportSource {
        id: "iterm2".to_string(),
        label: "iTerm2".to_string(),
        available: true,
        detected: false,
        profile: Some(profile.clone()),
        font_family,
        font_path,
        font_size,
        theme_label: Some(profile),
        background: color("Background Color"),
        foreground: color("Foreground Color"),
        cursor: color("Cursor Color"),
        ansi16,
        ansi_extended: Vec::new(),
        support: String::new(),
        reason: (picked.is_none() && first.is_some()).then(|| "기본 프로필 표식이 없어 첫 프로필을 읽었어요".to_string()),
    }
    .finish_support()
}

pub(crate) fn import_sources() -> Vec<ImportSource> {
    #[cfg(target_os = "macos")]
    {
        static SOURCES: std::sync::OnceLock<Vec<ImportSource>> = std::sync::OnceLock::new();
        SOURCES.get_or_init(|| vec![apple_terminal_source(), iterm_source(), ghostty::ghostty_source()]).clone()
    }
    #[cfg(windows)]
    {
        static SOURCES: std::sync::OnceLock<Vec<ImportSource>> = std::sync::OnceLock::new();
        SOURCES.get_or_init(windows_terminal::sources).clone()
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        Vec::new()
    }
}

fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

fn mix_hex(a: &str, b: &str, amount: f32) -> Option<String> {
    let (a, b) = (parse_hex(a)?, parse_hex(b)?);
    let c = |i: usize| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * amount).round().clamp(0.0, 255.0) as u8;
    Some(format!("#{:02x}{:02x}{:02x}", c(0), c(1), c(2)))
}

fn is_light_hex(s: &str) -> bool {
    parse_hex(s).is_some_and(|c| 0.299 * f32::from(c[0]) + 0.587 * f32::from(c[1]) + 0.114 * f32::from(c[2]) > 128.0)
}

/// 바탕·글자·ANSI 로 앱 색 자리를 채운 테마 항목. 판과 흐린 글자는 바탕과 글자 사이를 섞어 만든다.
fn theme_entry(slug: &str, label: &str, bg: &str, fg: &str, ansi: Vec<serde_json::Value>) -> serde_json::Value {
    let mut entry = crate::theme::custom_theme_seed(if is_light_hex(bg) { "light" } else { "dark" }, slug, label);
    entry["bg"] = serde_json::json!(bg);
    entry["fg"] = serde_json::json!(fg);
    entry["text"] = serde_json::json!(fg);
    for (key, amount) in [("surface", 0.06), ("surface_hover", 0.11), ("surface_active", 0.16), ("border", 0.23), ("text_dim", 0.72), ("text_mute", 0.52)] {
        if let Some(value) = mix_hex(bg, fg, amount) {
            entry[key] = serde_json::json!(value);
        }
    }
    entry["ansi"] = serde_json::Value::Array(ansi);
    entry
}

/// 사람이 고른 테마 파일(`theme_import`)을 항목으로.
pub(crate) fn file_theme_entry(slug: &str, label: &str, colors: &crate::theme_import::Colors) -> serde_json::Value {
    let ansi = colors.ansi.iter().map(|c| serde_json::json!(c)).chain(colors.extended.iter().map(|c| serde_json::json!(c))).collect();
    theme_entry(slug, label, &colors.background, &colors.foreground, ansi)
}

pub(crate) fn ghostty_theme(text: &str) -> Option<crate::theme_import::Colors> {
    ghostty::theme_colors(text)
}

fn merge_profile_settings(current: &serde_json::Value, source: &ImportSource) -> Result<serde_json::Value, String> {
    if !source.detected {
        return Err(source.reason.clone().unwrap_or_else(|| "가져올 설정이 없어요".to_string()));
    }
    let mut root = current.as_object().cloned().unwrap_or_default();
    let has_colors = source.background.is_some() && source.foreground.is_some() && source.ansi16.len() == 16;
    if has_colors {
        let bg = source.background.as_deref().unwrap_or("#252c35");
        let fg = source.foreground.as_deref().unwrap_or("#ffffff");
        let colors = source.ansi16.iter().cloned().map(serde_json::Value::String)
            .chain(source.ansi_extended.iter().cloned().map(|color| serde_json::json!(color)))
            .collect();
        let entry = theme_entry("terminal-import", source.theme_label.as_deref().unwrap_or(source.label.as_str()), bg, fg, colors);
        let mut customs = crate::theme::custom_themes(current);
        if let Some(old) = customs.iter_mut().find(|e| crate::theme::custom_slug(e) == "terminal-import") {
            *old = entry;
        } else {
            customs.push(entry);
        }
        root.insert("custom_themes".to_string(), serde_json::Value::Array(customs));
        root.insert("theme".to_string(), serde_json::json!("custom:terminal-import"));
    }
    if let Some(cursor) = source.cursor.as_deref().filter(|s| parse_hex(s).is_some()) {
        root.insert("terminal_cursor_color".to_string(), serde_json::json!(cursor));
    }
    if let Some(size) = source.font_size.filter(|s| (9.0..=32.0).contains(s)) {
        root.insert("font_size".to_string(), serde_json::json!(size));
    }
    if let Some(family) = source.font_family.as_deref().filter(|s| !s.trim().is_empty()) {
        root.insert("font_family".to_string(), serde_json::json!(family));
    }
    if let Some(path) = source.font_path.as_deref().and_then(|p| safe_font_path(Path::new(p))) {
        if root.get("font_path").and_then(|value| value.as_str()) != path.to_str() {
            for key in ["font_index", "font_style", "font_weight"] {
                root.remove(key);
            }
        }
        root.insert("font_path".to_string(), serde_json::json!(path.to_string_lossy()));
    }
    Ok(serde_json::Value::Object(root))
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct ProfileApply {
    pub font_size: Option<f32>,
    pub restart_required: bool,
}

pub(crate) fn apply_terminal_profile(id: &str) -> Result<ProfileApply, String> {
    let source = import_sources().into_iter().find(|s| s.id == id).ok_or_else(|| "가져올 터미널 프로필을 찾지 못했어요".to_string())?;
    let before = crate::socket::read_settings();
    let before_font = before.get("font_path").and_then(|v| v.as_str()).map(str::to_string);
    let next = merge_profile_settings(&before, &source)?;
    crate::socket::write_settings_value_atomic(&next).map_err(|e| e.to_string())?;
    let after_font = next.get("font_path").and_then(|v| v.as_str()).map(str::to_string);
    let restart_required = after_font.is_some() && after_font != before_font;
    if restart_required {
        FONT_RESTART_REQUIRED.store(true, Ordering::Relaxed);
    }
    Ok(ProfileApply { font_size: source.font_size, restart_required })
}

fn shell_id(label: &str) -> &'static str {
    match label {
        "PowerShell 7" => "pwsh",
        "Windows PowerShell" => "powershell",
        "Command Prompt" => "cmd",
        "Git Bash" => "git-bash",
        "WSL" => "wsl",
        _ => "shell",
    }
}

pub(crate) fn windows_shells_json() -> Vec<serde_json::Value> {
    crate::available_shells()
        .into_iter()
        .map(|(label, _, path)| {
            serde_json::json!({
                "id": shell_id(label),
                "label": label,
                "path": path,
                "detected": true,
            })
        })
        .collect()
}

pub(crate) fn selected_shell() -> String {
    let selected = crate::socket::read_default_shell().unwrap_or_default();
    crate::available_shells().into_iter().find(|(_, _, path)| path.eq_ignore_ascii_case(&selected)).map(|(label, _, _)| shell_id(label).to_string()).unwrap_or(selected)
}

pub(crate) fn apply_default_shell(id: &str) -> Result<String, String> {
    let (_, _, path) = crate::available_shells().into_iter().find(|(label, _, _)| shell_id(label) == id).ok_or_else(|| "설치된 셸 목록에 없어요".to_string())?;
    crate::socket::write_settings_patch_atomic(&[("default_shell", serde_json::json!(path))]).map_err(|e| e.to_string())?;
    Ok(path)
}

pub(crate) fn command_available(name: &str) -> bool {
    if !matches!(name, "claude" | "codex") {
        return false;
    }
    // 찾은 것은 그대로 믿고, 못 찾은 것은 2초 뒤 다시 본다 — 첫 실행 마법사 셸에서 막 설치한 것을 알아채야 한다.
    type Seen = std::sync::Mutex<Option<(bool, std::time::Instant)>>;
    static CLAUDE: Seen = std::sync::Mutex::new(None);
    static CODEX: Seen = std::sync::Mutex::new(None);
    let cell = if name == "claude" { &CLAUDE } else { &CODEX };
    if let Some((found, at)) = *cell.lock().unwrap_or_else(|e| e.into_inner()) {
        if found || at.elapsed() < std::time::Duration::from_secs(2) {
            return found;
        }
    }
    let found = command_available_uncached(name);
    *cell.lock().unwrap_or_else(|e| e.into_inner()) = Some((found, std::time::Instant::now()));
    found
}

fn command_available_uncached(name: &str) -> bool {
    // 공식 설치 스크립트는 `~/.local/bin`(Windows 는 `%USERPROFILE%\.local\bin`)에 놓고 PATH 는 사람·레지스트리에
    // 맡긴다 — 이미 떠 있는 앱의 PATH·로그인 셸로는 마법사에서 막 설치한 것을 못 본다.
    #[cfg(windows)]
    if kasa_socket::home_dir().is_some_and(|home| home.join(".local").join("bin").join(format!("{name}.exe")).is_file()) {
        return true;
    }
    #[cfg(windows)]
    let status = crate::proc::command("where.exe").arg(name).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
    #[cfg(not(windows))]
    if kasa_socket::home_dir().is_some_and(|home| home.join(".local").join("bin").join(name).is_file()) {
        return true;
    }
    #[cfg(not(windows))]
    let status = {
        let shell = crate::resolve_default_shell().unwrap_or_else(|| "/bin/sh".to_string());
        crate::proc::command(shell).args(["-lc", &format!("command -v {name} >/dev/null 2>&1")]).status()
    };
    status.is_ok_and(|s| s.success())
}

pub(crate) fn base_state_json() -> serde_json::Value {
    let settings = crate::socket::read_settings();
    let current_path = crate::socket::read_font_path();
    serde_json::json!({
        "platform": if cfg!(target_os = "macos") { "macos" }
            else if cfg!(windows) { "windows" } else { "linux" },
        "completed": completed(),
        "onboarding_version": VERSION,
        "imports": import_sources(),
        "fonts": font_families(),
        "font_family": current_font_family(),
        "font_path": current_path.map(|p| p.to_string_lossy().into_owned()),
        "font_size": crate::socket::read_font_size(),
        "restart_required": font_restart_required(),
        "windows_shells": windows_shells_json(),
        "selected_shell": selected_shell(),
        "preferred_agent": settings.get("preferred_agent").and_then(|v| v.as_str()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_fonts_are_named_by_family_with_the_upright_file_first() {
        let dir = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/kasa-gridview/assets/fonts"));
        let read_face = |path: &Path| {
            let data = std::fs::read(path).ok()?;
            font_face(swash::FontRef::from_index(&data, 0)?)
        };
        let face = |file: &str| read_face(&dir.join(file)).map(|f| (f.family, f.upright, f.monospace));
        assert_eq!(face("D2Coding-Regular.ttf"), Some(("D2Coding".to_string(), true, true)));
        assert_eq!(face("D2Coding-Bold.ttf"), Some(("D2Coding".to_string(), false, true)));
        let sans = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/fonts/NotoSansKR-Variable.ttf"));
        assert_eq!(read_face(sans).map(|f| f.monospace), Some(false));
        assert!(likely_terminal_font(Path::new(r"C:\Windows\Fonts\courbd.ttf")));
        assert!(likely_terminal_font(Path::new(r"C:\Windows\Fonts\lucon.ttf")));
    }

    fn source() -> ImportSource {
        ImportSource {
            id: "fixture".to_string(),
            label: "Fixture Terminal".to_string(),
            available: true,
            detected: true,
            profile: Some("Night".to_string()),
            font_family: Some("Fixture Mono".to_string()),
            font_path: None,
            font_size: Some(14.0),
            theme_label: Some("Night".to_string()),
            background: Some("#101820".to_string()),
            foreground: Some("#f0f4f8".to_string()),
            cursor: Some("#ffcc00".to_string()),
            ansi16: (0..16).map(|i| format!("#{i:02x}{i:02x}{i:02x}")).collect(),
            ansi_extended: Vec::new(),
            support: "full".to_string(),
            reason: None,
        }
    }

    #[test]
    fn new_install_shows_but_existing_settings_are_silently_marked() {
        assert_eq!(boot_plan(false, 0, None, false), BootPlan { show: true, mark_existing: false });
        assert_eq!(boot_plan(true, 0, None, false), BootPlan { show: false, mark_existing: true });
        assert_eq!(boot_plan(true, VERSION, None, false), BootPlan { show: false, mark_existing: false });
    }

    #[test]
    fn force_show_hide_and_isolated_settings_are_distinct() {
        assert!(boot_plan(true, VERSION, Some("show"), true).show);
        assert!(!boot_plan(false, 0, Some("hide"), false).show);
        assert!(!boot_plan(false, 0, None, true).show);
        // A scratch rig can still opt in explicitly.
        assert!(boot_plan(false, 0, Some("show"), true).show);
    }

    #[test]
    fn apple_terminal_archive_fixtures_parse_without_unarchiving_credentials() {
        let font = include_str!("../tests/fixtures/apple-terminal-font.xml");
        let color = include_str!("../tests/fixtures/apple-terminal-color.xml");
        assert_eq!(parse_terminal_font_archive_xml(font), Some(("D2CodingLigatureNFM".to_string(), 14.0)));
        assert_eq!(parse_terminal_color_archive_xml(color).as_deref(), Some("#1a334d"));
    }

    #[test]
    fn iterm_font_fixture_splits_the_trailing_size_only() {
        assert_eq!(parse_iterm_font(include_str!("../tests/fixtures/iterm-font.txt")), Some(("D2CodingLigatureNFM".to_string(), 13.5)));
        assert_eq!(parse_iterm_font("broken"), None);
    }

    #[test]
    fn profile_merge_is_all_or_nothing() {
        let before = serde_json::json!({ "keep": "yes", "theme": "dark" });
        let next = merge_profile_settings(&before, &source()).unwrap();
        assert_eq!(before, serde_json::json!({ "keep": "yes", "theme": "dark" }));
        assert_eq!(next.get("keep").and_then(|v| v.as_str()), Some("yes"));
        assert_eq!(next.get("theme").and_then(|v| v.as_str()), Some("custom:terminal-import"));
        assert_eq!(next.get("terminal_cursor_color").and_then(|v| v.as_str()), Some("#ffcc00"));
        assert_eq!(next.get("font_size").and_then(|v| v.as_f64()), Some(14.0));

        let mut invalid = source();
        invalid.detected = false;
        invalid.reason = Some("fixture failed".to_string());
        assert!(merge_profile_settings(&before, &invalid).is_err());
        assert_eq!(before.get("theme").and_then(|v| v.as_str()), Some("dark"));
    }

    #[test]
    fn atomic_settings_writer_leaves_one_complete_json_object() {
        static NEXT_TEMP_ID: std::sync::atomic::AtomicU64 =
            std::sync::atomic::AtomicU64::new(0);
        let temp_id = NEXT_TEMP_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "kasaterm-onboarding-atomic-{}-{temp_id}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        crate::socket::write_settings_value_atomic_at(&path, &serde_json::json!({ "old": true })).unwrap();
        let expected = merge_profile_settings(&serde_json::json!({ "old": true }), &source()).unwrap();
        crate::socket::write_settings_value_atomic_at(&path, &expected).unwrap();
        let actual: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(actual, expected);
        assert_eq!(std::fs::read_dir(&dir).unwrap().filter_map(Result::ok).count(), 1, "sibling temp must not survive a successful replace");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shell_ids_are_stable_api_values() {
        assert_eq!(shell_id("PowerShell 7"), "pwsh");
        assert_eq!(shell_id("Windows PowerShell"), "powershell");
        assert_eq!(shell_id("Command Prompt"), "cmd");
        assert_eq!(shell_id("Git Bash"), "git-bash");
        assert_eq!(shell_id("WSL"), "wsl");
    }
}
