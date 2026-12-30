//! 이 기기 파일을 다른 기기로 조각 올리기 — 거울 칸에 놓거나 붙여넣은 파일과 `kasaterm-cli cp`.
//! 받는 쪽은 kasa-http `pane_upload`, 규칙과 이유는 docs/remote-file-drop.md.

use anyhow::{anyhow, bail, Context, Result};
use std::io::Read;
use std::path::Path;
use std::time::Duration;

/// 중계를 타면 초당 1MB 안팎이다 — 조각이 크면 진행률이 몇 초씩 멈춰 보인다.
const CHUNK: usize = 4 << 20;
const ATTEMPTS: usize = 3;

/// 받은 파일을 그 기기에 둘 자리.
pub enum Place<'a> {
    /// 그 칸의 앱 상태 폴더(칸마다 상한). 돌려받는 `typed` 는 그 칸 셸 문법으로 감싼 경로다.
    Pane(&'a str),
    /// `cp` — 경로가 없으면 앱 상태 폴더, 있으면 그 자리(scp 처럼 홈 기준).
    Dest(Option<&'a str>),
}

#[derive(Debug, Clone)]
pub struct Sent {
    pub path: String,
    pub typed: String,
    pub bytes: u64,
}

fn upload_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    format!("{:x}{:x}{:x}", nanos, std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed))
}

fn chunk_url(base: &str, id: &str, name: &str, place: &Place, offset: u64, total: u64) -> String {
    let mut url = format!(
        "{}/attach-file?upload={id}&name={}&offset={offset}&total={total}",
        crate::remote::http_base(base),
        crate::remote::urlencode(name)
    );
    match place {
        Place::Pane(pane) => url.push_str(&format!("&pane={}", crate::remote::urlencode(pane))),
        Place::Dest(Some(dest)) => url.push_str(&format!("&dest={}", crate::remote::urlencode(dest))),
        Place::Dest(None) => {}
    }
    url
}

/// 실행할 수 있는 파일인가 — scp 처럼 받는 쪽에서도 그대로 돌게 알려 준다.
#[cfg(unix)]
fn runs(meta: &std::fs::Metadata) -> bool {
    std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o111 != 0
}
#[cfg(not(unix))]
fn runs(_: &std::fs::Metadata) -> bool { false }

/// 파일 하나를 `base` 기기로 올린다. `progress` 는 조각이 닿을 때마다 그때까지 보낸 바이트로 불린다.
/// 받는 쪽이 이미 받은 조각을 다시 보내도 한 번만 쓰므로, 끊긴 조각은 같은 자리에서 다시 보낸다.
pub fn send_file(base: &str, file: &Path, place: Place, mut progress: impl FnMut(u64)) -> Result<Sent> {
    let meta = std::fs::metadata(file).with_context(|| format!("{} 을(를) 못 읽었어요", file.display()))?;
    if meta.is_dir() {
        bail!("폴더는 아직 못 올려요: {}", file.display());
    }
    let total = meta.len();
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
    let mut reader = std::fs::File::open(file).with_context(|| format!("{} 을(를) 못 열었어요", file.display()))?;
    let id = upload_id();
    let auth = crate::remote::connection_auth_token(base);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    rt.block_on(async {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        let mut offset = 0u64;
        let mut buf = vec![0u8; CHUNK];
        loop {
            let want = (total - offset).min(CHUNK as u64) as usize;
            reader.read_exact(&mut buf[..want]).with_context(|| format!("{} 이(가) 올리는 중에 바뀌었어요", file.display()))?;
            let mut url = chunk_url(base, &id, &name, &place, offset, total);
            if matches!(place, Place::Dest(Some(_))) && runs(&meta) { url.push_str("&exec=1"); }
            // 느린 중계도 견디게 — 최소 64KiB/s 를 기준으로 조각 크기에 맞춰 기다린다.
            let timeout = Duration::from_secs(20 + want as u64 / (64 << 10));
            let mut last = None;
            let mut reply = None;
            for attempt in 0..ATTEMPTS {
                if attempt > 0 {
                    tokio::time::sleep(Duration::from_millis(800 * attempt as u64)).await;
                }
                let mut request = client.post(&url).timeout(timeout).header("content-type", "application/octet-stream").body(buf[..want].to_vec());
                if let Some(token) = &auth {
                    request = request.header("x-kasa-token", token);
                }
                match request.send().await.and_then(|r| r.error_for_status()) {
                    Ok(response) => match response.json::<serde_json::Value>().await {
                        Ok(value) => {
                            reply = Some(value);
                            break;
                        }
                        Err(e) => last = Some(anyhow!(e)),
                    },
                    Err(e) if e.status().is_some_and(|s| s.as_u16() == 404) => {
                        bail!("그 기기 카사텀이 아직 파일 받기를 몰라요 — 그 기기를 새 버전으로 올려 주세요");
                    }
                    Err(e) => last = Some(anyhow!(e)),
                }
            }
            let value = reply.ok_or_else(|| last.unwrap_or_else(|| anyhow!("올리지 못했어요")))?;
            if value.get("ok").and_then(|v| v.as_bool()) != Some(true) {
                bail!("{}", value.get("error").and_then(|v| v.as_str()).unwrap_or("그 기기가 받지 않았어요"));
            }
            if let Some(path) = value.get("path").and_then(|v| v.as_str()) {
                progress(total);
                let typed = value.get("typed").and_then(|v| v.as_str()).unwrap_or(path).to_string();
                return Ok(Sent { path: path.to_string(), typed, bytes: total });
            }
            // 받는 쪽이 이미 더 가졌다고 하면 거기서 잇는다 — 앞 조각의 답만 잃은 경우.
            let have = value.get("received").and_then(|v| v.as_u64()).unwrap_or(offset + want as u64);
            if have != offset + want as u64 {
                bail!("받은 양이 어긋났어요(보낸 {}, 받은 {have})", offset + want as u64);
            }
            offset = have;
            progress(offset);
        }
    })
}

