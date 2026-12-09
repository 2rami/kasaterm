//! 칸 이사 — 도는 칸을 산 채로 다른 기기로 옮기고 되돌린다. 턴 중이면
//! 예약해 두었다가 턴이 끝나면 옮긴다.
use super::*;

/// 이사 예약 한 건 — 학생이 턴 중일 때 이사를 걸면 여기 앉는다(migrate_pane 의
/// working 관문). `base == "local"` 은 역이사(데려오기)다. `idle_since` 는 스피너가
/// 꺼진 첫 관측 시각 — 짧은 틈을 턴 끝으로 오판하지 않게 몇 초 이어져야 발사한다
/// (run_pending_migrations).
pub(crate) struct PendingMigration {
    pub(crate) pane: String,
    pub(crate) base: String,
    pub(crate) cwd: Option<String>,
    pub(crate) force: bool,
    pub(crate) run: Option<String>,
    pub(crate) idle_since: Option<std::time::Instant>,
    pub(crate) transfer: Option<kasa_socket::transfer::MigrateRequest>,
    /// 요청 때 정한 이어 할 일 — 턴이 끝난 뒤 이사할 때는 이미 쉬고 있어 그때 상태로 다시 정하면 안 된다.
    pub(crate) resume: Option<String>,
}

/// 출발 하네스를 끈 뒤 이사가 실패했을 때 그 자리에서 같은 대화로 다시 켤 재료. 대화는 출발 기기에 남는데
/// 하네스가 꺼진 채라 사람이 와서 켤 때까지 학생이 멈춰 있었다(2026-11-12 Codex 이사 거절).
#[derive(Clone, Debug)]
pub(crate) struct SourceRestart {
    sid: String,
    is_codex: bool,
    model: String,
    effort: String,
    bypass: bool,
}

/// 남이 옮긴 학생도 하던 일은 잇되 쉬던 학생은 깨우지 않는다(2026-11-12 지시).
const DEFAULT_RESUME: &str = "하던 일 이어서";

/// 이어 할 일을 정한다. 명시한 글이 이기고 빈 글은 끈다. 없으면 일하거나 답을 기다리던 대화만 잇는다.
pub(super) fn resolve_resume(asked: Option<&str>, state: Option<&crate::agent_state::AgentState>) -> Option<String> {
    use crate::agent_state::AgentState;
    match asked {
        Some(text) => Some(text.trim().to_string()).filter(|text| !text.is_empty()),
        None => state.filter(|state| matches!(state, AgentState::Working | AgentState::Compacting | AgentState::Waiting { .. }))
            .map(|_| DEFAULT_RESUME.to_string()),
    }
}

fn resume_body(origin: &str, destination: &str, cwd: &str, text: &str) -> String {
    format!("이사 완료: {origin} → {destination}, cwd {cwd}. 이어서: {text}")
}

/// 이사가 볼 칸의 작업 폴더. PowerShell 은 `cd` 해도 프로세스 cwd 가 뜰 때 그대로이고, `cd …; claude` 를
/// 한 줄로 치면 OSC 9;9 도 옛 자리다 — Windows 는 하네스가 뜬 자리(그 프로세스의 cwd), 셸이 알린 자리,
/// 셸 프로세스 cwd 순으로 본다.
pub(crate) fn migration_cwd(session: &kasa_pty::PtySession, pane: &str) -> Option<std::path::PathBuf> {
    let shell = session.shell_pid()?;
    #[cfg(windows)]
    {
        let agent = kasa_pty::agent_pid_for_pane_shared(shell, pane);
        if let Some(cwd) = agent.and_then(|(_, pid)| socket::pid_cwd(pid)).or_else(|| session.reported_cwd()) {
            return Some(cwd);
        }
    }
    #[cfg(not(windows))]
    let _ = pane;
    socket::pid_cwd(shell)
}

pub(super) fn ensure_migration_slot(queue: &[PendingMigration], pane: &str) -> Result<()> {
    if queue.iter().any(|pending| pending.pane == pane) {
        anyhow::bail!("이 세션에는 이미 예약된 이사가 있어요. 기존 요청이 끝난 뒤 다시 시도해 주세요");
    }
    Ok(())
}

pub(super) fn ensure_transfer_agent(expected: Option<u32>, current: Option<u32>) -> Result<()> {
    if expected != current {
        anyhow::bail!("이사 준비 중 세션 프로세스가 바뀌었어요. 현재 작업을 유지하고 이사를 중단했어요");
    }
    Ok(())
}

fn default_migration_request(
    snapshot: &kasa_socket::transfer::MachineSnapshot,
    pane: &str,
    destination_machine: String,
) -> Result<kasa_socket::transfer::MigrateRequest> {
    use kasa_socket::transfer::{MigrateRequest, RoomTarget};
    let row = snapshot.sessions.iter().find(|row| row.identity.pane_id == pane)
        .ok_or_else(|| anyhow::anyhow!("이사할 세션이 사라졌어요"))?;
    anyhow::ensure!(row.identity.session_id.is_some(), "대화 번호를 아직 확인하지 못했어요");
    let title = match &row.room_id {
        Some(id) => snapshot.rooms.iter().find(|room| &room.id == id)
            .ok_or_else(|| anyhow::anyhow!("출발 방을 확인하지 못했어요"))?.title.clone(),
        // Undocked terminals remain valid sources without a leaf in the main window's room trees.
        None => if row.title.trim().is_empty() { "이사 온 방".into() } else { row.title.clone() },
    };
    Ok(MigrateRequest { session: row.identity.clone(), destination_machine,
        room: RoomTarget::New(title) })
}

/// 방 식구가 나눠 갖는 출발 방 열쇠 — 바깥 칸 번호 → 열쇠. 방에는 오래 가는 번호가 없어(방 순번은 닫힐 때
/// 당겨진다) 식구에게 붙인다. 먼저 떠난 식구의 열쇠를 남은 식구가 들고 있어 따로 옮겨도 같은 도착 방에 모인다.
fn origin_keys() -> &'static std::sync::Mutex<HashMap<String, String>> {
    static VALUE: std::sync::OnceLock<std::sync::Mutex<HashMap<String, String>>> = std::sync::OnceLock::new();
    VALUE.get_or_init(Default::default)
}

/// 식구 중 가장 많이 든 열쇠(같으면 앞 칸 것)를 방 열쇠로 정하고 모두에게 나눠 준다. 다른 방에서 옮겨 온 칸이
/// 옛 방 열쇠를 들고 있어도 지금 방을 따른다.
fn pick_origin_key(keys: &mut HashMap<String, String>, members: &[String], fresh: impl FnOnce() -> String) -> String {
    let mut best: Option<(&String, usize)> = None;
    for key in members.iter().filter_map(|member| keys.get(member)) {
        let count = members.iter().filter(|member| keys.get(*member) == Some(key)).count();
        if best.is_none_or(|(_, top)| count > top) { best = Some((key, count)); }
    }
    let key = best.map_or_else(fresh, |(key, _)| key.clone());
    for member in members { keys.insert(member.clone(), key.clone()); }
    key
}

fn release_migration_input(expected: &std::sync::Weak<kasa_pty::PtySession>, current: &Arc<kasa_pty::PtySession>) {
    // An image paste can reserve a new draft revision while the migration still owns this input lock.
    if expected.ptr_eq(&Arc::downgrade(current)) {
        let _ = current.set_input_closed(false, false);
    }
}

fn ensure_prepared_destination(snapshot: &kasa_socket::transfer::MachineSnapshot, expected: &str) -> Result<()> {
    anyhow::ensure!(snapshot.machine_id == expected, "도착 기기의 신원이 바뀌었어요. 출발 세션을 유지했어요");
    anyhow::ensure!(snapshot.room_transfer_supported && snapshot.launch_supported,
        "도착 기기는 대화 재개 확인을 지원하는 새 판이어야 하고, 새 칸 셸이 맥은 zsh, Windows 는 cmd·PowerShell·Git bash 여야 해요. 출발 세션을 유지했어요");
    Ok(())
}

impl App {
    /// 이 칸이 사는 방의 열쇠. 방 밖으로 뗀 터미널은 혼자 떠난다.
    fn migration_origin_room(&self, pid: &str) -> Option<String> {
        let idx = self.window_of_pane(pid)?;
        let mut members = self.window_leaves(idx);
        members.extend(self.room_undocked(idx));
        let alive: std::collections::HashSet<String> = self.ws.lock().unwrap().panes.keys().cloned().collect();
        let mut keys = origin_keys().lock().unwrap();
        // 번호는 다시 쓰인다 — 닫힌 칸의 열쇠가 같은 번호의 새 칸에 붙지 않게 먼저 걷는다.
        keys.retain(|pane, _| alive.contains(pane));
        Some(pick_origin_key(&mut keys, &members, || uuid::Uuid::new_v4().simple().to_string()))
    }

    /// 사람이 붙인 칸 이름. 안 붙인 이름(프로그램이 쏜 제목)은 도착 CLI가 다시 쏜다.
    fn migration_title(&self, pid: &str) -> Option<String> {
        let ws = self.ws.lock().unwrap();
        let outer = ws.outer_for_pty(pid).unwrap_or_else(|| pid.to_string());
        let pane = ws.panes.get(&outer)?;
        let tab = pane.tabs.iter().find(|tab| tab.pid.as_deref() == Some(pid)).unwrap_or(&**pane);
        tab.title.clone().filter(|title| tab.title_pinned && !title.trim().is_empty())
    }

    pub(crate) fn migration_working(&self, pid: &str) -> bool {
        // A background tab has its own turn; the cell's selected sibling cannot authorize stopping it.
        self.collab.hub.refresh();
        self.collab.hub.is_working(pid)
    }

    /// `to` 의 뒤처리. 명령이 저쪽에 닿을 시간이 지나면 원래 자리를 걷고(저쪽 pane 은 남긴다)
    /// 그 기기 방을 보기 창으로 연다 — 거울을 원래 방에 남기면 기기 절과 중복이고, 번호가
    /// 재사용되면 남으로 둔갑했다(2026-09-17).
    pub(crate) fn tick_migrate_handoff(&mut self) {
        if self.migrate_handoff.is_none() {
            self.sweep_migrated_links();
            return;
        }
        if self.migrate_handoff.as_ref().is_none_or(|h| h.at > Instant::now()) {
            return;
        }
        let Some(h) = self.migrate_handoff.take() else { return };
        if !self.transfer_surface_open(&h.pid)
            || !self.pty.get(&h.pid).is_some_and(|session| h.session.ptr_eq(&Arc::downgrade(session)))
            || !kasa_remote::remote::remote_info(&h.pid).is_some_and(|info| info.base == h.base && info.remote_id == h.remote_id)
        { return; }
        // 이사는 학생이나 CLI 가 부르는 일이라 사람이 보던 방을 바꾸지 않는다(2026-11-12 지시 「초점은 그대로,
        // 알림만」). 보던 방이 그 칸 하나뿐이어서 통째로 걷힐 때만 도착 방을 따라간다.
        let follow = self.window_of_pane(&h.pid) == Some(self.active_window) && {
            let leaves = self.window_leaves(self.active_window);
            let ws = self.ws.lock().unwrap();
            leaves.len() == 1 && ws.panes.get(&leaves[0]).is_none_or(|pane| pane.tabs.len() <= 1)
        };
        self.remote_keep.insert(h.pid.clone());
        self.remove_finished_surface(&h.pid);
        self.remote_keep.remove(&h.pid);
        if let Some(existing) = self.view_mirror_of(&h.base, &h.remote_id) {
            if follow { self.focus_surface(&existing); }
            return;
        }
        if let Err(e) = self.seat_remote_view_window(&h.label, &h.base, &h.remote_id, false, None, follow) {
            self.set_toast(format!("{} 의 방을 보기 창으로 못 열었어요 — {e:#}", h.label));
        }
    }

