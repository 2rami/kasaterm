//! 파일 잡기 — 한 칸이 고치고 아직 커밋하지 않은 파일을 다른 칸이 덮어쓰지 않게 한다.
//!
//! 편집을 허락할 때마다 그 파일을 그 세션이 잡았다고 적는다(`claims.json`). 잡은 뒤 커밋이 없고 파일이 git 에서 아직
//! 더럽고 잡은 세션이 살아 있으면 남의 편집을 막는다. 커밋·되돌리기·칸 닫기로 저절로 풀리고, 넘길 때는
//! `kasaterm-cli release` 로 놓는다. 못 가르면 막지 않는다 — 가드는 틀려도 열리는 쪽이어야 한다.
//!
//! 고치기 전에 물어볼 수 있는 하네스(claude)는 [`take`] 로 막는다. Codex 는 고친 뒤에야 알 수 있어 [`seize`] 로 잡아 두고,
//! 남이 잡은 파일이었으면 양쪽에 알린다.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::guidance::Lang;

/// 이보다 오래된 기록은 쓸 때 걷는다 — 그 사이 커밋이 없었더라도 잡은 세션은 대개 끝났다.
const TTL: f64 = 7.0 * 24.0 * 3600.0;
/// 허락은 났지만 아직 안 써진 편집. 그 사이 온 남의 편집에게 파일은 깨끗해 보인다.
const IN_FLIGHT: f64 = 3.0;
/// 레포 밖 파일은 커밋으로 풀 수 없다 — 방금 고친 동안만 막는다.
const LOOSE: f64 = 15.0;
const GIT_LIMIT: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Claim {
    pub session: String,
    pub pane: String,
    pub ts: f64,
}

/// 살아 있는 칸 하나 — 세션 id 로 찾는다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pane {
    pub surface: String,
    pub character: String,
    pub title: String,
}

type Claims = BTreeMap<String, Claim>;

fn store() -> Result<PathBuf> {
    // 검증 실행은 협업 상태를 가른다 — 잡기도 같은 뿌리에 둔다.
    let root = crate::isolated_collab_root()
        .or_else(|| crate::home_dir().map(|home| home.join(".config/kasaterm")))
        .context("홈 폴더를 찾지 못했다")?;
    Ok(root.join("claims.json"))
}

fn load(path: &Path) -> Claims {
    let entries: BTreeMap<String, serde_json::Value> =
        std::fs::read(path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    entries.into_iter().filter_map(|(file, claim)| Some((file, serde_json::from_value(claim).ok()?))).collect()
}

/// 잠그고 읽어 고친 뒤 한 번에 바꿔 쓴다 — 여러 프로세스가 같은 파일을 쓴다.
fn update<R>(path: &Path, change: impl FnOnce(&mut Claims) -> R) -> Result<R> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let lock = std::fs::File::options().create(true).append(true).open(path.with_extension("json.lock"))?;
    lock.lock()?;
    let mut claims = load(path);
    let result = change(&mut claims);
    let fresh = path.with_extension(format!("json.{}.tmp", std::process::id()));
    std::fs::write(&fresh, serde_json::to_vec_pretty(&claims)?)?;
    std::fs::rename(&fresh, path)?;
    Ok(result)
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64()
}

/// 같은 파일을 심링크로 불러도 한 칸이다. 새 파일은 아직 없으니 폴더까지만 푼다.
fn real(file: &Path) -> PathBuf {
    std::fs::canonicalize(file).unwrap_or_else(|_| match (file.parent().and_then(|dir| std::fs::canonicalize(dir).ok()), file.file_name()) {
        (Some(dir), Some(name)) => dir.join(name),
        _ => file.to_path_buf(),
    })
}

/// 그 파일이 든 폴더에서 git. 레포 밖이거나 실패·지연이면 `None`.
fn git(file: &Path, args: &[&str]) -> Option<String> {
    let dir = file.ancestors().skip(1).find(|dir| dir.is_dir())?;
    let mut command = crate::process::no_window_command("git");
    command.arg("-C").arg(dir).args(args).arg("--").arg(file).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    crate::process::output_within(command, GIT_LIMIT).filter(|out| out.status.success()).map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn held_at<'a>(path: &Path, file: &Path, session: &str, pane: &str, live: &'a HashMap<String, Pane>) -> Option<(Claim, &'a Pane)> {
    let claim = load(path).remove(real(file).to_str()?)?;
    if claim.session == session || claim.pane == pane {
        return None;
    }
    let holder = live.get(&claim.session)?;
    let age = now() - claim.ts;
    let held = match git(&real(file), &["status", "--porcelain"]) {
        None => age < LOOSE,
        Some(status) => {
            let committed = git(&real(file), &["log", "-1", "--format=%ct"]).and_then(|at| at.trim().parse::<f64>().ok()).unwrap_or(0.0);
            // 잡은 뒤 커밋이 있었으면 지금 더러운 것은 다른 누군가의 새 변경이다.
            claim.ts > committed && (!status.trim().is_empty() || age < IN_FLIGHT)
        }
    };
    held.then_some((claim, holder))
}

