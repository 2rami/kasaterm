//! 칸 안 claude 의 사건에 앱이 답하는 자리 — `POST /claude-mod/hook`(docs/claude-mod-bridge.md 「사건에 답하기」).
//!
//! 연결 mod 가 세션 시작·프롬프트·도구 호출을 엔진 형식 그대로 넘기면, 앱이 막을 까닭이나 덧붙일 말을 준다. 사건마다 셸·파이썬
//! 훅을 띄우던 것을 대신한다. 못 답하면 빈 답이고, 빈 답은 「그대로 진행」이다 — 앱의 사정으로 claude 를 멈추지 않는다.

use super::*;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use axum::http::StatusCode;
use kasa_socket::backend::PaneActivity;
use kasa_socket::claims::{self, Pane};
use kasa_socket::guidance::Lang;
use kasa_students::messages::mode_slug;
use serde_json::{Value, json};

/// 제목 짓기가 띄우는 claude 의 작업 폴더. 대화 전문을 프롬프트로 받아 남의 사건처럼 보인다.
const TITLE_GEN: &str = "kasaterm-title-gen";
const IMAGES: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "tiff", "tif"];

async fn handler(backend: Arc<dyn Backend>, req: axum::extract::Request) -> axum::response::Response {
    if is_remote_peer(&req) {
        return (StatusCode::FORBIDDEN, "claude-mod routes are loopback only").into_response();
    }
    let Ok(body) = axum::body::to_bytes(req.into_body(), 8 * 1024 * 1024).await else {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    };
    let Ok(call) = serde_json::from_slice::<Value>(&body) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    // git·보드·파일을 기다릴 수 있다.
    let answer = tokio::task::spawn_blocking(move || {
        let pid = call["pid"].as_u64().unwrap_or(0) as u32;
        answer(&*backend, word(&call, "surface"), pid, &call["input"], Lang::from_settings())
    });
    Json(answer.await.unwrap_or_else(|_| json!({}))).into_response()
}

pub(super) fn routes(backend: &Arc<dyn Backend>) -> axum::Router {
    let backend = backend.clone();
    axum::Router::new().route("/claude-mod/hook", post(move |req: axum::extract::Request| handler(backend.clone(), req)))
}

pub(super) fn word<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or_default()
}

fn answer(backend: &dyn Backend, surface: &str, pid: u32, input: &Value, lang: Lang) -> Value {
    if !surface.starts_with('%') || [word(input, "transcript_path"), word(input, "cwd")].iter().any(|path| path.contains(TITLE_GEN)) {
        return json!({});
    }
    let event = word(input, "hook_event_name");
    if event == "PreToolUse" {
        return refusal(backend, surface, input, lang).map_or_else(|| json!({}), |reason| json!({ "deny": reason }));
    }
    // 칸의 claude 가 Bash 로 돌린 `claude -p` 도 칸 env 를 물려받는다. 그 사건으로 칸의 대화·턴을 바꾸지 않는다.
    // 거울의 claude 는 원본 기기의 앱에 말한다. 거울 번호로 온 사건은 그 번호를 옛날에 쓰던 하네스의 것이다.
    if nested(surface, pid) || kasa_remote::remote::is_remote_pane(surface) {
        return json!({});
    }
    let turn = |phase: &str| drop(backend.turn(surface, phase, word(input, "permission_mode")));
    match event {
        "SessionStart" => {
            bind(backend, surface, input);
            // 앱이 다시 켜진 뒤의 인사다. 대화는 이어지던 그대로라 턴을 비우거나 말을 또 싣지 않는다.
            if word(input, "source") == "reattach" {
                return json!({});
            }
            turn(if word(input, "source") == "compact" { "compact_end" } else { "reset" });
            let context: Vec<String> = lost_persona(pid, input).into_iter().chain(kasa_socket::memo::session_brief(lang)).collect();
            json!({ "additionalContext": context })
        }
        "UserPromptSubmit" => {
            if closing(surface) {
                return json!({ "preventContinuation": true, "stopReason": closed_text(lang) });
            }
            turn("start");
            let prompt = word(input, "prompt");
            kasa_socket::ultracode::note_prompt(word(input, "session_id"), prompt, Path::new(word(input, "transcript_path")), pid);
            let mut answer = json!({ "additionalContext": senders(backend, prompt, lang).into_iter().collect::<Vec<_>>() });
            if let Some(title) = backend.take_session_title(surface) {
                answer["sessionTitle"] = title.into();
            }
            answer
        }
        "PostToolUse" => match word(input, "tool_name") {
            "ListAgents" => json!({ "additionalContext": roster_note(&rows(backend), surface, lang).into_iter().collect::<Vec<_>>() }),
            "SendUserFile" => {
                keep_sent_images(surface, input);
                json!({})
            }
            _ => json!({}),
        },
        "PreCompact" => {
            turn("compact_start");
            json!({})
        }
        "Stop" => {
            turn("end");
            json!({})
        }
        "Notification" => {
            // auth_success·agent_completed 처럼 사람을 기다리지 않는 알림은 건너뛴다.
            let kind = match word(input, "notification_type") {
                "permission_prompt" => "permission",
                "elicitation_dialog" | "elicitation_url_dialog" | "agent_needs_input" => "question",
                "idle_prompt" => "idle",
                _ => return json!({}),
            };
            let _ = backend.attention_kind(surface, kind, word(input, "message").trim());
            json!({})
        }
        _ => json!({}),
    }
}

