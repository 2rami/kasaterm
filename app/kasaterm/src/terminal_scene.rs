//! Shared terminal composition before the GPU or the web consumes a frame.
pub(crate) use kasa_gridview::images::{inline_slot, InlineFit, InlineSlot};
use super::*;
use std::hash::{Hash, Hasher};
use std::time::Duration;
#[path = "terminal_scene/preedit.rs"]
mod preedit;

/// Use the resolved local OR remote harness identity. A mirror has no local
/// foreground agent process, so checking its PTY again drops student styling.
fn active_prompt_accent(
    agent: Option<kasa_pty::AgentKind>,
    blocked: bool,
    accent: Option<[u8; 4]>,
) -> Option<[u8; 4]> {
    accent.filter(|_| agent.is_some() && !blocked)
}

fn codex_session_label(local_pinned: Option<&str>, remote: Option<&serde_json::Value>) -> Option<String> {
    local_pinned.filter(|s| !s.trim().is_empty()).map(str::to_owned).or_else(|| {
        let remote = remote.filter(|row| row["harness"] == "codex")?;
        ["title", "session"].into_iter().find_map(|key| remote.get(key)?.as_str()
            .filter(|s| !s.trim().is_empty()).map(str::to_owned))
    })
}

const CLAWD_ENTRANCE_DURATION: Duration = crate::motion::STUDENT_ENTRANCE;

/// 동작 줄이기면 걸어 들어오지 않고 처음부터 제자리에 선다.
fn banner_entrance_elapsed(start: &std::sync::OnceLock<Instant>) -> Option<Duration> {
    start.get().map(Instant::elapsed).filter(|&elapsed| elapsed < CLAWD_ENTRANCE_DURATION && !crate::motion::reduced())
}

#[allow(clippy::too_many_arguments)]
fn compose_student_banners(
    composed: &mut Vec<Vec<GridCell>>,
    name: &str,
    slug: &'static str,
    accent: Option<[u8; 4]>,
    body_left: f32,
    body_top: f32,
    scw: f32,
    sch: f32,
    entrance: Option<&std::sync::OnceLock<Instant>>,
    banner_slots: &mut Vec<BannerSprite>,
) {
    if !student_has_sprite(slug, "idle") {
        return;
    }
    let mut clawd = find_clawd_banners(composed);
    let mut elapsed = entrance.and_then(banner_entrance_elapsed);
    let header = find_clawd_header(composed, elapsed.is_some());
    let mut entrance_anchor = None;
    let mut unsettled = None;
    if let Some(header) = header {
        let (row, col) = header.anchor;
        let settled = clawd.iter().copied()
            .find(|&(br, bc)| br.abs_diff(row) <= 1 && bc.abs_diff(col) <= 2);
        if settled.is_none() {
            // A moving pose can match a clipped banner or show its resting
            // glyphs before reaching the actual banner seat.
            clawd.retain(|&anchor| !header.overlaps_art(anchor));
            if let Some(start) = entrance.filter(|_| student_has_sprite(slug, "walk")) {
                start.get_or_init(Instant::now);
                elapsed = banner_entrance_elapsed(start);
            }
            header.erase_art(composed);
            entrance_anchor = Some((row, col));
            unsettled = entrance_anchor;
        } else if elapsed.is_some() {
            entrance_anchor = settled;
        }
    }
    let logos = clawd.into_iter().map(|(br, bc)| (br, bc, CLAWD_COLS, CLAWD_ROWS, CLAWD_TITLE, true))
        .chain(
            find_agy_banners(composed)
                .into_iter()
                .map(|(br, bc)| (br, bc, AGY_COLS, AGY_ROWS, AGY_TITLE, true)),
        )
        .chain(unsettled.map(|(br, bc)| (br, bc, CLAWD_COLS, CLAWD_ROWS, CLAWD_TITLE, false)));
    let logos: Vec<_> = logos.collect();
    for (br, bc, lcols, lrows, title, settled) in logos {
        // br 은 스크롤로 위가 잘리면 음수, 아래가 잘리면 박스가
        // 그리드 밖까지 이어진다 — 스프라이트는 pane 세로 범위로
        // 클립해 셀 스크롤과 함께 자연스럽게 잘려 나가게 한다.
        // 로고 칸이 Clawd 보다 크면 도트를 늘리지 말고 비율을 지켜
        // 안에 맞춘 뒤 바닥에 세운다(발이 로고 밑선에 닿는다).
        let (bw, bh) = fit_sprite_box(lcols, lrows, scw, sch);
        let x = body_left + bc as f32 * scw + (lcols as f32 * scw - bw) * 0.5;
        let y = body_top + br as f32 * sch + (lrows as f32 * sch - bh);
        let height = composed.len() as f32 * sch;
        let walking = elapsed.filter(|_| entrance_anchor == Some((br, bc)) && title == CLAWD_TITLE);
        let (x, clip) = if let Some(walking) = walking {
            let start = body_left - bw;
            let progress = walking.as_secs_f32() / CLAWD_ENTRANCE_DURATION.as_secs_f32();
            (
                start + (x - start) * progress,
                (body_left, body_top, x + bw - body_left, height),
            )
        } else {
            (x, (x, body_top, bw, height))
        };
        banner_slots.push(BannerSprite {
            slug, rect: (x, y, bw, bh), clip, walking_ms: walking.map(|time| time.as_millis()),
        });
        if !settled {
            continue;
        }
        let r0 = br.max(0) as usize;
        let r1 = (br + lrows as isize).clamp(0, composed.len() as isize) as usize;
        for row in composed[r0..r1].iter_mut() {
            for cell in row.iter_mut().skip(bc).take(lcols) {
                *cell = GridCell::blank();
            }
        }
        // 배너 타이틀("Claude Code"·"Antigravity CLI")도 학생 이름으로 —
        // 도트만 바뀌면 학생이 남의 이름표를 달고 서 있는 꼴(사용자).
        replace_banner_title(composed, br, bc, lcols, lrows, title, name, accent);
        // 웰컴 배너("Welcome back <user>!")면 도트 위 인사말 행을
        // 배정 학생 페르소나 인사말로 — launcher 화면에선 no-op.
        replace_welcome_greeting(
            composed, br, name, accent, kasa_characters::character::user_name().as_deref(),
        );
        // 배너 박스 보더도 학생색 — 인사말 치환과 **분리**해서
        // 무조건 부른다. 인사말 함수 안에 뒀던 동안 인사말
        // 로스터에 없는 학생 pane 은 치환이 조기 반환하며
        // 테두리까지 파랑으로 남았다(2026-08-20 사용자 스샷).
        // 박스 코너가 없는 launcher 화면에선 자연 no-op.
        if let Some(acc) = accent {
            let art_bottom = (br + lrows as isize).max(0) as usize;
            tint_welcome_box(composed, br.max(0) as usize, art_bottom, acc);
        }
    }
}
use kasa_wire::visual::{
    self, PaneVisualFrame, VisualAsset, VisualMotion, VisualOverlay, VisualRect,
};

#[derive(Default)]
pub(crate) struct VisualPump {
    last_tick: Option<Instant>,
    fingerprints: std::collections::HashMap<String, (String, Vec<Vec<GridCell>>, Vec<u8>)>,
    sources: std::collections::HashMap<String, SourceStamp>,
    registered: std::collections::HashMap<(String, u64, usize), (Arc<[u8]>, String)>,
    assets: std::collections::HashMap<String, Option<(Arc<[u8]>, u32, u32)>>,
    animations: std::collections::HashMap<String, Option<Vec<Arc<[u8]>>>>,
    epoch_ms: Option<u64>,
    revision: u64,
}

struct SourceStamp {
    key: String,
    context: u64,
    checked_at: Instant,
    animated_cells: bool,
    revision: u64,
}

impl SourceStamp {
    fn reusable(&self, key: &str, context: u64, now: Instant, published: Option<u64>) -> bool {
        published == Some(self.revision)
            && self.key == key
            && self.context == context
            && !self.animated_cells
            && now.saturating_duration_since(self.checked_at) < Duration::from_secs(1)
    }
}

impl VisualPump {
    pub(crate) fn invalidate_assets(&mut self) {
        self.assets.clear();
        self.animations.clear();
        self.fingerprints.clear();
        self.sources.clear();
        self.registered.clear();
    }

    fn register(&mut self, pane: &str, image_id: u64, bytes: Arc<[u8]>) -> Option<String> {
        let key = (pane.to_string(), image_id, bytes.as_ptr() as usize);
        if let Some((_, id)) = self.registered.get(&key) {
            if visual::inline_asset_exists(pane, id) {
                return Some(id.clone());
            }
        }
        let id = visual::register_inline_asset(pane, image_id, bytes.clone())?;
        self.registered.insert(key, (bytes, id.clone()));
        Some(id)
    }

    fn image(
        &mut self,
        key: &str,
        load: impl FnOnce() -> Option<(Vec<u8>, u32, u32)>,
    ) -> Option<(Arc<[u8]>, u32, u32)> {
        self.assets
            .entry(key.to_string())
            .or_insert_with(|| load().map(|(b, w, h)| (b.into(), w, h)))
            .clone()
    }
}

fn png_asset((rgba, width, height): (Vec<u8>, u32, u32)) -> Option<(Vec<u8>, u32, u32)> {
    let image = image::RgbaImage::from_raw(width, height, rgba)?;
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .ok()?;
    Some((bytes.into_inner(), width, height))
}

fn cell_rect(rect: (f32, f32, f32, f32), cell: (f32, f32)) -> VisualRect {
    VisualRect {
        x: rect.0 / cell.0,
        y: rect.1 / cell.1,
        width: rect.2 / cell.0,
        height: rect.3 / cell.1,
    }
}

impl TerminalComposition {
    fn web_overlays(
        &self,
        pane: &str,
        cols: u16,
        rows: u16,
        cell: (f32, f32),
        epoch_ms: u64,
        cache: &mut VisualPump,
    ) -> Option<Vec<VisualOverlay>> {
        let mut out = Vec::new();
        let full_clip = (0.0, 0.0, cols as f32 * cell.0, rows as f32 * cell.1);
        let mut add = |rect, clip, z, asset, motion, fit: &str, anchor: &str| {
            out.push(VisualOverlay {
                id: format!("overlay-{}", out.len()),
                rect: cell_rect(rect, cell),
                clip: Some(cell_rect(clip, cell)),
                z,
                asset,
                motion,
                fit: fit.to_string(),
                anchor: anchor.to_string(),
            });
        };
        if self.agents_view && theme::character_appearance() {
            if let Some((bytes, _, _)) =
                cache.image("workspace-background", || png_asset(workspace_background_rgba()?))
            {
                if let Some(id) = cache.register(pane, 0, bytes) {
                    add(
                        full_clip,
                        full_clip,
                        -20,
                        VisualAsset::Inline { id },
                        None,
                        "cover",
                        "center",
                    );
                }
            }
        }
        for (index, slot) in self.inline_slots.iter().enumerate() {
            let (x, y, w, h) = slot.rect;
            let path = &slot.path;
            let asset = cache.image(path, || {
                let bytes = std::fs::read(path).ok()?;
                let decoded = image::load_from_memory(&bytes).ok()?;
                png_asset((
                    decoded.to_rgba8().into_raw(),
                    decoded.width(),
                    decoded.height(),
                ))
            });
            let Some((bytes, iw, ih)) = asset else {
                continue;
            };
            let width = if slot.fit == InlineFit::Hug {
                (h * iw as f32 / ih.max(1) as f32).min(iw as f32).min(w)
            } else {
                w
            };
            if let Some(id) = cache.register(pane, index as u64 + 1, bytes) {
                add(
                    (x, y, width, h),
                    slot.clip,
                    -10,
                    VisualAsset::Inline { id },
                    None,
                    if slot.fit == InlineFit::Contain { "contain" } else { "scale-down" },
                    "center",
                );
            }
        }
        let mut sprite = |slug: &str, motion: &str, rect, clip, foreground| {
            let frames = cache
                .animations
                .entry(format!("{slug}:{motion}"))
                .or_insert_with(|| {
                    student_sprite_frames(slug, motion)?
                        .into_iter()
                        .map(|frame| png_asset(frame).map(|(bytes, _, _)| Arc::<[u8]>::from(bytes)))
                        .collect::<Option<Vec<_>>>()
                })
                .clone();
            let Some(frames) = frames else { return };
            let Some(ids) = frames
                .iter()
                .enumerate()
                .map(|(index, bytes)| cache.register(pane, 10_000 + index as u64, bytes.clone()))
                .collect::<Option<Vec<_>>>()
            else {
                return;
            };
            let count = ids.len() as u16;
            let frame_ms = if motion == "walk" {
                STUDENT_WALK_FRAME_MS as u32
            } else {
                STUDENT_ANIM_FRAME_MS as u32
            };
            add(
                rect,
                clip,
                if foreground { 10 } else { -5 },
                VisualAsset::Animation { frames: ids },
                Some(VisualMotion {
                    frames: count,
                    frame_ms,
                    started_at_ms: epoch_ms,
                    looping: true,
                }),
                if foreground { "contain" } else { "scale-down" },
                if foreground { "bottom" } else { "center" },
            );
        };
        for banner in &self.banner_slots {
            sprite(banner.slug, "idle", banner.rect, banner.clip, false);
        }
        for (slug, rect) in &self.spinner_slots {
            sprite(slug, "walk", *rect, full_clip, true);
        }
        for (slug, rect) in &self.waiting_slots {
            sprite(slug, "wave", *rect, full_clip, true);
        }
        for (slug, motion, rect) in &self.standing_slots {
            sprite(slug, motion, *rect, full_clip, true);
        }
        for (slug, rect) in &self.profile_slots {
            if let Some((bytes, _, _)) = cache.image(&format!("profile:{slug}"), || {
                png_asset(student_profile_rgba(slug)?)
            }) {
                if let Some(id) = cache.register(pane, 20_000, bytes) {
                    add(
                        *rect,
                        full_clip,
                        10,
                        VisualAsset::Inline { id },
                        None,
                        "contain",
                        "bottom",
                    );
                }
            }
        }
        for rect in &self.kasa_logo_slots {
            if let Some((bytes, _, _)) =
                cache.image("kasa-logo", || png_asset(kasa_logo_rgba()?))
            {
                if let Some(id) = cache.register(pane, 30_000, bytes) {
                    add(
                        *rect,
                        full_clip,
                        10,
                        VisualAsset::Inline { id },
                        None,
                        "contain",
                        "bottom",
                    );
                }
            }
        }
        for icon in &self.status_model_icons {
            let name = icon.provider.icon_name();
            if let Some((bytes, _, _)) = cache.image(&format!("icon:{name}"), || {
                let svg = gpu::GpuRenderer::icon_svg(name)?;
                let mut rgba = gpu::GpuRenderer::rasterize_icon(svg, 96)?;
                for pixel in rgba.chunks_exact_mut(4) {
                    pixel[..3].copy_from_slice(&STATUS_MODEL_COLOR[..3]);
                }
                png_asset((rgba, 96, 96))
            }) {
                if let Some(id) = cache.register(pane, 40_000, bytes) {
                    add(
                        icon.image_rect(),
                        full_clip,
                        5,
                        VisualAsset::Inline { id },
                        None,
                        "contain",
                        "center",
                    );
                }
            }
        }
        for &(x, y, w, h, color) in &self.title_outline_slots {
            let t = 1.5;
            for rect in [
                (x, y, w, t),
                (x, y + h - t, w, t),
                (x, y, t, h),
                (x + w - t, y, t, h),
            ] {
                add(
                    rect,
                    full_clip,
                    1,
                    VisualAsset::Solid { color },
                    None,
                    "fill",
                    "center",
                );
            }
        }
        let expected = usize::from(self.agents_view)
            + self.inline_slots.len()
            + self.banner_slots.len()
            + self.spinner_slots.len()
            + self.waiting_slots.len()
            + self.standing_slots.len()
            + self.profile_slots.len()
            + self.kasa_logo_slots.len()
            + self.status_model_icons.len()
            + self.title_outline_slots.len() * 4;
        // A failed asset registration must not ship cells whose original art was erased.
        (out.len() == expected).then_some(out)
    }
}