    /// 예전 `to` 가 남긴 거울 — 재시작 때 세션에서 되살아나 이쪽 방에 그대로 앉는다. 그 기계
    /// 목록에 그 pane 이 보이면(캐시가 찼으면) 그 방을 보기 창으로 열고 이 자리를 걷는다.
    /// 한 번에 하나만 — 여럿이면 다음 틱에 이어서. 복원이 도는 동안은 손대지 않는다.
    pub(super) fn sweep_migrated_links(&mut self) {
        // 복원 카드가 남아 있어도(조용한 링크는 준비로 안 잡히기도 한다) 링크가 붙어 있으면
        // 걷는다 — 배치를 세우는 중(`restore_applying`)만 피한다.
        if self.tmux.is_some() || self.restore_applying.is_some() {
            return;
        }
        let candidate = self.pty.keys().find_map(|id| {
            let info = kasa_remote::remote::remote_info(id)?;
            if info.view || info.owned || !info.remote_id.starts_with('%') { return None; }
            if !kasa_remote::remote::connection_readiness(id).is_some_and(|(connected, _, _)| connected) { return None; }
            let window = self.window_of_pane(id)?;
            if self.remote_view_of_window(window).is_some() { return None; }
            let (label, facts) = crate::machinescol::remote_pane_facts(id)?;
            let source_window = facts.get("window").and_then(|v| v.as_u64())?;
            let room = crate::machinescol::remote_room(&facts);
            Some((id.clone(), label, source_window, room, info.remote_id))
        });
        let Some((id, label, source_window, room, remote_id)) = candidate else { return };
        // 보기 창부터 연다 — 못 열면 이 링크가 아직 손잡이다.
        if let Err(e) = self.open_remote_room(&label, Some(source_window), &room, Some(&remote_id)) {
            eprintln!("[migrate] leftover mirror {id} → {label} view failed: {e:#}");
            return;
        }
        self.remote_keep.insert(id.clone());
        self.remove_pane(&id);
        self.set_toast(format!("{label} 로 간 자리를 걷고 그 방을 보기 창으로 열었어요"));
    }

    /// pane 의 claude 를 **다른 기계로 이사**시킨다 — 로컬을 정리하고 원격에서 같은
    /// 대화로 다시 깨운다(산 채로는 못 건넌다 — 기계가 다르다).
    ///
    /// 순서: ①저쪽 폴더 확인(없으면 홈) ②claude 를 곱게 끄고(jsonl 마지막 flush 를
    /// 기다린다) ③대화 jsonl 을 원격 호스트로 업로드 ④저쪽에 학생 pane 소환
    /// ⑤같은 pane 자리를 원격 셸로 갈아끼우고 `claude --resume` 을 주입. 로컬
    /// 셸은 스왑의 Drop 이 정상 철거한다.
    ///
    /// **세션 파일만 옮긴다.** 레포 준비·미push 커밋 bundle·테마 동행은 2026-09-14
    /// 에 걷었다(사용자 지시 「세션 파일만 옮기고 대화 이어가게만」) — 코드 맞추기는
    /// git 이 할 일이고, 이사가 그걸 대신하다 큰 짐·관문으로 번번이 멈췄다. 저쪽에
    /// 같은 폴더가 없으면 홈에서 대화만 잇는다.
    ///
    /// ①~④는 **워커 스레드**가 돌고 단계마다 `UserEvent::MigrateStage` 로 보고한다
    /// — Info 「다른 기계」 줄 밑에 체크리스트로 선다(2026-09-07 지시). 전에는
    /// 여기서 동기로 돌아 업로드가 큰 대화면 앱 전체가 굳고 토스트 한 줄만 남았다.
    /// ⑤만 GUI 스레드 몫이라 `MigrateDone` 을 받은 `migrate_finish` 가 한다. 이
    /// 함수는 검사·재료 수집만 하고 바로 돌아온다 — 반환 문구는 「시작됨」이지
    /// 「끝남」이 아니다.
    pub(crate) fn migrate_pane(
        &mut self,
        pid: &str,
        base: &str,
        remote_cwd: Option<&str>,
        force: bool,
        run: Option<&str>,
    ) -> Result<String> {
        self.migrate_pane_with_reply(pid, base, remote_cwd, force, run, None, None)
    }

    /// `migrate_pane` + 끝났을 때 답을 받을 창구. 소켓(CLI·보드·학생 셀프 이사)은
    /// 최종 결과(원격 pane id)를 기다리므로 그 창구를 진행 상태에 맡겨 두고,
    /// `migrate_finish` 가 끝에서 보낸다. 예약(턴 중)·검사 실패는 여기서 바로 답한다.
    pub(crate) fn migrate_pane_with_reply(
        &mut self,
        pid: &str,
        base: &str,
        remote_cwd: Option<&str>,
        force: bool,
        run: Option<&str>,
        resume: Option<&str>,
        reply: Option<std::sync::mpsc::Sender<std::result::Result<String, String>>>,
    ) -> Result<String> {
        self.migrate_pane_with_destination(pid, base, remote_cwd, force, run, resume, reply, None)
    }

    pub(crate) fn start_transfer_migration(
        &mut self,
        request: &kasa_socket::transfer::MigrateRequest,
        reply: Option<std::sync::mpsc::Sender<std::result::Result<String, String>>>,
    ) -> Result<String> {
        self.validate_transfer_identity(&request.session)?;
        let source = self.pty.get(&request.session.pane_id)
            .ok_or_else(|| anyhow::anyhow!("출발 세션이 사라졌어요"))?;
        if source.active_agent().is_none() {
            let shell = source.shell_pid().ok_or_else(|| anyhow::anyhow!("셸 상태를 확인하지 못했어요"))?;
            let command = socket::foreground_proc_name(shell)
                .ok_or_else(|| anyhow::anyhow!("실행 중인 프로그램을 확인하지 못했어요"))?;
            if kasa_socket::shell_line::ShellKind::from_process_name(&command).is_none() {
                anyhow::bail!("다른 프로그램이 실행 중이라 이사할 수 없어요");
            }
        }
        let target = kasa_device::machines::find_route(&format!("~{}", request.destination_machine))
            .ok_or_else(|| anyhow::anyhow!("도착 기계를 이쪽 명부에서 찾지 못했어요"))?;
        let cwd = self.pane_current_cwd(&request.session.pane_id)
            .ok_or_else(|| anyhow::anyhow!("현재 작업 폴더를 확인하지 못했어요"))?;
        let remote_cwd = kasa_device::machines::map_local_to_remote(&target, &cwd.to_string_lossy())
            .ok_or_else(|| anyhow::anyhow!("도착 기기의 작업 폴더 대응 규칙이 없어요"))?;
        self.migrate_pane_with_destination(
            &request.session.pane_id, &target.base, Some(&remote_cwd), false, None, None,
            reply, Some(request.clone()),
        )
    }

