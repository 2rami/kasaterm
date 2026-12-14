//! `kasaterm-cli do` 와 `kasaterm-cli config reload` — Lua 는 앱 안에서 돈다(`docs/lua.md`).
//! CLI 는 스크립트를 넘기고, 끝날 때까지 출력을 물어 와 찍는다. 물음을 그치면(Ctrl-C) 앱이 잠시 뒤 스크립트를 거둔다.

use anyhow::{anyhow, Context, Result};
use serde_json::{json, Map, Value};
use std::io::Read;
use std::time::Duration;

use super::{resolve_machine_flag, resolve_socket_path, roundtrip};
use crate::protocol::Request;

fn call(method: &str, params: Value) -> Result<Value> {
    let resp = roundtrip(&resolve_socket_path()?, &Request { id: json!(method), method: method.into(), params })?;
    if !resp.ok {
        return Err(anyhow!("{}", resp.error.map(|e| e.message).unwrap_or_else(|| format!("{method} 실패"))));
    }
    Ok(resp.result.unwrap_or(Value::Null))
}

/// `config reload [--json]` — 깨진 파일이면 앞 설정이 남고 1 로 끝난다.
pub(super) fn config(args: &[String]) -> Result<i32> {
    match args.first().map(String::as_str) {
        Some("reload") => {}
        _ => return Err(anyhow!("config reload [--json] — init.lua 를 다시 불러온다")),
    }
    let report = call("config.reload", json!({}))?;
    let errors = report["errors"].as_array().cloned().unwrap_or_default();
    if args.iter().any(|a| a == "--json") {
        println!("{report}");
    } else {
        let count = |k: &str| report[k].as_array().map_or(0, Vec::len);
        let path = report["path"].as_str().unwrap_or("init.lua");
        if report["fatal"] == true {
            println!("{path}: 못 불러와 앞 설정을 그대로 둔다");
        } else if report["exists"] == false {
            println!("{path}: 파일이 없다 — 묶음·설정 없음");
        } else {
            println!("{path}: 단축키 {} · 설정 {} · 손잡이 {}", count("bindings"), count("settings"), report["handlers"].as_u64().unwrap_or(0));
        }
        for e in &errors {
            eprintln!("오류 {}", e.as_str().unwrap_or_default());
        }
        for w in report["warnings"].as_array().into_iter().flatten() {
            eprintln!("경고 {}", w.as_str().unwrap_or_default());
        }
    }
    Ok(if errors.is_empty() { 0 } else { 1 })
}

/// `key=value` 의 값은 쓴 꼴대로 — `n=2` 는 수, `on=true` 는 참거짓, 나머지는 글.
fn arg_value(text: &str) -> Value {
    match text {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        _ => text.parse::<i64>().map(Value::from)
            .or_else(|_| text.parse::<f64>().map(Value::from))
            .unwrap_or_else(|_| Value::String(text.into())),
    }
}

fn duration(text: &str) -> Result<Duration> {
    let (num, unit) = text.split_at(text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len()));
    let n: u64 = num.parse().map_err(|_| anyhow!("--for {text}: 예) 30s · 10m · 2h"))?;
    Ok(Duration::from_secs(match unit {
        "" | "s" => n,
        "m" => n * 60,
        "h" => n * 3600,
        _ => return Err(anyhow!("--for {text}: 단위는 s·m·h")),
    }))
}

struct Plan {
    source: String,
    name: String,
    args: Value,
    machine: Option<String>,
    max_life: Option<Duration>,
    json: bool,
}