fn nested(surface: &str, pid: u32) -> bool {
    static KNOWN: Mutex<Option<HashMap<(String, u32), bool>>> = Mutex::new(None);
    let key = (surface.to_string(), pid);
    if let Some(hit) = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().get(&key) {
        return *hit;
    }
    let Some(shell) = kasa_pty::lookup_session(surface).and_then(|session| session.shell_pid()).filter(|_| pid > 1) else {
        return false;
    };
    let hit = kasa_pty::agent_nested_in_pane(&kasa_pty::fresh_process_table(), shell, pid);
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert(key, hit);
    hit
}

fn bind(backend: &dyn Backend, surface: &str, input: &Value) {
    let path = word(input, "transcript_path");
    if path.is_empty() {
        return;
    }
    match backend.bind_transcript(surface, path) {
        Ok(()) => {
            let session = Path::new(path).file_stem().unwrap_or_default().to_string_lossy();
            let alive = |pane: &str| kasa_pty::lookup_session(pane).is_some();
            if let Err(error) = kasa_socket::roster::record(surface, &session, word(input, "cwd"), alive) {
                eprintln!("[claude-mod] 칸 명부를 못 적음: {error:#}");
            }
        }
        Err(error) => eprintln!("[claude-mod] {surface} 의 대화를 잇지 못함: {error:#}"),
    }
}

/// 백그라운드로 갈라진 claude 는 데몬이 인자를 다시 지으며 `--append-system-prompt` 를 잃는다. 물려받은 대화의 캐릭터로 되살린다.
/// 인자가 남아 있으면(보통의 칸) 두 번 싣지 않는다.
fn lost_persona(pid: u32, input: &Value) -> Option<String> {
    if cfg!(windows) || pid <= 1 {
        return None;
    }
    let mut parent_session = None;
    let mut at = pid;
    for _ in 0..4 {
        let ps = |column: &str| {
            let out = kasa_socket::process::no_window_command("ps").args(["-ww", "-o", column, "-p", &at.to_string()]).output().ok()?;
            Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
        };
        let command = ps("command=")?;
        if command.contains("--append-system-prompt") {
            return None;
        }
        if let Some(resumed) = command.split(" --resume ").nth(1).and_then(|rest| rest.split_whitespace().next()) {
            parent_session = Path::new(resumed).file_stem().map(|stem| stem.to_string_lossy().into_owned());
        }
        at = ps("ppid=")?.parse().ok().filter(|parent| *parent > 1).unwrap_or(0);
        if at == 0 {
            break;
        }
    }
    let own = Path::new(word(input, "transcript_path")).file_stem()?.to_string_lossy().into_owned();
    panes::persona_note(&own).or_else(|| panes::persona_note(&parent_session?))
}

