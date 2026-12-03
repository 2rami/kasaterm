//! Method dispatcher. One function per `method:` string, mapping
//! protocol requests to `Backend` calls and folding the result back
//! into a `Response`.
//!
//! Methods covered as of the Phase B foundation:
//!
//! - `system.ping`               — liveness probe, no backend touch
//! - `system.identify`           — returns workspace/surface IDs (used by
//!                                 cmux's auto-detect)
//! - `system.capabilities`       — reports which methods this host implements
//! - `workspace.list`            — backend `list_workspaces`
//! - `workspace.current`         — backend `current_workspace`
//! - `surface.list`              — backend `list_surfaces`
//! - `surface.focus`             — backend `focus_surface`
//! - `surface.split`             — backend `split_surface`
//! - `surface.send_text`         — backend `send_text`
//! - `surface.send_key`          — backend `send_key`
//!
//! Methods cmux exposes that we don't implement yet (notifications,
//! sidebar metadata) fall through to METHOD_NOT_FOUND. They're listed
//! in `system.capabilities` only when the host opts in.

use crate::backend::{Backend, SeamAxis, SplitDirection};
use crate::protocol::{codes, ErrorObj, Request, Response};
use serde_json::{json, Value};

/// Top-level dispatch. Looks at `req.method` and routes. Returns a
/// fully-formed `Response` ready to be serialized and written to the
/// socket.
pub fn dispatch(backend: &dyn Backend, req: Request) -> Response {
    let id = req.id.clone();
    if crate::app_control::needs_ready(&req.method) {
        if let Err(error) = backend.prepare_action() { return backend_err(id, error); }
    }
    match req.method.as_str() {
        "system.ping" => Response::success(id, json!({"pong": true})),
        "system.identify" => system_identify(backend, id),
        "system.capabilities" => system_capabilities(id),
        "workspace.list" => match backend.list_workspaces() {
            Ok(ws) => Response::success(id, json!({"workspaces": ws})),
            Err(e) => backend_err(id, e),
        },
        "workspace.current" => match backend.current_workspace() {
            Ok(Some(ws)) => Response::success(id, json!({"workspace": ws})),
            Ok(None) => Response::success(id, json!({"workspace": Value::Null})),
            Err(e) => backend_err(id, e),
        },
        "surface.list" => match backend.list_surfaces() {
            Ok(s) => Response::success(id, json!({"surfaces": s})),
            Err(e) => backend_err(id, e),
        },
        "surface.focus" => surface_focus(backend, id, &req.params),
        "surface.split" => surface_split(backend, id, &req.params),
        "surface.remote" => surface_remote(backend, id, &req.params),
        "surface.migrate" => surface_migrate(backend, id, &req.params),
        "machine.unfold" => machine_unfold(backend, id, &req.params),
        "machine.home" => machine_home(backend, id),
        "machine.list" => machine_list(backend, id, &req.params),
        "surface.split_fleet" => surface_split_fleet(backend, id, &req.params),
        "surface.capture" => surface_capture(backend, id, &req.params),
        // 되살리기 목록. `pane` 을 주면 그것만 끄고 남은 목록을 돌려준다 — 조회와 종료를
        // 한 왕복에 두는 것은 인덱스가 아니라 pane id 로 지목하기 때문이다(목록이 그
        // 사이 바뀌어도 엉뚱한 학생을 죽이지 않는다).
        "surface.closed" => {
            let want = req.params.get("pane").and_then(|v| v.as_str());
            match backend.closed_panes(want) {
                Ok(v) => Response::success(id, v),
                Err(e) => backend_err(id, e),
            }
        }
        "surface.send_text" => surface_send_text(backend, id, &req.params),
        "surface.launch" => surface_launch(backend, id, &req.params),
        "agent.plan" => match backend.agent_plan(req.params.get("machine").and_then(Value::as_str)) {
            Ok(choice) => Response::success(id, choice), Err(error) => backend_err(id, error),
        },
        "agent.account_env" => {
            let selection = req.params.get("selection").cloned().and_then(|v|serde_json::from_value::<crate::agent_choice::Selection>(v).ok());
            match (req.params["surface_id"].as_str(),req.params["pid"].as_u64().and_then(|p|u32::try_from(p).ok()),selection) {
                (Some(surface),Some(pid),Some(selection)) => match backend.agent_account_env(surface,pid,&selection,req.params["resuming"]==true) {
                    Ok(value) => Response::success(id,value), Err(error) => backend_err(id,error),
                },
                _ => param_err(id,"account launch requires surface_id, pid and selection"),
            }
        },
        "agent.choice" => match backend.agent_choice(req.params.get("machine").and_then(Value::as_str)) {
            Ok(choice) => Response::success(id, choice),
            Err(error) => backend_err(id, error),
        },
        "surface.server" => match backend.server(&req.params) {
            Ok(result) => Response::success(id, result),
            Err(error) => backend_err(id, error),
        },
        "surface.paste" => surface_paste(backend, id, &req.params),
        "surface.send_key" => surface_send_key(backend, id, &req.params),
        "surface.send_raw" => surface_send_raw(backend, id, &req.params),
        "surface.resize" => surface_resize(backend, id, &req.params),
        "surface.scroll" => surface_scroll(backend, id, &req.params),
        "session.new" => simple(id, backend.new_session()),
        "window.new" => simple(id, backend.new_window()),
        "session.switch" => switch_by_idx(id, &req.params, |i| backend.switch_session(i)),
        "window.switch" => switch_by_idx(id, &req.params, |i| backend.switch_window(i)),
        "window.close" => switch_by_idx(id, &req.params, |i| backend.close_window(i)),
        "window.close_checked" => switch_by_idx(id, &req.params, |i| {
            let addresses: Vec<Value> = serde_json::from_value(req.params["addresses"].clone())?;
            anyhow::ensure!(!addresses.is_empty() && addresses.iter().all(|address| {
                ["machine_id", "surface_id", "surface_key", "instance_id"].iter().all(|field|
                    address[field].as_str().is_some_and(|value| !value.is_empty()))
            }), "complete pane addresses required");
            backend.close_window_checked(i, addresses)
        }),
        "window.reorder" => {
            let from = req.params.get("from").and_then(|v| v.as_u64());
            let to = req.params.get("to").and_then(|v| v.as_u64());
            match (from, to) {
                (Some(f), Some(t)) => simple(id, backend.reorder_window(f as usize, t as usize)),
                _ => param_err(id, "window.reorder requires `from` and `to` (usize)"),
            }
        }
        "session.close" => switch_by_idx(id, &req.params, |i| backend.close_session(i)),
        "session.resume" => session_resume(backend, id, &req.params),
        "session.recent" => session_recent(backend, id, &req.params),
        "surface.close" => surface_close(backend, id, &req.params),
        "surface.close_checked" => match backend.close_checked(&req.params) {
            Ok(value) => Response::success(id, value),
            Err(error) => backend_err(id, error),
        },
        "surface.close_idle_checked" => {
            let mut params = req.params.clone();
            let Some(object) = params.as_object_mut() else {
                return param_err(id, "surface.close_idle_checked requires an object");
            };
            // Older sources must reject this method instead of ignoring an idle-only flag.
            object.insert("idle_only".into(), Value::Bool(true));
            match backend.close_checked(&params) {
                Ok(value) => Response::success(id, value),
                Err(error) => backend_err(id, error),
            }
        },
        "surface.reopen_checked" => match backend.reopen_checked(&req.params) {
            Ok(value) => Response::success(id, value),
            Err(error) => backend_err(id, error),
        },
        "surface.dock" => surface_dock(backend, id, &req.params),
        "surface.undock" => surface_undock(backend, id, &req.params),
        "surface.rename" => surface_rename(backend, id, &req.params),
        "window.rename" => window_rename(backend, id, &req.params),
        "surface.set_color" => surface_set_color(backend, id, &req.params),
        "surface.repersona" => surface_repersona(backend, id, &req.params),
        "surface.report_cwd" => surface_report_cwd(backend, id, &req.params),
        "surface.swap" => surface_swap(backend, id, &req.params),
        "surface.move" => surface_move(backend, id, &req.params),
        "surface.place_tab" => {
            match serde_json::from_value::<crate::backend::TabPlacement>(req.params) {
                Ok(placement) => match backend.place_tab(placement) {
                    Ok(()) => Response::success(id, json!({"ok": true})),
                    Err(error) => backend_err(id, error),
                },
                Err(error) => param_err(id, &error.to_string()),
            }
        }
        "surface.new_tab" => match backend.new_tab(
            req.params.get("outer").and_then(|v| v.as_str()),
            // 기본 no-focus: 자동화가 자기 pane 탭에 서브에이전트를 띄울 때 부모
            // 화면(사람이 보던 대화)을 덮지 않는다. `focus:true` 는 CLI --focus.
            req.params
                .get("focus")
                .and_then(|v| v.as_bool())
                .unwrap_or(false),
        ) {
            Ok(s) => {
                // split 과 같은 이유로 학생 이름을 **여기서** 준다 — 탭으로 띄워도
                // 다음 할 일은 SendMessage 라, 이름이 없으면 board 를 되짚는
                // 왕복이 생긴다.
                let agent = backend.pane_agent(&s.id);
                let mut body = json!({"surface": s});
                if let (Some((a, t)), Some(o)) = (agent, body.as_object_mut()) {
                    o.insert("agent".into(), json!(a));
                    o.insert("team".into(), json!(t));
                }
                Response::success(id, body)
            }
            Err(e) => backend_err(id, e),
        },
        "surface.resize_divider" => surface_resize_divider(backend, id, &req.params),
        "surface.set_ratio" => surface_set_ratio(backend, id, &req.params),
        "surface.set_ratio_between" => surface_set_ratio_between(backend, id, &req.params),
        "surface.peek" => surface_peek(backend, id, &req.params),
        "surface.open_preview" => surface_open_preview(backend, id, &req.params),
        "app.open_document" => app_open_document(backend, id, &req.params),
        "surface.open_url" => surface_open_url(backend, id, &req.params),
        "web.drive" => web_drive(backend, id, &req.params),
        "phone.browser" => phone_browser(backend, id, &req.params),
        "collab.snapshot" => match backend.collab_snapshot(&req.params) {
            Ok(value) => Response::success(id, value), Err(error) => backend_err(id, error),
        },
        "collab.changes" => match backend.collab_changes(&req.params) {
            Ok(value) => Response::success(id, value), Err(error) => backend_err(id, error),
        },
        "collab.inspect" => match backend.collab_inspect(&req.params) {
            Ok(value) => Response::success(id, value), Err(error) => backend_err(id, error),
        },
        "collab.act" => match backend.collab_act(&req.params) {
            Ok(value) => Response::success(id, value), Err(error) => backend_err(id, error),
        },
        "collab.reach" => match backend.collab_reach() {
            Ok(value) => Response::success(id, value), Err(error) => backend_err(id, error),
        },
        "collab.peek" | "collab.capture" | "collab.where" => {
            match backend.collab_view(&req.method["collab.".len()..], &req.params) {
                Ok(value) => Response::success(id, value), Err(error) => backend_err(id, error),
            }
        }
        "remote.spawn_shell" => match backend.remote_spawn_shell(&req.params) {
            Ok(value) => Response::success(id, value), Err(error) => backend_err(id, error),
        },
        "collab.tell" => match backend.collab_tell(&req.params) {
            Ok(value) => Response::success(id, value), Err(error) => backend_err(id, error),
        },
        "collab.tell_status" => match backend.collab_tell_status(&req.params) {
            Ok(value) => Response::success(id, value), Err(error) => backend_err(id, error),
        },
        "relay.account" => match backend.relay_account(&req.params) {
            Ok(value) => Response::success(id, value), Err(error) => backend_err(id, error),
        },
        "op.secret" => match backend.op_secret(&req.params) {
            Ok(value) => Response::success(id, value), Err(error) => backend_err(id, error),
        },
        "net.forward" => match backend.net_forward(&req.params) {
            Ok(value) => Response::success(id, value), Err(error) => backend_err(id, error),
        },
        "collab.board" => {
            // Opt-in screen capture: a plain board stays metadata-only (cheap,
            // what board-watch polling wants), but an orchestrator pane can
            // pass `screen_lines` to fold each pane's visible tail in — board
            // + peek in one round-trip.
            let screen_lines = req
                .params
                .get("screen_lines")
                .and_then(|v| v.as_u64())
                .map(|n| n as usize);
            match backend.collab_board() {
                Ok(mut board) => {
                    if let Some(lines) = screen_lines {
                        for entry in &mut board {
                            entry.screen = backend.peek(&entry.surface_id, lines).ok();
                        }
                    }
                    Response::success(id, json!({ "board": board }))
                }
                Err(e) => backend_err(id, e),
            }
        }
        "window.layout" => match backend.window_layout() {
            Ok(panes) => Response::success(id, json!({ "panes": panes })),
            Err(e) => backend_err(id, e),
        },
        "window.list" => match backend.windows_overview() {
            Ok(windows) => Response::success(id, json!({ "windows": windows })),
            Err(e) => backend_err(id, e),
        },
        "app.control" => match serde_json::from_value::<crate::app_control::Request>(req.params.clone()) {
            Ok(request) => match request.validate().and_then(|_| backend.app_control(&request)) {
                Ok(value) => Response::success(id, value), Err(error) => backend_err(id, error),
            },
            Err(error) => backend_err(id, error.into()),
        },
        "window.where" => match backend.where_map() {
            Ok(map) => Response::success(id, map),
            Err(e) => backend_err(id, e),
        },
        "collab.bind_transcript" => collab_bind_transcript(backend, id, &req.params),
        // 보드 주소로 고른 칸은 다른 기기여도 그 기기가 답한다(peek --address 와 같은 길).
        "collab.transcript" if req.params.get("address").is_some() => match backend.collab_view("transcript", &req.params) {
            Ok(value) => Response::success(id, value), Err(error) => backend_err(id, error),
        },
        "collab.transcript" => collab_transcript(backend, id, &req.params),
        "collab.activity" => collab_activity(backend, id, &req.params),
        "surface.attention" => surface_attention(backend, id, &req.params),
        "surface.done" => surface_done(backend, id, &req.params),
        "input.trace" => {
            let seconds = req.params.get("seconds").and_then(Value::as_u64).unwrap_or(120);
            match backend.input_trace(seconds) {
                Ok(result) => Response::success(id, result),
                Err(e) => backend_err(id, e),
            }
        }
        "login_vault.status" | "login_vault.create" | "login_vault.join" => {
            let action = req.method.trim_start_matches("login_vault.");
            match backend.login_vault(action) {
                Ok(result) => Response::success(id, result),
                Err(e) => backend_err(id, e),
            }
        }
        "surface.agent_status" => surface_agent_status(backend, id, &req.params),
        "surface.turn" => surface_turn(backend, id, &req.params),
        #[cfg(feature = "app-update")]
        "app.restart_facts" => app_restart_facts(backend, id, &req.params),
        #[cfg(feature = "app-update")]
        "app.restart_job" => app_restart_job(backend, id, &req.params),
        #[cfg(feature = "app-update")]
        "app.restart_approval" => app_restart_approval(backend, id, &req.params),
        #[cfg(feature = "app-update")]
        "app.restart_consume" => app_restart_consume(backend, id, &req.params),
        #[cfg(feature = "app-update")]
        "app.restart_start" => app_restart_start(backend, id, &req.params),
        #[cfg(feature = "app-update")]
        "app.update_start" => app_update_start(backend, id, &req.params),
        #[cfg(feature = "app-update")]
        "app.update_job" => app_update_job(backend, id, &req.params),
        "clipboard.set" => clipboard_set(backend, id, &req.params),
        "clipboard.get" => clipboard_get(backend, id),
        "clipboard.list" => clipboard_list(backend, id),
        "clipboard.pick" => clipboard_pick(backend, id, &req.params),
        unknown => Response {
            id,
            ok: false,
            result: None,
            error: Some(ErrorObj {
                code: codes::METHOD_NOT_FOUND,
                message: format!("unknown method: {unknown}"),
            }),
        },
    }
}