    pub(super) fn migrate_pane_with_destination(
        &mut self,
        pid: &str,
        base: &str,
        remote_cwd: Option<&str>,
        force: bool,
        run: Option<&str>,
        resume: Option<&str>,
        reply: Option<std::sync::mpsc::Sender<std::result::Result<String, String>>>,
        mut transfer: Option<kasa_socket::transfer::MigrateRequest>,
    ) -> Result<String> {
        self.ensure_user_mutation_target(
            pid,
            crate::settings_room::SettingsMutation::Migrate,
        )?;
        ensure_migration_slot(&self.migrate_queue, pid)?;
        anyhow::ensure!(!self.migrate_running(pid), "이 세션의 이사가 이미 진행 중이에요. 먼저 도착 상태를 확인해 주세요");
        let Some(sess) = self.pty.get(pid).cloned() else {
            anyhow::bail!("pane {pid} 이 없다");
        };
        if kasa_remote::remote::is_remote_pane(pid) {
            anyhow::bail!("{pid} 은 이미 원격 pane 이다 — 이사할 로컬이 없다");
        }
        let Some(shell) = sess.shell_pid() else {
            anyhow::bail!("{pid} 의 셸 pid 를 모른다");
        };
        // 에이전트가 **없는** 셸 pane 이면 이사가 아니라 **그 기계 태생 스폰**이다
        // — 옮길 대화가 없으니 레포만 맞추고 저쪽에 진짜 학생을 앉힌 뒤 이 pane 을
        // 거울로 바꾼다(2026-08-30 지시 「claude mini 이렇게 키면 맥미니에서 켜게」).
        let agent = kasa_pty::agent_pid_for_pane_shared(shell, pid);
        if let Some((kind, _)) = &agent {
            if !matches!(
                kind,
                kasa_pty::AgentKind::Claude | kasa_pty::AgentKind::Codex
            ) {
                anyhow::bail!(
                    "이사는 claude·codex 전용이다({kind:?} 는 대화 파일 규약이 다르다)"
                );
            }
        }
        let is_codex = matches!(&agent, Some((kasa_pty::AgentKind::Codex, _)));
        let fresh = agent.is_none();
        anyhow::ensure!(!fresh || !self.migrate_running_any(), "앞선 이사가 끝난 뒤 새 셸을 옮겨 주세요");
        if !fresh && transfer.is_none() {
            let destination = kasa_device::machines::machines().into_iter()
                .find(|machine| kasa_device::machines::same_machine_bases(&machine.base, base))
                .and_then(|machine| machine.machine_id)
                .ok_or_else(|| anyhow::anyhow!("도착 기기의 신원을 아직 확인하지 못했어요. 연결 상태를 확인해 주세요"))?;
            let snapshot = self.transfer_snapshot_gui(crate::transfer_endpoints::machine_context()?);
            transfer = Some(default_migration_request(&snapshot, pid, destination)?);
        }
        if let Some(request) = &transfer {
            self.validate_transfer_identity(&request.session)?;
        }
        let resume = if fresh { None } else {
            self.collab.hub.refresh();
            resolve_resume(resume, Some(&self.collab.hub.state(pid)))
        };
        // 턴 중 이사는 하던 일을 자른다 — SIGTERM 이 진행 중 턴을 버리고, 옮겨간
        // 학생은 하다 만 채로 앉는다(2026-08-31 지적 「이사하고 작업이 끊겨」).
        // 일하는 학생은 죽이지 않고 예약한다: 턴이 끝나면(스피너가 꺼지고 잠시
        // 이어지면) 틱(run_pending_migrations)이 이 함수를 다시 부른다. force 는
        // 「끊겨도 지금 당장」으로 통과. 학생이 스스로 신청하는 셀프 이사는 그 CLI
        // 호출 자체가 턴 중이라 언제나 이 길로 온다 — 즉답 받고 제 턴을 마치면 간다.
        {
            let working = !fresh && !force && self.migration_working(pid);
            if working || self.migrate_running_any() {
                self.migrate_queue.push(PendingMigration {
                    pane: pid.to_string(),
                    base: base.to_string(),
                    cwd: remote_cwd.map(str::to_string),
                    force,
                    run: run.map(str::to_string),
                    idle_since: (!working).then(|| Instant::now() - std::time::Duration::from_secs(3)),
                    transfer: transfer.clone(),
                    resume: resume.clone(),
                });
                let reason = if working { "현재 턴이 끝나면" } else { "앞선 이사가 끝나면" };
                let message = format!("예약됨 — {pid} {reason} 이사해요. 아직 도착한 상태가 아니에요");
                self.set_toast(message.clone());
                return Ok(message);
            }
        }
        let sid = if fresh {
            None
        } else {
            // codex 도 같은 지도에 실린다 — statusline 바인딩이 하네스 불문이라
            // pane_claude_sid 가 codex pane 에선 rollout uuid 를 쥔다.
            Some(self.pane_claude_sid.get(pid).cloned().ok_or_else(|| {
                anyhow::anyhow!(
                    "{pid} 의 세션 id 를 아직 모른다 — 대화를 한 번 주고받은 뒤 다시"
                )
            })?)
        };
        let cwd = migration_cwd(&sess, pid)
            .ok_or_else(|| anyhow::anyhow!("{pid} 의 작업 폴더를 못 읽었다"))?;
        let remote_cwd = remote_cwd
            .map(str::to_string)
            .unwrap_or_else(|| cwd.to_string_lossy().into_owned());
        // 모델·effort 는 claude 가 죽기 전에 떠 둔다 — 원천이 statusline 보고라
        // 프로세스가 사라지면 다음 스냅샷에서 빠질 수 있다.
        let (model, effort) = self
            .agent_cfg_snapshot()
            .get(pid)
            .cloned()
            .unwrap_or_default();
        let jsonl = match &sid {
            None => None,
            Some(_) if is_codex => None, // codex 는 아래 rollout 운반이 대신 간다
            Some(sid) => Some(
                kasa_socket::sessions::session_jsonl_path(&cwd, sid)
                    .filter(|p| p.exists())
                    .or_else(|| socket::transcript_path_for_session(sid))
                    .ok_or_else(|| anyhow::anyhow!("세션 {sid} 의 대화 파일을 못 찾았다"))?,
            ),
        };
        // codex 의 대화 정본은 rollout(append-only 한 파일)이다. 자리는 지금 찾아
        // 두고 **묶기는 SIGTERM 뒤에** 한다 — 마지막 턴 조각까지 실리게(jsonl 을
        // 끄고 나서 올리는 것과 같은 순서).
        let rollout = match &sid {
            Some(sid) if is_codex => Some(
                socket::codex_rollout_for_session(sid).ok_or_else(|| {
                    anyhow::anyhow!("세션 {sid} 의 Codex rollout 을 못 찾았다")
                })?,
            ),
            _ => None,
        };
        // 권한 모드를 승계한다 — 안 실으면 옮겨간 학생이 기본값(auto)으로 떠서
        // 「왜 오토모드로 바뀌었냐」가 된다(사용자 2026-08-27). 화면 문구를 읽지 않고
        // **도는 프로세스의 인자**를 본다 — 그게 유일한 진실이다.
        // 태생 스폰(fresh)은 물려받을 인자가 없다 — 학생 스폰 관례(bypass)를 따른다.
        let bypass = match &agent {
            None => true,
            Some((_, agent_pid)) => kasa_pty::process_cmdline(*agent_pid).is_some_and(|cmd| {
                if is_codex {
                    cmd.contains("--dangerously-bypass-approvals-and-sandbox")
                } else {
                    cmd.contains("--dangerously-skip-permissions")
                }
            }),
        };
        let character = self
            .ws
            .lock()
            .unwrap()
            .pane_character
            .get(pid)
            .cloned()
            .filter(|c| !c.is_empty());
        // 출발 전에 이 학생의 정체를 **이 기계에도** 못박는다(바인딩+수동 표식) —
        // 돌아왔을 때의 복원·명단 검사가 개명하지 못하게. 도착지 쪽은 워커의
        // repersona 가 sid 를 실어 같은 못박기를 한다(2026-08-31 시로코→케이 실측).
        if let (Some(s), Some(ch)) = (&sid, &character) {
            let _ = kasa_characters::character::bind_session_character(s, ch);
            if !crate::verification_run() { kasa_characters::character::mark_manual_pick(s); }
        }
        let label = kasa_device::machines::label_for_base(base).unwrap_or_else(|| base.to_string());
        let origin = crate::transfer_endpoints::machine_context().map(|(_, label)| label.clone()).unwrap_or_default();
        let origin_room = self.migration_origin_room(pid);
        let title = self.migration_title(pid);
        let plan = MigratePlan {
            pid: pid.to_string(),
            label: label.clone(),
            base: base.to_string(),
            remote_cwd,
            cwd: cwd.to_string_lossy().into_owned(),
            force,
            agent_pid: agent.as_ref().map(|(_, p)| *p),
            sid,
            is_codex,
            jsonl,
            rollout,
            character,
            model,
            effort,
            bypass,
            run: if fresh && transfer.is_some() { Some(":".to_string()) } else { run.map(str::to_string) },
            transfer,
            resume,
            origin,
            origin_room,
            title,
        };
        let mc = &mut self.info.machines_col;
        mc.busy = Some((pid.to_string(), format!("{label} 로 이사 중")));
        mc.note = None;
        mc.progress = Some(state::MigrateProgress::new(
            pid,
            &label,
            plan.character.as_deref().unwrap_or(""),
            reply,
        ));
        self.chrome_dirty = true;
        if plan.transfer.is_some() {
            sess.set_input_closed(true, false)?;
            self.migrate_frozen = Some((pid.to_string(), Arc::downgrade(&sess), sess.input_revision()));
        }
        let proxy = self.proxy.clone();
        std::thread::spawn(move || migrate_worker(plan, proxy));
        Ok(format!("이사 시작 — {pid} → {label}, 진행은 Info 「다른 기계」에서"))
    }

    /// 이 pane 의 이사가 지금 워커에서 도는 중인가 — 부른 쪽이 「시작됨」과
    /// 「예약됨·끝남」을 갈라야 busy·note 를 잘못 걷지 않는다.
    pub(crate) fn migrate_running(&self, pane: &str) -> bool {
        self.info
            .machines_col
            .progress
            .as_ref()
            .is_some_and(|p| p.pane == pane && p.finished.is_none())
    }

    pub(crate) fn migrate_running_any(&self) -> bool {
        self.info
            .machines_col
            .progress
            .as_ref()
            .is_some_and(|p| p.finished.is_none())
    }

    pub(crate) fn migration_tick_deadline(&self) -> Option<Instant> {
        // A self-request finishes its turn without generating another window event.
        (!self.migrate_queue.is_empty() && !self.migrate_running_any())
            .then(|| Instant::now() + std::time::Duration::from_millis(250))
    }

    /// 워커의 단계 보고를 체크리스트에 적는다(`UserEvent::MigrateStage`).
    pub(crate) fn migrate_stage(
        &mut self,
        pane: &str,
        idx: usize,
        st: state::MigrateStageState,
        note: &str,
    ) {
        let Some(p) = self.info.machines_col.progress.as_mut() else { return };
        if p.pane != pane {
            return;
        }
        if let Some(s) = p.stages.get_mut(idx) {
            s.0 = st;
            s.1 = note.to_string();
        }
        self.info.machines_col.busy = Some((
            pane.to_string(),
            format!("{} — {}", state::MIGRATE_STAGES.get(idx).copied().unwrap_or(""), note),
        ));
        self.chrome_dirty = true;
    }

