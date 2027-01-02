//! Identity belongs to a harness run/conversation, never to an empty terminal.
use super::*;

/// 이름을 정하는 순서: 사용자가 고른 것 > 이어 여는 대화의 학생 > **이 자리에 앉았던 학생** > 다음 차례.
///
/// 셋째가 2026-09-17 에 들어왔다. pane 에서 claude 를 껐다 다시 켜면 그 자리의 학생(비석
/// `pane_last_seat`)이 아직 다른 곳에 안 앉았는데도 다음 차례를 뽑아, 사용자 눈에는 「재시작했더니
/// 코사메가 츠유로 바뀌었다」로 보였다. 앱 안 `/resume` 으로 옛 대화를 이어 붙이면 대화는 옛
/// 학생 것인데 이름·말투는 새 학생인 상태가 된다. 같은 자리 재시작은 같은 학생이 맞는다 — 새
/// 학생은 다른 pane 이거나, 그 학생이 이미 다른 자리에 앉았을 때만.
fn choose<'a>(requested: Option<&'a str>, resumed: Option<&'a str>, seated: Option<&'a str>, next: Option<&'a str>) -> Option<&'a str> {
    // 빈 이름은 후보가 아니다 — 앞자리가 빈 문자열이면 뒷자리로 넘어간다(빈 비석이 다음 차례를 막지 않게).
    [requested, resumed, seated, next].into_iter().flatten().find(|name| !name.is_empty())
}

/// 그 실행을 품은 칸. 어느 칸도 품지 않았으면 부른 번호 그대로.
fn actual_pane<'a>(claimed: &'a str, mut panes: impl Iterator<Item = &'a str>, hosts: impl Fn(&str) -> bool) -> &'a str {
    if hosts(claimed) { return claimed; }
    panes.find(|id| hosts(id)).unwrap_or(claimed)
}

/// `pid` 가 `ancestor` 아래에서 뜬 프로세스인가.
pub(crate) fn descends_from(table: &[(u32, u32, String)], pid: u32, ancestor: u32) -> bool {
    let mut cur = pid;
    for _ in 0..64 {
        let Some(&(_, parent, _)) = table.iter().find(|(p, _, _)| *p == cur) else { return false };
        if parent == ancestor { return true; }
        if parent <= 1 || parent == cur { return false; }
        cur = parent;
    }
    false
}

fn identity_json(roster: Option<&serde_json::Value>, name: &str, launch_token: &str) -> anyhow::Result<serde_json::Value> {
    let persona = if socket::read_claude_persona() {
        kasa_characters::character::persona_for_any(name)
            .ok_or_else(|| anyhow::anyhow!("assigned character has no instructions"))?
    } else { String::new() };
    let model = roster.and_then(|r| kasa_characters::character::model_for(r, name)).unwrap_or_default();
    let backend = roster.and_then(|r| kasa_characters::character::backend_for(r, name)).unwrap_or_default();
    Ok(serde_json::json!({"character": name, "persona": persona, "slug": crate::theme::agent_slug(name),
        "model": model, "backend": backend, "launch_token": launch_token}))
}

pub(crate) struct IdentityReplay {
    launch_id: String,
    surface_key: String,
    pid: u32,
    reply: serde_json::Value,
}

impl App {
    pub(crate) fn prepare_agent_identity_request(
        &mut self, pane: &str, sid: &str, requested: &str, pid: u32, launch_id: &str,
    ) -> anyhow::Result<serde_json::Value> {
        let pane = &self.launch_pane(pane, pid);
        let mut reply = self.replayed_agent_identity(pane, sid, requested, pid, launch_id)?;
        // 실행 도우미가 이 번호로 칸 환경을 바로잡는다 — 훅·CLI 가 어긋난 번호로 계속 부르지 않게.
        reply["pane"] = serde_json::json!(pane);
        Ok(reply)
    }

