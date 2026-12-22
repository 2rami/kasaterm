//! 재시작 복원을 에이전트 밖으로 — 앱을 다시 켠 뒤 같은 칸에서 nvim·ssh·dev 서버·`tail -f` 를 다시 켠다.
//!
//! 두 길이 있다. 프로그램이 OSC 7577 로 스스로 알린 명령(`kasa-pty` 의 받은편지함), 그리고 알리지 않는
//! 프로그램은 전경 작업의 argv 를 감지 규칙(`detect`)에 맞춰 본다. 둘 다 사람이 설정에서 켠 규칙만 쓴다 —
//! 기본은 모두 꺼짐이다(나중에 사람 권한으로 저절로 도는 명령이라서). claude·codex·agy 는 이 길을 타지 않고
//! 지금의 `--resume` 길(`session/restore.rs`)을 그대로 쓴다. 정본 문서: `docs/program-resume.md`.

mod detect;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::App;
use detect::Token;

pub(crate) const SETTINGS_KEY: &str = "program_resume";
pub(crate) const SAVE_KEY: &str = "resume";
/// 앱이 끝나기 1~2초 전에 스스로 끝난 주인은 살아 있던 것으로 본다(로그아웃처럼 칸 프로그램이 먼저 죽는 종료).
const EXIT_GRACE: Duration = Duration::from_secs(2);
const REFRESH_EVERY: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    Ssh,
    Editor,
    Tail,
    Dev,
    /// OSC 7577 로 스스로 알린 프로그램.
    Report,
}

impl Kind {
    pub(crate) const ALL: [Kind; 5] = [Kind::Ssh, Kind::Editor, Kind::Tail, Kind::Dev, Kind::Report];
    const DETECT: [Kind; 4] = [Kind::Ssh, Kind::Editor, Kind::Tail, Kind::Dev];

    pub(crate) fn key(self) -> &'static str {
        match self {
            Kind::Ssh => "ssh",
            Kind::Editor => "editor",
            Kind::Tail => "tail",
            Kind::Dev => "dev",
            Kind::Report => "report",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Kind::Ssh => "SSH 접속",
            Kind::Editor => "편집기",
            Kind::Tail => "로그 따라보기",
            Kind::Dev => "개발 서버",
            Kind::Report => "스스로 알리는 프로그램",
        }
    }

    pub(crate) fn hint(self) -> &'static str {
        match self {
            Kind::Ssh => "원격 명령 없이 접속한 ssh 호스트",
            Kind::Editor => "nvim·vim·hx·nano·micro 로 연 파일",
            Kind::Tail => "tail -f 로 보던 파일",
            Kind::Dev => "npm run dev·pnpm dev·python3 -m http.server",
            Kind::Report => "OSC 7577 로 다시 켤 명령을 알린 프로그램",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.key() == key)
    }
}

/// 규칙 하나. `dirs` 가 있으면 그 폴더(와 하위) 안에서만, `drop` 에 적은 플래그는 빼고 되살린다.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Rule {
    #[serde(default)]
    pub on: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dirs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drop: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Rules(HashMap<Kind, Rule>);

impl Rules {
    fn from_settings(settings: &Value) -> Self {
        let section = &settings[SETTINGS_KEY];
        Self(
            Kind::ALL
                .into_iter()
                .filter_map(|kind| {
                    let rule: Rule = serde_json::from_value(section.get(kind.key())?.clone()).ok()?;
                    Some((kind, rule))
                })
                .collect(),
        )
    }

    pub(crate) fn get(&self, kind: Kind) -> Rule {
        self.0.get(&kind).cloned().unwrap_or_default()
    }

    fn any_on(&self) -> bool {
        self.0.values().any(|rule| rule.on)
    }
}

static CACHE: Mutex<Option<(Option<SystemTime>, Rules)>> = Mutex::new(None);

