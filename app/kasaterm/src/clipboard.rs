//! 클립보드 이력 — 하단바가 펼쳐 보이는 「최근에 복사한 것들」.
//!
//! 클립보드는 **한 칸짜리 그릇**이라 다음 복사가 앞의 것을 지운다. 방금 복사한 것을
//! 붙여넣기 전에 다른 것을 복사하면 앞의 것은 되찾을 길이 없고, 그 사고는 조용하다 —
//! 붙여넣어 봐야 안다. 그래서 지나간 것을 앱이 대신 들고 있다가 하단바에서 골라 다시
//! 복사하게 한다(2026-09-06 지시: 「하단바에 만들자 클립보드기능 — 최근 복사한 것들
//! 목록」).
//!
//! **담는 것은 사람의 복사도 포함한다.** 캐릭터가 `kasaterm-cli copy` 로 넣은 것만
//! 쌓으면 정작 사람이 Cmd+C 한 것이 목록에 없어, 「최근 복사한 것」이라는 이름이
//! 거짓이 된다. 그래서 값을 밀어 넣는 문(`remember_as`)과 별개로, 틱에서 클립보드를
//! 들여다보다 바뀌었으면 그것도 같은 목록에 담는다(`poll`).
//!
//! **디스크에 안 남긴다.** 클립보드에는 비밀번호·토큰이 지나간다 — 앱이 그것을 파일로
//! 옮겨 두면 사람이 지운 뒤에도 남는다. 앱이 도는 동안만 기억하고 끄면 잊는다.
//!
//! **비밀값은 가린다.** 토큰·키처럼 생긴 것(`looks_secret`)이나 `copy --secret` 으로
//! 들어온 것은 목록·칩·폰에 앞머리를 안 보이고 꼬리 넉 자만 보인다. 캐릭터는
//! `kasaterm-cli paste --into`·`--env` 로 값을 **안 보고** 쓴다(2026-09-10 지시 「env
//! 키 같은 것도 복사해서 클립보드에 있어 하면 안전하게 쓸 수 있게」) — usemap CLI 의
//! `--clipboard` 와 같은 생각이다: 값이 대화에 한 번 찍히면 되돌릴 수 없다.

use std::sync::{Mutex, OnceLock};

/// 들고 있을 개수. 하단바 팝오버가 한눈에 담을 만큼만 — 더 쌓으면 고르는 일이
/// 붙여넣기보다 오래 걸린다.
pub(crate) const CAP: usize = 20;

/// 한 칸이 삼킬 최대 글자. 화면 한 장을 복사하면 수천 자가 오는데, 그걸 통째로 여러 벌
/// 들고 있을 이유가 없다 — 목록은 **고르는 자리**지 보관함이 아니다. 자른 것은 다시
/// 복사할 때도 잘린 채 나가므로, 자르는 길이를 넉넉히 둔다.
const MAX_CHARS: usize = 4000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Item {
    /// 앱이 도는 동안만 유일하다 — 폰이 「그것」을 집어 갈 손잡이.
    pub id: u64,
    pub text: String,
    pub secret: bool,
    pub when: u64,
}

fn store() -> &'static Mutex<Vec<Item>> {
    static S: OnceLock<Mutex<Vec<Item>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Vec::new()))
}

fn next_id() -> u64 {
    static N: Mutex<u64> = Mutex::new(0);
    let mut n = N.lock().unwrap();
    *n += 1;
    *n
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 폴링이 「이건 이미 봤다」를 가리는 기준. 마지막으로 담은 값의 **클립보드 원문**이다 —
/// 목록 칸은 다듬고 자르지만 이것까지 그러면, 4000자를 넘거나 줄바꿈으로 끝나는 글은
/// 매 틱 새 복사로 보여 기계끼리 초당 몇 번씩 서로 되밀어 넣는다(2026-09-28, 25만 자 글이
/// 맥북·맥미니 사이를 돌며 사람이 복사한 것을 계속 덮었다).
fn last_seen() -> &'static Mutex<String> {
    static S: OnceLock<Mutex<String>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(String::new()))
}

fn already_seen(text: &str) -> bool {
    *last_seen().lock().unwrap() == text
}