    /// 실행이 **실제로 도는** 칸. 셸이 쥔 번호는 띄울 때 굳는데 앱 밖에 살아남은 셸은 다시 붙으며 다른 번호를
    /// 받을 수 있다 — 옛 번호를 믿으면 「없는 칸」으로 막히거나, 그 번호를 물려받은 남의 칸에 학생이 앉는다.
    /// 어느 칸에도 없는 실행(tmux 표본)은 부른 번호를 그대로 둔다.
    fn launch_pane(&self, claimed: &str, pid: u32) -> String {
        let table = std::cell::OnceCell::new();
        let hosts = |id: &str| {
            self.pty.get(id).filter(|_| !kasa_remote::remote::is_remote_pane(id)).is_some_and(|session| {
                session.hosts_process(pid) == Some(true)
                    || session.shell_pid().is_some_and(|shell| descends_from(table.get_or_init(kasa_pty::fresh_process_table), pid, shell))
            })
        };
        actual_pane(claimed, self.pty.keys().map(String::as_str), hosts).to_string()
    }

    fn replayed_agent_identity(
        &mut self, pane: &str, sid: &str, requested: &str, pid: u32, launch_id: &str,
    ) -> anyhow::Result<serde_json::Value> {
        if launch_id.is_empty() {
            return self.prepare_agent_identity(pane, sid, requested, pid);
        }
        if let Some(previous) = self.agent_identity_replays.get(pane).filter(|entry| entry.launch_id == launch_id) {
            anyhow::ensure!(
                kasa_collab::surface_keys::get(pane).as_deref() == Some(previous.surface_key.as_str())
                    && previous.pid == pid,
                "launch identity has changed"
            );
            return Ok(previous.reply.clone());
        }
        // The GUI may finish after the HTTP reply times out. Reuse that
        // snapshot so a retry cannot seat another student for the same run.
        let reply = self.prepare_agent_identity(pane, sid, requested, pid)?;
        self.agent_identity_replays.insert(pane.to_string(), IdentityReplay {
            launch_id: launch_id.to_string(),
            surface_key: kasa_collab::surface_keys::ensure(pane),
            pid,
            reply: reply.clone(),
        });
        Ok(reply)
    }

    /// 이 pane 에 앉은 하네스 **아래에서** 뜬 실행(그 학생의 Bash 도구가 친 `claude --version` 같은 것)은
    /// 자리를 새로 받지 않고 앉은 학생을 빌린다. 받게 두면 그 짧은 실행이 끝날 때 자리째 걷혀, 계속 도는
    /// 원래 학생의 이름표가 비고 그 학생이 다음 pane 에 또 배정된다(2026-10-01 %14 나래).
    ///
    /// 칸 터미널 밖에서 뜬 실행도 같다. 학생이 tmux 로 띄운 표본 claude 는 칸의 환경을 물려받아 이 칸
    /// 이름으로 묻지만, tmux 서버가 떨어져 나가 하네스의 자손이 아니다 — 조상으로는 못 거른다
    /// (2026-10-14 %6 쿠모: 표본 넷이 자리를 차례로 받았다 놓아 미니맵이 로고로 떨어졌다).
    fn nested_launch_identity(&self, pane: &str, pid: u32) -> anyhow::Result<Option<serde_json::Value>> {
        // 앱을 다시 켜면 누가 앉았는지의 기록은 비지만, 앱 밖에 살아남은 칸의 하네스는 계속 돈다. 기록만 보면 그 학생이
        // 띄운 짧은 실행이 새 주인이 됐다가 끝나며 자리를 비운다(2026-12-30 %17 아사히).
        let tracked = self.pane_agent_launches.get(pane).copied();
        let Some(harness) = tracked.or_else(|| self.pty.get(pane)?.active_agent_pid().map(|(_, pid)| pid)) else { return Ok(None) };
        if harness == pid { return Ok(None); }
        let name = self.seated_student(pane);
        if name.is_empty() { return Ok(None); }
        let elsewhere = self.pty.get(pane).and_then(|s| s.hosts_process(pid)) == Some(false);
        if !elsewhere && !descends_from(&kasa_pty::fresh_process_table(), pid, harness) { return Ok(None); }
        let token = self.file_tree.instruction_launches.get(pane).cloned().unwrap_or_default();
        identity_json(kasa_characters::character::roster_in_use().as_ref(), &name, &token).map(Some)
    }

