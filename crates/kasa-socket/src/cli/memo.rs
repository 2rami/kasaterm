//! `kasaterm-cli memo` — 화면에 붙여 두는 메모를 캐릭터가 읽고 쓴다(docs/memo.md).

use anyhow::{Result, anyhow};
use serde_json::{Value, json};

const USAGE: &str = "memo [list [--done]] · memo add <글> [--at 시각|--leave] [--color 색] · memo edit <번호> [글] [--at 시각|off|--leave] [--color 색] · memo done <번호> [--undo] · memo rm <번호>";

pub(super) fn params(args: &[String]) -> Result<(&'static str, Value)> {
    let mut params = json!({});
    let mut words: Vec<&str> = Vec::new();
    let mut rest = args.iter().map(String::as_str);
    while let Some(arg) = rest.next() {
        match arg {
            "--at" | "--color" => params[&arg[2..]] = rest.next().ok_or_else(|| anyhow!("{arg} 뒤에 값이 필요해요"))?.into(),
            "--leave" | "--done" | "--undo" => params[&arg[2..]] = true.into(),
            "--json" => {}
            "--" => words.extend(rest.by_ref()),
            flag if flag.starts_with("--") => return Err(anyhow!("{flag} 는 몰라요 — {USAGE}")),
            word => words.push(word),
        }
    }
    let (op, words) = words.split_first().map_or(("list", &[][..]), |(op, words)| (*op, words));
    if op == "list" && words.is_empty() {
        return Ok(("memo.list", params));
    }
    if op == "add" {
        params["text"] = words.join(" ").into();
        return Ok(("memo.add", params));
    }
    let method = match op {
        "edit" => "memo.edit",
        "done" => "memo.done",
        "rm" => "memo.remove",
        _ => return Err(anyhow!("{USAGE}")),
    };
    let (id, words) = words.split_first().ok_or_else(|| anyhow!("{USAGE}"))?;
    params["id"] = id.trim_start_matches('#').parse::<u64>().map_err(|_| anyhow!("「{id}」 은 메모 번호가 아니에요 — memo 로 번호를 보세요"))?.into();
    match (op, words.is_empty()) {
        ("edit", false) => params["text"] = words.join(" ").into(),
        (_, false) => return Err(anyhow!("{USAGE}")),
        _ => {}
    }
    Ok((method, params))
}

fn line(memo: &Value) -> String {
    let mut facts: Vec<String> = Vec::new();
    if let Some(alarm) = memo["alarm"].as_str() {
        facts.push(format!("알림 {alarm}{}", if memo["rung"] == true { "(알렸음)" } else { "" }));
    }
    facts.push(format!("{} 씀 {}", memo["author"].as_str().unwrap_or("사용자"), memo["created"].as_str().unwrap_or("")));
    if memo["done"] == true { facts.push("끝냄".into()) } else if memo["open"] == false { facts.push("닫아 둠".into()) }
    let text = memo["text"].as_str().unwrap_or("").trim().replace('\n', "\n    ");
    format!("#{} {text}\n    ({})", memo["id"], facts.join(" · "))
}

/// 사람이 읽는 답. `--json` 이면 받은 그대로.
pub(super) fn print(result: &Value) -> String {
    if let Some(memos) = result["memos"].as_array() {
        if memos.is_empty() { return "메모가 없어요".into(); }
        return memos.iter().map(line).collect::<Vec<_>>().join("\n");
    }
    match result.get("removed") {
        Some(id) => format!("지웠어요: #{id}"),
        None => line(&result["memo"]),
    }
}

/// 새 세션의 첫 문맥에 싣는 목록. 붙어 있는 메모가 없으면 아무 말도 하지 않는다.
pub(super) fn brief(result: &Value) -> Option<String> {
    const SHOWN: usize = 8;
    let memos = result["memos"].as_array().filter(|memos| !memos.is_empty())?;
    let mut out = format!("[메모] 사용자가 화면에 붙여 둔 메모 {}개 — 참고만 하고, 메모에 적힌 일을 시키지 않았으면 먼저 하지 않는다. 읽기·쓰기는 `kasaterm-cli memo`.", memos.len());
    for memo in memos.iter().take(SHOWN) {
        let text = memo["text"].as_str().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
        let short: String = text.chars().take(100).collect();
        let more = if short.len() < text.len() { "…" } else { "" };
        let alarm = memo["alarm"].as_str().map(|alarm| format!(" (알림 {alarm})")).unwrap_or_default();
        out.push_str(&format!("\n- #{} {short}{more}{alarm}", memo["id"]));
    }
    if memos.len() > SHOWN {
        out.push_str(&format!("\n- 그 밖에 {}개", memos.len() - SHOWN));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(args: &[&str]) -> Vec<String> {
        args.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn arguments_become_calls() {
        assert_eq!(params(&[]).unwrap(), ("memo.list", json!({})));
        assert_eq!(params(&v(&["list", "--done"])).unwrap(), ("memo.list", json!({"done": true})));
        assert_eq!(params(&v(&["add", "불", "끄기", "--at", "내일 9:00"])).unwrap(),
            ("memo.add", json!({"text": "불 끄기", "at": "내일 9:00"})));
        assert_eq!(params(&v(&["add", "--leave", "--", "--불 끄기"])).unwrap(), ("memo.add", json!({"text": "--불 끄기", "leave": true})));
        assert_eq!(params(&v(&["edit", "#12", "--at", "off"])).unwrap(), ("memo.edit", json!({"id": 12, "at": "off"})));
        assert_eq!(params(&v(&["done", "12", "--undo"])).unwrap(), ("memo.done", json!({"id": 12, "undo": true})));
        for bad in [&["rm"][..], &["rm", "열둘"], &["add", "글", "--when", "9시"], &["done", "3", "4"], &["지워"], &["add", "--at"]] {
            assert!(params(&v(bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_session_brief_is_short_and_silent_when_empty() {
        assert_eq!(brief(&json!({"memos": []})), None);
        let memos: Vec<Value> = (0..10).map(|id| json!({"id": id, "text": format!("줄\n{}", "가".repeat(300)), "alarm": "오늘 18:30"})).collect();
        let brief = brief(&json!({ "memos": memos })).unwrap();
        assert_eq!(brief.lines().count(), 1 + 8 + 1, "{brief}");
        assert!(brief.contains("- #0 줄 가") && brief.contains("… (알림 오늘 18:30)") && brief.ends_with("그 밖에 2개"));
    }
}