/// 지금 규칙. settings.json 을 손으로 고쳐도 바로 따르게 파일 시각이 바뀌면 다시 읽는다.
pub(crate) fn rules() -> Rules {
    let stamp = crate::socket::settings_file_path()
        .and_then(|path| std::fs::metadata(path).ok())
        .and_then(|meta| meta.modified().ok());
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, rules)) = cache.as_ref().filter(|(at, _)| at.is_some() && *at == stamp) {
        return rules.clone();
    }
    let rules = Rules::from_settings(&crate::socket::read_settings());
    *cache = Some((stamp, rules.clone()));
    rules
}

/// 설정 화면의 켜기·끄기. 폴더·뺄 플래그는 그대로 둔다.
pub(crate) fn set_on(kind: Kind, on: bool) {
    let mut section = crate::socket::read_settings()[SETTINGS_KEY].clone();
    if !section.is_object() {
        section = json!({});
    }
    let mut rule: Rule = serde_json::from_value(section[kind.key()].clone()).unwrap_or_default();
    rule.on = on;
    section[kind.key()] = serde_json::to_value(&rule).unwrap_or_default();
    crate::socket::write_setting(SETTINGS_KEY, section);
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// 되살릴 것 하나 — 규칙을 거친 argv 와 폴더.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Plan {
    pub kind: Kind,
    pub argv: Vec<String>,
    pub cwd: Option<String>,
}

impl Plan {
    fn to_json(&self) -> Value {
        json!({"rule": self.kind.key(), "argv": self.argv, "cwd": self.cwd})
    }