/// 다른 기계가 방금 담은 것을 또 밀어 준 것인가. 고치기 전 버전(0.2.1 이하)은 긴 글·줄바꿈
/// 끝 글을 틱마다 새 복사로 읽어 계속 되민다 — 그 버전이 한 대라도 남아 있으면 받는 쪽은
/// 초당 몇 번씩 「○○에서 복사됨」 토스트를 띄웠다(2026-09-28). 같은 글이면 조용히 받는다.
pub(crate) fn is_repeat_push(text: &str) -> bool {
    already_seen(text)
}

/// 시스템 클립보드에 넣기 **전에** 「본 것」으로 적는다. 넣은 뒤에 적으면 그 틈에 틱의
/// `poll` 이 이 글을 사람의 새 복사로 읽어 다른 기계에 되퍼뜨린다.
pub(crate) fn mark_seen(text: &str) {
    *last_seen().lock().unwrap() = text.to_string();
}

pub(crate) fn isolated_probe() -> bool {
    if crate::verification_run() && std::env::var_os("KASATERM_TEST_IMAGE_PREVIEW").is_some() { return true; }
    cfg!(debug_assertions)
        && (std::env::var("KASATERM_CLIPBOARD_PROBE").as_deref() == Ok("1")
            || (crate::verification_run()
                && std::env::var("KASATERM_CHARACTER_PICK_PROBE").as_deref() == Ok("1")))
}

pub(crate) fn probe_copied_text() -> &'static Mutex<String> {
    static S: OnceLock<Mutex<String>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(String::new()))
}

/// 토큰·키처럼 생겼나 — 한 덩어리(공백 없음)에 글자와 숫자가 섞여 길거나, 알려진
/// 머리(`sk-`·`ghp_`·`xox`·`AKIA`·JWT·PEM)로 시작한다. 놓치는 쪽보다 과하게 잡는
/// 쪽이 싸다 — 가려진 것은 `paste --show` 로 풀 수 있지만 찍힌 것은 못 지운다.
pub(crate) fn looks_secret(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() {
        return false;
    }
    if t.starts_with("-----BEGIN") {
        return true;
    }
    let token = match t.split_once('=') {
        // `KEY=value` 한 줄은 값 쪽을 본다.
        Some((k, v)) if !k.contains(char::is_whitespace) && !v.trim().is_empty() => v.trim(),
        _ => t,
    };
    if token.contains(char::is_whitespace) {
        return false;
    }
    const HEADS: [&str; 10] = [
        "sk-", "ghp_", "gho_", "github_pat_", "xox", "AKIA", "ya29.", "eyJ", "AIza", "glpat-",
    ];
    if HEADS.iter().any(|h| token.starts_with(h)) {
        return true;
    }
    let n = token.chars().count();
    if n < 20 || n > 512 {
        return false;
    }
    // 주소·경로는 길어도 비밀이 아니다.
    if token.contains("://") || token.starts_with('/') || token.starts_with('~') {
        return false;
    }
    let letters = token.chars().filter(|c| c.is_ascii_alphabetic()).count();
    let digits = token.chars().filter(|c| c.is_ascii_digit()).count();
    let plain = token.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '+' | '/' | '='));
    plain && letters >= 4 && digits >= 3
}

/// 목록에 담는다. 이미 있는 값이면 **지우고 맨 앞으로** 올린다 — 같은 것을 다시
/// 복사하면 그건 지금 쓰는 것이라, 목록 아래에 묻혀 있으면 안 된다. `secret` 이
/// `None` 이면 생김새로 판정하고, 한 번 비밀이었던 것은 다시 담겨도 비밀로 남는다.
pub(crate) fn remember_as(text: &str, secret: Option<bool>) -> Option<Item> {
    mark_seen(text);
    let text = text.trim_end_matches(['\n', '\r']);
    if text.trim().is_empty() {
        return None;
    }
    let text: String = if text.chars().count() > MAX_CHARS {
        text.chars().take(MAX_CHARS).collect()
    } else {
        text.to_string()
    };
    let mut v = store().lock().unwrap();
    let was_secret = v.iter().any(|i| i.text == text && i.secret);
    v.retain(|i| i.text != text);
    let item = Item {
        id: next_id(),
        secret: secret.unwrap_or_else(|| looks_secret(&text)) || was_secret,
        text,
        when: now_secs(),
    };
    v.insert(0, item.clone());
    v.truncate(CAP);
    Some(item)
}

