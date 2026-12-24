//! 폰의 「지금 보는 칸」 시트가 읽는 칸 하나의 사실 — 칸 종류·폴더·모델·추론 강도·mod 사실·그 칸 프로세스 트리의 listen 포트.
//! `/term/pane-info`(`kasa_http::pane_info`)가 기다리는 동안 mod 신호와 1초 간격으로 다시 부른다.
use super::*;
use kasa_students::claude_mod::FocusFacts;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

const PORTS_SLOW: Duration = Duration::from_secs(10);
/// 프로세스가 막 뜨면 listen 은 조금 뒤에 선다 — 그때 한 번 더 본다.
const PORTS_LATE: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
struct Port {
    port: u16,
    /// 그 포트를 쥔 프로세스 이름.
    name: String,
    /// 표준 서비스 이름이나 그 서버가 응답한 `<title>`.
    site: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
struct Card {
    pane: String,
    /// `claude`·`codex`·`agy` — 셸뿐이면 빈 값.
    harness: String,
    shell: String,
    /// 에이전트가 아닌 칸에서 셸 위에 지금 도는 프로그램. 없으면 빈 값.
    program: String,
    cwd: String,
    model: String,
    effort: String,
    /// 연결 mod 가 알린 지금(claude 칸만).
    facts: Option<FocusFacts>,
    ports: Vec<Port>,
}

/// 폰에 답할 창구를 잇는다. 앱이 한 번 부른다.
pub(crate) fn start(sites: info::SiteCache, backend: Arc<socket::PtyBackend>) {
    let _ = SITES.set(sites);
    kasa_http::pane_info::set_provider(move |pane| {
        let (card, print) = observe(pane, &backend)?;
        Some((serde_json::to_value(card).ok()?, print))
    });
}

fn name_of(comm: &str) -> String {
    comm.rsplit('/').next().unwrap_or(comm).trim_start_matches('-').to_string()
}

/// 셸 아래 프로세스 전부(셸 제외). 프로세스 표의 고리에 갇히지 않게 본 pid 는 다시 안 간다.
fn tree(table: &[(u32, u32, String)], shell_pid: u32) -> Vec<(u32, String)> {
    let mut children: HashMap<u32, Vec<(u32, &str)>> = HashMap::new();
    for (pid, ppid, comm) in table {
        children.entry(*ppid).or_default().push((*pid, comm));
    }
    let mut out = Vec::new();
    let mut seen = HashSet::from([shell_pid]);
    let mut stack = vec![shell_pid];
    while let Some(pid) = stack.pop() {
        for (child, comm) in children.get(&pid).into_iter().flatten() {
            if seen.insert(*child) {
                out.push((*child, name_of(comm)));
                stack.push(*child);
            }
        }
    }
    out
}

fn hash_of(value: impl Hash) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

struct PortsSeen {
    print: u64,
    due: Instant,
    list: Vec<Port>,
    reading: bool,
}

static PORTS: LazyLock<Mutex<HashMap<String, PortsSeen>>> = LazyLock::new(Default::default);
/// 포트가 응답한 제목 — 하단바 포트 수집과 같은 캐시를 써서 같은 서버에 두 번 묻지 않는다.
static SITES: std::sync::OnceLock<info::SiteCache> = std::sync::OnceLock::new();

fn sites() -> &'static info::SiteCache {
    SITES.get_or_init(Default::default)
}

/// 칸 프로세스 트리가 listen 중인 포트 — 지금 아는 것을 바로 준다. 프로세스가 바뀌었거나 느린 주기가 지났으면 뒤에서
/// 다시 읽고(lsof 는 0.4초쯤 걸린다 — mod 사실이 그것을 기다리면 안 된다), 다음 물음이 새 목록을 받는다.
fn ports_of(pane: &str, procs: &[(u32, String)]) -> Vec<Port> {
    let mut pids: Vec<u32> = procs.iter().map(|(pid, _)| *pid).collect();
    pids.sort_unstable();
    let print = hash_of(&pids);
    let now = Instant::now();
    let mut map = PORTS.lock().unwrap();
    let seen = map.entry(pane.to_string()).or_insert_with(|| PortsSeen { print: 0, due: now, list: Vec::new(), reading: false });
    if seen.reading || (seen.print == print && now < seen.due) {
        return seen.list.clone();
    }
    seen.reading = true;
    let changed = seen.print != print;
    let (pane, names) = (pane.to_string(), procs.iter().cloned().collect::<HashMap<u32, String>>());
    std::thread::spawn(move || {
        let mine: Vec<(u16, u32)> = if names.is_empty() {
            Vec::new()
        } else {
            info::listening_ports().into_iter().filter(|(_, pid)| names.contains_key(pid)).collect()
        };
        info::probe_sites(&mine, sites());
        let mut list: Vec<Port> = mine
            .iter()
            .map(|(port, pid)| Port { port: *port, name: names.get(pid).cloned().unwrap_or_default(), site: info::site_label(*port, None, sites()) })
            .collect();
        list.dedup_by_key(|p| p.port);
        // 프로세스가 막 바뀌었으면 listen 이 늦게 선다 — 곧 한 번 더.
        let due = Instant::now() + if changed { PORTS_LATE } else { PORTS_SLOW };
        PORTS.lock().unwrap().insert(pane, PortsSeen { print, due, list, reading: false });
    });
    seen.list.clone()
}