    /// 이 칸에서 도는 하네스의 학생 — 실행 때 받은 이름, 이름표, 대화에 굳은 이름 차례로 본다.
    fn seated_student(&self, pane: &str) -> String {
        let (launched, shown) = {
            let ws = self.ws.lock().unwrap();
            (ws.pane_launch_character.get(pane).cloned(), ws.pane_character.get(pane).cloned())
        };
        [launched, shown].into_iter().flatten().find(|name| !name.is_empty())
            .or_else(|| self.pane_claude_sid.get(pane).and_then(|sid| kasa_characters::character::session_character(sid)))
            .unwrap_or_default()
    }

    pub(crate) fn prepare_agent_identity(&mut self, pane: &str, sid: &str, requested: &str, pid: u32) -> anyhow::Result<serde_json::Value> {
        anyhow::ensure!(!kasa_remote::remote::is_remote_pane(pane), "cannot launch an identity on a mirror");
        anyhow::ensure!(self.ws.lock().unwrap().outer_for_pty(pane).is_some(), "pane is no longer open");
        anyhow::ensure!(pid > 0, "missing harness process identity");
        if let Some(identity) = self.nested_launch_identity(pane, pid)? { return Ok(identity); }
        let pending = self.ws.lock().unwrap().pane_next_character.get(pane).cloned();
        let requested = (!requested.is_empty()).then_some(requested).or(pending.as_deref())
            .filter(|name| crate::theme::character_slug_any(name).is_some());
        let bound = (!sid.is_empty()).then(|| kasa_characters::character::session_character(sid)).flatten()
            .filter(|name| kasa_characters::character::is_assignable_for(sid, name));
        // 그 대화가 닫혀 있는 사이 다른 칸이 같은 캐릭터를 받았으면 비켜 앉는다.
        let crowded = requested.is_none() && bound.as_deref().is_some_and(|name| self.resumed_character_taken(pane, sid, name));
        let mapped = bound.clone().filter(|_| !crowded);
        let automatic = requested.is_none() && mapped.is_none();
        let roster = kasa_characters::character::roster_in_use();
        let members = roster.as_ref().map(kasa_characters::character::assignable_names).unwrap_or_default();
        // 이 자리의 직전 학생 — 명부에 있고 지금 어디에도 안 앉아 있을 때만 다시 앉힌다.
        let seated = automatic.then(|| self.pane_last_seat.get(pane).map(|(name, _)| name.clone())).flatten()
            .filter(|name| !name.is_empty() && members.iter().any(|m| m == name)
                && !self.assigned_characters(pane).iter().any(|t| t == name));
        let next = (automatic && seated.is_none()).then(|| self.next_auto_character(&members, pane)).flatten();
        let name = choose(requested, mapped.as_deref(), seated.as_deref(), next.as_deref())
            .ok_or_else(|| anyhow::anyhow!("no student available for this launch"))?.to_string();
        let launch_token = kasa_characters::character::new_session_id();
        let identity = identity_json(roster.as_ref(), &name, &launch_token)?;
        if !sid.is_empty() { kasa_characters::character::bind_session_character(sid, &name)?; }
        let previous_sid = self.pane_claude_sid.get(pane)
            .or_else(|| self.pane_session_id.get(pane));
        let new_session = !sid.is_empty() && previous_sid.is_some_and(|previous| previous != sid);
        // GUI event serialization makes allocation and publication one operation
        // across all rooms. The old *pane label* is deliberately NOT a fallback —
        // 자리 기억은 위의 비석(pane_last_seat) 하나로만 잇는다.
        self.pane_claude_sid.remove(pane);
        // 학생이 앉았다(같은 학생이든 새 학생이든) — 비석은 여기서 지운다.
        self.pane_last_seat.remove(pane);
        if sid.is_empty() { self.pane_session_id.remove(pane); }
        else { self.pane_session_id.insert(pane.into(), sid.into()); }
        {
            let mut ws = self.ws.lock().unwrap();
            if let Some(tab) = new_session.then(|| ws.find_tab_by_pty(pane)).flatten()
                .and_then(|(pane, tab)| pane.tabs.get_mut(tab))
            {
                tab.clawd_entrance.take();
            }
            ws.pane_next_character.remove(pane);
            ws.pane_launch_character.insert(pane.into(), name.clone());
        }
        self.pane_agent_launches.insert(pane.into(), pid);
        self.file_tree.instruction_launches.insert(pane.into(), launch_token);
        self.relabel_pane(pane, &name);
        if let Some(before) = bound.filter(|before| crowded && *before != name) {
            self.set_toast(format!("{before}{} 다른 칸에 있어 이 대화는 {name}{} 열었어요",
                crate::chrome::josa(&before, "은", "는"), crate::session::euro_ro(&name)));
        }
        if automatic { self.last_auto_character = Some(name); }
        Ok(identity)
    }

