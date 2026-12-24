//! 설정 「계정」의 얼굴 줄과 로그인마다 이 계정에 이어졌는지(docs/account-oauth.md 「프로필」). 닉네임·사진을
//! 바꾸는 곳은 폰이다 — 여기는 관문이 준 것을 보이기만 한다.

use super::*;
use std::time::{Duration, Instant};

const REFRESH: Duration = Duration::from_secs(60);
/// 화면에 올릴 프사 텍스처의 한 변(40 논리 px 의 레티나 세 배).
const FACE_PX: u32 = 120;

/// 원으로 잘라 둔 프사 RGBA. `key` 는 관문이 준 사진의 버전(올린 그림 버전·공급자 주소)이다.
#[derive(Clone)]
pub(crate) struct Face {
    key: String,
    rgba: Arc<Vec<u8>>,
}

#[derive(Default)]
pub(crate) struct State {
    data: serde_json::Value,
    error: Option<String>,
    fetched: Option<Instant>,
    fetch: Option<Receiver<Result<serde_json::Value, String>>>,
    face: Option<Face>,
    face_want: Option<String>,
    face_fetch: Option<Receiver<(String, Option<Face>)>>,
    fixture: bool,
}

#[derive(Clone, Default)]
pub(crate) struct View {
    data: serde_json::Value,
    error: Option<String>,
    face: Option<Face>,
}

/// 한 로그인이 이 계정에 이어졌나.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Link {
    Waiting(&'static str),
    /// 이어진 로그인의 메일·아이디.
    Linked(String),
    Missing,
}

impl View {
    pub(super) fn link(&self, provider: Provider) -> Link {
        if self.data.is_null() {
            return Link::Waiting(if self.error.is_some() { "연결 상태를 확인하지 못했어요" } else { "확인 중…" });
        }
        self.data["identities"].as_array().into_iter().flatten()
            .find(|identity| identity["provider"] == provider.name())
            .map_or(Link::Missing, |identity| Link::Linked(identity["display"].as_str().unwrap_or_default().to_string()))
    }

    pub(super) fn outdated(&self) -> Option<&'static str> {
        (self.error.as_deref() == Some("update_required"))
            .then_some("연결 서버가 아직 이 기능을 지원하지 않아요. 서버 업데이트가 필요해요")
    }
}

impl State {
    pub(crate) fn can_delete(&self) -> bool {
        self.data["can_delete"] == true
    }

    pub(crate) fn deletion_needs_password(&self) -> bool {
        self.data["has_password"] == true
    }

    pub(crate) fn view(&self) -> View {
        View { data: self.data.clone(), error: self.error.clone(), face: self.face.clone() }
    }

    pub(crate) fn refresh_now(&mut self) {
        self.fetched = None;
    }

    /// 검증 실행 화면: Google·GitHub 은 이어졌고 Apple 은 아니다.
    pub(crate) fn fixture(&mut self) {
        self.fixture = true;
        self.data = serde_json::json!({"ok":true,"account":"fixture","login":"kasa","has_password":true,"can_delete":true,
            "nickname":"나","display_name":"나","avatar":null,
            "identities":[{"provider":"google","display":"me@example.com","picture":null},
                {"provider":"github","display":"me","picture":null}]});
        self.face = fixture_face();
    }

    fn poll(&mut self, visible: bool, signed_in: bool) -> bool {
        let mut changed = false;
        if visible && signed_in && !self.fixture && self.fetch.is_none()
            && self.fetched.is_none_or(|at| at.elapsed() >= REFRESH)
        {
            self.fetched = Some(Instant::now());
            let (tx, rx) = mpsc::channel();
            self.fetch = Some(rx);
            std::thread::spawn(move || {
                let result = kasa_device::device_auth::handle(&serde_json::json!({"op":"profile"}))
                    .map_err(|error| error.to_string());
                let _ = tx.send(result);
            });
        }
        if !signed_in && !self.fixture && !self.data.is_null() {
            *self = State::default();
            return true;
        }
        if let Some(Ok(result)) = self.fetch.as_ref().map(Receiver::try_recv) {
            self.fetch = None;
            changed = true;
            match result {
                Ok(data) => {
                    self.data = data;
                    self.error = None;
                }
                Err(error) => self.error = Some(error),
            }
        }
        if let Some(Ok((key, face))) = self.face_fetch.as_ref().map(Receiver::try_recv) {
            self.face_fetch = None;
            changed = true;
            if self.face_want.as_deref() == Some(key.as_str()) {
                self.face = face;
            }
        }
        if !self.fixture {
            changed |= self.want_face();
        }
        changed
    }

