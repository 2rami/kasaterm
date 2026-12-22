//! 다른 기기 칸(거울)에 놓거나 붙여넣은 파일을 그 기기로 올리고, 받은 경로를 그 칸 셸 문법으로 넣는다.
//! 이 기기 경로를 그대로 찍으면 그 기기에는 없는 경로다. 그림은 지금처럼 `paste_image_to_surface`([Image] 칩),
//! 이 기기 칸은 이 기기 경로 그대로다. 규칙과 이유는 docs/remote-file-drop.md.

use super::*;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// 작은 파일은 카드가 한 프레임 번쩍이고 사라진다 — 이만큼 걸릴 때만 세운다.
const CARD_DELAY: Duration = Duration::from_millis(300);
/// 조각마다 깨우면 빠른 길에서 초당 수십 번 다시 그린다.
const WAKE_EVERY: Duration = Duration::from_millis(120);

#[derive(Default)]
pub(crate) struct Uploads {
    /// 이번 사건 묶음에 놓인 것 — 여러 파일을 한 번에 놓으면 winit 이 한 파일씩 따로 알린다.
    pending: Vec<(String, PathBuf)>,
    active: Arc<Mutex<Vec<Progress>>>,
    next_id: u64,
}

#[derive(Clone)]
pub(crate) struct Progress {
    id: u64,
    pub label: String,
    pub files: usize,
    pub done_files: usize,
    pub current: String,
    pub sent: u64,
    pub total: u64,
    started: Instant,
}

#[derive(Debug, Clone)]
pub(crate) struct Done {
    id: u64,
    surface: String,
    base: String,
    remote_id: String,
    label: String,
    result: Result<Vec<String>, String>,
}

/// 카드에 그릴 것 — 같은 때 올리는 묶음을 하나로 합친다.
pub(crate) struct CardView {
    pub title: String,
    pub count: String,
    pub detail: String,
    pub fraction: f32,
}

impl Uploads {
    pub(crate) fn card(&self) -> Option<CardView> {
        let active = self.active.lock().ok()?;
        let shown: Vec<&Progress> = active.iter().filter(|p| p.started.elapsed() >= CARD_DELAY).collect();
        let first = shown.first()?;
        let same_place = shown.iter().all(|p| p.label == first.label);
        let title = if same_place { format!("{}에 올리는 중", first.label) } else { "다른 기기에 올리는 중".to_string() };
        let (files, done): (usize, usize) = shown.iter().fold((0, 0), |(f, d), p| (f + p.files, d + p.done_files));
        let (sent, total): (u64, u64) = shown.iter().fold((0, 0), |(s, t), p| (s + p.sent, t + p.total));
        let detail = format!("{} · {} / {}", first.current, size_label(sent), size_label(total));
        let fraction = if total == 0 { 0.0 } else { (sent as f64 / total as f64) as f32 };
        Some(CardView { title, count: format!("{done}/{files}"), detail, fraction })
    }

    /// 모서리 카드 리그(`KASATERM_AUTOCARDS_MS`) — 끝나지 않는 올리기 하나를 세운다.
    pub(crate) fn fixture(&mut self) {
        let Ok(mut active) = self.active.lock() else { return };
        active.push(Progress {
            id: self.next_id,
            label: "리그 기기".to_string(),
            files: 3,
            done_files: 1,
            current: "notes.md".to_string(),
            sent: 3 << 20,
            total: 12 << 20,
            started: Instant::now().checked_sub(CARD_DELAY).unwrap_or_else(Instant::now),
        });
        self.next_id += 1;
    }
}

const CARD_W: f32 = 360.0;
const CARD_H: f32 = 84.0;
const PAD: f32 = 16.0;

/// 오른쪽 아래, 복원·새 버전 카드와 같은 층에 진행 카드를 그린다. 누를 것은 없다 — 다 올리면 저절로 걷힌다.
/// 올리기 카드가 바라는 높이와 접힌 높이 — 접히면 지금 파일 줄을 빼고 제목·진행 막대만 남긴다.
pub(crate) const CARD_FIT: crate::layer::CardFit = crate::layer::CardFit { want: CARD_H, min: 60.0 };

