use super::*;
use kasa_gridview::images::InlineSlot;
use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
};
mod probe;
use winit::keyboard::PhysicalKey;

type Rect = (f32, f32, f32, f32);
type Point = (f32, f32);

#[derive(Clone)]
struct Hit {
    key: String,
    path: String,
    rects: Vec<Rect>,
}
struct Press {
    owner: WindowId,
    hit: Hit,
    point: Point,
    event: WindowEvent,
}
struct Pixels {
    rgba: Vec<u8>,
    width: u32,
    height: u32,
    received: (u32, u32),
    encoded: Vec<u8>,
    extension: String,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Prev,
    Next,
    Out,
    In,
    Fit,
    Actual,
    Copy,
    Save,
    Close,
    Fill,
}
/// 쪽 넘김으로 보는 PDF 카드. 쪽마다 그림 한 장을 새로 받는다(이 기기 카드는 여기서 그리고, 다른 기기 카드는 그
/// 기기가 그린 PNG 를 받는다).
struct Document {
    reference: crate::inline_media::Reference,
    page: u32,
    pages: u32,
}
enum Source {
    Path(String),
    Page(crate::inline_media::Reference, u32),
}
struct Preview {
    frame: crate::preview_frame::Frame,
    owner: WindowId,
    path: String,
    document: Option<Document>,
    /// 움직이는 결과 그림이면 지금 텍스처에 올린 장.
    anim_frame: Option<usize>,
    context: usize,
    generation: u64,
    pixels: Option<Arc<Pixels>>,
    result: Arc<Mutex<Option<Result<Arc<Pixels>, String>>>>,
    operation: Arc<Mutex<Option<Result<String, String>>>>,
    busy: bool,
    status: String,
    zoom: f32,
    pan: Point,
    drag: Option<Point>,
    area: Rect,
    scale: f32,
    actions: Vec<(Action, Rect)>,
    focus: usize,
    /// Tab 으로 옮겨 다닐 때만 초점 테를 그리고 Enter·Space 가 그 단추를 누른다 — 마우스로 쓰는 동안 닫기 단추에
    /// 테가 박혀 있어 Enter 가 창을 닫았다.
    focus_visible: bool,
    /// 바깥(어둡게 덮은 자리)을 누른 채 — 거기서 떼면 닫는다.
    outside: bool,
    clicks: crate::preview_frame::sheet::Clicks,
    /// 마지막으로 받은 그림의 비율 — 쪽을 넘기는 동안 창 크기가 기본값으로 튀지 않게.
    aspect: Option<Point>,
}
#[derive(Default)]
pub(crate) struct State {
    hits: HashMap<WindowId, (usize, Vec<Hit>)>,
    press: Option<Press>,
    preview: Option<Preview>,
    next_generation: u64,
    pub(crate) replay: bool,
    suppress_key: Option<(WindowId, PhysicalKey)>,
    focused: Option<WindowId>,
    consumed_button: Option<(WindowId, MouseButton)>,
    probe: probe::Probe,
}
pub(crate) enum Response {
    Pass,
    Consumed,
    Replay(WindowEvent, Point),
}

fn contains(r: Rect, p: Point) -> bool {
    r.2 > 0.0 && r.3 > 0.0 && p.0 >= r.0 && p.1 >= r.1 && p.0 < r.0 + r.2 && p.1 < r.1 + r.3
}
fn moved(a: Point, b: Point) -> bool {
    (a.0 - b.0).hypot(a.1 - b.1) > 4.0
}
fn fit(area: Rect, dims: (u32, u32), scale: f32) -> f32 {
    ((area.2 * scale / dims.0.max(1) as f32).min(area.3 * scale / dims.1.max(1) as f32))
        .min(1.0)
        .max(f32::EPSILON)
}
fn clamp_pan(pan: Point, area: Rect, dims: (u32, u32), scale: f32, zoom: f32) -> Point {
    let factor = fit(area, dims, scale) * zoom / scale;
    let mx = ((dims.0 as f32 * factor - area.2) * 0.5).max(0.0);
    let my = ((dims.1 as f32 * factor - area.3) * 0.5).max(0.0);
    (pan.0.clamp(-mx, mx), pan.1.clamp(-my, my))
}
fn zoom_anchor(pan: Point, ratio: f32, area: Rect, anchor: Point) -> Point {
    let offset = (
        anchor.0 - area.0 - area.2 * 0.5,
        anchor.1 - area.1 - area.3 * 0.5,
    );
    (
        offset.0 * (1.0 - ratio) + pan.0 * ratio,
        offset.1 * (1.0 - ratio) + pan.1 * ratio,
    )
}