    /// 관문이 고른 사진이 바뀌었으면 새로 받는다. 받는 동안은 앞 사진을 그대로 둔다.
    fn want_face(&mut self) -> bool {
        let avatar = self.data["avatar"].clone();
        let key = match avatar["source"].as_str() {
            Some("upload") => avatar["rev"].as_str().map(|rev| format!("upload:{rev}")),
            Some(_) => avatar["url"].as_str().map(str::to_string),
            None => None,
        };
        if key == self.face_want || self.face_fetch.is_some() {
            return false;
        }
        self.face_want = key.clone();
        let Some(key) = key else {
            self.face = None;
            return true;
        };
        let (tx, rx) = mpsc::channel();
        self.face_fetch = Some(rx);
        std::thread::spawn(move || {
            let face = kasa_device::device_auth::profile::picture(&avatar)
                .ok()
                .and_then(|bytes| round_face(&bytes))
                .map(|rgba| Face { key: key.clone(), rgba: Arc::new(rgba) });
            let _ = tx.send((key, face));
        });
        false
    }
}

/// 가운데를 정사각형으로 잘라 줄인다.
fn square(bytes: &[u8], side: u32) -> Option<image::RgbaImage> {
    let image = image::load_from_memory(bytes).ok()?;
    let (w, h) = (image.width(), image.height());
    let edge = w.min(h);
    if edge == 0 {
        return None;
    }
    let cropped = image.crop_imm((w - edge) / 2, (h - edge) / 2, edge, edge);
    Some(cropped.resize_exact(side, side, image::imageops::FilterType::Triangle).to_rgba8())
}

/// 원 밖을 투명하게 — 가장자리 한 픽셀은 덮인 만큼만 비친다.
fn round_face(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut image = square(bytes, FACE_PX)?;
    let r = FACE_PX as f32 / 2.0;
    for (px, py, pixel) in image.enumerate_pixels_mut() {
        let d = ((px as f32 + 0.5 - r).powi(2) + (py as f32 + 0.5 - r).powi(2)).sqrt();
        let cover = (r - d + 0.5).clamp(0.0, 1.0);
        pixel[3] = (pixel[3] as f32 * cover) as u8;
    }
    Some(image.into_raw())
}

fn fixture_face() -> Option<Face> {
    let bytes = crate::sprites::student_profile_png("kasa_kumo")?;
    Some(Face { key: "fixture".into(), rgba: Arc::new(round_face(bytes)?) })
}

impl App {
    pub(crate) fn account_profile_poll(&mut self) -> bool {
        let visible = self.settings_window_open();
        let signed_in = self.device_account.status["logged_in"] == true;
        self.device_account.profile.poll(visible, signed_in)
    }
}

fn face(g: &mut gpu::GpuRenderer, v: &View, x: f32, y: f32, size: f32, name: &str) {
    if let Some(face) = &v.face {
        let key = format!("account-face:{}", face.key);
        if !g.has_image(&key) {
            g.upload_image(&key, &face.rgba, FACE_PX, FACE_PX);
        }
        g.queue_image_above(&key, x, y, size, size);
        return;
    }
    circle_rect(g, x, y, size, theme::surface_hover());
    let initial: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
    let tw = g.measure_chrome_text(&initial, 15.0, true);
    draw_text(g, x + (size - tw) / 2.0, y + size / 2.0 - 10.0, &initial, 15.0, theme::text_dim(), true);
}

fn name_of(data: &serde_json::Value, status: &serde_json::Value) -> String {
    [&data["nickname"], &data["display_name"], &data["login"], &status["display_name"], &status["account"]]
        .into_iter()
        .find_map(|value| value.as_str().filter(|name| !name.is_empty()))
        .unwrap_or("KASA 계정")
        .to_string()
}

