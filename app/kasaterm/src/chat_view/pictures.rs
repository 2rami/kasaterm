//! 기록 안 그림의 자리표. 캡처 한 장이 든 줄은 기록에 같은 그림을 두 번 실어 1MB 안팎이라, 그대로 보내면 폰이
//! 받는 끝 창(512KB)이 그림 한 줄에 다 차고, 걷어 내면 폰은 그림이 있었다는 것만 안다. 그래서 바이트 대신
//! 「그 줄이 시작하는 자리(`at`)와 줄 안 차례(`n`)」를 싣고, 폰은 보이는 그림만 `/transcript-picture` 로 받는다.

use serde_json::Value;

/// 그림이 든 줄의 상한 — 보관 읽기가 한 줄에 두는 상한과 같다.
const ROW_MAX: u64 = 64 << 20;

/// 줄 안의 그림을 차례대로 만난다. `toolUseResult` 는 같은 그림의 사본이라 세지 않는다.
fn each(v: &mut Value, n: &mut usize, f: &mut dyn FnMut(usize, &mut serde_json::Map<String, Value>)) {
    match v {
        Value::Object(map) => {
            let picture = match map.get("type").and_then(Value::as_str) {
                Some("image") => map.get("source").is_some_and(|s| s["type"] == "base64"),
                Some("input_image") => map.get("image_url").and_then(Value::as_str).is_some_and(|u| u.starts_with("data:image/")),
                _ => false,
            };
            if picture {
                f(*n, map);
                *n += 1;
                return;
            }
            for (key, child) in map.iter_mut() {
                if key != "toolUseResult" {
                    each(child, n, f);
                }
            }
        }
        Value::Array(list) => list.iter_mut().for_each(|child| each(child, n, f)),
        _ => {}
    }
}

/// 그림의 바이트를 자리표로 바꾼다.
pub(super) fn mark(v: &mut Value, at: u64) {
    each(v, &mut 0, &mut |n, map| {
        map.remove("image_url");
        map.insert("source".into(), serde_json::json!({ "at": at, "n": n }));
    });
}

/// 자라는 기록의 한 줄을 폰에 보낼 모양으로. 요청 사본(`api-request-blob`)은 대화가 아니라 보내지 않는다 —
/// 한 줄이 1MB 라 끝 창을 혼자 채웠다.
pub(crate) fn live_line(line: &str, at: u64) -> Option<std::borrow::Cow<'_, str>> {
    if line.starts_with(r#"{"type":"api-request-blob""#) {
        return None;
    }
    if !line.contains(r#""image""#) && !line.contains(r#""input_image""#) {
        return Some(line.into());
    }
    let Ok(mut v) = serde_json::from_str::<Value>(line) else { return Some(line.into()) };
    mark(&mut v, at);
    if v["toolUseResult"]["file"]["base64"].is_string() {
        v["toolUseResult"] = Value::Null;
    }
    Some(serde_json::to_string(&v).unwrap_or_default().into())
}

/// 자리표가 가리키는 그림. 줄 머리가 아닌 자리나 그림이 없는 차례는 오류다 — 기록의 다른 내용은 나가지 않는다.
pub(crate) fn read(path: &std::path::Path, at: u64, nth: usize) -> anyhow::Result<Vec<u8>> {
    use base64::Engine as _;
    use std::io::{BufRead as _, Read as _, Seek as _, SeekFrom};
    let mut file = std::fs::File::open(path)?;
    if at > 0 {
        file.seek(SeekFrom::Start(at - 1))?;
        let mut before = [0u8; 1];
        file.read_exact(&mut before)?;
        anyhow::ensure!(before[0] == b'\n', "not a row start");
    }
    let mut row = Vec::new();
    std::io::BufReader::new(file).take(ROW_MAX).read_until(b'\n', &mut row)?;
    let mut v: Value = serde_json::from_slice(&row)?;
    let mut data = None;
    each(&mut v, &mut 0, &mut |n, map| {
        if n == nth {
            data = match map.get("image_url").and_then(Value::as_str) {
                Some(url) => url.split_once(";base64,").map(|(_, data)| data.to_string()),
                None => map["source"]["data"].as_str().map(str::to_owned),
            };
        }
    });
    let data = data.ok_or_else(|| anyhow::anyhow!("no picture there"))?;
    Ok(base64::engine::general_purpose::STANDARD.decode(data)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(data: &str) -> Value {
        serde_json::json!({ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": data } })
    }

    #[test]
    fn a_mark_leads_back_to_the_same_picture_and_to_nothing_else() {
        let dir = std::env::temp_dir().join(format!("kasaterm-pictures-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let first = serde_json::json!({ "type": "user", "message": { "content": "한글 첫 줄" } }).to_string();
        let row = serde_json::json!({
            "type": "user",
            "toolUseResult": { "type": "image", "file": { "base64": "QUFB" } },
            "message": { "content": [
                { "type": "tool_result", "tool_use_id": "r1", "content": [picture("Zmlyc3Q="), { "type": "text", "text": "둘" }] },
                { "type": "tool_result", "tool_use_id": "r2", "content": [picture("c2Vjb25k")] },
            ]},
        }).to_string();
        let codex = serde_json::json!({ "type": "response_item", "payload": { "type": "function_call_output", "call_id": "c", "output": [
            { "type": "input_image", "image_url": "data:image/png;base64,Y29kZXg=" },
        ]}}).to_string();
        std::fs::write(&path, format!("{first}\n{row}\n{codex}\n")).unwrap();
        let at = first.len() as u64 + 1;

        let sent = live_line(&row, at).unwrap();
        let sent: Value = serde_json::from_str(&sent).unwrap();
        assert!(sent["toolUseResult"].is_null());
        assert_eq!(sent["message"]["content"][0]["content"][1]["text"], "둘");
        for (i, want) in [(0, "first"), (1, "second")] {
            let source = &sent["message"]["content"][i]["content"][0]["source"];
            assert!(source.get("data").is_none());
            let got = read(&path, source["at"].as_u64().unwrap(), source["n"].as_u64().unwrap() as usize).unwrap();
            assert_eq!(got, want.as_bytes());
        }
        let codex_at = at + row.len() as u64 + 1;
        let sent: Value = serde_json::from_str(&live_line(&codex, codex_at).unwrap()).unwrap();
        assert_eq!(sent["payload"]["output"][0], serde_json::json!({ "type": "input_image", "source": { "at": codex_at, "n": 0 } }));
        assert_eq!(read(&path, codex_at, 0).unwrap(), b"codex");

        assert!(read(&path, at, 2).is_err());
        assert!(read(&path, at + 1, 0).is_err());
        assert!(read(&path, 0, 0).is_err());
        assert!(read(&path, 1 << 40, 0).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn request_copies_stay_home_and_plain_rows_pass_untouched() {
        assert!(live_line(r#"{"type":"api-request-blob","message":{}}"#, 0).is_none());
        for row in [r#"{"type":"user","message":{"content":"말"}}"#, "반쯤 쓴 \"image\" 줄"] {
            assert_eq!(live_line(row, 0).unwrap(), row);
        }
    }
}
