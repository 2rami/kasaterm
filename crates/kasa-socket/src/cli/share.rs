//! `kasaterm-cli share` — 앱 없는 폰 브라우저에서 볼 링크(docs/share-link.md).
//!
//! 여는 것·보는 것·닫는 것만 있다. 넓은 범위를 허락하고 답하기를 켜는 일은 컴퓨터 화면의 단추로만 된다 — 에이전트가 제 링크를
//! 스스로 허락하지 못하게.

use super::*;

pub(super) const USAGE: &str = "share [--pane %N] [--room | --all] [--for 30m] · share list · share close [번호|--all]";

#[derive(Debug, PartialEq)]
enum Do {
    Open { pane: Option<String>, scope: &'static str, minutes: u64 },
    List,
    Close(Option<String>),
}

fn minutes(text: &str) -> Result<u64> {
    let (number, unit) = text.split_at(text.trim_end_matches(char::is_alphabetic).len());
    let number: u64 = number.parse().map_err(|_| anyhow!("--for 는 30m·2h 처럼 적어요"))?;
    let minutes = match unit { "" | "m" => number, "h" => number.saturating_mul(60), _ => return Err(anyhow!("--for 는 30m·2h 처럼 적어요")) };
    if (1..=12 * 60).contains(&minutes) { Ok(minutes) } else { Err(anyhow!("1분에서 12시간까지만 열 수 있어요")) }
}

fn parse(args: &[String]) -> Result<Do> {
    match args.first().map(String::as_str) {
        Some("list") => return Ok(Do::List),
        Some("close") => return match &args[1..] {
            [] => Err(anyhow!("닫을 링크 번호나 --all 이 필요해요(share list)")),
            [all] if all == "--all" => Ok(Do::Close(None)),
            [id] if !id.starts_with("--") => Ok(Do::Close(Some(id.clone()))),
            _ => Err(anyhow!("{USAGE}")),
        },
        _ => {}
    }
    let (mut pane, mut scope, mut time) = (None, "pane", 60);
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--pane" => pane = Some(rest.next().cloned().ok_or_else(|| anyhow!("--pane 뒤에 칸 번호가 필요해요"))?),
            "--room" if scope == "pane" => scope = "room",
            "--all" if scope == "pane" => scope = "computer",
            "--for" => time = minutes(rest.next().ok_or_else(|| anyhow!("--for 뒤에 시간이 필요해요"))?)?,
            "--json" => {}
            _ => return Err(anyhow!("{USAGE}")),
        }
    }
    Ok(Do::Open { pane, scope, minutes: time })
}

fn ask(method: &str, params: Value) -> Result<Value> {
    let response = roundtrip(&resolve_socket_path()?, &Request { id: json!("cli-share"), method: method.into(), params })?;
    if !response.ok { return Err(anyhow!("{}", response.error.map(|e| e.message).unwrap_or_default())); }
    Ok(response.result.unwrap_or_default())
}

pub(super) fn run(args: &[String]) -> Result<()> {
    let raw = args.iter().any(|arg| arg == "--json");
    match parse(args)? {
        Do::Open { pane, scope, minutes } => {
            let pane = pane.or_else(|| std::env::var("KASATERM_PANE_ID").ok().filter(|pane| !pane.is_empty()))
                .ok_or_else(|| anyhow!("어느 칸인지 --pane %N 으로 알려 주세요"))?;
            let made = ask("share.open", json!({ "pane": pane, "scope": scope, "minutes": minutes }))?;
            if raw { println!("{made}"); return Ok(()); }
            println!("{}", told(&made));
            if let Some(picture) = made["qr"].as_str() { show(picture); }
        }
        Do::List => {
            let all = ask("share.list", json!({}))?;
            println!("{}", if raw { all.to_string() } else { listed(&all) });
        }
        Do::Close(id) => {
            let closed = ask("share.close", json!({ "id": id }))?["closed"].as_u64().unwrap_or(0);
            println!("{}", if closed == 0 { "닫을 링크가 없어요".into() } else { format!("링크 {closed}개를 닫았어요") });
        }
    }
    Ok(())
}