    /// 이사의 마지막 단계(GUI 스레드) — 같은 pane id 자리에 원격 셸을 앉히고 resume
    /// 을 주입한다(`UserEvent::MigrateDone`). 워커가 실패로 끝났으면 여기서 정리만.
    pub(crate) fn migrate_finish(
        &mut self,
        pid: &str,
        outcome: std::result::Result<Box<MigrateReady>, String>,
        restart: Option<SourceRestart>,
    ) {
        let launched = outcome.as_ref().ok().is_some_and(|ready| ready.launched);
        let reserved = outcome.as_ref().ok().filter(|ready| !ready.launched).and_then(|ready| ready.transfer_reserved.clone())
            .zip(outcome.as_ref().ok().map(|ready| ready.base.clone()));
        let mut result = match outcome {
            Err(why) => Err(why),
            Ok(r) => self.migrate_seat(pid, *r).map_err(|e| format!("{e:#}")),
        };
        if self.migrate_frozen.as_ref().is_some_and(|(pane, _, _)| pane == pid) {
            if let Some((_, frozen, _)) = self.migrate_frozen.take() {
                if let Some(session) = self.pty.get(pid).filter(|_| self.transfer_surface_open(pid)) {
                    release_migration_input(&frozen, session);
                }
            }
        }
        if launched { result = result.map_err(|why| format!("{why}\n도착 기기에서는 대화가 재개됐어요. 출발 창은 그대로 두었어요")); }
        if result.is_err() {
            if let Some((identity, base)) = reserved {
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    if let Err(error) = kasa_remote::remote::transfer_close(&base, &identity) {
                        eprintln!("[transfer] attach cleanup failed {base} {}: {error:#}", identity.pane_id);
                        let _ = proxy.send_event(UserEvent::RepoCatchup("도착 기기에 준비한 빈 셸을 정리하지 못했어요".into()));
                    }
                });
                result = result.map_err(|why| format!("{why}\n대화는 출발 기기에 남아 있어요. 그 기기에서 세션을 다시 켜야 해요"));
            }
        }
        if let (Err(why), Some(restart)) = (&result, restart) {
            let restarted = self.restart_source(pid, &restart);
            result = Err(format!("{why}\n{}", if restarted { "출발 기기에서 같은 대화를 다시 켰어요" }
                else { "출발 칸이 바뀌어 다시 켜지 못했어요 — 그 칸에서 직접 켜 주세요" }));
        }
        if let Err(why) = &result {
            // 덮인 채 도는 이사(lid_away)는 토스트를 볼 사람이 없다 — 남는 기록은 로그뿐이다.
            eprintln!("[migrate] {pid} 이사 실패: {why}");
        }
        let mc = &mut self.info.machines_col;
        let ok = result.is_ok();
        if let Some(p) = mc.progress.as_mut().filter(|p| p.pane == pid) {
            let last = p.stages.len() - 1;
            match &result {
                Ok(id) => {
                    p.stages[last] = (state::MigrateStageState::Done, id.clone());
                }
                Err(why) => {
                    // 돌던 단계가 실패한 것이다 — 없으면(검사 전에 죽음) 마지막 단계에.
                    let i = p
                        .stages
                        .iter()
                        .position(|(s, _)| *s == state::MigrateStageState::Running)
                        .unwrap_or(last);
                    p.stages[i] = (state::MigrateStageState::Failed, why.clone());
                    for (s, _) in p.stages.iter_mut().skip(i + 1) {
                        if *s == state::MigrateStageState::Pending {
                            *s = state::MigrateStageState::Skipped;
                        }
                    }
                }
            }
            p.finished = Some((std::time::Instant::now(), ok));
            if let Some(reply) = p.reply.take() {
                let _ = reply.send(result.clone());
            }
        }
        mc.busy = None;
        match result {
            Ok(id) => {
                mc.note = Some((pid.to_string(), true, format!("이사 완료 · {id}")));
                self.set_toast(format!("이사 완료 — {pid} → {id}"));
            }
            Err(why) => {
                mc.note = Some((pid.to_string(), false, why.clone()));
                self.set_toast(format!("이사 실패 — {why}"));
            }
        }
        // 다음 틱에 바로 새 배치를 읽게.
        self.info.machines_col.last_refresh = None;
        self.chrome_dirty = true;
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }

    /// 끈 출발 하네스를 그 칸에서 같은 대화로 다시 켠다. 칸이 원격으로 바뀌었거나 셸에 다른 것이 돌면 안 친다.
    fn restart_source(&mut self, pid: &str, restart: &SourceRestart) -> bool {
        let Some(session) = self.pty.get(pid).cloned() else { return false };
        if kasa_remote::remote::is_remote_pane(pid) || session.input_closed() || session.active_agent().is_some()
            || !crate::transfer_endpoints::idle_shell(session.shell_pid(), &kasa_pty::fresh_process_table())
        {
            return false;
        }
        let cmd = restore_agent_command(Some(if restart.is_codex { "codex" } else { "claude" }), Some(&restart.sid), true,
            Some(restart.model.as_str()).filter(|s| !s.is_empty()), Some(restart.effort.as_str()).filter(|s| !s.is_empty()));
        let cmd = if restart.bypass {
            let flag = if restart.is_codex { "--dangerously-bypass-approvals-and-sandbox" } else { "--dangerously-skip-permissions" };
            format!("{} {flag}\r", cmd.trim_end_matches('\r'))
        } else { cmd };
        let cmd = windows_shell_line(&session, None, &cmd).unwrap_or(cmd);
        self.pending_restores.push((session, cmd, Instant::now() + std::time::Duration::from_millis(900)));
        true
    }

    /// ⑦ 자리 갈아끼우기 + 켜기. 원격 pane 소환까지는 워커가 끝냈고, 여기는 이
    /// 창의 PTY 지도·배치를 만지는 부분이라 GUI 스레드여야 한다.
    pub(super) fn migrate_seat(&mut self, pid: &str, r: MigrateReady) -> Result<String> {
        self.migrate_stage(pid, state::MIGRATE_STAGES.len() - 1, state::MigrateStageState::Running, "");
        let Some(sess) = self.pty.get(pid).cloned() else {
            anyhow::bail!("이사 도중 pane {pid} 이 사라졌다");
        };
        if let Some(source) = &r.source_identity {
            anyhow::ensure!(self.transfer_surface_open(pid) && crate::transfer_endpoints::token_for(pid, &sess) == source.token
                && self.migrate_frozen.as_ref().is_some_and(|(id, frozen, revision)| id == pid
                    && frozen.ptr_eq(&Arc::downgrade(&sess)) && *revision == sess.input_revision()),
                "이사 중 출발 칸의 세션이 바뀌었어요");
        }
        // Keep the current shell responsive until the remote handshake succeeds.
        // 맨 셸 폴백은 캐릭터가 통째로 새 배정으로 굴러간다 — 조용히 지나가면
        // 「이사했더니 딴 학생이 됐다」로만 보이므로 크게 말한다.
        if r.character.is_some() && r.remote_pane.is_none() {
            self.set_toast(
                "저쪽에 캐릭터 pane 을 못 만들어 맨 셸로 간다 — 캐릭터가 새로 배정될 수 있다"
                    .to_string(),
            );
        }
        // 같은 pane id 로 원격 셸을 앉힌다 — 자리·이름·학생 배정 유지.
        let (c, rows) = sess.size();
        let spec = kasa_remote::remote::RemoteSpec {
                base: r.base.clone(),
                pane: r.remote_pane.clone(),
                // 이어받기(pane 지정)면 cwd 는 무시된다 — 그 셸은 이미 떠 있고,
                // 아래 주입이 `cd` 로 옮긴다.
                cwd: r.remote_pane.is_none().then(|| r.remote_cwd.clone()),
                token: None,
                // 역이사의 재료다: 어느 기계로 갔고(라벨), 거기 어디서 돌며
                // (remote_cwd), 돌아오면 어디로 갈지(origin = 지금 이 로컬 경로).
                identity: kasa_remote::remote::RemoteIdentity {
                    label: kasa_device::machines::label_for_base(&r.base).unwrap_or_default(),
                    remote_cwd: Some(r.remote_cwd.clone()),
                    origin_cwd: Some(r.cwd.clone()),
                    owned: false,
                },
            };
        let remote = if r.launched { kasa_remote::remote::open_view(spec, pid)? }
            else { kasa_remote::remote::connect(spec, pid, c, rows)? };
        sess.stop_reader();
        // Register before starting the pump: its generation guard rejects
        // queued snapshots while the registry still points at the old shell.
        self.insert_pty(pid.to_string(), remote.session.clone());
        self.pump_pty_screens(
            remote.session.screens.clone(),
            pid.to_string(),
            std::sync::Arc::downgrade(&remote.session),
        );
        self.dead_panes.lock().unwrap().retain(|x| x != pid);
        // 태생 스폰 + 실행 명령 지정(`mini codex`)이면 그 명령을 **그대로** 돌린다 —
        // 하네스 불문이 요점이라 플래그를 덧붙이지 않는다. 그 외엔 claude resume.
        let cmd = match (&r.sid, &r.run) {
            (None, Some(run)) => format!("{}\r", run.trim()),
            _ => {
                let c = restore_agent_command(
                    Some(if r.is_codex { "codex" } else { "claude" }),
                    r.sid.as_deref(),
                    r.sid.is_some(),
                    Some(r.model.as_str()).filter(|s| !s.is_empty()),
                    Some(r.effort.as_str()).filter(|s| !s.is_empty()),
                );
                if r.bypass {
                    let flag = if r.is_codex {
                        "--dangerously-bypass-approvals-and-sandbox"
                    } else {
                        "--dangerously-skip-permissions"
                    };
                    format!("{} {flag}\r", c.trim_end_matches('\r'))
                } else {
                    c
                }
            }
        };
        // 방 이사로 준비한 빈 셸은 작업 폴더에서 이미 떠 있다 — 칠 것이 자리표시(`:`)뿐이면 안 친다. cmd·PowerShell
        // 은 `:` 를 명령으로 못 읽는다.
        let idle_placeholder = r.transfer_reserved.is_some() && r.sid.is_none() && r.run.as_deref() == Some(":");
        // 갓 만든 원격 pane 의 셸은 소환된 자리(그 창의 기준 pane)에서 뜬다 — 레포로 옮겨 놓고 이어받아야 학생이 제
        // 코드 위에서 깬다. 옮기기와 명령 줄은 그 기기가 제 칸 셸 문법으로 짓는다(Windows 칸은 `cd '…' &&` 를 못 읽는다).
        let seated_pane = r.remote_pane.as_ref().filter(|_| r.transfer_reserved.is_none() && !r.launched);
        if let Some(remote_pane) = seated_pane {
            launch_in_remote_pane(
                self.proxy.clone(), pid.to_string(), r.base.clone(), remote_pane.clone(), Some(r.remote_cwd.clone()),
                cmd.trim_end_matches('\r').to_string(),
                // 갓 소환된 pane 은 셸이 뜨는 데 한 박자 더 걸린다.
                std::time::Duration::from_millis(2200),
            );
        } else if !r.launched && !idle_placeholder { self.pending_restores.push((
            remote.session.clone(),
            cmd,
            // 갓 소환된 pane 은 셸이 뜨는 데 한 박자 더 걸린다.
            std::time::Instant::now() + std::time::Duration::from_millis(2200),
        )); }
        // 원래 자리는 명령이 닿은 뒤 걷는다 — 그때까지는 이 링크가 명령을 나른다. 저쪽에
        // 방 pane 이 안 생긴(헤드리스 `web-` 셸) 경우는 이 링크가 유일한 손잡이라 남긴다.
        self.migrate_handoff = r.remote_pane.is_some().then(|| crate::MigrateHandoff {
            pid: pid.to_string(),
            session: Arc::downgrade(&remote.session),
            label: kasa_device::machines::label_for_base(&r.base).unwrap_or_default(),
            base: r.base.clone(),
            remote_id: remote.remote_id.clone(),
            at: std::time::Instant::now() + std::time::Duration::from_millis(if r.launched { 0 } else { 3500 }),
        });
        let (wc, wr) = self.window_cells();
        self.resize_backend(wc, wr);
        self.publish_pty_layout();
        if let Some(w) = &self.window {
            w.request_redraw();
        }
        Ok(remote.remote_id)
    }

    /// 역이사 — 원격 pane 의 claude 를 **이 기계로** 데려온다(migrate 의 거울).
    ///
    /// 순서: ①돌아올 폴더 확인(없으면 홈) ②원격 claude 곱게 끄기(권한 모드도
    /// 여기서 받는다) ③대화 내려받기 ④원격 셸 철거 + 같은 pane id 로 로컬
    /// PTY 스왑 ⑤`claude --resume` 주입. 순방향과 같이 **세션 파일만** 옮긴다
    /// (2026-09-14) — bundle 싱크·clone 은 걷었다.
    ///
    /// ②가 ③보다 먼저인 이유: jsonl 은 살아 있는 동안에도 읽을 수 있지만, 끄기
    /// 전에 받으면 마지막 턴이 파일에 덜 실린 채 건너온다 — 순방향이 SIGTERM
    /// 뒤에 업로드하는 것과 같은 순서다.
    pub(crate) fn migrate_pane_back(
        &mut self,
        pid: &str,
        local_cwd: Option<&str>,
        force: bool,
    ) -> Result<String> {
        self.ensure_user_mutation_target(
            pid,
            crate::settings_room::SettingsMutation::Migrate,
        )?;
        let Some(sess) = self.pty.get(pid).cloned() else {
            anyhow::bail!("pane {pid} 이 없다");
        };
        let Some(info) = kasa_remote::remote::remote_info(pid) else {
            anyhow::bail!("{pid} 은 원격 pane 이 아니다 — 데려올 것이 없다");
        };
        // sid — 이사로 나간 pane 은 이 창이 기억하지만, **원격에서 태어난 학생**의
        // 거울은 모른다(bind-transcript 는 몸통이 있는 기계에서만 돈다). 그때는 그
        // 기계에 묻는다(2026-09-02 코유키 감사 — 전엔 「sid 없음」으로 거부해 손으로
        // bind-transcript 를 해야 했다). 얻은 값은 기억해 둔다 — 다음 시도·저장에.
        let local_sid = self.pane_claude_sid.get(pid).cloned();
        let fetched = if local_sid.is_none() {
            self.migrate_progress(pid, "저쪽 캐릭터의 대화 id 묻는 중…".to_string());
            kasa_remote::remote::remote_pane_session(&info.base, &info.remote_id, None)
        } else {
            None
        };
        let sid = back_migration_sid(local_sid, fetched)?;
        self.pane_claude_sid.insert(pid.to_string(), sid.clone());
        // 방 이사 뒤 이쪽에 남는 것은 그 기기 방의 보기 창이라 이사 링크의 기억(remote_cwd)이 없다 — 그 기기가
        // 알려 준 칸 목록의 cwd 로 메운다.
        let remote_cwd = info.remote_cwd.clone().or_else(|| {
            crate::machinescol::remote_pane_facts(pid)
                .and_then(|(_, facts)| facts.get("cwd")?.as_str().filter(|cwd| !cwd.is_empty()).map(str::to_string))
        });
        let Some(remote_cwd) = remote_cwd else {
            anyhow::bail!("{pid} 의 원격 작업 폴더를 모른다 — 옛 저장본이다. 한 번 재시작해 다시 저장되면 생긴다");
        };
        // 순방향과 같은 관문 — 원격 학생이 턴 중이면 agent-stop 이 그 턴을 자른다.
        // 미러 그리드가 원격 화면 그대로라 같은 스피너 판정이 통한다.
        if !force {
            let working = self.migration_working(pid);
            if working {
                self.migrate_queue.retain(|q| q.pane != pid);
                self.migrate_queue.push(PendingMigration {
                    pane: pid.to_string(),
                    base: "local".into(),
                    cwd: local_cwd.map(str::to_string),
                    force,
                    run: None,
                    idle_since: None,
                    transfer: None,
                    resume: None,
                });
                self.set_toast(format!("{pid} 는 지금 일하는 중 — 턴이 끝나면 데려온다"));
                return Ok(format!("예약됨 — {pid} 가 하던 턴을 마치면 데려온다"));
            }
        }
        let machine = kasa_device::machines::machines()
            .into_iter()
            .find(|m| m.base == info.base.trim_end_matches('/'));
        let dest = local_cwd
            .map(str::to_string)
            .or_else(|| info.origin_cwd.clone())
            .or_else(|| {
                machine
                    .as_ref()
                    .and_then(|m| kasa_device::machines::map_remote_to_local(m, &remote_cwd))
            })
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "돌아올 로컬 경로를 모른다 — --cwd 로 지정하거나 machines.json 에 roots 를 적어라"
                )
            })?;
        // 돌아올 폴더가 이 기계에 없으면 홈에서 대화만 잇는다 — clone 으로 만들어
        // 주던 옛 단계는 걷었다(2026-09-14).
        let dest = if std::path::Path::new(&dest).is_dir() {
            dest
        } else {
            let home = kasa_socket::home_dir()
                .map(|h| h.to_string_lossy().into_owned())
                .ok_or_else(|| anyhow::anyhow!("{dest} 가 없고 홈도 몰라 돌아올 자리를 못 정한다"))?;
            self.set_toast(format!("{dest} 가 없어 홈에서 잇는다"));
            home
        };
        // 모델·effort 는 원격이 죽기 전에 떠 둔다(순방향과 같은 이유). 이 창의 보고는
        // 이사로 나가기 전 값이라 원격에서 태어난 학생에겐 없다 — 그땐 그 기계의
        // 목록(`/term/panes` model·effort)이 정본이고, 낡은 원격이면 기본값이다.
        let (model, effort) = self
            .agent_cfg_snapshot()
            .get(pid)
            .cloned()
            .filter(|(m, e)| !m.is_empty() || !e.is_empty())
            .or_else(|| kasa_remote::remote::remote_pane_cfg(&info.base, &info.remote_id, None))
            .unwrap_or_default();
        // 원격 claude 곱게 끄기. 이미 꺼져 있으면(None) 권한 모드를 모르니 안전한
        // 쪽(물어보는 모드)으로 둔다.
        self.migrate_progress(pid, "저쪽 캐릭터 곱게 끄는 중…".to_string());
        let bypass = match kasa_remote::remote::remote_agent_stop(&info.base, &info.remote_id, None, force) {
            Ok(stopped) => stopped.unwrap_or(false),
            Err(e) => {
                if force {
                    eprintln!("[migrate-back] 원격 종료 확인 실패(강행): {e:#}");
                    false
                } else {
                    anyhow::bail!(
                        "원격 claude 를 못 껐다({e:#}) — 반쯤 산 채 데려오면 같은 대화를 다툰다. 알고 강행하려면 --force"
                    );
                }
            }
        };
        self.migrate_progress(pid, "대화 내려받는 중…".to_string());
        // 하네스는 짐작하지 않고 **대화가 어느 창구에 있느냐**로 가른다 — codex
        // 창구를 먼저 물어(없으면 None — 낡은 기계도 같은 답) claude 로 물러선다.
        let codex_pack = kasa_remote::remote::fetch_codex_session(&info.base, &sid, None)?;
        let is_codex = codex_pack.is_some();
        if let Some((rel, bytes)) = &codex_pack {
            // 로컬 설치는 서버 POST 창구와 같은 함수 — 검증·충돌 보관 정책이
            // 창구마다 갈리지 않게 한 벌로 쓴다(다르면 기존 것을 보관하고 앉힘).
            let home = kasa_socket::home_dir()
                .map(|h| h.join(".codex"))
                .ok_or_else(|| anyhow::anyhow!("HOME 을 몰라 Codex home 을 못 정한다"))?;
            let note = kasa_remote::codexhome::install_codex_rollout(
                &home,
                &sid,
                std::path::Path::new(rel),
                bytes,
            )?;
            self.set_toast(format!("Codex 대화: {note}"));
        } else {
            let bytes =
                kasa_remote::remote::download_transcript(&info.base, &remote_cwd, &sid, None)?;
            let jsonl =
                kasa_socket::sessions::session_jsonl_path(std::path::Path::new(&dest), &sid)
                    .ok_or_else(|| anyhow::anyhow!("HOME 을 몰라 대화 저장 위치를 못 정한다"))?;
            // 크기 후퇴 관문 — 서버 업로드 쪽 규칙의 거울. 로컬에 더 큰 대화가 있으면
            // 받은 쪽이 낡은 것이다(대개 이사 전 사본이 더 작으니 평소엔 통과).
            if let Ok(meta) = std::fs::metadata(&jsonl) {
                if meta.len() > bytes.len() as u64 && !force {
                    anyhow::bail!(
                        "로컬에 더 큰 대화가 이미 있다({}B > {}B) — 원격 쪽이 낡았다. 알고 덮으려면 --force",
                        meta.len(),
                        bytes.len()
                    );
                }
            }
            if let Some(dir) = jsonl.parent() {
                std::fs::create_dir_all(dir)
                    .map_err(|e| anyhow::anyhow!("대화 폴더 생성 실패: {e}"))?;
            }
            let tmp = jsonl.with_extension("jsonl.part");
            std::fs::write(&tmp, &bytes)
                .and_then(|_| std::fs::rename(&tmp, &jsonl))
                .map_err(|e| anyhow::anyhow!("대화 저장 실패: {e}"))?;
        }
        // 원격 셸을 진짜 끝낸다 — 안 걷으면 그 기계에 빈 학생 pane 이 좀비로 남는다.
        // 매니저가 이미 죽었어도(연결 유실) 실패가 아니다: 남은 셸은 닿을 때 걷는다.
        self.migrate_progress(pid, "창 바꿔 끼우고 캐릭터 깨우는 중…".to_string());
        let _ = kasa_remote::remote::kill_remote(pid);
        // GUI pane 은 위 kill 로 안 걷힌다(앱이 제 Arc 를 쥔다) — 그 기계의 pane 자체를
        // 닫는다. 실패해도 이사는 성립한다(저쪽에 빈 셸 pane 이 남을 뿐): 로그만.
        if let Err(e) = kasa_remote::remote::close_remote_pane(&info.base, &info.remote_id, None, true) {
            eprintln!("[migrate-back] 원격 pane {} 닫기 실패(무시): {e:#}", info.remote_id);
        }
        // 같은 pane id 로 로컬 PTY 스왑(swap_character 골격).
        let (c, r) = sess.size();
        let room = self.ws.lock().unwrap().pane_room.get(pid).cloned();
        let mut env = crate::proxy_env(pid);
        if let Some(ref rm) = room {
            env.push(("KASATERM_ROOM".to_string(), rm.clone()));
        }
        // 데려온 학생은 **같은 캐릭터로** 앉힌다 — pending 없이 배정을 돌리면
        // 랜덤 풀에서 새 학생이 뽑혀, 몸(대화)은 그대로인데 이름·얼굴이 바뀐다
        // (2026-08-31 실측: 시로코가 이사 왕복 뒤 케이로 둔갑 — 이 줄이 주사위였다).
        // pending 은 명시 지정이라 중복이어도 존중된다(assign_character_env 규칙).
        let prior_character = self.ws.lock().unwrap().pane_character.get(pid).cloned();
        if let Some(ref ch) = prior_character {
            self.pending_character = Some(ch.clone());
        }
        env.extend(self.assign_character_env(pid, Some(&dest), room.as_deref()));
        let session = kasa_pty::PtySession::start(kasa_pty::PtyOptions {
            shell: resolve_default_shell(),
            cwd: Some(dest.clone()),
            cols: c,
            rows: r,
            env,
            pane_id: pid.to_string(),
            initial_scrollback: Vec::new(),
        })
        .map_err(|e| anyhow::anyhow!("로컬 셸 스폰 실패: {e:#}"))?;
        let session = Arc::new(session);
        // insert 가 원격 링크 세션을 떨군다 — 링크 매니저는 Drop 으로 걷힌다.
        self.insert_pty(pid.to_string(), session.clone());
        self.pump_pty_screens(
            session.screens.clone(),
            pid.to_string(),
            std::sync::Arc::downgrade(&session),
        );
        self.dead_panes.lock().unwrap().retain(|x| x != pid);
        self.pane_cwd_cache
            .insert(pid.to_string(), std::path::PathBuf::from(&dest));
        let cmd = restore_agent_command(
            Some(if is_codex { "codex" } else { "claude" }),
            Some(&sid),
            true,
            Some(model.as_str()).filter(|s| !s.is_empty()),
            Some(effort.as_str()).filter(|s| !s.is_empty()),
        );
        let cmd = if bypass {
            let flag = if is_codex {
                "--dangerously-bypass-approvals-and-sandbox"
            } else {
                "--dangerously-skip-permissions"
            };
            format!("{} {flag}\r", cmd.trim_end_matches('\r'))
        } else {
            cmd
        };
        let cmd = windows_shell_line(&session, None, &cmd).unwrap_or(cmd);
        self.pending_restores.push((
            session,
            cmd,
            std::time::Instant::now() + std::time::Duration::from_millis(900),
        ));
        // 정체를 못박는다 — sid 바인딩 + 수동 표식 + 다음 부팅용 persona override.
        // 이게 없으면 명단·테마를 바꾼 다음 복원이 데려온 학생을 또 개명한다.
        if let Some(ref ch) = prior_character {
            self.repersona_pane(pid, ch);
        }
        let (wc, wr) = self.window_cells();
        self.resize_backend(wc, wr);
        self.publish_pty_layout();
        if let Some(w) = &self.window {
            w.request_redraw();
        }
        self.set_toast(format!("{pid} 을 이 기계로 데려왔어요 ({dest})"));
        Ok("local".into())
    }

    /// 이사 예약 실행기 — 틱마다 불려, 예약된 pane 의 턴이 끝났는지(스피너 꺼짐이
    /// 잠시 이어졌는지) 보고 끝났으면 이사를 실행한다. 한 틱에 하나만 발사한다 —
    /// migrate_pane 은 GUI 스레드에서 몇 초를 먹으므로 몰아서 하면 화면이 굳는다.
    pub(crate) fn run_pending_migrations(&mut self) {
        {
            // 이사는 한 번에 하나다 — 도는 동안 발사하면 「이미 도는 중」으로 실패하고 그 예약은
            // 큐에서 빠진 채 사라진다(예약이 둘 이상일 때).
            if self.migrate_queue.is_empty() || self.migrate_running_any() {
                return;
            }
            // 닫힌 pane 의 예약부터 걷는다 — index 판정보다 먼저.
            {
                let pty = &self.pty;
                self.migrate_queue.retain(|q| pty.contains_key(&q.pane));
            }
            let now = std::time::Instant::now();
            let mut fire: Option<PendingMigration> = None;
            {
                let mut i = 0;
                while i < self.migrate_queue.len() {
                    let working = !self.migrate_queue[i].force && self.migration_working(&self.migrate_queue[i].pane);
                    let q = &mut self.migrate_queue[i];
                    if working {
                        q.idle_since = None;
                        i += 1;
                        continue;
                    }
                    // 도구 호출 사이의 짧은 틈을 턴 끝으로 오판하지 않게 몇 초
                    // 이어진 조용함만 발사한다(스피너는 도구 사이에도 떠 있지만
                    // 프레임 경계의 빈 순간이 있을 수 있다 — 값싼 보험).
                    let since = *q.idle_since.get_or_insert(now);
                    if fire.is_none()
                        && now.duration_since(since) >= std::time::Duration::from_secs(3)
                    {
                        fire = Some(self.migrate_queue.remove(i));
                        continue;
                    }
                    i += 1;
                }
            }
            let Some(q) = fire else { return };
            // 학생이 그새 스스로 꺼졌으면 순방향 예약은 취소한다 — 그대로 돌리면
            // 태생 스폰(fresh)으로 새서 빈 claude 가 저쪽에 태어난다. 역이사(local)는
            // 에이전트가 원격에 있어 이 판정이 성립하지 않으니 그냥 간다.
            if q.base != "local" && q.run.is_none() {
                let alive = self
                    .pty
                    .get(&q.pane)
                    .and_then(|s| s.shell_pid())
                    .and_then(|sh| {
                        kasa_pty::agent_pid_for_shell_shared(sh)
                    })
                    .is_some();
                if !alive {
                    self.set_toast(format!(
                        "{} 의 캐릭터가 꺼져 있어 예약 이사를 취소했다",
                        q.pane
                    ));
                    return;
                }
            }
            let res = if q.base == "local" {
                self.migrate_pane_back(&q.pane, q.cwd.as_deref(), q.force)
            } else {
                self.migrate_pane_with_destination(
                    &q.pane,
                    &q.base,
                    q.cwd.as_deref(),
                    q.force,
                    q.run.as_deref(),
                    Some(q.resume.as_deref().unwrap_or("")),
                    None,
                    q.transfer,
                )
            };
            // 보내기는 워커로 넘어간다 — busy·토스트는 migrate_finish 몫. 데려오기와
            // 검사 실패만 여기서 마무리한다(안 풀면 원격 메뉴가 잠긴 채 남는다).
            if res.is_ok() && self.migrate_running(&q.pane) {
                return;
            }
            self.info.machines_col.busy = None;
            match res {
                Ok(id) => self.set_toast(format!("예약 이사 완료: {} → {id}", q.pane)),
                Err(e) => {
                    eprintln!("[migrate] 예약 이사 실패({}): {e:#}", q.pane);
                    self.set_toast(format!("예약 이사 실패({}): {e:#}", q.pane));
                }
            }
        }
    }
}