fn backend_err(id: Value, e: anyhow::Error) -> Response {
    Response::error(id, codes::BACKEND_ERROR, format!("{e:#}"))
}

/// Fold a no-args backend call into an `{ok:true}` response.
fn simple(id: Value, r: anyhow::Result<()>) -> Response {
    match r {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

/// Dispatch a method whose only param is a `idx` (number): session/window
/// switch + session close.
fn switch_by_idx(
    id: Value,
    params: &Value,
    f: impl FnOnce(usize) -> anyhow::Result<()>,
) -> Response {
    let idx = match params.get("idx").and_then(|v| v.as_u64()) {
        Some(n) => n as usize,
        None => return param_err(id, "method requires `idx` (number)"),
    };
    simple(id, f(idx))
}

fn param_err(id: Value, msg: impl Into<String>) -> Response {
    Response::error(id, codes::INVALID_PARAMS, msg)
}

fn system_identify(backend: &dyn Backend, id: Value) -> Response {
    // cmux's identify returns the calling shell's workspace + surface
    // IDs. We resolve via `current_workspace`; surface_id is just the
    // first one in the workspace for now (single-pane PoC). Multi-pane
    // hosts will refine this later.
    let workspace = match backend.current_workspace() {
        Ok(w) => w,
        Err(e) => return backend_err(id, e),
    };
    let surfaces = match backend.list_surfaces() {
        Ok(s) => s,
        Err(e) => return backend_err(id, e),
    };
    Response::success(
        id,
        json!({
            "workspace": workspace,
            "surface": surfaces.first(),
        }),
    )
}

fn system_capabilities(id: Value) -> Response {
    // Static list — what this server is willing to dispatch. cmux uses
    // this for feature detection so callers can degrade gracefully when
    // a method isn't present.
    Response::success(
        id,
        json!({
            "methods": [
                "system.ping",
                "system.identify",
                "system.capabilities",
                "workspace.list",
                "workspace.current",
                "surface.list",
                "surface.focus",
                "surface.split",
                "surface.remote",
                "surface.migrate",
                "machine.unfold",
                "machine.home",
                "machine.list",
                "net.forward",
                "surface.split_fleet",
                "surface.closed",
                "surface.send_text",
                "surface.launch", "agent.choice", "agent.plan", "agent.account_env",
                "surface.server",
                "surface.paste",
                "surface.send_key",
                "surface.send_raw",
                "surface.resize",
                "surface.scroll",
                "surface.peek",
                "surface.open_preview",
                "surface.open_url",
                "web.drive",
                "phone.browser",
                "surface.capture",
                "surface.dock",
                "surface.undock",
                "surface.move",
                "surface.rename",
                "window.rename",
                "surface.set_color",
                "surface.repersona",
                "surface.resize_divider",
                "surface.set_ratio",
                "surface.set_ratio_between",
                "collab.board",
                "collab.snapshot",
                "collab.changes",
                "collab.inspect",
                "collab.peek",
                "collab.capture",
                "collab.where",
                "collab.act",
                "collab.reach",
                "window.layout",
                "window.list",
                "window.where",
                "app.control",
                "collab.bind_transcript",
                "collab.transcript",
                "collab.activity",
                "surface.attention",
                "surface.done",
                "clipboard.set",
                "clipboard.get",
            ],
        }),
    )
}

/// 웹 pane 조종(backend.rs `web_drive` 참조). `arg` 는 op 마다 뜻이 다르다 —
/// eval 은 JS 원문, shot 은 저장할 절대경로, text/url 은 무시.
fn web_drive(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let op = match params.get("op").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "web.drive requires `op` (eval|text|shot|url)"),
    };
    let arg = params.get("arg").and_then(|v| v.as_str()).unwrap_or("");
    let surface = params.get("surface").and_then(|v| v.as_str());
    match backend.web_drive(op, arg, surface) {
        Ok(v) => Response::success(id, json!({ "value": v })),
        Err(e) => backend_err(id, e),
    }
}

/// 카사브라우저 폰 앱의 웹뷰 조종(backend.rs `phone_browser`). `arg` 는 open 의 주소, eval 의 JS, shot 의 저장 절대경로.
fn phone_browser(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let Some(op) = params.get("op").and_then(|v| v.as_str()) else {
        return param_err(id, "phone.browser requires `op` (open|shot|text|url|eval|back|forward|reload)");
    };
    let arg = params.get("arg").and_then(|v| v.as_str()).unwrap_or("");
    let timeout_ms = params.get("timeout_ms").and_then(|v| v.as_u64()).unwrap_or(30_000).clamp(1_000, 300_000);
    match backend.phone_browser(op, arg, timeout_ms) {
        Ok(v) => Response::success(id, v),
        Err(e) => backend_err(id, e),
    }
}

fn surface_open_preview(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let kind = match params.get("kind").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => {
            return param_err(
                id,
                "surface.open_preview requires `kind` (image|markdown|web|file)",
            )
        }
    };
    let path = match params.get("path").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.open_preview requires `path` (string)"),
    };
    let target = params.get("target").and_then(|v| v.as_str());
    match backend.open_preview(kind, path, target) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

