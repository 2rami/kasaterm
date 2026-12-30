//! 다른 기기에서 이 기기로 파일을 조각으로 받는다 — 거울 칸에 놓은 파일과 `kasaterm-cli cp`
//! (`POST /attach-file?upload=<id>&offset=…&total=…`). 규칙과 이유는 docs/remote-file-drop.md.
//!
//! 한 요청에 통째로 받으면 수백 MB 파일이 기억을 다 먹고, 중계 너머로는 진행률도 보여 줄 수 없다. 보내는 쪽이
//! 조각을 차례로 보내고 받는 쪽은 `.part` 에 덧붙였다가 마지막 조각에서 이름을 바꾼다 — 다 오기 전에는 목적지가
//! 바뀌지 않는다.

use super::*;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// 한 칸에 쌓아 둘 수 있는 양. 넘으면 오래된 것부터 지운다.
const PANE_CAP: u64 = 2 << 30;
/// 받은 뒤에도 디스크에 이만큼은 남긴다 — 칸의 일(빌드·대화 기록)이 디스크가 차서 멈추면 안 된다.
const DISK_RESERVE: u64 = 2 << 30;
/// 보내는 쪽은 4 MiB 씩 보낸다. 넉넉히 받되 한 요청이 기억을 다 먹지 않게 막는다.
pub(super) const CHUNK_MAX: usize = 16 << 20;
/// 이만큼 안 늘어난 `.part` 는 보내던 쪽이 사라진 것으로 본다.
const STALE_PART: Duration = Duration::from_secs(3600);

pub(super) struct Chunk<'a> {
    pub upload: &'a str,
    pub name: &'a str,
    pub pane: Option<&'a str>,
    pub dest: Option<&'a str>,
    /// 보낸 쪽에서 실행할 수 있던 파일. 자리를 정해 보낸 `cp` 에만 뜻이 있다.
    pub exec: bool,
    pub offset: u64,
    pub total: u64,
    pub bytes: &'a [u8],
}

#[derive(Debug, PartialEq)]
pub(super) enum Outcome {
    More(u64),
    Done(PathBuf),
}

pub(super) struct Limits {
    pub cap: u64,
    pub reserve: u64,
    pub home: Option<PathBuf>,
    /// 받을 자리가 있는 볼륨의 남은 바이트. 못 재면 막지 않는다.
    pub free: Box<dyn Fn(&Path) -> Option<u64> + Send>,
}

impl Limits {
    fn live() -> Self {
        let cap = std::env::var("KASATERM_TEST_UPLOAD_CAP_MB")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map_or(PANE_CAP, |mb| mb << 20);
        Limits {
            cap,
            reserve: DISK_RESERVE,
            home: kasa_socket::home_dir(),
            free: Box::new(kasa_socket::disk_guard::free_space_at),
        }
    }
}