/// `layer::stack_cards` 가 내준 세로 자리 `(위, 높이)` 에 그린다.
pub(crate) fn paint_card(g: &mut gpu::GpuRenderer, view: &CardView, win_w: f32, (y, h): (f32, f32)) {
    let w = CARD_W.min((win_w - 24.0).max(200.0));
    let x = (win_w - w - 16.0).max(8.0);
    crate::panel_rect_outlined(g, x, y, w, h, theme::radius_md() * 1.5, theme::surface_active());
    let count_w = g.measure_chrome_text(&view.count, 12.0, false);
    let title = crate::info::fit_text(g, &view.title, (w - 2.0 * PAD - count_w - 12.0).max(1.0), 14.0, true);
    g.draw_text(x + PAD, y + PAD, &title, gpu::DrawOpts { font_size: 14.0, color: theme::text(), bold: true, italic: false });
    g.draw_text(x + w - PAD - count_w, y + PAD + 1.0, &view.count, gpu::DrawOpts { font_size: 12.0, color: theme::text_dim(), bold: false, italic: false });
    if h >= CARD_H {
        let detail = crate::info::fit_text(g, &view.detail, w - 2.0 * PAD, 12.5, false);
        g.draw_text(x + PAD, y + PAD + 24.0, &detail, gpu::DrawOpts { font_size: 12.5, color: theme::text_dim(), bold: false, italic: false });
    }
    let (bx, by, bw) = (x + PAD, y + h - PAD - 5.0, w - 2.0 * PAD);
    g.round_rect_fill(bx, by, bw, 5.0, 2.5, theme::surface());
    g.round_rect_fill(bx, by, (bw * view.fraction.clamp(0.0, 1.0)).max(5.0), 5.0, 2.5, theme::accent());
}

pub(crate) fn size_label(bytes: u64) -> String {
    let mb = bytes as f64 / (1u64 << 20) as f64;
    if mb >= 1024.0 { format!("{:.1}GB", mb / 1024.0) } else if mb >= 10.0 { format!("{mb:.0}MB") } else { format!("{mb:.1}MB") }
}

/// Finder 에서 복사한 파일. 검증 실행은 사람 클립보드 대신 `KASATERM_TEST_PASTE_FILES`(줄바꿈으로 나눈 경로)를 읽는다.
pub(crate) fn clipboard_files() -> Vec<PathBuf> {
    if crate::verification_run() {
        return std::env::var("KASATERM_TEST_PASTE_FILES")
            .unwrap_or_default()
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(PathBuf::from)
            .collect();
    }
    arboard::Clipboard::new()
        .ok()
        .and_then(|mut cb| cb.get().file_list().ok())
        .unwrap_or_default()
}

fn is_image(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp"))
}

impl App {
    /// 칸에 파일 하나를 놓는다(끌어다 놓기·Finder 붙여넣기). 다른 기기 칸이면 이번 사건 묶음에 모았다가
    /// `flush_remote_drops` 가 한 번에 올린다.
    pub(crate) fn drop_file(&mut self, path: PathBuf) {
        let surface = self.target_surface();
        let remote = surface.as_deref().is_some_and(kasa_remote::remote::is_remote_pane);
        if remote && path.is_dir() {
            self.set_toast("폴더는 아직 다른 기기 칸에 올리지 않아요. 안의 파일을 골라 놓아 주세요.".into());
            return;
        }
        // 그림은 클립보드 비트맵으로 실어 claude 가 [Image] 칩으로 붙이게 한다 — 다른 기기 칸이면 그 기기로 보낸다.
        if is_image(&path) {
            if let Some(surface) = surface.clone() {
                match std::fs::read(&path) {
                    Ok(bytes) => self.paste_image_to_surface(surface, bytes),
                    Err(error) => self.set_toast(format!("이미지 파일을 읽지 못했어: {error}")),
                }
                return;
            }
        }
        if let (true, Some(surface)) = (remote, surface) {
            self.uploads.pending.push((surface, path));
            return;
        }
        // iTerm 처럼 셸 인용한 경로 + 끝 공백 — 여러 파일을 놓으면 공백으로 이어진다.
        let p = path.to_string_lossy();
        let quoted = format!("'{}' ", p.replace('\'', "'\\''"));
        self.send_bytes(quoted.as_bytes());
    }

    /// 다른 기기 칸이 대상이고 클립보드에 파일이 있으면 그 파일들을 놓은 것처럼 올린다.
    pub(crate) fn paste_remote_files(&mut self, surface: Option<&str>) -> bool {
        if !surface.is_some_and(kasa_remote::remote::is_remote_pane) {
            return false;
        }
        let files = clipboard_files();
        if files.is_empty() {
            return false;
        }
        for file in files {
            self.drop_file(file);
        }
        true
    }