/// 지금 목록. 최근 것이 앞이다.
pub(crate) fn history() -> Vec<Item> {
    store().lock().unwrap().clone()
}

pub(crate) fn get(id: u64) -> Option<Item> {
    store().lock().unwrap().iter().find(|i| i.id == id).cloned()
}

/// 폰·CLI 가 받는 목록 — 본문은 안 싣고 미리보기만(비밀은 가린 채).
pub(crate) fn json_list() -> Vec<serde_json::Value> {
    history()
        .iter()
        .map(|i| {
            serde_json::json!({
                "id": i.id,
                "preview": preview_item(i, 80),
                "secret": i.secret,
                "chars": i.text.chars().count(),
                "when": i.when,
            })
        })
        .collect()
}

/// 클립보드를 들여다보고 바뀌었으면 담는다. 틱에서 부른다.
///
/// 반환은 「목록이 늘었나」 — 부른 쪽이 화면을 다시 그릴지 정하는 데 쓴다. 매 틱
/// 다시 그리면 노는 화면이 계속 깨어난다.
pub(crate) fn poll() -> bool {
    if isolated_probe() { return false; }
    let token = change_token();
    if token.is_some_and(|t| t == LOOKED.load(std::sync::atomic::Ordering::Relaxed)) { return false; }
    let Ok(mut cb) = arboard::Clipboard::new() else {
        return false;
    };
    let read = cb.get_text();
    // 다른 앱이 쥐고 있어 못 연 번호는 적지 않는다 — 다음 틱에 다시 연다.
    if let Some(t) = token.filter(|_| !matches!(read, Err(arboard::Error::ClipboardOccupied))) {
        LOOKED.store(t, std::sync::atomic::Ordering::Relaxed);
    }
    // 글이 없는 클립보드(그림만 있거나 빈 것)는 조용히 넘긴다 — 오류가 아니다.
    let Ok(text) = read else {
        return false;
    };
    if text.trim().is_empty() || already_seen(&text) {
        return false;
    }
    // 사람이 이 기계에서 복사한 것 — 다른 기계에도 나눠 준다. 다른 기계가 밀어 준
    // 것은 `remember_as` 가 last_seen 을 먼저 맞춰 두므로 여기 안 걸린다(되돌이 없음).
    let item = remember_as(&text, None);
    share(&text, item.is_some_and(|i| i.secret));
    true
}

/// 마지막으로 읽은 클립보드 번호(0 = 아직 없음).
static LOOKED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Windows 는 클립보드를 열 때마다 다른 앱과 다투고(열기 실패면 arboard 가 잠깐씩 쉬며 다시 연다), 소유자가 늦게
/// 내주는 글이면 읽기가 그 앱을 기다린다. 이 일은 메인 스레드 틱에서 300ms 마다 돌아 타자를 밀었다 — 클립보드가 바뀐
/// 번호가 달라졌을 때만 연다. 번호를 못 얻으면(0) 예전처럼 매번 연다.
#[cfg(windows)]
fn change_token() -> Option<u32> {
    Some(unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() }).filter(|t| *t != 0)
}

#[cfg(not(windows))]
fn change_token() -> Option<u32> {
    None
}

/// 이 기계에서 새로 담긴 것을 다른 기계에 나눈다 — 폰과는 이미 나누고 있었고(폰이 붙은
/// 기계 것을 본다), 기계끼리는 이것으로 잇는다(2026-09-14 지시). 다른 기계에서 온 것은
/// 부르지 않는다 — 그건 `clipboard_set_from_peer` 가 담기만 한다.
pub(crate) fn share(text: &str, secret: bool) {
    if isolated_probe() { return; }
    kasa_device::machines::share_clipboard(text.to_string(), secret);
}

fn set_system(text: &str) -> Option<()> {
    if isolated_probe() {
        *probe_copied_text().lock().unwrap() = text.to_string();
        return Some(());
    }
    let mut cb = arboard::Clipboard::new().ok()?;
    cb.set_text(text.to_string()).ok()
}