    /// 배경 세션(`claude attach`·이어받기)의 학생 — 세션 자신의 바인딩 > 포크 부모 사슬 > 빈 자리 새 배정.
    /// background 세션은 detach 때 fork 로 id 가 갈려 직접 매핑이 없을 수 있어 부모를 따라간다. 부모 체인/신선
    /// 배정으로 온 학생은 세션 id 에 굳힌다 — 재진입·board retained 가 체인 재탐색 없이(부모가 bg_agents 에서
    /// 밀려나도) 같은 학생을 읽는다.
    pub(crate) fn background_session_student(&mut self, sid: &str, pane: &str) -> Option<String> {
        let direct = kasa_characters::character::session_character(sid);
        let resolved = direct.clone().or_else(|| {
            let mut cur = sid.to_string();
            for _ in 0..8 {
                let parent = self.bg_agents.lock().ok().and_then(|m| m.get(&cur).cloned()).flatten()?;
                if let Some(c) = kasa_characters::character::session_character(&parent) {
                    return Some(c);
                }
                cur = parent;
            }
            None
        });
        // 바인딩도 부모도 없는 세션(포크 parentSessionId 미상) — 비워 두면 split 상속(layout.rs, 같은 맥락
        // 이어보기용)이 소스 pane 의 학생을 물려줘 무관한 세션이 그 학생으로 둔갑했다(사용자: 왼쪽 pane 둘 다
        // 키리). 빈 자리 학생을 뽑아 확정한다 — 매핑 없는 pane 없게, 이후엔 파싱만(사용자).
        let resolved = resolved.or_else(|| {
            let members = kasa_characters::character::roster_in_use()
                .map(|c| kasa_characters::character::assignable_names(&c))
                .unwrap_or_default();
            self.next_auto_character(&members, pane)
        })?;
        if direct.is_none() {
            let _ = kasa_characters::character::bind_session_character(sid, &resolved);
        }
        Some(resolved)
    }

    /// `claude attach` 실행을 그 칸의 자리로 앉힌다 — 얼굴은 붙은 세션의 학생, 대화 번호는 그 세션.
    pub(crate) fn seat_attach_view(&mut self, pane: &str, sid: &str, pid: u32) {
        if self.pane_agent_launches.get(pane) == Some(&pid) && self.pane_claude_sid.get(pane).is_some_and(|s| s == sid) {
            return;
        }
        if self.ws.lock().unwrap().outer_for_pty(pane).is_none() { return; }
        let Some(name) = self.background_session_student(sid, pane) else { return };
        {
            let mut ws = self.ws.lock().unwrap();
            ws.pane_next_character.remove(pane);
            ws.pane_launch_character.insert(pane.into(), name.clone());
        }
        self.pane_last_seat.remove(pane);
        self.pane_agent_launches.insert(pane.into(), pid);
        self.pane_claude_sid.insert(pane.into(), sid.into());
        self.session_touched = true;
        self.relabel_pane(pane, &name);
    }