impl State {
    pub(crate) fn pending_result(&self) -> bool {
        self.preview.as_ref().is_some_and(|p| {
            p.result.lock().unwrap().is_some() || p.operation.lock().unwrap().is_some()
        })
    }
    pub(crate) fn cursor(&self, owner: WindowId, point: Point) -> CursorIcon {
        if let Some(p) = self.preview.as_ref().filter(|p| p.owner == owner) {
            let button = p.actions.iter().any(|(_, r)| contains(*r, point));
            if let Some(cursor) = p.frame.cursor(point, !button && p.frame.title_contains(point)) {
                cursor
            } else if button {
                CursorIcon::Pointer
            } else if p.drag.is_some() {
                CursorIcon::Grabbing
            } else if contains(p.area, point) {
                CursorIcon::Grab
            } else {
                CursorIcon::Default
            }
        } else if self.hit(owner, point) {
            CursorIcon::ZoomIn
        } else {
            CursorIcon::Default
        }
    }
    pub(crate) fn focused(&self) -> bool {
        self.preview
            .as_ref()
            .is_some_and(|p| Some(p.owner) == self.focused)
    }
    pub(crate) fn owns(&self, owner: WindowId) -> bool {
        self.preview.as_ref().is_some_and(|p| p.owner == owner)
    }
    pub(crate) fn hit(&self, owner: WindowId, point: Point) -> bool {
        self.hits.get(&owner).is_some_and(|(_, hits)| {
            hits.iter()
                .rev()
                .any(|h| h.rects.iter().any(|r| contains(*r, point)))
        })
    }
    pub(crate) fn collect(
        &mut self,
        owner: WindowId,
        context: usize,
        g: &gpu::GpuRenderer,
        slots: &[InlineSlot],
    ) {
        if self
            .preview
            .as_ref()
            .is_some_and(|p| p.owner == owner && p.context != context)
        {
            self.preview = None;
        }
        let mut seen = std::collections::HashSet::new();
        let hits = slots
            .iter()
            .filter(|slot| {
                slot.previewable
                    && (slot.key.starts_with("result:") || slot.rect.2 > 64.0 || slot.rect.3 > 64.0)
                    && seen.insert(slot.key.clone())
            })
            .filter_map(|slot| {
                let rects = g.drawn_image_clipped_rects(&slot.key);
                (!rects.is_empty()).then(|| Hit {
                    key: slot.key.clone(),
                    path: slot.path.clone(),
                    rects,
                })
            })
            .collect();
        self.hits.insert(owner, (context, hits));
    }
    /// 본문 밖에서 고른 결과 그림(Info 「결과물」)을 같은 미리보기로 연다.
    pub(crate) fn open_path(&mut self, owner: WindowId, path: String, proxy: &EventLoopProxy<UserEvent>) {
        self.open(owner, path, proxy);
    }
    /// PDF 카드를 쪽 넘김으로 연다. 카드 정보(쪽 수)를 아직 못 받았으면 열지 않는다 — 카드가 서야 누를 수 있다.
    pub(crate) fn open_document(&mut self, owner: WindowId, reference: crate::inline_media::Reference, proxy: &EventLoopProxy<UserEvent>) {
        let Ok(Some(asset)) = crate::inline_media::cache::get(&reference) else { return };
        let Some(pages) = asset.media.pages.filter(|n| *n > 0) else { return };
        let source = Source::Page(reference.clone(), 1);
        self.open_source(owner, source, Some(Document { reference, page: 1, pages }), proxy);
    }
    fn open(&mut self, owner: WindowId, path: String, proxy: &EventLoopProxy<UserEvent>) {
        self.open_source(owner, Source::Path(path), None, proxy);
    }
    fn spawn_load(source: Source, proxy: &EventLoopProxy<UserEvent>) -> Arc<Mutex<Option<Result<Arc<Pixels>, String>>>> {
        let result = Arc::new(Mutex::new(None));
        let worker_result = result.clone();
        let proxy = proxy.clone();
        std::thread::spawn(move || {
            if crate::verification_run() {
                if let Some(delay) = std::env::var("KASATERM_TEST_IMAGE_PREVIEW_LOAD_MS")
                    .ok()
                    .and_then(|s| s.parse::<u64>().ok())
                {
                    std::thread::sleep(std::time::Duration::from_millis(delay.min(10000)));
                }
            }
            let loaded = match source {
                Source::Path(path) => load(&path),
                Source::Page(reference, n) => crate::inline_media::pdf_page(&reference, n).and_then(from_encoded),
            }
            .map(Arc::new)
            .map_err(|e| format!("그림을 열지 못했어요: {e}"));
            *worker_result.lock().unwrap() = Some(loaded);
            let _ = proxy.send_event(UserEvent::Redraw);
        });
        result
    }
    fn open_source(&mut self, owner: WindowId, source: Source, document: Option<Document>, proxy: &EventLoopProxy<UserEvent>) {
        self.next_generation += 1;
        let path = match &source {
            Source::Path(path) => path.clone(),
            Source::Page(..) => String::new(),
        };
        let result = Self::spawn_load(source, proxy);
        self.focused = Some(owner);
        self.preview = Some(Preview {
            frame: Default::default(),
            owner,
            path,
            document,
            anim_frame: None,
            context: self.hits.get(&owner).map_or(0, |h| h.0),
            generation: self.next_generation,
            pixels: None,
            result,
            operation: Arc::new(Mutex::new(None)),
            busy: false,
            status: "그림을 불러오는 중…".into(),
            zoom: 1.0,
            pan: (0.0, 0.0),
            drag: None,
            area: (0.0, 0.0, 0.0, 0.0),
            scale: 1.0,
            actions: Vec::new(),
            focus: 0,
            focus_visible: false,
            outside: false,
            clicks: Default::default(),
            aspect: None,
        });
    }
    pub(crate) fn event(
        &mut self,
        owner: WindowId,
        point: Point,
        modifiers: ModifiersState,
        event: &WindowEvent,
        proxy: &EventLoopProxy<UserEvent>,
        allow_open: bool,
    ) -> Response {
        if self.replay {
            return Response::Pass;
        }
        if let WindowEvent::Focused(focused) = event {
            if *focused {
                self.focused = Some(owner);
            } else if self.focused == Some(owner) {
                self.focused = None;
            }
        }
        if let WindowEvent::MouseInput { state, button, .. } = event {
            if *state == ElementState::Released && self.consumed_button == Some((owner, *button)) {
                self.consumed_button = None;
                if !self.owns(owner) {
                    return Response::Consumed;
                }
            } else if state.is_pressed() && self.owns(owner) {
                self.consumed_button = Some((owner, *button));
            }
        }
        if matches!(event, WindowEvent::Destroyed | WindowEvent::Focused(false)) {
            self.press = None;
            self.consumed_button = None;
            self.suppress_key = None;
            if matches!(event, WindowEvent::Destroyed) {
                self.hits.remove(&owner);
            }
        }
        if let WindowEvent::KeyboardInput { event, .. } = event {
            if self.suppress_key.as_ref() == Some(&(owner, event.physical_key)) {
                if event.state == ElementState::Released {
                    self.suppress_key = None;
                }
                return Response::Consumed;
            }
        }
        if self.owns(owner) {
            let p = self.preview.as_mut().unwrap();
            let move_allowed = p.frame.title_contains(point) && !p.actions.iter().any(|(_, r)| contains(*r, point));
            if p.frame.event(event, point, move_allowed) {
                p.drag = None;
                return Response::Consumed;
            }
            let mut action = None;
            match event {
                WindowEvent::CloseRequested | WindowEvent::Destroyed => {
                    self.preview = None;
                    return Response::Pass;
                }
                WindowEvent::CursorMoved { .. } => {
                    if let Some(last) = p.drag.replace(point) {
                        p.pan.0 += point.0 - last.0;
                        p.pan.1 += point.1 - last.1;
                        p.clamp();
                    } else {
                        p.drag = None;
                    }
                }
                WindowEvent::MouseInput {
                    state,
                    button: MouseButton::Left,
                    ..
                } => {
                    if state.is_pressed() {
                        action = p
                            .actions
                            .iter()
                            .find(|(_, r)| contains(*r, point))
                            .map(|(a, _)| *a);
                        if action.is_none() && contains(p.area, point) {
                            if p.clicks.double(point) {
                                action = Some(Action::Fill);
                            } else {
                                p.drag = Some(point);
                            }
                        } else if action.is_none() {
                            p.outside = p.frame.outside(point);
                        }
                    } else {
                        p.drag = None;
                        if std::mem::take(&mut p.outside) && p.frame.outside(point) {
                            action = Some(Action::Close);
                        }
                    }
                }
                WindowEvent::MouseWheel { delta, .. } if contains(p.area, point) => {
                    let amount = match delta {
                        MouseScrollDelta::LineDelta(_, y) => *y * 0.18,
                        MouseScrollDelta::PixelDelta(d) => d.y as f32 * 0.006,
                    };
                    p.zoom_by(amount.clamp(-1.0, 1.0).exp(), point);
                }
                WindowEvent::PinchGesture { delta, .. } if contains(p.area, point) => {
                    p.zoom_by((1.0 + *delta as f32).max(0.1), point)
                }
                WindowEvent::MouseWheel { .. } | WindowEvent::PinchGesture { .. } => {}
                WindowEvent::KeyboardInput { event, .. } => {
                    if event.state.is_pressed() {
                        match &event.logical_key {
                            Key::Named(crate::shortcuts::Shortcut::ESCAPE) => action = Some(Action::Close),
                            Key::Named(crate::shortcuts::Shortcut::PREVIOUS_PAGE | NamedKey::PageUp) if p.document.is_some() => action = Some(Action::Prev),
                            Key::Named(crate::shortcuts::Shortcut::NEXT_PAGE | NamedKey::PageDown) if p.document.is_some() => action = Some(Action::Next),
                            Key::Named(NamedKey::ArrowLeft) if p.document.is_some() => action = Some(Action::Prev),
                            Key::Named(NamedKey::ArrowRight) if p.document.is_some() => action = Some(Action::Next),
                            Key::Named(NamedKey::Tab) if !p.focus_visible => p.focus_visible = true,
                            Key::Named(NamedKey::Tab) => {
                                if !p.actions.is_empty() {
                                    p.focus = (p.focus
                                        + p.actions.len()
                                        + if modifiers.shift_key() {
                                            p.actions.len() - 1
                                        } else {
                                            1
                                        })
                                        % p.actions.len();
                                }
                            }
                            Key::Named(NamedKey::Enter | NamedKey::Space) if !event.repeat && p.focus_visible => {
                                action = p.actions.get(p.focus).map(|(a, _)| *a)
                            }
                            Key::Character(c) => {
                                action = match c.as_str() {
                                    k if k == crate::ImageBtn::ZoomIn.key() || k == "=" => Some(Action::In),
                                    k if k == crate::ImageBtn::ZoomOut.key() => Some(Action::Out),
                                    "0" => Some(Action::Fit),
                                    "1" => Some(Action::Actual),
                                    "f" if !modifiers.super_key() && !modifiers.control_key() => Some(Action::Fill),
                                    "c" if modifiers.super_key() || modifiers.control_key() => {
                                        Some(Action::Copy)
                                    }
                                    "s" if modifiers.super_key() || modifiers.control_key() => {
                                        Some(Action::Save)
                                    }
                                    _ => None,
                                }
                            }
                            _ => {}
                        }
                        if action == Some(Action::Close) {
                            self.suppress_key = Some((owner, event.physical_key));
                        }
                    }
                }
                WindowEvent::Ime(_)
                | WindowEvent::DroppedFile(_)
                | WindowEvent::Touch(_)
                | WindowEvent::MouseInput { .. } => {}
                WindowEvent::Focused(false) => {
                    p.drag = None;
                    return Response::Pass;
                }
                _ => return Response::Pass,
            }
            if let Some(action) = action {
                self.action(action, proxy);
            }
            return Response::Consumed;
        }
        if let Some(press) = self.press.as_ref().filter(|p| p.owner == owner) {
            match event {
                WindowEvent::CursorMoved { .. } if moved(press.point, point) => {
                    let press = self.press.take().unwrap();
                    return Response::Replay(press.event, press.point);
                }
                WindowEvent::MouseInput {
                    state: ElementState::Released,
                    button: MouseButton::Left,
                    ..
                } => {
                    let press = self.press.take().unwrap();
                    let still_visible = !moved(press.point, point)
                        && self.hits.get(&owner).is_some_and(|(_, hits)| {
                            hits.iter().any(|h| {
                                h.key == press.hit.key
                                    && h.path == press.hit.path
                                    && h.rects.iter().any(|r| contains(*r, point))
                            })
                        });
                    if still_visible && allow_open {
                        self.open(owner, press.hit.path, proxy);
                    }
                    return Response::Consumed;
                }
                WindowEvent::Focused(false)
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::KeyboardInput { .. } => {
                    self.press = None;
                }
                WindowEvent::CursorMoved { .. } => return Response::Consumed,
                _ => {}
            }
        }
        if allow_open
            && !modifiers.alt_key()
            && !modifiers.super_key()
            && !modifiers.control_key()
            && matches!(
                event,
                WindowEvent::MouseInput {
                    state: ElementState::Pressed,
                    button: MouseButton::Left,
                    ..
                }
            )
        {
            if let Some(hit) = self
                .hits
                .get(&owner)
                .and_then(|(_, hits)| {
                    hits.iter()
                        .rev()
                        .find(|h| h.rects.iter().any(|r| contains(*r, point)))
                })
                .cloned()
            {
                self.press = Some(Press {
                    owner,
                    hit,
                    point,
                    event: event.clone(),
                });
                return Response::Consumed;
            }
        }
        Response::Pass
    }
    pub(crate) fn copy(&mut self, proxy: &EventLoopProxy<UserEvent>) {
        self.action(Action::Copy, proxy);
    }
    fn action(&mut self, action: Action, proxy: &EventLoopProxy<UserEvent>) {
        if action == Action::Close {
            self.preview = None;
            return;
        }
        let Some(p) = self.preview.as_mut() else {
            return;
        };
        let center = (p.area.0 + p.area.2 * 0.5, p.area.1 + p.area.3 * 0.5);
        match action {
            Action::Prev | Action::Next => {
                let Some(doc) = p.document.as_mut() else { return };
                let page = if action == Action::Prev { doc.page.saturating_sub(1).max(1) } else { (doc.page + 1).min(doc.pages) };
                if page == doc.page {
                    return;
                }
                doc.page = page;
                let source = Source::Page(doc.reference.clone(), page);
                // 같은 창 자리·크기에서 쪽만 바꾼다 — 새 미리보기를 열면 옮겨 둔 창이 처음 자리로 튄다.
                self.next_generation += 1;
                p.generation = self.next_generation;
                p.result = Self::spawn_load(source, proxy);
                p.pixels = None;
                p.anim_frame = None;
                p.status = "쪽을 불러오는 중…".into();
                p.zoom = 1.0;
                p.pan = (0.0, 0.0);
            }
            Action::Fill => p.frame.toggle_fill(),
            Action::In => p.zoom_by(1.25, center),
            Action::Out => p.zoom_by(0.8, center),
            Action::Fit => {
                p.zoom = 1.0;
                p.pan = (0.0, 0.0);
            }
            Action::Actual => {
                if let Some(image) = &p.pixels {
                    p.zoom = 1.0 / fit(p.area, (image.width, image.height), p.scale);
                    p.pan = (0.0, 0.0);
                }
            }
            Action::Copy | Action::Save if !p.busy => {
                let Some(image) = p.pixels.clone() else {
                    return;
                };
                p.busy = true;
                p.status = if action == Action::Copy {
                    "복사 중…"
                } else {
                    "저장할 위치를 고르는 중…"
                }
                .into();
                let output = p.operation.clone();
                let proxy = proxy.clone();
                std::thread::spawn(move || {
                    let result = if action == Action::Copy {
                        copy(&image)
                    } else {
                        save(&image)
                    };
                    *output.lock().unwrap() = Some(result);
                    let _ = proxy.send_event(UserEvent::Redraw);
                });
            }
            _ => {}
        }
    }
    pub(crate) fn paint(
        &mut self,
        owner: WindowId,
        g: &mut gpu::GpuRenderer,
        size: Point,
        cursor: Point,
    ) {
        let key_prefix = "image-preview:";
        let Some(p) = self.preview.as_mut().filter(|p| p.owner == owner) else {
            g.drop_images_with_prefix(key_prefix);
            return;
        };
        if let Some(result) = p.result.lock().unwrap().take() {
            match result {
                Ok(image) => {
                    p.status.clear();
                    p.pixels = Some(image);
                }
                Err(error) => p.status = error,
            }
        }
        if let Some(result) = p.operation.lock().unwrap().take() {
            p.status = result.unwrap_or_else(|e| e);
            p.busy = false;
        }
        p.scale = g.scale();
        if let Some(i) = &p.pixels {
            p.aspect = Some((i.width as f32, i.height as f32));
        }
        // 작은 그림은 제 크기 창으로 — 화면에 올린 픽셀(레티나는 둘이 한 점)보다 키우지 않는다.
        let natural = p.pixels.as_ref().map(|i| (i.width as f32 / p.scale, i.height as f32 / p.scale));
        let sizes = crate::preview_frame::sheet::sizes(size, p.aspect.unwrap_or((4.0, 3.0)), natural);
        let name = match &p.document {
            Some(doc) => crate::inline_media::cache::get(&doc.reference)
                .ok()
                .flatten()
                .map_or_else(|| "PDF".to_string(), |a| a.media.name.clone()),
            // 결과 그림의 파일 이름은 내용 해시라 사람에게 뜻이 없다.
            None if kasa_socket::inline_results::root().is_some_and(|root| Path::new(&p.path).parent() == Some(root.as_path())) => "결과 그림".to_string(),
            None => Path::new(&p.path).file_name().map_or_else(|| "그림".to_string(), |n| n.to_string_lossy().into_owned()),
        };
        let chrome = p.frame.paint_sheet(g, size, sizes, cursor, &name, true);
        p.actions.clear();
        p.actions.push((Action::Close, chrome.close));
        if let Some(fill) = chrome.fill {
            p.actions.push((Action::Fill, fill));
        }
        let (outer, stage, mid) = (chrome.outer, chrome.stage, chrome.mid);
        p.area = stage;
        if let Some(image) = p.pixels.clone() {
            let key = format!("{key_prefix}{}", p.generation);
            if !g.has_image(&key) {
                g.drop_images_with_prefix(key_prefix);
                g.upload_image(&key, &image.rgba, image.width, image.height);
                p.anim_frame = None;
            }
            // 칸에서 돌던 결과 그림은 크게 봐도 돈다. 줄여 푼 장은 원본 크기 미리보기에 작게 그려져 정지 그림으로 둔다.
            if let Some(frames) = crate::inline_result::anim::frames_for_path(&p.path)
                .filter(|f| f.full && (f.w, f.h) == (image.width, image.height))
            {
                let index = crate::inline_result::anim::frame_now(&frames);
                if p.anim_frame != Some(index) {
                    g.update_image(&key, frames.rgba(index), frames.w, frames.h);
                    p.anim_frame = Some(index);
                }
            }
            p.clamp();
            g.push_clip(stage.0, stage.1, stage.2, stage.3);
            g.queue_image(&key, stage.0, stage.1, stage.2, stage.3, p.zoom, p.pan.0, p.pan.1);
            g.pop_clip();
            if crate::verification_run()
                && std::env::var_os("KASATERM_TEST_IMAGE_PREVIEW_IDLE").is_some()
            {
                if let Some(report) = std::env::var_os("KASATERM_TEST_IMAGE_PREVIEW") {
                    let report = PathBuf::from(report).with_extension("idle.json");
                    let _ = std::fs::write(report, serde_json::to_vec(&serde_json::json!({"loaded":true,"drawn":g.drawn_image_clipped_rects(&key),"dimensions":image.received})).unwrap());
                }
            }
        } else if !p.status.is_empty() {
            // 불러오는 중·못 연 까닭은 무대 가운데.
            let tw = g.measure_chrome_text(&p.status, 13.0, false).min(stage.2 - 32.0).max(0.0);
            let ink = theme::with_alpha(crate::inline_media::card::WHITE_INK, 200);
            crate::inline_media::card::label(g, (stage.0 + (stage.2 - tw) / 2.0, stage.1 + stage.3 / 2.0 - 9.0, tw, 18.0), &p.status, 13.0, ink, false);
        }
        // 아래 줄: (쪽 넘김) · 축소 · 배율 · 확대 · 맞춤 · 100% … 크기·알림 … 복사 · 저장.
        use crate::{icon_tooltip::Tip, native_controls, shortcuts::Shortcut};
        let ready = p.pixels.is_some();
        let mut x = outer.0 + 12.0;
        let push = |g: &mut gpu::GpuRenderer, p: &mut Preview, action: Action, rect: Rect, enabled: bool, tip: Option<Tip>| {
            if enabled {
                if let Some(tip) = tip {
                    g.icon_tip(rect, tip);
                }
                p.actions.push((action, rect));
            }
        };
        let icon = |g: &mut gpu::GpuRenderer, x: f32, name: &str, enabled: bool| {
            let style = native_controls::Style { enabled, ..Default::default() };
            native_controls::icon_button(g, (x, mid - 16.0, 32.0, 32.0), cursor, name, style)
        };
        let dim = gpu::DrawOpts { font_size: 12.0, color: theme::text_dim(), bold: false, italic: false };
        let readout = |g: &mut gpu::GpuRenderer, x: f32, w: f32, text: &str| g.centered_chrome_text((x, mid - 16.0, w, 32.0), text, dim);
        if let Some((page, pages)) = p.document.as_ref().map(|d| (d.page, d.pages)) {
            let r = icon(g, x, "chevron-left", page > 1);
            push(g, p, Action::Prev, r, page > 1, Some(Tip::shortcut("이전 페이지", Shortcut::Named(Shortcut::PREVIOUS_PAGE))));
            let text = format!("{page} / {pages}쪽");
            let w = g.measure_chrome_text(&text, 12.0, false) + 16.0;
            readout(g, x + 32.0, w, &text);
            let r = icon(g, x + 32.0 + w, "chevron-right", page < pages);
            push(g, p, Action::Next, r, page < pages, Some(Tip::shortcut("다음 페이지", Shortcut::Named(Shortcut::NEXT_PAGE))));
            x += 32.0 + w + 32.0 + 16.0;
        }
        let r = icon(g, x, "minus", ready);
        push(g, p, Action::Out, r, ready, Some(Tip::shortcut("축소", Shortcut::Image(crate::ImageBtn::ZoomOut))));
        let percent = p.pixels.as_ref().map_or_else(|| "—".to_string(), |i| format!("{:.0}%", fit(stage, (i.width, i.height), p.scale) * p.zoom * 100.0));
        readout(g, x + 32.0, 48.0, &percent);
        let r = icon(g, x + 80.0, "plus", ready);
        push(g, p, Action::In, r, ready, Some(Tip::shortcut("확대", Shortcut::Image(crate::ImageBtn::ZoomIn))));
        x += 112.0 + 8.0;
        for (action, label, tip) in [(Action::Fit, "맞춤", "창에 맞추기 (0)"), (Action::Actual, "100%", "실제 크기 (1)")] {
            let w = native_controls::button_width(g, label, 28.0, false);
            let style = native_controls::Style { enabled: ready, ..Default::default() };
            let r = native_controls::quiet_text_button(g, (x, mid - 14.0, w, 28.0), cursor, label, style);
            push(g, p, action, r, ready, Some(Tip::name(tip)));
            x += w + 4.0;
        }
        let right = outer.0 + outer.2 - 12.0;
        let busy = p.busy;
        let r = icon(g, right - 32.0, "download", ready && !busy);
        push(g, p, Action::Save, r, ready && !busy, Some(Tip::name("저장")));
        let r = icon(g, right - 68.0, "copy", ready && !busy);
        push(g, p, Action::Copy, r, ready && !busy, Some(Tip::name("복사")));
        // 가운데: 복사·저장 알림이 있으면 그것, 없으면 크기(줄여 띄운 그림은 원본 크기도).
        let note = match &p.pixels {
            Some(_) if !p.status.is_empty() => p.status.clone(),
            Some(i) if i.received != (i.width, i.height) => {
                format!("축소 미리보기 {} × {} · 원본 {} × {} px", i.width, i.height, i.received.0, i.received.1)
            }
            Some(i) => format!("{} × {} px", i.width, i.height),
            None => String::new(),
        };
        let room = (right - 68.0 - 12.0 - (x + 8.0)).max(0.0);
        // 잘린 「12…」는 읽을 거리가 못 된다 — 다 안 들어가면 비운다.
        let tw = g.measure_chrome_text(&note, 12.0, false);
        if tw <= room {
            readout(g, right - 68.0 - 12.0 - tw, tw, &note);
        }
        let focus = p.focus_visible.then(|| p.actions.get(p.focus.min(p.actions.len().saturating_sub(1))).map(|(_, r)| *r)).flatten();
        p.frame.finish_sheet(g, &chrome, cursor, focus);
    }

