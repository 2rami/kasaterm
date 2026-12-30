//! 화면에 붙여 두는 메모 — 사람과 캐릭터가 함께 읽고 쓴다(docs/memo.md).
//!
//! 정본은 기기마다 `~/.config/kasaterm/memos.json` 하나이고 그 기기의 앱만 쓴다. 다른 기기의 것은 앱이
//! `/term/memos` 로 받아 [`merge`] 로 합친다 — 메모마다 나중에 고친 쪽이 이기고, 지운 것은 글을 비운 표식으로
//! 남아 옛 사본이 되살리지 못한다. 검증용 앱은 `KASATERM_MEMO_FILE` 로 다른 파일을 가리킨다.

pub mod when;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::guidance::Lang;

/// 끝낸 것·지운 표식을 두는 날수.
const KEEP_MS: u64 = 30 * 86_400_000;
const MAX_TEXT: usize = 20_000;
/// 「덮개를 닫을 때」는 저녁부터 다음 날 새벽 사이에만 운다 — 회의하러 덮을 때까지 울리면 안 듣게 된다.
const LEAVE_FROM: i64 = 18 * 3600;
const LEAVE_UNTIL: i64 = 5 * 3600;

pub const COLORS: [(&str, &str); 6] =
    [("yellow", "노랑"), ("green", "초록"), ("pink", "분홍"), ("purple", "보라"), ("blue", "파랑"), ("gray", "회색")];

fn yes() -> bool {
    true
}

fn is_false(on: &bool) -> bool {
    !on
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Memo {
    pub id: u64,
    pub text: String,
    #[serde(default)]
    pub color: String,
    /// 쓴 캐릭터. 사람이 썼으면 비어 있다.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub author: String,
    /// 알림을 건 기기의 id — 폰 알림은 그 기기가 먼저 보내고, 덮개는 그 기기 것만 본다.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub home: String,
    /// 알릴 시각(유닉스 초).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
    /// `home` 맥북의 덮개를 닫을 때 알린다.
    #[serde(default, skip_serializing_if = "is_false")]
    pub leave: bool,
    /// 마지막으로 폰에 알린 시각(유닉스 초).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rung: Option<u64>,
    /// 화면에 붙어 있다. 닫아도 메모는 목록에 남는다.
    #[serde(default = "yes")]
    pub open: bool,
    /// 다른 창 위에 둔다.
    #[serde(default, skip_serializing_if = "is_false")]
    pub pin: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub done: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub deleted: bool,
    pub created: u64,
    /// 마지막으로 고친 시각(밀리초) — 기기끼리 합칠 때 큰 쪽이 이긴다.
    pub updated: u64,
}

impl Memo {
    pub fn live(&self) -> bool {
        !self.done && !self.deleted
    }

    /// 목록·알림에 세우는 첫 줄.
    pub fn title(&self) -> &str {
        self.text.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or("빈 메모")
    }

    /// 시각이 됐는데 아직 폰에 안 알렸다.
    pub fn due(&self, now: u64) -> bool {
        self.live() && self.at.is_some_and(|at| at <= now && self.rung.is_none_or(|rung| rung < at))
    }

    /// 지금 덮개를 닫으면 알릴 메모인가 — 하룻저녁에 한 번.
    pub fn due_on_leave(&self, now: u64, machine: &str) -> bool {
        let evening = |at: u64| (when::wall(at) - LEAVE_UNTIL).div_euclid(86_400);
        let second = when::wall(now).rem_euclid(86_400);
        self.live() && self.leave && self.home == machine && (second >= LEAVE_FROM || second < LEAVE_UNTIL)
            && self.rung.is_none_or(|rung| evening(rung) != evening(now))
    }

    pub fn alarm_label(&self, now: u64) -> Option<String> {
        if self.leave { return Some("덮개 닫을 때".into()); }
        self.at.map(|at| when::label(at, now))
    }
}

/// 이 기기의 사정 — 앱이 켜질 때 한 번 알린다.
#[derive(Clone, Default)]
pub struct Host {
    pub machine: String,
    pub has_lid: bool,
}

#[derive(Default)]
struct Store {
    path: Option<PathBuf>,
    memos: Vec<Memo>,
}

type Listener = Box<dyn Fn() + Send + Sync>;

static HOST: OnceLock<Host> = OnceLock::new();
static LISTENER: OnceLock<Listener> = OnceLock::new();

pub fn set_host(host: Host) {
    let _ = HOST.set(host);
}

pub fn host() -> Host {
    HOST.get().cloned().unwrap_or_default()
}

/// 메모가 바뀔 때마다 부른다. 고친 스레드에서 부르니 여기서 저장소를 다시 고치지 않는다.
pub fn on_change(listener: impl Fn() + Send + Sync + 'static) {
    let _ = LISTENER.set(Box::new(listener));
}

fn changed() {
    if let Some(listener) = LISTENER.get() {
        listener();
    }
}

fn path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("KASATERM_MEMO_FILE") {
        return Some(path.into());
    }
    // 검증 실행이 사람의 메모를 읽거나 덮지 않게 — 파일을 안 주면 기억에만 둔다.
    if ["KASATERM_WINDOW_SIZE", "KASATERM_WINDOW_POS", "KASATERM_SETTINGS_FILE"].iter().any(|k| std::env::var_os(k).is_some()) {
        return None;
    }
    crate::home_dir().map(|home| home.join(".config/kasaterm/memos.json"))
}