impl App {
    fn web_visual_context(&self, ws: &Workspace, pane: &PaneState, id: &str) -> u64 {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        self.cell.w.to_bits().hash(&mut hash);
        self.cell.h.to_bits().hash(&mut hash);
        theme::theme_name().hash(&mut hash);
        theme::shape_name().hash(&mut hash);
        theme::bg().hash(&mut hash);
        theme::pane_bg().hash(&mut hash);
        theme::header_bg().hash(&mut hash);
        theme::sidebar_bg().hash(&mut hash);
        theme::character_appearance().hash(&mut hash);
        theme::text().hash(&mut hash);
        theme::accent().hash(&mut hash);
        // The full display gate may refresh argv with ps; idle invalidation only
        // needs the cached binding and agent state, not another process query.
        ws.pane_character.get(id).hash(&mut hash);
        theme::character_ordinal(&ws.pane_character, id).hash(&mut hash);
        pane.color.hash(&mut hash);
        pane.title.hash(&mut hash);
        self.pane_claude_sid.get(id).hash(&mut hash);
        self.pane_cwd_cache.get(id).hash(&mut hash);
        self.pane_view_cwd.get(id).hash(&mut hash);
        self.pane_activity
            .get(id)
            .map(|a| (a.status.as_str(), a.stalled.is_some()))
            .hash(&mut hash);
        self.pane_ultracode.contains(id).hash(&mut hash);
        let notification_surface = ws.active_tab_pid(id);
        self.turn_done_panes.contains(&notification_surface).hash(&mut hash);
        self.notify_flash_factor(&notification_surface).is_some().hash(&mut hash);
        format!("{:?}", self.agent_state(id)).hash(&mut hash);
        if let Some(session) = self.pty.get(id) {
            format!("{:?}", session.active_agent()).hash(&mut hash);
        }
        hash.finish()
    }

    /// Subscription wakes the event loop once; only subscribed panes keep this timer alive.
    pub(crate) fn publish_web_visual_scenes(&mut self) -> Option<Instant> {
        let panes = visual::subscribed_panes();
        if panes.is_empty() {
            self.web_visual = VisualPump::default();
            return None;
        }
        let now = Instant::now();
        let interval = Duration::from_millis(50);
        if let Some(last) = self.web_visual.last_tick {
            if now < last + interval {
                return Some(last + interval);
            }
        }
        let mut cache = std::mem::take(&mut self.web_visual);
        cache.last_tick = Some(now);
        cache.fingerprints.retain(|id, _| panes.contains(id));
        cache.sources.retain(|id, _| panes.contains(id));
        cache.registered.retain(|(id, _, _), _| panes.contains(id));
        if cache.assets.len() > 128 {
            cache.assets.clear();
            cache.registered.clear();
        }
        if cache.animations.len() > 128 {
            cache.animations.clear();
            cache.registered.clear();
        }
        let epoch = *cache.epoch_ms.get_or_insert_with(|| {
            (std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64)
                .saturating_sub(self.version_anim_start.elapsed().as_millis() as u64)
        });
        let cell = (self.cell.w.max(0.01), self.cell.h.max(0.01));
        let mut ready = Vec::new();
        let ws = self.ws.lock().unwrap();
        for id in panes {
            // The requested PTY is a tab identity. Folding to the visible tab would
            // silently attach a hidden viewer to a different terminal.
            let Some(session) = self.pty.get(&id) else {
                continue;
            };
            let Some(outer) = ws.outer_for_pty(&id) else {
                continue;
            };
            let Some(pane) = ws.panes.get(&outer) else {
                continue;
            };
            let raw = session.live_screen();
            let Some(source_key) = visual::source_key(&raw, 0) else {
                continue;
            };
            let context = self.web_visual_context(&ws, pane, &id);
            let published = visual::cached_revision(&id);
            if cache
                .sources
                .get(&id)
                .is_some_and(|stamp| stamp.reusable(&source_key, context, now, published))
            {
                continue;
            }
            let mut term = TerminalPane {
                cols: raw.cols,
                rows: raw.rows,
                cells: vec![Vec::new(); raw.rows as usize],
                cursor_row: raw.cursor_row,
                cursor_col: raw.cursor_col,
                cursor_visible: raw.cursor_visible,
                cursor_style: raw.cursor_style,
                alt_screen: raw.alt_screen,
                inline_images: raw.inline_images.clone(),
                ..Default::default()
            };
            for (row, cells) in &raw.dirty {
                term.cells[*row as usize] = cells.clone();
            }
            let composition = self.compose_terminal_pane(
                &ws,
                pane,
                Some(&term),
                &id,
                id.clone(),
                raw.cols as usize,
                raw.rows as usize,
                0.0,
                0.0,
                1.0,
                false,
            );
            ready.push((id, raw, source_key, context, composition));
        }
        drop(ws);
        // Decoding a newly encountered image must not hold up PTY screen delivery.
        for (id, raw, source_key, context, composition) in ready {
            let Some(overlays) =
                composition.web_overlays(&id, raw.cols, raw.rows, cell, epoch, &mut cache)
            else {
                continue;
            };
            let overlay_key = serde_json::to_vec(&overlays).unwrap_or_default();
            let published = visual::cached_revision(&id);
            let same_publication = cache
                .sources
                .get(&id)
                .is_some_and(|stamp| published == Some(stamp.revision));
            if same_publication
                && cache.fingerprints.get(&id).is_some_and(
                    |(old_source, old_cells, old_overlays)| {
                        *old_source == source_key
                            && *old_cells == *composition.rows
                            && *old_overlays == overlay_key
                    },
                )
            {
                if let Some(stamp) = cache.sources.get_mut(&id) {
                    stamp.checked_at = now;
                    stamp.context = context;
                    stamp.animated_cells = composition.animated_cells;
                }
                continue;
            }
            cache.revision += 1;
            let frame = PaneVisualFrame {
                pane_id: id.clone(),
                source_key: source_key.clone(),
                scene_revision: cache.revision,
                cols: raw.cols,
                rows: raw.rows,
                offset: 0,
                raw_snapshot: raw,
                composed_cells: composition.rows.to_vec(),
                overlays,
            };
            if visual::publish(frame) {
                cache.sources.insert(
                    id.clone(),
                    SourceStamp {
                        key: source_key.clone(),
                        context,
                        checked_at: now,
                        animated_cells: composition.animated_cells,
                        revision: cache.revision,
                    },
                );
                cache
                    .fingerprints
                    .insert(id, (source_key, Arc::unwrap_or_clone(composition.rows), overlay_key));
            }
        }
        self.web_visual = cache;
        Some(now + interval)
    }
}

/// 그림 텍스처 열쇠. 내용 해시를 아는 kitty 그림은 칸·id 와 상관없이 하나를 나눠 쓴다 — 학생 얼굴이 답마다 새 id 로
/// 와 같은 PNG 를 장마다 따로 읽어 디코드하고 올렸다(2026-11-18, 칸마다 8~24장).
pub(crate) fn inline_texture_key(prefix: &str, tab_pid: &str, v: &kasa_bridge::screen::InlineImageView) -> String {
    if v.digest != 0 {
        format!("{prefix}:same:{:x}", v.digest)
    } else {
        format!("{prefix}:{tab_pid}:{}:{}", v.id, v.path)
    }
}

/// `KASATERM_STUDENT_DEBUG` — Claude 칸을 합성할 때마다 묻는 자리라 env 는 한 번만 읽는다.
fn student_debug() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("KASATERM_STUDENT_DEBUG").is_some())
}

/// 안 바뀐 칸의 합성을 다시 쓰는 상한. 합성은 격자 말고도 인라인 그림·결과, 학생 결속, 에이전트 목록
/// 같은 바깥 상태를 읽어 내용 번호만으로는 다 못 잡는다 — 그 변화도 이 시간 안에는 화면에 닿는다.
const COMPOSE_REUSE: std::time::Duration = std::time::Duration::from_millis(250);

pub(crate) struct ComposeMemo {
    key: u64,
    viewer: Option<kasa_pty::ViewerRevision>,
    at: std::time::Instant,
    value: TerminalComposition,
}

/// 스피너 줄 반짝임. 학생 색과 실제로 반짝임 색으로 남은 칸만 알면 시각이 바뀌어도 그 칸만 다시 칠할 수 있어,
/// 일하는 칸도 격자가 그대로인 동안 지난 합성을 쓴다. 칸은 합성이 끝난 뒤에 거른다 — 뒤의 단계(대화 상자 복원 등)가
/// 덮은 칸까지 다시 칠하면 처음 합성과 달라진다.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SpinnerGlow {
    row: usize,
    first: usize,
    span: f32,
    accent: [u8; 4],
    cells: Vec<usize>,
}

impl SpinnerGlow {
    /// 한 번 스윕(초)·밴드 폭(셀)·밴드 중심 밝기(흰색 비율).
    const PERIOD: f32 = 2.0;
    const SIGMA: f32 = 2.0;
    const GLOW: f32 = 0.9;

    fn color(&self, idx: usize, t: f32) -> kasa_bridge::screen::Color {
        // 밴드가 문구 왼쪽 밖에서 오른쪽 밖으로 완전히 지나가게.
        let sweep = (t / Self::PERIOD).fract();
        let center = self.first as f32 - Self::SIGMA * 2.0 + sweep * (self.span + Self::SIGMA * 4.0);
        let d = idx as f32 - center;
        let g = (-(d * d) / (2.0 * Self::SIGMA * Self::SIGMA)).exp() * Self::GLOW;
        let mix = |b: u8| (b as f32 + (255.0 - b as f32) * g).round() as u8;
        kasa_bridge::screen::Color::Rgb(mix(self.accent[0]), mix(self.accent[1]), mix(self.accent[2]))
    }

    /// 동작 줄이기면 빛 띠가 지나가지 않고 학생 색으로 멈춰 선다.
    fn paint(&self, rows: &mut [Vec<GridCell>], t: f32) {
        let Some(row) = rows.get_mut(self.row) else { return };
        let still = crate::motion::reduced();
        let [r, g, b, _] = self.accent;
        for &idx in &self.cells {
            if let Some(cell) = row.get_mut(idx) {
                cell.fg = if still { kasa_bridge::screen::Color::Rgb(r, g, b) } else { self.color(idx, t) };
            }
        }
    }

    /// 합성이 끝난 격자에서 아직 반짝임 색인 칸만 남긴다.
    fn settle(&mut self, rows: &[Vec<GridCell>], t: f32) {
        let row = rows.get(self.row);
        let keep: Vec<usize> = self.cells.iter().copied()
            .filter(|&idx| row.and_then(|r| r.get(idx)).is_some_and(|cell| cell.fg == self.color(idx, t)))
            .collect();
        self.cells = keep;
    }
}

impl ComposeMemo {
    fn reusable(&self, key: u64, viewer: Option<kasa_pty::ViewerRevision>, now: std::time::Instant) -> bool {
        self.key == key && self.viewer == viewer && now.saturating_duration_since(self.at) < COMPOSE_REUSE
    }
}

#[cfg(test)]
mod compose_memo_tests {
    use super::*;

    #[test]
    fn a_memo_is_reused_only_for_the_same_key_and_viewer_within_its_bound() {
        let at = std::time::Instant::now();
        let memo = ComposeMemo { key: 7, viewer: None, at, value: TerminalComposition::default() };
        assert!(memo.reusable(7, None, at + COMPOSE_REUSE / 2));
        assert!(!memo.reusable(8, None, at), "another grid, size or student is another composition");
        assert!(!memo.reusable(7, None, at + COMPOSE_REUSE), "outside state the key cannot see reaches the screen in time");
    }

    #[test]
    fn the_same_picture_shares_one_texture_across_ids_and_panes() {
        let face = |id: u64, path: &str, digest: u64| kasa_bridge::screen::InlineImageView {
            id,
            path: path.into(),
            row: 0,
            col: 0,
            cols: 4,
            rows: 2,
            clip: None,
            z: 0,
            digest,
        };
        let key = |pane: &str, v| inline_texture_key("inline", pane, &v);
        assert_eq!(key("%1", face(3, "a.png", 9)), key("%2", face(8, "b.png", 9)), "답마다 새 id 로 온 같은 얼굴");
        assert_ne!(key("%1", face(3, "a.png", 9)), key("%1", face(3, "a.png", 10)), "같은 id 로 다시 보낸 다른 그림");
        assert_ne!(key("%1", face(3, "a.png", 0)), key("%1", face(4, "a.png", 0)), "내용을 모르면 id 로 가른다");
    }

    #[test]
    fn every_mutable_borrow_of_a_grid_moves_its_revision_and_reading_does_not() {
        let mut tab = crate::PaneTab::default();
        let first = tab.term_mut().unwrap().revision;
        let read = tab.term().unwrap().revision;
        let second = tab.term_mut().unwrap().revision;
        assert_eq!(first, read);
        assert!(second > first, "a write path that skips the bump would keep an old composition");
    }

    #[test]
    fn a_reused_composition_never_carries_the_ime_caret() {
        let mut fresh = TerminalComposition::default();
        fresh.rows = Arc::new(vec![vec![GridCell::blank(); 3]]);
        fresh.tab_pid = "%3".into();
        let reused = fresh.reuse(Some(1.0));
        assert!(reused.preedit_cursor.is_none());
        assert!(Arc::ptr_eq(&reused.rows, &fresh.rows), "without an animation the grid is shared, not copied");
        assert_eq!(reused.tab_pid, fresh.tab_pid);
    }

    fn spinner_row() -> Vec<Vec<GridCell>> {
        vec![
            "first line".chars().map(|ch| GridCell { ch, ..GridCell::blank() }).collect(),
            "* Thinking about it… (esc to interrupt)".chars().map(|ch| GridCell { ch, ..GridCell::blank() }).collect(),
        ]
    }

    fn glow_for(rows: &[Vec<GridCell>]) -> SpinnerGlow {
        let end = 20;
        SpinnerGlow {
            row: 1,
            first: 0,
            span: 19.0,
            accent: [51, 221, 153, 255],
            cells: rows[1].iter().take(end).enumerate().filter(|(_, c)| c.ch != ' ').map(|(i, _)| i).collect(),
        }
    }

    #[test]
    fn a_working_pane_reused_later_glows_exactly_as_a_fresh_composition_at_that_time() {
        let (t0, t1) = (0.3, 1.45);
        let mut first = spinner_row();
        let mut glow = glow_for(&first);
        glow.paint(&mut first, t0);
        glow.settle(&first, t0);
        let memo = TerminalComposition { rows: Arc::new(first), spinner_glow: Some(glow.clone()), ..Default::default() };

        let mut fresh = spinner_row();
        glow.paint(&mut fresh, t1);
        let reused = memo.reuse(Some(t1));
        assert_eq!(*reused.rows, fresh);
        assert_ne!(*reused.rows, *memo.rows, "the band moved between the two times");
    }