    pub(crate) fn release_finished_agent_identities(&mut self) {
        if self.pane_agent_launches.is_empty() { return; }
        let table = kasa_pty::process_table_shared();
        let finished: Vec<_> = self.pane_agent_launches.iter()
            .filter(|(_, pid)| !table.iter().any(|(p, _, _)| p == *pid))
            .map(|(pane, _)| pane.clone()).collect();
        if finished.is_empty() { return; }
        // The render cache can predate a just-started wrapper. Confirm absence
        // with a fresh process snapshot before clearing a student's live seat.
        let fresh = kasa_pty::fresh_process_table();
        if fresh.is_empty() { return; }
        for pane in finished {
            if self.pane_agent_launches.get(&pane).is_some_and(|pid| fresh.iter().any(|(p, _, _)| p == pid)) { continue; }
            self.pane_agent_launches.remove(&pane);
            self.agent_identity_replays.remove(&pane);
            self.file_tree.instruction_launches.remove(&pane);
            self.pane_session_id.remove(&pane);
            // 자리를 비우기 전에 비석을 남긴다 — 이 자리가 닫히면 되살리기 줄이 이걸로
            // 얼굴과 대화 번호를 되찾는다(없으면 기록을 손으로 뒤져야 했다).
            let sid = self.pane_claude_sid.remove(&pane).unwrap_or_default();
            let mut ws = self.ws.lock().unwrap();
            let character = ws.pane_character.remove(&pane).unwrap_or_default();
            if !character.is_empty() || !sid.is_empty() {
                self.pane_last_seat.insert(pane.clone(), (character, sid));
            }
            ws.pane_launch_character.insert(pane.clone(), String::new());
            if let Some(outer) = ws.outer_for_pty(&pane) {
                if let Some(state) = ws.panes.get_mut(&outer) { state.character = None; state.dirty = true; }
            }
            // Empty derived markers release the live seat; saved conversation
            // bindings remain intact, so resuming still restores this student.
            if let Some(cwd) = self.pane_cwd_cache.get(&pane) {
                let slug = kasa_characters::character::rslug(cwd, ws.pane_room.get(&pane).map(String::as_str));
                let _ = kasa_characters::character::write_marker(&slug, &pane, "");
            }
            let safe: String = pane.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
            let _ = std::fs::remove_file(kasa_socket::bound_marker_path(&safe));
            self.session_touched = true;
            self.chrome_dirty = true;
        }
    }

    /// 앱을 다시 켠 뒤처럼 기록은 비고 하네스만 도는 칸 — 그 아래 뜬 실행이 자리를 가져가지 않아야 한다.
    /// `KASATERM_AUTO_AGENT_BIN` 은 자식 하나를 띄워 그 번호를 첫 인자 파일에 적고 기다리는, 이름이 `claude` 인 프로그램이다.
    fn probe_untracked_seat(&mut self, pane: &str) {
        let Some(bin) = std::env::var_os("KASATERM_AUTO_AGENT_BIN") else { return };
        let note = std::env::temp_dir().join("untracked-seat.pid");
        self.pty[pane].send_bytes(format!("'{}' '{}'\n", bin.to_string_lossy(), note.display()).as_bytes()).unwrap();
        let until = Instant::now() + std::time::Duration::from_secs(10);
        let child: u32 = loop {
            let pid = std::fs::read_to_string(&note).ok().and_then(|text| text.trim().parse().ok());
            if let (Some(pid), true) = (pid, self.pty[pane].active_agent_pid().is_some()) { break pid; }
            assert!(Instant::now() < until, "the stand-in agent did not start");
            std::thread::sleep(std::time::Duration::from_millis(100));
        };
        let seated = self.seated_student(pane);
        self.pane_agent_launches.remove(pane);
        let borrowed = self.prepare_agent_identity(pane, &kasa_characters::character::new_session_id(), "", child).unwrap();
        assert_eq!(borrowed["character"], seated.as_str(), "a nested run borrows the seat of a harness older than this app");
        assert!(!self.pane_agent_launches.contains_key(pane), "and does not take it");
        let _ = crate::proc::command("/bin/kill").arg(child.to_string()).status();
        self.release_finished_agent_identities();
        assert_eq!(self.ws.lock().unwrap().pane_character[pane], seated, "the older harness keeps its name");
        eprintln!("[agent-identity] PASS: a harness older than the app keeps its seat");
    }