/// 데려오기(`migrate … local`)가 이어갈 세션 id 를 정한다 — 이 창이 기억하는 것이
/// 먼저, 없으면 원격이 답한 것. 둘 다 없으면 이유를 사람 말로.
///
/// 원격 답은 검증한다: claude 세션 id 는 uuid, codex rollout 도 uuid 꼴이라 그 밖의
/// 글자(경로·공백·HTML 오류 페이지)가 오면 `--resume` 에 실을 수 없다.
pub(super) fn back_migration_sid(local: Option<String>, remote: Option<String>) -> Result<String> {
    let ok = |s: &str| {
        !s.is_empty()
            && s.len() <= 80
            && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    };
    if let Some(s) = local.filter(|s| ok(s)) {
        return Ok(s);
    }
    match remote {
        Some(s) if ok(&s) => Ok(s),
        Some(s) => anyhow::bail!("원격이 준 세션 id 가 이상하다({s:?}) — 저쪽 프로그램을 갱신해라"),
        None => anyhow::bail!(
            "세션 id 를 모른다 — 저쪽 캐릭터가 아직 첫 프롬프트 전이거나(대화 파일이 없다) 저쪽 프로그램이 낡아 `/pane-session` 이 없다. 저쪽에서 한마디 시킨 뒤 다시 데려와라"
        ),
    }
}

