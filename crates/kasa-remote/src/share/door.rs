//! 폰 앱이 묻는 말 가운데 링크로 답해도 되는 것만 고른다. 여기 적힌 창구 밖은 모두 404 다 — 새로 생기는 창구가 저절로 열리지 않는다.
//!
//! 앱이 보낸 주소를 그대로 넘기지 않는다. 이름과 값을 하나씩 확인해 이 컴퓨터 안 주소를 새로 짓는다.

use std::collections::HashMap;

use serde_json::{json, Value};

/// 이 연결이 지금 할 수 있는 일.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct Allow {
    /// 대화에 답하기.
    pub reply: bool,
    /// 셸 입력과 승인.
    pub touch: bool,
}

#[derive(Debug, serde::Deserialize)]
pub(super) struct Ask {
    #[serde(default)]
    pub method: String,
    pub path: String,
    #[serde(default)]
    pub query: HashMap<String, String>,
}

/// 물음을 어떻게 풀까.
#[derive(Debug, PartialEq)]
pub(super) enum Plan {
    /// 여기서 바로 답한다.
    Say(Value),
    /// 이 컴퓨터 안 창구에 묻는다. `pane` 이 있으면 답을 넘기기 직전에 그 칸이 아직 범위 안인지 한 번 더 본다.
    Get { path: String, query: Vec<(String, String)>, pane: Option<String> },
    Post { path: &'static str, body: Value, pane: String },
    /// 배치도는 받아서 걸러야 한다.
    Windows,
    Refuse,
}

/// 칸 하나를 읽는 창구 — (이름, 칸이 적히는 자리, 넘겨도 되는 값).
const PANE_READS: &[(&str, &str, &[&str])] = &[
    ("transcript-raw", "surface", &["offset", "source", "pictures", "wait_ms"]),
    ("transcript-picture", "surface", &["source", "at", "n"]),
    ("conversation-archive", "surface", &["page", "before", "offset", "source"]),
    ("term/mod-live", "surface", &["seq", "wait_ms"]),
    ("term/pane-info", "pane", &["schema", "surface_key", "since", "wait_ms"]),
    ("term/blocks", "pane", &["have", "since", "block", "wait"]),
    ("term/grid-image", "pane", &["id"]),
];

/// 칸과 상관없는 그림과 색. 대화 속 그림의 번호는 무작위 64비트라 볼 수 있는 대화에서만 알 수 있다.
const PLAIN_READS: &[(&str, &[&str])] = &[
    ("term/changes", &["since", "wait"]),
    ("design-tokens", &[]),
    ("character-sprite", &["slug", "motion", "theme"]),
    ("term/inline-media", &["id"]),
    ("term/inline-media/poster", &["id"]),
    ("term/inline-media/page", &["id", "n", "edge"]),
    ("term/inline-media/file", &["id", "offset", "len"]),
];

fn picked(query: &HashMap<String, String>, names: &[&str]) -> Vec<(String, String)> {
    names.iter().filter_map(|name| Some(((*name).to_owned(), query.get(*name)?.clone()))).collect()
}

pub(super) fn pane<'a>(rows: &'a [Value], id: &str) -> Option<&'a Value> {
    rows.iter().find(|row| row["id"].as_str() == Some(id))
}

