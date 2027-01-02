//! One automatic student order, independent of room/cwd and mirror copies.
use super::*;

fn workspace_characters<'a>(workspaces: impl Iterator<Item = &'a Arc<Mutex<Workspace>>>, excluded: &str) -> HashMap<String, String> {
    let mut taken = HashMap::new();
    for ws in workspaces {
        for (id, name) in &ws.lock().unwrap().pane_character {
            if id != excluded && !name.is_empty() { taken.insert(id.clone(), name.clone()); }
        }
    }
    taken
}

/// 다른 대화가 그 캐릭터를 쓰고 있고 비어 있는 캐릭터가 남았을 때만 비킨다. 사람이 고른 캐릭터는 겹쳐도 지킨다.
fn steps_aside(name: &str, manual: bool, taken: &[String], members: &[String]) -> bool {
    !manual && taken.iter().any(|t| t == name) && members.iter().any(|m| !taken.contains(m))
}

impl App {
    pub(crate) fn assigned_characters(&self, excluded: &str) -> Vec<String> {
        self.characters_beside(excluded, "")
    }

    /// `excluded` 칸과 `sid` 대화가 앉은 자리를 뺀, 모든 기기에서 지금 쓰는 캐릭터.
    fn characters_beside(&self, excluded: &str, sid: &str) -> Vec<String> {
        let same_conversation = |id: &str| !sid.is_empty()
            && [self.pane_claude_sid.get(id), self.pane_session_id.get(id)].into_iter().flatten().any(|s| s == sid);
        let mut taken: Vec<_> = workspace_characters(std::iter::once(&self.ws)
            .chain(self.sessions.iter().flatten().map(|s| &s.ws)), excluded)
            .into_iter().filter(|(id, _)| !kasa_remote::remote::is_remote_pane(id) && !same_conversation(id))
            .map(|(_, name)| name).collect();
        taken.extend(kasa_characters::character::assigned_other_instances());
        if !crate::verification_run() {
            taken.extend(kasa_device::machines::cached_character_assignments_beside(sid));
        }
        taken
    }

    /// 이어 여는 대화가 묶인 캐릭터를 내주고 비켜 앉아야 하나.
    pub(crate) fn resumed_character_taken(&self, pane: &str, sid: &str, name: &str) -> bool {
        let members = kasa_characters::character::roster_in_use().as_ref()
            .map(kasa_characters::character::assignable_names).unwrap_or_default();
        steps_aside(name, kasa_characters::character::is_manual_pick(sid), &self.characters_beside(pane, sid), &members)
    }

    pub(crate) fn next_auto_character(&self, members: &[String], excluded: &str) -> Option<String> {
        kasa_characters::character::pick_in_order_after(members, &self.assigned_characters(excluded), self.last_auto_character.as_deref())
    }

    pub(crate) fn run_character_assignment_probe(&mut self) {
        if !crate::verification_run() || std::env::var_os("KASATERM_AUTO_CHARACTER_ORDER").is_none()
            || self.restore_progress.is_some() || self.pty.is_empty() { return; }
        static RAN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if RAN.swap(true, std::sync::atomic::Ordering::Relaxed) { return; }
        let original = self.target_surface().expect("initial verification pane");
        assert!(!self.ws.lock().unwrap().pane_character.contains_key(&original));
        self.prepare_agent_identity(&original, "", "", std::process::id()).unwrap();
        assert_eq!(self.ws.lock().unwrap().pane_character[&original], "츠유");
        let one = self.spawn_new_tab(&original, false).expect("first ordered tab");
        assert!(!self.ws.lock().unwrap().pane_character.contains_key(&one));
        self.prepare_agent_identity(&one, "", "", std::process::id()).unwrap();
        assert_eq!(self.ws.lock().unwrap().pane_character[&one], "아메");
        self.pane_cwd_cache.insert(one.clone(), std::path::PathBuf::from("/tmp/different-worktree"));
        let two = self.spawn_new_tab(&original, false).expect("second ordered tab");
        self.prepare_agent_identity(&two, "", "", std::process::id()).unwrap();
        assert_eq!(self.ws.lock().unwrap().pane_character[&two], "시즈쿠");
        self.new_window();
        let next = self.target_surface().expect("new ordered room");
        // This probe runs before the first PTY frame registers the new pane.
        self.ws.lock().unwrap().panes.entry(next.clone()).or_default();
        self.prepare_agent_identity(&next, "", "", std::process::id()).unwrap();
        let ws = self.ws.lock().unwrap();
        assert_eq!(ws.pane_character[&next], "키리");
        assert_eq!(ws.pane_character[&original], "츠유", "running identity must remain unchanged");
        assert_eq!(self.pty.len(), 4);
        eprintln!("[character-order] PASS: bundled leader first, distinct tabs/worktree/room, existing identities preserved, isolated registry={}", kasa_socket::collab_root().display());
    }

