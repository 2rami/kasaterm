//! 칸에서 도는 프로그램의 아이콘 — 사이드바 목록 줄·배치도 칸에서 터미널 아이콘이 서던 자리와 칸 머리 탭 띠의 탭마다
//! (`docs/design.md` 「사이드바 현황 목록」·「칸 머리 탭 띠」). 탭 띠는 그 앞에 캐릭터 얼굴·하네스 로고를 먼저 본다(`TabMark`).
//!
//! 낱말 판정과 스친 명령 거르기는 `kasa_pty::PtySession::foreground_program` 이 한다. 여기서는 `refresh_pane_activity`
//! 틱(300ms)에 탭마다 한 번 물어 표에 둔다 — 그리기는 이 표만 읽어 칸이 늘어도 프레임마다 프로세스를 묻지 않는다.

use super::*;

impl App {
    pub(crate) fn refresh_pane_programs(&mut self) {
        // 뒤 탭도 묻는다 — 칸 머리 탭 띠가 탭마다 아이콘을 단다. 낱말은 PTY 가 표본으로 쥔 값이라 싸다.
        let tabs: Vec<String> = {
            let ws = self.ws.lock().unwrap();
            ws.panes
                .iter()
                .flat_map(|(outer, pane)| {
                    pane.tabs.iter().map(move |tab| tab.pid.clone().unwrap_or_else(|| outer.clone()))
                })
                .collect()
        };
        let mut programs = HashMap::with_capacity(tabs.len());
        for tab in tabs {
            let program = match kasa_remote::remote::remote_info(&tab) {
                Some(info) => mirrored_program(info),
                // 하네스 칸은 얼굴·로고가 선다. npm 으로 깐 claude 는 `node` 로 읽혀 표에 남으면 다른 기기에 node 로 간다.
                None => self
                    .pty
                    .get(&tab)
                    .filter(|s| s.active_agent().is_none())
                    .and_then(|s| s.foreground_program()),
            };
            if let Some(program) = program {
                programs.insert(tab, program);
            }
        }
        if programs != self.pane_programs {
            self.pane_programs = programs;
            self.chrome_dirty = true;
        }
    }

    /// 칸(보이는 탭)의 아이콘 — 표에 없으면 터미널.
    pub(crate) fn pane_program_icon(&self, ws: &Workspace, pane: &str) -> &'static str {
        self.tab_program_icon(&ws.active_tab_pid(pane))
    }

    /// 탭 하나(PTY 번호)의 아이콘 — 표에 없으면 터미널.
    pub(crate) fn tab_program_icon(&self, tab_pid: &str) -> &'static str {
        program_icon(self.pane_programs.get(tab_pid).copied())
    }

    /// 칸 머리 탭 띠·탭 목록의 탭마다 표 — 사이드바 줄이 보이는 탭에 다는 것과 같은 사슬을 탭마다 쓴다.
    pub(crate) fn pane_tab_marks(&self, ws: &Workspace, outer: &str, pane: &PaneState) -> Vec<TabMark> {
        pane.tabs
            .iter()
            .map(|tab| {
                let kind = |icon| TabMark { icon, ..TabMark::default() };
                match &tab.content {
                    PaneContent::Web(_) => kind("globe"),
                    PaneContent::Screen(_) => kind("monitor"),
                    PaneContent::Image(_) => kind("image"),
                    PaneContent::Markdown(_) => kind("file-text"),
                    PaneContent::Terminal(_) => {
                        let pid = tab.pid.as_deref().unwrap_or(outer);
                        TabMark {
                            icon: self.tab_program_icon(pid),
                            who: self.display_tab_char(ws, pid),
                            harness: self.tab_harness(pid),
                            tab: pid.to_string(),
                            busy: self.pane_is_busy(pid),
                            loading: self.tab_loading_title(tab, outer).is_some(),
                        }
                    }
                }
            })
            .collect()
    }

    /// 위에 선 방 탭마다 보일 표 — 그 방 칸들의 보이는 탭을 배치 차례대로 설정한 수까지. 둘째 값은 지금 초점이 있는 칸인가.
    /// 설정·보드처럼 제 아이콘이 있는 방은 그것 하나다.
    pub(crate) fn room_tab_marks(&self, icons: &[&'static str]) -> Vec<Vec<(TabMark, bool)>> {
        let count = usize::from(self.pane_options.tab_icons);
        if !self.tabs_on_top || count == 0 {
            return Vec::new();
        }
        let ws = self.ws.lock().unwrap();
        icons.iter().enumerate().map(|(room, icon)| {
            if *icon != "terminal" {
                return vec![(TabMark { icon, ..TabMark::default() }, room == self.active_window)];
            }
            self.window_leaves(room).into_iter().chain(self.room_undocked(room)).filter_map(|id| {
                let pane = ws.panes.get(&id)?;
                let mark = self.pane_tab_marks(&ws, &id, pane).into_iter().nth(pane.active_tab)?;
                Some((mark, ws.active_pane.as_deref() == Some(id.as_str())))
            }).take(count).collect()
        }).collect()
    }

    /// 탭에서 도는 하네스(claude·codex·agy…). 거울 칸은 원본이 `/term/panes` 에 실은 값 — 이쪽 PTY 는 원본에 붙은
    /// 통로라 하네스가 안 보인다.
    pub(crate) fn tab_harness(&self, tab: &str) -> String {
        if let Some(kind) = self.pty.get(tab).and_then(|s| s.active_agent()) {
            return kind.as_str().to_string();
        }
        kasa_remote::remote::remote_info(tab)
            .and_then(|info| mirrored_row(info, |row| row.get("harness").and_then(serde_json::Value::as_str).map(str::to_string)))
            .unwrap_or_default()
    }
}