pub(super) fn plan(ask: &Ask, body: &[u8], rows: &[Value], allow: Allow) -> Plan {
    let path = ask.path.trim_start_matches('/');
    if ask.method.eq_ignore_ascii_case("POST") { return post(path, body, rows, allow); }
    if !ask.method.is_empty() && !ask.method.eq_ignore_ascii_case("GET") { return Plan::Refuse; }
    match path {
        "term/panes" => return Plan::Say(json!(rows)),
        "windows" => return Plan::Windows,
        "sessions" => return Plan::Say(super::scope::labels(rows)),
        "machines" => return Plan::Say(json!({ "machines": [] })),
        "mobile/me" => return Plan::Say(json!({ "name": "", "owner": false, "machine": kasa_device::machines::self_label() })),
        "version" => return Plan::Say(json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") })),
        _ => {}
    }
    if let Some((name, at, names)) = PANE_READS.iter().find(|(name, ..)| *name == path) {
        let Some(id) = ask.query.get(*at).filter(|id| pane(rows, id).is_some()) else { return Plan::Refuse };
        let mut query = picked(&ask.query, names);
        query.push(((*at).to_owned(), id.clone()));
        return Plan::Get { path: (*name).to_owned(), query, pane: Some(id.clone()) };
    }
    if let Some((name, names)) = PLAIN_READS.iter().find(|(name, _)| *name == path) {
        return Plan::Get { path: (*name).to_owned(), query: picked(&ask.query, names), pane: None };
    }
    if let Some(face) = path.strip_prefix("term/avatar/").and_then(|name| name.strip_suffix(".png")) {
        let plain = !face.is_empty() && face.len() <= 80 && face.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'));
        if plain { return Plan::Get { path: format!("term/avatar/{face}.png"), query: Vec::new(), pane: None }; }
    }
    Plan::Refuse
}

fn post(path: &str, body: &[u8], rows: &[Value], allow: Allow) -> Plan {
    let said: Value = serde_json::from_slice(body).unwrap_or_default();
    let Some((id, row)) = said["surface"].as_str().and_then(|id| Some((id, pane(rows, id)?))) else { return Plan::Refuse };
    // 에이전트 없는 칸에 보낸 글은 답이 아니라 셸 명령이다.
    let reply = allow.touch || allow.reply && row["harness"].as_str().is_some_and(|harness| !harness.is_empty());
    let copy = |names: &[&str]| names.iter().filter(|name| !said[**name].is_null()).map(|name| ((*name).to_owned(), said[*name].clone())).collect::<serde_json::Map<_, _>>();
    let (path, mut body) = match path {
        "term/chat-send" if reply => ("term/chat-send", copy(&["text", "message_id"])),
        "term/mod-decide" if allow.touch => ("term/mod-decide", copy(&["session", "id", "decision", "message"])),
        _ => return Plan::Refuse,
    };
    // 어디서 온 말인지는 폰이 정하지 않는다.
    body.insert(if path == "term/chat-send" { "from" } else { "by" }.into(), json!("phone"));
    body.insert("surface".into(), json!(id));
    Plan::Post { path, body: Value::Object(body), pane: id.to_owned() }
}

/// 화면 소켓으로 폰이 보낸 말 가운데 넘길 것. 크기를 바꾸는 말은 셸 입력을 허락했을 때만 — 보는 사람이 원본 칸을 줄이면 안 된다.
pub(super) fn says(text: &str, allow: Allow) -> bool {
    let kind = serde_json::from_str::<Value>(text).ok().and_then(|v| v["t"].as_str().map(str::to_owned));
    match kind.as_deref() {
        Some("history" | "view") => true,
        Some("viewport") => allow.touch,
        _ => false,
    }
}

/// 첫 악수에서 「크기를 쥘 수 있다」를 지운다 — 앱이 안 되는 크기 잡기를 되풀이하지 않게.
pub(super) fn without_hold(text: String, allow: Allow) -> String {
    if allow.touch || !text.contains("\"viewport_latest\"") { return text; }
    let Ok(mut said) = serde_json::from_str::<Value>(&text) else { return text };
    if let Some(can) = said["capabilities"].as_object_mut() {
        can.remove("viewport_latest");
        can.remove("mirror_viewport");
    }
    said.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(method: &str, path: &str, query: &[(&str, &str)]) -> Ask {
        Ask { method: method.into(), path: path.into(), query: query.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect() }
    }
    fn rows() -> Vec<Value> { vec![json!({ "id": "%1", "surface_key": "a", "window": 0, "room_label": "방", "harness": "claude" }), json!({ "id": "%9", "surface_key": "s", "harness": null })] }
    fn get(path: &str, query: &[(&str, &str)]) -> Plan { plan(&ask("GET", path, query), b"", &rows(), Allow { reply: true, touch: true }) }

    #[test]
    fn everything_not_listed_is_refused() {
        for path in ["settings/values", "settings/action", "cmd", "send", "term/file", "term/tree", "term/notes", "term/path", "net/tcp", "shell/run", "shell/log",
            "vault/list", "claude-identity", "claude-accounts/logins", "browser", "paste-image", "attach-file", "term/push-token", "p/%1/v1/messages",
            "term/panes/", "../settings/values", "term/avatar/../../settings/values", "term/avatar/a%2Fb.png", "term/inline-media/../file", "m/x/term/panes", ""] {
            assert_eq!(get(path, &[("surface", "%1"), ("pane", "%1"), ("path", "/etc/passwd")]), Plan::Refuse, "{path}");
        }
        for method in ["PUT", "DELETE", "PATCH", "HEAD", "CONNECT"] {
            assert_eq!(plan(&ask(method, "term/panes", &[]), b"", &rows(), Allow::default()), Plan::Refuse, "{method}");
        }
    }

    #[test]
    fn a_pane_outside_the_link_is_refused_however_it_is_named() {
        for (path, at, _) in PANE_READS {
            assert!(matches!(get(path, &[(at, "%1")]), Plan::Get { pane: Some(p), .. } if p == "%1"), "{path}");
            for id in ["%2", "%1 ", "1", "", "%251", "%1&surface=%2"] { assert_eq!(get(path, &[(at, id)]), Plan::Refuse, "{path} {id}"); }
            assert_eq!(get(path, &[]), Plan::Refuse, "{path}");
        }
    }

    #[test]
    fn only_known_values_go_along() {
        let Plan::Get { query, .. } = get("transcript-raw", &[("surface", "%1"), ("offset", "5"), ("path", "/etc/passwd"), ("t", "x")]) else { panic!() };
        let mut names: Vec<_> = query.iter().map(|(name, _)| name.as_str()).collect();
        names.sort();
        assert_eq!(names, ["offset", "surface"]);
    }

    #[test]
    fn answering_and_touching_are_separate_permissions() {
        let send = |allow, body: &str| plan(&ask("POST", "term/chat-send", &[]), body.as_bytes(), &rows(), allow);
        let (none, reply, touch) = (Allow::default(), Allow { reply: true, touch: false }, Allow { reply: false, touch: true });
        let body = r#"{"surface":"%1","text":"안녕","message_id":"m","from":"회사 맥북","policy":"force"}"#;
        assert_eq!(send(none, body), Plan::Refuse);
        let shell = r#"{"surface":"%9","text":"rm -rf ~"}"#;
        assert_eq!(send(reply, shell), Plan::Refuse, "답하기만 켠 폰이 셸 명령을 돌렸다");
        assert!(matches!(send(touch, shell), Plan::Post { .. }));
        assert_eq!(send(reply, body), Plan::Post { path: "term/chat-send", body: json!({ "surface": "%1", "text": "안녕", "message_id": "m", "from": "phone" }), pane: "%1".into() });
        assert_eq!(send(reply, r#"{"surface":"%2","text":"안녕"}"#), Plan::Refuse);
        let decide = |allow| plan(&ask("POST", "term/mod-decide", &[]), br#"{"surface":"%1","id":"1","decision":"allow","by":"desktop"}"#, &rows(), allow);
        assert_eq!(decide(reply), Plan::Refuse);
        assert!(matches!(decide(touch), Plan::Post { body, .. } if body["by"] == "phone"));
    }

    #[test]
    fn a_viewer_cannot_type_resize_or_kill() {
        let (view, touch) = (Allow { reply: true, touch: false }, Allow { reply: true, touch: true });
        for text in [r#"{"t":"history","rows":3}"#, r#"{"t":"view","cols":50}"#] { assert!(says(text, view), "{text}"); }
        for text in [r#"{"t":"resize","force":true,"cols":20,"rows":5}"#, r#"{"t":"kill"}"#, r#"{"t":"new"}"#, "rm", ""] {
            assert!(!says(text, view) && !says(text, touch), "{text}");
        }
        assert!(!says(r#"{"t":"viewport","op":"acquire"}"#, view) && says(r#"{"t":"viewport","op":"acquire"}"#, touch));
        let hello = r#"{"t":"size","capabilities":{"mirror_viewport":1,"viewport_latest":1}}"#;
        assert!(!without_hold(hello.into(), view).contains("viewport"));
        assert!(without_hold(hello.into(), touch).contains("viewport_latest"));
    }
}