/// 칸 하나의 지금과, 나이를 뺀 사실의 지문. 막는 일(프로세스 표·포트)이 있어 GUI 스레드 밖에서 부른다.
fn observe(pane: &str, backend: &socket::PtyBackend) -> Option<(Card, u64)> {
    let session = kasa_pty::lookup_session(pane)?;
    let shell_pid = session.shell_pid()?;
    let table = kasa_pty::process_table_shared();
    let procs = tree(&table, shell_pid);
    let harness = kasa_pty::agent_for_shell(&table, shell_pid).map(|kind| kind.as_str().to_string()).unwrap_or_default();
    // 셸이 지금 앞에 세운 것 — 가장 늦게 뜬 직속 자식.
    let program = if harness.is_empty() {
        table.iter().filter(|(_, ppid, _)| *ppid == shell_pid).max_by_key(|(pid, _, _)| *pid).map(|(_, _, comm)| name_of(comm)).unwrap_or_default()
    } else {
        String::new()
    };
    let cwd = session
        .reported_cwd()
        .or_else(|| socket::pid_cwd(shell_pid))
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (model, effort) = backend.agent_cfg_snapshot().remove(pane).unwrap_or_default();
    let card = Card {
        pane: pane.to_string(),
        harness,
        shell: table.iter().find(|(pid, _, _)| *pid == shell_pid).map(|(_, _, comm)| name_of(comm)).unwrap_or_default(),
        program,
        cwd,
        model,
        effort,
        facts: kasa_students::claude_mod::focus_facts(pane),
        ports: ports_of(pane, &procs),
    };
    let print = fingerprint(&card);
    Some((card, print))
}

/// 나이(흐르는 시간)를 뺀 지문 — 같으면 폰에 답할 까닭이 없다.
fn fingerprint(card: &Card) -> u64 {
    let mut still = card.clone();
    if let Some(facts) = still.facts.as_mut() {
        facts.tools.iter_mut().chain(facts.recent.iter_mut()).for_each(|t| t.age_ms = 0);
        facts.background.iter_mut().for_each(|t| t.age_ms = 0);
        if let Some(ask) = facts.ask.as_mut() {
            ask.age_ms = 0;
        }
    }
    hash_of(serde_json::to_string(&still).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use kasa_students::claude_mod::FocusTool;

    #[test]
    fn the_tree_walks_every_descendant_once_even_through_a_cycle() {
        let table = vec![(10, 1, "-zsh".into()), (11, 10, "/usr/bin/node".into()), (12, 11, "esbuild".into()), (13, 99, "other".into()), (14, 14, "loop".into())];
        let mut found = tree(&table, 10);
        found.sort();
        assert_eq!(found, [(11, "node".to_string()), (12, "esbuild".to_string())]);
    }

    #[test]
    fn ages_do_not_change_the_fingerprint_but_a_new_tool_does() {
        let tool = FocusTool { tool: "Bash".into(), label: "npm test".into(), age_ms: 10, ..Default::default() };
        let mut card = Card { pane: "%1".into(), harness: "claude".into(), facts: Some(FocusFacts { tools: vec![tool.clone()], ..Default::default() }), ..Default::default() };
        let print = fingerprint(&card);
        card.facts.as_mut().unwrap().tools[0].age_ms = 9000;
        assert_eq!(fingerprint(&card), print);
        card.facts.as_mut().unwrap().tools.push(FocusTool { tool: "Read".into(), ..tool });
        assert_ne!(fingerprint(&card), print);
    }
}
