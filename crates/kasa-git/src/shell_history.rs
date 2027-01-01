//! 셸 기록에서 이어질 명령을 고른다 — PC 의 흐린 글자와 폰 셸 칩이 같은 답을 쓴다.
//!
//! 우리 zsh 연결이 명령이 끝날 때마다 `shell-runs.tsv` 에 「끝난 코드 · 셸 번호 · 폴더 · 명령」 한 줄을 남긴다.
//! 지금 폴더에서 쳤던 것 → 같은 저장소 → 직전 명령 뒤에 쳤던 것 → 최근 것 차례로 앞세우고, 없는 명령이었던 것과 사라진 폴더로
//! 가는 `cd` 는 뺀다. 그 밖의 셸과 예전 기록은 `$HISTFILE` 이 메운다(폴더를 몰라 늘 뒤).
//!
//! `GET /term/suggest?pane=%7&text=<친 글>` → `{ok, commands:[…]}`.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use axum::extract::Query;
use axum::Json;
use serde_json::{json, Value};

const KEEP_BYTES: u64 = 1_000_000;
const KEEP_RUNS: usize = 5_000;
const TYPED_MAX: usize = 300;
const FOLDER_SCAN: usize = 5_000;
const ROUTE_MAX: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Run {
    exit: i32,
    dir: String,
    cmd: String,
    /// 같은 셸에서 바로 앞에 친 명령.
    after: String,
}

/// 지금 명령을 치는 자리.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Here {
    /// 이 기계의 폴더일 때만 준다 — 다른 기기의 폴더면 있는지 볼 수 없다.
    pub dir: Option<PathBuf>,
    pub after: String,
}

/// 모두 새것이 앞이다.
#[derive(Default)]
pub struct ShellHistory {
    runs: Vec<Run>,
    /// 이 앱에서 친 것 — 기록 파일을 셸이 끝날 때에야 쓰는 셸(bash)이 메운다.
    typed: Vec<String>,
    plain: Vec<String>,
    runs_at: Option<SystemTime>,
    plain_at: Option<SystemTime>,
}

pub fn runs_path(settings: &Path) -> PathBuf {
    settings.with_file_name("shell-runs.tsv")
}

/// 셸이 덧붙일 파일을 나만 읽게 만들어 둔다. 커졌으면 최근 것만 남긴다.
pub fn prepare(path: &Path) -> std::io::Result<()> {
    let mut open = std::fs::OpenOptions::new();
    open.append(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    if open.open(path)?.metadata()?.len() <= KEEP_BYTES {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&std::fs::read(path)?).into_owned();
    let lines: Vec<&str> = text.lines().collect();
    let kept = lines[lines.len().saturating_sub(KEEP_RUNS)..].join("\n") + "\n";
    let next = path.with_extension("tsv.new");
    let _ = std::fs::remove_file(&next);
    let mut file = open.open(&next)?;
    std::io::Write::write_all(&mut file, kept.as_bytes())?;
    std::fs::rename(next, path)
}

fn parse_runs(text: &str) -> Vec<Run> {
    let mut last: HashMap<&str, &str> = HashMap::new();
    let mut runs: Vec<Run> = text.lines().filter_map(|line| {
        let mut parts = line.splitn(4, '\t');
        let (exit, shell, dir, cmd) = (parts.next()?.parse().ok()?, parts.next()?, parts.next()?, parts.next()?.trim_end());
        if cmd.is_empty() { return None; }
        let after = last.insert(shell, cmd).unwrap_or_default().to_owned();
        Some(Run { exit, dir: dir.to_owned(), cmd: cmd.to_owned(), after })
    }).collect();
    runs.reverse();
    runs.truncate(KEEP_RUNS);
    runs
}

/// zsh(`: <때>:<걸린 시간>;<명령>`)·bash 기록. 줄 끝 `\` 는 다음 줄로 이어진다.
fn parse_plain(text: &str) -> Vec<String> {
    let mut commands: Vec<String> = Vec::new();
    let mut open: Option<String> = None;
    for raw in text.split('\n') {
        let line = match open.take() {
            Some(before) => format!("{}\n{raw}", before.trim_end_matches('\\')),
            None if raw.starts_with(": ") => raw.split_once(';').map_or(raw, |(_, cmd)| cmd).to_owned(),
            None => raw.to_owned(),
        };
        if raw.ends_with('\\') { open = Some(line) } else { commands.push(line) }
    }
    let mut seen = HashSet::new();
    commands.iter().rev().map(|cmd| cmd.trim()).filter(|cmd| !cmd.is_empty() && seen.insert(*cmd)).map(str::to_owned).collect()
}

fn plain_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("HISTFILE").filter(|path| !path.is_empty()) {
        return Some(path.into());
    }
    let home = kasa_socket::home_dir()?;
    let (zsh, bash) = (home.join(".zsh_history"), home.join(".bash_history"));
    Some(if !zsh.exists() && bash.exists() { bash } else { zsh })
}