/// 이 편집을 막을 까닭. 없으면 이 칸이 파일을 잡는다.
pub fn take(file: &Path, session: &str, pane: &str, live: &HashMap<String, Pane>, lang: Lang) -> Option<String> {
    let (claim, holder) = seize(file, session, pane, live)?;
    Some(reason(file, &claim, holder, lang))
}

/// 이 칸이 파일을 잡는다. 남이 잡고 있으면 그대로 두고 그 칸을 준다.
pub fn seize<'a>(file: &Path, session: &str, pane: &str, live: &'a HashMap<String, Pane>) -> Option<(Claim, &'a Pane)> {
    let path = store().ok()?;
    if let Some(held) = held_at(&path, file, session, pane, live) {
        return Some(held);
    }
    if !session.is_empty() {
        if let Some(key) = real(file).to_str() {
            let claim = Claim { session: session.into(), pane: pane.into(), ts: now() };
            // 못 적어도 편집까지 막지는 않는다.
            let _ = update(&path, |claims| {
                claims.retain(|_, claim| now() - claim.ts <= TTL);
                claims.insert(key.to_string(), claim);
            });
        }
    }
    None
}

/// 이 칸이 잡은 것을 놓는다(`files` 가 비면 전부). 놓은 개수.
pub fn release(pane: &str, files: &[PathBuf]) -> Result<usize> {
    let wanted: Vec<PathBuf> = files.iter().map(|file| real(file)).collect();
    update(&store()?, |claims| {
        let before = claims.len();
        claims.retain(|file, claim| claim.pane != pane || !(wanted.is_empty() || wanted.iter().any(|w| w == Path::new(file))));
        before - claims.len()
    })
}

impl Pane {
    /// `시오(%9)`, 캐릭터가 없으면 `%9`.
    pub fn name(&self) -> String {
        if self.character.is_empty() { self.surface.clone() } else { format!("{}({})", self.character, self.surface) }
    }
}

