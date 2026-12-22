//! 칸의 전경 프로그램 — 사이드바 목록 줄·배치도 칸의 아이콘과 다른 기기 거울이 같은 낱말을 쓴다.
//!
//! 낱말은 아이콘 갈래다(`python3.12`·`ipython` → `python`). 다른 기기는 `/term/panes` 의 `program` 으로 이 낱말을 받고
//! `known_program` 으로 같은 표에 맞춰 본다 — 표에 없는 낱말은 버려 이전 버전·새 버전이 섞여도 엉뚱한 아이콘이 서지 않는다.

use std::time::{Duration, Instant};

use super::PtySession;

/// 새 프로그램이 아이콘으로 서기까지 이어져야 하는 시간. `ls`·`git status` 처럼 스치는 명령이 칸 아이콘을 깜빡이지 않게
/// 한다. 표본은 `active_process_name` 캐시(500ms) 박자라 실제로는 1초 남짓 뒤에 바뀐다.
const PROGRAM_SETTLE: Duration = Duration::from_millis(800);

const PROGRAMS: &[(&str, &[&str])] = &[
    ("python", &["python", "pythonw", "ipython", "jupyter", "uv", "uvx"]),
    ("node", &["node", "npm", "npx", "pnpm", "yarn", "tsx", "ts-node"]),
    ("bun", &["bun", "bunx"]),
    ("deno", &["deno"]),
    ("ruby", &["ruby", "irb", "rails", "bundle", "rake"]),
    ("go", &["go"]),
    ("rust", &["cargo", "rustc", "rustup"]),
    ("vim", &["vim", "nvim", "vi", "view", "vimdiff"]),
    ("ssh", &["ssh", "mosh", "mosh-client", "autossh"]),
    ("docker", &["docker", "docker-compose", "lazydocker", "podman"]),
    ("git", &["git", "lazygit", "tig", "gitui"]),
    ("top", &["htop", "btop", "top", "btm", "glances"]),
    ("database", &["psql", "mysql", "sqlite", "redis-cli", "mongosh", "pgcli", "mycli", "litecli"]),
    ("lua", &["lua", "luajit"]),
    ("php", &["php"]),
    ("java", &["java", "jshell"]),
];

/// 프로세스 이름을 프로그램 낱말로. 셸·모르는 것은 None — 그 칸은 터미널 아이콘으로 남는다.
/// 버전 꼬리(`python3.12`·`sqlite3`·`lua5.4`)와 로그인 셸 표시(`-`)·Windows `.exe` 는 떼고 본다.
pub fn program_kind(comm: &str) -> Option<&'static str> {
    let name = comm.trim().trim_start_matches('-').to_ascii_lowercase();
    let name = name.strip_suffix(".exe").unwrap_or(&name);
    let name = name.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    PROGRAMS.iter().find(|(_, names)| names.contains(&name)).map(|(kind, _)| *kind)
}

/// 다른 기기가 보낸 낱말을 이 버전의 표에 맞춘다.
pub fn known_program(word: &str) -> Option<&'static str> {
    PROGRAMS.iter().map(|(kind, _)| *kind).find(|kind| *kind == word)
}

/// 아이콘으로 선 낱말과 바뀌려는 낱말. 표본 시각으로 재야 같은 표본을 여러 번 읽어도 시간이 흐른 것으로 치지 않는다.
#[derive(Debug, Default)]
pub(super) struct ProgramSeen {
    shown: Option<&'static str>,
    next: Option<&'static str>,
    since: Option<Instant>,
}

impl ProgramSeen {
    fn observe(&mut self, seen: Option<&'static str>, at: Instant) -> Option<&'static str> {
        if self.since.is_none() || seen != self.next {
            self.next = seen;
            self.since = Some(at);
        }
        if self.next != self.shown && self.since.is_some_and(|since| at.duration_since(since) >= PROGRAM_SETTLE) {
            self.shown = self.next;
        }
        self.shown
    }
}

impl PtySession {
    /// 칸에서 지금 도는 프로그램 낱말(`program_kind`). 셸 프롬프트면 None. 바뀐 값은 `PROGRAM_SETTLE` 동안 이어져야 선다.
    pub fn foreground_program(&self) -> Option<&'static str> {
        let seen = self.active_process_name().as_deref().and_then(program_kind);
        let at = self.proc_cache.lock().ok()?.0;
        self.program_seen.lock().ok()?.observe(seen, at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_fold_into_icon_kinds() {
        assert_eq!(program_kind("python3.12"), Some("python"));
        assert_eq!(program_kind("Python3"), Some("python"));
        assert_eq!(program_kind("ipython3"), Some("python"));
        assert_eq!(program_kind("node.exe"), Some("node"));
        assert_eq!(program_kind("nvim"), Some("vim"));
        assert_eq!(program_kind("sqlite3"), Some("database"));
        assert_eq!(program_kind("htop"), Some("top"));
        assert_eq!(program_kind("cargo"), Some("rust"));
        assert_eq!(program_kind("-zsh"), None);
        assert_eq!(program_kind("zsh"), None);
        assert_eq!(program_kind("claude"), None);
        assert_eq!(program_kind(""), None);
    }

    #[test]
    fn remote_words_must_be_known() {
        assert_eq!(known_program("python"), Some("python"));
        assert_eq!(known_program("top"), Some("top"));
        assert_eq!(known_program("python3"), None);
        assert_eq!(known_program("<script>"), None);
    }

    #[test]
    fn brief_programs_never_show() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let mut seen = ProgramSeen::default();
        assert_eq!(seen.observe(None, ms(0)), None);
        assert_eq!(seen.observe(Some("git"), ms(500)), None);
        assert_eq!(seen.observe(None, ms(1000)), None);
        assert_eq!(seen.observe(None, ms(2000)), None);
    }

    #[test]
    fn lasting_programs_show_and_clear_after_settle() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let mut seen = ProgramSeen::default();
        assert_eq!(seen.observe(Some("python"), ms(0)), None);
        // The same sample read again later must not count as elapsed time.
        assert_eq!(seen.observe(Some("python"), ms(0)), None);
        assert_eq!(seen.observe(Some("python"), ms(500)), None);
        assert_eq!(seen.observe(Some("python"), ms(1000)), Some("python"));
        assert_eq!(seen.observe(None, ms(1500)), Some("python"));
        assert_eq!(seen.observe(None, ms(2400)), None);
    }

    #[test]
    fn switching_programs_waits_for_the_new_one() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let mut seen = ProgramSeen::default();
        seen.observe(Some("vim"), ms(0));
        assert_eq!(seen.observe(Some("vim"), ms(900)), Some("vim"));
        assert_eq!(seen.observe(Some("git"), ms(1400)), Some("vim"));
        assert_eq!(seen.observe(Some("vim"), ms(1900)), Some("vim"));
        assert_eq!(seen.observe(Some("ssh"), ms(2400)), Some("vim"));
        assert_eq!(seen.observe(Some("ssh"), ms(3300)), Some("ssh"));
    }
}