fn scope_name(scope: &Value) -> &'static str {
    match scope.as_str() { Some("room") => "이 방", Some("computer") => "이 컴퓨터 전부", _ => "이 칸만" }
}

fn clock(ms: &Value) -> String {
    ms.as_u64().and_then(crate::tell::clock_hm).unwrap_or_default()
}

fn told(made: &Value) -> String {
    let mut lines = vec![
        format!("{} 보는 링크를 열었어요. 폰으로 찍거나 누르세요.", scope_name(&made["scope"])),
        made["url"].as_str().unwrap_or_default().to_owned(),
        format!("10분 안에 처음 연 폰 하나만 볼 수 있고, {}에 저절로 닫혀요.", clock(&made["until_ms"])),
    ];
    if made["consent"] == true { lines.push("폰에 뜬 숫자를 이 컴퓨터 화면에서 맞춰 보고 허락해야 보여요.".into()); }
    lines.join("\n")
}

fn listed(all: &Value) -> String {
    let rows: Vec<String> = all["shares"].as_array().into_iter().flatten().map(|share| {
        let now = match (share["watching"] == true, share["waiting"] == true, share["phone"].as_str().unwrap_or_default()) {
            (_, true, phone) => format!("{phone} 허락 기다림"),
            (true, _, phone) => format!("{phone}에서 보는 중"),
            (_, _, "") => "아직 안 열었음".into(),
            (_, _, phone) => format!("{phone} 닫아 둠"),
        };
        format!("{}  {} · {now} · {}까지", share["id"].as_str().unwrap_or_default(), scope_name(&share["scope"]), clock(&share["until_ms"]))
    }).collect();
    if rows.is_empty() { "열어 둔 링크가 없어요".into() } else { rows.join("\n") }
}

/// QR 을 대화에 그림으로 낸다. 카사텀 칸 밖이면 파일 자리만 적는다.
fn show(picture: &str) {
    let drawn = crate::process::no_window_command("imgopen").args(["--block", picture]).output();
    match drawn {
        Ok(out) if out.status.success() => print!("{}", String::from_utf8_lossy(&out.stdout)),
        _ => println!("QR: {picture}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Vec<String> { line.split_whitespace().map(str::to_owned).collect() }

    #[test]
    fn asks_are_narrow_unless_said_otherwise() {
        assert_eq!(parse(&[]).unwrap(), Do::Open { pane: None, scope: "pane", minutes: 60 });
        assert_eq!(parse(&args("--pane %3 --room --for 2h")).unwrap(), Do::Open { pane: Some("%3".into()), scope: "room", minutes: 120 });
        assert_eq!(parse(&args("--all --for 15m --json")).unwrap(), Do::Open { pane: None, scope: "computer", minutes: 15 });
        assert_eq!(parse(&args("close abc")).unwrap(), Do::Close(Some("abc".into())));
        assert_eq!(parse(&args("close --all")).unwrap(), Do::Close(None));
        for wrong in ["--room --all", "--for", "--for 13h", "--for 0", "--for 1d", "close", "allow abc", "--reply"] {
            assert!(parse(&args(wrong)).is_err(), "{wrong}");
        }
    }

    #[test]
    fn the_answer_says_who_can_see_and_until_when() {
        let made = json!({ "scope": "computer", "url": "https://kasa.page/v/#a.b.c", "consent": true, "until_ms": 1_798_630_080_000u64 });
        let text = told(&made);
        assert!(text.contains("이 컴퓨터 전부") && text.contains("https://kasa.page/v/#a.b.c") && text.contains("숫자를"));
        assert!(!told(&json!({ "scope": "pane", "consent": false })).contains("숫자"));
        let row = |share: Value| listed(&json!({ "shares": [share] }));
        assert!(row(json!({ "id": "x", "scope": "pane", "phone": "아이폰 · 사파리", "watching": true })).contains("아이폰 · 사파리에서 보는 중"));
        assert!(row(json!({ "id": "x", "scope": "room", "phone": "", "watching": false })).contains("아직 안 열었음"));
        assert_eq!(listed(&json!({ "shares": [] })), "열어 둔 링크가 없어요");
    }
}
