//! 쥐는 프로세스가 죽은 칸을 같은 자리에 다시 세운다. 그 프로세스가 PTY master 를 쥐고 있었으므로 셸과 그 안의
//! 프로그램도 함께 끝났다. 칸을 걷으면 사람은 이유도 모른 채 칸을 잃고, 모든 칸이 붙은 칸이면 마지막 칸과 함께 앱
//! 창까지 꺼진다. 그래서 재시작 복원과 같은 길(cwd·에이전트 `--resume`·OSC 7577 명령)로 같은 칸 번호에 새 셸을 띄운다.

use super::restore::saved_agent;
use super::*;

impl App {
    /// `reap_dead_panes` 가 칸을 걷기 전에 부른다. 그 칸을 쥔 프로세스가 죽은 것이면 다시 세우고 true, 셸이
    /// 스스로 끝났으면 false 다.
    pub(crate) fn revive_lost_held(&mut self, id: &str) -> bool {
        let Some(old) = self.pty.get(id).cloned() else { return false };
        if !crate::pty_holder::holder_lost(id, &old) {
            return false;
        }
        let rec = self.lost_held_record(id, &old);
        let restores_agent = saved_agent(&rec).is_some()
            || (rec.get("character").is_some_and(|c| c.is_string()) && rec.get("session_id").is_some_and(|s| s.is_string()));
        // 앱 쪽 사본은 쥐는 쪽과 같은 바이트를 받아 화면을 그대로 들고 있다. 에이전트 TUI 는 새로 그리므로 싣지 않는다.
        let scrollback = if restores_agent { Vec::new() } else { old.scrollback_text(crate::SCROLLBACK_SAVE_MAX) };
        let (cols, rows) = old.size();
        let cwd = rec.get("cwd").and_then(|v| v.as_str()).map(str::to_string);
        let room = self.ws.lock().unwrap().pane_room.get(id).cloned();
        self.pty.remove(id);
        let mut env = crate::proxy_env(id);
        if let Some(ref r) = room {
            env.push(("KASATERM_ROOM".to_string(), r.clone()));
        }
        // 같은 학생이 다시 앉는다. 재시작 복원처럼 대화에도 묶어 두어야 `--resume` 한 쪽이 그 학생으로 돌아온다.
        if let Some(name) = rec.get("character").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
            self.pending_character = Some(name.to_string());
            if let Some(sid) = rec.get("session_id").and_then(|v| v.as_str()) {
                let _ = kasa_characters::character::bind_session_character(sid, name);
            }
        }
        env.extend(self.assign_character_env(id, cwd.as_deref(), room.as_deref()));
        // 띄우기가 실패해도 남기지 않는다 — 남으면 다음에 뜨는 엉뚱한 칸이 그 학생을 물고 간다.
        self.pending_character = None;
        let session = match crate::pty_holder::start_local(kasa_pty::PtyOptions {
            shell: crate::spawn_env::resolve_restored_shell(rec.get("shell").and_then(|v| v.as_str())),
            cwd,
            cols,
            rows,
            env,
            pane_id: id.to_string(),
            initial_scrollback: scrollback,
        }) {
            Ok(session) => session,
            Err(e) => {
                eprintln!("[pty-holder] {id} 를 다시 세우지 못했다: {e:#}");
                self.set_toast(format!("{} 칸을 쥐던 프로세스가 끝났고 다시 띄우지 못했어요({e})", label(&rec, id)));
                return false;
            }
        };
        self.pump_pty_screens(session.screens.clone(), id.to_string(), std::sync::Arc::downgrade(&session));
        self.insert_pty(id.to_string(), session.clone());
        // 옛 세션의 EOF 가 같은 번호로 남았으면 새 칸을 걷는다 — 같은 번호로 다시 띄우는 자리마다 지운다.
        self.dead_panes.lock().unwrap().retain(|x| x != id);
        let held = crate::pty_holder::saved_id(id, &session).is_some();
        let launched = self.relaunch_saved(
            id,
            session,
            &rec,
            restores_agent,
            saved_agent(&rec),
            rec.get("session_id").and_then(|v| v.as_str()),
            rec.get("character").and_then(|v| v.as_str()),
            None,
        );
        eprintln!(
            "[pty-holder] {id} 를 쥐던 프로세스가 끝나 같은 자리에 다시 세웠다(agent={restores_agent} held={held} launched={launched})"
        );
        let what = if restores_agent { "대화를 이어서" } else { "셸을" };
        self.set_toast(format!("{} 칸을 쥐던 프로세스가 끝나 {what} 같은 자리에 다시 띄웠어요", label(&rec, id)));
        self.publish_pty_layout();
        if let Some(w) = self.window.as_ref() {
            w.request_redraw();
        }
        true
    }

    /// 다시 세울 재료. 셸·프로그램이 이미 끝나 다시 잴 수 없는 것은 마지막 세션 저장의 기록에서, 앱이 메모리에
    /// 들고 있는 것(폴더·대화 번호·모델·학생·권한 모드)은 지금 값으로 채운다.
    fn lost_held_record(&self, id: &str, old: &std::sync::Arc<kasa_pty::PtySession>) -> serde_json::Value {
        let mut rec = match crate::pty_holder::take_lost(id) {
            Some(serde_json::Value::Object(map)) => map,
            _ => serde_json::Map::new(),
        };
        let mut put = |k: &str, v: Option<serde_json::Value>| {
            if let Some(v) = v {
                rec.insert(k.into(), v);
            }
        };
        put("cwd", self.pane_cwd_cache.get(id).map(|p| serde_json::json!(p.to_string_lossy())));
        put("shell", old.shell_program().map(|s| serde_json::json!(s)));
        put("session_id", self.pane_claude_sid.get(id).map(|s| serde_json::json!(s)));
        let cfg = self.agent_cfg_snapshot().get(id).cloned();
        put("model", cfg.as_ref().filter(|(m, _)| !m.is_empty()).map(|(m, _)| serde_json::json!(m)));
        put("effort", cfg.as_ref().filter(|(_, e)| !e.is_empty()).map(|(_, e)| serde_json::json!(e)));
        let (character, bypass) = {
            let ws = self.ws.lock().unwrap();
            (ws.pane_character.get(id).cloned(), self.pane_bypass_on(&ws, id))
        };
        put("character", character.map(|c| serde_json::json!(c)));
        if bypass {
            put("bypass", Some(serde_json::json!(true)));
        }
        // 주인이 막 끝난 7577 기록은 유예(2초) 동안 아직 산 것으로 친다 — 마지막 저장 뒤에 온 보고도 여기서 잡힌다.
        put(crate::program_resume::SAVE_KEY, crate::program_resume::saved(old));
        serde_json::Value::Object(rec)
    }
}

fn label(rec: &serde_json::Value, id: &str) -> String {
    rec.get("character").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or(id).to_string()
}
