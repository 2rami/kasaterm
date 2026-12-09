use super::*;
mod launch;
pub(crate) use launch::PendingLaunch;
use std::collections::HashSet;
use kasa_socket::transfer::{MachineSnapshot, RoomInfo, RoomTarget, SessionIdentity, SessionRow, SpawnRequest};
use std::sync::{OnceLock, Weak};

pub(crate) type Reply<T> = std::sync::mpsc::Sender<std::result::Result<T, String>>;

struct Binding {
    session: Weak<kasa_pty::PtySession>,
    token: String,
}

fn bindings() -> &'static Mutex<HashMap<String, Binding>> {
    static VALUE: OnceLock<Mutex<HashMap<String, Binding>>> = OnceLock::new();
    VALUE.get_or_init(Default::default)
}

fn created_rooms() -> &'static Mutex<HashSet<String>> {
    static VALUE: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    VALUE.get_or_init(Default::default)
}

/// 출발 방 열쇠 → 그 방 식구가 처음 도착하며 세운 협업 방. 방 번호는 닫힐 때 당겨지고 방 열쇠는 첫 칸의
/// 정체라 식구가 들고 나면 바뀐다 — 오래 남는 것은 협업 방 이름뿐이다.
fn origin_rooms() -> &'static Mutex<HashMap<String, String>> {
    static VALUE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    VALUE.get_or_init(Default::default)
}

/// 같은 출발 방에서 앞서 온 식구가 있는 방. 사람이 그 방 이름을 바꿨으면 따로 세운다 — 요청한 쪽은 도착 방을
/// 이름으로 확인한다.
fn origin_landing(rooms: Vec<(RoomInfo, usize, Option<String>)>, collab: &str, title: &str) -> Option<RoomInfo> {
    rooms.into_iter()
        .find(|(room, _, found)| found.as_deref() == Some(collab) && room.title.trim() == title.trim())
        .map(|(room, _, _)| room)
}

/// 도착 셸이 뜨기 전 자리만 잡아 둔 빈 세션 — 그동안은 어느 방에도 없어서 배치 밖 칸 정리가 잃은 칸으로 본다.
/// 거기서 놓아 버리면 `finish_transfer_spawn` 이 「생성을 취소했어요」로 이사를 실패시킨다.
fn spawn_reservations() -> &'static Mutex<HashSet<String>> {
    static VALUE: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    VALUE.get_or_init(Default::default)
}

pub(crate) fn is_spawn_reservation(pane: &str) -> bool {
    spawn_reservations().lock().unwrap().contains(pane)
}

/// 이 앱 실행의 번호 — 판(board) 주소의 `instance_id` 와 같은 값이어야 한다. 따로 만들면 이사가 도착 칸에 넣는
/// 이어 할 일(tell)이 판 주소와 어긋나 「remote pane identity changed」로 거절된다.
pub(crate) fn instance() -> &'static str {
    kasa_collab::board_service::instance_id()
}

pub(crate) fn machine_context() -> Result<&'static (String, String)> {
    static VALUE: OnceLock<(String, String)> = OnceLock::new();
    if VALUE.get().is_none() {
        let id = kasa_device::mobile::machine_identity().ok_or_else(|| anyhow::anyhow!("이 기계의 신원을 확인하지 못했어요"))?;
        let _ = VALUE.set((id, kasa_device::machines::self_label()));
    }
    Ok(VALUE.get().unwrap())
}

pub(crate) fn token_for(id: &str, session: &Arc<kasa_pty::PtySession>) -> String {
    let mut map = bindings().lock().unwrap();
    let entry = map.entry(id.to_string()).or_insert_with(|| Binding {
        session: Arc::downgrade(session), token: uuid::Uuid::new_v4().to_string(),
    });
    if !Weak::ptr_eq(&entry.session, &Arc::downgrade(session)) {
        *entry = Binding { session: Arc::downgrade(session), token: uuid::Uuid::new_v4().to_string() };
    }
    entry.token.clone()
}