fn size_label(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes}B"),
        1024..1048576 => format!("{:.0}KB", bytes as f64 / 1024.0),
        _ => format!("{:.1}MB", bytes as f64 / 1048576.0),
    }
}

/// 소켓 `file.copy` — CLI `cp`. 받는 쪽이 다 받기 전에는 목적지가 안 바뀐다.
pub fn copy_to_machine(params: &serde_json::Value) -> Result<serde_json::Value> {
    let name = params.get("machine").and_then(|v| v.as_str()).unwrap_or_default();
    let machine = kasa_device::machines::find_route(name).ok_or_else(|| anyhow!("명부에 「{name}」 기기가 없어요"))?;
    if machine.base.trim().is_empty() {
        bail!("「{name}」 로 가는 길이 아직 없어요(터널이 서는 중이거나 꺼져 있음)");
    }
    let dest = params.get("dest").and_then(|v| v.as_str()).filter(|d| !d.is_empty());
    let files: Vec<&str> = params.get("files").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|v| v.as_str()).collect();
    if files.is_empty() {
        bail!("보낼 파일이 없어요");
    }
    let mut sent = Vec::with_capacity(files.len());
    for file in &files {
        let done = send_file(&machine.base, Path::new(file), Place::Dest(dest), |_| {}).with_context(|| file.to_string())?;
        sent.push(done);
    }
    let lines: Vec<String> = sent.iter().map(|s| format!("{}:{} ({})", machine.label, s.path, size_label(s.bytes))).collect();
    Ok(serde_json::json!({
        "ok": true,
        "machine": machine.label,
        "files": sent.iter().map(|s| serde_json::json!({ "path": s.path, "bytes": s.bytes })).collect::<Vec<_>>(),
        "summary": lines.join("\n"),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_urls_escape_names_and_pane_ids() {
        let pane = chunk_url("http://127.0.0.1:9", "abc123456", "회의 자료 #1.pdf", &Place::Pane("%3"), 0, 10);
        assert!(pane.ends_with("&name=%ED%9A%8C%EC%9D%98%20%EC%9E%90%EB%A3%8C%20%231.pdf&offset=0&total=10&pane=%253"), "{pane}");
        let dest = chunk_url("http://127.0.0.1:9", "abc123456", "a", &Place::Dest(Some("~/in box/")), 4, 10);
        assert!(dest.ends_with("&dest=~/in%20box/"), "{dest}");
        assert!(!chunk_url("http://h", "abc123456", "a", &Place::Dest(None), 0, 1).contains("dest"));
        let (a, b) = (upload_id(), upload_id());
        assert_ne!(a, b);
        assert!(a.len() >= 8 && a.bytes().all(|c| c.is_ascii_alphanumeric()));
    }
}