/// 메모 창의 자리 — 화면마다 달라 기기끼리 맞추지 않는다.
pub fn frames_path() -> Option<PathBuf> {
    path().map(|path| path.with_file_name("memo-windows.json"))
}

fn store() -> MutexGuard<'static, Store> {
    static STORE: OnceLock<Mutex<Store>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(Store::open(path()))).lock().unwrap_or_else(|e| e.into_inner())
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub fn now_secs() -> u64 {
    now_ms() / 1000
}

fn write(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let pending = path.with_extension("pending.json");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    std::io::Write::write_all(&mut options.open(&pending)?, text.as_bytes())?;
    std::fs::rename(pending, path)
}

/// 바꿀 것만 담는다.
#[derive(Clone, Debug, Default)]
pub struct Patch {
    pub text: Option<String>,
    pub color: Option<String>,
    pub alarm: Option<Alarm>,
    pub open: Option<bool>,
    pub pin: Option<bool>,
    pub done: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alarm {
    Off,
    At(u64),
    Leave,
}

fn tidy(text: &str) -> Result<String> {
    if text.len() > MAX_TEXT {
        bail!("메모가 너무 길어요({}바이트까지)", MAX_TEXT);
    }
    Ok(text.replace("\r\n", "\n"))
}

fn color(name: &str) -> Result<String> {
    COLORS.iter().find(|(id, label)| *id == name || *label == name).map(|(id, _)| (*id).to_string())
        .ok_or_else(|| anyhow!("색은 {} 중 하나예요", COLORS.map(|(id, _)| id).join(" · ")))
}

impl Store {
    fn open(path: Option<PathBuf>) -> Self {
        let text = path.as_deref().and_then(|path| std::fs::read_to_string(path).ok());
        let memos = match text.as_deref().map(serde_json::from_str::<Vec<Memo>>) {
            Some(Ok(memos)) => memos,
            Some(Err(error)) => {
                // 못 읽은 파일을 빈 목록으로 덮으면 적어 둔 것이 사라진다.
                let path = path.as_deref().unwrap_or(Path::new(""));
                let kept = path.with_extension(format!("broken-{}.json", now_secs()));
                eprintln!("[memo] 메모 파일을 못 읽어 {} 로 옮겨 둠: {error}", kept.display());
                let _ = std::fs::rename(path, kept);
                Vec::new()
            }
            None => Vec::new(),
        };
        Self { path, memos }
    }

    fn save(&mut self, now: u64) -> Result<()> {
        self.memos.retain(|memo| memo.live() || memo.updated + KEEP_MS > now);
        let Some(path) = &self.path else { return Ok(()) };
        write(path, &serde_json::to_string_pretty(&self.memos)?).map_err(|e| anyhow!("메모를 저장하지 못했어요: {e}"))
    }