pub(crate) fn idle_shell(pid: Option<u32>, table: &[(u32, u32, String)]) -> bool {
    // Git bash 런처는 실셸을 자식으로 늘 물고 있어, 그대로 보면 빈 셸도 「작업 중」이다.
    let Some(pid) = pid.map(|pid| kasa_pty::input_shell_pid(table, pid)) else { return false };
    let is_shell = table.iter().find(|(found, _, _)| *found == pid).is_some_and(|(_, _, name)| {
        let name = name.trim_start_matches('-').to_ascii_lowercase();
        let name = name.strip_suffix(".exe").unwrap_or(&name);
        matches!(name, "zsh" | "bash" | "sh" | "dash" | "fish" | "ksh" | "csh" | "tcsh" | "pwsh" | "powershell" | "cmd")
    });
    is_shell
        && !table.iter().any(|(_, parent, _)| *parent == pid)
        && kasa_pty::agent_for_shell(table, pid).is_none()
}

/// 새 칸 셸이 입력줄 표식(OSC 133 B)을 내는가 — 도착 셸의 준비 판정이 그것을 본다. 맥은 zsh rc 가,
/// Windows 는 cmd·PowerShell·Git bash 에 칸 셸을 띄울 때 심는다(`kasa-pty` lifecycle).
pub(crate) fn prepared_launch_supported() -> bool {
    let shell = resolve_default_shell().or_else(|| std::env::var("SHELL").ok());
    let stem = shell.as_deref().and_then(|shell| std::path::Path::new(shell).file_stem())
        .map(|stem| stem.to_string_lossy().to_ascii_lowercase());
    if cfg!(windows) {
        return stem.as_deref().is_none_or(|stem| matches!(stem, "cmd" | "pwsh" | "powershell" | "bash"));
    }
    cfg!(unix) && stem.as_deref() == Some("zsh")
}

pub(crate) fn enrich_snapshot(snapshot: &mut MachineSnapshot) {
    let table = kasa_pty::fresh_process_table();
    for row in &mut snapshot.sessions {
        let session = kasa_pty::lookup_session(&row.identity.pane_id);
        if !session.as_ref().is_some_and(|session| token_for(&row.identity.pane_id, session) == row.identity.token) {
            row.shell_closeable = false;
            row.unavailable_reason = Some("목록을 읽는 동안 세션이 바뀌었어요".into());
            continue;
        }
        let pid = session.as_ref().and_then(|s| s.shell_pid());
        row.harness = pid.and_then(|pid| kasa_pty::agent_for_shell(&table, pid)).map(|agent| agent.as_str().to_string());
        row.shell_closeable &= idle_shell(pid, &table);
        if row.harness.is_none() {
            row.identity.session_id = None;
            row.name.clear();
            row.status = if row.shell_closeable { "idle" } else { "working" }.to_string();
        } else if row.identity.session_id.is_none() {
            row.unavailable_reason = Some("대화 정보를 확인하는 중이에요".into());
        }
        row.cwd = pid.and_then(crate::socket::pid_cwd).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| row.cwd.clone());
        if pid.is_none() || !pid.is_some_and(|pid| table.iter().any(|(found, _, _)| *found == pid)) {
            row.unavailable_reason = Some("실행 상태를 확인하지 못했어요".into());
        }
    }
}

#[derive(Clone)]
pub(crate) struct SpawnPlan {
    pane: String,
    expected: Weak<kasa_pty::PtySession>,
    room: RoomTarget,
    collab_room: Option<String>,
    cwd: String,
    character: Option<String>,
    origin_room: Option<String>,
    title: Option<String>,
    cols: u16,
    rows: u16,
}

impl std::fmt::Debug for SpawnPlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.debug_struct("SpawnPlan").field("pane", &self.pane).finish() }
}