pub(super) fn valid_upload_id(id: &str) -> bool {
    (8..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// 보이지 않는 방향·폭 없는 글자 — 셸에 찍힌 경로가 보이는 글자와 다른 파일을 가리키게 만든다.
pub(super) fn invisible(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{061C}' | '\u{FEFF}')
}

/// 받은 이름을 이 기기 파일 이름으로. 빈칸과 따옴표는 그대로 둔다 — 경로는 칸 셸의 문법으로 감싸 넣는다.
pub(super) fn clean_name(raw: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    let base = raw.rsplit(['/', '\\']).next().unwrap_or_default();
    let windows_bad = |c: char| cfg!(windows) && matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*');
    // 맥이 준 이름은 한글이 자모로 풀린 꼴(NFD)일 수 있다 — 그대로 찍으면 칸에서 글자가 갈라져 보인다.
    let clean: String = base
        .nfc()
        .filter(|c| !invisible(*c))
        .map(|c| if c.is_control() || windows_bad(c) { '_' } else { c })
        .collect();
    let clean = if cfg!(windows) { clean.trim_end_matches(['.', ' ']) } else { clean.as_str() };
    let clean: String = clean.chars().take(200).collect();
    if clean.is_empty() || clean == "." || clean == ".." { "file".to_string() } else { clean }
}

fn pane_key(pane: Option<&str>) -> String {
    let Some(pane) = pane.filter(|p| !p.is_empty()) else { return "cli".into() };
    pane.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).take(64).collect()
}

/// `cp` 의 목적지. `~`·상대 경로는 이 기기 홈 기준(scp 와 같다), 폴더면 그 안에 같은 이름으로 둔다.
fn resolve_dest(dest: &str, name: &str, home: Option<&Path>) -> Result<PathBuf, String> {
    let home_join = |rest: &str| home.map(|h| h.join(rest)).ok_or_else(|| "이 기기의 홈 폴더를 몰라요".to_string());
    let path = if dest == "~" {
        home_join("")?
    } else if let Some(rest) = dest.strip_prefix("~/") {
        home_join(rest)?
    } else if Path::new(dest).is_absolute() {
        PathBuf::from(dest)
    } else {
        home_join(dest)?
    };
    let path = if dest.ends_with(['/', '\\']) || dest == "~" || path.is_dir() { path.join(name) } else { path };
    let parent = path.parent().filter(|p| p.is_dir()).ok_or_else(|| format!("{} 폴더가 없어요", path.parent().unwrap_or(&path).display()))?;
    let file = path.file_name().ok_or_else(|| format!("{} 는 파일 이름이 아니에요", path.display()))?;
    Ok(parent.join(file))
}

fn part_of(final_path: &Path, upload: &str, in_own_folder: bool) -> PathBuf {
    let name = final_path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if in_own_folder {
        final_path.with_file_name(format!("{name}.part"))
    } else {
        final_path.with_file_name(format!(".{name}.{upload}.part"))
    }
}

struct Stored {
    dir: PathBuf,
    modified: SystemTime,
    bytes: u64,
    /// 아직 받는 중 — 지우면 그 쪽 올리기가 끊긴다.
    receiving: bool,
}

fn stored(dir: &Path, now: SystemTime) -> Option<Stored> {
    let modified = dir.metadata().and_then(|m| m.modified()).ok()?;
    let (mut bytes, mut receiving, mut stale) = (0, false, false);
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let Ok(meta) = entry.metadata() else { continue };
        bytes += meta.len();
        if entry.file_name().to_string_lossy().ends_with(".part") {
            let idle = meta.modified().ok().and_then(|t| now.duration_since(t).ok()).unwrap_or_default();
            if idle > STALE_PART { stale = true } else { receiving = true }
        }
    }
    if stale && !receiving {
        let _ = std::fs::remove_dir_all(dir);
        return None;
    }
    Some(Stored { dir: dir.to_path_buf(), modified, bytes, receiving })
}

/// 칸 하나의 묶음에서 `need` 가 들어갈 자리를 낸다 — 두 주 지난 것을 치우고, 그래도 넘치면 오래된 것부터.
fn make_room(group: &Path, keep: &str, need: u64, cap: u64, now: SystemTime) -> Result<(), String> {
    let Ok(entries) = std::fs::read_dir(group) else { return Ok(()) };
    let mut kept: Vec<Stored> = Vec::new();
    for entry in entries.flatten() {
        if entry.file_name() == keep || !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let Some(item) = stored(&entry.path(), now) else { continue };
        let old = now.duration_since(item.modified).is_ok_and(|age| age > super::files::ATTACHMENT_KEEP);
        if old && !item.receiving {
            let _ = std::fs::remove_dir_all(&item.dir);
        } else {
            kept.push(item);
        }
    }
    kept.sort_by_key(|s| s.modified);
    let mut used: u64 = kept.iter().map(|s| s.bytes).sum();
    for item in kept.iter().filter(|s| !s.receiving) {
        if used + need <= cap {
            break;
        }
        if std::fs::remove_dir_all(&item.dir).is_ok() {
            used = used.saturating_sub(item.bytes);
        }
    }
    if used + need > cap {
        return Err(format!("이 칸에 올리는 중인 파일이 많아 자리가 없어요(칸마다 {})", size_label(cap)));
    }
    Ok(())
}

pub(super) fn size_label(bytes: u64) -> String {
    const MB: f64 = (1u64 << 20) as f64;
    let mb = bytes as f64 / MB;
    if mb >= 1024.0 { format!("{:.1}GB", mb / 1024.0) } else if mb >= 10.0 { format!("{mb:.0}MB") } else { format!("{mb:.1}MB") }
}