fn app_open_document(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let Some(path) = params.get("path").and_then(|v| v.as_str()) else {
        return param_err(id, "app.open_document requires `path` (string)");
    };
    match backend.open_document(path) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

fn surface_open_url(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let url = match params.get("url").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.open_url requires `url` (string)"),
    };
    let target = params.get("target").and_then(|v| v.as_str());
    match backend.open_url(url, target) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

fn collab_bind_transcript(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let surface_id = match params.get("surface_id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "collab.bind_transcript requires `surface_id` (string)"),
    };
    let path = match params.get("path").and_then(|v| v.as_str()) {
        Some(p) => p,
        None => return param_err(id, "collab.bind_transcript requires `path` (string)"),
    };
    match backend.bind_transcript(surface_id, path) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

fn collab_transcript(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let surface_id = match params.get("surface_id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "collab.transcript requires `surface_id` (string)"),
    };
    // Default to the last 6 turns — enough to see the current exchange plus a
    // little context, without dumping a whole session.
    let turns = params
        .get("turns")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(6);
    match backend.transcript_tail(surface_id, turns) {
        Ok(t) => Response::success(id, json!({ "turns": t })),
        Err(e) => backend_err(id, e),
    }
}

/// 한 pane 이 무엇을 했는지 도구 단위 시간순 — `collab.transcript` 가 버리는
/// tool_use/tool_result 를 인자·결과까지 준다.
///
/// board(`collab.board`)와 나눠 쓰는 자리다: board 는 pane **전부**를 한 번에
/// 실어 나르므로 도구 라벨을 짧게 자르는데, 이건 **한 pane 을 지목**해 보므로
/// 자르지 않는다. 「쟤 뭐 하나」는 board, 「쟤 왜 저러나」는 이쪽.
fn collab_activity(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let surface_id = match params.get("surface_id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "collab.activity requires `surface_id` (string)"),
    };
    // 기본 40건 — 도구 하나가 호출+결과 두 건이라 대략 최근 20번의 동작이다.
    let limit = params
        .get("limit")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(40);
    match backend.pane_activity_log(surface_id, limit) {
        Ok(events) => Response::success(id, json!({ "events": events })),
        Err(e) => backend_err(id, e),
    }
}

/// 클립보드에 글을 넣는다. `text` 를 그대로 넣거나, `surface_id` 를 주면 그 pane 의
/// 보이는 화면을 담는다 — 캐릭터가 「저 화면 복사해 줘」를 손 없이 해내는 길이다.
/// `lines` 로 꼬리 몇 줄만 자를 수 있다(0/생략이면 화면 전체).
fn clipboard_set(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let text = params.get("text").and_then(|v| v.as_str());
    let surface_id = params.get("surface_id").and_then(|v| v.as_str());
    let lines = params
        .get("lines")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0) as usize;
    let body = match (text, surface_id) {
        (Some(t), _) => t.to_string(),
        (None, Some(sid)) => match backend.peek(sid, if lines == 0 { 200 } else { lines }) {
            Ok(screen) => screen,
            Err(e) => return backend_err(id, e),
        },
        (None, None) => {
            return param_err(id, "clipboard.set requires `text` or `surface_id` (string)")
        }
    };
    if body.is_empty() {
        return param_err(id, "복사할 것이 없다 — 빈 글은 클립보드를 지우기만 한다");
    }
    let secret = params.get("secret").and_then(Value::as_bool).unwrap_or(false);
    match backend.clipboard_set_opts(&body, secret) {
        // 담은 글자 수를 돌려준다 — 부른 쪽이 「무엇이 얼마나」 복사됐는지 사람에게
        // 그대로 옮길 수 있어야 한다.
        Ok(()) => Response::success(
            id,
            json!({"ok": true, "chars": body.chars().count(), "lines": body.lines().count()}),
        ),
        Err(e) => backend_err(id, e),
    }
}

/// 지금 클립보드에 담긴 글. `secret` 이 참이면 부른 쪽(CLI)이 값을 찍지 않는다.
fn clipboard_get(backend: &dyn Backend, id: Value) -> Response {
    match backend.clipboard_get() {
        Ok(text) => Response::success(
            id,
            json!({
                "text": text.clone(),
                "chars": text.chars().count(),
                "secret": backend.clipboard_secret(&text),
            }),
        ),
        Err(e) => backend_err(id, e),
    }
}

/// 최근 복사 목록 — 미리보기만.
fn clipboard_list(backend: &dyn Backend, id: Value) -> Response {
    Response::success(id, json!({ "items": backend.clipboard_history() }))
}

/// 목록의 한 칸을 다시 클립보드로 — `id` 로.
fn clipboard_pick(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let Some(item) = params.get("id").and_then(Value::as_u64) else {
        return param_err(id, "clipboard.pick requires `id` (number)");
    };
    match backend.clipboard_pick(item) {
        Ok(text) => Response::success(id, json!({"ok": true, "chars": text.chars().count()})),
        Err(e) => backend_err(id, e),
    }
}

fn surface_attention(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let surface_id = match params.get("surface_id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.attention requires `surface_id` (string)"),
    };
    let reason = params.get("reason").and_then(|v| v.as_str()).unwrap_or("");
    let kind = params.get("kind").and_then(|v| v.as_str()).unwrap_or("");
    let done = if kind.is_empty() {
        backend.attention(surface_id, reason)
    } else {
        backend.attention_kind(surface_id, kind, reason)
    };
    match done {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

fn surface_done(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let surface_id = match params.get("surface_id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.done requires `surface_id` (string)"),
    };
    // outcome 두 값 강제 — board status 칸에서 겪은 "free text 라더니 소비부는 정확
    // 일치" 함정을 서버 입구에서 막는다. 실패도 정식 보고다(프로즈에만 실으면 못 읽음).
    let outcome = match params.get("outcome").and_then(|v| v.as_str()) {
        Some(o @ ("succeeded" | "failed")) => o,
        Some(other) => {
            return param_err(
                id,
                format!(
                    "surface.done `outcome` must be \"succeeded\" or \"failed\", got \"{other}\""
                ),
            )
        }
        None => return param_err(id, "surface.done requires `outcome` (succeeded|failed)"),
    };
    let summary = params.get("summary").and_then(|v| v.as_str()).unwrap_or("");
    match backend.pane_done(surface_id, outcome, summary) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

#[cfg(feature = "app-update")]
fn app_restart_approval(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let Some(approval_id) = params.get("approval_id").and_then(|v| v.as_str()) else {
        return param_err(id, "app.restart_approval requires `approval_id`");
    };
    match backend.restart_approval(approval_id) {
        Ok(view) => Response::success(id, serde_json::to_value(view).unwrap_or_default()),
        Err(e) => backend_err(id, e),
    }
}

#[cfg(feature = "app-update")]
fn app_restart_consume(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let (Some(approval_id), Some(scope), Some(consumer)) = (
        params.get("approval_id").and_then(|v| v.as_str()),
        params.get("scope").filter(|v| v.is_object()),
        params.get("consumer_machine_id").and_then(|v| v.as_str()),
    ) else {
        return param_err(id, "app.restart_consume requires `approval_id`, `scope` and `consumer_machine_id`");
    };
    match backend.restart_consume(approval_id, scope, consumer) {
        Ok(view) => Response::success(id, serde_json::to_value(view).unwrap_or_default()),
        Err(e) => backend_err(id, e),
    }
}

#[cfg(feature = "app-update")]
fn app_restart_start(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let request = match params.get("request").map(|v| serde_json::from_value::<crate::app_restart::JobRequest>(v.clone())) {
        Some(Ok(request)) => request,
        _ => return param_err(id, "app.restart_start requires `request` {job, approval_id, authority}"),
    };
    match backend.restart_start(params.get("machine_id").and_then(|v| v.as_str()), &request) {
        Ok(value) => Response::success(id, value),
        Err(e) => backend_err(id, e),
    }
}

/// 재시작 계획용 사실 — 읽기만 한다.
#[cfg(feature = "app-update")]
fn app_restart_facts(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    match backend.restart_facts(params.get("machine_id").and_then(|v| v.as_str())) {
        Ok(facts) => Response::success(id, serde_json::to_value(facts).unwrap_or_default()),
        Err(e) => backend_err(id, e),
    }
}

#[cfg(feature = "app-update")]
fn app_restart_job(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let Some(job_id) = params.get("job_id").and_then(|v| v.as_str()) else {
        return param_err(id, "app.restart_job requires `job_id`");
    };
    match backend.restart_job(params.get("machine_id").and_then(|v| v.as_str()), job_id) {
        Ok(status) => Response::success(id, serde_json::to_value(status).unwrap_or_default()),
        Err(e) => backend_err(id, e),
    }
}

#[cfg(feature = "app-update")]
fn app_update_start(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let request = match params.get("request").map(|v| serde_json::from_value::<crate::app_update::UpdateRequest>(v.clone())) {
        Some(Ok(request)) => request,
        _ => return param_err(id, "app.update_start requires `request` {job, approval_id, authority}"),
    };
    match backend.update_start(params.get("machine_id").and_then(|v| v.as_str()), &request) {
        Ok(value) => Response::success(id, value),
        Err(e) => backend_err(id, e),
    }
}

#[cfg(feature = "app-update")]
fn app_update_job(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let Some(job_id) = params.get("job_id").and_then(|v| v.as_str()) else {
        return param_err(id, "app.update_job requires `job_id`");
    };
    match backend.update_job(params.get("machine_id").and_then(|v| v.as_str()), job_id) {
        Ok(status) => Response::success(id, serde_json::to_value(status).unwrap_or_default()),
        Err(e) => backend_err(id, e),
    }
}

fn surface_turn(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let surface_id = match params.get("surface_id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.turn requires `surface_id` (string)"),
    };
    let phase = match params.get("phase").and_then(|v| v.as_str()) {
        Some(p @ ("start" | "end" | "tool" | "compact_start" | "compact_end" | "reset")) => p,
        Some(other) => {
            return param_err(
                id,
                format!("surface.turn `phase` must be start|end|tool|compact_start|compact_end|reset, got \"{other}\""),
            )
        }
        None => return param_err(id, "surface.turn requires `phase`"),
    };
    let mode = params.get("permission_mode").and_then(|v| v.as_str()).unwrap_or("");
    if mode.len() > 64 || !mode.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
        return param_err(id, "surface.turn `permission_mode` must be a short identifier");
    }
    // 일하는 세션은 입력칸이 바빠 쪽지가 차례 끝까지 기다렸다 — 도구 사이(`tool`)와 차례 끝(`end`)에 세션이 직접
    // 받아 간다. 차례 끝에 받았으면 그 차례는 끝나지 않고 이어진다. 받기가 실패해도 턴 경계는 그대로 알린다.
    let mut take_error = None;
    if matches!(phase, "tool" | "end") {
        match backend.tell_take(surface_id, phase) {
            Ok(Some(tell)) => return Response::success(id, json!({"ok": true, "tell": tell})),
            Ok(None) => {}
            Err(e) => take_error = Some(e.to_string()),
        }
        if phase == "tool" {
            return Response::success(id, json!({"ok": true, "tell_error": take_error}));
        }
    }
    match backend.turn(surface_id, phase, mode) {
        Ok(()) if phase == "start" => {
            Response::success(id, json!({"ok": true, "session_title": backend.take_session_title(surface_id)}))
        }
        Ok(()) if take_error.is_some() => Response::success(id, json!({"ok": true, "tell_error": take_error})),
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

fn surface_agent_status(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let surface_id = match params.get("surface_id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.agent_status requires `surface_id` (string)"),
    };
    // `surface.done` 의 outcome 과 같은 이유로 값을 입구에서 좁힌다 — 오타 하나가
    // 조용히 「아무 일도 안 일어남」이 되는 자리라, 훅 스크립트가 틀리면 알아야 한다.
    let phase = match params.get("phase").and_then(|v| v.as_str()) {
        Some(p @ ("start" | "end" | "clear")) => p,
        Some(other) => {
            return param_err(
                id,
                format!("surface.agent_status `phase` must be start|end|clear, got \"{other}\""),
            )
        }
        None => {
            return param_err(
                id,
                "surface.agent_status requires `phase` (start|end|clear)",
            )
        }
    };
    let kind = match params.get("kind").and_then(|v| v.as_str()) {
        Some(k @ ("subagent" | "background")) => k,
        Some(other) => {
            return param_err(
                id,
                format!("surface.agent_status `kind` must be subagent|background, got \"{other}\""),
            )
        }
        None => {
            return param_err(
                id,
                "surface.agent_status requires `kind` (subagent|background)",
            )
        }
    };
    let key = params.get("key").and_then(|v| v.as_str()).unwrap_or("");
    let label = params.get("label").and_then(|v| v.as_str()).unwrap_or("");
    // `clear` 는 key 를 안 본다(그 kind 통째). start/end 는 짝지을 값이 있어야 한다.
    if phase != "clear" && key.is_empty() {
        return param_err(
            id,
            "surface.agent_status start/end requires a non-empty `key`",
        );
    }
    match backend.agent_status(surface_id, phase, kind, key, label) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

fn surface_peek(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let surface_id = match params.get("surface_id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.peek requires `surface_id` (string)"),
    };
    // Default to a screenful-ish tail; callers wanting the whole buffer
    // pass a big number.
    let lines = params
        .get("lines")
        .and_then(|v| v.as_u64())
        .map(|n| n as usize)
        .unwrap_or(30);
    match backend.peek(surface_id, lines) {
        Ok(text) => Response::success(id, json!({ "text": text })),
        Err(e) => backend_err(id, e),
    }
}

fn surface_focus(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let surface_id = match params.get("surface_id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.focus requires `surface_id` (string)"),
    };
    match backend.focus_surface(surface_id) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

/// pane 한 칸을 PNG 로 찍는다. `path` 를 안 주면 백엔드가 임시 경로를 만든다.
/// `max_width` 미지정 시 1200 — 큰 이미지는 받는 쪽 컨텍스트를 크게 태우므로
/// 기본값부터 작게 잡는다.
fn surface_capture(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let surface_id = match params.get("surface_id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.capture requires `surface_id` (string)"),
    };
    let path = params
        .get("path")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty());
    let max_width = params
        .get("max_width")
        .and_then(|v| v.as_u64())
        .unwrap_or(1200) as u32;
    match backend.capture_surface(surface_id, path, max_width) {
        Ok(v) => Response::success(id, v),
        Err(e) => backend_err(id, e),
    }
}