/// 탭 하나가 아이콘 자리에 다는 것. 그리는 쪽은 캐릭터 얼굴 → 하네스 로고 → 아이콘 차례로 고른다
/// (`render::draw_tab_mark`, docs/design.md 「칸 머리 탭 띠」).
#[derive(Clone, Default)]
pub(crate) struct TabMark {
    pub icon: &'static str,
    pub who: Option<String>,
    pub harness: String,
    /// 탭 PTY 번호 — 같은 하네스 로고 칸끼리 순번색을 가르는 키. 사이드바 줄과 같은 키라 같은 탭은 같은 색이다.
    pub tab: String,
    /// 이 탭이 일하는 중 — 상태 판정은 뒤 탭도 PTY 번호로 따로 한다(`refresh_pane_activity`).
    pub busy: bool,
    /// 셸이 아직 첫 프롬프트를 못 냈다 — 이름 자리의 「준비 중」 위로 빛이 지나간다.
    pub loading: bool,
}

/// 거울 칸의 프로세스는 원본 기기에 있다 — 원본이 `/term/panes` 에 실은 낱말을 쓴다.
fn mirrored_program(info: kasa_remote::remote::RemoteInfo) -> Option<&'static str> {
    mirrored_row(info, row_program)
}

fn mirrored_row<T>(info: kasa_remote::remote::RemoteInfo, read: impl Fn(&serde_json::Value) -> Option<T>) -> Option<T> {
    let label = if info.label.is_empty() {
        kasa_device::machines::label_for_base(&info.base)?
    } else {
        info.label
    };
    kasa_device::machines::with_cached_pane_identity(&label, &info.remote_id, read).flatten()
}

/// 다른 기기 `/term/panes` 행의 프로그램 낱말. 이 버전이 모르는 낱말은 버린다.
pub(crate) fn row_program(row: &serde_json::Value) -> Option<&'static str> {
    row.get("program").and_then(serde_json::Value::as_str).and_then(kasa_pty::known_program)
}

/// 프로그램 낱말의 아이콘. 셸이거나 모르는 프로그램이면 터미널이다.
/// 파일 종류 아이콘(`ft/`)은 단색으로 칠한다 — 사이드바의 색은 기다림·끝남·오류 신호가 쓴다.
pub(crate) fn program_icon(program: Option<&str>) -> &'static str {
    match program {
        Some("python") => "ft/python",
        Some("node") => "ft/nodejs",
        Some("bun" | "deno") => "ft/javascript",
        Some("ruby") => "ft/ruby",
        Some("go") => "ft/go",
        Some("rust") => "ft/rust",
        Some("docker") => "ft/docker",
        Some("git") => "ft/git",
        Some("database") => "ft/database",
        Some("lua") => "ft/lua",
        Some("php") => "ft/php",
        Some("java") => "ft/java",
        Some("vim") => "program-vim",
        Some("ssh") => "program-ssh",
        Some("top") => "program-top",
        _ => "terminal",
    }
}

/// `decorate_process_name` 이 이름 앞에 붙인 표지(`⬢ node`·`⎇ git`)를 뗀다 — 프로그램 아이콘이 같은 말을 하는 줄에서
/// 표지까지 남으면 한 줄에 같은 뜻이 두 번 선다.
pub(crate) fn without_process_sigil(label: &str) -> &str {
    match label.split_once(' ') {
        Some((_, name)) if crate::decorate_process_name(name) == label => name,
        _ => label,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_known_program_has_a_drawable_icon() {
        let words = [
            "python", "node", "bun", "deno", "ruby", "go", "rust", "vim", "ssh", "docker", "git", "top", "database",
            "lua", "php", "java",
        ];
        for word in words {
            assert_eq!(kasa_pty::known_program(word), Some(word), "{word} is not in kasa-pty's table");
            let icon = program_icon(Some(word));
            assert_ne!(icon, "terminal", "{word} fell back to the shell icon");
            assert!(gpu::GpuRenderer::icon_svg(icon).is_some(), "{icon} is not registered");
        }
        assert_eq!(program_icon(None), "terminal");
        assert_eq!(program_icon(Some("zsh")), "terminal");
    }

    #[test]
    fn process_sigils_come_off_only_when_decorated() {
        assert_eq!(without_process_sigil(&crate::decorate_process_name("node")), "node");
        assert_eq!(without_process_sigil(&crate::decorate_process_name("git")), "git");
        assert_eq!(without_process_sigil("python3"), "python3");
        assert_eq!(without_process_sigil("my project"), "my project");
        assert_eq!(without_process_sigil("~/work dir"), "~/work dir");
    }

    #[test]
    fn remote_rows_only_carry_known_words() {
        assert_eq!(row_program(&serde_json::json!({"program": "python"})), Some("python"));
        assert_eq!(row_program(&serde_json::json!({"program": "python3"})), None);
        assert_eq!(row_program(&serde_json::json!({"program": null})), None);
        assert_eq!(row_program(&serde_json::json!({})), None);
    }
}