#[cfg(test)]
mod migrate_back_tests {
    use super::back_migration_sid;

    #[test]
    fn local_memory_wins_over_remote() {
        let sid = back_migration_sid(Some("aaaa-1".into()), Some("bbbb-2".into())).unwrap();
        assert_eq!(sid, "aaaa-1");
    }

    /// 원격에서 태어난 학생 — 이 창은 모르고 원격만 안다. 전엔 여기서 거부했다.
    #[test]
    fn remote_answer_fills_the_gap() {
        let sid = back_migration_sid(None, Some("3f2a1b7c-0000-4000-8000-000000000001".into())).unwrap();
        assert_eq!(sid, "3f2a1b7c-0000-4000-8000-000000000001");
    }

    #[test]
    fn garbage_from_remote_is_refused_with_reason() {
        let e = back_migration_sid(None, Some("<html>404</html>".into())).unwrap_err();
        assert!(e.to_string().contains("이상하다"), "{e}");
        let e = back_migration_sid(None, None).unwrap_err();
        assert!(e.to_string().contains("첫 프롬프트"), "{e}");
    }

    /// 이 창의 기억이 비어 있는 문자열이면(저장본 손상) 원격 답으로 넘어간다.
    #[test]
    fn blank_local_memory_is_not_a_memory() {
        let sid = back_migration_sid(Some(String::new()), Some("rollout-1".into())).unwrap();
        assert_eq!(sid, "rollout-1");
    }
}

#[cfg(test)]
mod transfer_concurrency_tests {
    use super::*;

    #[test]
    fn room_members_share_one_origin_key_across_separate_moves() {
        let members = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
        let mut keys = HashMap::new();
        let first = pick_origin_key(&mut keys, &members(&["%1", "%2", "%3"]), || "fresh-a".into());
        assert_eq!(first, "fresh-a");
        // %1 은 떠났다. 남은 식구가 같은 열쇠를 들고 있어 뒤따라 옮긴 대화도 같은 도착 방을 찾는다.
        let later = pick_origin_key(&mut keys, &members(&["%2", "%3"]), || "fresh-b".into());
        assert_eq!(later, "fresh-a");
        let other = pick_origin_key(&mut keys, &members(&["%7"]), || "fresh-c".into());
        assert_eq!(other, "fresh-c", "다른 방은 새 열쇠");
        // 다른 방에서 옮겨 온 칸은 지금 방의 열쇠를 따른다.
        let joined = pick_origin_key(&mut keys, &members(&["%7", "%2", "%3"]), || "fresh-d".into());
        assert_eq!(joined, "fresh-a");
        assert_eq!(keys.get("%7").map(String::as_str), Some("fresh-a"));
    }

    #[test]
    fn self_migration_pins_conversation_and_source_room() {
        use kasa_socket::transfer::*;
        let identity = SessionIdentity { machine_id: "book".into(), pane_id: "%4".into(),
            session_id: Some("conversation".into()), instance: "instance".into(), token: "surface".into() };
        let mut snapshot = MachineSnapshot { rooms: vec![RoomInfo { id: "room".into(), title: "작업".into() }],
            sessions: vec![SessionRow { identity: identity.clone(), room_id: Some("room".into()), ..Default::default() }],
            ..Default::default() };
        let request = default_migration_request(&snapshot, "%4", "mini".into()).unwrap();
        assert_eq!(request.session, identity);
        assert_eq!(request.destination_machine, "mini");
        assert_eq!(request.room, RoomTarget::New("작업".into()));
        snapshot.sessions[0].identity.session_id = None;
        assert!(default_migration_request(&snapshot, "%4", "mini".into()).is_err());
        snapshot.sessions[0].identity = identity;
        snapshot.rooms.clear();
        assert!(default_migration_request(&snapshot, "%4", "mini".into()).is_err());
        snapshot.sessions[0].room_id = None;
        snapshot.sessions[0].title = "별도 작업".into();
        assert_eq!(default_migration_request(&snapshot, "%4", "mini".into()).unwrap().room,
            RoomTarget::New("별도 작업".into()));
    }

