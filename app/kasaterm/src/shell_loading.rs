//! 셸이 첫 프롬프트를 내기 전 칸 제목 자리의 「준비 중」.
//!
//! Windows 콘솔은 셸을 띄우자마자 제목을 실행 파일 경로로 붙이고, PowerShell 7 은 프로필을
//! 읽느라 몇 초 동안 아무것도 안 그린다. 맥은 셸보다 먼저 「Last login」 줄을 찍어 티가 나지만
//! Windows 칸은 빈 화면이라 멈춘 것과 구별이 안 됐다(2026-11-13). 준비 판정은 이사가 도착 셸을
//! 기다릴 때와 같은 OSC 133 프롬프트 표식(`prompt_end`)이다.
use super::*;
use std::time::Duration;

/// cmd·Git Bash 처럼 바로 뜨는 셸에서 깜빡이지 않게.
const SHOW_AFTER: Duration = Duration::from_millis(400);
/// 표식을 안 내는 셸(사용자 설정이 프롬프트를 통째로 덮은 경우)에서 영영 남지 않게.
const GIVE_UP: Duration = Duration::from_secs(15);

/// 빛이 글자를 한 번 훑고 가는 데 걸리는 초.
const SWEEP: f32 = 1.5;
/// 빛줄기의 폭과, 글자 밖에서 들어오고 나가는 여유(논리 px).
const GLOW: f32 = 16.0;
const RUN_UP: f32 = 40.0;

fn loading_title(started: Instant, prompted: bool, title: Option<&str>, now: Instant) -> Option<String> {
    if prompted {
        return None;
    }
    let waited = now.checked_duration_since(started)?;
    if waited < SHOW_AFTER || waited >= GIVE_UP {
        return None;
    }
    Some(format!("{} 준비 중", shell_name(title)))
}

/// 글자의 가운데가 `at` 일 때 지금 받는 빛, 0..1.
fn glow(at: f32, width: f32, secs: f32) -> f32 {
    let light = -RUN_UP + (secs / SWEEP).fract() * (width + 2.0 * RUN_UP);
    (-((at - light) / GLOW).powi(2)).exp()
}

/// 기다리는 글 — 흐린 글자 위로 빛이 왼쪽에서 오른쪽으로 지나간다. 글자 끝 x 를 돌려준다.
pub(crate) fn draw_waiting_text(g: &mut gpu::GpuRenderer, x: f32, y: f32, text: &str, opts: gpu::DrawOpts) -> f32 {
    if crate::motion::reduced() {
        return g.draw_text(x, y, text, opts);
    }
    crate::sprites::chrome_changes_in(crate::sprites::CHROME_BEAT_MS);
    let dim = theme::with_alpha(theme::lerp(theme::header_bg(), opts.color, 0.45), opts.color[3]);
    let width = g.measure_chrome_text(text, opts.font_size, opts.bold);
    let secs = crate::sprites::anim_phase_secs();
    let mut left = 0.0;
    for (at, c) in text.char_indices() {
        let right = g.measure_chrome_text(&text[..at + c.len_utf8()], opts.font_size, opts.bold);
        let mut color = theme::lerp(dim, opts.color, glow((left + right) / 2.0, width, secs));
        color[3] = opts.color[3];
        g.draw_text(x + left, y, c.encode_utf8(&mut [0; 4]), gpu::DrawOpts { color, ..opts });
        left = right;
    }
    x + width
}

/// 콘솔이 붙인 제목(`C:\Program Files\PowerShell\7\pwsh.exe`)이면 실행 파일 이름만.
fn shell_name(title: Option<&str>) -> String {
    let Some(title) = title.map(str::trim).filter(|t| !t.is_empty()) else {
        return "셸".into();
    };
    let file = title.rsplit(['\\', '/']).next().unwrap_or(title);
    match file.len().checked_sub(4).filter(|&cut| file.is_char_boundary(cut)) {
        Some(cut) if file[cut..].eq_ignore_ascii_case(".exe") && cut > 0 => file[..cut].to_string(),
        _ => title.to_string(),
    }
}

impl App {
    /// 칸의 지금 탭이 아직 첫 프롬프트를 못 낸 이 기기 셸이면 그 「준비 중」 제목.
    pub(crate) fn shell_loading_title(&self, ws: &Workspace, pane_id: &str) -> Option<String> {
        let pane = ws.panes.get(pane_id)?;
        self.tab_loading_title(pane.tabs.get(pane.active_tab)?, pane_id)
    }

    pub(crate) fn tab_loading_title(&self, tab: &PaneTab, pane_id: &str) -> Option<String> {
        let pid = tab.pid.as_deref().unwrap_or(pane_id);
        if kasa_remote::remote::is_remote_pane(pid) {
            return None;
        }
        let session = self.pty.get(pid)?;
        session.shell_pid()?;
        let term = tab.term()?;
        // 콘솔이 제목을 붙이기 전에도 이름이 나오게 띄운 셸 경로가 먼저다.
        let name = session.shell_program().or(tab.title.as_deref().filter(|_| tab.title_generated.is_none()));
        loading_title(term.started?, term.prompt_end.is_some(), name, Instant::now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_light_crosses_the_words_once_a_sweep_and_rests_outside_them() {
        let width = 70.0;
        assert!((0..8).all(|i| glow(i as f32 * 10.0, width, 0.0) < 0.01), "들어오기 전에는 모두 흐리다");
        let brightest = |secs: f32| (0..=70).max_by(|a, b| glow(*a as f32, width, secs).total_cmp(&glow(*b as f32, width, secs))).unwrap();
        assert!(brightest(0.6) < brightest(0.75) && brightest(0.75) < brightest(0.9), "왼쪽에서 오른쪽으로");
        assert!((glow(35.0, width, 0.75) - 1.0).abs() < 0.01, "가운데를 지날 때 가장 밝다");
        assert!((glow(20.0, width, 0.3) - glow(20.0, width, 0.3 + SWEEP)).abs() < 1e-3);
    }

    #[test]
    fn shows_only_between_a_moment_and_the_give_up_and_never_after_the_prompt() {
        let t0 = Instant::now();
        let pwsh = Some(r"C:\Program Files\PowerShell\7\pwsh.exe");
        assert_eq!(loading_title(t0, false, pwsh, t0 + Duration::from_millis(100)), None, "fast shells never flash");
        let shown = loading_title(t0, false, pwsh, t0 + Duration::from_secs(2)).unwrap();
        assert_eq!(shown, "pwsh 준비 중");
        assert_eq!(loading_title(t0, true, pwsh, t0 + Duration::from_secs(2)), None, "prompt is up");
        assert_eq!(loading_title(t0, false, pwsh, t0 + Duration::from_secs(15)), None, "gives up");
    }

    #[test]
    fn names_the_shell_from_the_console_title() {
        assert_eq!(shell_name(Some(r"C:\WINDOWS\system32\cmd.exe")), "cmd");
        assert_eq!(shell_name(Some(r"C:\Program Files\PowerShell\7\PWSH.EXE")), "PWSH");
        assert_eq!(shell_name(Some("Windows PowerShell")), "Windows PowerShell");
        assert_eq!(shell_name(Some("  ")), "셸");
        assert_eq!(shell_name(None), "셸");
        assert_eq!(shell_name(Some("파워셸.exe")), "파워셸");
    }
}