pub(crate) struct Spawned {
    pub plan: SpawnPlan,
    pub outcome: Mutex<Option<Result<(Arc<kasa_pty::PtySession>, Option<String>)>>>,
}

impl std::fmt::Debug for Spawned {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.debug_struct("Spawned").field("plan", &self.plan).finish() }
}

pub(crate) fn spawn(plan: SpawnPlan) -> Spawned {
    let outcome = (|| {
        let mut env = crate::proxy_env(&plan.pane);
        env.retain(|(key, _)| key != "KASATERM_ROOM");
        env.push(("KASATERM_ROOM".into(), plan.collab_room.clone().unwrap_or_default()));
        let mut sid = None;
        if let Some(name) = &plan.character {
            let assigned = kasa_characters::character::new_session_id();
            let slug = kasa_characters::character::rslug(std::path::Path::new(&plan.cwd), plan.collab_room.as_deref());
            kasa_characters::character::write_marker(&slug, &plan.pane, name)?;
            kasa_characters::character::bind_session_character(&assigned, name)?;
            env.extend([
                ("KASATERM_CHARACTER".into(), name.clone()),
                ("KASATERM_SESSION_ID".into(), assigned.clone()),
                ("KASATERM_AGENT_SUFFIX".into(), crate::agent_name_suffix()),
                ("KASATERM_AGENT_SLUG".into(), crate::theme::agent_slug(name)),
            ]);
            if socket::read_claude_persona() {
                if let Some(persona) = kasa_characters::character::persona_for_any(name) {
                    env.push(("KASATERM_PERSONA".into(), persona));
                }
            }
            sid = Some(assigned);
        }
        let session = Arc::new(kasa_pty::PtySession::start(kasa_pty::PtyOptions {
            pane_id: plan.pane.clone(), cwd: Some(plan.cwd.clone()), shell: resolve_default_shell(),
            cols: plan.cols, rows: plan.rows, env, initial_scrollback: Vec::new(),
        })?);
        Ok((session, sid))
    })();
    Spawned { plan, outcome: Mutex::new(Some(outcome)) }
}

impl App {
    fn transfer_rooms(&self) -> Vec<(RoomInfo, usize, Option<String>)> {
        let ws = self.ws.lock().unwrap();
        (0..self.windows.len()).filter(|idx| self.internal_room_kind_at(*idx).is_none()).map(|idx| {
            let leaves = self.window_leaves(idx);
            let title = self.window_name_override.get(&idx).cloned()
                .or_else(|| self.window_labels.get(idx).map(|value| value.0.clone()).filter(|v| !v.is_empty()))
                .unwrap_or_else(|| format!("{}번 방", idx + 1));
            let id = leaves.first().and_then(|id| self.pty.get(id).map(|session| format!("room:{}", token_for(id, session))))
                .unwrap_or_else(|| format!("empty:{}:{idx}:{title}", instance()));
            let collab = leaves.iter().find_map(|id| ws.pane_room.get(id).cloned());
            (RoomInfo { id, title }, idx, collab)
        }).collect()
    }

    pub(crate) fn transfer_room_at(&self, idx: usize) -> Option<RoomInfo> {
        self.transfer_rooms().into_iter().find(|(_, at, _)| *at == idx).map(|(room, _, _)| room)
    }