    /// 이어 여는 대화의 캐릭터를 다른 대화가 쓰고 있으면 비키고, 같은 대화가 앉은 자리에는 막히지 않는다.
    fn probe_crowded_resume(&mut self, pane: &str) {
        let (sid, other) = (kasa_characters::character::new_session_id(), "%elsewhere".to_string());
        let bind = |name: &str| kasa_characters::character::bind_session_character(&sid, name).unwrap();
        bind("미즈베");
        self.ws.lock().unwrap().pane_character.insert(other.clone(), "미즈베".into());
        let moved = self.prepare_agent_identity(pane, &sid, "", std::process::id()).unwrap();
        let moved = moved["character"].as_str().unwrap().to_string();
        assert_ne!(moved, "미즈베", "a reopened conversation does not share a character in use");
        assert_eq!(kasa_characters::character::session_character(&sid).as_deref(), Some(moved.as_str()), "and keeps the new one next time");
        bind("미즈베");
        self.pane_claude_sid.insert(other.clone(), sid.clone());
        let same = self.prepare_agent_identity(pane, &sid, "", std::process::id()).unwrap();
        assert_eq!(same["character"], "미즈베", "the same conversation does not block itself");
        self.pane_claude_sid.remove(&other);
        // 도는 중에 `/resume` 으로 그런 대화로 옮겨도 띄울 때 캐릭터로 남는다.
        let fresh = self.prepare_agent_identity(pane, &kasa_characters::character::new_session_id(), "", std::process::id()).unwrap();
        let fresh = fresh["character"].as_str().unwrap().to_string();
        assert_ne!(fresh, "미즈베");
        self.apply_session_character(pane, &sid);
        assert_eq!(self.ws.lock().unwrap().pane_character[pane], fresh, "switching to it inside a run keeps this pane's character");
        assert_eq!(kasa_characters::character::session_character(&sid).as_deref(), Some(fresh.as_str()));
        self.ws.lock().unwrap().pane_character.remove(&other);
        eprintln!("[agent-identity] PASS: a reopened conversation steps aside from a character in use");
    }