fn parse(args: &[String]) -> Result<Plan> {
    let mut args = args.to_vec();
    resolve_machine_flag(&mut args, "--machine")?;
    let mut source = None;
    let mut name = String::new();
    let mut kv = Map::new();
    let mut json_args = None;
    let mut machine = None;
    let mut max_life = None;
    let mut json = false;
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let next = || args.get(i + 1).cloned().ok_or_else(|| anyhow!("{a} 뒤에 값이 필요하다"));
        match a {
            "-e" => {
                source = Some(next()?);
                name = "-e".into();
                i += 1;
            }
            "--args" => {
                let text = next()?;
                let text = match text.strip_prefix('@') {
                    Some(path) => std::fs::read_to_string(path).with_context(|| format!("{path} 읽기"))?,
                    None => text,
                };
                json_args = Some(serde_json::from_str::<Value>(&text).context("--args 는 JSON 객체")?);
                i += 1;
            }
            "--machine" => {
                machine = Some(next()?);
                i += 1;
            }
            "--for" => {
                max_life = Some(duration(&next()?)?);
                i += 1;
            }
            "--json" => json = true,
            "-" if source.is_none() => {
                let mut text = String::new();
                std::io::stdin().read_to_string(&mut text).context("표준입력 읽기")?;
                source = Some(text);
                name = "stdin".into();
            }
            _ if source.is_none() && !a.starts_with('-') && !a.contains('=') => {
                source = Some(std::fs::read_to_string(a).with_context(|| format!("{a} 읽기"))?);
                name = std::path::Path::new(a).file_name().map_or(a.into(), |n| n.to_string_lossy().into_owned());
            }
            _ if a.contains('=') && !a.starts_with('-') => {
                let (k, v) = a.split_once('=').unwrap_or((a, ""));
                kv.insert(k.into(), arg_value(v));
            }
            _ => return Err(anyhow!("do: 모르는 인자 {a}")),
        }
        i += 1;
    }
    let source = source.ok_or_else(|| anyhow!("do <파일.lua> | do -e '<코드>' | do - (표준입력)"))?;
    let args = match json_args {
        Some(Value::Object(mut m)) => {
            m.extend(kv);
            Value::Object(m)
        }
        Some(_) => return Err(anyhow!("--args 는 JSON 객체여야 한다")),
        None => Value::Object(kv),
    };
    Ok(Plan { source, name, args, machine, max_life, json })
}

/// `do` — 스크립트를 앱에 넘기고 출력·답을 찍는다. 돌려준 값은 끝 코드다.
pub(super) fn run_do(args: &[String]) -> Result<i32> {
    let plan = parse(args)?;
    let started = call("lua.run", json!({
        "source": plan.source,
        "name": plan.name,
        "args": plan.args,
        "machine": plan.machine,
        "here": std::env::var("KASATERM_PANE_ID").ok().filter(|p| !p.is_empty()),
        "for_ms": plan.max_life.map(|d| d.as_millis() as u64),
    }))?;
    let id = started["id"].as_u64().ok_or_else(|| anyhow!("앱이 스크립트 번호를 주지 않았다"))?;
    let mut since = 0u64;
    loop {
        let reply = call("lua.poll", json!({ "id": id, "since": since, "wait_ms": 5000 }))?;
        for line in reply["lines"].as_array().into_iter().flatten() {
            println!("{}", line.as_str().unwrap_or_default());
        }
        since = reply["next"].as_u64().unwrap_or(since);
        let done = &reply["done"];
        if done.is_null() {
            continue;
        }
        if let Some(error) = done["error"].as_str() {
            eprintln!("오류: {error}");
        }
        if let Some(note) = done["note"].as_str() {
            eprintln!("{note}");
        }
        let result = &done["result"];
        if !result.is_null() {
            println!("{}", if plan.json { serde_json::to_string_pretty(result)? } else { result.to_string() });
        }
        return Ok(done["code"].as_i64().unwrap_or(1) as i32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parses_inline_code_typed_args_and_limits() {
        let plan = parse(&words(&["-e", "return 1", "n=2", "on=true", "name=rex", "x=1.5", "--for", "10m", "--json"])).unwrap();
        assert_eq!(plan.source, "return 1");
        assert_eq!(plan.args, json!({"n": 2, "on": true, "name": "rex", "x": 1.5}));
        assert_eq!(plan.max_life, Some(Duration::from_secs(600)));
        assert!(plan.json);
        let plan = parse(&words(&["-e", "x", "--args", r#"{"name": "true"}"#, "k=v"])).unwrap();
        assert_eq!(plan.args, json!({"name": "true", "k": "v"}));
        assert!(parse(&words(&["--for", "10m"])).is_err());
        assert!(parse(&words(&["-e", "x", "--for", "soon"])).is_err());
        assert!(parse(&words(&["-e", "x", "--wat"])).is_err());
    }
}