    pub(crate) fn transfer_snapshot_gui(&self, machine: &(String, String)) -> MachineSnapshot {
        let rooms = self.transfer_rooms();
        // A new PTY starts with an unknown-draft flag; revision zero proves no input or IME reservation has occurred.
        let ready: HashSet<String> = self.pty.iter().filter(|(id, session)| !session.input_closed() && (session.input_revision() == 0 || !session.input_draft_present())
            && self.shell_prompt_grid(id).is_some_and(|line| line.trim().is_empty())).map(|(id, _)| id.clone()).collect();
        let ws = self.ws.lock().unwrap();
        let sessions = self.pty.iter().filter(|(id, _)| !kasa_remote::remote::is_remote_pane(id)).map(|(id, session)| {
            let outer = ws.outer_for_pty(id).unwrap_or_else(|| id.clone());
            let room = rooms.iter().find(|(_, idx, _)| self.window_leaves(*idx).contains(&outer));
            let activity = self.pane_activity.get(id);
            SessionRow {
                surface_key: kasa_collab::surface_keys::ensure(id),
                identity: SessionIdentity { machine_id: machine.0.clone(), pane_id: id.clone(),
                    session_id: self.pane_claude_sid.get(id).cloned(), instance: instance().into(), token: token_for(id, session) },
                local_panes: vec![id.clone()],
                name: ws.pane_character.get(id).cloned().unwrap_or_default(),
                title: ws.panes.get(&outer).and_then(|p| p.title.clone()).unwrap_or_default(),
                cwd: self.pane_cwd_cache.get(id).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
                harness: None, status: activity.map(|a| a.status.clone()).unwrap_or_else(|| "idle".into()),
                room_id: room.map(|(r, _, _)| r.id.clone()),
                shell_closeable: !(outer == *id && ws.panes.get(&outer).is_some_and(|p| p.tabs.len() > 1)),
                unavailable_reason: None,
                input_revision: session.input_revision(),
                launch_ready: ready.contains(id),
                conversation_ready: Some(self.pane_claude_sid.contains_key(id)
                    && session.active_agent().is_some_and(|agent| crate::tell_delivery::resumed_input_ready(session, agent))),
            }
        }).collect();
        MachineSnapshot { machine_id: machine.0.clone(), label: machine.1.clone(), instance: instance().into(),
            rooms: rooms.into_iter().map(|(room, _, _)| room).collect(), sessions,
            room_transfer_supported: self.tmux.is_none(), launch_supported: prepared_launch_supported() && self.tmux.is_none() }
    }

    pub(crate) fn validate_transfer_identity(&self, identity: &SessionIdentity) -> Result<()> {
        anyhow::ensure!(self.transfer_surface_open(&identity.pane_id), "선택한 세션이 닫혔어요");
        if identity.machine_id != machine_context()?.0 || identity.instance != instance() || identity.token.is_empty() {
            anyhow::bail!("앱이 바뀌었어요. 목록을 새로 읽어 주세요");
        }
        let session = self.pty.get(&identity.pane_id).ok_or_else(|| anyhow::anyhow!("선택한 세션이 이미 닫혔어요"))?;
        if kasa_remote::remote::is_remote_pane(&identity.pane_id) || token_for(&identity.pane_id, session) != identity.token {
            anyhow::bail!("선택한 자리에 다른 세션이 있어요. 목록을 새로 읽어 주세요");
        }
        let active = session.active_agent().is_some();
        if identity.session_id.is_some() != active {
            anyhow::bail!("선택한 셸의 실행 상태가 바뀌었어요. 목록을 새로 읽어 주세요");
        }
        if let Some(sid) = &identity.session_id {
            if self.pane_claude_sid.get(&identity.pane_id) != Some(sid) {
                anyhow::bail!("선택한 대화가 바뀌었어요. 목록을 새로 읽어 주세요");
            }
        }
        self.ensure_user_mutation_target(&identity.pane_id, crate::settings_room::SettingsMutation::Split)?;
        Ok(())
    }

    pub(crate) fn transfer_surface_open(&self, id: &str) -> bool {
        let outer = self.ws.lock().unwrap().outer_for_pty(id).unwrap_or_else(|| id.to_string());
        self.window_of_pane(&outer).is_some() || self.aux_terminal_index(&outer).is_some()
    }