    #[test]
    fn cells_a_later_pass_overwrote_keep_that_pass_colour_when_repainted() {
        let t0 = 0.3;
        let mut rows = spinner_row();
        let mut glow = glow_for(&rows);
        glow.paint(&mut rows, t0);
        // A dialog restore (foreground) puts the original cell back over the glow.
        rows[1][4] = GridCell { ch: 'T', ..GridCell::blank() };
        glow.settle(&rows, t0);
        assert!(!glow.cells.contains(&4));
        let memo = TerminalComposition { rows: Arc::new(rows.clone()), spinner_glow: Some(glow), ..Default::default() };
        assert_eq!(memo.reuse(Some(1.7)).rows[1][4], rows[1][4]);
    }
}

#[derive(Default)]
pub(crate) struct TerminalComposition {
    pub(crate) preedit_cursor: Option<preedit::Placement>,
    pub(crate) animated_cells: bool,
    /// 시각으로 다시 칠할 수 있는 움직임 — 재사용할 때 이것만 다시 칠한다.
    pub(crate) spinner_glow: Option<SpinnerGlow>,
    /// 다시 칠할 길이 없는 움직임(ultracode 숨쉬기) — 이런 합성은 다시 쓰지 않는다.
    pub(crate) unrepeatable_animation: bool,
    /// 쉬는 칸은 지난 합성을 다시 쓰므로 프레임마다 격자를 복사하지 않게 나눠 든다.
    pub(crate) rows: Arc<Vec<Vec<GridCell>>>,
    pub(crate) banner_slots: Vec<BannerSprite>,
    pub(crate) spinner_slots: Vec<(&'static str, (f32, f32, f32, f32))>,
    pub(crate) waiting_slots: Vec<(&'static str, (f32, f32, f32, f32))>,
    pub(crate) standing_slots: Vec<(&'static str, &'static str, (f32, f32, f32, f32))>,
    pub(crate) profile_slots: Vec<(&'static str, (f32, f32, f32, f32))>,
    pub(crate) inline_slots: Vec<InlineSlot>,
    pub(crate) kasa_logo_slots: Vec<(f32, f32, f32, f32)>,
    pub(crate) title_outline_slots: Vec<(f32, f32, f32, f32, [u8; 4])>,
    pub(crate) status_model_icons: Vec<StatusModelIconSlot>,
    pub(crate) view_shifts: Vec<(String, crate::PaneViewShift)>,
    pub(crate) tip_hit: Option<(String, u32, (f32, f32, f32, f32))>,
    pub(crate) agents_view_panes: std::collections::HashSet<String>,
    pub(crate) mirror_claude_panes: std::collections::HashSet<String>,
    pub(crate) agents_view: bool,
    pub(crate) runs_claude: bool,
    pub(crate) true_char: Option<String>,
    pub(crate) tab_pid: String,
}

impl TerminalComposition {
    /// 다시 쓸 사본. IME 자리는 활성 칸에만 있어 재사용하는 합성에는 없다. `at` 이 있으면 반짝임을 그 시각으로
    /// 다시 칠한다 — 그때만 격자를 복사한다.
    fn reuse(&self, at: Option<f32>) -> Self {
        let rows = match (&self.spinner_glow, at) {
            (Some(glow), Some(t)) => {
                let mut rows = (*self.rows).clone();
                glow.paint(&mut rows, t);
                Arc::new(rows)
            }
            _ => self.rows.clone(),
        };
        Self {
            preedit_cursor: None,
            animated_cells: self.animated_cells,
            spinner_glow: self.spinner_glow.clone(),
            unrepeatable_animation: self.unrepeatable_animation,
            rows,
            banner_slots: self.banner_slots.clone(),
            spinner_slots: self.spinner_slots.clone(),
            waiting_slots: self.waiting_slots.clone(),
            standing_slots: self.standing_slots.clone(),
            profile_slots: self.profile_slots.clone(),
            inline_slots: self.inline_slots.clone(),
            kasa_logo_slots: self.kasa_logo_slots.clone(),
            title_outline_slots: self.title_outline_slots.clone(),
            status_model_icons: self.status_model_icons.clone(),
            view_shifts: self.view_shifts.clone(),
            tip_hit: self.tip_hit.clone(),
            agents_view_panes: self.agents_view_panes.clone(),
            mirror_claude_panes: self.mirror_claude_panes.clone(),
            agents_view: self.agents_view,
            runs_claude: self.runs_claude,
            true_char: self.true_char.clone(),
            tab_pid: self.tab_pid.clone(),
        }
    }
}

#[cfg(test)]
mod visual_scene_tests {
    use super::*;

    #[test]
    fn mirrored_codex_title_uses_host_metadata_without_local_transcript() {
        let remote = serde_json::json!({"harness":"codex", "title":"세션 복원 오류 해결", "session":"older"});
        assert_eq!(codex_session_label(None, Some(&remote)).as_deref(), Some("세션 복원 오류 해결"));
        assert_eq!(codex_session_label(Some("local rename"), Some(&remote)).as_deref(), Some("local rename"));
        assert_eq!(codex_session_label(None, None), None);
        assert_eq!(codex_session_label(None, Some(&serde_json::json!({"harness":null,"title":"folder"}))), None);
    }

    #[test]
    fn source_and_mirror_prompt_use_same_theme_before_student_tint() {
        use kasa_bridge::screen::Color;
        let mut outputs = Vec::new();
        for source in [Color::Rgb(240,240,240), Color::Rgb(63,69,77)] {
            let mut rows: Vec<Vec<GridCell>> = ["                    ", "› ready             ", "                    "].iter()
                .map(|text| text.chars().map(|ch| GridCell {ch,bg:source.clone(),..GridCell::blank()}).collect()).collect();
            localize_codex_prompt_background(&mut rows, [34,37,44,255]);
            style_prompt_box(&mut rows, [242,123,155,255]);
            outputs.push(rows);
        }
        assert_eq!(outputs[0], outputs[1]);
    }

    #[test]
    fn mirrored_prompt_uses_resolved_harness_and_student_accent() {
        use kasa_bridge::screen::Color;
        let accent = [51, 221, 153, 255];
        let row = |text: &str| {
            let mut cells: Vec<_> = text.chars().map(|ch| GridCell { ch, ..GridCell::blank() }).collect();
            cells.resize(60, GridCell::blank());
            cells
        };
        let mut claude = vec![row("response"), row(&"─".repeat(60)), row("❯ request"), row(&"─".repeat(60))];
        // A mirror has host metadata, not a local Claude process. The same
        // resolved identity used for sprites must reach the prompt painter.
        let resolved = Some(kasa_pty::AgentKind::Claude);
        style_prompt_box(&mut claude, active_prompt_accent(resolved, false, Some(accent)).unwrap());
        for i in [1, 3] {
            assert!(claude[i].iter().all(|c| c.fg == Color::Rgb(51, 221, 153)));
        }
        assert_eq!(claude[2][0].fg, Color::Rgb(51, 221, 153));
        for background in [[26, 29, 35, 255], [240, 241, 243, 255]] {
            let mut codex = vec![row("response"), row("› request")];
            for c in &mut codex[1] { c.bg = Color::Rgb(240, 240, 240); }
            localize_codex_prompt_background(&mut codex, background);
            let resolved = Some(kasa_pty::AgentKind::Codex);
            style_prompt_box(&mut codex, active_prompt_accent(resolved, false, Some(accent)).unwrap());
            let expected = tint_toward([background[0], background[1], background[2]], accent, PROMPT_TINT);
            assert!(codex[1].iter().all(|c| c.bg == expected));
            assert_eq!(codex[0][0].bg, Color::Default);
        }
    }

    #[test]
    fn prompt_accent_still_excludes_shells_and_system_pickers() {
        let accent = Some([51, 221, 153, 255]);
        assert_eq!(active_prompt_accent(None, false, accent), None);
        assert_eq!(active_prompt_accent(Some(kasa_pty::AgentKind::Claude), true, accent), None);
        assert_eq!(active_prompt_accent(Some(kasa_pty::AgentKind::Codex), false, None), None);
    }

    #[test]
    fn visual_scene_reconnect_rebuilds_even_when_source_fingerprint_is_unchanged() {
        let now = Instant::now();
        let stamp = SourceStamp {
            key: "raw".into(),
            context: 4,
            checked_at: now,
            animated_cells: false,
            revision: 9,
        };
        assert!(stamp.reusable("raw", 4, now, Some(9)));
        assert!(!stamp.reusable("raw", 4, now, None));
        assert!(!stamp.reusable("raw", 4, now, Some(10)));
    }

    #[test]
    fn visual_scene_idle_reuse_expires_on_metadata_changes_or_cell_animation() {
        let now = Instant::now();
        let mut stamp = SourceStamp {
            key: "raw".into(),
            context: 4,
            checked_at: now,
            animated_cells: false,
            revision: 9,
        };
        assert!(stamp.reusable("raw", 4, now + Duration::from_millis(50), Some(9)));
        assert!(!stamp.reusable("new-output", 4, now, Some(9)));
        assert!(!stamp.reusable("raw", 5, now, Some(9)));
        assert!(!stamp.reusable("raw", 4, now + Duration::from_secs(1), Some(9)));
        stamp.animated_cells = true;
        assert!(!stamp.reusable("raw", 4, now, Some(9)));
    }

    #[test]
    fn visual_scene_asset_registration_survives_fast_unsubscribe_and_resubscribe() {
        let pane = "%scene-asset-resubscribe";
        let first = visual::subscribe(pane);
        let mut cache = VisualPump::default();
        let bytes: Arc<[u8]> = png_asset((vec![255, 0, 0, 255], 1, 1)).unwrap().0.into();
        let id = cache.register(pane, 1, bytes.clone()).unwrap();
        assert_eq!(
            cache.register(pane, 1, bytes.clone()).as_deref(),
            Some(id.as_str())
        );
        drop(first);
        assert!(!visual::inline_asset_exists(pane, &id));
        let _second = visual::subscribe(pane);
        assert_eq!(cache.register(pane, 1, bytes).as_deref(), Some(id.as_str()));
        assert!(visual::inline_asset_exists(pane, &id));
        cache.invalidate_assets();
        assert!(cache.registered.is_empty());
        assert!(cache.sources.is_empty());
    }

    fn banner(cols: usize, visible_rows: usize) -> Vec<Vec<GridCell>> {
        [
            " ▐▛███▛█   Claude Code v2.1.237",
            "▝▜██████▀  Fable 5",
            "  ▝▝ ▝▝    ~/project",
        ]
        .iter()
        .take(visible_rows)
        .map(|text| {
            let mut row: Vec<_> = text
                .chars()
                .map(|ch| GridCell {
                    ch,
                    ..GridCell::blank()
                })
                .collect();
            row.resize(cols, GridCell::blank());
            row
        })
        .collect()
    }

    #[test]
    fn clawd_entrance_plays_once_and_settled_banner_never_starts_it() {
        let now = Instant::now();
        let entrance = std::sync::OnceLock::new();
        let compose = |rows: &mut Vec<Vec<GridCell>>, entrance| {
            let mut slots = Vec::new();
            compose_student_banners(
                rows, "츠유", "kasa_tsuyu", None, 20.0, 0.0, 9.0, 18.0, Some(entrance), &mut slots,
            );
            assert_eq!(slots.len(), 1);
            slots.pop().unwrap()
        };
        let mut settled = banner(60, 3);
        assert!(compose(&mut settled, &entrance).walking_ms.is_none());
        assert!(entrance.get().is_none());

        let moving = || {
            let mut rows = banner(60, 3);
            for row in &mut rows {
                row[..CLAWD_COLS].fill(GridCell::blank());
            }
            for (cell, ch) in rows[2][22..].iter_mut().zip("▐█▛█▜".chars()) {
                cell.ch = ch;
                cell.fg = kasa_bridge::screen::Color::Rgb(215, 119, 87);
            }
            for (cell, ch) in rows[0][34..].iter_mut().zip("  ▝▝ ▝▝  ".chars()) {
                cell.ch = ch;
                cell.fg = kasa_bridge::screen::Color::Rgb(215, 119, 87);
            }
            rows
        };
        let entering = compose(&mut moving(), &entrance);
        assert!(entering.walking_ms.is_some());
        assert!(entering.rect.0 < 20.0);
        assert_eq!(entering.clip.0, 20.0);
        assert!(compose(&mut banner(60, 3), &entrance).walking_ms.is_some());

        let finished = std::sync::OnceLock::from(now - CLAWD_ENTRANCE_DURATION);
        let still = compose(&mut moving(), &finished);
        assert!(still.walking_ms.is_none());
        assert_eq!(still.rect.0, compose(&mut banner(60, 3), &finished).rect.0);
        assert_eq!(finished.get(), Some(&(now - CLAWD_ENTRANCE_DURATION)));
    }

    #[test]
    fn visual_scene_erases_banner_and_returns_art_in_the_same_composition() {
        for cols in [16, 40, 100] {
            for visible in [2, 3] {
                let raw = banner(cols, visible);
                let mut rows = raw.clone();
                let mut slots = Vec::new();
                compose_student_banners(
                    &mut rows,
                    "츠유",
                    "kasa_tsuyu",
                    None,
                    0.0,
                    0.0,
                    9.0,
                    18.0,
                    None,
                    &mut slots,
                );
                assert_eq!(slots.len(), 1, "{cols} columns / {visible} rows");
                assert_eq!((slots[0].clip.1, slots[0].clip.3), (0.0, visible as f32 * 18.0));
                assert!(rows
                    .iter()
                    .all(|row| row[..CLAWD_COLS].iter().all(|c| c.ch == ' ')));
                assert_eq!(raw, banner(cols, visible));
            }
        }
    }

    #[test]
    fn visual_scene_keeps_scrolled_banner_clip_and_sprite_slot_together() {
        let _subscription = visual::subscribe("%fixture");
        let mut rows = banner(50, 3)[1..].to_vec();
        let mut slots = Vec::new();
        compose_student_banners(
            &mut rows,
            "츠유",
            "kasa_tsuyu",
            None,
            0.0,
            0.0,
            9.0,
            18.0,
            None,
            &mut slots,
        );
        assert_eq!(slots.len(), 1);
        assert!(slots[0].rect.1 < 0.0);
        let scene = TerminalComposition {
            rows: Arc::new(rows),
            banner_slots: slots,
            ..Default::default()
        };
        let overlays = scene
            .web_overlays(
                "%fixture",
                50,
                2,
                (9.0, 18.0),
                1234,
                &mut VisualPump::default(),
            )
            .unwrap();
        assert_eq!(overlays.len(), 1);
        assert_eq!(overlays[0].rect.y, -1.0);
        assert_eq!(overlays[0].clip.as_ref().unwrap().height, 2.0);
        assert_eq!(overlays[0].fit, "scale-down");
        assert_eq!(overlays[0].anchor, "center");
        assert_eq!(overlays[0].motion.as_ref().unwrap().started_at_ms, 1234);
    }

    #[test]
    fn visual_scene_does_not_publish_erased_cells_without_their_asset() {
        let scene = TerminalComposition {
            profile_slots: vec![("kasa_tsuyu", (0.0, 0.0, 18.0, 18.0))],
            ..Default::default()
        };
        assert!(scene
            .web_overlays(
                "%unregistered-scene",
                20,
                5,
                (9.0, 18.0),
                0,
                &mut VisualPump::default()
            )
            .is_none());
    }

    #[test]
    fn visual_scene_standing_clearance_survives_web_cell_ratio_changes() {
        let pane = "%standing-clearance";
        let _subscription = visual::subscribe(pane);
        let mut rows = vec![vec![GridCell::blank(); 59]; 6];
        for (cell, ch) in rows[4][52..59].iter_mut().zip("3156d31".chars()) {
            cell.ch = ch;
        }
        let left = stand_left_col(&rows, 5, 59).unwrap();
        for cell in [(9.0, 18.0), (6.506, 17.540)] {
            let scene = TerminalComposition {
                rows: Arc::new(rows.clone()),
                standing_slots: vec![(
                    "kasa_tsuyu",
                    "idle",
                    standing_slot_rect(5, left, 41, (0.0, 0.0), cell),
                )],
                ..Default::default()
            };
            let overlays = scene
                .web_overlays(pane, 59, 41, cell, 1234, &mut VisualPump::default())
                .unwrap();
            let overlay = &overlays[0];
            assert!(overlay.rect.x + overlay.rect.width <= 52.001);
            assert!((overlay.rect.y - 3.0).abs() < 0.001);
            assert_eq!(overlay.fit, "contain");
            assert_eq!(overlay.anchor, "bottom");
        }
    }

    #[test]
    fn visual_scene_gpu_fit_preserves_aspect_and_bottom_anchor() {
        for slot in [(0.0, 0.0, 20.0, 60.0), (4.0, 8.0, 100.0, 20.0)] {
            let (x, y, w, h) = kasa_gridview::renderer::fit_terminal_art(slot, (96, 96), 2.0, true);
            assert_eq!(w, h);
            assert_eq!(y + h, slot.1 + slot.3);
            assert_eq!(x + w / 2.0, slot.0 + slot.2 / 2.0);
        }
        let (_, _, w, h) = kasa_gridview::renderer::fit_terminal_art((0.0, 0.0, 200.0, 200.0), (96, 96), 2.0, false);
        assert_eq!((w, h), (48.0, 48.0));
    }
}

impl App {
    /// 그리기마다 모든 칸을 다시 합성하면(격자 복사·스피너·상태줄·학생 그림 판정) 칸 수에 비례해 한 장이
    /// 길어졌다 — 3840x1600 리그 24칸에 한 장 p50 7.5~9ms 중 합성만 2.4ms(2026-11-18). 쉬는 칸은
    /// 지난 합성을 그대로 쓴다. 활성 칸(커서·IME)·일하거나 사람을 기다리는 칸·깜빡이는 칸·마우스 아래
    /// 칸·움직이는 그림이 있는 칸은 매번 짓는다.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn compose_terminal_pane(
        &self,
        ws: &Workspace,
        pane: &PaneState,
        term: Option<&TerminalPane>,
        id: &String,
        tab_pid: String,
        cols_now: usize,
        rows_now: usize,
        body_left: f32,
        body_top: f32,
        font_scale: f32,
        desktop_view: bool,
    ) -> TerminalComposition {
        let memo = term.and_then(|t| {
            self.compose_memo_key(ws, t, id, &tab_pid, (cols_now, rows_now), (body_left, body_top, font_scale), desktop_view)
        });
        if let Some((key, viewer)) = memo {
            if let Some(hit) = self.compose_memo.borrow().get(id).filter(|m| m.reusable(key, viewer, std::time::Instant::now())) {
                return hit.value.reuse(Some(self.version_anim_start.elapsed().as_secs_f32()));
            }
        }
        let composition = self.compose_terminal_pane_now(
            ws, pane, term, id, tab_pid, cols_now, rows_now, body_left, body_top, font_scale, desktop_view,
        );
        let mut memos = self.compose_memo.borrow_mut();
        match memo.filter(|_| !composition.unrepeatable_animation && composition.preedit_cursor.is_none()) {
            Some((key, viewer)) => {
                memos.retain(|_, m| m.at.elapsed() < COMPOSE_REUSE * 40);
                memos.insert(id.clone(), ComposeMemo { key, viewer, at: std::time::Instant::now(), value: composition.reuse(None) });
            }
            None => {
                memos.remove(id);
            }
        }
        composition
    }

    /// 지난 합성을 다시 써도 되는 칸이면 그 열쇠. 열쇠에 못 담는 것(커서·IME·일하는 중·깜빡임·마우스)이
    /// 걸린 칸은 `None` 이라 매번 짓는다.
    #[allow(clippy::too_many_arguments)]
    fn compose_memo_key(
        &self,
        ws: &Workspace,
        term: &TerminalPane,
        id: &String,
        tab_pid: &str,
        (cols, rows): (usize, usize),
        (left, top, scale): (f32, f32, f32),
        desktop_view: bool,
    ) -> Option<(u64, Option<kasa_pty::ViewerRevision>)> {
        use std::hash::{Hash, Hasher};
        // 대화 보기 판(`laid_out`)은 새로 지을 때마다 번호를 받는다 — 번호 없는 늘어놓은 격자만 매번 짓는다.
        if !desktop_view || (term.laid_out && term.revision == 0) || ws.active_pane.as_ref() == Some(id) {
            return None;
        }
        let state = self.agent_state(tab_pid);
        if state.needs_you() || self.notify_flash_factor(tab_pid).is_some() {
            return None;
        }
        let (w, h) = (cols as f32 * self.cell.w * scale, rows as f32 * self.cell.h * scale);
        let (x, y) = self.cursor_px;
        if x >= left && x < left + w && y >= top && y < top + h {
            return None;
        }
        let viewer = if kasa_remote::remote::is_view_pane(tab_pid) {
            Some(self.pty.get(tab_pid)?.viewer_revision())
        } else {
            None
        };
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (term.revision, id, tab_pid, cols, rows, left.to_bits(), top.to_bits(), scale.to_bits()).hash(&mut hasher);
        // 글자 칸 크기만 바뀌어도(확대) 그림 자리(px)가 옮겨 간다.
        (self.cell.w.to_bits(), self.cell.h.to_bits()).hash(&mut hasher);
        (ws.pane_character.get(tab_pid), theme::character_ordinal(&ws.pane_character, tab_pid)).hash(&mut hasher);
        (theme::accent(), theme::pane_bg(), theme::cursor(), theme::fg()).hash(&mut hasher);
        (self.pane_claude_sid.get(tab_pid), self.pane_ultracode.contains(tab_pid), self.pane_cwd_cache.get(tab_pid)).hash(&mut hasher);
        (self.turn_done_panes.contains(tab_pid), std::mem::discriminant(&state)).hash(&mut hasher);
        self.mirror_view_scroll.get(tab_pid).hash(&mut hasher);
        Some((hasher.finish(), viewer))
    }

    /// A live consumer supplies its own offset-zero term and no desktop chrome.
    /// Placeholder erasure and the matching art always leave in the same result.
    #[allow(clippy::too_many_arguments)]
    fn compose_terminal_pane_now(
        &self,
        ws: &Workspace,
        pane: &PaneState,
        term: Option<&TerminalPane>,
        id: &String,
        tab_pid: String,
        cols_now: usize,
        rows_now: usize,
        body_left: f32,
        body_top: f32,
        font_scale: f32,
        desktop_view: bool,
    ) -> TerminalComposition {
        let source_foreground = term.map(|source| TuiForeground::capture(&source.cells)).unwrap_or_default();
        // The parser always follows the source's canonical screen. Only this
        // viewer's presentation is reflowed, at its own unchanged font size.
        // Remote visual exports (desktop_view=false) remain canonical.
        let projection = term.filter(|t| desktop_view && !t.laid_out && kasa_remote::remote::is_view_pane(&tab_pid))
            .map(|source| {
                let scroll = self.mirror_view_scroll.get(&tab_pid).copied();
                if let Some(view) = self.pty.get(&tab_pid).and_then(|session| crate::mirror_view::cached_session_history(
                    &tab_pid, session, cols_now.max(2), rows_now.max(1), scroll,
                )) {
                    return view;
                }
                let command_panel = crate::screenread::command_panel_top(&source.cells);
                let input_top = command_panel.or_else(|| crate::screenread::pinned_input_top(&source.cells)
                    .filter(|top| *top <= source.cursor_row as usize));
                Arc::new(crate::mirror_view::project(
                    &source.cells, (source.cursor_row as usize, source.cursor_col as usize),
                    cols_now.max(2), rows_now.max(1), input_top,
                    scroll.filter(|_| command_panel.is_none()),
                ))
            });
        let projected_term = term.zip(projection.as_ref()).map(|(source, view)| {
            let map_position = |row: usize, col: usize| {
                view.source_map.iter().enumerate().find_map(|(r, cells)| {
                    cells.iter().position(|cell| *cell == Some((row, col))).map(|c| (r as u16, c as u16))
                })
            };
            let cursor = view.cursor.unwrap_or((0, 0));
            TerminalPane {
                rows: rows_now.max(1) as u16, cols: cols_now.max(2) as u16,
                cells: view.rows.clone(), cursor_row: cursor.0 as u16, cursor_col: cursor.1 as u16,
                cursor_visible: source.cursor_visible && view.cursor.is_some(),
                cursor_style: source.cursor_style,
                alt_screen: source.alt_screen, mouse_enabled: source.mouse_enabled,
                mouse_sgr: source.mouse_sgr, mouse_motion: source.mouse_motion, app_cursor: source.app_cursor,
                bracketed_paste: source.bracketed_paste, scroll_offset: source.scroll_offset,
                prompt_end: source.prompt_end.and_then(|(r,c)| map_position(r as usize,c as usize)),
                inline_images: source.inline_images.iter().filter_map(|image| {
                    let width = cols_now.max(2) as u16;
                    let mut image = image.clone();
                    match image.clip {
                        // kitty 조각은 보이는 칸을 옮기고 상자를 같은 만큼 민다.
                        Some(clip) => {
                            let (r, c) = map_position(usize::try_from(clip.row).ok()?, clip.col as usize)?;
                            image.row += i32::from(r) - clip.row;
                            image.col = u16::try_from(i32::from(image.col) + i32::from(c) - i32::from(clip.col)).ok()?;
                            image.clip = Some(kasa_bridge::screen::CellClip {
                                row: i32::from(r), col: c, cols: clip.cols.min(width.saturating_sub(c)), rows: clip.rows,
                            });
                        }
                        None => {
                            let (r, c) = map_position(usize::try_from(image.row).ok()?, image.col as usize)?;
                            image.row = i32::from(r); image.col = c;
                            image.cols = image.cols.min(width.saturating_sub(c));
                        }
                    }
                    Some(image)
                }).collect(),
                ..Default::default()
            }
        });
        let term = projected_term.as_ref().or(term);
        let pane_scales = std::collections::HashMap::from([(id.clone(), font_scale)]);
        let normalise = |row: &Vec<GridCell>| -> Vec<GridCell> {
            let mut row = row.clone();
            row.resize(cols_now, GridCell::blank());
            row
        };
        let mut banner_slots = Vec::new();
        let mut spinner_slots: Vec<(&'static str, (f32, f32, f32, f32))> = Default::default();
        let mut waiting_slots: Vec<(&'static str, (f32, f32, f32, f32))> = Default::default();
        let mut standing_slots: Vec<(&'static str, &'static str, (f32, f32, f32, f32))> =
            Default::default();
        let mut profile_slots: Vec<(&'static str, (f32, f32, f32, f32))> = Default::default();
        let mut inline_slots: Vec<InlineSlot> =
            Default::default();
        let mut kasa_logo_slots: Vec<(f32, f32, f32, f32)> = Default::default();
        let mut title_outline_slots: Vec<(f32, f32, f32, f32, [u8; 4])> = Default::default();
        let mut status_model_icons: Vec<StatusModelIconSlot> = Default::default();
        let mut view_shifts: Vec<(String, crate::PaneViewShift)> = Default::default();
        let mut tip_hit: Option<(String, u32, (f32, f32, f32, f32))> = Default::default();
        let mut agents_view_panes: std::collections::HashSet<String> = Default::default();
        let mut mirror_claude_panes: std::collections::HashSet<String> = Default::default();
        let mut animated_cells = false;
        let mut spinner_glow: Option<(SpinnerGlow, f32)> = None;
        let mut unrepeatable_animation = false;
        let mut composed: Vec<Vec<GridCell>> = match term {
            Some(t) => t.cells.iter().take(rows_now).map(normalise).collect(),
            None => Vec::new(),
        };
        let preedit_cursor = term.filter(|t| desktop_view && t.cursor_visible
            && ws.active_pane.as_ref() == Some(id)).and_then(|t| {
            let owner = self.os_ime_surface.as_deref().or_else(||
                self.ime_focus.as_ref().and_then(crate::ImeFocus::terminal_surface));
            let composing = if owner == Some(tab_pid.as_str()) { self.preedit.as_str() } else { "" };
            let display = match (&self.commit_overlay, pane.term()) {
                (Some((text, before, owner)), Some(raw)) if owner == &tab_pid
                    && *before == (raw.cursor_row, raw.cursor_col) => format!("{text}{composing}"),
                _ => composing.to_owned(),
            };
            let ahead = pane.term()
                .and_then(|raw| crate::echo_predict::shown(&tab_pid, (raw.cursor_row, raw.cursor_col)))
                .unwrap_or_default();
            let display = format!("{ahead}{display}");
            let accent = ws.pane_character.get(&tab_pid).and_then(|name|
                theme::character_accent_n(name, theme::character_ordinal(&ws.pane_character, &tab_pid)))
                .unwrap_or_else(theme::cursor);
            preedit::insert(&mut composed, (t.cursor_row as usize, t.cursor_col as usize),
                &display, theme::cursor_on_pane(accent))
        });
        let foreground = if let Some(placed) = &preedit_cursor {
            let source_map = placed.source_map.iter().map(|row| row.iter().map(|at| {
                at.and_then(|(r, c)| match &projection {
                    Some(view) => view.source_map.get(r)?.get(c).copied().flatten(),
                    None => Some((r, c)),
                })
            }).collect()).collect::<Vec<_>>();
            source_foreground.project(&composed, &source_map)
        } else {
            projection.as_ref().map_or_else(
                || TuiForeground::capture(&composed),
                |view| source_foreground.project(&composed, &view.source_map),
            )
        };
        // 학생 도트·배너·스피너 같은 claude 화면 해석은 **claude 가 실제로
        // 도는 pane** 에서만 한다. 화면 모양만 보고 판정하면 남의 TUI 를
        // claude 로 오인한다 — helix 의 LSP 진행 스피너가 브라유라, 파일을
        // 편집기 pane 으로 열면 학생 도트가 편집기 상태줄 위에 올라앉았다
        // (실측). alt screen 여부로는 못 가른다: claude code 2.1.220 도
        // alt screen 을 쓴다(tmux `#{alternate_on}` 으로 helix·claude 양쪽
        // 실측 — 둘 다 1).
        // active_process_name 은 셸의 **직속** 자식이라, claude 가 안에서
        // cargo·vim 을 띄워도 여전히 claude 다(그것들의 부모는 claude).
        // 500ms 캐시가 이미 붙어 있어 매 프레임 불러도 싸다.
        // 학생 상태는 **탭 pid** 로 기록되고 이 루프가 든 `id` 는 BSP leaf 다.
        // 접지 않으면 탭에서 도는 클로드가 안 잡혀, 프사·전신·배너 도트가
        // 통째로 안 뜬다(사용자 2026-08-07). 아래 ordinal 도 같은 키를 쓴다.
        let agent_kind = self
            .pty
            .get(tab_pid.as_str())
            .and_then(|p| p.active_agent())
            // Remote processes do not appear in the viewer's process table.
            // Trust the host's harness metadata for every supported agent;
            // old hosts without that field can still use Claude's face marker.
            .or_else(|| {
                mirror_agent_kind(tab_pid.as_str(), find_statusline_face(&composed).is_some())
                .map(|kind| {
                    mirror_claude_panes.insert(tab_pid.clone());
                    mirror_claude_panes.insert(id.clone());
                    kind
                })
            });
        let runs_claude = agent_kind.is_some();
        let view_shift = crate::PaneViewShift { projection: projection.clone() };
        view_shifts.push((id.clone(), view_shift));
        // Codex 프로세스 판정은 부팅 직후 statusline보다 한두 프레임 늦을 수
        // 있다. 엄격한 `model effort · … · Context N%` 문법을
        // 재작성 함수가 자체 검증하므로 모든 pane에 시도하고, Claude·셸 등
        // 다른 화면은 false로 그대로 둔다. 이래야 첫 상태줄부터 안 밀린다.
        let cwd = self.pane_cwd_cache.get(id.as_str()).cloned();
        let project = cwd
            .as_ref()
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .map(str::to_string);
        let branch = cwd.as_ref().and_then(|path| {
            self.window_git
                .lock()
                .ok()
                .and_then(|badges| badges.get(path).map(|badge| badge.branch.clone()))
        });
        let codex_status = restyle_codex_status_line(&mut composed, project.as_deref(), branch.as_deref());
        // Normalize the neutral filled prompt before applying student tint on
        // BOTH source and viewer. Harness polling must not flash a light CLI
        // background into a dark viewer, and raw CLI defaults are not a theme.
        localize_codex_prompt_background(&mut composed, theme::surface());
        if kasa_remote::remote::is_remote_pane(tab_pid.as_str()) {
            let facts = kasa_remote::remote::cached_pane(tab_pid.as_str());
            // 기본 Codex는 상태줄이 없을 수 있다. 호스트가 셸이라고 보고했다면
            // 남은 스크롤백 모양으로 다시 Codex 취급하지 않는다.
            // Claude 의 번호 패치도 같은 거터 모양이고, 그 색은 저쪽 기계의
            // 테마를 따른다 — 밝은 원본이 어두운 거울에 연두 패치를 남겼다(2026-09-14).
            let patch_live = match facts.as_ref().and_then(|row| row.get("harness")) {
                Some(harness) => matches!(harness.as_str(), Some("codex" | "claude")),
                None => matches!(agent_kind, Some(kasa_pty::AgentKind::Codex | kasa_pty::AgentKind::Claude)) || codex_status,
            };
            if patch_live {
                crate::mirror_diff::localize(&mut composed, theme::pane_bg(), theme::success(), theme::danger());
            }
        }
        // 표식은 모델 아이콘 자리를 잡기 전에 뺀다 — 뒤에서 빼면 줄만 당겨지고 아이콘은 옛 칸에 남는다.
        // 내부 자리표시는 그림이 꺼져 있어도 감추되, 앵커는 뒤의 판정·서 있는 자리에 넘긴다.
        let statusline_face = runs_claude.then(|| collapse_statusline_face(&mut composed)).flatten();
        // 모델·effort·브랜치가 바뀐 순간 칸 안 mod 가 지어 보낸 줄 — 엔진이 1초 남짓 뒤 자기 줄을 다시
        // 그릴 때까지만 덧그린다. 모델 표식이 줄에 실려 와 아래 로고 자리도 그대로 잡힌다.
        if let Some((row, col)) = runs_claude.then(|| status_line_anchor(&composed, statusline_face)).flatten() {
            let engine = status_line_text(&composed[row], col);
            if let Some(line) = kasa_students::claude_mod::status_overlay(tab_pid.as_str(), &engine) {
                paint_status_line(&mut composed[row], col, &line);
            }
        }
        {
            let fs = pane_scales.get(id.as_str()).copied().unwrap_or(1.0);
            if let Some(slot) = take_status_model_icon_slot(
                &mut composed,
                body_left,
                body_top,
                self.cell.w * fs,
                self.cell.h * fs,
            ) {
                status_model_icons.push(slot);
            }
        }
        // 인라인 이미지(OSC 1337) — PTY 가 절대 줄 앵커를 뷰포트 좌표로
        // 환산해 준 그대로 그린다. GUI 는 스크롤 상태를 모르므로 여기서
        // 계산을 더하면 반드시 어긋난다(정본은 alacritty Term). 클립은
        // pane 셀 영역 — 스크롤로 반쯤 나간 그림이 셀과 함께 잘린다.
        if let Some(t) = term.filter(|t| !t.inline_images.is_empty()) {
            let fs = pane_scales.get(id.as_str()).copied().unwrap_or(1.0);
            let cell = (self.cell.w * fs, self.cell.h * fs);
            // 앵커는 **뷰포트** 좌표다. 입력창을 바닥으로 내려 그린 pane 은 그림도
            // 같은 옮김을 거쳐야 글 흐름과 안 어긋난다 — 커서·조합 오버레이와 같은
            // 이유다. classic claude 는 OSC 1337 을 안 써서 지금은 셸 pane 만 이
            // 길로 오지만(그쪽은 옮김이 없다), 보정을 빼 두면 나중에 조용히 어긋난다.
            // kitty 조각은 보이는 칸(clip)의 첫 줄을 옮기고 상자를 같은 만큼 민다 —
            // 상자 윗줄은 이미 화면 밖(음수)일 수 있다.
            let shift = view_shifts.last().map(|(_, s)| s).filter(|s| s.projection.is_none());
            for v in &t.inline_images {
                let (anchor_row, anchor_col) = v.clip.map_or((v.row, v.col), |c| (c.row, c.col));
                let dy = match shift {
                    Some(s) => match usize::try_from(anchor_row)
                        .ok()
                        .and_then(|r| s.display_pos(r, anchor_col as usize))
                    {
                        Some((r, _)) => r as i32 - anchor_row,
                        None => continue,
                    },
                    None => 0,
                };
                inline_slots.push(inline_slot(
                    v,
                    inline_texture_key("inline", &tab_pid, v),
                    (body_left, body_top),
                    cell,
                    rows_now,
                    dy,
                ));
            }
        }
        {
            let fs = pane_scales.get(id.as_str()).copied().unwrap_or(1.0);
            let source = kasa_remote::remote::remote_meta(&tab_pid);
            inline_slots.extend(crate::inline_media::compose(
                &mut composed, (body_left, body_top), (self.cell.w * fs, self.cell.h * fs), cols_now,
                source.as_ref().map(|(base, _)| base.as_str()), &self.proxy,
            ));
            inline_slots.extend(crate::inline_result::compose(
                &mut composed, (body_left, body_top), (self.cell.w * fs, self.cell.h * fs), cols_now,
                source.as_ref().map(|(base, _)| base.as_str()), &self.proxy,
            ));
        }
        // 글 흐름 안 그림 — `[[img:<경로>:<행수>]]` 표식이 잡은 자리에 얹는다.
        // OSC 1337 을 못 쓰는 claude pane 을 위한 길이라(그쪽 함수 주석) 셸
        // pane 에도 그대로 열어 둔다: `echo '[[img:a.png:12]]'` 로도 뜬다.
        {
            let blocks = find_image_blocks(&composed);
            if !blocks.is_empty() {
                let fs = pane_scales.get(id.as_str()).copied().unwrap_or(1.0);
                let (icw, ich) = (self.cell.w * fs, self.cell.h * fs);
                let clip_y0 = body_top;
                let clip_y1 = body_top + rows_now as f32 * ich;
                for b in &blocks {
                    blank_image_block(&mut composed, b);
                    let h = b.rows as f32 * ich;
                    // 가로는 3:1 까지만 벌린다. 박스를 pane 폭으로 두면
                    // 넓은 창에서 그림이 한가운데로 밀려(contain-fit 은 중앙
                    // 정렬) 글 흐름에서 떨어져 보인다. 스크린샷 대부분이
                    // 16:9(1.78) 라 이 안에 들어 왼쪽에서 시작한다.
                    let w = (h * 3.0).min(cols_now as f32 * icw);
                    inline_slots.push(InlineSlot {
                        key: format!("mdimg:{tab_pid}:{}", b.path),
                        path: b.path.clone(),
                        rect: (body_left, body_top + b.row as f32 * ich, w, h),
                        clip: (body_left, clip_y0, w, clip_y1 - clip_y0),
                        fit: InlineFit::Hug,
                        below: false,
                        previewable: true,
                    });
                }
            }
        }
        // `[Image #N]` 위에 멎은 커서. 셀 역산은 이 pane 의 원점·폰트배율로
        // 하고 행·열 범위로 잘라 낸다 — 옆 pane 위의 커서는 이 pane 의 셀
        // 범위를 넘어서므로 여기서 걸러진다. 참조 탐색은 커서가 이 pane 의
        // 셀 안에 있을 때만 돈다(그리드 전수 스캔이라 매 프레임 모든 pane
        // 에 돌릴 일이 아니다).
        // 게이트가 claude 여부가 아니라 **세션이 묶였나**인 이유: 그림은
        // 그 세션의 transcript 에만 있어서, sid 가 없으면 찾아 봐야 없다.
        if desktop_view && tip_hit.is_none() && self.pane_claude_sid.contains_key(id.as_str()) {
            let fs = pane_scales.get(id.as_str()).copied().unwrap_or(1.0);
            let (icw, ich) = (self.cell.w * fs, self.cell.h * fs);
            let (rx, ry) = (self.cursor_px.0 - body_left, self.cursor_px.1 - body_top);
            if rx >= 0.0 && ry >= 0.0 && icw > 0.0 && ich > 0.0 {
                let (cc, cr) = ((rx / icw) as usize, (ry / ich) as usize);
                if composed.get(cr).is_some_and(|row| cc < row.len()) {
                    if let Some(r) = find_image_refs(&composed)
                        .into_iter()
                        .find(|r| r.row == cr && (r.col0..=r.col1).contains(&cc))
                    {
                        tip_hit = Some((
                            id.clone(),
                            r.n,
                            (
                                body_left + r.col0 as f32 * icw,
                                body_top + r.row as f32 * ich,
                                (r.col1 - r.col0 + 1) as f32 * icw,
                                ich,
                            ),
                        ));
                    }
                }
            }
        }
        // agents 목록 뷰 판정. 목록 뷰면 아래 학생 스프라이트(배너·스피너·
        // standing)·본문 틴트를 모두 건너뛰고 KASA 조직 정체성(타이틀·
        // 테두리)만 준다.
        //
        // 화면 신호(`screen_is_agents_list`)가 정본이고 statusline 프사 슬롯
        // (U+FFFC) 유무는 보지 않는다. 세션 **안에서** `← for agents` 로 여는
        // 목록은 맨 아래 statusline 한 칸이 남아, 예전처럼 `!has_profile_slot`
        // 을 AND 로 걸면 화면 신호가 잡혀도 판정이 꺼졌다 → 학생 그림이 목록
        // 위에 그대로 그려져 내용을 덮었다(사용자 2026-08-20 「claude agents 치면
        // 사진이 내용을 다가려」).
        //
        // argv(`is_claude_agents`)는 화면 신호가 아직 안 그려진 프레임을 메우는
        // 폴백으로만 남는다. 이쪽엔 `!has_profile_slot` 이 여전히 필요하다 —
        // argv 는 목록에서 세션으로 **진입해도 그대로 agents** 라, 그 조건이
        // 없으면 대화 화면까지 관리 화면으로 오인해 학생 표시가 영영 안 돌아온다.
        let has_profile_slot = statusline_face.is_some()
            || composed.iter().any(|row| row.iter().any(|c| c.ch == '\u{fffc}'));
        // 피커 판정 셋이 함께 본다. 사이에 바뀌는 글자는 Codex 배너 제목과 지운 칸 하나뿐이라 피커 문구에 안 닿는다.
        let screen_text = ScreenText::of(&composed);
        let agents_view = screen_text.agents_list()
            || (!has_profile_slot
                && self
                    .pty
                    .get(id.as_str())
                    .map(|p| p.is_claude_agents())
                    .unwrap_or(false));
        if agents_view {
            agents_view_panes.insert(id.clone());
        }
        if agents_view && theme::character_appearance() {
            // 목록의 앱 로고는 세션에 배정된 캐릭터와 구별되어야 한다.
            let fs = pane_scales.get(id.as_str()).copied().unwrap_or(1.0);
            let scw = self.cell.w * fs;
            let sch = self.cell.h * fs;
            let logo_rows = CLAWD_ROWS;
            let logo_cols = ((logo_rows as f32 * sch / scw).round() as usize).max(3);
            // 로고는 클립 경로가 없어 완전 노출 배너만 쓴다 —
            // 스크롤로 잘린 배너는 헤더 앵커 폴백(원본 글리프 유지).
            let clawd = find_clawd_banners(&composed);
            let anchor = clawd
                .iter()
                .find(|&&(br, _)| br >= 0 && br as usize + CLAWD_ROWS <= composed.len())
                .map(|&(br, bc)| (br as usize, bc));
            let anchor = if let Some((br, bc)) = anchor {
                for row in composed[br..br + CLAWD_ROWS].iter_mut() {
                    for cell in row.iter_mut().skip(bc).take(CLAWD_COLS) {
                        *cell = GridCell::blank();
                    }
                }
                Some((br, bc))
            } else {
                find_agents_header_anchor(&composed, logo_cols)
            };
            if let Some((br, bc)) = anchor {
                kasa_logo_slots.push((
                    body_left + bc as f32 * scw,
                    body_top + br as f32 * sch,
                    logo_cols as f32 * scw,
                    logo_rows as f32 * sch,
                ));
            }
        }
        // Claude Code 시작 배너의 Clawd 아트 → 이 pane 학생의 도트로.
        // 학생 배정 pane(=claude 용도로 spawn된 pane)만 스캔한다.
        // 감지된 셀은 스냅샷에서 blank 처리해 자리를 비우고, 그
        // 자리에 도트 이미지를 queue한다 — 이미지 패스는 셀/chrome
        // 보다 먼저 그려지므로 비워진 셀 밑으로 도트가 보인다.
        // "터미널은 파싱만"(사용자): claude sessionId 바인딩 우선, 뷰 pane 은
        // 파싱 전 스폰 랜덤 미표시 — display_pane_char(chrome.rs)가 규칙 정본.
        let true_char = self.display_tab_char(&ws, &tab_pid);
        if let Some((name, slug)) = true_char
            .as_deref()
            .filter(|_| theme::character_appearance() && !agents_view && runs_claude)
            // **활성 밖까지**(`_any`) — 이 `if let` 이 프사·테두리·스피너 색을
            // 통째로 지고 있어서, 좁은 조회로 None 이 되면 다른 테마 학생으로
            // 바꾼 pane 은 그 셋이 전부 안 그려진다(2026-08-25: 다른 테마 로
            // 바꾼 %12 가 「미니맵 인포는 바뀌었는데 스피너·색은 앞 학생」이었다).
            .and_then(|n| theme::character_slug_any(n).map(|s| (n, s)))
        {
            // 같은 학생 pane 이 여럿이면(지정 스폰 중복 허용) 순번 변주색.
            //
            // 단 **연결이 끊겨 멈췄으면 빨강이 이긴다**. 학생색은 「누구의
            // 자리인가」를 말하지만 멈춘 자리에서 그건 급한 정보가 아니고,
            // 테두리·프사·스피너가 한 색을 쓰므로 여기 한 번만 덮으면 셋이
            // 함께 빨개진다(2026-08-26 지시).
            let stalled = self
                .pane_activity
                .get(id.as_str())
                .is_some_and(|a| a.stalled.is_some());
            let accent = if stalled {
                Some(theme::danger())
            } else {
                theme::character_accent_n(name, theme::character_ordinal(&ws.pane_character, &id))
            };
            let fs = pane_scales.get(id.as_str()).copied().unwrap_or(1.0);
            let scw = self.cell.w * fs;
            let sch = self.cell.h * fs;
            // 그림이 없는 학생은 배너를 건드리지 않는다 — 지운 뒤 못
            // 그리면 원래 있던 Clawd 배너까지 사라진다.
            // claude 의 Clawd 아트와 agy 의 Antigravity 로고는 모양도 크기도
            // 다르다. 어느 하네스로 떴는지 따지지 않고 둘 다 훑는다 — 화면에
            // 실제로 그려진 로고가 정본이고, 한 pane 에 둘이 함께 뜰 일은 없다.
            let banner_start = banner_slots.len();
            compose_student_banners(
                &mut composed,
                name,
                slug,
                accent,
                body_left,
                body_top,
                scw,
                sch,
                (desktop_view && agent_kind == Some(kasa_pty::AgentKind::Claude)
                    && term.is_some_and(|t| t.scroll_offset == 0 && !t.laid_out))
                    .then(|| &pane.tab_for_pid(&tab_pid).clawd_entrance),
                &mut banner_slots,
            );
            // codex 시작 패널: 세울 아트가 없어 이름표만 바꾼다. 도트 유무와
            // 무관하니 위 로고 루프 밖이고, codex pane 일 때만 훑는다 —
            // 배너와 달리 화면 전체를 봐야 해서 공짜가 아니다.
            if agent_kind == Some(kasa_pty::AgentKind::Codex) {
                let n = composed.len();
                replace_banner_title(&mut composed, 0, 0, 0, n, CODEX_TITLE, name, accent);
            }
            // 걷느냐·손 흔드느냐·서느냐는 판정(`agent_state`)이 정하고, 화면은 **자리**만
            // 준다. 스피너 글리프가 화면에 남아 있어도 상태가 아니면 안 걷고, 일하는 중인데
            // 스피너 자리를 못 찾으면 입력창 위 standing 자리에서 제자리 걸음이다 — 글 위에
            // 앉는 일이 없다(2026-09-17 「왜 저기서 걷고 있어」). 한 학생이 화면에 둘 서는
            // 일도 없다: 계획은 하나다.
            let scene_state = self.agent_state(id);
            // ① 입력창 위 standing 앵커 — statusline 표식(claude) → 채운 입력행(codex) →
            // agy 순. 표식 셀(U+FFFC)은 신호일 뿐이라 지운다(프사는 여기 안 그린다,
            // 2026-08-11). 자리표시자를 아예 없애면 agents 뷰 판정·stale statusline 복구·
            // 이 앵커가 한꺼번에 죽는다.
            let mut stand_anchor: Option<(usize, f32)> = None;
            if let Some((sr, _, _)) = statusline_face {
                stand_anchor = find_standing_anchor(&composed, sr, cols_now as usize);
                // `KASATERM_STUDENT_DEBUG=1` — 왜 학생이 안 서는지 앱이 직접 말한다.
                if student_debug() {
                    use std::sync::{Mutex, OnceLock};
                    static LAST: OnceLock<Mutex<std::time::Instant>> = OnceLock::new();
                    let last = LAST.get_or_init(|| Mutex::new(std::time::Instant::now()));
                    let mut g = last.lock().unwrap();
                    if g.elapsed() >= std::time::Duration::from_millis(1000) {
                        *g = std::time::Instant::now();
                        eprintln!(
                            "[student-debug] pane={id} slug={slug} face_row={sr} cols={cols_now} state={scene_state:?} spinner={} anchor={stand_anchor:?} rows={}",
                            find_claude_spinner(&composed).is_some(),
                            composed.len(),
                        );
                    }
                }
            }
            if stand_anchor.is_none() {
                stand_anchor = find_filled_standing_anchor(&composed, cols_now as usize);
            }
            // agy — 자리표시자도 채운 입력행도 없다. 마커가 ASCII `>` 라 공용 판정에서
            // 빠져 있어 statusline 자리만 「맨 아래 보더 다음 행」으로 잡아 준다.
            if stand_anchor.is_none() {
                stand_anchor = find_agy_standing_anchor(&composed, cols_now as usize);
            }
            // 배너 바로 밑이 입력창이면(대화 전, 입력창을 내릴 여백이 없을 때) 서 있을
            // 자리가 배너 도트 옆이 된다 — 같은 학생이 나란히 둘 선다(2026-09-25 스샷).
            // 배너의 도트가 이미 그 학생이니 서 있는 그림을 뺀다.
            if let Some((anchor, _)) = stand_anchor {
                let foot = body_top + (anchor + 1) as f32 * sch;
                let head = foot - crate::screenread::INPUT_STANDING_ROWS as f32 * sch;
                if banner_slots[banner_start..].iter().any(|banner| {
                    let (_, y, _, h) = banner.rect;
                    y < foot && y + h > head
                }) {
                    stand_anchor = None;
                }
            }
            // ② 자리 후보 — 상태가 허락할 때만 화면을 읽는다. 일하는 중이면 괄호 없는
            // 후보(`✢ Transmuting…`)와 박동 게이트 후보도 자리로 받는다.
            let spinner_hit = if !scene_state.is_busy() {
                None
            } else {
                find_claude_spinner(&composed).or_else(|| {
                    unconfirmed_spinner_row(&composed)
                        .map(|(r, c, _)| (r, c))
                        .or_else(|| {
                            self.pty
                                .get(tab_pid.as_str())
                                .is_some_and(|p| p.output_heartbeat_fresh())
                                .then(|| lenient_spinner_row(&composed))
                                .flatten()
                        })
                })
            };
            let prompt_hit = if scene_state.needs_you()
                && crate::input::rows_show_approval_prompt(&composed).is_some()
            {
                approval_anchor(&composed)
            } else {
                None
            };
            let plan = crate::screenread::sprite_plan(
                &scene_state,
                spinner_hit.is_some(),
                prompt_hit.is_some(),
                stand_anchor.is_some(),
                self.turn_done_panes.contains(&tab_pid),
                self.notify_flash_factor(&tab_pid).is_some(),
            );
            match plan {
                crate::screenread::SpritePlan::WalkAtSpinner => {
                    let Some((sr, sc)) = spinner_hit else { unreachable!() };
                    // 스피너 행 텍스트("Cerebrating… · esc to interrupt")를 학생 accent
                    // 색으로 — walk 도트 + 텍스트색이 함께 "이 학생이 작업 중"임을 말한다.
                    // 여기에 glow shimmer: accent 위로 밝은 밴드가 좌→우로 흐른다(claude
                    // code 의 반짝이는 텍스트). working 중엔 walk 애니 33ms 펌프가 재렌더를
                    // 이미 돌려 애니 비용이 추가로 들지 않는다.
                if let Some(a) = accent {
                    animated_cells = true;
                    let t = self.version_anim_start.elapsed().as_secs_f32();
                    let row = &composed[sr];
                    // glow/색은 동사 문구("Cerebrating…")까지만 — 뒤의
                    // "(esc to interrupt · N tokens)" 는 원래 dim 색을 둔다
                    // (사용자: 문구만 glow). 줄임표(…) 다음을 경계로, 없으면
                    // "(" 앞, 그것도 없으면 행 끝.
                    let end = crate::screenread::spinner_message_end(row)
                        .or_else(|| row.iter().position(|c| c.ch == '('))
                        .unwrap_or(row.len());
                    let first = row
                        .iter()
                        .take(end)
                        .position(|c| !matches!(c.ch, ' ' | '\0'))
                        .unwrap_or(0);
                    let lastc = row
                        .iter()
                        .take(end)
                        .rposition(|c| !matches!(c.ch, ' ' | '\0'))
                        .unwrap_or(first);
                    let glow = SpinnerGlow {
                        row: sr,
                        first,
                        span: lastc.saturating_sub(first).max(1) as f32,
                        accent: a,
                        cells: row.iter().take(end).enumerate()
                            .filter(|(_, c)| !matches!(c.ch, ' ' | '\0')).map(|(idx, _)| idx).collect(),
                    };
                    glow.paint(&mut composed, t);
                    spinner_glow = Some((glow, t));
                    // 꼬리("(49s · thinking some more…)")도 학생 색 언어로 —
                    // glow 는 여전히 문구까지만(사용자: 문구만 glow)이고, 꼬리는
                    // accent 를 테마 배경에 눕힌 차분한 톤. claude 가 제 주황을
                    // 남겨 두면 학생색 줄 한가운데 남의 색이 선다(2026-08-16
                    // 「almost done thinking 같은 거도 색 바꿔줘」).
                    let bg = theme::pane_bg();
                    let tail = crate::screenread::tint_toward(
                        [bg[0], bg[1], bg[2]],
                        [a[0], a[1], a[2], 255],
                        0.6,
                    );
                    for cell in composed[sr].iter_mut().skip(end) {
                        if matches!(cell.ch, ' ' | '\0') {
                            continue;
                        }
                        cell.fg = tail.clone();
                    }
                }
                // 스피너 글리프를 지우는 건 그 자리에 학생을 세울 수
                // 있을 때만. 못 세우면 도는 표시가 통째로 없어진다.
                    if student_has_sprite(slug, "walk") {
                        composed[sr][sc] = GridCell::blank();
                        let top_r = sr.saturating_sub(1);
                        spinner_slots.push((
                            slug,
                            (
                                body_left + sc as f32 * scw,
                                body_top + top_r as f32 * sch,
                                2.0 * scw,
                                (sr - top_r + 1) as f32 * sch,
                            ),
                        ));
                    }
                }
                crate::screenread::SpritePlan::WaveAtPrompt => {
                    // 질문 행 텍스트 끝 옆에서 폴짝("승인 기다려요!"). pane 우상단은 collab
                    // 승인 토스트(윈도우 우상단)와 겹쳐 프롬프트 자체에 앵커한다.
                    let Some((ar, ac)) = prompt_hit else { unreachable!() };
                    const DOT: f32 = 40.0;
                    if student_has_sprite(slug, "wave") {
                        let pane_w = cols_now as f32 * scw;
                        let pane_h = rows_now as f32 * sch;
                        let dot = DOT.min(pane_w).min(pane_h);
                        if dot >= scw.min(sch) {
                            let x = (body_left + (ac + 2) as f32 * scw)
                                .clamp(body_left, body_left + pane_w - dot);
                            let y = (body_top + (ar + 1) as f32 * sch - dot)
                                .clamp(body_top, body_top + pane_h - dot);
                            waiting_slots.push((slug, (x, y, dot, dot)));
                        }
                    }
                }
                crate::screenread::SpritePlan::WalkInPlace
                | crate::screenread::SpritePlan::WaveInPlace
                | crate::screenread::SpritePlan::Stand(_) => {
                    let motion = plan.motion();
                    if let Some((anchor, left_c)) = stand_anchor {
                        if student_has_sprite(slug, motion) {
                            standing_slots.push((
                                slug,
                                motion,
                                standing_slot_rect(
                                    anchor,
                                    left_c,
                                    rows_now,
                                    (body_left, body_top),
                                    (scw, sch),
                                ),
                            ));
                        }
                    }
                }
                crate::screenread::SpritePlan::None => {}
            }
        }
        // 학생 accent 는 입력박스 보더·@배지 도색에만(사용자 2026-07-18:
        // 응답 본문·"Reading 1 file" 상태줄까지 학생색이면 헷갈린다 —
        // 출력 글자는 테마 기본 fg. 옛 본문 틴트 폐기). 게이트는 pane
        // 테두리와 동일: 배정 캐릭터 + claude 가 foreground 일 때만
        // (active_process_name=="claude", 500ms 캐시 — 순정 셸 오염
        // 방지, 사용자 실사고). agents 목록 뷰는 중립.
        // resume 피커(claude 시스템 UI)는 `╭─╮ Search ╰─╯` 박스가 pane
        // 입력박스로 오인돼 학생 accent 후처리가 오발동한다(사용자: 빈 초록
        // 사각형). agents 목록 뷰처럼 학생 accent·세션 제목 인레이를 끈다.
        let resume_picker = screen_text.resume_picker();
        // AskUserQuestion picker 도 `❯ 1. …` 옵션줄 + 하단 힌트 박스가
        // 입력박스로 오인돼 accent 사각형이 남는다(사용자: "question 이나
        // resume" 둘 다). team member/bg 세션 입력박스는 @칩 대신 세션
        // 제목이 상단보더에 와서 @칩 게이트론 못 가른다 → 화면 시그니처
        // ("Chat about this" 등)로 감지해 resume 와 동일하게 accent 를 끈다.
        let ask_picker = screen_text.ask_picker();
        let system_panel = agents_view || resume_picker || ask_picker
            || term.is_some_and(|source| crate::screenread::command_panel_top(&source.cells).is_some());
        let prompt_accent = active_prompt_accent(
            agent_kind,
            system_panel,
            // 로컬·원격 공통 harness 판정으로 관문을 지킨다. `pane.character` 는 pane 단위라 탭이
            // 둘이면 마지막 출력 탭이 이겨, 접힌 `true_char` 와 색이 갈렸다.
            true_char
                .as_deref()
                .and_then(|n| {
                    theme::character_accent_n(
                        n,
                        theme::character_ordinal(&ws.pane_character, &tab_pid),
                    )
                }),
        );
        // ` ultracode ` 배지는 지운다 — 모드는 입력박스 글로우가 이미
        // 말하므로 글자는 중복이고, 그 자리는 /rename 세션명 자리라 이름이
        // 바뀐 것처럼 읽힌다(2026-08-12 지적 「/rename 그자리에 ultracode
        // 써진다」). find_titled_rule 보다 먼저 — 지운 뒤엔 순수 rule 이다.
        erase_ultracode_badge(&mut composed);
        // claude 자리의 세션 이름 배지 — `/rename` 전에도. codex 배지(아래)와 뜻은
        // 같은데 자리가 다르다: claude 는 위보더 우측 끝, claude 가 /rename 뒤 스스로
        // 그리는 그 자리다. 아웃라인(find_titled_rule)이 진짜 /rename 이름과 똑같이
        // 두르도록 그보다 먼저 심는다. 이름은 명부(`~/.claude/sessions`)의 세션
        // 이름 — 사람이 `/rename` 으로 붙였든 부팅 때 자동으로 붙었든 claude 가
        // 남에게 말하는 자기 이름이다. 헤더 제목과는 겹이 다르다(2026-09-14 결정:
        // 헤더 = 캐릭터 + pane 번호 + 작업명, 세션 이름 = 입력박스 보더 우측).
        // 피커 화면은 입력박스 오탐이 있어 accent 와 같은 조건으로 끈다.
        if !system_panel
            && agent_kind == Some(kasa_pty::AgentKind::Claude)
        {
            // 부팅 때 자동으로 붙는 세션 **주소**(`kasa_niji-p11-9oc` 꼴)는 안 띄운다 — 2026-09-14
            // 「자동으로 붙는 거 아예 없애도 돼」로 헤더에서 걷은 것이 여기로 되돌아와 있었다
            // (2026-09-17 지적). 사람이 `/rename` 으로 붙인 이름만 배지가 된다.
            if let Some(name) = self
                .pane_claude_sid
                .get(&tab_pid)
                .and_then(|sid| peer_name_by_sid(sid))
                .filter(|name| !label_is_roster_agent(name))
            {
                overlay_claude_session_label(
                    &mut composed,
                    &name,
                    prompt_accent.unwrap_or_else(|| theme::accent()),
                );
            }
        }
        // /rename 세션명 아웃라인 — claude 입력박스 위 "── 세션명 ──" 구분선의
        // 이름 텍스트 섬을 찾아 그 셀 범위를 rename/학생 색 사각 테두리로 두른다
        // (사용자). 순수 '─' rule·statusline·입력행은 걸러진다. 테두리 패스에서 소비.
        if let Some((tr, c0, c1)) = find_titled_rule(&composed) {
            let fs = pane_scales.get(id.as_str()).copied().unwrap_or(1.0);
            let scw = self.cell.w * fs;
            let sch = self.cell.h * fs;
            // 가로는 셀 경계 딱 맞게(대시와 안 겹침, 이름 양옆 공백이 패딩 역할),
            // 세로만 살짝 여백.
            let pad_x = 0.0;
            let pad_y = 2.0;
            let col = pane
                .color
                .or_else(|| {
                    // `true_char` 하나만 쓴다. `pane.character` 폴백이 있던
                    // 동안 둘이 어긋났다 — 그 필드는 pane 단위라 탭이 둘이면
                    // **마지막에 출력한 탭**이 이기고, 게다가 관문을 안 지난
                    // 날것이라(session.rs 가 매 업데이트 복사) 셸 pane 에도
                    // 색이 둘렸다(2026-08-22).
                    true_char.as_deref().and_then(|n| {
                        theme::character_accent_n(
                            n,
                            theme::character_ordinal(&ws.pane_character, &tab_pid),
                        )
                    })
                })
                .unwrap_or_else(theme::border);
            // ultracode pane 은 이 테두리도 입력박스 보더와 같은 위상으로
            // 숨쉰다(2026-08-17 「리네임되는 부분 테두리도 같이 숨쉬기되게」).
            let col = if self.pane_ultracode.contains(&tab_pid) {
                unrepeatable_animation = true;
                ultracode_breath(Some(col), self.version_anim_start.elapsed().as_secs_f32())
            } else {
                col
            };
            title_outline_slots.push((
                body_left + c0 as f32 * scw - pad_x,
                body_top + tr as f32 * sch - pad_y,
                (c1 - c0 + 1) as f32 * scw + pad_x * 2.0,
                sch + pad_y * 2.0,
                col,
            ));
        }
        // /resume 피커 학생 프사 — 스위퍼(resume_visibility)가 세션 행
        // 설명줄 끝에 스탬프한 ` · #학생이름` 태그를 지우고 그 자리에
        // 프사(bust)를 얹는다(사용자: 이름 말고 프사). 세션 행 아래는
        // 구분 빈 줄이라 2행 키로 아래로 내려 그린다. pane 학생과
        // 무관하게 행마다 태그된 학생의 얼굴 — profile_slots(statusline
        // 프사와 같은 이미지 패스)로 소비된다.
        {
            let fs = pane_scales.get(id.as_str()).copied().unwrap_or(1.0);
            let scw = self.cell.w * fs;
            let sch = self.cell.h * fs;
            let rows_n = composed.len();
            let mut faces = 0usize;
            for r in 0..rows_n {
                if faces >= 40 {
                    break; // 폭주 방어 — 화면에 이보다 많을 수 없다
                }
                let Some((c0, end, tag_slug)) = picker_student_tag(&composed[r]) else {
                    continue;
                };
                for cell in composed[r][c0..=end].iter_mut() {
                    *cell = GridCell::blank();
                }
                let row_w = composed[r].len() as f32 * scw;
                let face_w = 4.0 * scw;
                let face_h = 2.0 * sch;
                let x = (body_left + c0 as f32 * scw)
                    .min(body_left + row_w - face_w)
                    .max(body_left);
                // 바닥 정렬(statusline 프사 공식) — 얼굴 발을 설명줄
                // 바닥에 붙이고 위(제목행 끝자락)로 서게. 아래로 내리면
                // 구분 빈 줄에 매달려 다음 세션 것처럼 보인다(사용자).
                let y = (body_top + (r + 1) as f32 * sch - face_h).max(body_top);
                profile_slots.push((tag_slug, (x, y, face_w, face_h)));
                faces += 1;
            }
        }
        // agents 목록 뷰(claude agents 피커)의 세션 행에 캐릭터 칩 — resume
        // 피커의 `· #학생` 태그가 없어, 캐시된 세션 name→sid→캐릭터로 역추적
        // 한다(요이 청사진). 각 행의 실제 텍스트에서 캐시 name 을 substring
        // 검색해 세션 행을 식별(그룹 헤더·빈 줄은 매칭 안 됨), 동명세션은 캐시
        // 에서 이미 드롭돼 스킵된다. 얼굴은 name 시작 셀 왼쪽(마커 자리)에 얹어
        // 세션명은 가리지 않는다. 긴 이름이 …로 잘린 행은 매칭 실패로 스킵.
        if agents_view && theme::character_appearance() {
            let name_sids = crate::socket::agents_name_sids_cached();
            if !name_sids.is_empty() {
                let fs = pane_scales.get(id.as_str()).copied().unwrap_or(1.0);
                let scw = self.cell.w * fs;
                let sch = self.cell.h * fs;
                let mut faces = 0usize;
                'agents_rows: for r in 0..composed.len() {
                    if faces >= 40 {
                        break;
                    }
                    let (text, cols) = row_text_cells(&composed[r]);
                    let text_chars: Vec<char> = text.chars().collect();
                    for (name, sid) in &name_sids {
                        let name_chars: Vec<char> = name.chars().collect();
                        if name_chars.len() < 2 || name_chars.len() > text_chars.len() {
                            continue;
                        }
                        let Some(cpos) = text_chars
                            .windows(name_chars.len())
                            .position(|w| w == name_chars.as_slice())
                        else {
                            continue;
                        };
                        let Some(slug) = kasa_characters::character::session_character(sid)
                            .and_then(|c| student_face_slug(&c))
                        else {
                            continue;
                        };
                        let cell_col = cols[cpos];
                        // 이름 왼쪽 여백(불릿·공백)을 지우고 그 자리에 얼굴 —
                        // 세션명 첫 글자와 겹치지 않게 얼굴 오른끝을 이름 시작에
                        // 맞춘다(여백이 좁으면 body_left 로 클램프).
                        let row_len = composed[r].len();
                        for cell in composed[r][..cell_col.min(row_len)].iter_mut() {
                            *cell = GridCell::blank();
                        }
                        // 정사각(누끼 bust 96×96 왜곡 방지). 얼굴은 이름 왼쪽
                        // 여백(불릿·공백)에만 앉혀 세션명을 안 가린다 — 변은
                        // 여백폭에 맞추되(최대 2행) 이름 시작을 넘지 않는다.
                        // 밀집 단행이라 세로는 행 중앙 정렬(투명 여백만 이웃 행에).
                        let name_x = body_left + cell_col as f32 * scw;
                        let side = (name_x - body_left).min(2.0 * sch).max(sch);
                        let x = body_left;
                        let y = (body_top + r as f32 * sch + (sch - side) / 2.0).max(body_top);
                        profile_slots.push((slug, (x, y, side, side)));
                        faces += 1;
                        continue 'agents_rows;
                    }
                }
            }
        }
        // 머리가 화면 위로 밀려난 말. 전체 화면 에이전트는 스크롤을 스스로 해서 아래의 스크롤백 되짚기로는 머리를 못 찾는다.
        let carried = runs_claude.then(|| carried_band(&composed, &foreground)).flatten();
        let carried_from = carried.as_ref().and_then(|carried| {
            let rows = &composed[..carried.rows];
            let record = self.socket_backend.as_ref().and_then(|backend| backend.bound_record(&tab_pid));
            let mut memories = self.tell_memory.borrow_mut();
            memories.retain(|tab, _| self.pty.contains_key(tab));
            let memory = memories.entry(tab_pid.clone()).or_default();
            match memory.sender(rows, record.as_deref())? {
                crate::tell_memory::Sender::Character(name) => {
                    let accent = student_face_slug(&name).and_then(|_| theme::character_accent_any(&name))?;
                    memory.remember(rows, &name);
                    Some(accent)
                }
                crate::tell_memory::Sender::Person => None,
            }
        });
        if let (Some(carried), Some(accent)) = (&carried, carried_from) {
            restyle_carried_tell(&mut composed, &foreground, Some(&carried.band), accent);
        }
        // 접힌 팀메시지("› Message from @이름", verbose OFF) — 보낸 학생
        // 색으로 "@ 이름❯ 본문…" 인라인 전개(사용자: verbose 안 켜고도
        // 읽고 싶다. 클로드코드에 팀메시지만 펼치는 설정은 없음 —
        // verbosity 카테고리는 bash/agent/todo 뿐이라 그리드 재작성으로).
        // 본문은 이 pane transcript tail 의 <teammate-message> 태그에서.
        // 그리드는 reflow 불가라 접힌 줄 아래 빈 여백(blank_run)에만 다줄
        // 전개 — 최신 메시지(하단, 빈 공간 큼)일수록 더 많이 보인다.
        {
            let msg_path = self.pane_claude_sid.get(id.as_str()).and_then(|sid| {
                let cwd = self
                    .pane_view_cwd
                    .get(id.as_str())
                    .or_else(|| self.pane_cwd_cache.get(id.as_str()))?;
                crate::socket::project_jsonl(cwd, sid)
            });
            // 긴 팀메시지를 스크롤하면 헤더가 화면 위로 나가 아래 본문이
            // 무테마로 남는다(2026-08-24 사용자 스샷: 「위에는 적용되는데
            // 밑에는 sm인지 모르니까 적용안되는데」). 화면 첫 행이 wrap
            // 연속이면 스크롤백을 올려다 헤더를 찾아 같은 색으로 잇는다.
            // runs_claude 게이트: 셸 pane 의 들여쓴 출력(로그 등)이 첫 행에
            // 걸릴 때마다 스크롤백을 읽는 낭비·오탐을 막는다.
            if runs_claude && carried_from.is_none()
                && (composed.first().is_some_and(|r| tell_wrap_continuation(r))
                    || (!composed.is_empty() && msg_paragraph_gap(&composed, 0)))
            {
                let above = self
                    .pty
                    .get(tab_pid.as_str())
                    .map(|p| {
                        if desktop_view {
                            p.rows_above(240)
                        } else {
                            p.rows_above_live(240)
                        }
                    })
                    .unwrap_or_default();
                let accent = match carried_message_header(&above) {
                    Some(CarriedHeader::Tell(name, band)) => {
                        if let Some(accent) = student_face_slug(&name).and_then(|_| theme::character_accent_any(&name)) {
                            restyle_carried_tell(&mut composed, &foreground, band.as_ref(), accent);
                        }
                        None
                    }
                    Some(CarriedHeader::Native(label)) => {
                        // 인정 규칙은 화면 안 헤더와 동일 — transcript 최신
                        // 태그와 라벨 대조, 아니면 로스터 agent 이름꼴만.
                        let msg = msg_path
                            .as_deref()
                            .and_then(|p| latest_teammate_msg(p, PEER_LABEL));
                        let norm = |s: &str| -> String {
                            s.chars().filter(|c| !c.is_whitespace()).collect()
                        };
                        let label_hit = msg.as_ref().is_some_and(|m| {
                            m.from_label.as_deref().map(&norm) == Some(norm(&label))
                                || m.from_pid.as_deref().map(&norm) == Some(norm(&label))
                        });
                        // 세 번째 관문: 라벨이 사람이 붙인 pane 이름인 경우
                        // (`@ diff❯`) — 명부에 그 이름의 세션이 하나뿐이면 인정.
                        let named = !label_hit
                            && !label_is_roster_agent(&label)
                            && peer_character_by_label(&label, &self.pane_claude_sid, &ws)
                                .is_some();
                        (label_hit || label_is_roster_agent(&label) || named).then(|| {
                            native_sender_accent(
                                &label,
                                label_hit,
                                msg.as_ref(),
                                &self.pane_claude_sid,
                                &ws,
                            )
                            .1
                        })
                    }
                    None => None,
                };
                if let Some(accent) = accent {
                    let mut r = 0;
                    while r < composed.len() {
                        if tell_wrap_continuation(&composed[r]) {
                            foreground.tint_row(r, &mut composed[r], accent);
                            r += 1;
                        } else if msg_paragraph_gap(&composed, r) {
                            r += 1;
                        } else {
                            break;
                        }
                    }
                }
            }
            for r in 0..composed.len() {
                let cols = foreground.prefix_end(r, composed[r].len());
                let Some((c0, _count, sender)) = teammate_collapsed_line(&composed[r][..cols]) else {
                    continue;
                };
                let msg = msg_path
                    .as_deref()
                    .and_then(|p| latest_teammate_msg(p, &sender));
                // 화면에 `@peer` 로 떴어도 태그에서 진짜 발신자를 찾았으면 그것으로
                // 그린다 — 이름이 바뀌어야 아래 색·프사·전개가 전부 걸린다.
                let sender = msg
                    .as_ref()
                    .and_then(|m| m.sender.clone())
                    .unwrap_or(sender);
                // 그 이름으로도 학생을 못 찾으면 **세션 id 로 pane 을 되짚는다.**
                // 명부의 이름은 세션 제목이라 자동 요약에 덮인다 — 실측으로
                // 니지 pane 은 `mcp, skill사이드바` 였고, 로스터가 아는 글자가
                // 하나도 없어 색도 프사도 안 걸렸다(사용자 2026-08-11: "sm테마는 왜
                // 안됐어"). 앞서 이름 파싱을 고친 것은 이름에 슬러그가 들어 있을
                // 때만 듣는 반쪽이었다. pane 을 되짚으면 제목이 뭐로 바뀌든 맞는다.
                //
                // ⚠️ `pane_character_if_known` 을 부르면 안 된다 — 그 안에서
                // `ws` 를 다시 잠그는데 여기는 이미 그 락 안(557~1788)이라
                // 재진입 데드락이다. 들고 있는 `ws` 를 그대로 쓴다.
                let sender = if teammate_sender_slug(&sender).is_some() {
                    sender
                } else {
                    msg.as_ref()
                        .and_then(|m| m.peer_sid.as_deref())
                        .and_then(|sid| {
                            self.pane_claude_sid
                                .iter()
                                .find(|(_, s)| s.as_str() == sid)
                                .map(|(p, _)| ws.active_tab_pid(p))
                        })
                        .and_then(|key| ws.pane_character.get(&key).cloned())
                        // 발신 프로세스가 죽으면 소켓 명부 파일이 사라져
                        // peer_sid 를 영영 못 얻는다(재시작 전에 온 메시지,
                        // 2026-08-31 실측: 명부에 2386.json 없음). 그때는
                        // **이름**으로 살아 있는 같은 이름 세션을 되짚는다
                        // — 같은 대화가 --resume 으로 살아 있으면 sid 가
                        // 같아 맞는 학생이 나온다. 태그 원문 라벨(공백판)
                        // 이 정확하고, 화면 이름은 하이픈판이라 둘 다 민다.
                        .or_else(|| {
                            let by_label =
                                |l: &str| peer_character_by_label(l, &self.pane_claude_sid, &ws);
                            msg.as_ref()
                                .and_then(|m| m.from_label.as_deref())
                                .and_then(by_label)
                                .or_else(|| by_label(&sender))
                                .or_else(|| by_label(&sender.replace('-', " ")))
                        })
                        .unwrap_or(sender)
                };
                let accent =
                    teammate_sender_accent(&sender, msg.as_ref().and_then(|m| m.color.as_deref()));
                // 접힌 줄이 다음 행들로 감겨 넘어간 꼬리 — 첫 행만 재작성하면
                // 원문 회색 잔해가 남는다(2026-08-31 스샷). 본문을 다시 그릴
                // 수 있으면 꼬리를 지워 전개 공간으로 넘기고(blank_run 이
                // 흡수한다), 본문이 없으면 색이라도 잇는다.
                if cols < composed[r].len() {
                    foreground.tint_row(r, &mut composed[r], accent);
                    continue;
                }
                let tail = collapsed_wrap_tail(&composed, r);
                for t in 0..tail {
                    let index = r + 1 + t;
                    let cols = foreground.prefix_end(index, composed[index].len());
                    let row = &mut composed[index][..cols];
                    if msg.is_some() {
                        for c in row.iter_mut() {
                            c.ch = ' ';
                        }
                    } else {
                        tint_row(row, accent);
                    }
                }
                let face_col = expand_teammate_message(
                    &mut composed,
                    r,
                    c0,
                    &sender,
                    msg.as_ref().map(|m| m.body.as_str()),
                    accent,
                );
                // 발신 학생 프사 — tell 과 같은 이미지 패스·같은 자리(첫 줄
                // 왼쪽 여백 2칸). 셀이 세로 2:1 이라 2칸×1행이 정사각.
                if let (Some(fc), Some(slug)) = (
                    face_col,
                    teammate_sender_slug(&sender).filter(|s| face_ready(s)),
                ) {
                    let fs = pane_scales.get(id.as_str()).copied().unwrap_or(1.0);
                    let scw = self.cell.w * fs;
                    let sch = self.cell.h * fs;
                    let face_w = TELL_FACE_COLS as f32 * scw;
                    let face_h = sch;
                    let x = body_left + fc as f32 * scw;
                    let y = body_top + r as f32 * sch;
                    profile_slots.push((slug, (x, y, face_w, face_h)));
                }
            }
            // claude v2.1.228 은 처리 끝난 팀메시지를 접힌 줄이 아니라
            // `@ <발신 라벨>❯` + 들여쓴 본문으로 **펼쳐서** 그린다 — 위
            // 접힌 줄 탐지가 영영 안 걸리는 형태다(2026-08-12, 사용자 스샷).
            // 화면 라벨이 transcript 태그의 from_label 과 일치할 때만
            // 남의 메시지로 인정한다 — 사용자가 직접 친 `@ …❯` 보호.
            for r in 0..composed.len() {
                let cols = foreground.prefix_end(r, composed[r].len());
                let Some((c0, qcol, label)) = peer_native_header_line(&composed[r][..cols]) else {
                    continue;
                };
                let msg = msg_path
                    .as_deref()
                    .and_then(|p| latest_teammate_msg(p, PEER_LABEL));
                // 와이드 글리프 스페이서가 공백으로 섞이므로 공백 무시 대조.
                let norm =
                    |s: &str| -> String { s.chars().filter(|c| !c.is_whitespace()).collect() };
                // from-name 은 발신 세션에 제목이 없으면 통째로 빠진다(신생
                // pane 첫 메시지, 2026-08-12 실측) — 그때 claude 는 소켓
                // pid 를 라벨로 그리므로(`@ 12889❯`) pid 대조를 함께 받는다.
                let label_hit = msg.as_ref().is_some_and(|m| {
                    m.from_label.as_deref().map(&norm) == Some(norm(&label))
                        || m.from_pid.as_deref().map(&norm) == Some(norm(&label))
                });
                // 대조되는 것은 **최신 메시지 하나**뿐이라, 스크롤백의 옛
                // 메시지·tail(256KB) 밖 메시지는 대조가 영영 안 된다 — 라벨이
                // 로스터 학생의 agent 이름꼴이면 그것만으로 남의 메시지로
                // 인정한다(2026-08-20 사용자 스샷: dismiss 된 아사히의 메시지가
                // 무테마로 남았다).
                // 라벨이 사람이 붙인 pane 이름이어도(`@ diff❯`) 명부에 그
                // 이름의 세션이 하나면 남의 메시지로 인정한다 — 지침이 pane
                // 마다 일감 이름을 붙이라고 시키므로 이 모양이 기본에 가깝다.
                if !label_hit
                    && !label_is_roster_agent(&label)
                    && peer_character_by_label(&label, &self.pane_claude_sid, &ws).is_none()
                {
                    continue;
                }
                // 발신자·색 해석은 헤더가 스크롤로 밀려난 이어칠하기(위
                // carried 블록)와 공유 — 접힌 경로와 같은 되짚기 규칙
                // (⚠️pane_character_if_known 금지, 위 주석).
                let (sender, accent) = native_sender_accent(
                    &label,
                    label_hit,
                    msg.as_ref(),
                    &self.pane_claude_sid,
                    &ws,
                );
                let slug = teammate_sender_slug(&sender);
                // 학생을 알면 긴 발신 라벨을 이름으로 갈아끼운다 — 라벨은
                // 발신 세션의 자동 제목이라 「sendmessage로 7유저에게…」 같은
                // 소음이다. 표시는 한글 이름으로(agent 명 "kasa_tsuyu-p1-qpo" 를
                // 그대로 쓰면 로마자 꼬리표가 남는다). 못 찾으면 원문 유지(색만).
                if let Some(slug) = slug {
                    let display = theme::slug_character_any(slug).unwrap_or(&sender);
                    restyle_peer_native_header(&mut composed[r][..cols], c0, qcol, display, accent);
                }
                foreground.tint_row(r, &mut composed[r], accent);
                let mut rr = r + 1;
                let mut face_row: Option<usize> = None;
                while rr < composed.len() {
                    if tell_wrap_continuation(&composed[rr]) {
                        face_row.get_or_insert(rr);
                        foreground.tint_row(rr, &mut composed[rr], accent);
                        rr += 1;
                    } else if msg_paragraph_gap(&composed, rr) {
                        rr += 1;
                    } else {
                        break;
                    }
                }
                // 프사 — tell 과 같은 관례: 본문 행 왼쪽 여백(들여쓰기 2칸)에
                // 본문과 같은 행으로. 본문이 없으면(헤더뿐) 포기하고 색만.
                // 게이트는 **프사 자리에서만** — 위 이름 표시는 그림이 없어도
                // 되어야 한다(모르는 사람 취급이 되면 라벨이 소음으로 남는다).
                if let (Some(fr), Some(slug)) = (face_row, slug.filter(|s| face_ready(s))) {
                    let fs = pane_scales.get(id.as_str()).copied().unwrap_or(1.0);
                    let scw = self.cell.w * fs;
                    let sch = self.cell.h * fs;
                    profile_slots.push((
                        slug,
                        (
                            body_left,
                            body_top + fr as f32 * sch,
                            TELL_FACE_COLS as f32 * scw,
                            sch,
                        ),
                    ));
                }
            }
        }
        {
            let fs = pane_scales.get(id.as_str()).copied().unwrap_or(1.0);
            let scw = self.cell.w * fs;
            let sch = self.cell.h * fs;
            let shown = restyle_tell_messages(&mut composed, &foreground);
            if !shown.is_empty() {
                let mut memories = self.tell_memory.borrow_mut();
                let memory = memories.entry(tab_pid.clone()).or_default();
                for tell in &shown {
                    memory.remember(&composed[tell.body.clone()], &tell.name);
                }
            }
            for (r, (col, slug)) in shown.into_iter().filter_map(|tell| Some((tell.head, tell.face?))) {
                profile_slots.push((slug, (
                    body_left + col as f32 * scw,
                    body_top + r as f32 * sch,
                    TELL_FACE_COLS as f32 * scw,
                    sch,
                )));
            }
        }
        // 학생 완료 보고 줄(`[완료] 아사히(%4) — …`, socket.rs pane_done
        // 주입)도 보고한 학생색으로 — 어느 학생의 보고인지 색으로 읽힌다
        // (사용자 2026-08-20 「이왕하는거면 학생테마에 맞게 색상 다 해」).
        // 캐릭터를 모르는 옛 형식(`[완료] %4(%4)`)은 원색 유지 — 엉뚱한
        // 색보다 낫다. 반면 **이름은 아는데 명부만 다른** 경우(테마를 바꾼
        // 뒤 옛 이름 pane 의 보고)는 그 이름의 색이 실재하므로 합집합으로
        // 찾아 칠한다 — 그쪽까지 원색으로 두면 색이 곧 학생이라는 규칙이
        // 화면 절반에서만 성립한다.
        {
            let mut r = 0;
            while r < composed.len() {
                let accent =
                    done_report_line(&composed[r][..foreground.prefix_end(r, composed[r].len())])
                        .and_then(|n| theme::character_accent_any(&n));
                let Some(accent) = accent else {
                    r += 1;
                    continue;
                };
                foreground.tint_row(r, &mut composed[r], accent);
                r += 1;
                while r < composed.len() && tell_wrap_continuation(&composed[r]) {
                    foreground.tint_row(r, &mut composed[r], accent);
                    r += 1;
                }
            }
        }
        // ultracode 는 학생 배정과 무관한 pane 상태다 — 학생 accent 게이트
        // (Some 일 때만 칠함) 안쪽에 두면 미배정 pane 은 마커가 있어도 영영
        // 안 칠해진다(2026-08-12 조사). 피커 게이트는 prompt_accent 와 같은
        // 조건을 그대로 쓴다 — resume/ask 피커 오탐 방지 유지.
        let ultra = self.pane_ultracode.contains(&tab_pid)
            && !system_panel
            && agent_kind.is_some();
        if ultra {
            animated_cells = true;
            unrepeatable_animation = true;
            let t = self.version_anim_start.elapsed().as_secs_f32();
            // 학생색 ↔ 보라 **순환** 숨쉬기(2026-08-17 「학생색 유지되면서
            // 순환하는 형식으로」 — 통보라 숨쉬기는 누구 pane 인지 잃어서
            // 이상했다). 골에서는 학생색 그대로, 마루에서 보라로 씻겼다가
            // 돌아온다. 「ultracode」 라벨은 상시고(깜빡임 반려, 2026-08-17)
            // 색만 보더와 함께 숨쉰다. 라벨 심기가 페인트보다 먼저다 —
            // 글자를 먼저 놓아야 style_prompt_box 가 같은 색을 입혀 준다.
            overlay_ultracode_label(&mut composed);
            style_prompt_box(&mut composed, ultracode_breath(prompt_accent, t));
        } else if let Some(accent) = prompt_accent {
            style_prompt_box(&mut composed, accent);
            // 칩 제거는 위 `runs_claude` 블록에서 이미 끝났다 — 여기서 한 번
        }
        // codex 자리의 세션 이름 배지. claude 는 CLI 가 /rename 뒤 스스로 위보더
        // 우측에 그리고(그 전에는 위의 claude 배지가 채운다) codex 는 안 그려서,
        // 화면만 보고는 무슨 일을 하는 자리인지 알 수가 없었다(2026-09-05 지적).
        // 피커 화면은 입력박스 오탐이 있어 accent 와 같은 조건으로 끈다.
        //
        // **핀이 선 제목만** 쓴다 — OSC 로 들어온 폴더 이름을 배지로 띄우면
        // 창마다 「kasaterm」 이 반복될 뿐이다. 핀은 사람의 개명이나 스캔이
        // 찾은 이름(`sync_codex_titles`)에만 선다.
        if !system_panel
            && agent_kind == Some(kasa_pty::AgentKind::Codex)
        {
            let remote = kasa_remote::remote::cached_pane(&tab_pid);
            if let Some(name) = codex_session_label(
                pane.title_pinned.then(|| pane.title.as_deref()).flatten(), remote.as_ref(),
            ) {
                overlay_codex_session_label(
                    &mut composed,
                    &name,
                    prompt_accent.unwrap_or_else(|| theme::accent()),
                );
            }
        }
        // 내가 친 프롬프트 띠 재도색 — claude 테마의 전폭 띠(라이트=씻긴
        // 회백, 다크=흰 띠)를 kasaterm 테마·학생색으로(2026-08-15 지시
        // 「색상이랑 디자인 바꾸자」). 디자인: 띠는 본문 폭까지만(전폭
        // 꼬리는 기본 배경으로), 바탕은 학생 accent 를 테마 배경에 살짝
        // 섞은 톤, `❯` 는 accent 원색. 픽커/목록 화면은 선택 강조가
        // (`❯`+배경) 오탐되므로 통째로 건너뛴다.
        if !system_panel {
            let accent = prompt_accent.unwrap_or_else(|| theme::accent());
            let fill = message_fill(accent);
            if let Some(carried) = carried.as_ref().filter(|c| c.closed && carried_from.is_none() && agent_kind == Some(kasa_pty::AgentKind::Codex)) {
                restyle_carried_prompt(&mut composed, &foreground, carried, accent);
            }
            restyle_codex_prompt_bands(&mut composed, &foreground, accent);
            let mut r = 0;
            while r < composed.len() {
                let Some(band) = user_prompt_band(&composed[r]) else {
                    r += 1;
                    continue;
                };
                loop {
                    restyle_user_prompt_row(&mut composed[r], &fill, accent);
                    r += 1;
                    if r >= composed.len() || band_bg(&composed[r]).as_ref() != Some(&band) {
                        break;
                    }
                }
            }
        }
        // 원본 TUI 팝오버가 본문 후처리와 학생 그림에 덮이면 승인·알림 글자가 훼손된다.
        let cell = (self.cell.w * font_scale, self.cell.h * font_scale);
        let mut visible = |rect| {
            if foreground.overlaps(rect, (body_left, body_top), cell) {
                foreground.restore_art(&mut composed, rect, (body_left, body_top), cell);
                false
            } else {
                true
            }
        };
        banner_slots.retain(|banner| visible(banner.rect));
        if banner_slots.iter().any(|banner| banner.walking_ms.is_some()) {
            animated_cells = true;
            unrepeatable_animation = true;
        }
        spinner_slots.retain(|(_, rect)| visible(*rect));
        waiting_slots.retain(|(_, rect)| !foreground.overlaps(*rect, (body_left, body_top), cell));
        standing_slots.retain(|(_, _, rect)| !foreground.overlaps(*rect, (body_left, body_top), cell));
        profile_slots.retain(|(_, rect)| visible(*rect));
        kasa_logo_slots.retain(|rect| visible(*rect));
        status_model_icons.retain(|slot| visible(slot.image_rect()));
        title_outline_slots.retain(|&(x, y, w, h, _)| !foreground.overlaps((x, y, w, h), (body_left, body_top), cell));
        foreground.restore(&mut composed);
        crate::links::restyle_web_suffixes(&mut composed);
        let spinner_glow = spinner_glow.map(|(mut glow, t)| {
            glow.settle(&composed, t);
            glow
        });
        TerminalComposition {
            preedit_cursor,
            animated_cells,
            spinner_glow,
            unrepeatable_animation,
            rows: Arc::new(composed),
            banner_slots,
            spinner_slots,
            waiting_slots,
            standing_slots,
            profile_slots,
            inline_slots,
            kasa_logo_slots,
            title_outline_slots,
            status_model_icons,
            view_shifts,
            tip_hit,
            agents_view_panes,
            mirror_claude_panes,
            agents_view,
            runs_claude,
            true_char,
            tab_pid,
        }
    }
}