fn surface_close(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let surface_id = match params.get("surface_id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.close requires `surface_id` (string)"),
    };
    match backend.close_surface(surface_id) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

fn surface_dock(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let surface_id = match params.get("surface_id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.dock requires `surface_id` (string)"),
    };
    match backend.dock_surface(surface_id) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

fn surface_undock(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let surface_id = match params.get("surface_id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.undock requires `surface_id` (string)"),
    };
    match backend.undock_surface(surface_id) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

fn surface_rename(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let surface_id = match params.get("surface_id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.rename requires `surface_id` (string)"),
    };
    let title = match params.get("title").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.rename requires `title` (string)"),
    };
    match backend.rename_surface(surface_id, title) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

fn window_rename(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let surface_id = match params.get("surface_id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "window.rename requires `surface_id` (string)"),
    };
    let title = match params.get("title").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "window.rename requires `title` (string)"),
    };
    match backend.rename_window(surface_id, title) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

fn surface_set_color(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let surface_id = match params.get("surface_id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.set_color requires `surface_id` (string)"),
    };
    let color = match params
        .get("color")
        .and_then(|v| v.as_str())
        .and_then(parse_hex_color)
    {
        Some(c) => c,
        None => return param_err(id, "surface.set_color requires `color` as #rrggbb"),
    };
    match backend.set_color(surface_id, color) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

/// pane 캐릭터 재배정(respawn 없음). 이름은 **아는 명부의 합집합**(활성∪번들∪설치
/// 테마)에서 찾으므로, 활성 테마 밖 캐릭터도 지정할 수 있다 — 나쵸 전용 테마처럼
/// 설치만 해 두고 특정 pane 에서만 쓰는 갈래가 이걸 탄다. GUI 쪽 가드가 로스터 밖
/// 이름을 막으므로 여기서는 빈 문자열만 거른다.
fn surface_repersona(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let surface_id = match params.get("surface_id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.repersona requires `surface_id` (string)"),
    };
    let character = match params
        .get("character")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
    {
        Some(c) => c,
        None => return param_err(id, "surface.repersona requires `character` (string)"),
    };
    match backend.repersona(surface_id, character) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

fn surface_report_cwd(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let surface_id = match params.get("surface_id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.report_cwd requires `surface_id` (string)"),
    };
    let cwd = match params.get("cwd").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.report_cwd requires `cwd` (string)"),
    };
    let session_id = params
        .get("session_id")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    // 컨텍스트 창·사용 토큰은 선택 — 구버전 statusline 은 안 보내고, 그때는 0(미상)이라
    // GUI 가 종전 추정 폴백으로 떨어진다.
    let ctx_window = params
        .get("ctx_window")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let ctx_tokens = params
        .get("ctx_tokens")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    // 모델·effort 도 선택 — 빈 문자열이면 "미보고"라 종전 값을 안 덮는다.
    let model = params.get("model").and_then(|v| v.as_str()).unwrap_or("");
    let effort = params.get("effort").and_then(|v| v.as_str()).unwrap_or("");
    // 상태줄에 찍는 모델 표시명("Opus 4.8 1M") — 보드의 model 칸. 화면 판독을 대신한다.
    let model_label = params.get("model_label").and_then(|v| v.as_str()).unwrap_or("");
    match backend.report_cwd(
        surface_id, cwd, session_id, ctx_window, ctx_tokens, model, effort, model_label,
    ) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

fn surface_swap(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let a = match params.get("a").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.swap requires `a` (surface_id)"),
    };
    let b = match params.get("b").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.swap requires `b` (surface_id)"),
    };
    match backend.swap_surfaces(a, b) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

fn surface_move(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let surface_id = match params.get("surface_id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.move requires `surface_id` (string)"),
    };
    let target = match params.get("target").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.move requires `target` (surface_id)"),
    };
    let dir = match params.get("direction").and_then(|v| v.as_str()) {
        Some("left") => SplitDirection::Left,
        Some("right") => SplitDirection::Right,
        Some("up") => SplitDirection::Up,
        Some("down") => SplitDirection::Down,
        _ => return param_err(id, "surface.move requires `direction` (left/right/up/down)"),
    };
    match backend.move_surface(surface_id, target, dir) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