    #[test]
    fn failed_migration_releases_its_input_even_after_a_draft_reservation() {
        let session = || {
            let (tx, events) = crossbeam_channel::unbounded();
            let pty = kasa_pty::PtySession::start_external(kasa_pty::PtyOptions::default(),
                kasa_pty::ExternalIo { events, writer: Box::new(std::io::sink()), on_resize: Arc::new(|_, _| {}) }).unwrap();
            (Arc::new(pty), tx)
        };
        let (source, _events) = session();
        source.set_input_closed(true, false).unwrap();
        let revision = source.input_revision();
        let frozen = Arc::downgrade(&source);
        source.reserve_input_draft();
        assert!(source.input_revision() > revision);
        release_migration_input(&frozen, &source);
        assert!(!source.input_closed());
        assert!(source.input_draft_present());
        let (replacement, _replacement_events) = session();
        replacement.set_input_closed(true, false).unwrap();
        release_migration_input(&frozen, &replacement);
        assert!(replacement.input_closed());
    }

    #[test]
    fn an_old_or_replaced_destination_is_rejected_before_source_stop() {
        use kasa_socket::transfer::MachineSnapshot;
        let mut destination = MachineSnapshot { machine_id: "mini".into(), room_transfer_supported: true,
            launch_supported: true, ..Default::default() };
        assert!(ensure_prepared_destination(&destination, "mini").is_ok());
        assert!(ensure_prepared_destination(&destination, "other").is_err());
        destination.launch_supported = false;
        assert!(ensure_prepared_destination(&destination, "mini").is_err());
        destination.launch_supported = true;
        destination.room_transfer_supported = false;
        assert!(ensure_prepared_destination(&destination, "mini").is_err());
    }

    #[test]
    fn another_request_cannot_replace_the_first_queued_destination() {
        let request = kasa_socket::transfer::MigrateRequest {
            session: kasa_socket::transfer::SessionIdentity { pane_id: "%4".into(), ..Default::default() },
            destination_machine: "mini".into(), room: kasa_socket::transfer::RoomTarget::New("첫 방".into()),
        };
        let queue = vec![PendingMigration {
            pane: "%4".into(), base: "mini".into(), cwd: None, force: false, run: None,
            idle_since: None, transfer: Some(request.clone()), resume: None,
        }];
        assert!(ensure_migration_slot(&queue, "%4").is_err());
        assert!(ensure_migration_slot(&queue, "%5").is_ok());
        assert_eq!(queue[0].transfer.as_ref().unwrap().room, request.room);
    }

    #[test]
    fn same_session_restarted_with_a_different_process_is_rejected() {
        assert!(ensure_transfer_agent(Some(100), Some(101)).is_err());
        assert!(ensure_transfer_agent(Some(100), None).is_err());
        assert!(ensure_transfer_agent(None, Some(100)).is_err());
        assert!(ensure_transfer_agent(Some(100), Some(100)).is_ok());
        assert!(ensure_transfer_agent(None, None).is_ok());
    }
}

/// 이사 워커의 재료 — GUI 가 검사·수집을 끝내고 스레드에 통째로 넘긴다. 전부
/// 소유값이라 워커는 App 을 모른다.
pub(super) struct MigratePlan {
    pub(super) pid: String,
    /// 명부 라벨 — 오류 문장에 어느 기계인지 박는다.
    pub(super) label: String,
    pub(super) base: String,
    pub(super) remote_cwd: String,
    pub(super) cwd: String,
    pub(super) force: bool,
    pub(super) agent_pid: Option<u32>,
    pub(super) sid: Option<String>,
    pub(super) is_codex: bool,
    pub(super) jsonl: Option<std::path::PathBuf>,
    pub(super) rollout: Option<std::path::PathBuf>,
    pub(super) character: Option<String>,
    pub(super) model: String,
    pub(super) effort: String,
    pub(super) bypass: bool,
    pub(super) run: Option<String>,
    pub(super) transfer: Option<kasa_socket::transfer::MigrateRequest>,
    pub(super) resume: Option<String>,
    /// 이 기기 이름 — 도착 학생에게 어디서 왔는지 알린다.
    pub(super) origin: String,
    pub(super) origin_room: Option<String>,
    pub(super) title: Option<String>,
}

/// 워커가 끝내고 GUI 에 돌려주는 것 — ⑦(자리 갈아끼우기·켜기)에 필요한 만큼만.
#[derive(Clone, Debug)]
pub(crate) struct MigrateReady {
    pub(crate) launched: bool,
    pub(crate) source_identity: Option<kasa_socket::transfer::SessionIdentity>,
    pub(crate) base: String,
    pub(crate) remote_cwd: String,
    /// 출발한 로컬 경로 — 역이사가 돌아올 자리.
    pub(crate) cwd: String,
    pub(crate) sid: Option<String>,
    pub(crate) is_codex: bool,
    pub(crate) model: String,
    pub(crate) effort: String,
    pub(crate) bypass: bool,
    pub(crate) run: Option<String>,
    pub(crate) transfer_reserved: Option<kasa_socket::transfer::SessionIdentity>,
    /// 저쪽에 소환된 학생 pane. None 이면 맨 셸로 물러선다.
    pub(crate) remote_pane: Option<String>,
    pub(crate) character: Option<String>,
}

/// 이사 ①~④ — 네트워크·기다림뿐이라 GUI 밖에서 돈다. 단계마다 `MigrateStage`,
/// 끝에 `MigrateDone` 을 보낸다. 실패는 그 단계가 Running 인 채로 Err 가 가고,
/// GUI 가 그 자리에 ✗ 를 찍는다.
/// 도착 대화에 이어 할 일을 한 번 넣는다. 재개 확인 직후엔 도착 기기 보드가 새 대화 번호를 아직 못 실어
/// 「identity changed」로 거절할 수 있어 같은 메시지 번호로 잠깐 다시 보낸다(받은 쪽 장부가 중복을 거른다).
fn send_resume(address: &serde_json::Value, body: &str) -> Result<()> {
    let params = serde_json::json!({ "message_id": kasa_socket::tell::new_message_id(), "address": address,
        "body": body, "title": "이사 뒤 이어서" });
    let deadline = Instant::now() + std::time::Duration::from_secs(20);
    loop {
        match kasa_collab::tell_service::submit_remote(&params) {
            Ok(_) => return Ok(()),
            Err(error) if Instant::now() >= deadline => return Err(error),
            Err(_) => std::thread::sleep(std::time::Duration::from_secs(1)),
        }
    }
}