fn closing(surface: &str) -> bool {
    kasa_socket::closing_marker(surface).is_some_and(|marker| marker.is_file())
}

fn closed_text(lang: Lang) -> &'static str {
    match lang {
        Lang::Ko => "이 칸은 닫혔어요. 되살리기 전에는 새 작업을 시작하지 마세요.",
        Lang::En => "This pane has been closed. Do not start new work until it is restored.",
    }
}

/// 이 도구 호출을 막을 까닭.
fn refusal(backend: &dyn Backend, surface: &str, input: &Value, lang: Lang) -> Option<String> {
    if closing(surface) {
        return Some(closed_text(lang).to_string());
    }
    let tool = &input["tool_input"];
    match word(input, "tool_name") {
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => {
            let file = [word(tool, "file_path"), word(tool, "notebook_path")].into_iter().find(|path| !path.is_empty())?;
            claims::take(&Path::new(word(input, "cwd")).join(file), word(input, "session_id"), surface, &live_panes(), lang)
        }
        "Bash" if cfg!(target_os = "macos") => kasa_socket::pkill::offending(word(tool, "command")).map(|hit| kasa_socket::pkill::reason(&hit, lang)),
        "SendMessage" => unseen(&rows(backend), word(tool, "to"), lang),
        _ => None,
    }
}

/// 이 기기의 살아 있는 칸 — 세션 id 로. 앱이 막 다시 켜져 보드가 대화를 아직 모르는 칸은 연결 mod 의 인사로 채운다.
pub(super) fn live_panes() -> HashMap<String, Pane> {
    local_board()
        .iter()
        .filter_map(|pane| {
            let surface = word(&pane["address"], "surface_id");
            let session = Some(word(&pane["address"], "session_id").to_string()).filter(|session| !session.is_empty())
                .or_else(|| kasa_students::claude_mod::live(surface).map(|state| state.session))?;
            Some((session, Pane { surface: surface.into(), character: word(pane, "character").into(), title: word(pane, "title").into() }))
        })
        .collect()
}

pub(super) fn local_board() -> Vec<Value> {
    let board = kasa_collab::board_service::snapshot(&json!({ "scope": "local" })).unwrap_or_default();
    board["panes"].as_array().cloned().unwrap_or_default()
}

fn rows(backend: &dyn Backend) -> Vec<PaneActivity> {
    backend.collab_board().unwrap_or_default()
}

/// 닫힌 칸으로 보내는 말. 하네스의 세션 목록에는 닫힘이 안 보여, 멀쩡한 줄 알고 시킨 일이 사용자 눈 밖에서 돈다.
fn unseen(rows: &[PaneActivity], to: &str, lang: Lang) -> Option<String> {
    // 이름이 겹칠 때 목록이 붙이는 ` [ref]` 꼬리만 뗀다. 캐릭터 이름으로는 찾지 않는다 — 여러 방에 같은 캐릭터가 있을 수 있다.
    let to = to.trim();
    let name = to.strip_suffix(']').and_then(|head| head.rsplit_once(" [")).map_or(to, |(name, _)| name.trim());
    let row = rows.iter().find(|row| !name.is_empty() && (row.surface_id == name || [&row.agent_name, &row.peer_name].iter().any(|n| n.as_deref() == Some(name))))?;
    if !row.detached {
        return None;
    }
    let (who, pane) = (row.character.as_deref().unwrap_or(name), &row.surface_id);
    Some(match lang {
        Lang::Ko => format!(
            "{who}({pane})의 칸은 화면에 없어요. 사용자가 닫았거나 숨긴 자리라, 거기 시킨 일은 사용자가 못 보는 곳에서 돌아요. 이어받을 일이면 \
             새 칸을 만드세요(`kasaterm-cli split`). 그 대화를 꼭 이어야 하면 사용자에게 되살려 달라고 한 뒤 보내세요."
        ),
        Lang::En => format!(
            "The pane of {who} ({pane}) is not on the screen. The user closed or hid it, so work sent there would run out of the user's sight. To carry \
             the work on, open a new pane (`kasaterm-cli split`). If that conversation must continue, ask the user to restore it before you send."
        ),
    })
}