    pub(crate) fn frame_probe(&self) -> Option<serde_json::Value> {
        let p = self.preview.as_ref()?;
        Some(serde_json::json!({
            "kind": "image", "frame": p.frame.rect()?, "area": p.area,
            "generation": p.generation, "ready": p.pixels.is_some(),
            "zoom": p.zoom, "pan": p.pan
        }))
    }
}
impl Preview {
    fn clamp(&mut self) {
        if let Some(i) = &self.pixels {
            self.pan = clamp_pan(
                self.pan,
                self.area,
                (i.width, i.height),
                self.scale,
                self.zoom,
            );
        }
    }
    fn zoom_by(&mut self, factor: f32, anchor: Point) {
        let Some(i) = &self.pixels else { return };
        let max = 32.0_f32.max(
            i.received.0 as f32 / i.width as f32 / fit(self.area, (i.width, i.height), self.scale),
        );
        let next = (self.zoom * factor).clamp(1.0, max);
        self.pan = zoom_anchor(self.pan, next / self.zoom, self.area, anchor);
        self.zoom = next;
        self.clamp();
    }
}
fn load(path: &str) -> anyhow::Result<Pixels> {
    let mut encoded = Vec::new();
    std::fs::File::open(path)?
        .take(64 * 1024 * 1024 + 1)
        .read_to_end(&mut encoded)?;
    from_encoded(encoded)
}
fn from_encoded(encoded: Vec<u8>) -> anyhow::Result<Pixels> {
    anyhow::ensure!(encoded.len() <= 64 * 1024 * 1024, "이미지가 64MiB를 넘어요");
    let (image, format) = decode(&encoded)?;
    let received = (image.width(), image.height());
    let image = if received.0 > MAX_IMAGE_EDGE || received.1 > MAX_IMAGE_EDGE {
        image.resize(
            MAX_IMAGE_EDGE,
            MAX_IMAGE_EDGE,
            image::imageops::FilterType::Lanczos3,
        )
    } else {
        image
    };
    let rgba = image.to_rgba8();
    Ok(Pixels {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
        received,
        encoded,
        extension: format
            .extensions_str()
            .first()
            .unwrap_or(&"png")
            .to_string(),
    })
}
fn decode(encoded: &[u8]) -> anyhow::Result<(image::DynamicImage, image::ImageFormat)> {
    let mut reader =
        image::ImageReader::new(std::io::Cursor::new(encoded)).with_guessed_format()?;
    let format = reader
        .format()
        .ok_or_else(|| anyhow::anyhow!("지원하지 않는 그림 형식이에요"))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(10000);
    limits.max_image_height = Some(10000);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    Ok((reader.decode()?, format))
}
fn copy(image: &Pixels) -> Result<String, String> {
    let original = decode(&image.encoded)
        .map_err(|e| e.to_string())?
        .0
        .to_rgba8();
    if crate::verification_run() {
        let path =
            std::env::var_os("KASATERM_TEST_IMAGE_COPY_PATH").ok_or("복사 검증 경로가 없어요")?;
        image::save_buffer(
            Path::new(&path),
            &original,
            original.width(),
            original.height(),
            image::ColorType::Rgba8,
        )
        .map_err(|e| e.to_string())?;
        return Ok("그림 복사 검증 완료".into());
    }
    static CLIPBOARD: std::sync::OnceLock<Mutex<Option<arboard::Clipboard>>> =
        std::sync::OnceLock::new();
    let mut owner = CLIPBOARD.get_or_init(|| Mutex::new(None)).lock().unwrap();
    if owner.is_none() {
        *owner = Some(arboard::Clipboard::new().map_err(|e| e.to_string())?);
    }
    owner
        .as_mut()
        .unwrap()
        .set_image(arboard::ImageData {
            width: original.width() as usize,
            height: original.height() as usize,
            bytes: std::borrow::Cow::Borrowed(&original),
        })
        .map_err(|e| e.to_string())?;
    Ok("그림을 복사했어요".into())
}
fn save(image: &Pixels) -> Result<String, String> {
    let Some(path) = choose_save(&format!("image.{}", image.extension))? else {
        return Ok("저장을 취소했어요".into());
    };
    std::fs::write(&path, &image.encoded).map_err(|e| format!("저장하지 못했어요: {e}"))?;
    Ok("그림을 저장했어요".into())
}
fn choose_save(name: &str) -> Result<Option<PathBuf>, String> {
    if crate::verification_run() {
        return Ok(std::env::var_os("KASATERM_TEST_IMAGE_SAVE_PATH").map(PathBuf::from));
    }
    #[cfg(windows)]
    return crate::win_dialog::save_file("이미지 저장", name, None);
    #[cfg(not(windows))]
    {
        #[cfg(target_os = "macos")]
        let result = crate::proc::command("/usr/bin/osascript").args(["-e", &format!("try\nPOSIX path of (choose file name with prompt \"이미지 저장\" default name \"{name}\")\non error number -128\nreturn \"\"\nend try")]).output();
        #[cfg(not(target_os = "macos"))]
        let result = crate::proc::command("zenity")
            .args([
                "--file-selection",
                "--save",
                "--confirm-overwrite",
                "--filename",
                name,
            ])
            .output();
        let output = result.map_err(|e| format!("저장 창을 열지 못했어요: {e}"))?;
        #[cfg(not(target_os = "macos"))]
        if output.status.code() == Some(1) {
            return Ok(None);
        }
        if !output.status.success() {
            return Err("저장 창을 완료하지 못했어요".into());
        }
        let path = String::from_utf8(output.stdout).map_err(|e| e.to_string())?;
        Ok((!path.trim().is_empty()).then(|| Path::new(path.trim()).to_path_buf()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn anchor_zoom_keeps_the_point_under_the_cursor() {
        let area = (10.0, 20.0, 600.0, 400.0);
        let pan = (40.0, -30.0);
        let anchor = (410.0, 320.0);
        let next = zoom_anchor(pan, 2.0, area, anchor);
        assert_eq!(next, (-20.0, -160.0));
    }
    #[test]
    fn fit_and_pan_match_retina_renderer_and_clamp_overscroll() {
        let area = (0.0, 0.0, 400.0, 300.0);
        assert_eq!(fit(area, (1600, 800), 2.0), 0.5);
        assert_eq!(
            clamp_pan((999.0, -999.0), area, (1600, 800), 2.0, 2.0),
            (200.0, -50.0)
        );
        assert_eq!(
            clamp_pan((20.0, 20.0), area, (1600, 800), 2.0, 1.0),
            (0.0, 0.0)
        );
    }
    #[test]
    fn drag_and_visible_bounds_are_strict() {
        assert!(!moved((0.0, 0.0), (0.0, 4.0)));
        assert!(moved((0.0, 0.0), (3.0, 3.0)));
        assert!(contains((10.0, 30.0, 20.0, 10.0), (10.0, 30.0)));
        assert!(!contains((10.0, 30.0, 20.0, 10.0), (10.0, 29.0)));
        assert!(!contains((10.0, 30.0, 20.0, 10.0), (30.0, 30.0)));
    }
}