    pub(crate) fn prepare_transfer_spawn(&mut self, request: &SpawnRequest) -> Result<SpawnPlan> {
        if self.tmux.is_some() { anyhow::bail!("이 실행 방식은 방 이사를 지원하지 않아요"); }
        let joined = match (&request.room, &request.origin_room) {
            (RoomTarget::New(title), Some(origin)) => {
                let collab = origin_rooms().lock().unwrap().get(origin).cloned();
                collab.and_then(|collab| origin_landing(self.transfer_rooms(), &collab, title).map(|room| (room.id, collab)))
            }
            _ => None,
        };
        let room = joined.as_ref().map_or_else(|| request.room.clone(), |(id, _)| RoomTarget::Existing(id.clone()));
        let collab_room = match (joined, &request.room) {
            (Some((_, collab)), _) => Some(collab),
            (None, RoomTarget::Existing(id)) => self.transfer_rooms().into_iter().find(|(room, _, _)| room.id == *id)
                .ok_or_else(|| anyhow::anyhow!("도착할 방이 바뀌었어요. 목록을 새로 읽어 주세요"))?.2,
            (None, RoomTarget::New(title)) => {
                if title.trim().is_empty() || title.chars().count() > 80 || title.chars().any(char::is_control) {
                    anyhow::bail!("새 방 이름을 짧게 적어 주세요");
                }
                Some(format!("room-{}", uuid::Uuid::new_v4().simple()))
            }
        };
        let pane = self.alloc_pane_id();
        let (events, receiver) = crossbeam_channel::unbounded();
        let pending = Arc::new(kasa_pty::PtySession::start_external(kasa_pty::PtyOptions { pane_id: pane.clone(), ..Default::default() },
            kasa_pty::ExternalIo { events: receiver, writer: Box::new(std::io::sink()), on_resize: Arc::new(move |_, _| { let _keep = &events; }) })?);
        let expected = Arc::downgrade(&pending);
        spawn_reservations().lock().unwrap().insert(pane.clone());
        self.insert_pty(pane.clone(), pending);
        let (cols, rows) = self.window_cells();
        let title = request.title.as_deref().map(str::trim)
            .filter(|title| !title.is_empty() && !title.chars().any(char::is_control))
            .map(|title| title.chars().take(80).collect());
        Ok(SpawnPlan { pane, expected, room, collab_room, cwd: request.cwd.clone(),
            character: request.character.clone(), origin_room: request.origin_room.clone(), title, cols, rows })
    }