/// 바뀌었으면 읽는다.
fn reread(path: Option<PathBuf>, at: &mut Option<SystemTime>) -> Option<String> {
    let path = path?;
    let modified = std::fs::metadata(&path).ok()?.modified().ok()?;
    if *at == Some(modified) { return None; }
    let bytes = std::fs::read(&path).ok()?;
    *at = Some(modified);
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn repo_root(dir: &Path) -> Option<&Path> {
    dir.ancestors().find(|dir| dir.join(".git").exists())
}

fn resolve(word: &str, dir: &Path) -> Option<PathBuf> {
    match word.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => Some(kasa_socket::home_dir()?.join(rest.trim_start_matches('/'))),
        Some(_) => None,
        None => Some(dir.join(word)),
    }
}

/// 사라진 폴더로 가거나 사라진 실행 파일을 부르는 명령. 풀어 봐야 아는 글이면 아니라고 본다.
fn gone(cmd: &str, dir: &Path) -> bool {
    let (first, rest) = cmd.split_once(' ').unwrap_or((cmd, ""));
    let (word, folder) = match first {
        "cd" => (rest.trim(), true),
        _ if first.contains('/') => (first, false),
        _ => return false,
    };
    if word.is_empty() || word.starts_with('-') || word.contains(['$', '*', '?', '`', ';', '&', '|', '[', '(', '=']) { return false; }
    let word = word.replace(['\'', '"', '\\'], "");
    resolve(&word, dir).is_some_and(|path| if folder { !path.is_dir() } else { !path.exists() })
}

/// 기록에 없을 때 — 치던 파일·폴더 이름의 나머지.
fn rest_of_path(line: &str, dir: &Path) -> Option<String> {
    let start = line.rfind(char::is_whitespace).map_or(0, |at| at + 1);
    let word = &line[start..];
    if word.starts_with('-') || word.contains(['\'', '"', '\\', '$', '*', '?', '`', '=']) || (start == 0 && !word.contains('/')) { return None; }
    let (folder, part) = word.rsplit_once('/').map_or(("", word), |(folder, part)| (if folder.is_empty() { "/" } else { folder }, part));
    if part.is_empty() { return None; }
    let only_folders = matches!(line.split_whitespace().next(), Some("cd" | "pushd" | "rmdir"));
    let (name, is_dir) = std::fs::read_dir(resolve(folder, dir)?).ok()?.take(FOLDER_SCAN).flatten().filter_map(|entry| {
        let name = entry.file_name().into_string().ok()?;
        if !name.starts_with(part) { return None; }
        let is_dir = entry.path().is_dir();
        (is_dir || !only_folders).then_some((name, is_dir))
    }).min()?;
    let mut rest = String::new();
    for c in name[part.len()..].chars() {
        if c.is_whitespace() || "'\"\\$*?`()[]{}<>|&;!#~".contains(c) { rest.push('\\'); }
        rest.push(c);
    }
    if is_dir { rest.push('/'); }
    (!rest.is_empty()).then_some(rest)
}

impl ShellHistory {
    pub fn refresh(&mut self, runs: Option<PathBuf>) {
        if let Some(text) = reread(runs, &mut self.runs_at) { self.runs = parse_runs(&text); }
        if let Some(text) = reread(plain_path(), &mut self.plain_at) { self.plain = parse_plain(&text); }
    }

    pub fn record(&mut self, cmd: &str) {
        let cmd = cmd.trim();
        if cmd.is_empty() || cmd.contains('\n') { return; }
        self.typed.retain(|old| old != cmd);
        self.typed.insert(0, cmd.to_owned());
        self.typed.truncate(TYPED_MAX);
    }