/// 같은 캐릭터가 두 칸에 있으면 캐릭터 이름만으로는 못 가른다. 그때만 세션 이름을 덧붙인다.
fn named(rows: &[PaneActivity], peer: &str) -> Option<String> {
    let character = rows.iter().find(|row| row.peer_name.as_deref() == Some(peer))?.character.as_deref().filter(|name| !name.is_empty() && *name != peer)?;
    let twins = rows.iter().filter(|row| row.character.as_deref() == Some(character)).count() > 1;
    Some(if twins { format!("{character}({peer})") } else { character.to_string() })
}

/// 도착한 cross-session 메시지의 `from-name` 은 세션 이름이라 화면의 캐릭터 이름과 다르다. 그런 메시지가 온 턴에만 보낸 이를 풀어 준다 —
/// 프롬프트마다 보드를 실으면 문맥이 부푼다.
fn senders(backend: &dyn Backend, prompt: &str, lang: Lang) -> Option<String> {
    let mut peers: Vec<&str> = Vec::new();
    for tag in prompt.split("<cross-session-message").skip(1) {
        let head = tag.split('>').next().unwrap_or_default();
        if let Some(name) = head.split("from-name=\"").nth(1).and_then(|rest| rest.split('"').next()).filter(|name| !name.is_empty()) {
            if !peers.contains(&name) {
                peers.push(name);
            }
        }
    }
    if peers.is_empty() {
        return None;
    }
    let rows = rows(backend);
    let lines: Vec<String> = peers.iter().filter_map(|peer| Some(format!("- `{peer}` = {}", named(&rows, peer)?))).collect();
    (!lines.is_empty()).then(|| {
        let head = match lang {
            Lang::Ko => "방금 온 메시지의 `from-name` 은 캐릭터가 아니라 세션 이름이에요. 보낸 이는 아래와 같으니, 답하거나 언급할 때는 캐릭터 이름을 쓰세요.",
            Lang::En => "The `from-name` of the message that just arrived is a session name, not a character. These are the senders; use the character name when you reply or mention them.",
        };
        format!("{head}\n{}", lines.join("\n"))
    })
}

/// 세션 목록을 본 직후에 붙이는 이름 표.
fn roster_note(rows: &[PaneActivity], surface: &str, lang: Lang) -> Option<String> {
    let mine = rows.iter().find(|row| row.surface_id == surface).map(|row| row.window_idx);
    let pairs: Vec<String> = rows
        .iter()
        .filter(|row| !row.detached)
        .filter_map(|row| {
            let peer = row.peer_name.as_deref()?;
            let who = named(rows, peer)?;
            let (room, same) = (row.room_number.unwrap_or(row.window_idx + 1), mine == Some(row.window_idx));
            Some(match lang {
                Lang::Ko => format!("- {peer} = {who} · 방 {room}{}", if same { "(같은 방)" } else { "" }),
                Lang::En => format!("- {peer} = {who} · room {room}{}", if same { " (same room)" } else { "" }),
            })
        })
        .collect();
    (!pairs.is_empty()).then(|| {
        let head = match lang {
            Lang::Ko => "위 목록의 이름은 세션 이름이에요. 이 기기에서 캐릭터가 확인된 것은 아래와 같아요. 부를 때는 캐릭터 이름을 쓰고, 말을 보낼 때는 `kasaterm-cli board --all` 의 최신 address 로 `kasaterm-cli tell` 을 쓰세요.",
            Lang::En => "The names above are session names. These are the ones whose character is known on this machine. Use the character name when you refer to them, and send messages with `kasaterm-cli tell` and the latest address from `kasaterm-cli board --all`.",
        };
        format!("{head}\n{}", pairs.join("\n"))
    })
}