    pub(crate) fn finish_transfer_spawn(&mut self, spawned: &Spawned, machine: &(String, String)) -> Result<SessionRow> {
        let plan = &spawned.plan;
        spawn_reservations().lock().unwrap().remove(&plan.pane);
        let Some(current) = self.pty.get(&plan.pane) else { anyhow::bail!("생성을 취소했어요"); };
        if !Weak::ptr_eq(&Arc::downgrade(current), &plan.expected) { anyhow::bail!("생성할 자리가 바뀌었어요"); }
        self.pty.remove(&plan.pane);
        let (session, sid) = spawned.outcome.lock().unwrap().take().ok_or_else(|| anyhow::anyhow!("이미 처리한 생성 요청이에요"))??;
        let (idx, anchor) = match &plan.room {
            RoomTarget::Existing(id) => {
                let (_, idx, _) = self.transfer_rooms().into_iter().find(|(room, _, _)| room.id == *id)
                    .ok_or_else(|| anyhow::anyhow!("도착할 방이 닫혔어요"))?;
                (idx, self.window_leaves(idx).first().cloned())
            }
            RoomTarget::New(title) => {
                self.windows.push(None);
                let idx = self.windows.len() - 1;
                self.window_name_override.insert(idx, title.trim().into());
                if let Some(room) = &plan.collab_room {
                    created_rooms().lock().unwrap().insert(room.clone());
                    if let Some(origin) = &plan.origin_room { origin_rooms().lock().unwrap().insert(origin.clone(), room.clone()); }
                }
                (idx, None)
            }
        };
        let layout = if idx == self.active_window { &mut self.pty_layout } else { &mut self.windows[idx] };
        if let Some(anchor) = anchor {
            if !layout.as_mut().is_some_and(|tree| tree.split_leaf(&anchor, kasa_pty::SplitDir::Vertical, plan.pane.clone())) {
                anyhow::bail!("도착할 방의 배치가 바뀌었어요");
            }
        } else {
            *layout = Some(kasa_pty::PtyLayout::single(&plan.pane));
        }
        self.insert_pty(plan.pane.clone(), session.clone());
        self.pump_pty_screens(session.screens.clone(), plan.pane.clone(), Arc::downgrade(&session));
        {
            let mut ws = self.ws.lock().unwrap();
            if let Some(room) = &plan.collab_room { ws.pane_room.insert(plan.pane.clone(), room.clone()); }
            if let Some(name) = &plan.character { ws.pane_character.insert(plan.pane.clone(), name.clone()); }
            if let Some(title) = &plan.title {
                // 핀을 같이 세워야 도착 CLI가 처음 쏘는 OSC 제목에 덮이지 않는다.
                let pane = ws.pane_mut(&plan.pane);
                pane.title = Some(title.clone());
                pane.title_pinned = true;
            }
        }
        if let Some(sid) = sid { self.pane_session_id.insert(plan.pane.clone(), sid); }
        self.pane_cwd_cache.insert(plan.pane.clone(), std::path::PathBuf::from(&plan.cwd));
        self.publish_pty_layout();
        self.chrome_dirty = true;
        self.session_touched = true;
        self.transfer_snapshot_gui(machine).sessions.into_iter().find(|row| row.identity.pane_id == plan.pane)
            .ok_or_else(|| anyhow::anyhow!("생성한 세션을 확인하지 못했어요"))
    }