/// 맨 위 한 줄(56): 로그인했으면 얼굴·이름, 아니면 「KASA 계정」. 둘째 줄은 연결 상태.
pub(super) fn paint_head(g: &mut gpu::GpuRenderer, s: &Snapshot, x: f32, y: &mut f32, w: f32, status: &str, error: bool) {
    let account = &s.device_account;
    let signed_in = account.status["logged_in"] == true;
    let name = if signed_in { name_of(&account.profile.data, &account.status) } else { "KASA 계정".to_string() };
    if signed_in {
        face(g, &account.profile, x, *y + 8.0, 40.0, &name);
    } else {
        g.queue_icon("settings-account", x + 8.0, *y + 16.0, 24.0, theme::accent());
    }
    let shown = fit(g, &name, w - 52.0, 13.5, true);
    draw_text(g, x + 52.0, *y + 10.0, &shown, 13.5, theme::text(), true);
    let status = fit(g, &crate::native_strings::text(status), w - 52.0, 11.0, false);
    draw_text(g, x + 52.0, *y + 30.0, &status, 11.0, if error { theme::danger() } else { theme::text_dim() }, false);
    *y += 64.0;
}

#[cfg(target_os = "macos")]
thread_local! {
    /// 폼 그림 함수는 열쇠만 받는다 — 동그랗게 자른 프사 RGBA 를 열쇠로 찾게 둔다.
    static FACES: std::cell::RefCell<Option<(String, Arc<Vec<u8>>)>> = const { std::cell::RefCell::new(None) };
}

#[cfg(target_os = "macos")]
fn face_image(key: &str) -> Option<objc2::rc::Retained<objc2_app_kit::NSImage>> {
    FACES.with(|faces| {
        let faces = faces.borrow();
        let (_, rgba) = faces.as_ref().filter(|(held, _)| held == key)?;
        super::super::appkit_art::rgba_image(rgba, FACE_PX, FACE_PX)
    })
}

/// 위 `paint_head` 의 AppKit 줄.
#[cfg(target_os = "macos")]
pub(super) fn appkit_head(s: &Snapshot, status: &str) -> crate::macos_ui::settings::Row {
    use super::super::appkit_art::svg;
    use crate::macos_ui::settings::{Art, Row, RowArt};
    let account = &s.device_account;
    if account.status["logged_in"] != true {
        return Row::new("KASA 계정", status, None).icon(RowArt::new(svg("settings-account"), 24.0).template());
    }
    let face = match &account.profile.face {
        Some(face) => {
            let key = format!("account-face:{}", face.key);
            FACES.with(|faces| *faces.borrow_mut() = Some((key.clone(), face.rgba.clone())));
            RowArt::new(Art { key, image: face_image }, 40.0).round()
        }
        None => RowArt::new(svg("settings-account"), 40.0).round().template(),
    };
    Row::new(name_of(&account.profile.data, &account.status), status, None).icon(face)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_face_is_cut_round() {
        let image = image::RgbaImage::from_pixel(64, 64, image::Rgba([200, 100, 50, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        image.write_to(&mut out, image::ImageFormat::Png).unwrap();
        let face = round_face(&out.into_inner()).unwrap();
        let alpha = |x: u32, y: u32| face[((y * FACE_PX + x) * 4 + 3) as usize];
        assert_eq!(alpha(0, 0), 0, "a corner stayed visible");
        assert_eq!(alpha(FACE_PX / 2, FACE_PX / 2), 255);
        assert!(round_face(b"not an image").is_none());
    }

    #[test]
    fn the_shown_name_prefers_the_nickname_then_the_login() {
        let status = serde_json::json!({"account":"oauth_abc"});
        assert_eq!(name_of(&serde_json::json!({"nickname":"나","login":"kasa"}), &status), "나");
        assert_eq!(name_of(&serde_json::json!({"login":"kasa"}), &status), "kasa");
        assert_eq!(name_of(&serde_json::Value::Null, &status), "oauth_abc");
    }

    #[test]
    fn an_unread_profile_never_offers_to_link_again() {
        let mut state = State::default();
        assert_eq!(state.view().link(Provider::Google), Link::Waiting("확인 중…"));
        state.error = Some("gateway_unreachable".into());
        assert!(matches!(state.view().link(Provider::Google), Link::Waiting(_)));
        state.fixture();
        assert_eq!(state.view().link(Provider::Google), Link::Linked("me@example.com".into()));
        assert_eq!(state.view().link(Provider::Apple), Link::Missing);
    }
}