pub(crate) fn remove(id: u64) {
    store().lock().unwrap().retain(|item| item.id != id);
}

// 픽셀 폭으로 나누므로 공백 없는 URL과 한글도 같은 경계 안에 머문다.
pub(crate) fn wrap_text(text: &str, width: f32, mut measure: impl FnMut(&str) -> f32) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.replace('\t', "    ").split('\n') {
        let mut line = String::new();
        for c in paragraph.trim_end_matches('\r').chars() {
            let mut next = line.clone();
            next.push(c);
            if !line.is_empty() && measure(&next) > width.max(1.0) {
                lines.push(std::mem::take(&mut line));
            }
            line.push(c);
        }
        lines.push(line);
    }
    lines
}

/// id 로 고른다 — 폰이 「그것을 PC 클립보드로」 할 때.
pub(crate) fn pick_id(id: u64) -> Option<Item> {
    let item = get(id)?;
    set_system(&item.text)?;
    remember_as(&item.text, Some(item.secret))
}

/// 지금 클립보드(맨 앞)가 비밀인가 — `paste` 가 값을 찍기 전에 묻는다.
pub(crate) fn current_is_secret(text: &str) -> bool {
    history().first().is_some_and(|i| i.text == text && i.secret) || looks_secret(text)
}

/// 한 줄로 눕힌 미리보기 — 하단바 칩과 팝오버 줄이 함께 쓴다. 줄바꿈·연속 공백을
/// 한 칸으로 접는다: 목록은 내용을 **알아보는** 자리지 읽는 자리가 아니고, 접지 않으면
/// 화면 한 장을 복사한 칸이 목록을 통째로 밀어낸다.
pub(crate) fn preview(text: &str, max: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    let head: String = flat.chars().take(max.saturating_sub(1)).collect();
    format!("{head}…")
}

/// 비밀은 꼬리 넉 자만 — 「어느 키인지」는 알아보되 값은 안 새게.
pub(crate) fn masked(text: &str) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let n = flat.chars().count();
    if n <= 8 {
        return "••••••".to_string();
    }
    let tail: String = flat.chars().skip(n - 4).collect();
    format!("••••{tail}")
}