    /// 사람에게 보일 명령. 명세: 보여 주는 명령은 반드시 escape 한다 — 허용된 글자 중에도 방향 바꾸기 같은
    /// 눈속임 문자가 있다.
    pub(crate) fn display(&self) -> String {
        display_command(&self.argv)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Skip {
    /// 그 규칙을 꺼 뒀다.
    Off,
    /// 폴더 제한 밖.
    Outside,
    /// 폴더가 사라졌다.
    Gone,
    /// 명령에 비밀값이 그대로 들어 있다.
    Secret,
    /// 저장본이 규칙과 안 맞거나 다시 켤 수 없는 환경(root).
    Unsupported,
}

impl Skip {
    pub(crate) fn reason(self) -> &'static str {
        match self {
            Skip::Off => "설정에서 꺼 둠",
            Skip::Outside => "허용한 폴더 밖",
            Skip::Gone => "폴더가 없어짐",
            Skip::Secret => "명령에 비밀값이 있음",
            Skip::Unsupported => "다시 켤 수 없는 명령",
        }
    }
}

/// 규칙을 거쳐 Plan 으로. 덩이 단위로 뺄 플래그를 빼서 값까지 함께 빠진다.
fn finish(kind: Kind, tokens: Vec<Token>, cwd: Option<String>, shell_cwd: Option<&str>, rule: &Rule) -> Result<Plan, Skip> {
    if !rule.on {
        return Err(Skip::Off);
    }
    let argv: Vec<String> = tokens
        .into_iter()
        .filter(|token| token.flag.as_ref().is_none_or(|flag| !rule.drop.iter().any(|d| d.trim_end_matches('=') == flag)))
        .flat_map(|token| token.words)
        .collect();
    if !rule.dirs.is_empty() && !cwd.as_deref().or(shell_cwd).is_some_and(|dir| inside(dir, &rule.dirs)) {
        return Err(Skip::Outside);
    }
    if crate::server_restore::contains_literal_secret(&argv.join(" ")) {
        return Err(Skip::Secret);
    }
    Ok(Plan { kind, argv, cwd })
}

/// 보고된 argv 를 덩이로. 보고한 프로그램의 플래그 모양은 모르니, 뺄 목록에 `--model=` 처럼 `=` 로 끝나게 적은
/// 플래그만 값 하나를 함께 가져간다(`--model x`·`--model=x` 둘 다).
fn report_tokens(argv: &[String], drop: &[String]) -> Vec<Token> {
    let mut out = vec![Token { flag: None, words: vec![argv[0].clone()] }];
    let mut it = argv[1..].iter();
    while let Some(arg) = it.next() {
        let named = drop.iter().find(|d| {
            let name = d.trim_end_matches('=');
            arg == name || (name.starts_with("--") && arg.strip_prefix(name).is_some_and(|v| v.starts_with('=')))
        });
        match named {
            Some(d) if d.ends_with('=') && arg == d.trim_end_matches('=') => {
                let mut words = vec![arg.clone()];
                words.extend(it.next().cloned());
                out.push(Token { flag: Some(arg.clone()), words });
            }
            Some(d) => out.push(Token { flag: Some(d.trim_end_matches('=').to_string()), words: vec![arg.clone()] }),
            None => out.push(Token { flag: None, words: vec![arg.clone()] }),
        }
    }
    out
}

/// `dir` 가 허용 폴더 중 하나와 같거나 그 안인가. 링크를 따라가 실제 경로로 비교하고, `~` 는 홈이다.
fn inside(dir: &str, allowed: &[String]) -> bool {
    let Ok(real) = std::fs::canonicalize(dir) else { return false };
    allowed.iter().any(|root| {
        let root = match root.strip_prefix('~') {
            Some(rest) => match kasa_socket::home_dir() {
                Some(home) => home.join(rest.trim_start_matches(['/', '\\'])),
                None => return false,
            },
            None => std::path::PathBuf::from(root),
        };
        root.is_absolute() && std::fs::canonicalize(&root).is_ok_and(|root| real.starts_with(root))
    })
}

fn display_command(argv: &[String]) -> String {
    argv.iter()
        .map(|arg| {
            let shown: String = arg
                .chars()
                .map(|c| if invisible(c) { format!("\\u{{{:04X}}}", c as u32) } else { c.to_string() })
                .collect();
            let plain = !shown.is_empty()
                && shown.chars().all(|c| c.is_alphanumeric() || "._-/:=@,+%^~".contains(c));
            if plain { shown } else { format!("'{}'", shown.replace('\'', "'\\''")) }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// 보이지 않거나 글 방향을 바꾸는 문자 — 화면의 명령이 실제와 다르게 읽히게 할 수 있다.
fn invisible(c: char) -> bool {
    c.is_control()
        || matches!(c as u32,
            0x00AD | 0x061C | 0x115F | 0x1160 | 0x180E | 0x200B..=0x200F | 0x202A..=0x202E
            | 0x2060..=0x206F | 0x3164 | 0xFE00..=0xFE0F | 0xFEFF | 0xFFA0 | 0xE0000..=0xE007F)
        || (c.is_whitespace() && c != ' ')
}

/// 저장한 레코드에 실린 것을 지금 규칙으로 다시 판정한다. 레코드에 없으면 None.
pub(crate) fn plan_saved(rec: &Value, rules: &Rules) -> Option<Result<Plan, Skip>> {
    let saved = rec.get(SAVE_KEY)?;
    Some(plan_from(saved, rec.get("cwd").and_then(Value::as_str), rules))
}

fn plan_from(saved: &Value, shell_cwd: Option<&str>, rules: &Rules) -> Result<Plan, Skip> {
    let kind = saved["rule"].as_str().and_then(Kind::from_key).ok_or(Skip::Unsupported)?;
    let argv: Vec<String> = serde_json::from_value(saved["argv"].clone()).map_err(|_| Skip::Unsupported)?;
    let cwd = saved["cwd"].as_str().map(str::to_string);
    let rule = rules.get(kind);
    if !rule.on {
        return Err(Skip::Off);
    }
    let program_ok = argv.first().is_some_and(|p| {
        !p.is_empty() && (std::path::Path::new(p).is_absolute() || (!p.starts_with('-') && !p.contains(['/', '\\'])))
    });
    if !program_ok || argv.iter().chain(&cwd).any(|s| s.chars().any(char::is_control)) {
        return Err(Skip::Unsupported);
    }
    if cwd.as_deref().is_some_and(|dir| !std::path::Path::new(dir).is_dir()) {
        return Err(Skip::Gone);
    }
    #[cfg(unix)]
    if unsafe { libc::geteuid() } == 0 {
        return Err(Skip::Unsupported);
    }
    let tokens = match kind {
        Kind::Report => report_tokens(&argv, &rule.drop),
        _ => detect::parse(kind, &argv).ok_or(Skip::Unsupported)?,
    };
    finish(kind, tokens, cwd, shell_cwd, &rule)
}

/// 복원 고르기 화면에 보일 한 줄 — 무엇을 다시 켤지, 안 켠다면 왜인지.
pub(crate) fn preview(rec: &Value) -> Option<String> {
    let argv: Vec<String> = serde_json::from_value(rec.get(SAVE_KEY)?["argv"].clone()).ok()?;
    let shown = display_command(&argv);
    Some(match plan_saved(rec, &rules())? {
        Ok(plan) => format!("다시 실행 · {}", plan.display()),
        Err(skip) => format!("다시 켜지 않음({}) · {shown}", skip.reason()),
    })
}

/// 저장된 프로그램의 이름(경로 뗀 첫 원소) — 복원 고르기 카드 이름.
pub(crate) fn preview_program(rec: &Value) -> Option<String> {
    let program = rec.get(SAVE_KEY)?["argv"].get(0)?.as_str()?;
    Some(display_command(&[detect::program_name(program)]))
}

/// 주인이 죽은 것을 처음 본 시각 — (세션 주소, pid). 저장은 이 유예 안이면 아직 산 것으로 친다.
static GONE: LazyLock<Mutex<HashMap<(usize, u32), Instant>>> = LazyLock::new(Mutex::default);

fn session_key(session: &kasa_pty::PtySession) -> usize {
    session as *const kasa_pty::PtySession as usize
}

/// 보고의 주인이 지금도 그 프로그램인가 — 같은 pid·같은 시작 시각이고, 실행 이름이 보고한 첫 원소와 같다
/// (`node <경로>/도구` 처럼 해석기로 뜬 것은 둘째 원소). 감싸서 exec 하는 보고는 exec 뒤에 맞는다.
fn owner_alive(rec: &kasa_pty::ResumeRecord) -> bool {
    let Some(now) = kasa_pty::proc_brief(rec.pid).filter(|_| kasa_pty::pid_alive(rec.pid)) else { return false };
    if rec.started.is_some() && now.started.is_some() && rec.started != now.started {
        return false;
    }
    let want = detect::program_name(&rec.argv[0]);
    let Some(argv) = kasa_pty::process_argv(rec.pid) else { return true };
    let argv = detect::normalize(&argv);
    let first = argv.first().map(|a| detect::program_name(a)).unwrap_or_default();
    let second = argv.get(1).map(|a| detect::program_name(a)).unwrap_or_default();
    let interpreter = matches!(first.as_str(), "node" | "nodejs" | "bun" | "deno" | "ruby" | "perl" | "sh" | "bash")
        || first.starts_with("python");
    same_name(&first, &want) || (interpreter && same_name(second.trim_end_matches(".js").trim_end_matches(".py"), &want))
}

/// 버전 번호만 다른 같은 프로그램(`python3`·`python3.12`)은 같은 것으로 본다.
fn same_name(a: &str, b: &str) -> bool {
    let core = |s: &str| s.to_ascii_lowercase().trim_end_matches(|c: char| c.is_ascii_digit() || c == '.').to_string();
    !a.is_empty() && core(a) == core(b)
}

fn owner_counts(session: &kasa_pty::PtySession, rec: &kasa_pty::ResumeRecord) -> bool {
    owner_alive(rec)
        || GONE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&(session_key(session), rec.pid))
            .is_none_or(|since| since.elapsed() < EXIT_GRACE)
}

/// 이 칸을 다시 켤 것 — 세션 저장이 leaf 에 싣는다. 켠 규칙이 없거나 되살릴 것이 없으면 None.
pub(crate) fn saved(session: &kasa_pty::PtySession) -> Option<Value> {
    if !session.owns_resume() || session.active_agent().is_some() {
        return None;
    }
    let rules = rules();
    if !rules.any_on() {
        return None;
    }
    let mut reports: Vec<_> = session.resume_records().into_iter().filter(|rec| owner_counts(session, rec)).collect();
    reports.sort_by_key(|rec| (rec.depth, std::cmp::Reverse(rec.time)));
    if let Some(rec) = reports.first() {
        let rule = rules.get(Kind::Report);
        let cwd = rec.cwd.clone().or_else(|| pid_cwd(rec.pid));
        if let Ok(plan) = finish(Kind::Report, report_tokens(&rec.argv, &rule.drop), cwd, None, &rule) {
            return Some(plan.to_json());
        }
    }
    let job = foreground_job(session)?;
    let argv = detect::normalize(&kasa_pty::process_argv(job)?);
    let cwd = pid_cwd(job);
    Kind::DETECT.into_iter().filter(|kind| rules.get(*kind).on).find_map(|kind| {
        let tokens = detect::parse(kind, &argv)?;
        finish(kind, tokens, cwd.clone(), None, &rules.get(kind)).ok().map(|plan| plan.to_json())
    })
}

fn pid_cwd(pid: u32) -> Option<String> {
    crate::socket::pid_cwd(pid).map(|p| p.to_string_lossy().into_owned())
}

/// 칸 셸의 전경 작업 대표(프로세스 묶음 우두머리). 셸이 전경이거나, 우두머리가 셸의 직접 자식이 아니거나
/// (다른 프로그램 아래에서 뜬 것), 파이프라인(셸의 자식 둘 이상이 한 묶음)이면 None — 일부만 되살리면 틀린다.
fn foreground_job(session: &kasa_pty::PtySession) -> Option<u32> {
    let table = kasa_pty::process_table_shared();
    let shell = kasa_pty::input_shell_pid(&table, session.shell_pid()?);
    let brief = kasa_pty::proc_brief(shell)?;
    let leader = brief.tpgid?;
    if Some(leader) == brief.pgid || kasa_pty::proc_brief(leader)?.ppid != shell {
        return None;
    }
    let piped = table
        .iter()
        .filter(|(pid, ppid, _)| *ppid == shell && *pid != leader)
        .any(|(pid, _, _)| kasa_pty::proc_brief(*pid).and_then(|b| b.pgid) == Some(leader));
    (!piped).then_some(leader)
}

/// 사람이 닫은 칸의 기록은 버린다(명세: 일부러 닫은 터미널의 기록은 지운다). 탭 안까지 걷는다.
pub(crate) fn strip(rec: &mut Value) {
    match rec {
        Value::Object(map) => {
            map.remove(SAVE_KEY);
            map.values_mut().for_each(strip);
        }
        Value::Array(items) => items.iter_mut().for_each(strip),
        _ => {}
    }
}

/// 칸에 칠 한 줄. POSIX·fish 는 `command` 로 같은 이름의 셸 함수·별칭을 건너뛴다.
fn typed_line(session: &kasa_pty::PtySession, ticket: &str) -> String {
    use kasa_socket::shell_line::ShellKind;
    let shell = session
        .shell_program()
        .map(str::to_string)
        .or_else(|| std::env::var("SHELL").ok())
        .and_then(|name| ShellKind::from_process_name(&name));
    let prefix = if matches!(shell, Some(ShellKind::Posix | ShellKind::Fish)) { "command " } else { "" };
    format!("{prefix}kasaterm-cli resume-exec {ticket}\r")
}

impl App {
    /// 복원한 셸 칸에 저장된 프로그램을 다시 켠다. 셸 프롬프트를 기다리는 900ms 는 에이전트 복원과 같은 줄을 탄다.
    pub(crate) fn restore_program(&mut self, id: &str, session: &Arc<kasa_pty::PtySession>, rec: &Value) {
        let plan = match plan_saved(rec, &rules()) {
            None | Some(Err(Skip::Off)) => return,
            Some(Ok(plan)) => plan,
            Some(Err(skip)) => {
                eprintln!("[resume] {id}: {}", skip.reason());
                self.set_toast(format!("{id} 칸 프로그램을 다시 켜지 않았어요({})", skip.reason()));
                return;
            }
        };
        let ticket = uuid::Uuid::new_v4().simple().to_string();
        if let Err(error) = kasa_socket::resume_exec::write_ticket(&ticket, &plan.argv, plan.cwd.as_deref()) {
            eprintln!("[resume] {id}: {error:#}");
            self.set_toast(format!("{id} 칸 프로그램을 다시 켜지 못했어요"));
            return;
        }
        let at = Instant::now() + Duration::from_millis(900);
        self.pending_restores.push((session.clone(), typed_line(session, &ticket), at));
    }

    fn live_ptys(&self) -> Vec<Arc<kasa_pty::PtySession>> {
        let stashed = self.sessions.iter().flatten().flat_map(|s| s.pty.values());
        self.pty.values().chain(stashed).cloned().collect()
    }

    /// 기록이 바뀌면 세션 저장을 다시 하게 하고, 스스로 끝난 주인의 기록은 유예 뒤 지운다.
    pub(crate) fn refresh_program_resume(&mut self) {
        static LAST: Mutex<Option<Instant>> = Mutex::new(None);
        static SUM: AtomicU64 = AtomicU64::new(0);
        {
            let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
            if last.is_some_and(|at| at.elapsed() < REFRESH_EVERY) {
                return;
            }
            *last = Some(Instant::now());
        }
        let sessions = self.live_ptys();
        let mut gone = GONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut seen = HashSet::new();
        let mut wake = false;
        for session in &sessions {
            let key = session_key(session);
            let mut expired = Vec::new();
            for rec in session.resume_records() {
                seen.insert((key, rec.pid));
                if owner_alive(&rec) {
                    gone.remove(&(key, rec.pid));
                    continue;
                }
                let since = *gone.entry((key, rec.pid)).or_insert_with(|| {
                    wake = true;
                    Instant::now()
                });
                if since.elapsed() >= EXIT_GRACE {
                    expired.push(rec.pid);
                }
            }
            if !expired.is_empty() {
                session.retain_resume_records(|rec| !expired.contains(&rec.pid));
            }
        }
        gone.retain(|k, _| seen.contains(k));
        drop(gone);
        // 유예가 끝날 때 한 번 더 깨운다 — 노는 앱은 이벤트가 없으면 이 틱이 안 돌아 지울 때를 놓친다.
        if wake {
            let proxy = self.proxy.clone();
            std::thread::spawn(move || {
                std::thread::sleep(EXIT_GRACE + REFRESH_EVERY);
                let _ = proxy.send_event(crate::UserEvent::Redraw);
            });
        }
        let sum = sessions.iter().map(|s| s.resume_revision()).fold(0u64, u64::wrapping_add);
        if SUM.swap(sum, Ordering::Relaxed) != sum {
            self.session_touched = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(kind: Kind, rule: Rule) -> Rules {
        Rules([(kind, rule)].into_iter().collect())
    }

    fn on() -> Rule {
        Rule { on: true, ..Rule::default() }
    }

    fn words(argv: &[&str]) -> Vec<String> {
        argv.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn every_rule_is_off_by_default() {
        let empty = Rules::from_settings(&json!({}));
        assert!(!empty.any_on());
        let saved = json!({"cwd": "/", "resume": {"rule": "ssh", "argv": ["ssh", "devbox"]}});
        assert_eq!(plan_saved(&saved, &empty), Some(Err(Skip::Off)));
        let parsed = Rules::from_settings(&json!({"program_resume": {"ssh": {"on": true, "drop": ["-A"]}}}));
        assert_eq!(parsed.get(Kind::Ssh), Rule { on: true, dirs: vec![], drop: vec!["-A".into()] });
        assert!(!parsed.get(Kind::Editor).on);
    }

    #[test]
    fn saved_commands_are_rechecked_against_current_rules_and_drop_flags_with_values() {
        let saved = json!({"cwd": "/", "resume": {"rule": "ssh", "argv": ["ssh", "-A", "-L", "8080:x:80", "devbox"]}});
        let mut rule = on();
        rule.drop = vec!["-A".into(), "-L".into()];
        let plan = plan_saved(&saved, &rules(Kind::Ssh, rule)).unwrap().unwrap();
        assert_eq!(plan.argv, words(&["ssh", "devbox"]));
        let remote = json!({"resume": {"rule": "ssh", "argv": ["ssh", "devbox", "rm", "-rf", "x"]}});
        assert_eq!(plan_saved(&remote, &rules(Kind::Ssh, on())), Some(Err(Skip::Unsupported)));
    }

    #[test]
    fn reports_drop_named_flags_and_their_declared_value() {
        let argv = words(&["agent", "--yolo", "--model", "big", "--session=1", "--theme=dark"]);
        let tokens = report_tokens(&argv, &["--yolo".into(), "--model=".into(), "--theme".into()]);
        let mut rule = on();
        rule.drop = vec!["--yolo".into(), "--model=".into(), "--theme".into()];
        let plan = finish(Kind::Report, tokens, None, None, &rule).unwrap();
        assert_eq!(plan.argv, words(&["agent", "--session=1"]));
    }

    #[test]
    fn folder_limits_follow_symlinks_and_refuse_unknown_cwd() {
        let base = std::env::temp_dir().join(format!("kt-resume-dirs-{}", std::process::id()));
        let inner = base.join("code/app");
        std::fs::create_dir_all(&inner).unwrap();
        let mut rule = on();
        rule.dirs = vec![base.join("code").to_string_lossy().into_owned()];
        let tokens = || vec![Token { flag: None, words: vec!["nvim".into()] }];
        assert!(finish(Kind::Editor, tokens(), Some(inner.to_string_lossy().into_owned()), None, &rule).is_ok());
        assert_eq!(finish(Kind::Editor, tokens(), Some(base.to_string_lossy().into_owned()), None, &rule), Err(Skip::Outside));
        assert_eq!(finish(Kind::Editor, tokens(), None, None, &rule), Err(Skip::Outside));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn commands_with_literal_secrets_are_never_saved() {
        let tokens = vec![
            Token { flag: None, words: vec!["tool".into()] },
            Token { flag: None, words: vec!["--token=ghp_abcdef".into()] },
        ];
        assert_eq!(finish(Kind::Report, tokens, None, None, &on()), Err(Skip::Secret));
    }

    #[test]
    fn missing_folder_is_not_resumed() {
        let saved = json!({"resume": {"rule": "report", "argv": ["tool"], "cwd": "/definitely/missing/7577"}});
        assert_eq!(plan_saved(&saved, &rules(Kind::Report, on())), Some(Err(Skip::Gone)));
    }

    #[test]
    fn display_escapes_invisible_and_direction_marks() {
        let shown = display_command(&words(&["nvim", "a\u{202E}txt.rs", "my file", ""]));
        assert_eq!(shown, "nvim 'a\\u{202E}txt.rs' 'my file' ''");
    }

    #[test]
    fn strip_removes_records_from_tabs_too() {
        let mut rec = json!({"resume": {"rule": "ssh"}, "tabs": [{"resume": {"rule": "tail"}, "cwd": "/"}]});
        strip(&mut rec);
        assert_eq!(rec, json!({"tabs": [{"cwd": "/"}]}));
    }
}