/// 조각 하나를 받는다. 같은 조각이 다시 와도(답을 잃은 보내는 쪽의 재시도) 두 번 쓰지 않는다.
pub(super) fn receive(root: &Path, chunk: &Chunk, limits: &Limits, now: SystemTime) -> Result<Outcome, String> {
    use std::io::Write;
    if !valid_upload_id(chunk.upload) {
        return Err("upload id 가 이상해요".into());
    }
    let len = chunk.bytes.len() as u64;
    if chunk.offset.checked_add(len).is_none_or(|end| end > chunk.total) {
        return Err("조각이 파일 크기를 넘어요".into());
    }
    let name = clean_name(chunk.name);
    let (group, final_path) = match chunk.dest {
        Some(dest) => (None, resolve_dest(dest, &name, limits.home.as_deref())?),
        None => {
            let group = root.join("panes").join(pane_key(chunk.pane));
            let path = group.join(chunk.upload).join(&name);
            (Some(group), path)
        }
    };
    let part = part_of(&final_path, chunk.upload, group.is_some());
    let have = match part.metadata() {
        Ok(meta) => meta.len(),
        Err(_) if chunk.offset > 0 => {
            // 마지막 조각을 받고 이름까지 바꾼 뒤 답만 잃은 재시도.
            let whole = final_path.metadata().is_ok_and(|m| m.len() == chunk.total);
            return if whole && chunk.offset + len == chunk.total {
                Ok(Outcome::Done(final_path))
            } else {
                Err("받던 조각을 잃었어요 — 다시 보내 주세요".into())
            };
        }
        Err(_) => {
            if let Some(group) = &group {
                if chunk.total > limits.cap {
                    return Err(format!("{}짜리 파일은 칸마다 둘 수 있는 {}보다 커요", size_label(chunk.total), size_label(limits.cap)));
                }
                make_room(group, chunk.upload, chunk.total, limits.cap, now)?;
            }
            let parent = part.parent().ok_or("받을 폴더가 없어요")?;
            std::fs::create_dir_all(parent).map_err(|e| format!("받을 폴더를 못 만들었어요: {e}"))?;
            if let Some(free) = (limits.free)(parent) {
                if free < chunk.total.saturating_add(limits.reserve) {
                    if let Some(group) = &group {
                        let _ = std::fs::remove_dir(group.join(chunk.upload));
                    }
                    return Err(format!(
                        "디스크 여유가 모자라요 — 남은 {}, 받을 것 {}, 남겨 둘 {}",
                        size_label(free), size_label(chunk.total), size_label(limits.reserve)
                    ));
                }
            }
            std::fs::File::create(&part).map_err(|e| format!("받을 파일을 못 만들었어요: {e}"))?;
            0
        }
    };
    let end = chunk.offset + len;
    let have = if end <= have && len > 0 {
        have
    } else if chunk.offset == have {
        let mut file = std::fs::OpenOptions::new().append(true).open(&part).map_err(|e| format!("받던 파일을 못 열었어요: {e}"))?;
        file.write_all(chunk.bytes).map_err(|e| format!("쓰지 못했어요: {e}"))?;
        end
    } else {
        return Err(format!("조각 순서가 어긋났어요(받은 {have}, 온 {})", chunk.offset));
    };
    if have < chunk.total {
        return Ok(Outcome::More(have));
    }
    #[cfg(unix)]
    if chunk.exec && chunk.dest.is_some() {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(&part).map_or(0o644, |m| m.permissions().mode());
        std::fs::set_permissions(&part, std::fs::Permissions::from_mode(mode | 0o111)).map_err(|e| format!("실행 권한을 못 줬어요: {e}"))?;
    }
    std::fs::rename(&part, &final_path).map_err(|e| format!("받은 파일을 제자리에 못 두었어요: {e}"))?;
    Ok(Outcome::Done(final_path))
}

/// `POST /attach-file?upload=…` — 다른 기기 칸·`cp` 의 조각. 손님(공유 방 보기)은 받지 않는다.
pub(super) async fn handle(
    backend: Arc<dyn Backend>,
    params: std::collections::HashMap<String, String>,
    req: axum::extract::Request,
) -> axum::response::Response {
    handle_with(backend, params, req, super::files::attachments_root(), Limits::live()).await
}