pub(super) fn migrate_worker(p: MigratePlan, proxy: winit::event_loop::EventLoopProxy<UserEvent>) {
    use state::MigrateStageState as S;
    let stage = |i: usize, st: S, note: String| {
        let _ = proxy.send_event(UserEvent::MigrateStage(p.pid.clone(), i, st, note));
    };
    let mut reserved: Option<kasa_socket::transfer::SessionRow> = None;
    let mut launched = false;
    let mut source_stopped = false;
    let validate = || -> Result<()> {
        if let Some(request) = &p.transfer {
            let (tx, rx) = std::sync::mpsc::channel();
            proxy.send_event(UserEvent::ValidateTransfer(request.session.clone(), p.force, tx))
                .map_err(|_| anyhow::anyhow!("출발 창이 닫혔어요"))?;
            rx.recv_timeout(std::time::Duration::from_secs(10))
                .map_err(|_| anyhow::anyhow!("출발 세션 상태를 확인하지 못했어요"))?
                .map_err(anyhow::Error::msg)?;
        }
        Ok(())
    };
    let mut outcome = (|| -> Result<MigrateReady> {
        // ① 저쪽 폴더 확인 — 같은 경로가 저쪽에 없으면 **홈에서** 대화만 잇는다.
        // 레포를 만들어 맞추던 옛 단계는 걷었다(2026-09-14). 창구가 없는 옛 판은
        // 있다고 치고 그대로 간다 — 그때 폴더가 없으면 저쪽 셸의 cd 가 실패하고,
        // resume 명령이 홈에서 뜬다(대화 파일은 그 경로 이름으로 올라가 있으니 안 잇긴다).
        let mut remote_cwd = p.remote_cwd.clone();
        stage(0, S::Running, String::new());
        if let Some(request) = &p.transfer {
            let destination = kasa_remote::remote::transfer_snapshot(&p.base)?;
            ensure_prepared_destination(&destination, &request.destination_machine)?;
        }
        match kasa_remote::remote::remote_path_probe(&p.base, &remote_cwd, None) {
            Ok(Some((true, _))) => stage(0, S::Done, "있음".to_string()),
            Ok(Some((false, _))) if p.transfer.is_some() => anyhow::bail!(
                "도착 기기에 작업 폴더 {} 가 없어요. 작업 파일을 먼저 준비해 주세요. 출발 세션은 유지했어요", remote_cwd),
            Ok(Some((false, home))) if !home.is_empty() => {
                remote_cwd = home;
                stage(0, S::Done, "없음 — 홈에서 잇는다".to_string());
            }
            Ok(Some((false, _))) => anyhow::bail!(
                "{}에 {} 가 없고 저쪽 홈도 못 알아냈다",
                p.label,
                p.remote_cwd
            ),
            Ok(None) if p.transfer.is_some() => anyhow::bail!("도착 작업 폴더를 확인할 수 없어요. 출발 세션은 유지했어요"),
            Ok(None) => stage(0, S::Done, "옛 판 — 있다고 치고".to_string()),
            Err(e) => anyhow::bail!("{} 쪽 폴더 확인: {e:#}", p.label),
        }
        if let Some(request) = &p.transfer {
            validate()?;
            reserved = Some(kasa_remote::remote::transfer_spawn(&p.base, &kasa_socket::transfer::SpawnRequest {
                room: request.room.clone(),
                cwd: remote_cwd.clone(),
                character: p.character.clone(),
                origin_room: p.origin_room.clone(),
                title: p.title.clone(),
            })?);
            // 긴 복사·도착 방 생성 사이 출발 세션이 바뀌거나 일을 재개할 수 있다.
            validate()?;
        }
        let fast_launch = if let Some(target) = reserved.as_ref().filter(|_| p.sid.is_some()) {
            let mut snapshot = kasa_remote::remote::transfer_snapshot(&p.base)?;
            if snapshot.launch_supported {
                // 도착 셸이 프롬프트를 낼 때까지. Windows PowerShell 은 사용자 프로필(conda 등)로 7초 남짓 걸린다
                // (2026-10-23 실측 6.8초) — 그동안 출발 세션은 그대로라 넉넉히 기다린다.
                let deadline = Instant::now() + std::time::Duration::from_secs(20);
                loop {
                    let row = snapshot.sessions.iter().find(|row| row.identity == target.identity)
                        .ok_or_else(|| anyhow::anyhow!("준비한 도착 셸이 바뀌었어요. 출발 세션은 유지했어요"))?;
                    anyhow::ensure!(row.input_revision == target.input_revision, "도착 셸에 새 입력이 있어요. 출발 세션은 유지했어요");
                    if row.launch_ready && row.shell_closeable { break; }
                    anyhow::ensure!(Instant::now() < deadline, "도착 셸이 준비되지 않았어요. 출발 세션은 유지했어요");
                    std::thread::sleep(std::time::Duration::from_millis(40));
                    snapshot = kasa_remote::remote::transfer_snapshot(&p.base)?;
                }
                true
            } else { false }
        } else { false };
        if p.transfer.is_some() {
            validate()?;
            let table = kasa_pty::fresh_process_table();
            let shell = kasa_pty::lookup_session(&p.pid).and_then(|session| session.shell_pid());
            let current = shell.and_then(|shell| kasa_pty::agent_pid_for_pane(&table, shell, &p.pid)).map(|(_, pid)| pid);
            ensure_transfer_agent(p.agent_pid, current)?;
            if p.agent_pid.is_none() && !crate::transfer_endpoints::idle_shell(shell, &table) {
                anyhow::bail!("이사 준비 중 셸에서 작업이 시작됐어요. 현재 작업을 유지하고 이사를 중단했어요");
            }
        }
        // ③ 곱게 끈다 — SIGKILL 은 jsonl 마지막 조각을 유실할 수 있다. 안 죽으면
        // 강행하지 않고 세운다: 반쯤 산 claude 와 원격 resume 이 같은 대화를
        // 다투는 것이 최악이다(옛 9-pane 사고의 원형). 태생 스폰은 끌 것도
        // 옮길 대화도 없어 ③④를 통째로 건너뛴다.
        match (p.agent_pid, &p.sid) {
            (Some(agent_pid), Some(sid)) => {
                stage(1, S::Running, String::new());
                let session = kasa_pty::lookup_session(&p.pid).ok_or_else(|| anyhow::anyhow!("출발 칸이 사라졌어요"))?;
                let kind = if p.is_codex { kasa_pty::AgentKind::Codex } else { kasa_pty::AgentKind::Claude };
                kasa_remote::agent_stop::stop_agent(&session, kind, agent_pid, p.force, || {
                    crate::tell_delivery::resumed_input_ready(&session, kind)
                })
                .map_err(|e| anyhow::anyhow!("{e:#} — 이사를 세웠다"))?;
                source_stopped = true;
                stage(1, S::Done, String::new());
                // ③ 대화 옮기기
                if let Some(jsonl) = &p.jsonl {
                    let size = std::fs::metadata(jsonl)
                        .map(|m| format!("{:.1}MB", m.len() as f64 / 1048576.0))
                        .unwrap_or_default();
                    stage(2, S::Running, size.clone());
                    kasa_remote::remote::upload_transcript(
                        &p.base,
                        &remote_cwd,
                        sid,
                        jsonl,
                        None,
                        p.force,
                    )?;
                    stage(2, S::Done, size);
                }
                if let Some(rollout) = &p.rollout {
                    // 끄고 난 뒤에 묶는다 — append-only rollout 의 마지막 조각까지.
                    // 검증(헤더·경로·id 교차)은 운반 helper 가 전담한다.
                    stage(2, S::Running, "Codex 대화 묶는 중".to_string());
                    let home = kasa_remote::codexhome::codex_home_of_rollout(rollout)
                        .ok_or_else(|| {
                            anyhow::anyhow!(
                                "rollout 이 sessions 트리 밖이다: {}",
                                rollout.display()
                            )
                        })?;
                    let bundle = kasa_socket::sessions::codex_sessions::bundle_codex_session(
                        &home, rollout,
                    )?;
                    if bundle.session_id != *sid {
                        anyhow::bail!(
                            "rollout 헤더 id({}) 가 pane 세션 id({sid}) 와 다르다",
                            bundle.session_id
                        );
                    }
                    let file = bundle
                        .files
                        .into_iter()
                        .next()
                        .ok_or_else(|| anyhow::anyhow!("빈 Codex bundle"))?;
                    let size = format!("{:.1}MB", file.bytes.len() as f64 / 1048576.0);
                    stage(2, S::Running, format!("Codex 대화 {size} 옮기는 중"));
                    let note = kasa_remote::remote::push_codex_session(
                        &p.base,
                        sid,
                        &file.codex_home_relative_path.to_string_lossy(),
                        file.bytes,
                        None,
                    )?;
                    stage(2, S::Done, note);
                }
            }
            _ => {
                stage(1, S::Skipped, "끌 캐릭터 없음".to_string());
                stage(2, S::Skipped, "옮길 대화 없음".to_string());
            }
        }
        // ④ 목적지에 **진짜 학생 pane** 을 먼저 만든다 — 그래야 옮겨간 자리에
        // 캐릭터·보드·훅이 다 붙는다. 창 없는 축소판 서버는 이 창구가 없으므로
        // 실패하고, 그때는 옛 경로(맨 셸 스폰)로 물러선다 — 반쪽이라도 대화는 잇는다.
        let remote_pane = if let Some(row) = &reserved {
            stage(3, S::Done, "선택한 방에 새 자리 준비됨".to_string());
            if !fast_launch { if let Some(character) = &p.character {
                kasa_remote::remote::repersona(&p.base, &row.identity.pane_id, character, p.sid.as_deref(), None)?;
            } }
            Some(row.identity.pane_id.clone())
        } else { match &p.character {
            None => {
                stage(3, S::Skipped, "캐릭터 없음 — 맨 셸".to_string());
                None
            }
            Some(c) => {
                stage(3, S::Running, c.clone());
                match kasa_remote::remote::spawn_student_pane(&p.base, c, None) {
                    Ok(id) => {
                        // 소환만으로는 못 미덥다 — 이름표만 그 학생이고 말투는 남의
                        // 것으로 뜬 실측이 있다(2026-08-27, pane id 재사용 자리).
                        // claude 를 띄우기 직전에 한 번 더 박는다 — sid 까지 실어
                        // 도착지 복원·명단 검사도 이 학생을 개명하지 못하게 한다.
                        if let Err(e) =
                            kasa_remote::remote::repersona(&p.base, &id, c, p.sid.as_deref(), None)
                        {
                            eprintln!("[migrate] 캐릭터 못박기 실패(계속 진행): {e:#}");
                        }
                        stage(3, S::Done, format!("{c} · {id}"));
                        Some(id)
                    }
                    Err(e) => {
                        eprintln!("[migrate] 진짜 pane 소환 실패 — 맨 셸로 물러섭니다: {e:#}");
                        stage(3, S::Done, format!("소환 실패 — 맨 셸로: {e:#}"));
                        None
                    }
                }
            }
        }};
        if fast_launch {
            let target = reserved.as_ref().ok_or_else(|| anyhow::anyhow!("도착 자리가 없어요"))?;
            stage(4, S::Running, "도착 기기에서 대화 재개를 확인하고 있어요".into());
            let ready = kasa_remote::remote::transfer_launch(&p.base, &kasa_socket::transfer::LaunchRequest {
                target: target.identity.clone(), session_id: p.sid.clone().unwrap(),
                harness: if p.is_codex { "codex" } else { "claude" }.into(),
                model: p.model.clone(), effort: p.effort.clone(), bypass: p.bypass,
                input_revision: target.input_revision,
            })?;
            anyhow::ensure!(ready.identity.token == target.identity.token && ready.identity.session_id == p.sid,
                "도착 대화의 신원이 바뀌었어요");
            launched = true;
            let _ = kasa_device::machines::refresh_panes_now(&p.base);
            if let (Some(text), Some(sid)) = (&p.resume, &p.sid) {
                let address = serde_json::json!({
                    "machine_id": target.identity.machine_id, "surface_key": reserved.as_ref().map(|row| row.surface_key.clone()),
                    "surface_id": target.identity.pane_id, "session_id": sid, "instance_id": target.identity.instance,
                });
                let note = match send_resume(&address, &resume_body(&p.origin, &p.label, &remote_cwd, text)) {
                    Ok(()) => format!("{} 에게 이어 할 일을 넣었어요 — {text}", p.character.as_deref().unwrap_or("도착 세션")),
                    Err(error) => {
                        eprintln!("[migrate] {} 이어 할 일 못 넣음: {error:#}", p.pid);
                        format!("이사는 됐는데 이어 할 일을 못 넣었어요 — 도착 칸에 직접 알려 주세요: {error:#}")
                    }
                };
                let _ = proxy.send_event(UserEvent::RepoCatchup(note));
            }
        }
        Ok(MigrateReady {
            launched,
            source_identity: p.transfer.as_ref().map(|request| request.session.clone()),
            base: p.base.clone(),
            remote_cwd,
            cwd: p.cwd.clone(),
            sid: p.sid.clone(),
            is_codex: p.is_codex,
            model: p.model.clone(),
            effort: p.effort.clone(),
            bypass: p.bypass,
            run: p.run.clone(),
            transfer_reserved: reserved.as_ref().map(|row| row.identity.clone()),
            remote_pane,
            character: p.character.clone(),
        })
    })();
    if p.transfer.is_some() && source_stopped {
        outcome = outcome.map_err(|error| anyhow::anyhow!(
            "{error:#}\n대화는 출발 기기에 남아 있어요. 그 기기에서 세션을 다시 켜야 해요"
        ));
    }
    if outcome.is_err() && !launched {
        if let Some(row) = reserved.take() {
            if let Err(error) = kasa_remote::remote::transfer_close(&p.base, &row.identity) {
                eprintln!("[transfer] reserved shell cleanup failed {} {}: {error:#}", p.base, row.identity.pane_id);
                let _ = proxy.send_event(UserEvent::RepoCatchup("이사는 실패했고 도착 방의 빈 셸을 정리하지 못했어요".into()));
                outcome = outcome.map_err(|error| anyhow::anyhow!("{error:#}\n도착 기기에 준비한 빈 셸이 남아 있을 수 있어요"));
            }
        }
    }
    let restart = (outcome.is_err() && source_stopped && !launched).then(|| p.sid.clone()).flatten()
        .map(|sid| SourceRestart { sid, is_codex: p.is_codex, model: p.model.clone(), effort: p.effort.clone(), bypass: p.bypass });
    let sent = proxy.send_event(UserEvent::MigrateDone(
        p.pid.clone(),
        outcome.map(Box::new).map_err(|e| format!("{e:#}")),
        restart,
    ));
    if sent.is_err() && !launched {
        if let Some(row) = reserved {
            let _ = kasa_remote::remote::transfer_close(&p.base, &row.identity);
        }
    }
}