pub(crate) fn preview_item(item: &Item, max: usize) -> String {
    if item.secret {
        format!("비밀 · {}", masked(&item.text))
    } else {
        preview(&item.text, max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 목록은 전역 하나라 테스트끼리 겹치면 서로의 항목을 본다 — 한 번에 하나만.
    fn lock() -> std::sync::MutexGuard<'static, ()> {
        static L: Mutex<()> = Mutex::new(());
        let g = L.lock().unwrap_or_else(|e| e.into_inner());
        store().lock().unwrap().clear();
        g
    }

    fn texts() -> Vec<String> {
        history().into_iter().map(|i| i.text).collect()
    }

    #[test]
    fn wrapping_preserves_multiline_text_and_breaks_long_tokens() {
        let text = "긴한글본문\nhttps://example.com/abcdef\n\n끝";
        let lines = wrap_text(text, 4.0, |s| s.chars().count() as f32);
        assert!(lines.iter().all(|s| s.chars().count() <= 4));
        assert_eq!(lines.concat(), text.replace('\n', ""));
        assert!(lines.contains(&String::new()));
    }

    #[test]
    fn removal_uses_identity_after_new_copies_shift_rows() {
        let _guard = lock();
        let first = remember_as("first", None).unwrap();
        let second = remember_as("second", None).unwrap();
        remember_as("third", None);
        remove(first.id);
        assert!(get(first.id).is_none());
        assert_eq!(get(second.id).unwrap().text, "second");
    }

    /// 같은 것을 다시 복사하면 목록이 늘지 않고 **맨 앞으로 올라온다** — 지금 쓰는
    /// 것이 아래에 묻히면 다음에 또 찾아야 한다.
    #[test]
    fn re_copying_moves_the_entry_to_the_front_without_growing() {
        let _g = lock();
        remember_as("가", None);
        remember_as("나", None);
        remember_as("가", None);
        assert_eq!(texts(), vec!["가".to_string(), "나".to_string()]);
    }

    /// 빈 글과 공백뿐인 글은 안 담는다 — 클립보드가 잠깐 비는 순간이 목록을 채우면
    /// 정작 찾던 것이 상한에 밀려 빠진다.
    #[test]
    fn blank_copies_never_enter_the_list() {
        let _g = lock();
        remember_as("", None);
        remember_as("   \n ", None);
        assert!(history().is_empty());
    }

    /// 상한을 넘으면 오래된 것부터 빠진다.
    #[test]
    fn the_list_stops_at_the_cap() {
        let _g = lock();
        for i in 0..(CAP + 5) {
            remember_as(&format!("항목{i}"), None);
        }
        let h = texts();
        assert_eq!(h.len(), CAP);
        assert_eq!(h[0], format!("항목{}", CAP + 4), "최근 것이 앞");
    }

    /// 미리보기는 줄바꿈을 눕히고 길면 자른다 — 화면 한 장을 복사한 칸이 목록을
    /// 밀어내지 않게.
    #[test]
    fn preview_flattens_and_truncates() {
        assert_eq!(preview("한 줄\n둘째 줄", 20), "한 줄 둘째 줄");
        assert_eq!(preview("가나다라마바사", 4), "가나다…");
        // 꼬리 줄바꿈만 있는 글은 자를 것이 없다.
        assert_eq!(preview("짧다\n", 20), "짧다");
    }

    /// 토큰처럼 생긴 것은 비밀로 잡고, 문장·주소·짧은 낱말은 아니다.
    #[test]
    fn secrets_are_recognised_by_shape() {
        assert!(looks_secret("sk-ant-api03-abcdefghijklmnop"));
        assert!(looks_secret("OPENAI_KEY=abcdefghij1234567890KLMNOP"));
        assert!(looks_secret("eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxIn0.abc"));
        assert!(looks_secret("A1b2C3d4E5f6G7h8I9j0K1l2"));
        assert!(!looks_secret("https://example.com/a/very/long/path/with/digits/123456"));
        assert!(!looks_secret("이건 그냥 문장이다 1234567890 abcdefg"));
        assert!(!looks_secret("git commit -m 'fix'"));
        assert!(!looks_secret("/Users/kasa/Desktop/momewomo/kasaterm/app/src/main.rs"));
    }

    /// 목록에는 자르고 다듬어 담아도, 폴링은 방금 담은 원문을 이미 본 것으로 안다 —
    /// 아니면 긴 글·줄바꿈으로 끝나는 글이 매 틱 다시 담기고 다른 기계로 되밀린다.
    #[test]
    fn long_or_newline_ended_copies_are_seen_once() {
        let _g = lock();
        let long = "가".repeat(MAX_CHARS + 10);
        let item = remember_as(&long, None).unwrap();
        assert_eq!(item.text.chars().count(), MAX_CHARS);
        assert!(already_seen(&long));
        remember_as("끝에 줄바꿈\n", None);
        assert!(already_seen("끝에 줄바꿈\n"));
        assert!(!already_seen("끝에 줄바꿈"));
    }

    /// 이전 버전 기계가 같은 긴 글을 틱마다 되밀어도 두 번째부터는 되풀이로 읽힌다 — 받는
    /// 쪽이 그때마다 토스트를 띄우면 화면이 「복사됨」으로 도배된다.
    #[test]
    fn a_peer_pushing_the_same_text_again_is_a_repeat() {
        let _g = lock();
        let long = format!("{}\n", "a b ".repeat(MAX_CHARS));
        assert!(!is_repeat_push(&long));
        remember_as(&long, None);
        assert!(is_repeat_push(&long));
        assert!(!is_repeat_push("사람이 새로 복사한 것"));
    }

    /// 비밀은 목록에서 꼬리만 보이고, 한 번 비밀이면 다시 담겨도 비밀이다.
    #[test]
    fn secret_items_stay_masked() {
        let _g = lock();
        let item = remember_as("plain-looking-value", Some(true)).unwrap();
        assert!(item.secret);
        assert_eq!(preview_item(&item, 40), "비밀 · ••••alue");
        let again = remember_as("plain-looking-value", None).unwrap();
        assert!(again.secret, "한 번 비밀이면 계속 비밀");
        assert_eq!(history().len(), 1);
        assert_eq!(masked("short"), "••••••");
    }
}