    /// 앞세울 차례로 세운 명령 — 작을수록 앞. `take` 가 명령에서 견줄 몫을 잘라 준다(`None` 이면 상관없는 명령).
    fn ranked<'a>(&'a self, here: &Here, take: impl Fn(&'a str) -> Option<&'a str>) -> Vec<&'a str> {
        let dir = here.dir.as_deref();
        let root = dir.and_then(repo_root);
        let mut missing: HashSet<&str> = HashSet::new();
        let mut best: HashMap<&str, (Reverse<u8>, usize)> = HashMap::new();
        for (order, run) in self.runs.iter().enumerate() {
            let Some(found) = take(&run.cmd) else { continue };
            if matches!(run.exit, 126 | 127) {
                if !best.contains_key(found) { missing.insert(found); }
                continue;
            }
            let ran = Path::new(&run.dir);
            let near = if dir == Some(ran) { 4 } else if root.is_some_and(|root| ran.starts_with(root)) { 2 } else { 0 };
            let follows = u8::from(!here.after.is_empty() && run.after == here.after);
            let rank = (Reverse(near + follows), order);
            best.entry(found).and_modify(|old| *old = rank.min(*old)).or_insert(rank);
        }
        let known = self.runs.len();
        for (order, cmd) in self.typed.iter().chain(&self.plain).enumerate() {
            if let Some(found) = take(cmd) { best.entry(found).or_insert((Reverse(0), known + order)); }
        }
        let mut found: Vec<_> = best.into_iter().filter(|(found, _)| !missing.contains(found)).collect();
        found.sort_unstable_by_key(|(_, rank)| *rank);
        found.into_iter().map(|(found, _)| found).collect()
    }

    /// `line` 으로 시작하는 지난 명령.
    pub fn commands(&self, line: &str, here: &Here, max: usize) -> Vec<String> {
        if line.trim().is_empty() { return Vec::new(); }
        self.ranked(here, |cmd| (cmd.len() > line.len() && !cmd.contains('\n') && cmd.starts_with(line)).then_some(cmd)).into_iter()
            .filter(|cmd| !here.dir.as_deref().is_some_and(|dir| gone(cmd, dir)))
            .take(max).map(str::to_owned).collect()
    }

    /// `head` 바로 뒤에 왔던 낱말 — 완성 목록에서 자주 쓰던 것을 앞세운다.
    pub fn words_after(&self, head: &str, here: &Here) -> Vec<String> {
        self.ranked(here, |cmd| cmd.strip_prefix(head)?.split_whitespace().next()).into_iter().map(str::to_owned).collect()
    }
}

/// 흐린 글자 — 지난 명령, 없으면 치던 파일 이름. `line` 까지 든 온전한 글이다.
pub fn suggest(history: &ShellHistory, line: &str, here: &Here) -> Option<String> {
    history.commands(line, here, 1).pop()
        .or_else(|| Some(format!("{line}{}", rest_of_path(line, here.dir.as_deref()?)?)))
}

pub async fn term_suggest_get(Query(q): Query<HashMap<String, String>>) -> Json<Value> {
    static SHARED: Mutex<Option<ShellHistory>> = Mutex::new(None);
    let text = q.get("text").cloned().unwrap_or_default();
    let Some(session) = q.get("pane").and_then(|pane| kasa_pty::lookup_session(pane)) else {
        return Json(json!({ "ok": false, "error": "`pane` 이 필요해요" }));
    };
    let here = here(&session);
    let commands = tokio::task::spawn_blocking(move || {
        let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
        let history = shared.get_or_insert_default();
        history.refresh(kasa_socket::disk_guard::settings_path().map(|settings| runs_path(&settings)));
        history.commands(&text, &here, ROUTE_MAX)
    }).await.unwrap_or_default();
    Json(json!({ "ok": true, "commands": commands }))
}