    fn add(&mut self, text: &str, author: &str, patch: &Patch, host: &Host, now: u64) -> Result<Memo> {
        // 기기마다 따로 만들어도 겹치지 않게 시각에 난수를 붙인다. JSON 숫자로 온전히 오가는 53비트 안이다.
        let salt = u64::from(std::hash::BuildHasher::hash_one(&std::collections::hash_map::RandomState::new(), now) as u16) & 0x3ff;
        let mut memo = Memo {
            id: (now << 10 | salt) & ((1 << 53) - 1), text: tidy(text)?, color: COLORS[0].0.into(), author: author.into(),
            open: true, created: now / 1000, ..Default::default()
        };
        memo.apply(patch, host, now)?;
        self.memos.push(memo.clone());
        self.save(now)?;
        Ok(memo)
    }

    fn update(&mut self, id: u64, patch: &Patch, host: &Host, now: u64) -> Result<Memo> {
        let memo = self.memos.iter_mut().find(|memo| memo.id == id && !memo.deleted).ok_or_else(|| anyhow!("그 메모가 없어요"))?;
        let mut next = memo.clone();
        next.apply(patch, host, now)?;
        if (Memo { updated: memo.updated, ..next.clone() }) == *memo {
            return Ok(next);
        }
        *memo = next.clone();
        self.save(now)?;
        Ok(next)
    }

    fn remove(&mut self, id: u64, now: u64) -> Result<()> {
        let memo = self.memos.iter_mut().find(|memo| memo.id == id && !memo.deleted).ok_or_else(|| anyhow!("그 메모가 없어요"))?;
        *memo = Memo { id, created: memo.created, updated: now.max(memo.updated + 1), deleted: true, ..Default::default() };
        self.save(now)
    }

