//! 격리 리그 전용 — `KASATERM_TEST_MIRROR_RECLAIM_DIR/cmds` 의 새 줄을 차례로 실행하고, 보이는 거울의 원본 크기
//! 상태를 `report.jsonl` 에 적는다. 리그(`mirror_render/tests/native.py`)가 보고서를 보고 다음 명령을 넣으므로
//! 두 앱의 차례가 시계에 기대지 않는다. 포인터·누름은 사람 손과 같은 AppKit 길(`native_mouse`)로 넣는다.
use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

const REPORT_EVERY: std::time::Duration = std::time::Duration::from_millis(150);

pub(crate) fn dir() -> Option<&'static std::path::Path> {
    static DIR: OnceLock<Option<std::path::PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        crate::verification_run().then(|| std::env::var_os("KASATERM_TEST_MIRROR_RECLAIM_DIR").map(Into::into)).flatten()
    }).as_deref()
}

impl App {
    pub(crate) fn run_mirror_reclaim_probe(&mut self, event_loop: &winit::event_loop::ActiveEventLoop) {
        static DONE: AtomicUsize = AtomicUsize::new(0);
        static REPORTED: Mutex<Option<Instant>> = Mutex::new(None);
        static START: OnceLock<Instant> = OnceLock::new();
        let Some(dir) = dir() else { return };
        let start = *START.get_or_init(Instant::now);
        let commands = std::fs::read_to_string(dir.join("cmds")).unwrap_or_default();
        for line in commands.lines().skip(DONE.load(Ordering::Relaxed)) {
            DONE.fetch_add(1, Ordering::Relaxed);
            self.mirror_reclaim_command(event_loop, line.trim());
        }
        self.record_mirror_pictures(dir);
        let mut reported = REPORTED.lock().unwrap();
        if reported.is_some_and(|at| at.elapsed() < REPORT_EVERY) {
            return;
        }
        *reported = Some(Instant::now());
        let tabs: Vec<serde_json::Value> = self.mirror_view_sets().0.into_iter().map(|tab| serde_json::json!({
            "tab": tab,
            "size": self.pty.get(&tab).map(|s| s.size()),
            "target": kasa_remote::remote::source_target_size(&tab),
            "held": kasa_remote::remote::held_source_size(&tab),
            "badge": self.mirror_views.hold.shown_badge(&tab).map(|b| format!("{b:?}")),
            "badge_rect": self.mirror_badge_rects.iter().find(|(t, _)| *t == tab).map(|(_, r)| [r.0, r.1, r.2, r.3]),
        })).collect();
        let line = serde_json::json!({"ms": start.elapsed().as_millis() as u64, "focused": self.window_focused, "tabs": tabs});
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("report.jsonl")) {
            let _ = writeln!(file, "{line}");
        }
    }

    /// 보이는 방과 거울 화면이 바뀔 때마다 한 줄 — 크기를 바꾸는 동안 몇 가지 그림이 보였는지 리그가 센다.
    fn record_mirror_pictures(&self, dir: &std::path::Path) {
        use std::hash::{Hash, Hasher};
        use std::io::Write;
        static LAST: Mutex<Option<serde_json::Value>> = Mutex::new(None);
        let mut tabs: Vec<String> = self.mirror_view_sets().0.into_iter().collect();
        tabs.sort();
        let mut ws = self.ws.lock().unwrap();
        let pictures: Vec<serde_json::Value> = tabs.iter().filter_map(|tab| {
            let (pane, at) = ws.find_tab_by_pty(tab)?;
            let term = pane.tabs[at].term()?;
            let mut hash = std::hash::DefaultHasher::new();
            let mut written = 0usize;
            for cell in term.cells.iter().flatten() {
                cell.ch.hash(&mut hash);
                written += usize::from(!matches!(cell.ch, ' ' | '\0'));
            }
            Some(serde_json::json!({"cols": term.cols, "rows": term.rows, "hash": format!("{:x}", hash.finish()), "written": written}))
        }).collect();
        drop(ws);
        let now = serde_json::json!({"room": self.active_window, "pictures": pictures});
        let mut last = LAST.lock().unwrap();
        if last.as_ref() == Some(&now) {
            return;
        }
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("pictures.jsonl")) {
            let _ = writeln!(file, "{}", serde_json::json!({"at": at, "view": now}));
        }
        *last = Some(now);
    }

    /// 첫 거울 칸의 본문 사각형.
    #[cfg(target_os = "macos")]
    fn mirror_probe_body(&self) -> Option<(f32, f32, f32, f32)> {
        let leaf = self.pty_layout.as_ref()?.leaves().into_iter().map(str::to_string).find(|leaf| {
            let tab = self.ws.lock().unwrap().active_tab_pid(leaf);
            kasa_remote::remote::is_view_pane(&tab)
        })?;
        Some(self.visible_pane_body(&leaf)?.tuple())
    }

    fn mirror_reclaim_command(&mut self, event_loop: &winit::event_loop::ActiveEventLoop, command: &str) {
        let Some(window) = self.window.as_ref().map(|w| w.id()) else { return };
        let mut words = command.split_whitespace();
        match words.next() {
            Some("focus") => self.window_event(event_loop, window, winit::event::WindowEvent::Focused(true)),
            Some("blur") => self.window_event(event_loop, window, winit::event::WindowEvent::Focused(false)),
            Some("wake") => crate::mirror_follow::note_wake(),
            Some("room") => {
                if let Some(room) = words.next().and_then(|w| w.parse().ok()) {
                    self.switch_window(room);
                }
            }
            #[cfg(target_os = "macos")]
            Some("hover") => {
                let (Some(fx), Some(fy)) = (words.next().and_then(|w| w.parse::<f32>().ok()), words.next().and_then(|w| w.parse::<f32>().ok())) else { return };
                if let Some((x, y, w, h)) = self.mirror_probe_body() {
                    self.native_mouse(&[(5, x + w * fx, y + h * fy)], 0);
                }
            }
            #[cfg(target_os = "macos")]
            Some("click-badge") => {
                if let Some((_, r)) = self.mirror_badge_rects.first() {
                    let (x, y) = (r.0 + r.2 / 2.0, r.1 + r.3 / 2.0);
                    self.native_mouse(&[(5, x, y), (1, x, y), (2, x, y)], 0);
                }
            }
            _ => {}
        }
        eprintln!("[mirror-reclaim-probe] {command}");
    }
}