/// 이 기계 셸 칸의 자리.
pub fn here(session: &kasa_pty::PtySession) -> Here {
    let after = session.blocks_arc().lock().unwrap_or_else(|e| e.into_inner()).back().map(|block| block.command.trim().to_owned());
    Here { dir: session.reported_cwd(), after: after.unwrap_or_default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn history(runs: &str, plain: &str) -> ShellHistory {
        ShellHistory { runs: parse_runs(runs), plain: parse_plain(plain), ..Default::default() }
    }

    fn at(dir: &Path) -> Here {
        Here { dir: Some(dir.to_owned()), after: String::new() }
    }

    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("kt-history-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    #[test]
    fn plain_history_keeps_the_newest_of_each_and_joins_continued_lines() {
        assert_eq!(parse_plain(": 1700000000:0;git status\n: 1700000001:0;cargo build\n: 1700000002:0;git status\n"), ["git status", "cargo build"]);
        assert_eq!(parse_plain("ls -la\ncd /tmp\nls -la\n"), ["ls -la", "cd /tmp"]);
        assert_eq!(parse_plain(": 1:0;echo one \\\ntwo\nls\n"), ["ls", "echo one \ntwo"]);
    }

    #[test]
    fn this_folder_then_this_repo_then_what_followed_then_the_newest() {
        let top = Folder::new("rank");
        let (repo, deep) = (top.0.join("repo"), top.0.join("repo/deep"));
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        let runs = format!(
            "0\t1\t{}\tcargo test deep\n0\t1\t{}\tcargo test repo\n0\t2\t/else\tgit pull\n0\t2\t/else\tcargo test followed\n0\t3\t/else\tcargo test newest\n",
            deep.display(), repo.display());
        let store = history(&runs, "cargo test old\n");
        assert_eq!(store.commands("cargo t", &at(&deep), 9), ["cargo test deep", "cargo test repo", "cargo test newest", "cargo test followed", "cargo test old"]);
        let here = Here { after: "git pull".into(), ..at(&top.0) };
        assert_eq!(store.commands("cargo t", &here, 1), ["cargo test followed"]);
    }

    #[test]
    fn mistyped_commands_and_gone_folders_are_left_out() {
        let top = Folder::new("gone");
        std::fs::create_dir_all(top.0.join("here now")).unwrap();
        let runs = format!("127\t1\t{0}\tgti status\n0\t1\t{0}\tcd away\n0\t1\t{0}\tcd here\\ now\n0\t1\t{0}\t./run.sh fast\n", top.0.display());
        let store = history(&runs, "gti status\ncd $HOME/x\n");
        assert!(store.commands("gt", &at(&top.0), 9).is_empty());
        assert_eq!(store.commands("cd ", &at(&top.0), 9), ["cd here\\ now", "cd $HOME/x"]);
        assert!(store.commands("./r", &at(&top.0), 9).is_empty());
        assert_eq!(store.commands("./r", &Here::default(), 9), ["./run.sh fast"], "다른 기기의 폴더는 있는지 가리지 않는다");
    }

    #[test]
    fn only_longer_single_line_commands_are_offered() {
        let mut store = history("", "echo a \\\nb\ncargo build\n");
        assert!(store.commands("cargo build", &Here::default(), 9).is_empty());
        assert!(store.commands("  ", &Here::default(), 9).is_empty());
        assert!(store.commands("echo", &Here::default(), 9).is_empty());
        store.record("cargo bench");
        store.record("cargo clean");
        store.record("cargo bench");
        assert_eq!(store.commands("cargo ", &Here::default(), 9), ["cargo bench", "cargo clean", "cargo build"]);
    }

    #[test]
    fn a_name_being_typed_is_finished_from_the_folder() {
        let top = Folder::new("names");
        std::fs::create_dir_all(top.0.join("src dir")).unwrap();
        std::fs::write(top.0.join("src dir/main.rs"), "").unwrap();
        std::fs::write(top.0.join("sra.txt"), "").unwrap();
        let store = ShellHistory::default();
        let full = |line: &str| suggest(&store, line, &at(&top.0));
        assert_eq!(full("cat sra"), Some("cat sra.txt".into()));
        assert_eq!(full("cd s"), Some("cd src\\ dir/".into()));
        assert_eq!(full(&format!("cat {}/src", top.0.display())), Some(format!("cat {}/src\\ dir/", top.0.display())));
        assert_eq!(full("cat "), None);
        assert_eq!(full("sra"), None, "첫 낱말은 명령이다");
        assert_eq!(full("git --s"), None);
    }

    #[test]
    fn words_that_followed_come_most_used_place_first() {
        let store = history("0\t1\t/a\tgit checkout main\n0\t1\t/b\tgit cherry-pick x\n0\t1\t/b\tgit checkout dev\n", "");
        assert_eq!(store.words_after("git ", &Here { dir: Some("/b".into()), after: String::new() }), ["checkout", "cherry-pick"]);
        assert_eq!(store.words_after("git checkout ", &Here { dir: Some("/a".into()), after: String::new() }), ["main", "dev"]);
    }

    #[test]
    fn the_runs_file_is_private_and_trimmed() {
        let top = Folder::new("file");
        let path = top.0.join("shell-runs.tsv");
        prepare(&path).unwrap();
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&path).unwrap().permissions()) & 0o777, 0o600);
        let line = format!("0\t1\t/a\techo {}\n", "x".repeat(200));
        std::fs::write(&path, line.repeat(6_000) + "0\t1\t/a\tlast one\n").unwrap();
        prepare(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(text.lines().count(), KEEP_RUNS);
        assert!(text.ends_with("last one\n"));
        assert_eq!(parse_runs(&text)[0].cmd, "last one");
    }
}