async fn handle_with(
    backend: Arc<dyn Backend>,
    params: std::collections::HashMap<String, String>,
    req: axum::extract::Request,
    root: Option<PathBuf>,
    limits: Limits,
) -> axum::response::Response {
    let reply = |value: serde_json::Value| ([(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")], Json(value)).into_response();
    let fail = |error: String| reply(serde_json::json!({ "ok": false, "error": error }));
    if let Some(denied) = super::auth::guest_denied(&req) {
        return denied;
    }
    let number = |key: &str| params.get(key).and_then(|v| v.parse::<u64>().ok());
    let (Some(offset), Some(total)) = (number("offset"), number("total")) else {
        return fail("offset·total 이 필요해요".into());
    };
    let body = match axum::body::to_bytes(req.into_body(), CHUNK_MAX).await {
        Ok(body) => body,
        Err(e) => return fail(format!("조각을 못 받았어요: {e}")),
    };
    let Some(root) = root else {
        return fail("home directory unavailable".into());
    };
    let pane = params.get("pane").filter(|p| !p.is_empty()).cloned();
    let received = tokio::task::spawn_blocking(move || {
        let text = |key: &str| params.get(key).map(String::as_str).filter(|v| !v.is_empty());
        let chunk = Chunk {
            upload: text("upload").unwrap_or_default(),
            name: text("name").unwrap_or_default(),
            pane: text("pane"),
            dest: text("dest"),
            exec: text("exec") == Some("1"),
            offset,
            total,
            bytes: &body,
        };
        receive(&root, &chunk, &limits, SystemTime::now())
    })
    .await;
    match received {
        Ok(Ok(Outcome::More(have))) => reply(serde_json::json!({ "ok": true, "received": have })),
        Ok(Ok(Outcome::Done(path))) => {
            use kasa_socket::shell_line::ShellKind;
            let path = path.display().to_string();
            let shell = pane
                .as_deref()
                .and_then(|p| backend.pane_shell(p))
                .as_deref()
                .and_then(ShellKind::from_process_name)
                .unwrap_or(ShellKind::Posix);
            reply(serde_json::json!({ "ok": true, "path": path, "typed": shell.quote(&path) }))
        }
        Ok(Err(error)) => fail(error),
        Err(_) => fail("upload worker stopped".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kt-pane-upload-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn limits(cap: u64, free: u64, home: &Path) -> Limits {
        Limits { cap, reserve: 100, home: Some(home.to_path_buf()), free: Box::new(move |_| Some(free)) }
    }

    fn send(root: &Path, limits: &Limits, upload: &str, name: &str, pane: Option<&str>, dest: Option<&str>, data: &[u8], piece: usize, now: SystemTime) -> Result<PathBuf, String> {
        let total = data.len() as u64;
        let mut offset = 0usize;
        loop {
            let end = (offset + piece).min(data.len());
            let chunk = Chunk { upload, name, pane, dest, exec: name.ends_with(".sh"), offset: offset as u64, total, bytes: &data[offset..end] };
            match receive(root, &chunk, limits, now)? {
                Outcome::Done(path) => return Ok(path),
                Outcome::More(have) => offset = have as usize,
            }
        }
    }

    #[test]
    fn names_keep_spaces_but_lose_invisible_marks() {
        assert_eq!(clean_name("../../etc/passwd"), "passwd");
        assert_eq!(clean_name("회의 자료 (최종).pdf"), "회의 자료 (최종).pdf");
        assert_eq!(clean_name("invoice\u{202E}fdp.exe"), "invoicefdp.exe");
        assert_eq!(clean_name("a\u{200B}b\u{FEFF}.txt"), "ab.txt");
        assert_eq!(clean_name("line\nbreak"), "line_break");
        assert_eq!(clean_name("\u{1112}\u{1161}\u{11AB}.csv"), "한.csv");
        assert_eq!(clean_name(".."), "file");
        assert_eq!(clean_name(""), "file");
        assert!(valid_upload_id("abcdef0123456789"));
        assert!(!valid_upload_id("../../x"));
        assert!(!valid_upload_id("short"));
    }

    #[test]
    fn pieces_land_only_when_the_last_one_arrives() {
        let root = scratch("pieces");
        let lim = limits(1 << 20, u64::MAX, &root);
        let data: Vec<u8> = (0..1000u32).map(|i| i as u8).collect();
        let now = SystemTime::now();
        let first = Chunk { upload: "aaaaaaaa1", name: "표 파일.csv", pane: Some("%3"), dest: None, exec: false, offset: 0, total: 1000, bytes: &data[..400] };
        assert_eq!(receive(&root, &first, &lim, now), Ok(Outcome::More(400)));
        let final_path = root.join("panes/_3/aaaaaaaa1/표 파일.csv");
        assert!(!final_path.exists(), "다 오기 전에는 제 이름으로 안 선다");
        assert_eq!(receive(&root, &first, &lim, now), Ok(Outcome::More(400)), "같은 조각을 다시 보내도 한 번만 쓴다");
        let skip = Chunk { offset: 800, bytes: &data[800..], ..first };
        assert!(receive(&root, &skip, &lim, now).unwrap_err().contains("어긋"));
        let last = Chunk { offset: 400, bytes: &data[400..], ..first };
        assert_eq!(receive(&root, &last, &lim, now), Ok(Outcome::Done(final_path.clone())));
        assert_eq!(std::fs::read(&final_path).unwrap(), data);
        assert_eq!(receive(&root, &last, &lim, now), Ok(Outcome::Done(final_path)), "답을 잃은 마지막 조각 재시도");
        let empty = Chunk { upload: "bbbbbbbb1", name: "빈.txt", pane: Some("%3"), dest: None, exec: false, offset: 0, total: 0, bytes: &[] };
        let Outcome::Done(path) = receive(&root, &empty, &lim, now).unwrap() else { panic!("빈 파일은 한 번에 끝난다") };
        assert_eq!(std::fs::metadata(path).unwrap().len(), 0);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_pane_keeps_its_cap_by_dropping_the_oldest() {
        let root = scratch("cap");
        let lim = limits(1000, u64::MAX, &root);
        let now = SystemTime::now();
        let a = send(&root, &lim, "upload001", "a.bin", Some("%1"), None, &[1; 400], 300, now).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        let b = send(&root, &lim, "upload002", "b.bin", Some("%1"), None, &[2; 400], 300, now).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        let other = send(&root, &lim, "upload003", "c.bin", Some("%2"), None, &[3; 900], 300, now).unwrap();
        let c = send(&root, &lim, "upload004", "d.bin", Some("%1"), None, &[4; 500], 300, now).unwrap();
        assert!(!a.exists(), "가장 오래된 것부터 지운다");
        assert!(b.exists() && c.exists() && other.exists(), "다른 칸 몫은 안 건드린다");
        let big = send(&root, &lim, "upload005", "e.bin", Some("%1"), None, &[5; 1001], 300, now).unwrap_err();
        assert!(big.contains("보다 커요"), "{big}");
        let later = now + super::super::files::ATTACHMENT_KEEP + Duration::from_secs(60);
        send(&root, &lim, "upload006", "f.bin", Some("%1"), None, &[6; 10], 300, later).unwrap();
        assert!(!b.exists() && !c.exists(), "두 주 지난 것은 자리가 남아도 치운다");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn disk_reserve_refuses_before_writing() {
        let root = scratch("disk");
        let lim = limits(1 << 30, 150, &root);
        let error = send(&root, &lim, "upload001", "a.bin", Some("%1"), None, &[1; 100], 300, SystemTime::now()).unwrap_err();
        assert!(error.contains("디스크 여유"), "{error}");
        assert!(!root.join("panes/_1/upload001").exists(), "거절하면 빈 폴더도 안 남긴다");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_real_client_sends_pieces_and_gets_a_path_quoted_for_that_pane() {
        struct Desk;
        impl Backend for Desk {
            fn list_workspaces(&self) -> anyhow::Result<Vec<kasa_socket::backend::WorkspaceInfo>> { Ok(vec![]) }
            fn current_workspace(&self) -> anyhow::Result<Option<kasa_socket::backend::WorkspaceInfo>> { Ok(None) }
            fn list_surfaces(&self) -> anyhow::Result<Vec<kasa_socket::backend::SurfaceInfo>> { Ok(vec![]) }
            fn focus_surface(&self, _: &str) -> anyhow::Result<()> { anyhow::bail!("unexpected") }
            fn split_surface(&self, _: kasa_socket::SplitDirection, _: bool, _: Option<&str>) -> anyhow::Result<kasa_socket::backend::SurfaceInfo> { anyhow::bail!("unexpected") }
            fn send_key(&self, _: Option<&str>, _: &str) -> anyhow::Result<()> { anyhow::bail!("unexpected") }
            fn send_text(&self, _: Option<&str>, _: &str) -> anyhow::Result<()> { anyhow::bail!("unexpected") }
            fn pane_shell(&self, surface: &str) -> Option<String> { (surface == "%2").then(|| "-fish".into()) }
        }
        let root = scratch("e2e");
        let store = root.join("store");
        let backend: Arc<dyn Backend> = Arc::new(Desk);
        let (served_root, home) = (store.clone(), root.clone());
        let app = axum::Router::new().route(
            "/attach-file",
            axum::routing::post(move |q: Query<std::collections::HashMap<String, String>>, req: axum::extract::Request| {
                let (backend, root, home) = (backend.clone(), served_root.clone(), home.clone());
                async move { handle_with(backend, q.0, req, Some(root), limits(1 << 30, u64::MAX, &home)).await }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let file = root.join("it's 큰 파일.bin");
        let data: Vec<u8> = (0..(9u32 << 20) + 3).map(|i| (i % 251) as u8).collect();
        std::fs::write(&file, &data).unwrap();
        let (sent, seen) = tokio::task::spawn_blocking(move || {
            let mut seen = Vec::new();
            let sent = kasa_remote::upload::send_file(&base, &file, kasa_remote::upload::Place::Pane("%2"), |n| seen.push(n)).unwrap();
            (sent, seen)
        })
        .await
        .unwrap();
        assert_eq!(seen, [4 << 20, 8 << 20, data.len() as u64], "조각이 닿을 때마다 진행률");
        assert!(sent.path.starts_with(&store.join("panes/_2").display().to_string()), "{}", sent.path);
        assert!(sent.path.ends_with("it's 큰 파일.bin"));
        assert_eq!(std::fs::read(&sent.path).unwrap(), data);
        assert_eq!(sent.typed, kasa_socket::shell_line::ShellKind::Fish.quote(&sent.path), "그 칸 셸(fish) 문법으로 감싼다");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn copy_to_a_path_is_atomic_and_follows_scp_rules() {
        let root = scratch("dest");
        let home = root.join("home");
        std::fs::create_dir_all(home.join("inbox")).unwrap();
        let lim = limits(10, u64::MAX, &home);
        let now = SystemTime::now();
        let into_dir = send(&root, &lim, "upload001", "보고서.pdf", None, Some("inbox"), &[7; 50], 20, now).unwrap();
        assert_eq!(into_dir, home.join("inbox/보고서.pdf"), "폴더면 그 안에 같은 이름, 칸 상한은 cp 에 안 건다");
        let renamed = send(&root, &lim, "upload002", "보고서.pdf", None, Some("~/inbox/new.pdf"), &[8; 5], 20, now).unwrap();
        assert_eq!(renamed, home.join("inbox/new.pdf"));
        std::fs::write(&renamed, b"old").unwrap();
        let first = Chunk { upload: "upload003", name: "x", pane: None, dest: Some("~/inbox/new.pdf"), exec: false, offset: 0, total: 10, bytes: &[9; 4] };
        receive(&root, &first, &lim, now).unwrap();
        assert_eq!(std::fs::read(&renamed).unwrap(), b"old", "다 오기 전에는 목적지가 그대로");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o111;
            let script = send(&root, &lim, "upload005", "run.sh", None, Some("inbox"), &[1; 50], 20, now).unwrap();
            assert_eq!((mode(&script), mode(&into_dir)), (0o111, 0), "실행 파일만 실행할 수 있게 온다");
            let dropped = send(&root, &lim, "upload006", "run.sh", Some("%3"), None, &[1; 5], 20, now).unwrap();
            assert_eq!(mode(&dropped), 0, "칸에 끌어다 놓은 파일에는 권한을 주지 않는다");
        }
        let missing = send(&root, &lim, "upload004", "a", None, Some("nowhere/a.txt"), &[1], 20, now).unwrap_err();
        assert!(missing.contains("폴더가 없어요"), "{missing}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