    pub(crate) fn close_transfer_shell(&mut self, identity: &SessionIdentity) -> Result<()> {
        self.validate_transfer_identity(identity)?;
        let session = self.pty.get(&identity.pane_id).unwrap();
        anyhow::ensure!(session.input_revision() == 0 || !session.input_draft_present(), "입력 중인 셸은 정리하지 않아요");
        // 실행 직전 다시 검사한다. 선택 이후 시작한 빌드·서버·에이전트도 보호한다.
        if !idle_shell(session.shell_pid(), &kasa_pty::fresh_process_table()) {
            anyhow::bail!("작업이 있거나 상태를 확인할 수 없는 셸은 닫지 않아요");
        }
        let windows_before = self.windows.len();
        let room_before = self.window_of_pane(&identity.pane_id).and_then(|idx| self.transfer_rooms().into_iter().find(|(_, at, _)| *at == idx));
        let location = {
            let ws = self.ws.lock().unwrap();
            if ws.panes.get(&identity.pane_id).is_some_and(|pane| pane.tabs.len() > 1) {
                anyhow::bail!("다른 탭이 있는 기본 셸은 함께 닫지 않아요");
            }
            ws.outer_for_pty(&identity.pane_id).and_then(|outer| ws.panes.get(&outer)
                .and_then(|p| p.tabs.iter().position(|t| t.pid.as_deref() == Some(&identity.pane_id)))
                .map(|index| (outer, index)))
        };
        if let Some((outer, index)) = location.filter(|(outer, _)| outer != &identity.pane_id) {
            self.close_tab(&outer, index);
        } else {
            self.remove_pane(&identity.pane_id);
        }
        if let Some((_, idx, Some(room))) = room_before {
            if self.window_leaves(idx).is_empty() && created_rooms().lock().unwrap().remove(&room) {
                // 배경 방은 remove_pane_stashed가 이미 방까지 걷는다.
                if self.windows.len() == windows_before && idx < self.windows.len() && self.windows.len() > 1 {
                    self.close_window(idx)?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn cancel_transfer_spawn(&mut self, plan: &SpawnPlan) {
        spawn_reservations().lock().unwrap().remove(&plan.pane);
        if self.pty.get(&plan.pane).is_some_and(|current| Weak::ptr_eq(&Arc::downgrade(current), &plan.expected)) {
            self.pty.remove(&plan.pane);
        }
    }

    pub(crate) fn reclaim_unreceived_spawn(&self, identity: SessionIdentity) {
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            // 셸 초기화 자식이 끝나길 잠깐 기다리되, 새 작업을 시작했다면 강제 종료하지 않는다.
            let deadline = Instant::now() + std::time::Duration::from_secs(5);
            loop {
                let session = kasa_pty::lookup_session(&identity.pane_id);
                if session.as_ref().is_none_or(|session| token_for(&identity.pane_id, session) != identity.token) { return; }
                if idle_shell(session.and_then(|s| s.shell_pid()), &kasa_pty::fresh_process_table()) || Instant::now() >= deadline { break; }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            let _ = proxy.send_event(UserEvent::TransferReclaimSpawn(identity));
        });
    }
}

pub(crate) fn reply<T>(sender: &Reply<T>, value: Result<T>) { let _ = sender.send(value.map_err(|e| e.to_string())); }

pub(crate) fn deliver_spawn(sender: &Reply<SessionRow>, result: Result<SessionRow>) -> Option<SessionIdentity> {
    match sender.send(result.map_err(|error| error.to_string())) {
        Err(std::sync::mpsc::SendError(Ok(row))) => Some(row.identity),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_transfer_identity_names_the_same_app_instance_as_the_board_address() {
        assert_eq!(instance(), kasa_collab::board_service::instance_id());
    }

    #[test]
    fn a_later_session_from_the_same_room_lands_beside_the_first() {
        let room = |id: &str, title: &str, collab: Option<&str>| {
            (RoomInfo { id: id.into(), title: title.into() }, 0, collab.map(str::to_string))
        };
        let rooms = || vec![room("room:a", "작업", Some("room-x")), room("room:b", "작업", Some("room-y")), room("room:c", "작업", None)];
        assert_eq!(origin_landing(rooms(), "room-y", "작업").map(|room| room.id).as_deref(), Some("room:b"));
        assert_eq!(origin_landing(rooms(), "room-y", " 작업 ").map(|room| room.id).as_deref(), Some("room:b"));
        assert!(origin_landing(rooms(), "room-y", "다른 이름").is_none(), "이름을 바꾼 방에는 붙이지 않는다");
        assert!(origin_landing(rooms(), "room-z", "작업").is_none(), "닫힌 방");
    }

    #[test]
    fn busy_or_unknown_shells_are_never_cleanup_targets() {
        let shell = vec![(100, 1, "zsh".into())];
        assert!(idle_shell(Some(100), &shell));
        assert!(!idle_shell(None, &shell));
        assert!(!idle_shell(Some(100), &[]));
        for child in ["sleep", "cargo", "node", "codex", "claude"] {
            let mut table = shell.clone();
            table.push((101, 100, child.into()));
            assert!(!idle_shell(Some(100), &table), "{child}");
            assert!(!idle_shell(Some(100), &[(100, 1, child.into())]), "exec {child}");
        }
    }

    #[test]
    fn disconnected_spawn_receiver_returns_only_the_created_identity_for_cleanup() {
        let (sender, receiver) = std::sync::mpsc::channel();
        drop(receiver);
        let identity = SessionIdentity { pane_id: "%42".into(), token: "created-only".into(), ..Default::default() };
        assert_eq!(deliver_spawn(&sender, Ok(SessionRow { identity: identity.clone(), ..Default::default() })), Some(identity));
        assert!(deliver_spawn(&sender, Err(anyhow::anyhow!("spawn failed"))).is_none());
        let (sender, receiver) = std::sync::mpsc::channel();
        assert!(deliver_spawn(&sender, Ok(SessionRow::default())).is_none());
        assert!(receiver.recv().unwrap().is_ok());
    }
}