    pub(crate) fn flush_remote_drops(&mut self) {
        if self.uploads.pending.is_empty() {
            return;
        }
        let mut batches: Vec<(String, Vec<PathBuf>)> = Vec::new();
        for (surface, path) in std::mem::take(&mut self.uploads.pending) {
            match batches.iter_mut().find(|(s, _)| *s == surface) {
                Some((_, files)) => files.push(path),
                None => batches.push((surface, vec![path])),
            }
        }
        for (surface, files) in batches {
            let Some(info) = kasa_remote::remote::remote_info(&surface) else {
                self.set_toast("그 칸이 더는 다른 기기 칸이 아니라 파일을 올리지 않았어요.".into());
                continue;
            };
            let label = if info.label.is_empty() {
                kasa_device::machines::display_identity().label_for_base(&info.base).unwrap_or("다른 기기").to_string()
            } else {
                info.label.clone()
            };
            self.uploads.next_id += 1;
            let id = self.uploads.next_id;
            let total: u64 = files.iter().filter_map(|f| std::fs::metadata(f).ok()).map(|m| m.len()).sum();
            let first = files.first().and_then(|f| f.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if let Ok(mut active) = self.uploads.active.lock() {
                active.push(Progress {
                    id, label: label.clone(), files: files.len(), done_files: 0, current: first, sent: 0, total, started: Instant::now(),
                });
            }
            let active = self.uploads.active.clone();
            let proxy = self.proxy.clone();
            let (base, remote_id) = (info.base, info.remote_id);
            // 첫 조각이 느리면(중계) 카드가 그 조각이 닿을 때까지 안 선다 — 카드 문턱에 한 번 깨운다.
            let wake = self.proxy.clone();
            std::thread::spawn(move || {
                std::thread::sleep(CARD_DELAY);
                let _ = wake.send_event(UserEvent::RemoteUploadProgress);
            });
            std::thread::spawn(move || {
                let result = upload_batch(&base, &remote_id, &files, id, &active, &proxy);
                let _ = proxy.send_event(UserEvent::RemoteUploadDone(Done { id, surface, base, remote_id, label, result }));
            });
        }
    }

    pub(crate) fn finish_remote_upload(&mut self, done: Done) {
        if let Ok(mut active) = self.uploads.active.lock() {
            active.retain(|p| p.id != done.id);
        }
        self.chrome_dirty = true;
        let typed = match done.result {
            Ok(typed) => typed,
            Err(error) => {
                self.set_toast(format!("{}에 파일을 올리지 못했어요 — {error}", done.label));
                return;
            }
        };
        // 올리는 사이 칸이 닫혔거나 다른 기기 칸으로 바뀌었으면 엉뚱한 곳에 경로를 치지 않는다.
        let same = kasa_remote::remote::remote_info(&done.surface).is_some_and(|i| i.base == done.base && i.remote_id == done.remote_id);
        if !same {
            self.set_toast(format!("올리는 사이 칸이 바뀌어 경로를 넣지 않았어요: {}", typed.join(" ")));
            return;
        }
        let line = format!("{} ", typed.join(" "));
        self.send_bytes_to_surface(Some(&done.surface), line.as_bytes());
    }
}

fn upload_batch(
    base: &str,
    remote_id: &str,
    files: &[PathBuf],
    id: u64,
    active: &Arc<Mutex<Vec<Progress>>>,
    proxy: &winit::event_loop::EventLoopProxy<UserEvent>,
) -> Result<Vec<String>, String> {
    let mut typed = Vec::with_capacity(files.len());
    let mut before = 0u64;
    let mut woke = Instant::now();
    for (index, file) in files.iter().enumerate() {
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let update = |sent: u64, done_files: usize| {
            if let Ok(mut active) = active.lock() {
                if let Some(p) = active.iter_mut().find(|p| p.id == id) {
                    p.sent = sent;
                    p.done_files = done_files;
                    p.current = name.clone();
                }
            }
        };
        update(before, index);
        let sent = kasa_remote::upload::send_file(base, file, kasa_remote::upload::Place::Pane(remote_id), |sent| {
            update(before + sent, index);
            if woke.elapsed() >= WAKE_EVERY {
                woke = Instant::now();
                let _ = proxy.send_event(UserEvent::RemoteUploadProgress);
            }
        })
        .map_err(|e| format!("{name}: {e:#}"))?;
        update(before + sent.bytes, index + 1);
        before += sent.bytes;
        typed.push(sent.typed);
    }
    Ok(typed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_waits_then_merges_batches() {
        let uploads = Uploads::default();
        let now = Instant::now();
        let progress = |id, label: &str, sent, total, started| Progress {
            id, label: label.into(), files: 2, done_files: 1, current: "b.csv".into(), sent, total, started,
        };
        uploads.active.lock().unwrap().push(progress(1, "nachoneko", 10 << 20, 40 << 20, now));
        assert!(uploads.card().is_none(), "막 시작한 묶음은 아직 카드가 없다");
        let early = now - CARD_DELAY - Duration::from_millis(1);
        uploads.active.lock().unwrap().clear();
        uploads.active.lock().unwrap().push(progress(1, "nachoneko", 10 << 20, 40 << 20, early));
        let card = uploads.card().unwrap();
        assert_eq!((card.title.as_str(), card.count.as_str()), ("nachoneko에 올리는 중", "1/2"));
        assert_eq!(card.detail, "b.csv · 10MB / 40MB");
        assert!((card.fraction - 0.25).abs() < 1e-6);
        uploads.active.lock().unwrap().push(progress(2, "windesk", 0, 10 << 20, early));
        let card = uploads.card().unwrap();
        assert_eq!((card.title.as_str(), card.count.as_str()), ("다른 기기에 올리는 중", "2/4"));
    }
}