fn surface_set_ratio_between(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    // 쌍은 `pairs: [[a, b], …]` 로 여럿, 또는 옛 판처럼 `a`/`b` 하나.
    let mut pairs: Vec<(String, String)> = Vec::new();
    if let Some(list) = params.get("pairs").and_then(Value::as_array) {
        for p in list {
            let (Some(a), Some(b)) = (p.get(0).and_then(Value::as_str), p.get(1).and_then(Value::as_str)) else {
                return param_err(id, "surface.set_ratio_between `pairs` must be [[a, b], …] of surface_ids");
            };
            pairs.push((a.to_string(), b.to_string()));
        }
    } else {
        let a = match params.get("a").and_then(|v| v.as_str()) {
            Some(s) => s,
            None => return param_err(id, "surface.set_ratio_between requires `a` (surface_id) or `pairs`"),
        };
        let b = match params.get("b").and_then(|v| v.as_str()) {
            Some(s) => s,
            None => return param_err(id, "surface.set_ratio_between requires `b` (surface_id)"),
        };
        pairs.push((a.to_string(), b.to_string()));
    }
    if pairs.is_empty() {
        return param_err(id, "surface.set_ratio_between `pairs` is empty");
    }
    let ratio = match params.get("ratio").and_then(|v| v.as_f64()) {
        Some(r) => r as f32,
        None => return param_err(id, "surface.set_ratio_between requires `ratio` (number, 0..1)"),
    };
    let axis = match params.get("dir").and_then(Value::as_str) {
        None => None,
        Some(text) => match SeamAxis::parse(text) {
            Some(axis) => Some(axis),
            None => return param_err(id, "surface.set_ratio_between `dir` must be horizontal or vertical"),
        },
    };
    match backend.set_ratio_between(&pairs, ratio, axis) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

fn surface_set_ratio(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let surface_id = match params.get("surface_id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.set_ratio requires `surface_id` (string)"),
    };
    let ratio = match params.get("ratio").and_then(|v| v.as_f64()) {
        Some(r) => r as f32,
        None => return param_err(id, "surface.set_ratio requires `ratio` (number, 0..1)"),
    };
    match backend.set_split_ratio(surface_id, ratio) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

fn surface_resize_divider(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let path: Vec<u8> = match params.get("path").and_then(|v| v.as_array()) {
        Some(arr) => arr
            .iter()
            .filter_map(|n| n.as_u64().map(|x| x as u8))
            .collect(),
        None => return param_err(id, "surface.resize_divider requires `path` (array of 0/1)"),
    };
    let ratio = match params.get("ratio").and_then(|v| v.as_f64()) {
        Some(r) => r as f32,
        None => return param_err(id, "surface.resize_divider requires `ratio` (number)"),
    };
    match backend.resize_divider(&path, ratio) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

/// Parse `#rrggbb` (or bare `rrggbb`) into RGBA with full alpha.
fn parse_hex_color(s: &str) -> Option<[u8; 4]> {
    let s = s.strip_prefix('#').unwrap_or(s);
    if s.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some([r, g, b, 255])
}

fn surface_split(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let dir = match params.get("direction").and_then(|v| v.as_str()) {
        Some("left") => SplitDirection::Left,
        Some("right") => SplitDirection::Right,
        Some("up") => SplitDirection::Up,
        Some("down") => SplitDirection::Down,
        Some("auto") => SplitDirection::Auto,
        Some(other) => {
            return param_err(
                id,
                format!("surface.split: direction must be left/right/up/down/auto, got {other:?}"),
            )
        }
        // 방향 생략 = auto. 부른 쪽이 pane 모양을 모르는 게 정상이라 이게 기본이다.
        None => SplitDirection::Auto,
    };
    // 기본 no-focus (자동화 경로): `focus:true` 를 명시할 때만 새 pane 으로 포커스
    // 이동. CLI 의 `--focus` 플래그가 이 값을 채운다.
    let focus = params
        .get("focus")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    // `from` 없이 오면 포커스된 pane 을 쪼갠다(사람이 키보드로 부른 경우). CLI 는
    // pane 안에서 부르면 자기 id 를 채워 보낸다 — 그래야 에이전트의 split 이 사람이
    // 보고 있는 창을 건드리지 않는다.
    let from = params.get("from").and_then(|v| v.as_str());
    match backend.split_surface(dir, focus, from) {
        Ok(s) => {
            // 새 pane 이 claude 로 뜨면 쓸 이름을 **여기서** 알려 준다 — 부른 쪽이
            // 부팅을 기다렸다 board 를 되짚는 왕복이 통째로 사라진다(사용자: "바로
            // SendMessage 하면 되는데"). 모르면 키를 아예 안 싣는다.
            let agent = backend.pane_agent(&s.id);
            let mut body = json!({"surface": s});
            if let (Some((a, t)), Some(o)) = (agent, body.as_object_mut()) {
                o.insert("agent".into(), json!(a));
                o.insert("team".into(), json!(t));
            }
            Response::success(id, body)
        }
        Err(e) => backend_err(id, e),
    }
}

/// `surface.migrate` — pane 의 claude 를 다른 기계로 이사. params:
/// `{pane, base, cwd?, force?}` — `cwd` 는 **원격 기계 기준** 경로,
/// `force` 는 안 올린 git 변경 관문과 대화 덮어쓰기 관문을 함께 연다.
fn surface_migrate(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let Some(pane) = params.get("pane").and_then(|v| v.as_str()) else {
        return param_err(id, "surface.migrate requires `pane`");
    };
    let Some(base) = params.get("base").and_then(|v| v.as_str()) else {
        return param_err(
            id,
            "surface.migrate requires `base` (예: http://127.0.0.1:18791)",
        );
    };
    let cwd = params.get("cwd").and_then(|v| v.as_str());
    let force = params
        .get("force")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let run = params.get("run").and_then(|v| v.as_str());
    // 도착 뒤 이어 할 일 — 없으면 앱이 출발 칸 상태로 정하고, `false` 면 아무것도 안 넣는다(빈 글로 넘긴다).
    let resume = match params.get("resume") {
        Some(Value::String(text)) if !text.trim().is_empty() => Some(text.trim()),
        Some(Value::Bool(false)) => Some(""),
        None | Some(Value::Null) => None,
        Some(_) => return param_err(id, "surface.migrate `resume` 은 이어 할 글이나 false 예요"),
    };
    // `base: "local"` = 역이사 — 원격 pane 을 이 기계로 데려온다. 주소 자리에
    // 예약어를 두는 것은 CLI 가 한 동사(migrate)로 왕복을 다 말하게 하기 위해서다.
    let result = if base == "local" {
        backend.migrate_pane_back(pane, cwd, force)
    } else {
        backend.migrate_pane(pane, base, cwd, force, run, resume)
    };
    match result {
        Ok(remote_id) => Response::success(id, json!({"ok": true, "remote_id": remote_id})),
        Err(e) => backend_err(id, e),
    }
}

/// `machine.unfold` — 기계 라벨 하나로 그 기계 학생 pane 전부를 거울로 펼친다.
/// params: `{label}` — 기계 명부의 라벨(예: 맥미니).
fn machine_unfold(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let Some(label) = params.get("label").and_then(|v| v.as_str()) else {
        return param_err(id, "machine.unfold requires `label` (예: 맥미니)");
    };
    match backend.unfold_machine(label) {
        Ok(s) => Response::success(id, json!({"ok": true, "summary": s})),
        Err(e) => backend_err(id, e),
    }
}

/// `machine.home` — 명부의 본진 기계. 셰임의 순정 `claude` 디스패치가 부른다.
fn machine_home(backend: &dyn Backend, id: Value) -> Response {
    match backend.home_machine() {
        Ok(Some((label, online))) => Response::success(
            id,
            json!({"configured": true, "label": label, "online": online}),
        ),
        Ok(None) => Response::success(id, json!({"configured": false})),
        Err(e) => backend_err(id, e),
    }
}

/// `machine.list` — 명부 기계 목록(`to` 셰임의 `ls`). params: `{from?}` — 어느
/// pane 에서 묻나(그 pane 이 거울이면 응답의 `here` 가 그 기계).
fn machine_list(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let from = params.get("from").and_then(|v| v.as_str());
    match backend.list_machines(from) {
        Ok(v) => Response::success(id, v),
        Err(e) => backend_err(id, e),
    }
}

/// `surface.remote` — 원격 PTY 호스트의 세션을 pane 으로. params:
/// `{base, cwd?, pane?, from?, here?}` — `pane` 이 있으면 이어받기, 없으면 스폰.
/// `base` 는 주소 또는 명부의 기계 이름·별칭(`mini`=본진). `here` 면 `from` pane
/// 을 그 자리에서 거울로 바꾼다.
fn surface_remote(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let Some(base) = params.get("base").and_then(|v| v.as_str()) else {
        return param_err(
            id,
            "surface.remote requires `base` (예: http://127.0.0.1:18766 또는 mini)",
        );
    };
    let cwd = params.get("cwd").and_then(|v| v.as_str());
    let pane = params.get("pane").and_then(|v| v.as_str());
    let from = params.get("from").and_then(|v| v.as_str());
    let here = params.get("here").and_then(|v| v.as_bool()).unwrap_or(false);
    let run = params
        .get("run")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    match backend.remote_pane(base, cwd, pane, from, here, run) {
        Ok(s) => Response::success(id, json!({"surface": s})),
        Err(e) => backend_err(id, e),
    }
}

/// `surface.split_fleet` — pane 여러 개를 한 번에 배치한다.
/// params: `{count, from?, host_ratio?}`.
///
/// 응답에 `requested` 와 `placed` 를 **함께** 싣는다. 하한(80칸·16줄)에 걸려 요청보다
/// 적게 앉을 수 있는데, 개수만 세어 보고 「됐다」로 읽으면 「다섯 불렀는데 셋」이 또
/// 조용히 지나간다 — 부른 쪽이 그 차이를 사람에게 말할 수 있어야 한다.
fn surface_split_fleet(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let count = match params.get("count").and_then(|v| v.as_u64()) {
        Some(n) if n >= 1 => n as usize,
        _ => return param_err(id, "surface.split_fleet requires `count` >= 1"),
    };
    // 상한을 두는 이유는 실수 한 번의 값이 크기 때문이다 — `count: 500` 은 셸 500 개를
    // 띄우고 나서야 하한에 걸린다. 하한 계산도 이걸 자르지만 그건 pane 을 낳은 뒤다.
    if count > 16 {
        return param_err(id, "surface.split_fleet: count 는 16 이하");
    }
    let from = params.get("from").and_then(|v| v.as_str());
    let host_ratio = params
        .get("host_ratio")
        .and_then(|v| v.as_f64())
        .map(|f| f as f32);
    match backend.split_fleet(count, from, host_ratio) {
        Ok(surfaces) => {
            // 새 pane 이 claude 로 뜨면 쓸 이름을 여기서 함께 준다 — N 명을 띄우면
            // 다음 할 일이 N 통의 SendMessage 라, 이름이 같이 나와야 board 를
            // 되짚는 왕복이 안 생긴다(`surface.split` 과 같은 이유).
            let agents: Vec<Value> = surfaces
                .iter()
                .map(|s| match backend.pane_agent(&s.id) {
                    Some((a, t)) => json!({"agent": a, "team": t}),
                    None => Value::Null,
                })
                .collect();
            Response::success(
                id,
                json!({
                    "surfaces": surfaces,
                    "agents": agents,
                    "requested": count,
                    "placed": surfaces.len(),
                }),
            )
        }
        Err(e) => backend_err(id, e),
    }
}

fn session_resume(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let sid = match params.get("id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "session.resume requires `id` (session uuid)"),
    };
    let cwd = params.get("cwd").and_then(|v| v.as_str());
    let newroom = params
        .get("newroom")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let attach = params
        .get("attach")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    // 하네스 미지정은 claude — 이 파라미터가 없던 시절의 호출을 그대로 받는다.
    let harness = params
        .get("harness")
        .and_then(|v| v.as_str())
        .unwrap_or("claude");
    simple(
        id,
        backend.resume_session(sid, cwd, newroom, attach, harness),
    )
}

fn session_recent(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let cwd = params.get("cwd").and_then(|v| v.as_str());
    match backend.recent_sessions(cwd) {
        Ok(list) => Response::success(id, json!({ "sessions": list })),
        Err(e) => backend_err(id, e),
    }
}

/// `surface.paste {surface_id?, text}` — 붙여넣기. 감싸개는 서버가 그 pane 의 상태를
/// 보고 두른다(`Backend::paste_text`). CLI `paste --into` 가 쓴다.
fn surface_paste(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let text = match params.get("text").and_then(|v| v.as_str()) {
        Some(t) => t,
        None => return param_err(id, "surface.paste requires `text` (string)"),
    };
    let target = params.get("surface_id").and_then(|v| v.as_str());
    simple(id, backend.paste_text(target, text))
}

fn surface_send_text(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let text = match params.get("text").and_then(|v| v.as_str()) {
        Some(t) => t,
        None => return param_err(id, "surface.send_text requires `text` (string)"),
    };
    let target = params.get("surface_id").and_then(|v| v.as_str());
    if params.get("plain").is_some() || params.get("from_pane").is_some() {
        let mut safe = params.clone();
        safe["body"] = params.get("plain").cloned().unwrap_or_else(||json!(text));
        return match backend.collab_tell(&safe) {
            Ok(receipt) => Response::success(id,receipt), Err(error) => backend_err(id,error),
        };
    }
    if let Some(to) = target {
        if let Some(msg) = claude_boot_into_running_pane(backend, to, text) {
            return param_err(id, &msg);
        }
    }
    match backend.send_text(target, text) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

/// `surface.launch` — 빈 셸 칸에서 `cwd` 로 옮겨 `command`(POSIX 셸 꼴)를 띄운다. 줄은 **받는 칸 셸** 문법으로
/// 여기서 짓는다: 부른 쪽이 다른 기기·다른 OS 여도(맥 → Windows cmd 칸) 받는 쪽만 자기 셸을 안다.
/// `prompt` 는 codex 첫 입력 — cmd·PowerShell 칸은 명령줄로 못 넘겨 셰임 폴더에 적고 그 경로를 넘긴다.
fn surface_launch(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    use crate::shell_line::{launch_line, ShellKind};
    let Some(target) = params.get("surface_id").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) else {
        return param_err(id, "surface.launch requires `surface_id`");
    };
    let Some(command) = params.get("command").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty()) else {
        return param_err(id, "surface.launch requires `command`");
    };
    let cwd = params.get("cwd").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
    let prompt = params.get("prompt").and_then(|v| v.as_str()).filter(|s| !s.is_empty());
    let posix = match cwd {
        Some(dir) => ShellKind::Posix.cd_then(dir, command),
        None => command.to_string(),
    };
    if let Some(msg) = claude_boot_into_running_pane(backend, target, &posix) {
        return param_err(id, &msg);
    }
    let shell = backend.pane_shell(target).as_deref().and_then(ShellKind::from_process_name).unwrap_or(ShellKind::Posix);
    let prompt_file = match (shell, prompt) {
        (ShellKind::Cmd | ShellKind::PowerShell, Some(text)) => match write_prompt_file(text) {
            Ok(path) => Some(path),
            Err(e) => return backend_err(id, e),
        },
        _ => None,
    };
    let line = match launch_line(shell, cwd, command, prompt, prompt_file.as_deref()) {
        Ok(line) => line,
        Err(e) => return param_err(id, &e.to_string()),
    };
    match backend.send_text(Some(target), &line) {
        Ok(()) => {
            // 이미 있는 칸에 학생을 다시 띄운 칸이 새 부모다 — 안 적으면 그 학생의 `done` 이 처음 쪼갠 옛 부모에게
            // 간다. 복원 뒤 다른 칸이 같은 칸을 다시 열었을 때 보고가 엉뚱한 칸으로 갔다(2026-11-17).
            if let Some(from) = params.get("from").and_then(|v| v.as_str()).filter(|f| !f.is_empty() && *f != target) {
                backend.remember_spawner(target, from);
            }
            Response::success(id, json!({"ok": true, "shell": shell.name()}))
        }
        Err(e) => {
            if let Some(path) = prompt_file {
                let _ = std::fs::remove_file(path);
            }
            backend_err(id, e)
        }
    }
}

/// codex 첫 입력을 칸 셰임 폴더에 적는다 — 칸의 codex 셰임이 `--kasaterm-prompt-file` 로 읽고 지운다.
fn write_prompt_file(text: &str) -> anyhow::Result<String> {
    use std::sync::atomic::{AtomicU32, Ordering};
    static SEQ: AtomicU32 = AtomicU32::new(0);
    let shim = std::env::var_os("KASATERM_TMUX_SHIM_DIR")
        .ok_or_else(|| anyhow::anyhow!("칸 셰임이 꺼져 있어 codex 첫 입력을 넘길 길이 없어요"))?;
    let dir = std::path::Path::new(&shim).join("prompts");
    std::fs::create_dir_all(&dir)?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let path = dir.join(format!("{}-{stamp}-{}.txt", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
    std::fs::write(&path, text)?;
    Ok(crate::shell_line::plain_path(&path.to_string_lossy()))
}

/// 이미 에이전트가 도는 pane 에 **부팅 커맨드**를 쏘는 것을 막는다.
///
/// 그 pane 의 에이전트는 셸이 아니라 자기 입력창에 그 문자열을 받아 지시로 읽어 버리고,
/// 브리프를 인박스에 미리 넣어 두는 스폰 절차(인박스 선주입 → pane 에서 claude 부팅)를
/// 그대로 쓰면 **아무도 뜨지 않은 이름의 인박스**가 하나 생겨 지시가 조용히 사라진다.
/// 도는 pane 에 말을 거는 정답은 인박스(SendMessage)이고, codex pane 은 tell 뿐이다.
///
/// 거부 사유 문자열을 돌려주고, 보내도 되면 `None`.
fn claude_boot_into_running_pane(
    backend: &dyn Backend,
    target: &str,
    text: &str,
) -> Option<String> {
    if !looks_like_claude_boot(text) {
        return None;
    }
    // board 에 있다 = transcript 가 도는 에이전트가 그 pane 에 있다. 비싼 조회라
    // 부팅 커맨드로 보일 때만 확인한다(대부분의 send 는 여기 오지 않는다).
    let row = backend
        .collab_board()
        .ok()?
        .into_iter()
        .find(|r| r.surface_id == target)?;
    // 줄이 있다는 것만으론 부족하다 — **셸만 있는 pane 도 줄을 갖는다**. 탭이 board 에
    // 들어온 뒤로는 갓 만든 빈 탭이 여기 걸려, 정작 학생을 띄우려는 부팅이 막혔다.
    // 막을 근거는 「이 pane 에 하네스가 실제로 잡혔다」 하나뿐이다.
    row.harness.as_deref()?;
    // codex 는 인박스가 없어 agent_name 이 영영 비므로, 하네스를 알 때는 그걸 먼저
    // 본다 — 안 그러면 닿지도 않는 SendMessage 를 답으로 알려주게 된다.
    let how = match (row.harness.as_deref(), &row.agent_name, &row.team) {
        (Some("codex"), _, _) => "codex 엔 인박스가 없다 — tell 로 보내라".to_string(),
        (_, Some(a), Some(_)) => format!("SendMessage 로 `to: \"{a}\"` 에 보내라"),
        _ => "SendMessage(같은 방 pane) 나 tell(그 밖) 로 보내라".to_string(),
    };
    let who = row.harness.as_deref().unwrap_or("에이전트");
    Some(format!(
        "{target} 에는 이미 {who} 가 돌고 있다 — 부팅 커맨드를 보내면 그 입력창에 \
         텍스트로 박힌다. 새 캐릭터를 띄우려면 빈 pane 을 먼저 만들고, \
         이 pane 에 지시할 거라면 {how}."
    ))
}


/// 에이전트를 **띄우는** 명령처럼 보이는지. 좁게 잡는다 — "claude 가 왜 이래" 같은
/// 평범한 지시문이 걸리면 tell 이 막혀 더 나쁘다. 그래서 실행 형태(`cd … && claude`)
/// 이거나, 줄머리 `claude` + 런처 플래그가 붙은 경우만 본다.
///
/// codex 도 같은 함정이라 같이 본다 — 도는 codex pane 에 `cd … && codex` 를 쏘면
/// 그 codex 가 입력창에 그대로 받아 읽는다(claude 와 판박이).
fn looks_like_claude_boot(text: &str) -> bool {
    const FLAGS: [&str; 8] = [
        "--model",
        "--agent-id",
        "--agent-name",
        "--team-name",
        "--resume",
        "--effort",
        "--dangerously-skip-permissions",
        "--dangerously-bypass-hook-trust",
    ];
    text.lines().any(|line| {
        let l = line
            .trim_matches(|c: char| c.is_control() || c == '~' || c == '[')
            .trim();
        let parts: Vec<&str> = l
            .split("&&")
            .flat_map(|p| p.split(';'))
            .map(str::trim)
            .collect();
        let runs_agent = |p: &str| {
            ["claude", "codex"]
                .iter()
                .any(|a| p == *a || p.starts_with(&format!("{a} ")))
        };
        let bare = |p: &str| p == "claude" || p == "codex";
        // `cd … && claude …` 처럼 이어붙인 명령은 그 자체로 실행이다. 조각이 하나뿐이면
        // 사람이 쓴 문장일 수 있으니 런처 플래그가 붙었을 때만 본다.
        if parts.len() > 1 {
            return parts.iter().any(|p| runs_agent(p));
        }
        parts
            .first()
            .is_some_and(|p| runs_agent(p) && (bare(p) || FLAGS.iter().any(|f| p.contains(f))))
    })
}


fn surface_send_key(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let key = match params.get("key").and_then(|v| v.as_str()) {
        Some(k) => k,
        None => return param_err(id, "surface.send_key requires `key` (string)"),
    };
    let target = params.get("surface_id").and_then(|v| v.as_str());
    match backend.send_key(target, key) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

/// Decode space-separated 2-digit hex (e.g. "1b 5b 41") into bytes — the wire
/// form used by send_raw, mirroring TmuxBackend::send_keys_hex so escapes and
/// control bytes survive the JSON-RPC text channel intact.
fn decode_hex(s: &str) -> Option<Vec<u8>> {
    s.split_whitespace()
        .map(|t| u8::from_str_radix(t, 16).ok())
        .collect()
}

fn surface_send_raw(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let hex = match params.get("hex").and_then(|v| v.as_str()) {
        Some(h) => h,
        None => {
            return param_err(
                id,
                "surface.send_raw requires `hex` (space-separated hex bytes)",
            )
        }
    };
    let bytes = match decode_hex(hex) {
        Some(b) => b,
        None => {
            return param_err(
                id,
                "surface.send_raw: `hex` must be space-separated 2-digit hex",
            )
        }
    };
    let target = params.get("surface_id").and_then(|v| v.as_str());
    match backend.send_raw(target, &bytes) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

fn surface_resize(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let surface_id = match params.get("surface_id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.resize requires `surface_id` (string)"),
    };
    let cols = match params.get("cols").and_then(|v| v.as_u64()) {
        Some(c) => c as u16,
        None => return param_err(id, "surface.resize requires `cols` (number)"),
    };
    let rows = match params.get("rows").and_then(|v| v.as_u64()) {
        Some(r) => r as u16,
        None => return param_err(id, "surface.resize requires `rows` (number)"),
    };
    match backend.resize_surface(surface_id, cols, rows) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

fn surface_scroll(backend: &dyn Backend, id: Value, params: &Value) -> Response {
    let surface_id = match params.get("surface_id").and_then(|v| v.as_str()) {
        Some(s) => s,
        None => return param_err(id, "surface.scroll requires `surface_id` (string)"),
    };
    let lines = match params.get("lines").and_then(|v| v.as_i64()) {
        Some(l) => l as i32,
        None => return param_err(id, "surface.scroll requires `lines` (number)"),
    };
    match backend.scroll_surface(surface_id, lines) {
        Ok(()) => Response::success(id, json!({"ok": true})),
        Err(e) => backend_err(id, e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{Backend, SurfaceInfo, WorkspaceInfo};
    use std::sync::Mutex;

    #[test]
    fn restore_guard_precedes_mutations_but_readonly_requests_stay_available() {
        let backend = FakeBackend { restoring:true, ..Default::default() };
        for method in ["surface.send_text", "window.new", "surface.new_tab", "collab.tell", "collab.act"] {
            let response = dispatch(&backend, Request {id:json!(1),method:method.into(),params:json!({"text":"do not send"})});
            assert!(!response.ok);
            assert!(response.error.unwrap().message.contains("app_restoring"));
        }
        assert!(backend.sent_text.lock().unwrap().is_empty());
        for method in ["system.ping", "surface.list"] {
            assert!(dispatch(&backend, Request {id:json!(1),method:method.into(),params:json!({})}).ok);
        }
    }

    /// Fake backend that records calls and returns canned answers.
    /// Single-pane behavior matches what kasaterm-sugarloaf-cli will
    /// expose in its first Backend impl.
    #[derive(Default)]
    struct FakeBackend {
        restoring: bool,
        closed_windows: Mutex<Vec<(usize, Vec<Value>)>>,
        checked_closes: Mutex<Vec<Value>>,
        sent_text: Mutex<Vec<(Option<String>, String)>>,
        sent_keys: Mutex<Vec<(Option<String>, String)>>,
        resized: Mutex<Vec<(Vec<u8>, f32)>>,
        // 거울이 보낸 분할선 — (쌍들, 비율, 축).
        ratio_between: Mutex<Vec<(Vec<(String, String)>, f32, Option<SeamAxis>)>>,
        // tell 기록(log_agent_tell)의 slug 소스 — 테스트가 스크래치 경로를 지정해
        // 실제 방 slug 를 오염시키지 않게 한다. None 이면 trait 기본(None)과 동일.
        cwd: Option<std::path::PathBuf>,
        // claude 가 도는 pane 들 — 부팅 커맨드 가드가 이걸 보고 판정한다.
        board: Vec<crate::backend::PaneActivity>,
        // 완료 보고 기록 — surface.done 이 outcome 검증을 통과했을 때만 쌓인다.
        done: Mutex<Vec<(String, String, String)>>,
        // 소환 관계 기록 — (아이 칸, 부른 칸).
        spawners: Mutex<Vec<(String, String)>>,
        // 나쵸 인박스 보고 — 디스크 대신 여기 쌓는다(검증은 실물 build 를 그대로 탄다).
        // 세션이 받아 갈 쪽지 본문과, 앱에 알려진 턴 경계.
        waiting_tell: Mutex<Option<String>>,
        turns: Mutex<Vec<String>>,
    }

    impl Backend for FakeBackend {
        fn turn(&self, _surface_id: &str, phase: &str, _permission_mode: &str) -> anyhow::Result<()> {
            self.turns.lock().unwrap().push(phase.into());
            Ok(())
        }
        fn tell_take(&self, _surface_id: &str, _via: &str) -> anyhow::Result<Option<Value>> {
            Ok(self.waiting_tell.lock().unwrap().take().map(|body| json!({"message_id": "kt1.1.0", "body": body})))
        }
        fn prepare_action(&self) -> anyhow::Result<()> {
            anyhow::ensure!(!self.restoring, "app_restoring: no action performed");
            Ok(())
        }
        fn close_checked(&self, request: &Value) -> anyhow::Result<Value> {
            self.checked_closes.lock().unwrap().push(request.clone());
            Ok(json!({"closed":true}))
        }
        fn close_window_checked(&self, idx: usize, keys: Vec<Value>) -> anyhow::Result<()> {
            self.closed_windows.lock().unwrap().push((idx, keys));
            Ok(())
        }
        fn active_cwd(&self) -> Option<std::path::PathBuf> {
            self.cwd.clone()
        }
        fn list_workspaces(&self) -> anyhow::Result<Vec<WorkspaceInfo>> {
            Ok(vec![WorkspaceInfo {
                id: "ws-1".into(),
                name: "main".into(),
            }])
        }
        fn current_workspace(&self) -> anyhow::Result<Option<WorkspaceInfo>> {
            Ok(Some(WorkspaceInfo {
                id: "ws-1".into(),
                name: "main".into(),
            }))
        }
        fn list_surfaces(&self) -> anyhow::Result<Vec<SurfaceInfo>> {
            Ok(vec![SurfaceInfo {
                id: "surf-1".into(),
                workspace_id: "ws-1".into(),
                title: None,
                cwd: None,
                character: None,
            }])
        }
        fn focus_surface(&self, _surface_id: &str) -> anyhow::Result<()> {
            Ok(())
        }
        fn collab_board(&self) -> anyhow::Result<Vec<crate::backend::PaneActivity>> {
            Ok(self.board.clone())
        }
        fn split_surface(
            &self,
            _direction: SplitDirection,
            _focus: bool,
            _from: Option<&str>,
        ) -> anyhow::Result<SurfaceInfo> {
            Ok(SurfaceInfo {
                id: "surf-2".into(),
                workspace_id: "ws-1".into(),
                title: None,
                cwd: None,
                character: None,
            })
        }
        fn send_text(&self, surface: Option<&str>, text: &str) -> anyhow::Result<()> {
            self.sent_text
                .lock()
                .unwrap()
                .push((surface.map(String::from), text.into()));
            Ok(())
        }
        fn send_key(&self, surface: Option<&str>, key: &str) -> anyhow::Result<()> {
            self.sent_keys
                .lock()
                .unwrap()
                .push((surface.map(String::from), key.into()));
            Ok(())
        }
        fn resize_divider(&self, path: &[u8], ratio: f32) -> anyhow::Result<()> {
            self.resized.lock().unwrap().push((path.to_vec(), ratio));
            Ok(())
        }
        fn set_ratio_between(&self, pairs: &[(String, String)], ratio: f32, axis: Option<SeamAxis>) -> anyhow::Result<()> {
            self.ratio_between.lock().unwrap().push((pairs.to_vec(), ratio, axis));
            Ok(())
        }
        fn pane_done(&self, surface_id: &str, outcome: &str, summary: &str) -> anyhow::Result<()> {
            self.done.lock().unwrap().push((
                surface_id.to_string(),
                outcome.to_string(),
                summary.to_string(),
            ));
            Ok(())
        }
        fn remember_spawner(&self, child: &str, parent: &str) {
            self.spawners.lock().unwrap().push((child.to_string(), parent.to_string()));
        }
    }

    #[test]
    fn a_waiting_tell_is_taken_between_tools_and_keeps_the_turn_going_at_its_end() {
        let backend = FakeBackend::default();
        let turn = |phase: &str| dispatch(&backend, Request { id: json!(1), method: "surface.turn".into(),
            params: json!({"surface_id": "%1", "phase": phase}) });
        *backend.waiting_tell.lock().unwrap() = Some("⟦아로나⟧ 하나".into());
        assert_eq!(turn("tool").result.unwrap()["tell"]["body"], "⟦아로나⟧ 하나");
        assert!(turn("tool").result.unwrap().get("tell").is_none());
        *backend.waiting_tell.lock().unwrap() = Some("⟦아로나⟧ 둘".into());
        assert_eq!(turn("end").result.unwrap()["tell"]["body"], "⟦아로나⟧ 둘");
        assert!(backend.turns.lock().unwrap().is_empty(), "받아 간 차례는 끝나지 않는다·도구 사이는 턴 경계가 아니다");
        assert!(turn("end").ok);
        assert_eq!(*backend.turns.lock().unwrap(), vec!["end".to_string()]);
    }

    #[test]
    fn launching_into_a_pane_makes_the_caller_its_new_parent() {
        let backend = FakeBackend::default();
        let launch = |params: Value| dispatch(&backend, req("surface.launch", params));
        assert!(launch(json!({"surface_id": "%9", "command": "claude", "from": "%2"})).ok);
        assert_eq!(*backend.spawners.lock().unwrap(), vec![("%9".to_string(), "%2".to_string())]);
        assert!(launch(json!({"surface_id": "%9", "command": "claude"})).ok, "부른 칸을 모르면 기록은 그대로");
        assert!(launch(json!({"surface_id": "%9", "command": "claude", "from": "%9"})).ok, "제 칸에 띄운 것은 부모가 아니다");
        assert_eq!(backend.spawners.lock().unwrap().len(), 1);
    }

    fn req(method: &str, params: Value) -> Request {
        Request {
            id: json!("test-id"),
            method: method.into(),
            params,
        }
    }

    #[test]
    fn checked_window_close_rejects_missing_identity_without_calling_backend() {
        let backend = FakeBackend::default();
        for params in [json!({"idx": 2}), json!({"idx": 2,"addresses": []}),
            json!({"idx": 2,"addresses": [{"surface_key":"key"}]}), json!({"idx": 2,"addresses": [3]})] {
            assert!(!dispatch(&backend, req("window.close_checked", params)).ok);
        }
        assert!(backend.closed_windows.lock().unwrap().is_empty());
        let address = json!({"machine_id":"source", "surface_id":"%4", "surface_key":"original",
            "session_id":"conversation", "instance_id":"process"});
        assert!(dispatch(&backend, req("window.close_checked", json!({
            "idx": 2, "addresses": [address],
        }))).ok);
        assert_eq!(*backend.closed_windows.lock().unwrap(), vec![(2, vec![address])]);
    }

    #[test]
    fn idle_close_cannot_disable_the_source_guard() {
        let backend = FakeBackend::default();
        for params in [Value::Null, json!([]), json!("pane")] {
            assert!(!dispatch(&backend, req("surface.close_idle_checked", params)).ok);
        }
        assert!(backend.checked_closes.lock().unwrap().is_empty());
        assert!(dispatch(&backend, req("surface.close_idle_checked", json!({"idle_only":false,"kind":"pane"}))).ok);
        assert_eq!(*backend.checked_closes.lock().unwrap(), vec![json!({"idle_only":true,"kind":"pane"})]);
    }

    #[test]
    fn ping_returns_pong_without_touching_backend() {
        let backend = FakeBackend::default();
        let r = dispatch(&backend, req("system.ping", json!({})));
        assert!(r.ok);
        assert_eq!(r.result.unwrap(), json!({"pong": true}));
    }

    #[test]
    fn capabilities_lists_implemented_methods() {
        let backend = FakeBackend::default();
        let r = dispatch(&backend, req("system.capabilities", json!({})));
        let methods = r.result.unwrap()["methods"].as_array().unwrap().clone();
        assert!(methods.iter().any(|m| m == "surface.split"));
        assert!(methods.iter().any(|m| m == "system.ping"));
        assert!(methods.iter().any(|m| m == "surface.resize_divider"));
    }

    #[test]
    fn set_ratio_between_takes_many_pairs_with_an_axis_and_still_the_old_single_pair() {
        let backend = FakeBackend::default();
        let r = dispatch(&backend, req("surface.set_ratio_between", json!({
            "pairs": [["%1", "%2"], ["%3", "%4"]], "ratio": 0.3, "dir": "Horizontal",
            "a": "%1", "b": "%2",
        })));
        assert!(r.ok, "{:?}", r.error);
        let r = dispatch(&backend, req("surface.set_ratio_between", json!({"a": "%7", "b": "%8", "ratio": 0.6})));
        assert!(r.ok, "{:?}", r.error);
        let calls = backend.ratio_between.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, vec![("%1".to_string(), "%2".to_string()), ("%3".to_string(), "%4".to_string())]);
        assert_eq!(calls[0].2, Some(SeamAxis::Horizontal), "축 이름은 대소문자를 안 가린다");
        assert_eq!(calls[1].0, vec![("%7".to_string(), "%8".to_string())]);
        assert_eq!(calls[1].2, None);
        drop(calls);
        let bad = dispatch(&backend, req("surface.set_ratio_between", json!({"pairs": [["%1"]], "ratio": 0.3})));
        assert!(!bad.ok, "짝이 안 맞는 쌍은 거절");
        let bad = dispatch(&backend, req("surface.set_ratio_between", json!({"a": "%1", "b": "%2", "ratio": 0.3, "dir": "diagonal"})));
        assert!(!bad.ok, "모르는 축은 거절");
        assert_eq!(backend.ratio_between.lock().unwrap().len(), 2);
    }

    #[test]
    fn resize_divider_forwards_path_and_ratio() {
        let backend = FakeBackend::default();
        let r = dispatch(
            &backend,
            req(
                "surface.resize_divider",
                json!({"path": [1, 0], "ratio": 0.3}),
            ),
        );
        assert!(r.ok);
        let calls = backend.resized.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, vec![1u8, 0]);
        assert!((calls[0].1 - 0.3).abs() < 1e-6);
    }

    #[test]
    fn resize_divider_requires_path_and_ratio() {
        let backend = FakeBackend::default();
        let no_path = dispatch(
            &backend,
            req("surface.resize_divider", json!({"ratio": 0.3})),
        );
        assert!(!no_path.ok);
        let no_ratio = dispatch(
            &backend,
            req("surface.resize_divider", json!({"path": [0]})),
        );
        assert!(!no_ratio.ok);
        // A malformed call must never reach the backend.
        assert!(backend.resized.lock().unwrap().is_empty());
    }

    #[test]
    fn unknown_method_returns_method_not_found() {
        let backend = FakeBackend::default();
        let r = dispatch(&backend, req("nope.does_not_exist", json!({})));
        assert!(!r.ok);
        assert_eq!(r.error.unwrap().code, codes::METHOD_NOT_FOUND);
    }

    #[test]
    fn split_validates_direction_value() {
        let backend = FakeBackend::default();
        let r = dispatch(
            &backend,
            req("surface.split", json!({"direction": "sideways"})),
        );
        assert!(!r.ok);
        assert_eq!(r.error.unwrap().code, codes::INVALID_PARAMS);
    }

    #[test]
    fn split_with_valid_direction_returns_new_surface() {
        let backend = FakeBackend::default();
        let r = dispatch(
            &backend,
            req("surface.split", json!({"direction": "right"})),
        );
        assert!(r.ok);
        assert_eq!(r.result.unwrap()["surface"]["id"], json!("surf-2"),);
    }

    #[test]
    fn send_text_targets_specific_surface_when_provided() {
        let backend = FakeBackend::default();
        let r = dispatch(
            &backend,
            req(
                "surface.send_text",
                json!({"surface_id": "surf-1", "text": "echo hi\n"}),
            ),
        );
        assert!(r.ok);
        let sent = backend.sent_text.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].0.as_deref(), Some("surf-1"));
        assert_eq!(sent[0].1, "echo hi\n");
    }

    #[test]
    fn send_text_defaults_to_focused_when_no_surface_id() {
        let backend = FakeBackend::default();
        let r = dispatch(&backend, req("surface.send_text", json!({"text": "x"})));
        assert!(r.ok);
        let sent = backend.sent_text.lock().unwrap();
        assert_eq!(sent[0].0, None, "absent surface_id means focused pane");
    }

    #[test]
    fn send_text_rejects_missing_text_field() {
        let backend = FakeBackend::default();
        let r = dispatch(&backend, req("surface.send_text", json!({})));
        assert!(!r.ok);
        assert_eq!(r.error.unwrap().code, codes::INVALID_PARAMS);
    }

    #[test]
    fn legacy_tell_metadata_never_uses_unchecked_input() {
        let backend = FakeBackend::default();
        let result = dispatch(&backend,req("surface.send_text",json!({
            "surface_id":"%1","from_pane":"%2","plain":"hello","text":"\u{15}hello\r"})));
        assert!(!result.ok);
        assert!(backend.sent_text.lock().unwrap().is_empty());
    }


    #[test]
    fn send_text_without_tell_meta_logs_nothing() {
        let fake_cwd = std::env::temp_dir().join(format!("kasa-tell-none-{}", std::process::id()));
        let backend = FakeBackend {
            cwd: Some(fake_cwd.clone()),
            ..Default::default()
        };
        let r = dispatch(
            &backend,
            req(
                "surface.send_text",
                json!({"surface_id": "surf-1", "text": "plain send"}),
            ),
        );
        assert!(r.ok);
        let slug: String = fake_cwd
            .to_string_lossy()
            .chars()
            .map(|c| if c == '/' || c == '.' { '-' } else { c })
            .collect();
        let path = crate::collab_root().join(&slug).join("messages.jsonl");
        assert!(
            !path.exists(),
            "메타 없는 send_text 는 기록을 남기지 않는다"
        );
    }

    #[test]
    fn claude_boot_signature_is_narrow() {
        // 실행 형태 — 막아야 한다.
        assert!(looks_like_claude_boot("cd /repo && claude"));
        assert!(looks_like_claude_boot(
            "cd /repo && claude --model 'claude-opus-5[1m]'"
        ));
        assert!(looks_like_claude_boot("claude --resume abc123"));
        assert!(looks_like_claude_boot("claude"));
        // 사람이 쓴 지시문 — tell 이 막히면 안 된다.
        assert!(!looks_like_claude_boot("claude 코드 좀 봐줘"));
        assert!(!looks_like_claude_boot("claude 가 왜 이래?"));
        assert!(!looks_like_claude_boot("이거 claude --model 로 띄웠었나?"));
    }

    /// codex 도 같은 함정이다 — 도는 codex pane 에 부팅 커맨드를 쏘면 그 codex 의
    /// 입력창에 텍스트로 박힌다. claude 판정만 있던 시절엔 그냥 통과했다.
    #[test]
    fn codex_boot_is_caught_too() {
        assert!(looks_like_claude_boot("cd /repo && codex"));
        assert!(looks_like_claude_boot(
            "codex --dangerously-bypass-hook-trust"
        ));
        assert!(looks_like_claude_boot("codex"));
        // 좁기는 claude 와 똑같이 — 사람이 쓴 문장은 통과시킨다.
        assert!(!looks_like_claude_boot("codex 가 왜 이래?"));
        assert!(!looks_like_claude_boot("codex 로 한번 띄워봐"));
    }

    /// codex pane 은 인박스가 없어 `agent_name` 이 영영 빈다 — 그때 SendMessage 를
    /// 답으로 알려주면 부른 쪽이 닿지도 않는 곳에 쏘고 기다린다.
    #[test]
    fn codex_pane_is_told_to_use_tell_not_sendmessage() {
        let backend = FakeBackend {
            board: vec![crate::backend::PaneActivity {
                surface_id: "surf-9".into(),
                harness: Some("codex".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let r = dispatch(
            &backend,
            req(
                "surface.send_text",
                json!({"surface_id": "surf-9", "text": "cd /repo && codex\n"}),
            ),
        );
        assert!(!r.ok);
        let msg = r.error.unwrap().message;
        assert!(msg.contains("tell"), "tell 을 답으로 줘야 한다: {msg}");
        assert!(
            !msg.contains("SendMessage"),
            "codex 엔 인박스가 없다: {msg}"
        );
        assert!(
            msg.contains("codex"),
            "무엇이 돌고 있는지 밝혀야 한다: {msg}"
        );
        assert!(
            backend.sent_text.lock().unwrap().is_empty(),
            "거부했으면 보내지 않는다"
        );
    }

    #[test]
    fn legacy_force_cannot_bypass_safe_tell_backend() {
        let backend = FakeBackend::default();
        let result = dispatch(&backend,req("surface.send_text",json!({
            "surface_id":"%1","from_pane":"%2","plain":"hello","text":"hello\r","force":true})));
        assert!(!result.ok);
        assert!(backend.sent_text.lock().unwrap().is_empty());
    }

    #[test]
    fn safe_tell_requires_supported_receiver() {
        let backend = FakeBackend::default();
        for method in ["collab.tell","collab.tell_status"] {
            assert!(!dispatch(&backend,req(method,json!({}))).ok);
        }
        assert!(backend.sent_text.lock().unwrap().is_empty());
    }


    /// done 의 outcome 은 두 값뿐 — status 칸에서 겪은 "free text 라더니 소비부는
    /// 정확 일치" 함정을 서버 입구에서 막는다. 통과한 보고만 backend 에 닿는다.
    #[test]
    fn surface_done_gates_outcome_to_two_values() {
        let backend = FakeBackend::default();
        let r = dispatch(
            &backend,
            req(
                "surface.done",
                json!({"surface_id": "surf-1", "outcome": "거의 다 됨", "summary": "x"}),
            ),
        );
        assert!(!r.ok);
        assert!(
            r.error.unwrap().message.contains("succeeded"),
            "고칠 값을 알려줘야 한다"
        );
        assert!(
            backend.done.lock().unwrap().is_empty(),
            "거부했으면 기록하지 않는다"
        );

        let r = dispatch(
            &backend,
            req(
                "surface.done",
                json!({"surface_id": "surf-1", "outcome": "failed", "summary": "빌드 깨짐"}),
            ),
        );
        assert!(r.ok);
        assert_eq!(
            backend.done.lock().unwrap().as_slice(),
            &[(
                "surf-1".to_string(),
                "failed".to_string(),
                "빌드 깨짐".to_string()
            )]
        );
    }

    #[test]
    fn boot_command_into_running_pane_is_refused() {
        let backend = FakeBackend {
            board: vec![crate::backend::PaneActivity {
                surface_id: "surf-1".into(),
                agent_name: Some("prana-p5".into()),
                team: Some("kt-x".into()),
                // 막는 근거는 「이 pane 에 하네스가 실제로 잡혔다」 하나다(a9acb69) —
                // 줄이 있다는 것만으론 셸뿐인 빈 탭까지 막혀 정작 학생을 못 띄웠다.
                harness: Some("claude".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let r = dispatch(
            &backend,
            req(
                "surface.send_text",
                json!({"surface_id": "surf-1", "text": "cd /repo && claude --model opus\n"}),
            ),
        );
        assert!(!r.ok);
        // 무엇을 대신 쓸지까지 알려줘야 부른 쪽이 고칠 수 있다.
        assert!(r.error.unwrap().message.contains("prana-p5"));
        assert!(
            backend.sent_text.lock().unwrap().is_empty(),
            "거부했으면 보내지 않는다"
        );
    }

    #[test]
    fn boot_command_into_shell_only_pane_passes() {
        // board 에 없다 = claude 가 아직 없다. 새 학생을 띄우는 정상 경로다.
        let backend = FakeBackend::default();
        let r = dispatch(
            &backend,
            req(
                "surface.send_text",
                json!({"surface_id": "surf-9", "text": "cd /repo && claude --model opus\n"}),
            ),
        );
        assert!(r.ok);
        assert_eq!(backend.sent_text.lock().unwrap().len(), 1);
    }

    #[test]
    fn focus_rejects_missing_surface_id() {
        let backend = FakeBackend::default();
        let r = dispatch(&backend, req("surface.focus", json!({})));
        assert!(!r.ok);
        assert_eq!(r.error.unwrap().code, codes::INVALID_PARAMS);
    }
}