fn reason(file: &Path, claim: &Claim, holder: &Pane, lang: Lang) -> String {
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let minutes = ((now() - claim.ts) / 60.0).max(0.0) as u64;
    let who = holder.name();
    let title: String = holder.title.chars().take(70).collect();
    let (file, surface) = (file.display(), &holder.surface);
    match lang {
        Lang::Ko => {
            let doing = if title.is_empty() { String::new() } else { format!(" (지금: {title})") };
            let since = if minutes == 0 { "방금".to_string() } else { format!("{minutes}분 전부터") };
            format!(
                "{who}이 '{name}'을(를) 고친 뒤 아직 커밋하지 않아 잡고 있어요({since}){doing}. 커밋하거나 되돌리기 전까지 다른 칸은 \
                 이 파일을 못 고쳐요. 급하면 `kasaterm-cli tell {surface} '…'` 로 커밋을 부탁하거나, 그 칸에서 `kasaterm-cli release '{file}'` 로 \
                 놓아 달라고 하세요. 독립된 일이면 다른 파일부터 하세요. 사용자가 정할 일은 사용자에게 직접 물으세요."
            )
        }
        Lang::En => {
            let doing = if title.is_empty() { String::new() } else { format!(" (now: {title})") };
            let since = if minutes == 0 { "just now".to_string() } else { format!("{minutes} min ago") };
            format!(
                "{who} changed '{name}' {since} and has not committed it yet{doing}. Until it is committed or reverted, other panes cannot \
                 edit this file. If it is urgent, ask for a commit with `kasaterm-cli tell {surface} '…'`, or ask that pane to run \
                 `kasaterm-cli release '{file}'`. If your work is independent, start with other files. Ask the user directly about anything the user should decide."
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: (&str, &str) = ("session-a", "%9");
    const B: (&str, &str) = ("session-b", "%6");

    struct Rig {
        root: PathBuf,
        store: PathBuf,
        file: PathBuf,
        live: HashMap<String, Pane>,
    }

    impl Rig {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("kt-claims-{name}-{}-{}", std::process::id(), now()));
            let repo = root.join("repo");
            std::fs::create_dir_all(&repo).unwrap();
            std::fs::write(repo.join("a.rs"), "one\n").unwrap();
            let pane = |surface: &str, character: &str| Pane { surface: surface.into(), character: character.into(), title: String::new() };
            let live = HashMap::from([(A.0.to_string(), pane(A.1, "시오")), (B.0.to_string(), pane(B.1, "키리"))]);
            let rig = Rig { store: root.join("claims.json"), file: repo.join("a.rs"), root, live };
            rig.git(&["init", "-q"]);
            rig.commit("init");
            rig
        }

        fn git(&self, args: &[&str]) {
            let dir = self.file.parent().unwrap();
            assert!(std::process::Command::new("git").arg("-C").arg(dir).args(["-c", "user.name=t", "-c", "user.email=t@t"]).args(args).status().unwrap().success());
        }

        fn commit(&self, message: &str) {
            self.git(&["add", "."]);
            self.git(&["commit", "-qm", message]);
        }

        /// 그 칸의 편집 한 번. 허락이면 파일을 실제로 고친다.
        fn edit(&self, who: (&str, &str), file: &Path) -> bool {
            if held_at(&self.store, file, who.0, who.1, &self.live).is_some() {
                return false;
            }
            let claim = Claim { session: who.0.into(), pane: who.1.into(), ts: now() };
            update(&self.store, |claims| claims.insert(real(file).to_str().unwrap().into(), claim)).unwrap();
            let body = std::fs::read_to_string(file).unwrap_or_default();
            std::fs::write(file, format!("{body}{}\n", who.1)).unwrap();
            true
        }

        /// 잡은 지 `seconds` 지난 것으로 — 커밋 시각이 초 단위라 기다리는 대신 옮긴다.
        fn age(&self, seconds: f64) {
            update(&self.store, |claims| claims.values_mut().for_each(|claim| claim.ts -= seconds)).unwrap();
        }
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn an_uncommitted_edit_holds_the_file_against_others() {
        let rig = Rig::new("hold");
        assert!(rig.edit(A, &rig.file));
        assert!(!rig.edit(B, &rig.file));
        assert!(rig.edit(A, &rig.file), "잡은 본인은 계속 고친다");
        let fresh = rig.file.with_file_name("b.rs");
        assert!(rig.edit(A, &fresh));
        assert!(!rig.edit(B, &fresh), "새 파일도 잡힌다");
    }

    #[test]
    fn a_commit_or_a_revert_releases_it() {
        let rig = Rig::new("commit");
        assert!(rig.edit(A, &rig.file));
        rig.age(5.0);
        rig.commit("a");
        assert!(rig.edit(B, &rig.file));
        assert!(!rig.edit(A, &rig.file), "커밋 뒤 새로 고친 쪽이 잡는다");
        rig.age(5.0);
        rig.git(&["checkout", "--", "a.rs"]);
        assert!(rig.edit(A, &rig.file));
    }

    #[test]
    fn an_edit_that_is_not_written_yet_already_holds() {
        let rig = Rig::new("flight");
        update(&rig.store, |claims| claims.insert(real(&rig.file).to_str().unwrap().into(), Claim { session: A.0.into(), pane: A.1.into(), ts: now() + 1.0 })).unwrap();
        assert!(!rig.edit(B, &rig.file));
        rig.age(10.0);
        assert!(rig.edit(B, &rig.file), "고치지 않고 지나간 잡기는 풀린다");
    }

    #[test]
    fn a_closed_pane_or_an_unreadable_record_never_holds() {
        let mut rig = Rig::new("closed");
        assert!(rig.edit(A, &rig.file));
        rig.live.remove(A.0);
        assert!(rig.edit(B, &rig.file));
        std::fs::write(&rig.store, "not json").unwrap();
        assert!(rig.edit(B, &rig.file));
    }

    #[test]
    fn a_file_outside_git_holds_only_for_a_moment() {
        let rig = Rig::new("loose");
        let loose = rig.root.join("loose.txt");
        assert!(rig.edit(A, &loose));
        assert!(!rig.edit(B, &loose));
        rig.age(LOOSE);
        assert!(rig.edit(B, &loose));
    }

    #[test]
    fn the_reason_names_the_holder_and_the_way_out() {
        let holder = Pane { surface: "%9".into(), character: "시오".into(), title: "메모".into() };
        let claim = Claim { session: A.0.into(), pane: A.1.into(), ts: now() - 130.0 };
        for lang in [Lang::Ko, Lang::En] {
            let text = reason(Path::new("/repo/a.rs"), &claim, &holder, lang);
            assert!(text.contains("시오(%9)") && text.contains("kasaterm-cli release '/repo/a.rs'") && text.contains("메모") && text.contains('2'), "{text}");
        }
    }
}
