use crate::{App, ApplicationHandler, Instant};

pub(super) fn append_probe(log: &std::path::Path, line: serde_json::Value) {
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(log) {
        let _ = writeln!(file, "{line}");
    }
}

impl App {
    /// 리그가 「열려던 대상」을 적는 파일 — 격리 검증에서만. 있으면 앱을 띄워 열지 않는다.
    pub(super) fn link_probe_log(&self) -> Option<std::path::PathBuf> {
        if !crate::verification_run() || std::env::var("KASATERM_LINK_PROBE").as_deref() != Ok("1") {
            return None;
        }
        let temporary = |key: &str| {
            std::env::var_os(key)
                .and_then(|p| std::fs::canonicalize(p).ok())
                .is_some_and(|p| p.starts_with("/private/tmp") || p.starts_with("/tmp"))
        };
        ["KASATERM_SETTINGS_FILE", "KASATERM_SESSION_FILE", "TMPDIR"]
            .iter()
            .all(|key| temporary(key))
            .then(|| std::path::PathBuf::from(std::env::var_os("TMPDIR").unwrap()).join("opened-links.jsonl"))
    }

    pub(super) fn record_terminal_link_probe(&self, pane: &str, target: &str) -> bool {
        let Some(log) = self.link_probe_log() else { return false };
        append_probe(&log, serde_json::json!({"pane":pane,"target":target}));
        true
    }
    pub(crate) fn run_terminal_link_probe(
        &mut self,
        event_loop: &winit::event_loop::ActiveEventLoop,
    ) {
        use std::sync::{
            atomic::{AtomicBool, Ordering},
            OnceLock,
        };
        use winit::event::{DeviceId, ElementState, MouseButton, WindowEvent};
        use winit::keyboard::ModifiersState;
        static START: OnceLock<Instant> = OnceLock::new();
        static WARMED: OnceLock<Instant> = OnceLock::new();
        type Spots = (Vec<(Option<(f32, f32)>, String)>, Vec<Option<(f32, f32)>>);
        static SPOTS: OnceLock<Spots> = OnceLock::new();
        static DONE: AtomicBool = AtomicBool::new(false);
        if !crate::verification_run()
            || std::env::var("KASATERM_LINK_PROBE").as_deref() != Ok("1")
            || DONE.load(Ordering::Relaxed)
            || START.get_or_init(Instant::now).elapsed().as_millis() < 4000
        {
            return;
        }
        let temporary = |key: &str| {
            std::env::var_os(key)
                .and_then(|p| std::fs::canonicalize(p).ok())
                .is_some_and(|p| p.starts_with("/private/tmp") || p.starts_with("/tmp"))
        };
        if !["KASATERM_SETTINGS_FILE", "KASATERM_SESSION_FILE", "TMPDIR"]
            .iter()
            .all(|key| temporary(key))
            || std::env::var_os("KASATERM_AUTOQUIT_MS").is_none()
        {
            return;
        }
        let Ok(raw) = std::env::var("KASATERM_LINK_POINTS") else {
            return;
        };
        let Ok(points) = serde_json::from_str::<Vec<serde_json::Value>>(&raw) else {
            return;
        };
        let misses = std::env::var("KASATERM_LINK_MISS_POINTS")
            .ok()
            .and_then(|raw| serde_json::from_str::<Vec<serde_json::Value>>(&raw).ok())
            .unwrap_or_default();
        // 점은 `[x, y, 기대]`(논리 좌표) 또는 `["text:<글>", 기대]` — 글이면 격자에서 찾는다. 창 배율이 실행마다 달라진다.
        let spot = |app: &Self, point: &serde_json::Value| -> Option<(f32, f32)> {
            match point.as_array()?.as_slice() {
                [x, y, ..] if x.is_number() => Some((x.as_f64()? as f32, y.as_f64()? as f32)),
                [text, ..] => app.autoclick_text_px(text.as_str()?.strip_prefix("text:")?),
                _ => None,
            }
        };
        // 글 찾기는 화면을 훑어 느리다(디버그 버전 수 초) — 한 번만.
        let (points, misses) = SPOTS.get_or_init(|| {
            let points = points
                .iter()
                .map(|point| (spot(self, point), point.as_array().and_then(|a| a.last()).and_then(|v| v.as_str()).unwrap_or_default().to_string()))
                .collect();
            (points, misses.iter().map(|point| spot(self, point)).collect())
        });
        // 한 번 훑어 기록에서 찾는 링크(거울 Codex)가 기록을 받게 두고, 2초 뒤에 잰다.
        let warmed = *WARMED.get_or_init(|| {
            for (at, _) in points {
                if let Some((x, y)) = at {
                    let _ = self.link_hit(*x, *y);
                }
            }
            Instant::now()
        });
        if warmed.elapsed().as_millis() < 2000 {
            return;
        }
        DONE.store(true, Ordering::Relaxed);
        let Some(id) = self.window.as_ref().map(|w| w.id()) else {
            return;
        };
        let original = self.modifiers;
        let modifier = if cfg!(target_os = "macos") {
            ModifiersState::SUPER
        } else {
            ModifiersState::CONTROL
        };
        let move_to = |app: &mut Self, x: f32, y: f32| {
            let scale = app.effective_scale() as f64;
            app.window_event(
                event_loop,
                id,
                WindowEvent::CursorMoved {
                    device_id: DeviceId::dummy(),
                    position: winit::dpi::PhysicalPosition::new(x as f64 * scale, y as f64 * scale),
                },
            );
            app.cursor_px = (x, y);
        };
        let press = |app: &mut Self, state| {
            app.window_event(
                event_loop,
                id,
                WindowEvent::MouseInput {
                    device_id: DeviceId::dummy(),
                    state,
                    button: MouseButton::Left,
                },
            )
        };
        let mut checks = Vec::new();
        for (at, expected) in points {
            let expected = expected.clone();
            let Some((x, y)) = *at else {
                checks.push(("point found", false));
                continue;
            };
            move_to(self, x, y);
            checks.push((
                "visible target",
                self.link_hit(x, y)
                    .is_some_and(|(_, _, value)| value == expected),
            ));
            self.modifiers = ModifiersState::empty();
            press(self, ElementState::Pressed);
            checks.push((
                "ordinary click remains selection",
                self.link_armed.is_none(),
            ));
            press(self, ElementState::Released);
            self.modifiers = modifier;
            press(self, ElementState::Pressed);
            checks.push((
                "modified press arms exact link",
                self.link_armed
                    .as_ref()
                    .is_some_and(|(_, value, _)| value == &expected),
            ));
            press(self, ElementState::Released);
            checks.push((
                "modified release clears pending link",
                self.link_armed.is_none(),
            ));
            press(self, ElementState::Pressed);
            move_to(self, x + 20.0, y);
            press(self, ElementState::Released);
            checks.push(("drag disarms", self.link_armed.is_none()));
            move_to(self, x, y);
            press(self, ElementState::Pressed);
            self.modifiers = ModifiersState::empty();
            press(self, ElementState::Released);
        }
        for at in misses {
            let Some((x, y)) = *at else {
                checks.push(("miss point found", false));
                continue;
            };
            move_to(self, x, y);
            checks.push(("suffix is outside link", self.link_hit(x, y).is_none()));
            self.modifiers = modifier;
            press(self, ElementState::Pressed);
            checks.push(("suffix press does not arm link", self.link_armed.is_none()));
            press(self, ElementState::Released);
            checks.push(("suffix release keeps link unarmed", self.link_armed.is_none()));
        }
        self.modifiers = original;
        let failures = checks.iter().filter(|(_, ok)| !*ok).count();
        if let Some(root) = std::env::var_os("TMPDIR") {
            let _ = std::fs::write(
                std::path::PathBuf::from(root).join("link-probe.json"),
                serde_json::json!({"checks":checks,"failures":failures}).to_string(),
            );
        }
        self.chrome_dirty = true;
    }
}