    /// 계정 동기화가 다른 기기의 학생 명단을 settings.json 에 써 넣은 뒤, 다음 배정이 그 명단과 순서를 따른다.
    pub(crate) fn run_student_picks_probe(&mut self) {
        if !crate::verification_run() || std::env::var_os("KASATERM_AUTO_STUDENT_PICKS").is_none()
            || self.restore_progress.is_some() || self.pty.is_empty() { return; }
        static RAN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if RAN.swap(true, std::sync::atomic::Ordering::Relaxed) { return; }
        let original = self.target_surface().expect("initial verification pane");
        let roster = kasa_characters::character::roster_in_use().expect("bundled roster");
        assert!(kasa_characters::character::assignable_names(&roster).len() > 2, "no picks yet: everyone");
        socket::write_setting("character_picks", serde_json::json!({"__base": ["나기", "코사메"]}));
        self.reload_student_choices();
        assert_eq!(kasa_characters::character::assignable_names(&roster), ["나기", "코사메"]);
        let first = self.prepare_agent_identity(&original, "", "", std::process::id()).unwrap();
        assert_eq!(first["character"], "나기");
        let tab = self.spawn_new_tab(&original, false).expect("second tab");
        let second = self.prepare_agent_identity(&tab, "", "", std::process::id()).unwrap();
        assert_eq!(second["character"], "코사메", "the synced order is the assignment order");
        eprintln!("[student-picks] PASS: synced picks replace the pool in order without a restart");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reopened_conversation_steps_aside_only_for_a_free_character() {
        let members = ["츠유", "아메"].map(String::from);
        let taken = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        assert!(steps_aside("츠유", false, &taken(&["츠유"]), &members));
        assert!(!steps_aside("츠유", false, &taken(&["아메"]), &members), "nobody else uses it");
        assert!(!steps_aside("츠유", true, &taken(&["츠유"]), &members), "a hand-picked character stays");
        assert!(!steps_aside("츠유", false, &taken(&["츠유", "아메"]), &members), "no free character to move to");
    }

    #[test]
    fn parked_rooms_and_new_tabs_reserve_names_without_disk_markers_or_cwd() {
        let active = Arc::new(Mutex::new(Workspace::default()));
        let parked = Arc::new(Mutex::new(Workspace::default()));
        active.lock().unwrap().pane_character.insert("%1".into(), "쿠모".into());
        parked.lock().unwrap().pane_character.insert("%2".into(), "아사히".into());
        // No PaneState/cwd/process/marker yet: newly allocated tabs still count.
        let taken = workspace_characters([&active, &parked, &active].into_iter(), "%new");
        assert_eq!(taken.len(), 2, "an active workspace must not be counted twice");
        let members = ["아사히", "니지", "쿠모"].map(String::from);
        assert_eq!(kasa_characters::character::pick_in_order(&members, &taken.into_values().collect::<Vec<_>>()).as_deref(), Some("니지"));
        assert_eq!(workspace_characters([&active, &parked].into_iter(), "%1").len(), 1);
    }
}