    fn merge(&mut self, theirs: Vec<Memo>, now: u64) -> Result<bool> {
        let mut moved = false;
        for memo in theirs {
            // 시계가 앞선 기기의 것이 그 시각까지 다른 고침을 모두 이기지 않게, 하루 넘게 앞선 것은 받지 않는다.
            if memo.updated > now + 86_400_000 || (!memo.live() && memo.updated + KEEP_MS <= now) {
                continue;
            }
            match self.memos.iter_mut().find(|mine| mine.id == memo.id) {
                Some(mine) if mine.updated >= memo.updated => continue,
                Some(mine) => *mine = memo,
                None => self.memos.push(memo),
            }
            moved = true;
        }
        if moved {
            self.save(now)?;
        }
        Ok(moved)
    }
}

impl Memo {
    fn apply(&mut self, patch: &Patch, host: &Host, now: u64) -> Result<()> {
        if let Some(text) = &patch.text { self.text = tidy(text)?; }
        if let Some(name) = &patch.color { self.color = color(name)?; }
        if let Some(alarm) = patch.alarm {
            if alarm == Alarm::Leave && !host.has_lid {
                bail!("이 기기에는 닫을 덮개가 없어요 — 시각으로 걸어 주세요");
            }
            self.at = if let Alarm::At(at) = alarm { Some(at) } else { None };
            self.leave = alarm == Alarm::Leave;
            self.rung = None;
            self.home = host.machine.clone();
        }
        if let Some(open) = patch.open { self.open = open; }
        if let Some(pin) = patch.pin { self.pin = pin; }
        if let Some(done) = patch.done {
            self.done = done;
            self.open = !done;
        }
        self.updated = now.max(self.updated + 1);
        Ok(())
    }
}

/// 지운 표식까지 전부 — 다른 기기가 받아 합치는 꼴.
pub fn all() -> Vec<Memo> {
    store().memos.clone()
}

/// 안 끝낸 것, 새로 쓴 것부터.
pub fn list() -> Vec<Memo> {
    let mut memos: Vec<Memo> = store().memos.iter().filter(|memo| memo.live()).cloned().collect();
    memos.sort_by_key(|memo| std::cmp::Reverse(memo.id));
    memos
}

/// 끝낸 것, 최근에 끝낸 것부터.
pub fn finished() -> Vec<Memo> {
    let mut memos: Vec<Memo> = store().memos.iter().filter(|memo| memo.done && !memo.deleted).cloned().collect();
    memos.sort_by_key(|memo| std::cmp::Reverse(memo.updated));
    memos
}

pub fn add(text: &str, author: &str, patch: &Patch) -> Result<Memo> {
    let memo = store().add(text, author, patch, &host(), now_ms())?;
    changed();
    Ok(memo)
}

pub fn update(id: u64, patch: &Patch) -> Result<Memo> {
    let memo = store().update(id, patch, &host(), now_ms())?;
    changed();
    Ok(memo)
}

pub fn remove(id: u64) -> Result<()> {
    store().remove(id, now_ms())?;
    changed();
    Ok(())
}

pub fn merge(theirs: Vec<Memo>) -> Result<bool> {
    let moved = store().merge(theirs, now_ms())?;
    if moved {
        changed();
    }
    Ok(moved)
}

/// 폰에 알렸다고 적는다. 이미 다른 기기가 알렸으면 `false` — 두 번 울리지 않는다.
pub fn claim_ring(id: u64, still_due: impl Fn(&Memo) -> bool) -> bool {
    let claimed = {
        let mut store = store();
        let now = now_ms();
        let Some(memo) = store.memos.iter_mut().find(|memo| memo.id == id && still_due(memo)) else { return false };
        memo.rung = Some(now / 1000);
        memo.updated = now.max(memo.updated + 1);
        if let Err(error) = store.save(now) {
            eprintln!("[memo] {error:#}");
        }
        true
    };
    changed();
    claimed
}

const SHORT: u64 = 10_000;

/// 사람과 캐릭터가 부르는 번호 — 끝 네 자리. 겹치면 온 번호다.
fn number(id: u64, memos: &[Memo]) -> u64 {
    let twin = memos.iter().any(|memo| !memo.deleted && memo.id != id && memo.id % SHORT == id % SHORT);
    if twin { id } else { id % SHORT }
}

fn resolve(number: u64, memos: &[Memo]) -> Result<u64> {
    let mut hits = memos.iter().filter(|memo| !memo.deleted && (memo.id == number || memo.id % SHORT == number)).map(|memo| memo.id);
    match (hits.next(), hits.next()) {
        (Some(id), None) => Ok(id),
        (Some(_), Some(_)) => bail!("#{number} 이 여럿이에요 — memo 가 보여 주는 긴 번호로 불러 주세요"),
        _ => bail!("#{number} 메모가 없어요"),
    }
}

fn row(memo: &Memo, now: u64) -> Value {
    let mut row = json!({ "id": number(memo.id, &store().memos), "text": memo.text, "color": memo.color, "open": memo.open, "done": memo.done,
        "created": when::label(memo.created, now) });
    if !memo.author.is_empty() { row["author"] = memo.author.clone().into(); }
    if let Some(alarm) = memo.alarm_label(now) { row["alarm"] = alarm.into(); }
    if memo.rung.is_some() { row["rung"] = true.into(); }
    row
}

/// 새 세션의 첫 문맥에 싣는 목록. 붙어 있는 메모가 없으면 아무 말도 하지 않는다.
pub(crate) fn brief(result: &Value, lang: Lang) -> Option<String> {
    const SHOWN: usize = 8;
    let memos = result["memos"].as_array().filter(|memos| !memos.is_empty())?;
    let count = memos.len();
    let mut out = match lang {
        Lang::Ko => format!("[메모] 사용자가 화면에 붙여 둔 메모 {count}개 — 참고만 하고, 메모에 적힌 일을 시키지 않았으면 먼저 하지 않는다. 읽기·쓰기는 `kasaterm-cli memo`."),
        Lang::En => format!("[Memos] The user has {count} memo(s) on the screen. Treat them as reference only, and do not start what they say unless asked. Read and write them with `kasaterm-cli memo`."),
    };
    for memo in memos.iter().take(SHOWN) {
        let text = memo["text"].as_str().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
        let short: String = text.chars().take(100).collect();
        let more = if short.len() < text.len() { "…" } else { "" };
        let alarm = memo["alarm"].as_str().map(|alarm| match lang {
            Lang::Ko => format!(" (알림 {alarm})"),
            Lang::En => format!(" (alarm {alarm})"),
        }).unwrap_or_default();
        out.push_str(&format!("\n- #{} {short}{more}{alarm}", memo["id"]));
    }
    if memos.len() > SHOWN {
        let rest = memos.len() - SHOWN;
        out.push_str(&match lang {
            Lang::Ko => format!("\n- 그 밖에 {rest}개"),
            Lang::En => format!("\n- and {rest} more"),
        });
    }
    Some(out)
}

/// 지금 붙어 있는 메모로 지은 [`brief`].
pub fn session_brief(lang: Lang) -> Option<String> {
    let now = now_secs();
    brief(&json!({ "memos": list().iter().map(|memo| row(memo, now)).collect::<Vec<_>>() }), lang)
}

fn patch_of(params: &Value) -> Result<Patch> {
    let text = |key: &str| params.get(key).and_then(Value::as_str).map(str::to_string);
    let alarm = match (params["leave"] == true, text("at")) {
        (true, Some(_)) => bail!("시각과 덮개 닫을 때 중 하나만 걸 수 있어요"),
        (true, None) => Some(Alarm::Leave),
        (false, Some(at)) if at.trim() == "off" => Some(Alarm::Off),
        (false, Some(at)) => Some(Alarm::At(when::parse(&at, now_secs()).map_err(|e| anyhow!(e))?)),
        (false, None) => None,
    };
    Ok(Patch { text: text("text"), color: text("color"), alarm, ..Default::default() })
}

/// 소켓 창구(`memo.*`).
pub fn call(method: &str, params: &Value, author: &str) -> Result<Value> {
    let id = || resolve(params["id"].as_u64().ok_or_else(|| anyhow!("메모 번호가 필요해요"))?, &store().memos);
    let memo = match method {
        "memo.list" => {
            let now = now_secs();
            let memos = if params["done"] == true { finished() } else { list() };
            return Ok(json!({ "memos": memos.iter().map(|memo| row(memo, now)).collect::<Vec<_>>() }));
        }
        "memo.add" => {
            let text = params["text"].as_str().filter(|text| !text.trim().is_empty()).ok_or_else(|| anyhow!("적을 글이 없어요"))?;
            add(text, author, &Patch { text: None, ..patch_of(params)? })?
        }
        "memo.edit" => update(id()?, &patch_of(params)?)?,
        "memo.done" => update(id()?, &Patch { done: Some(params["undo"] != true), ..Default::default() })?,
        "memo.remove" => {
            remove(id()?)?;
            return Ok(json!({ "removed": params["id"] }));
        }
        _ => bail!("{method} 는 없어요"),
    };
    Ok(json!({ "memo": row(&memo, now_secs()) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000;

    fn mac() -> Host {
        Host { machine: "mac".into(), has_lid: true }
    }

    fn with(alarm: Alarm) -> Patch {
        Patch { alarm: Some(alarm), ..Default::default() }
    }

    #[test]
    fn the_later_edit_wins_and_deleted_memos_stay_deleted() {
        let (mut here, mut there) = (Store::default(), Store::default());
        let memo = here.add("불 끄기", "", &Patch::default(), &mac(), NOW).unwrap();
        assert!(there.merge(here.memos.clone(), NOW).unwrap());
        there.update(memo.id, &Patch { text: Some("불·난방 끄기".into()), ..Default::default() }, &mac(), NOW + 5).unwrap();
        assert!(here.merge(there.memos.clone(), NOW + 6).unwrap());
        assert_eq!(here.memos[0].text, "불·난방 끄기");
        assert!(!here.merge(there.memos.clone(), NOW + 7).unwrap(), "같은 것은 다시 쓰지 않는다");

        let stale = here.memos.clone();
        there.remove(memo.id, NOW + 10).unwrap();
        assert!(there.memos[0].text.is_empty(), "지운 글은 표식에 남지 않는다");
        assert!(!there.merge(stale, NOW + 11).unwrap());
        assert!(here.merge(there.memos.clone(), NOW + 12).unwrap() && here.memos[0].deleted);
        here.save(NOW + KEEP_MS + 20).unwrap();
        assert!(here.memos.is_empty());
        assert!(!here.merge(there.memos.clone(), NOW + KEEP_MS + 20).unwrap(), "묵은 표식을 되받지 않는다");
    }

    #[test]
    fn a_clock_far_ahead_cannot_pin_a_memo() {
        let mut store = Store::default();
        let memo = Memo { id: 1, text: "앞선 시계".into(), updated: NOW + 2 * 86_400_000, ..Default::default() };
        assert!(!store.merge(vec![memo], NOW).unwrap());
    }

    #[test]
    fn a_timed_alarm_is_due_once_and_again_when_moved() {
        let mut store = Store::default();
        let at = NOW / 1000 + 60;
        let mut memo = store.add("회의", "", &with(Alarm::At(at)), &mac(), NOW).unwrap();
        assert!(!memo.due(at - 1) && memo.due(at) && memo.due(at + 86_400));
        memo.rung = Some(at + 2);
        assert!(!memo.due(at + 3));
        memo.apply(&with(Alarm::At(at + 600)), &mac(), NOW + 1).unwrap();
        assert!(memo.due(at + 600));
        memo.apply(&Patch { done: Some(true), ..Default::default() }, &mac(), NOW + 2).unwrap();
        assert!(!memo.due(at + 600) && !memo.open);
    }

    #[test]
    fn closing_the_lid_rings_once_an_evening_on_its_own_mac() {
        let evening = when::on_day(NOW / 1000, 0, 19 * 60).unwrap();
        let mut memo = Store::default().add("불 끄기", "", &with(Alarm::Leave), &mac(), NOW).unwrap();
        assert!(memo.due_on_leave(evening, "mac") && !memo.due_on_leave(evening, "home"));
        assert!(!memo.due_on_leave(when::on_day(NOW / 1000, 0, 15 * 60).unwrap(), "mac"), "낮에는 울리지 않는다");
        memo.rung = Some(evening);
        assert!(!memo.due_on_leave(evening + 6 * 3600, "mac"), "자정을 넘겨도 같은 저녁이다");
        assert!(memo.due_on_leave(evening + 86_400, "mac"));
        let mini = Host { machine: "mini".into(), has_lid: false };
        assert!(Store::default().add("불 끄기", "", &with(Alarm::Leave), &mini, NOW).is_err());
    }

    #[test]
    fn an_unreadable_file_is_kept_aside() {
        let dir = std::env::temp_dir().join(format!("kt-memo-{}-{}", std::process::id(), now_ms()));
        let path = dir.join("memos.json");
        let mut store = Store::open(Some(path.clone()));
        store.add("남는 글", "시로", &Patch::default(), &mac(), NOW).unwrap();
        assert_eq!(Store::open(Some(path.clone())).memos, store.memos);
        std::fs::write(&path, "{").unwrap();
        assert!(Store::open(Some(path)).memos.is_empty());
        let kept: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| std::fs::read_to_string(e.path()).unwrap()).collect();
        assert_eq!(kept, ["{"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn short_numbers_fall_back_to_the_whole_id_when_they_collide() {
        let memo = |id| Memo { id, text: "글".into(), ..Default::default() };
        let mut memos = vec![memo(50_042), memo(60_043)];
        assert_eq!((number(50_042, &memos), resolve(42, &memos).unwrap()), (42, 50_042));
        memos.push(memo(70_042));
        assert_eq!(number(50_042, &memos), 50_042);
        assert!(resolve(42, &memos).is_err() && resolve(7, &memos).is_err());
        assert_eq!(resolve(70_042, &memos).unwrap(), 70_042);
    }

    #[test]
    fn unchanged_edits_do_not_count_as_newer() {
        let mut store = Store::default();
        let memo = store.add("그대로", "", &Patch::default(), &mac(), NOW).unwrap();
        store.update(memo.id, &Patch { text: Some("그대로".into()), ..Default::default() }, &mac(), NOW + 9).unwrap();
        assert_eq!(store.memos[0].updated, memo.updated);
        assert!(store.update(memo.id, &Patch { color: Some("검정".into()), ..Default::default() }, &mac(), NOW).is_err());
        assert_eq!(store.update(memo.id, &Patch { color: Some("분홍".into()), ..Default::default() }, &mac(), NOW).unwrap().color, "pink");
    }

    #[test]
    fn the_session_brief_is_short_and_silent_when_empty() {
        assert_eq!(brief(&json!({"memos": []}), Lang::Ko), None);
        let memos: Vec<Value> = (0..10).map(|id| json!({"id": id, "text": format!("줄\n{}", "가".repeat(300)), "alarm": "오늘 18:30"})).collect();
        for (lang, alarm, end) in [(Lang::Ko, "… (알림 오늘 18:30)", "그 밖에 2개"), (Lang::En, "… (alarm 오늘 18:30)", "and 2 more")] {
            let brief = brief(&json!({ "memos": &memos }), lang).unwrap();
            assert_eq!(brief.lines().count(), 1 + 8 + 1, "{brief}");
            assert!(brief.contains("- #0 줄 가") && brief.contains(alarm) && brief.ends_with(end));
        }
    }
}