    pub(crate) fn run_agent_identity_probe(&mut self) {
        if !crate::verification_run() || std::env::var_os("KASATERM_AUTO_AGENT_IDENTITY").is_none()
            || self.pty.is_empty() { return; }
        static RAN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if RAN.swap(true, std::sync::atomic::Ordering::Relaxed) { return; }
        let pane = self.target_surface().unwrap();
        let sid = kasa_characters::character::new_session_id();
        kasa_characters::character::bind_session_character(&sid, "키리").unwrap();
        assert!(!self.ws.lock().unwrap().pane_character.contains_key(&pane), "empty shell has no student");
        let pid = std::process::id();
        let resolved = self.prepare_agent_identity_request(&pane, &sid, "", pid, "fixture-launch").unwrap();
        let replay = self.prepare_agent_identity_request(&pane, &sid, "", pid, "fixture-launch").unwrap();
        assert_eq!(resolved, replay, "the same transport request must reuse its persona and instruction token");
        assert_eq!(resolved["character"], "키리");
        assert!(resolved["persona"].as_str().unwrap().contains("작업실의 키리"));
        // The exact historical failure: late saved mapping replaces only the
        // name while the harness has already loaded another student's voice.
        kasa_characters::character::bind_session_character(&sid, "아메").unwrap();
        self.apply_session_character(&pane, &sid);
        assert_eq!(self.ws.lock().unwrap().pane_character[&pane], "키리");
        let resolved = self.prepare_agent_identity(&pane, &sid, "츠유", std::process::id()).unwrap();
        assert_eq!(resolved["character"], "츠유");
        assert!(resolved["persona"].as_str().unwrap().contains("작업실의 츠유"));
        assert_eq!(self.ws.lock().unwrap().pane_character[&pane], "츠유");
        let first = self.prepare_agent_identity(&pane, &kasa_characters::character::new_session_id(), "", std::process::id()).unwrap();
        let second = self.prepare_agent_identity(&pane, "", "", std::process::id()).unwrap();
        assert_eq!(first["character"], "츠유");
        assert_ne!(first["character"], second["character"], "new harness in the same pane advances the roster");
        // 같은 자리 재시작: 직전 학생의 비석이 있고 그 학생이 비어 있으면 다시 앉는다.
        let prev = second["character"].as_str().unwrap().to_string();
        self.ws.lock().unwrap().pane_character.remove(&pane);
        self.pane_last_seat.insert(pane.clone(), (prev.clone(), String::new()));
        let again = self.prepare_agent_identity(&pane, "", "", std::process::id()).unwrap();
        assert_eq!(again["character"], prev.as_str(), "restart in the same pane keeps the student");
        assert!(!self.pane_last_seat.contains_key(&pane), "seat memory is consumed");
        // 그 학생이 다른 자리에 앉아 있으면 비석이 있어도 다음 차례로.
        self.ws.lock().unwrap().pane_character.remove(&pane);
        self.pane_last_seat.insert(pane.clone(), (prev.clone(), String::new()));
        self.ws.lock().unwrap().pane_character.insert("%elsewhere".into(), prev.clone());
        let moved = self.prepare_agent_identity(&pane, "", "", std::process::id()).unwrap();
        assert_ne!(moved["character"], prev.as_str(), "a student seated elsewhere is not reused");
        self.ws.lock().unwrap().pane_character.remove("%elsewhere");
        // 앉은 하네스 아래에서 뜬 짧은 실행은 자리를 빌릴 뿐, 끝나도 자리를 걷지 않는다(%14).
        let seated = moved["character"].as_str().unwrap().to_string();
        let mut child = crate::proc::command("/bin/sleep").arg("30").spawn().unwrap();
        let nested = self.prepare_agent_identity(&pane, &kasa_characters::character::new_session_id(), "", child.id()).unwrap();
        assert_eq!(nested["character"], seated.as_str(), "a nested run borrows the seated student");
        assert_eq!(self.pane_agent_launches[&pane], std::process::id(), "a nested run does not take the seat");
        child.kill().unwrap();
        child.wait().unwrap();
        self.release_finished_agent_identities();
        assert_eq!(self.ws.lock().unwrap().pane_character[&pane], seated, "the seated harness keeps its name");
        self.probe_crowded_resume(&pane);
        let seated = self.ws.lock().unwrap().pane_character[&pane].clone();
        // 칸 밖 터미널에서 떨어져 나가 뜬 실행(tmux 표본)도 빌릴 뿐이다 — 자손이 아니어도(%6 츠유).
        if cfg!(target_os = "macos") {
            let out = crate::proc::command("/bin/sh").args(["-c", "/bin/sleep 30 >/dev/null 2>&1 & echo $!"]).output().unwrap();
            let detached: u32 = String::from_utf8_lossy(&out.stdout).trim().parse().unwrap();
            assert!(!descends_from(&kasa_pty::fresh_process_table(), detached, std::process::id()), "the detached run left the harness tree");
            let borrowed = self.prepare_agent_identity(&pane, &kasa_characters::character::new_session_id(), "", detached).unwrap();
            assert_eq!(borrowed["character"], seated.as_str(), "a run on another terminal borrows the seated student");
            assert_eq!(self.pane_agent_launches[&pane], std::process::id(), "a run on another terminal does not take the seat");
            let _ = crate::proc::command("/bin/kill").arg(detached.to_string()).status();
            let deadline = Instant::now() + std::time::Duration::from_secs(3);
            while kasa_pty::fresh_process_table().iter().any(|(p, _, _)| *p == detached) && Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            self.release_finished_agent_identities();
            assert_eq!(self.ws.lock().unwrap().pane_character[&pane], seated, "the seat survives the detached run");
        }
        self.probe_untracked_seat(&pane);
        // 옛 번호를 쥔 셸에서 떠도 그 셸이 도는 칸으로 답한다.
        let shell = self.pty[&pane].shell_pid().expect("a local pane knows its shell");
        let stale = self.prepare_agent_identity_request("%stale", &kasa_characters::character::new_session_id(), "", shell, "fixture-stale").unwrap();
        assert_eq!(stale["pane"], pane.as_str(), "an outdated number resolves to the live pane");
        eprintln!("[agent-identity] PASS: resumed name/persona agree; late mapping cannot relabel; explicit selection updates both; same-seat restart keeps the student; nested and detached runs keep the seat");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resume_and_manual_launch_resolve_before_the_next_automatic_student() {
        assert_eq!(choose(None, Some("코사메"), None, Some("니지")), Some("코사메"));
        assert_eq!(choose(Some("쿠모"), Some("코사메"), None, Some("니지")), Some("쿠모"));
        assert_eq!(choose(None, None, None, Some("니지")), Some("니지"));
    }

    #[test]
    fn a_launch_seats_the_pane_it_runs_in_not_the_number_its_shell_remembers() {
        let panes = || ["%0", "%1", "%7"].into_iter();
        let in_1 = |id: &str| id == "%1";
        assert_eq!(actual_pane("%29", panes(), in_1), "%1", "사라진 번호");
        assert_eq!(actual_pane("%0", panes(), in_1), "%1", "남이 물려받은 번호");
        assert_eq!(actual_pane("%1", panes(), in_1), "%1");
        assert_eq!(actual_pane("%0", panes(), |_| false), "%0", "칸 밖 실행은 부른 칸에 남는다");
    }

    #[test]
    fn only_processes_under_the_seated_harness_count_as_nested() {
        let table = [(10, 1, "claude".to_string()), (11, 10, "zsh".into()), (12, 11, "sh".into()), (20, 1, "zsh".into())];
        assert!(descends_from(&table, 12, 10));
        assert!(!descends_from(&table, 20, 10), "a sibling launch is a new harness");
        assert!(!descends_from(&table, 10, 10), "the harness itself is not nested");
        assert!(!descends_from(&table, 99, 10), "an unknown pid is not nested");
    }

    #[test]
    fn same_seat_restart_beats_the_next_automatic_student_but_not_resume_or_choice() {
        // 재시작: 비석의 학생이 다음 차례보다 앞선다.
        assert_eq!(choose(None, None, Some("코사메"), Some("츠유")), Some("코사메"));
        // 이어 여는 대화의 학생과 사용자의 선택은 여전히 그보다 앞선다.
        assert_eq!(choose(None, Some("니지"), Some("코사메"), Some("츠유")), Some("니지"));
        assert_eq!(choose(Some("쿠모"), None, Some("코사메"), Some("츠유")), Some("쿠모"));
        // 빈 비석은 없는 것과 같다.
        assert_eq!(choose(None, None, Some(""), Some("츠유")), Some("츠유"));
    }
}