/// 대화 기록에는 보낸 파일의 경로가 안 남아, 대화 보기의 그림은 이 기록으로만 뜬다(`/sent-images`).
fn keep_sent_images(surface: &str, input: &Value) {
    use std::io::Write as _;
    let cwd = Path::new(word(input, "cwd"));
    let files = match &input["tool_input"]["files"] {
        Value::Array(files) => files.iter().filter_map(Value::as_str).collect(),
        Value::String(file) => vec![file.as_str()],
        _ => Vec::new(),
    };
    let ts = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs_f64();
    let lines: String = files
        .iter()
        .map(|file| cwd.join(file))
        .filter(|path| path.extension().is_some_and(|e| IMAGES.contains(&e.to_string_lossy().to_lowercase().as_str())) && path.is_file())
        .map(|path| format!("{}\n", json!({ "pane": surface, "path": path, "ts": ts })))
        .collect();
    if lines.is_empty() {
        return;
    }
    let dir = kasa_socket::collab_root().join(mode_slug(cwd));
    let kept = std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::File::options().create(true).append(true).open(dir.join("sent-images.jsonl")))
        .and_then(|mut file| file.write_all(lines.as_bytes()));
    if let Err(error) = kept {
        eprintln!("[claude-mod] 보낸 그림을 못 적음: {error}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Host {
        rows: Vec<PaneActivity>,
        calls: Mutex<Vec<String>>,
    }

    impl Backend for Host {
        fn list_workspaces(&self) -> anyhow::Result<Vec<kasa_socket::backend::WorkspaceInfo>> {
            Ok(Vec::new())
        }
        fn current_workspace(&self) -> anyhow::Result<Option<kasa_socket::backend::WorkspaceInfo>> {
            Ok(None)
        }
        fn list_surfaces(&self) -> anyhow::Result<Vec<kasa_socket::backend::SurfaceInfo>> {
            Ok(Vec::new())
        }
        fn focus_surface(&self, _: &str) -> anyhow::Result<()> {
            anyhow::bail!("unused")
        }
        fn split_surface(&self, _: kasa_socket::backend::SplitDirection, _: bool, _: Option<&str>) -> anyhow::Result<kasa_socket::backend::SurfaceInfo> {
            anyhow::bail!("unused")
        }
        fn send_text(&self, _: Option<&str>, _: &str) -> anyhow::Result<()> {
            anyhow::bail!("unused")
        }
        fn send_key(&self, _: Option<&str>, _: &str) -> anyhow::Result<()> {
            anyhow::bail!("unused")
        }
        fn collab_board(&self) -> anyhow::Result<Vec<PaneActivity>> {
            Ok(self.rows.clone())
        }
        fn turn(&self, surface: &str, phase: &str, mode: &str) -> anyhow::Result<()> {
            self.calls.lock().unwrap().push(format!("turn {surface} {phase} {mode}"));
            Ok(())
        }
        fn attention_kind(&self, surface: &str, kind: &str, reason: &str) -> anyhow::Result<()> {
            self.calls.lock().unwrap().push(format!("attention {surface} {kind} {reason}"));
            Ok(())
        }
        fn take_session_title(&self, _surface: &str) -> Option<String> {
            Some("지금 일".into())
        }
    }

    fn row(surface: &str, peer: &str, character: &str, room: usize, detached: bool) -> PaneActivity {
        PaneActivity { surface_id: surface.into(), peer_name: Some(peer.into()), character: Some(character.into()), window_idx: room, detached, ..Default::default() }
    }

    fn host() -> Host {
        Host { rows: vec![row("%1", "theme", "시오", 0, false), row("%2", "mobile", "키리", 1, false), row("%3", "old", "아메", 0, true)], ..Default::default() }
    }

    fn ask(host: &Host, input: Value) -> Value {
        answer(host, "%1", 0, &input, Lang::Ko)
    }

    #[test]
    fn turn_boundaries_and_waits_reach_the_app() {
        let host = host();
        let started = ask(&host, json!({"hook_event_name": "UserPromptSubmit", "prompt": "안녕", "permission_mode": "plan"}));
        assert_eq!(started, json!({"additionalContext": [], "sessionTitle": "지금 일"}));
        ask(&host, json!({"hook_event_name": "PreCompact"}));
        ask(&host, json!({"hook_event_name": "SessionStart", "source": "compact"}));
        assert_eq!(ask(&host, json!({"hook_event_name": "SessionStart", "source": "reattach"})), json!({}), "이어진 대화에는 아무것도 하지 않는다");
        ask(&host, json!({"hook_event_name": "Stop"}));
        ask(&host, json!({"hook_event_name": "Notification", "notification_type": "idle_prompt", "message": " 기다려요 "}));
        ask(&host, json!({"hook_event_name": "Notification", "notification_type": "auth_success"}));
        assert_eq!(
            *host.calls.lock().unwrap(),
            ["turn %1 start plan", "turn %1 compact_start ", "turn %1 compact_end ", "turn %1 end ", "attention %1 idle 기다려요"]
        );
    }

    #[test]
    fn a_title_writer_or_an_unknown_event_changes_nothing() {
        let host = host();
        assert_eq!(ask(&host, json!({"hook_event_name": "UserPromptSubmit", "cwd": "/tmp/kasaterm-title-gen", "prompt": "x"})), json!({}));
        assert_eq!(ask(&host, json!({"hook_event_name": "Elsewhere"})), json!({}));
        assert_eq!(answer(&host, "", 0, &json!({"hook_event_name": "Stop"}), Lang::Ko), json!({}));
        assert!(host.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn only_a_message_from_another_session_names_its_sender() {
        let prompt = r#"<cross-session-message from="uds:1" from-name="mobile">안녕</cross-session-message>"#;
        for (lang, head) in [(Lang::Ko, "세션 이름"), (Lang::En, "session name")] {
            let note = senders(&host(), prompt, lang).unwrap();
            assert!(note.contains(head) && note.ends_with("- `mobile` = 키리"), "{note}");
        }
        assert_eq!(senders(&host(), "mobile 이 뭐래?", Lang::Ko), None);
        assert_eq!(senders(&host(), &prompt.replace("mobile", "stranger"), Lang::Ko), None);
    }

    #[test]
    fn the_session_list_gets_characters_and_rooms() {
        let mut host = host();
        host.rows.push(row("%4", "docs", "키리", 0, false));
        let answer = ask(&host, json!({"hook_event_name": "PostToolUse", "tool_name": "ListAgents"}));
        let note = answer["additionalContext"][0].as_str().unwrap();
        assert!(note.contains("- theme = 시오 · 방 1(같은 방)") && note.contains("- mobile = 키리(mobile) · 방 2\n") && !note.contains("old"), "{note}");
    }

    #[test]
    fn a_message_to_a_closed_pane_is_refused() {
        let send = |to: &str| ask(&host(), json!({"hook_event_name": "PreToolUse", "tool_name": "SendMessage", "tool_input": {"to": to}}));
        for to in ["old", "old [3f]", "%3"] {
            assert!(send(to)["deny"].as_str().unwrap().contains("아메(%3)"), "{to}");
        }
        for to in ["mobile", "아메", "main", ""] {
            assert_eq!(send(to), json!({}), "{to}");
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_remote_pkill_with_a_late_option_is_refused() {
        let run = |command: &str| ask(&host(), json!({"hook_event_name": "PreToolUse", "tool_name": "Bash", "tool_input": {"command": command}}));
        assert!(run("ssh mini 'pkill -f x -n'")["deny"].as_str().unwrap().contains("pkill -f -n x"));
        assert_eq!(run("ssh mini 'pkill -n -f x'"), json!({}));
    }
}
