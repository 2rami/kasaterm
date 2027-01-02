//! 기계 명부 — 학생을 옮겨 다니게 할 「다른 기계」들의 정본.
//!
//! remoteboard(원격 kasaterm 의 board 를 합쳐 오는 것)와 별개다. 여기 항목은
//! **pane 호스트(kasa-serve-web)의 주소**이고, 이사(migrate)의 목적지·쿠모
//! 이사 탭의 기계 목록·경로 매핑(roots)이 전부 이 파일 하나를 본다.
//!
//! 설정: `~/.config/kasaterm/machines.json`
//! ```json
//! [{"label":"맥미니","base":"http://127.0.0.1:18791",
//!   "roots":{"/Users/kasa/Desktop/momewomo":"/Users/miku/momewomo"}},
//!  {"label":"나쵸네코","ssh":"nachoneko"}]
//! ```
//! 둘째 꼴이 설정 화면이 적는 것이다(2026-09-07 지시 「ssh 연결이랑 이름 붙이기를
//! 설정에서」): `ssh` 대상만 있으면 앱이 그 기계의 kasaterm(8765)로 가는 터널을
//! 스스로 들고(`tunnel_loop`) `base` 를 그 터널로 잡는다. 화면공유 주소(host)와
//! 경로 매핑(roots: 이쪽 홈 → 저쪽 홈)도 ssh 로 한 번 물어 채운다. `base` 를 손으로
//! 적은 항목(옛 launchd 터널)은 그대로 존중한다.
//! env `KASATERM_MACHINES`(같은 JSON)가 우선 — 검증용 인스턴스가 사용자 설정을
//! 안 건드리고 가짜 원격을 가리키기 위해서다(다른 격리 env 들과 같은 규율).
//!
//! ⚠️ 원격 상태는 요청 시점에 묻지 않는다 — remoteboard 와 같은 이유다. 쿠모가
//! 몇 초마다 폴링하는데 기계가 꺼져 있으면 그 폴링마다 타임아웃만큼 응답이 선다.
//! 백그라운드 루프가 미리 받아 두고, `snapshot()` 은 캐시만 즉시 읽는다.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::Value;

mod display;
mod link;
mod power;
pub use display::{DisplayIdentity, display_identity};

const POLL_EVERY: Duration = Duration::from_secs(5);
const FETCH_TIMEOUT: Duration = Duration::from_secs(4);
/// `/term/changes` 롱폴 한 번의 길이. 관문 우회는 답 머리를 20초까지만 기다린다.
const CHANGES_WAIT_SECS: u64 = 15;
/// 이보다 오래 소식이 없으면 offline 으로 표시한다. 폴링 두 번을 놓쳐도 살아
/// 있게 여유를 둔다(순간 부하로 한 번 늦는 것과 꺼진 것을 가른다).
const STALE_AFTER: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, PartialEq)]
pub struct Machine {
    pub label: String,
    /// 공용 관문의 업링크가 쓰는 영구 id. 설정에 직접 있거나 `/version`에서 배운다.
    pub machine_id: Option<String>,
    /// pane 호스트 주소(`http://127.0.0.1:18791`) — /term/* 가 사는 곳.
    pub base: String,
    /// 그 기계의 **진짜** 주소(`user@10.1.2.3` 꼴 허용) — 화면공유(vnc://) 등
    /// HTTP 창구 밖의 문에 쓴다. base 는 대개 SSH 터널(127.0.0.1)이라 못 쓴다.
    /// 명부의 `host` 값, 없으면 base 의 호스트가 루프백이 아닐 때만 유도. 빈값 가능.
    pub host: String,
    /// IP KVM 웹 주소(예: `https://10.1.21.150/kvm/`) — 있으면 「화면 보기」가
    /// 화면공유 대신 이 문을 연다(사용자 지시 2026-09-01). KVM 은 OS 밖 물리 콘솔이라
    /// 로그인 전·부팅 화면까지 보인다 — 화면공유는 그 기계 OS 가 살아 있어야 한다.
    pub kvm: Option<String>,
    /// 로컬 경로 → 그 기계 경로. 긴 접두부터 맞춘다 — nacho-neko 처럼 부모와
    /// 다른 자리에 사는 레포를 부모 규칙보다 먼저 잡기 위해서다.
    pub roots: Vec<(String, String)>,
    /// 본진 — 순정 `claude` 가 이 기계 태생으로 간다(셰임의 home 디스패치).
    /// 옵트인이라 기본 false 고, **한 기계에만** 걸어야 한다: 서로가 서로를
    /// 본진으로 걸면 스폰이 두 기계 사이를 무한히 오간다(가드가 없다 — 명부는
    /// 기계마다 따로라 코드가 원천 차단할 수 없다).
    pub home: bool,
    /// ssh 대상(`nachoneko`·`user@10.0.0.5`). 있고 `base` 가 없으면 앱이 터널을 든다.
    pub ssh: Option<String>,
    /// 그 기계의 카사크롬 다리(8777)가 **이쪽에서** 닿는 로컬 포트. 손으로 든 터널
    /// (미니에서 본 맥북 = 18800)이면 여기 적고, 없으면 `ssh` 가 있을 때 앱이
    /// `chrome_tunnel_port` 로 포워드를 든다. 「카사크롬이 쓰는 크롬」 설정이 본다.
    pub chrome_port: Option<u16>,
    /// ssh 열쇠 파일. 비어 있으면 기본 열쇠로 가고, 그게 거절되면 `~/.ssh` 의 열쇠를
    /// 하나씩 대 보아 맞는 것을 여기 적어 둔다(`ensure_meta`) — 열쇠 로그인만 받는
    /// 기계(윈도우 sshd)를 별칭 없이 `user@host` 만으로 넣기 위해서(2026-09-07 지시).
    pub key: Option<String>,
    /// `base` 가 이 앱의 자동 터널(`tunnel_loop`)인가 — 그 항목만 터널을 스폰한다.
    pub tunneled: bool,
    /// ssh 주소로 붙인 기기(`machines connect ssh://…`)의 서버 소켓 — 저쪽엔 카사텀 앱이 없고
    /// `kasa-serve-web` 이 이 소켓만 연다. 있으면 터널이 8765 대신 이 소켓을 끌어오고, 서버가 꺼져 있으면 띄운다.
    pub serve_socket: Option<String>,
    /// 명부 파일이 아니라 **상대가 알려 와서** 생긴 항목(`announce_guest`). 그쪽 ssh 가
    /// 여기로 되돌아오는 포트(-R)를 열어 두어 이쪽은 ssh 없이도 그 카사텀에 닿는다.
    /// 알림이 끊기면 저절로 빠지고, 설정 화면에서 고치거나 지울 것이 없다.
    pub guest: bool,
    /// 같은 계정으로 로그인해 허락받은 컴퓨터(`roster`) — ssh 없이 카사넷으로만 잇는다. `base` 는 기기를 가르는
    /// 열쇠일 뿐 그 포트를 듣는 것은 없다.
    pub account: bool,
}

/// 되돌아오는 포트 — 상대 기계에서 이쪽 카사텀(8765)으로 오는 `-R` 의 번호.
/// 이쪽 이름에서 결정적으로 뽑아 재시작·고아 ssh 재사용 뒤에도 같은 번호를 알린다
/// (`-R 0:` 으로 받아 오면 stderr 를 읽어야 하고, 고아를 그대로 쓰는 길에선 번호를
/// 잃는다). 앞쪽 터널(18900 대)과 겹치지 않게 19000 대.
pub fn reverse_port(self_label: &str) -> u16 {
    let mut h: u32 = 0x811c_9dc5;
    for b in self_label.as_bytes() {
        h ^= *b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    19000 + (h % 500) as u16
}

/// 이 기계가 남에게 알릴 이름 — 컴퓨터 이름(설정 > 공유의 그 이름). 검증용 인스턴스는
/// `KASATERM_SELF_LABEL` 로 바꿔 단다(두 리그가 같은 이름으로 서로 알리면 한 항목이 된다).
pub fn self_label() -> String {
    static L: OnceLock<String> = OnceLock::new();
    L.get_or_init(kasa_collab::env::machine_label).clone()
}

/// 지금 도는 버전의 빌드 표식. 앱이 부팅 때 git 리비전(`KASATERM_GIT_REV`)을 넣어 준다 —
/// kasa-http 는 자기 build.rs 가 없고, 앱과 같은 워크스페이스 커밋에서 구워지므로 앱의
/// 것이 곧 이 크레이트의 것이다. 안 넣었으면 크레이트 버전으로 물러선다.
pub fn set_build_id(id: &str) {
    let _ = build_slot().set(id.trim().to_string());
}
pub fn build_id() -> String {
    build_slot()
        .get()
        .cloned()
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string())
}
/// 두 빌드 표식이 같은 커밋인가. git 짧은 해시는 저장소마다 길이가 다르다(맥 8자리, Windows CI 7자리 — 같은
/// 커밋이 「빌드 다름」으로 떴다) — 둘 다 해시면 짧은 쪽이 긴 쪽의 앞이면 같다. 고친 작업 트리(`+`)는 그 표시까지 같아야 한다.
pub fn same_build(a: &str, b: &str) -> bool {
    fn split(s: &str) -> (&str, bool) {
        let s = s.trim();
        s.strip_suffix('+').map_or((s, false), |h| (h, true))
    }
    let ((ha, da), (hb, db)) = (split(a), split(b));
    let hash = |h: &str| h.len() >= 7 && h.chars().all(|c| c.is_ascii_hexdigit());
    if da != db {
        return false;
    }
    if hash(ha) && hash(hb) {
        let (short, long) = if ha.len() <= hb.len() { (ha, hb) } else { (hb, ha) };
        return long.to_ascii_lowercase().starts_with(&short.to_ascii_lowercase());
    }
    ha == hb
}

fn build_slot() -> &'static OnceLock<String> {
    static B: OnceLock<String> = OnceLock::new();
    &B
}

/// 상대가 알려 온 기계. `at` 이 GUEST_FORGET 을 넘어야 목록에서 빠진다. 켜짐·꺼짐은
/// 이 표가 아니라 폴링 캐시가 가른다 — 여기서 30초 만에 지우던 때는 망이 잠깐 흔들릴
/// 때마다 그 기기가 목록·보드에서 통째로 사라졌다가 돌아왔다(2026-09-27, 한 부팅에 수십 번).
#[derive(Clone)]
struct Guest {
    base: String,
    host: String,
    home: String,
    build: String,
    kasanet: String,
    at: Instant,
}

impl Guest {
    fn says_the_same(&self, other: &Guest) -> bool {
        (&self.base, &self.host, &self.home, &self.build, &self.kasanet) == (&other.base, &other.host, &other.home, &other.build, &other.kasanet)
    }
}
const GUEST_FORGET: Duration = Duration::from_secs(600);
fn guests() -> &'static Mutex<HashMap<String, Guest>> {
    static G: OnceLock<Mutex<HashMap<String, Guest>>> = OnceLock::new();
    G.get_or_init(|| Mutex::new(HashMap::new()))
}

/// `POST /machines/announce` 의 본체 — 상대가 「나는 <label>, 이 포트로 오면 된다」고
/// 알려 온다. 포트는 상대 ssh 가 이 기계에 열어 둔 `-R` 이라 루프백으로 닿는다.
/// `kasanet` 은 그 기기의 카사넷 id. 처음이거나 지난번과 다른 말이면 true — 부른 쪽은 그때만 한 바퀴를 앞당긴다.
/// 상대는 바퀴마다 알려 오므로, 받을 때마다 앞당기면 서로 명부에 든 두 기기가 쉬지 않고 되묻는다.
pub fn announce_guest(label: &str, port: u16, host: &str, home: &str, build: &str, kasanet: &str) -> bool {
    let label = label.trim();
    if label.is_empty() || port == 0 {
        return false;
    }
    let guest = Guest {
        base: format!("http://127.0.0.1:{port}"),
        host: host.trim().to_string(),
        home: home.trim().to_string(),
        build: build.trim().to_string(),
        kasanet: kasanet.trim().to_string(),
        at: Instant::now(),
    };
    let Ok(mut g) = guests().lock() else { return false };
    let before = g.insert(label.to_string(), guest.clone());
    if before.is_none() {
        eprintln!("[machines] {label} 이(가) 알려 옴: 127.0.0.1:{port} (빌드 {build})");
    }
    let news = before.is_none_or(|before| !before.says_the_same(&guest));
    if news {
        GUESTS_VERSION.fetch_add(1, Ordering::Relaxed);
    }
    news
}

/// 알려 온 기계들을 명부 항목으로. 파일 명부와 이름이 겹치면 파일 쪽이 이긴다 —
/// 손으로 적은 ssh·roots 가 더 많은 것을 안다.
fn guest_machines(taken: &[String]) -> Vec<Machine> {
    let Ok(mut g) = guests().lock() else { return Vec::new() };
    g.retain(|_, v| v.at.elapsed() < GUEST_FORGET);
    let my_home = kasa_socket::home_var().unwrap_or_default();
    g.iter()
        .filter(|(label, _)| !taken.contains(label))
        .map(|(label, v)| Machine {
            label: label.clone(),
            machine_id: None,
            base: v.base.clone(),
            host: v.host.clone(),
            kvm: None,
            roots: if my_home.is_empty() || v.home.is_empty() {
                Vec::new()
            } else {
                vec![(my_home.clone(), v.home.clone())]
            },
            home: false,
            ssh: None,
            key: None,
            tunneled: false,
            serve_socket: None,
            chrome_port: None,
            guest: true,
            account: false,
        })
        .collect()
}

/// 계정 명단에서 온 컴퓨터(`roster::apply`).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AccountMachine {
    pub machine_id: String,
    pub label: String,
    /// 그 기기가 알린 카사넷 주소.
    pub node: Value,
}

static ACCOUNT_MACHINES: Mutex<Vec<AccountMachine>> = Mutex::new(Vec::new());
/// 기기 id → 그 기기의 홈 폴더. 이어진 뒤 그 기기에 직접 묻는다.
static ACCOUNT_HOMES: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());

/// 믿는 컴퓨터 목록을 바꿔 끼우고 카사넷 길을 연다. 명부에 이미 있는 기기면 그 항목의 길에 주소만 알려 줘, ssh 가 안
/// 닿아도 이어지게 한다.
pub fn set_account_machines(list: Vec<AccountMachine>) {
    let listed = listed_ids();
    for machine in &list {
        let known = listed.iter().find(|(_, id)| *id == machine.machine_id);
        match known {
            Some((base, _)) => crate::kasanet::learn_listed(base, &machine.node),
            None => crate::kasanet::learn_account(&account_base(&machine.machine_id), &machine.node),
        }
    }
    let changed = {
        let mut slot = ACCOUNT_MACHINES.lock().unwrap_or_else(|e| e.into_inner());
        let changed = *slot != list;
        *slot = list;
        changed
    };
    if changed {
        roster_written();
        poke();
    }
}

/// 명부 파일의 기기마다 주소와 기기 id. 이번에 아직 안 닿은 기기는 지난번에 배운 id 로 채운다.
fn listed_ids() -> Vec<(String, String)> {
    let list = listed_machines();
    let remembered = link::remembered_ids();
    let cached = cache().lock().map(|c| list.iter().map(|m| c.get(&m.label).and_then(|s| s.machine_id.clone())).collect::<Vec<_>>()).unwrap_or_default();
    list.into_iter()
        .zip(cached.into_iter().chain(std::iter::repeat(None)))
        .filter_map(|(m, cached)| {
            let id = m.machine_id.or(cached).or_else(|| remembered.get(m.ssh.as_deref()?.trim()).cloned())?;
            Some((m.base, id))
        })
        .collect()
}

/// 계정 컴퓨터의 자리 주소. 기기 id 에서 뽑아 앱을 다시 켜도 같다 — 거울과 세션 복원이 이 주소로 기기를 찾는다.
fn account_base(machine_id: &str) -> String {
    let hash = machine_id.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
    format!("http://127.0.0.1:{}", 17100 + hash % 1500)
}

fn account_machines(list: &[Machine]) -> Vec<Machine> {
    let listed: Vec<String> = listed_ids().into_iter().map(|(_, id)| id).collect();
    let homes = ACCOUNT_HOMES.lock().unwrap_or_else(|e| e.into_inner());
    let my_home = kasa_socket::home_var().unwrap_or_default();
    let mut taken: HashSet<String> = list.iter().map(|m| m.label.clone()).collect();
    ACCOUNT_MACHINES.lock().unwrap_or_else(|e| e.into_inner()).iter()
        .filter(|m| !listed.contains(&m.machine_id))
        .map(|m| {
            // 이름이 겹치면 번호를 붙인다 — 목록과 명령이 이름으로 기기를 찾는다.
            let name = if m.label.trim().is_empty() { "이름 없는 기기" } else { m.label.trim() };
            let label = std::iter::once(name.to_string()).chain((2..).map(|n| format!("{name} {n}"))).find(|l| !taken.contains(l)).unwrap_or_default();
            taken.insert(label.clone());
            let roots = homes.get(&m.machine_id).filter(|_| !my_home.is_empty()).map(|home| vec![(my_home.clone(), home.clone())]).unwrap_or_default();
            Machine {
                label,
                machine_id: Some(m.machine_id.clone()),
                base: account_base(&m.machine_id),
                host: String::new(),
                kvm: None,
                roots,
                home: false,
                ssh: None,
                chrome_port: None,
                key: None,
                tunneled: false,
                serve_socket: None,
                guest: false,
                account: true,
            }
        })
        .collect()
}

/// 알려 온 기계의 빌드 표식(알림에 실려 온 것) — 폴링이 `/version` 을 못 물었을 때의 폴백.
fn guest_build(label: &str) -> Option<String> {
    guests().lock().ok()?.get(label).map(|g| g.build.clone())
}

/// 자동 터널의 로컬 포트 — 라벨에서 결정적으로 뽑는다(파일에 안 적어도 재시작마다
/// 같은 번호). 손으로 만든 launchd 터널(18791·18795…)과 겹치지 않게 18900 대.
pub fn tunnel_port(label: &str) -> u16 {
    let mut h: u32 = 0x811c_9dc5;
    for b in label.as_bytes() {
        h ^= *b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    18900 + (h % 90) as u16
}

/// 그 기계 카사크롬 다리(8777)로 가는 앱 포워드의 로컬 포트 — `tunnel_port` 와 같은
/// 규칙, 다른 대역(19600). 명부에 `chrome_port` 를 적으면 그것이 이긴다.
pub fn chrome_tunnel_port(label: &str) -> u16 {
    let mut h: u32 = 0x811c_9dc5;
    for b in label.as_bytes() {
        h ^= *b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    19600 + (h % 90) as u16
}

/// 이 기계의 카사크롬 다리 포트(확장 ↔ 브리지, kasachrome/extension/port.js 와 같다).
pub const KASACHROME_PORT: u16 = 8777;

/// 사람에게 보여 줄 페이지가 갈 곳 — `""` 이면 「카사크롬이 쓰는 크롬」과 같은 기계,
/// `"phone"` 이면 폰(쪽지+알림). 폰에는 학생이 조작할 크롬이 없어 이 둘은 갈라 둔다:
/// 학생 도구가 쓰는 크롬은 그대로 두고 `open` 의 도착지만 폰으로 간다(2026-09-10 지시
/// 「폰일 때는 폰에서도 볼 수 있게」). 이 기계 주소(localhost 등)는 폰이 못 여니
/// 쪽지에 넣기 전에 quicktunnel 로 바깥 주소를 받는다(2026-09-17).
pub const OPEN_TARGET_PHONE: &str = "phone";

pub fn open_url_target() -> String {
    kasa_characters::character::read_setting_str("open_url_target")
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

pub fn opens_on_phone() -> bool {
    open_url_target() == OPEN_TARGET_PHONE
}

/// 설정 「카사크롬이 쓰는 크롬」 — 명부의 기계 라벨, 빈 문자열이면 이 기계.
pub fn kasachrome_machine() -> String {
    kasa_characters::character::read_setting_str("kasachrome_machine")
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// 고른 기계의 크롬 다리가 이쪽에서 닿는 로컬 포트. 명부에 없거나 갈 길이 없으면 None.
/// `chrome_port` 만 적힌 항목(base·ssh 없음 — 미니에서 본 맥북처럼 손 터널 `-R` 로만
/// 닿는 기계)은 `parse` 가 기계로 안 세우므로 원문 명부에서 따로 찾는다.
pub fn kasachrome_target_port(label: &str) -> Option<u16> {
    if let Some(m) = find(label) {
        return m
            .chrome_port
            .or_else(|| m.ssh.as_ref().map(|_| chrome_tunnel_port(&m.label)));
    }
    chrome_only_entries()
        .into_iter()
        .find(|(l, _)| l == label)
        .map(|(_, p)| p)
}

/// 명부에서 `chrome_port` 만 있는 항목 — (라벨, 포트).
fn chrome_only_entries() -> Vec<(String, u16)> {
    entries()
        .iter()
        .filter(|e| e.get("base").and_then(|v| v.as_str()).is_none_or(str::is_empty))
        .filter(|e| e.get("ssh").and_then(|v| v.as_str()).is_none_or(str::is_empty))
        .filter_map(|e| {
            let label = e.get("label")?.as_str()?.trim().to_string();
            let port = e.get("chrome_port")?.as_u64()? as u16;
            (!label.is_empty()).then_some((label, port))
        })
        .collect()
}

/// 「카사크롬이 쓰는 크롬」 후보 — 다리로 갈 길이 있는 기계(ssh 나 chrome_port)만.
pub fn kasachrome_candidates() -> Vec<String> {
    let mut out: Vec<String> = listed_machines()
        .into_iter()
        .filter(|m| m.ssh.is_some() || m.chrome_port.is_some())
        .map(|m| m.label)
        .collect();
    for (label, _) in chrome_only_entries() {
        if !out.contains(&label) {
            out.push(label);
        }
    }
    out
}

/// Explicit selection never falls back to a different computer.
pub fn kasachrome_bridge_urls() -> Vec<String> {
    kasachrome_bridge_urls_for(&kasachrome_machine())
}

pub fn kasachrome_bridge_urls_for(chosen: &str) -> Vec<String> {
    if chosen.is_empty() {
        vec![format!("ws://127.0.0.1:{KASACHROME_PORT}")]
    } else {
        kasachrome_target_port(chosen)
            .map(|port| vec![format!("ws://127.0.0.1:{port}")])
            .unwrap_or_default()
    }
}

/// ssh 로 한 번 물어 둔 그 기계의 정체 — 화면공유 주소(hostname)와 홈 폴더.
#[derive(Clone, Default)]
struct RemoteMeta {
    hostname: String,
    home: String,
}
fn meta_cache() -> &'static Mutex<HashMap<String, RemoteMeta>> {
    static C: OnceLock<Mutex<HashMap<String, RemoteMeta>>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 명부 모양 JSON(파일·env 와 같은 꼴)을 기계 목록으로 — 파일을 거치지 않고 판정을 검사할 때 쓴다.
pub fn parse_listed(v: &Value) -> Vec<Machine> {
    parse(v)
}

fn parse(v: &Value) -> Vec<Machine> {
    let Some(arr) = v.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|m| {
            if m.get("account_sync_unresolved").and_then(Value::as_bool) == Some(true) { return None; }
            let label = m.get("label")?.as_str()?.trim().to_string();
            if label.is_empty() {
                return None;
            }
            let ssh = m
                .get("ssh")
                .and_then(|s| s.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty());
            let explicit_base = m
                .get("base")
                .and_then(|b| b.as_str())
                .map(|b| b.trim().trim_end_matches('/').to_string())
                .filter(|b| !b.is_empty());
            let tunneled = explicit_base.is_none() && ssh.is_some();
            let serve_socket = m
                .get("serve_socket")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| s.starts_with('/'))
                .map(str::to_string);
            let chrome_port = m.get("chrome_port").and_then(|v| v.as_u64()).map(|n| n as u16);
            let base = match explicit_base {
                Some(b) => b,
                None if ssh.is_some() => format!("http://127.0.0.1:{}", tunnel_port(&label)),
                None => return None,
            };
            let meta = ssh
                .as_ref()
                .and_then(|t| meta_cache().lock().ok()?.get(t).cloned())
                .unwrap_or_default();
            let host = m
                .get("host")
                .and_then(|h| h.as_str())
                .map(|h| h.trim().to_string())
                .filter(|h| !h.is_empty())
                .or_else(|| (!meta.hostname.is_empty()).then(|| meta.hostname.clone()))
                .unwrap_or_else(|| {
                    let h = base
                        .trim_start_matches("http://")
                        .trim_start_matches("https://")
                        .split(['/', ':'])
                        .next()
                        .unwrap_or("");
                    if h == "127.0.0.1" || h == "localhost" {
                        String::new()
                    } else {
                        h.to_string()
                    }
                });
            let mut roots: Vec<(String, String)> = m
                .get("roots")
                .and_then(|r| r.as_object())
                .map(|o| {
                    o.iter()
                        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                        .collect()
                })
                .unwrap_or_default();
            // ssh 항목에 규칙이 없으면 「이쪽 홈 → 저쪽 홈」 하나를 기본으로 —
            // ~/Desktop/… 이 저쪽 같은 자리에 앉는다. 저쪽 홈은 tunnel_loop 가 ssh 로
            // 한 번 물어 두며, 아직 못 물었으면 규칙 없이 간다(이사가 그때 「roots 에
            // 규칙을」로 서고, 몇 초 뒤 다시 누르면 된다).
            if roots.is_empty() && ssh.is_some() && !meta.home.is_empty() {
                if let Ok(home) = kasa_socket::home_var() {
                    roots.push((home, meta.home.clone()));
                }
            }
            // 긴 접두가 먼저 이겨야 한다 — 정렬을 여기서 굳혀 두면 매핑 함수는
            // 앞에서부터 첫 일치를 집으면 된다.
            roots.sort_by_key(|(l, _)| std::cmp::Reverse(l.len()));
            let kvm = m
                .get("kvm")
                .and_then(|k| k.as_str())
                .map(|k| k.trim().to_string())
                .filter(|k| !k.is_empty());
            let home = m.get("home").and_then(|h| h.as_bool()).unwrap_or(false);
            let key = m
                .get("key")
                .and_then(|k| k.as_str())
                .map(|k| k.trim().to_string())
                .filter(|k| !k.is_empty());
            let machine_id = m
                .get("machine_id")
                .and_then(|value| value.as_str())
                .map(str::trim)
                .filter(|value| {
                    (8..=128).contains(&value.len())
                        && value
                            .bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
                })
                .map(str::to_string);
            Some(Machine {
                label,
                machine_id,
                base,
                host,
                roots,
                kvm,
                home,
                ssh,
                key,
                tunneled,
                serve_socket,
                chrome_port,
                guest: false,
                account: false,
            })
        })
        .collect()
}

pub use kasa_socket::machines_path;

/// 설정 화면용 — 파일의 항목을 **있는 그대로**(모르는 필드 포함) 준다. 화면이
/// 아는 필드(label·ssh)만 고치고 나머지는 되돌려 써야 손으로 적은 roots·kvm 이
/// 안 날아간다.
pub fn entries() -> Vec<Value> {
    let Some(path) = machines_path() else {
        return Vec::new();
    };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
}

/// 설정 화면용 — 항목 전부를 파일에 쓴다(통째 교체). 폴링·터널은 매 바퀴 파일을
/// 다시 읽으므로 재시작 없이 다음 바퀴부터 반영된다.
pub fn save_entries(list: &[Value]) -> std::io::Result<()> {
    let Some(path) = machines_path() else {
        return Err(std::io::Error::other("격리 인스턴스(KASATERM_MACHINES)에선 명부를 안 쓴다"));
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(&Value::Array(list.to_vec()))?;
    // 주소를 못 푼 동기화 항목은 `parse` 가 빼므로 원문의 이름으로 견준다 — 빠뜨리면 지운 기기가 「명부에서 빠짐」으로 남는다.
    let labels = |entries: &[Value]| entries.iter().filter_map(|e| link::entry_label(e).map(str::to_string)).collect::<HashSet<_>>();
    let kept = labels(list);
    let dropped: Vec<String> = labels(&entries()).into_iter().filter(|label| !kept.contains(label)).collect();
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, path)?;
    roster_written();
    link::forget(dropped);
    Ok(())
}

/// ssh 주소로 붙인 기기를 명부에 올리고 그 이름을 돌려준다(`machines connect ssh://…` 의 마지막 걸음).
/// 같은 ssh 주소가 이미 있으면 그 항목의 이름·열쇠·경로 규칙을 살리고 서버 소켓만 고친다 — 다시 붙여도
/// 기기가 둘이 되지 않는다. 다른 기기가 같은 이름을 쓰면 거절한다(이름이 곧 `machines connect <이름>` 의 주소다).
pub fn register_ssh(label: &str, ssh: &str, serve_socket: &str) -> Result<String, String> {
    let path = machines_path().ok_or("이 실행은 기기 명부를 쓰지 않아요(KASATERM_MACHINES)")?;
    let label = label.trim();
    if label.is_empty() || label.chars().count() > 64 || label.chars().any(char::is_control) {
        return Err("기기 이름은 줄바꿈 없이 64자까지예요".into());
    }
    if !serve_socket.starts_with('/') {
        return Err(format!("서버 소켓은 절대 경로여야 해요: {serve_socket}"));
    }
    let same = |a: &str, b: &str| {
        let norm = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
        norm(a) == norm(b)
    };
    let chosen = crate::account_sync::local::edit_json(&path, serde_json::json!([]), |value| {
        let list = value.as_array_mut().ok_or("기기 명부 파일을 읽지 못했어요")?;
        if let Some(entry) = list.iter_mut().find(|e| e.get("ssh").and_then(Value::as_str) == Some(ssh)) {
            let object = entry.as_object_mut().ok_or("기기 항목을 읽지 못했어요")?;
            object.insert("serve_socket".into(), Value::String(serve_socket.into()));
            object.remove("base");
            object.remove("account_sync_unresolved");
            return Ok(object.get("label").and_then(Value::as_str).unwrap_or(label).to_string());
        }
        if list.iter().any(|e| e.get("label").and_then(Value::as_str).is_some_and(|l| same(l, label))) {
            return Err(format!("「{label}」 이름의 기기가 이미 있어요 — --name 으로 다른 이름을 주세요"));
        }
        list.push(serde_json::json!({ "label": label, "ssh": ssh, "serve_socket": serve_socket }));
        Ok(label.to_string())
    })?;
    roster_written();
    poke();
    Ok(chosen)
}

// ── 자동 터널 ────────────────────────────────────────────────────────────

struct Tunnel {
    child: std::process::Child,
    target: String,
    port: u16,
    /// 띄운 시각 — 금방 죽었으면(30초 안) 「안 닿는 기계」로 보고 재시도를 늦춘다.
    spawned: Instant,
    /// ssh 의 stderr — 죽었을 때 사유를 여기서 읽는다.
    err: std::path::PathBuf,
}
fn tunnels() -> &'static Mutex<HashMap<String, Tunnel>> {
    static T: OnceLock<Mutex<HashMap<String, Tunnel>>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(HashMap::new()))
}
/// 되돌아오는 길(`-R`)은 앞쪽(`-L`)과 다른 ssh 로 든다. 한 ssh 에 같이 실으면, 망이 흔들린
/// 뒤 저쪽 sshd 가 옛 세션으로 그 포트를 아직 쥐고 있을 때 새 ssh 가 `remote port forwarding
/// failed` 로 곧장 죽어 이쪽에서 저쪽을 보는 길까지 같이 끊겼다(2026-09-27 재현).
fn reverse_tunnels() -> &'static Mutex<HashMap<String, Tunnel>> {
    static T: OnceLock<Mutex<HashMap<String, Tunnel>>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(HashMap::new()))
}
/// 라벨 → 마지막 스폰 시각. 죽자마자 다시 띄우면 안 닿는 기계에 초당 ssh 를 쏜다.
fn last_spawn() -> &'static Mutex<HashMap<String, Instant>> {
    static L: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
    L.get_or_init(|| Mutex::new(HashMap::new()))
}
const TUNNEL_TICK: Duration = Duration::from_secs(3);
const TUNNEL_RETRY: Duration = Duration::from_secs(8);
const META_RETRY: Duration = Duration::from_secs(60);
/// 이 안에 죽은 터널은 「안 닿는 기계」다 — 연달아 그러면 재시도를 8→16→32→60초로
/// 늦춘다. 안 그러면 꺼진 기계에 몇 초마다 ssh 를 쏘고 로그가 그 줄로만 찬다
/// (2026-09-16 실측: 한 시간에 「끊김 — 다시 연다」 2만 줄).
const TUNNEL_SHORT_LIFE: Duration = Duration::from_secs(30);
const TUNNEL_RETRY_MAX: Duration = Duration::from_secs(60);
/// 라벨 → 연속 단명 횟수.
fn fail_streak() -> &'static Mutex<HashMap<String, u32>> {
    static F: OnceLock<Mutex<HashMap<String, u32>>> = OnceLock::new();
    F.get_or_init(|| Mutex::new(HashMap::new()))
}
fn retry_after(streak: u32) -> Duration {
    let mult = 1u32 << streak.min(3);
    (TUNNEL_RETRY * mult).min(TUNNEL_RETRY_MAX)
}

fn ssh_output(args: &[&str]) -> Option<String> {
    ssh_run(args).ok()
}

/// ssh 한 번 — 성공이면 stdout, 실패면 stderr(거절 이유). 열쇠를 찾을 때 「거절」과
/// 「안 닿음」을 갈라야 해서 이유를 돌려준다.
fn ssh_run(args: &[&str]) -> Result<String, String> {
    let out = kasa_socket::process::no_window_command("ssh")
        .args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=8"])
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// 열쇠를 지정하는 ssh 인자. `IdentitiesOnly` 가 없으면 ssh 가 기본 열쇠들을 먼저
/// 대 보다 서버 쪽 시도 한도에 걸려 정작 맞는 열쇠 차례가 안 온다.
fn key_args(key: Option<&str>) -> Vec<String> {
    match key {
        Some(k) if !k.is_empty() => vec![
            "-i".to_string(),
            k.to_string(),
            "-o".to_string(),
            "IdentitiesOnly=yes".to_string(),
        ],
        _ => Vec::new(),
    }
}

/// `~/.ssh` 의 개인 열쇠 후보 — `.pub` 짝이 있는 파일만(config·known_hosts 는 빠진다).
fn candidate_keys() -> Vec<String> {
    let Ok(home) = kasa_socket::home_var() else { return Vec::new() };
    let dir = std::path::Path::new(&home).join(".ssh");
    let Ok(rd) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut keys: Vec<String> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "pub"))
        .filter_map(|p| {
            let private = p.with_extension("");
            private.is_file().then(|| private.to_string_lossy().to_string())
        })
        .collect();
    keys.sort();
    keys
}

/// 찾아낸 열쇠를 명부에 적는다 — 다음 터널·다음 실행이 그걸로 간다.
fn remember_key(target: &str, key: &str) {
    let Some(path) = machines_path() else { return };
    let _ = crate::account_sync::local::edit_json(&path, serde_json::json!([]), |value| {
        for entry in value.as_array_mut().ok_or("machine list invalid")? {
            if entry.get("ssh").and_then(Value::as_str) == Some(target) {
                if let Some(object) = entry.as_object_mut() {
                    object.insert("key".into(), Value::String(key.into()));
                }
            }
        }
        Ok(())
    });
    roster_written();
}

/// 그 ssh 대상의 hostname(화면공유 주소)과 홈을 한 번 물어 둔다. 실패는 60초에
/// 한 번만 다시 — 안 닿는 기계에 매 바퀴 ssh 를 쏘지 않게.
fn ensure_meta(target: &str, key: Option<&str>, control: &[String]) {
    static TRIED: OnceLock<Mutex<HashMap<String, Instant>>> = OnceLock::new();
    let tried = TRIED.get_or_init(|| Mutex::new(HashMap::new()));
    let known = meta_cache()
        .lock()
        .ok()
        .and_then(|c| c.get(target).cloned())
        .is_some_and(|m| !m.home.is_empty());
    if known {
        return;
    }
    if let Ok(mut t) = tried.lock() {
        if t.get(target).is_some_and(|at| at.elapsed() < META_RETRY) {
            return;
        }
        t.insert(target.to_string(), Instant::now());
    }
    // `ssh -G` 는 접속 없이 설정만 푼다 — alias 뒤의 진짜 주소가 여기서 나온다.
    let hostname = ssh_output(&["-G", target])
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("hostname "))
                .map(|h| h.trim().to_string())
        })
        .unwrap_or_default();
    let run = |kargs: &[String], cmd: &str| {
        let mut args: Vec<&str> = control.iter().chain(kargs).map(String::as_str).collect();
        args.extend([target, cmd]);
        ssh_run(&args)
    };
    // 로그인 확인은 `exit 0` — 어느 셸(sh·cmd·PowerShell)에서나 성공한다. 홈을
    // 묻는 명령으로 확인하면 윈도우 sshd(cmd)에선 열쇠가 맞아도 `printf` 가 없어
    // 실패로 보여 열쇠를 영영 못 찾았다(2026-09-07 실측).
    let mut kargs = key_args(key);
    let logged_in = match run(&kargs, "exit 0") {
        Ok(_) => true,
        // 기본 열쇠가 거절됐다 — `~/.ssh` 의 열쇠를 하나씩 대 본다. 안 닿는 기계엔
        // 안 한다(열쇠마다 8초 타임아웃이 쌓인다).
        Err(why) if key.is_none() && why.contains("Permission denied") => {
            let mut ok = false;
            for k in candidate_keys() {
                let ka = key_args(Some(&k));
                if run(&ka, "exit 0").is_ok() {
                    eprintln!("[machines] {target} 열쇠 찾음: {k}");
                    remember_key(target, &k);
                    kargs = ka;
                    ok = true;
                    break;
                }
            }
            ok
        }
        Err(_) => false,
    };
    // 홈 — sh 가 먼저, 없으면 cmd(윈도우). 둘 다 안 되면 빈값(roots 규칙 없이 간다).
    let home = if logged_in {
        run(&kargs, "printf %s \"$HOME\"")
            .ok()
            .filter(|h| !h.is_empty())
            .or_else(|| run(&kargs, "echo %USERPROFILE%").ok())
            .map(|h| h.trim().to_string())
            .filter(|h| !h.is_empty() && !h.contains("%USERPROFILE%"))
            .unwrap_or_default()
    } else {
        String::new()
    };
    if let Ok(mut c) = meta_cache().lock() {
        let e = c.entry(target.to_string()).or_default();
        if !hostname.is_empty() {
            e.hostname = hostname;
        }
        if !home.is_empty() {
            e.home = home;
        }
    }
}

/// 감시꾼(sh)을 걷는다 — **TERM 으로**. `Child::kill` 은 SIGKILL 이라 trap 이 못 돌아
/// 밑의 ssh 가 고아로 남는다(2026-09-09 실측: 앱을 곱게 끝냈는데 크롬 포워드 ssh 가
/// 살아 있었다). TERM 뒤 잠깐 기다리고, 그래도 남으면 그때 KILL.
/// ssh 의 stderr 를 받아 두는 곳 — 로컬 포트(와 갈래)마다 하나라 터널끼리 안 겹친다.
fn tunnel_err_path(tag: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("kasaterm-tunnel-{tag}.err"))
}

/// 죽은 터널의 사유 한 줄. ssh 는 거절·포워드 실패를 stderr 에만 남기는데 그걸 버리던
/// 때는 「끊김」만 보여 원인을 가를 수 없었다. 양자내성 경고(`**` 줄)는 사유가 아니다.
fn tunnel_death_reason(err: &std::path::Path) -> Option<String> {
    let text = std::fs::read_to_string(err).ok()?;
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("**"))
        .last()
        .map(|l| l.chars().take(160).collect())
}

/// 그 기기의 앞쪽 터널이 살아 있나, 죽었으면 ssh 가 남긴 사유. 연결 기록이 「ssh 길 끊김」과
/// 「앱 꺼짐」을 가르는 근거다.
///
/// 이 앱이 띄운 것만 세면 안 된다. 다시 뜬 앱은 앞 앱이 남긴 ssh 가 그 포트를 듣고 있으면 새로 열지 않고 이어 쓴다
/// (`tunnel_tick`). 그 터널을 모르는 척해 멀쩡한 길이 「ssh 길 끊김」으로 떴다.
fn tunnel_state(label: &str) -> (bool, Option<String>) {
    let port = tunnel_port(label);
    let ours = tunnels()
        .lock()
        .ok()
        .and_then(|mut t| t.get_mut(label).map(|tun| matches!(tun.child.try_wait(), Ok(None))))
        .unwrap_or(false);
    let alive = ours || local_port_open(port);
    let reason = (!alive).then(|| tunnel_death_reason(&tunnel_err_path(&port.to_string()))).flatten();
    (alive, reason)
}

fn stop_watched(tun: &mut Tunnel) {
    let pid = tun.child.id();
    let _ = kasa_socket::process::no_window_command("kill")
        .arg(pid.to_string())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    for _ in 0..40 {
        if let Ok(Some(_)) = tun.child.try_wait() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = tun.child.kill();
    let _ = tun.child.wait();
}

/// ssh 를 sh 감시꾼 밑에 띄운다 — 앱이 SIGTERM·크래시로 죽으면 `exiting`
/// (stop_tunnels)이 안 돌아 ssh 가 고아로 남는다(2026-09-07 실측: 격리 앱을
/// kill 하니 18945 터널이 그대로 살아 있었다). macOS 엔 부모 죽음 신호가 없어
/// 감시꾼이 앱 pid($PPID)를 3초마다 보고 없어지면 ssh 를 걷는다. 감시꾼 자신이
/// TERM 을 받아도(stop_tunnels) trap 이 ssh 를 같이 걷는다. `forwards` 는
/// `-L`/`-R` 인자 그대로.
fn spawn_watched_ssh(
    kargs: &[String],
    forwards: &[String],
    target: &str,
    err_log: &std::path::Path,
) -> std::io::Result<std::process::Child> {
    kasa_socket::process::no_window_command("sh")
        .arg("-c")
        .arg(
            // `sleep 3 & wait $!` — 그냥 `sleep 3` 이면 TERM 이 와도 sleep 이 끝나야
            // trap 이 돌아, 3초 안에 KILL 폴백이 먼저 오면 ssh 가 고아로 남는다.
            "p=\"\"; trap 'kill $p 2>/dev/null; exit 0' TERM INT\n\
ssh \"$@\" 2>\"$KASA_TUNNEL_ERR\" & p=$!\n\
while kill -0 $PPID 2>/dev/null && kill -0 $p 2>/dev/null; do sleep 3 & wait $!; done\n\
kill $p 2>/dev/null; wait $p 2>/dev/null",
        )
        .arg("kasaterm-tunnel")
        .arg("-N")
        .args(kargs)
        .args([
            "-o",
            "BatchMode=yes",
            "-o",
            "ExitOnForwardFailure=yes",
            // 끊긴 터널을 알아채는 데 20초×3 이면 1분이다 — 그동안 프로세스는 살아 있어 다시
            // 열지도 않고 기기만 「안 닿음」으로 남았다. 5초×3 이면 15초.
            "-o",
            "ServerAliveInterval=5",
            "-o",
            "ServerAliveCountMax=3",
            "-o",
            "ConnectTimeout=8",
        ])
        .args(forwards)
        .arg(target)
        .env("KASA_TUNNEL_ERR", err_log)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
}

/// 「카사크롬이 쓰는 크롬」이 다른 기계면 그 기계의 다리(8777)로 가는 포워드를 든다.
/// 명부에 `chrome_port` 가 적힌 기계(손으로 든 터널)나 `ssh` 없는 기계는 앱이 들
/// 것이 없다. 고른 기계가 바뀌면 옛 포워드는 걷는다.
fn chrome_tunnel_tick() {
    let chosen = kasachrome_machine();
    let want = find(&chosen).filter(|m| m.chrome_port.is_none()).and_then(|m| {
        Some((m.label.clone(), m.ssh.clone()?, chrome_tunnel_port(&m.label), m.key.clone()))
    });
    let Ok(mut t) = chrome_tunnels().lock() else { return };
    t.retain(|label, tun| {
        let keep = want
            .as_ref()
            .is_some_and(|(l, tg, p, _)| l == label && *tg == tun.target && *p == tun.port);
        if !keep {
            stop_watched(tun);
            eprintln!("[machines] {label} 크롬 포워드 걷음(설정이 바뀜)");
        }
        keep
    });
    let Some((label, target, port, key)) = want else { return };
    // 열쇠는 8765 터널과 같은 길 — 기본 열쇠가 거절되면 ~/.ssh 에서 맞는 것을 찾아
    // 명부에 적어 둔다(base 가 손 터널이라 8765 터널이 안 도는 기계는 여기서 처음 찾는다).
    ensure_meta(&target, key.as_deref(), &[]);
    let key = key.or_else(|| {
        entries()
            .iter()
            .find(|e| e.get("ssh").and_then(|v| v.as_str()) == Some(target.as_str()))
            .and_then(|e| e.get("key").and_then(|v| v.as_str()).map(str::to_string))
    });
    let kargs = key_args(key.as_deref());
    if let Some(tun) = t.get_mut(&label) {
        match tun.child.try_wait() {
            Ok(None) => return,
            _ => {
                eprintln!(
                    "[machines] {label} 크롬 포워드 끊김 — 다시 연다{}",
                    tunnel_death_reason(&tun.err).map(|r| format!(" · {r}")).unwrap_or_default()
                );
                t.remove(&label);
            }
        }
    }
    let retry_key = format!("chrome:{label}");
    if let Ok(mut l) = last_spawn().lock() {
        if l.get(&retry_key).is_some_and(|at| at.elapsed() < TUNNEL_RETRY) {
            return;
        }
        l.insert(retry_key, Instant::now());
    }
    if std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        Duration::from_millis(300),
    )
    .is_ok()
    {
        return;
    }
    let forwards = vec!["-L".to_string(), format!("{port}:127.0.0.1:{KASACHROME_PORT}")];
    let err = tunnel_err_path(&port.to_string());
    match spawn_watched_ssh(&kargs, &forwards, &target, &err) {
        Ok(child) => {
            eprintln!("[machines] {label} 크롬 포워드 염: 127.0.0.1:{port} → {target}:{KASACHROME_PORT}");
            t.insert(label, Tunnel { child, target, port, spawned: Instant::now(), err });
        }
        Err(e) => eprintln!("[machines] {label} 크롬 포워드 스폰 실패: {e}"),
    }
}

fn chrome_tunnels() -> &'static Mutex<HashMap<String, Tunnel>> {
    static T: OnceLock<Mutex<HashMap<String, Tunnel>>> = OnceLock::new();
    T.get_or_init(|| Mutex::new(HashMap::new()))
}

/// 살아 있으면 true. 죽었으면 `key` 의 연속 단명 횟수를 올리고 사유와 함께 한 줄 남긴 뒤
/// 표에서 뺀다 — 첫 끊김은 바로, 연속 단명은 8번마다 한 줄만.
fn reap_tunnel(map: &mut HashMap<String, Tunnel>, label: &str, key: &str, what: &str) -> bool {
    let Some(tun) = map.get_mut(label) else { return false };
    if matches!(tun.child.try_wait(), Ok(None)) {
        return true;
    }
    let short = tun.spawned.elapsed() < TUNNEL_SHORT_LIFE;
    let streak = fail_streak()
        .lock()
        .map(|mut f| {
            let e = f.entry(key.to_string()).or_default();
            *e = if short { e.saturating_add(1) } else { 0 };
            *e
        })
        .unwrap_or(0);
    if streak <= 1 || streak % 8 == 0 {
        eprintln!(
            "[machines] {label} {what} 끊김 — {}초 뒤 다시 연다{}{}",
            retry_after(streak).as_secs(),
            if streak > 1 { format!(" (연속 {streak}번째)") } else { String::new() },
            tunnel_death_reason(&tun.err).map(|r| format!(" · {r}")).unwrap_or_default()
        );
    }
    map.remove(label);
    false
}

/// 연속 단명에 맞춘 대기가 지났으면 이번 시도 시각을 적고 true.
fn spawn_due(key: &str) -> bool {
    let wait = fail_streak()
        .lock()
        .map(|f| retry_after(f.get(key).copied().unwrap_or(0)))
        .unwrap_or(TUNNEL_RETRY);
    let Ok(mut l) = last_spawn().lock() else { return true };
    if l.get(key).is_some_and(|at| at.elapsed() < wait) {
        return false;
    }
    l.insert(key.to_string(), Instant::now());
    true
}

fn tunnel_tick() {
    let want: Vec<(String, String, u16, Option<String>, Option<String>)> = listed_machines()
        .into_iter()
        .filter(|m| m.tunneled)
        .filter_map(|m| {
            Some((m.label.clone(), m.ssh.clone()?, tunnel_port(&m.label), m.key.clone(), m.serve_socket.clone()))
        })
        .collect();
    let Ok(mut t) = tunnels().lock() else { return };
    let Ok(mut r) = reverse_tunnels().lock() else { return };
    // 명부에서 빠졌거나 대상이 바뀐 터널은 걷는다. ssh 주소 기기는 되돌아오는 길을 들지 않는다.
    for (map, reverse) in [(&mut *t, false), (&mut *r, true)] {
        map.retain(|label, tun| {
            let keep = want.iter().any(|(l, tg, p, _, sock)| {
                l == label && *tg == tun.target && *p == tun.port && !(reverse && sock.is_some())
            });
            if !keep {
                stop_watched(tun);
                eprintln!("[machines] {label} 터널 걷음(명부에서 빠짐)");
            }
            keep
        });
    }
    for (label, target, port, key, serve_socket) in want {
        let control = if serve_socket.is_some() { kasa_socket::ssh_host::control_args() } else { Vec::new() };
        ensure_meta(&target, key.as_deref(), &control);
        // 열쇠는 ensure_meta 가 방금 찾아 적었을 수 있다 — 파일에서 다시 읽는다.
        let key = key.or_else(|| {
            entries()
                .iter()
                .find(|e| e.get("ssh").and_then(|v| v.as_str()) == Some(target.as_str()))
                .and_then(|e| e.get("key").and_then(|v| v.as_str()).map(str::to_string))
        });
        let mut kargs = key_args(key.as_deref());
        kargs.extend(control);
        // 저쪽 서버가 꺼졌으면(재부팅·누가 끔) `-L` 은 연결마다 실패할 뿐 ssh 는 안 죽는다. 비밀번호 기기는 포워드를
        // 마스터가 쥐어 터널 프로세스가 아예 없다. 그래서 프로세스가 아니라 폴링이 답을 받았는지로 보고 서버부터 다시 띄운다.
        if let Some(sock) = serve_socket.as_deref() {
            let key = format!("serve:{label}");
            if answered_recently(&label) {
                if let Ok(mut f) = fail_streak().lock() {
                    f.remove(&key);
                }
            } else if local_port_open(port) && spawn_due(&key) {
                bump_fail_streak(&key);
                if let Err(why) = ensure_serve(&target, &kargs, sock) {
                    eprintln!("[machines] {label} 서버 다시 띄우기 실패 — {why}");
                }
            }
        }
        // 그 포트를 이미 누가 듣고 있으면(앱이 죽으며 남긴 고아 ssh, 또는 같은 명부를
        // 든 다른 인스턴스) 그걸 그냥 쓴다 — ExitOnForwardFailure 로 새 ssh 는 곧장
        // 죽어 8초마다 헛스폰만 돌고, base 는 그 고아가 이미 살리고 있다.
        if !reap_tunnel(&mut t, &label, &label, "터널") && spawn_due(&label) && !local_port_open(port) {
            let err = tunnel_err_path(&port.to_string());
            let forward = match serve_socket.as_deref() {
                Some(sock) => {
                    // 저쪽 서버가 없으면 먼저 띄운다. 못 띄우면 이번 바퀴는 터널을 안 들고, 그 까닭을 연결 기록이
                    // 읽는 자리(터널 stderr)에 남긴다.
                    if let Err(why) = ensure_serve(&target, &kargs, sock) {
                        let _ = std::fs::write(&err, format!("{why}\n"));
                        bump_fail_streak(&label);
                        eprintln!("[machines] {label} 서버를 못 띄움 — {why}");
                        continue;
                    }
                    format!("{port}:{sock}")
                }
                None => format!("{port}:127.0.0.1:8765"),
            };
            let forwards = ["-L".to_string(), forward.clone()];
            match spawn_watched_ssh(&kargs, &forwards, &target, &err) {
                Ok(child) => {
                    eprintln!("[machines] {label} 터널 염: 127.0.0.1:{forward} ({target})");
                    t.insert(label.clone(), Tunnel { child, target: target.clone(), port, spawned: Instant::now(), err });
                }
                Err(e) => eprintln!("[machines] {label} 터널 스폰 실패: {e}"),
            }
        }
        if serve_socket.is_some() {
            continue;
        }
        // 되돌아오는 길 — 저쪽에서 이쪽 카사텀으로 오는 `-R`. 이 포트를 폴링이
        // `/machines/announce` 로 알려 주면 저쪽 명부에 손을 안 대도 그쪽 `to` 에 이
        // 기계가 뜬다(2026-09-07 지시 「안 넣어도 양방향」). 이쪽 MCP 포트를 아직
        // 모르면(정본 포트를 못 잡은 검증 인스턴스 등) 앞쪽만 연다.
        let Some(lp) = local_mcp_port() else { continue };
        let rkey = format!("rev:{label}");
        if !reap_tunnel(&mut r, &label, &rkey, "되돌아오는 길") && spawn_due(&rkey) {
            let rp = reverse_port(&self_label());
            let err = tunnel_err_path(&format!("{port}-r"));
            let forwards = ["-R".to_string(), format!("{rp}:127.0.0.1:{lp}")];
            match spawn_watched_ssh(&kargs, &forwards, &target, &err) {
                Ok(child) => {
                    eprintln!("[machines] {label} 되돌아오는 길 염: {target}:{rp} → 여기 {lp}");
                    r.insert(label, Tunnel { child, target, port, spawned: Instant::now(), err });
                }
                Err(e) => eprintln!("[machines] {label} 되돌아오는 길 스폰 실패: {e}"),
            }
        }
    }
}

fn local_port_open(port: u16) -> bool {
    std::net::TcpStream::connect_timeout(&std::net::SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_millis(300)).is_ok()
}

/// 폴링이 이 기기에서 답을 받은 지 오래지 않나. 한 번도 못 받았으면 false.
fn answered_recently(label: &str) -> bool {
    cache().lock().ok().is_some_and(|c| c.get(label).is_some_and(|s| s.at.elapsed() < STALE_AFTER))
}

fn bump_fail_streak(key: &str) {
    if let Ok(mut f) = fail_streak().lock() {
        let e = f.entry(key.to_string()).or_default();
        *e = e.saturating_add(1);
    }
}

/// ssh 주소 기기의 서버를 띄운다(떠 있으면 그대로). 실행 파일 자리는 그 소켓과 같은 홈에서 뽑는다 —
/// 처음 붙인 CLI 가 둘을 같은 홈 아래 놓았다(`kasa_socket::ssh_host`).
fn ensure_serve(target: &str, kargs: &[String], socket: &str) -> Result<(), String> {
    let home = socket
        .strip_suffix(kasa_socket::ssh_host::REMOTE_SOCKET)
        .map(|h| h.trim_end_matches('/'))
        .filter(|h| !h.is_empty())
        .ok_or_else(|| format!("서버 소켓 자리를 모르겠어요: {socket}"))?;
    let mut args: Vec<&str> = kargs.iter().map(String::as_str).collect();
    let command = kasa_socket::ssh_host::ensure_command(home);
    args.extend([target, command.as_str()]);
    let reply = ssh_run(&args).map_err(|why| {
        if why.contains("No such file") || why.contains("not found") {
            "그 기기에 서버 실행 파일이 없어요 — `kasaterm-cli machines connect` 로 다시 붙이면 깔아요".to_string()
        } else if why.contains("Permission denied") || why.contains("Host key verification failed") {
            format!("ssh 로그인이 안 돼요(비밀번호 기기면 `kasaterm-cli machines connect` 로 칸에서 다시 로그인) — {why}")
        } else {
            why
        }
    })?;
    if reply.contains("\"started\":true") {
        eprintln!("[machines] {target} 서버를 띄움: {reply}");
    }
    Ok(())
}

/// 이쪽 카사텀의 MCP 포트 — 앱이 서버를 띄우며 env 에 적는다(session.rs).
fn local_mcp_port() -> Option<u16> {
    std::env::var("KASASPACE_MCP_PORT").ok()?.parse().ok()
}

/// 백그라운드 — `ssh` 만 적힌 기계마다 8765 터널을 들고 있는다. 끊기면 8초 뒤
/// 다시 열고, 명부에서 빠지면 걷는다. 폴링 루프와 같은 이유로 본체 한정.
pub async fn tunnel_loop() {
    loop {
        let _ = tokio::task::spawn_blocking(tunnel_tick).await;
        let _ = tokio::task::spawn_blocking(chrome_tunnel_tick).await;
        tokio::time::sleep(TUNNEL_TICK).await;
    }
}

/// 앱을 끌 때 — 자식 ssh 가 고아로 남지 않게.
pub fn stop_tunnels() {
    for map in [tunnels(), reverse_tunnels(), chrome_tunnels()] {
        if let Ok(mut t) = map.lock() {
            for (_, mut tun) in t.drain() {
                stop_watched(&mut tun);
            }
        }
    }
    // 폰 쪽지용 임시 터널(quicktunnel)도 앱과 함께 — 잠깐 보여 주는 주소를 상시 노출로 남기지 않는다.
    crate::quicktunnel::shutdown();
    crate::kasanet::shutdown();
}

/// GUI 는 거울 칸마다·바퀴마다 목록을 묻는다. 부를 때마다 명부 파일을 읽어 풀고 기기·칸 줄을 다시 지으면
/// 메인 스레드가 한 코어를 다 썼다(2026-11-17 집 PC, 거울 14칸에 91%). 목록에 드는 것(폴링 갱신 번호·손님
/// 번호·명부 자리)이 같고 이 시간 안이면 지난 답을 준다. 손님 만료·온라인 판정·「몇 초 전」처럼 시간이 흐르며
/// 바뀌는 것은 이만큼 늦는데, 모두 초 단위로 보이는 값이다. 250ms 일 때는 바뀐 게 없어도 초당 네 번 기기·칸
/// 줄 전체를 다시 지어, 0.2.246 메인 스레드 표본에서 about_to_wait 의 14%가 명부 경로였다(2026-11-18).
const ROSTER_MEMO_TTL: Duration = Duration::from_secs(1);

/// 손님이 알려 올 때 오른다 — `GENERATION` 은 폴링 바퀴만 센다.
static GUESTS_VERSION: AtomicU64 = AtomicU64::new(0);

/// 이 앱이 명부 파일을 쓸 때 오른다. 열쇠에 파일 시각을 넣었더니 Windows 에서 부를 때마다 파일을 열었다
/// 닫아(`NtCreateFile`) 메인 스레드의 남은 비용 절반이 그것이었다(2026-11-18 덤프). 바깥에서 고친 것은
/// `ROSTER_MEMO_TTL` 안에 다시 읽힌다.
static ROSTER_WRITES: AtomicU64 = AtomicU64::new(0);

/// 명부 파일을 이 앱이 고쳤다 — 다음 물음이 바로 다시 읽는다.
pub fn roster_written() {
    ROSTER_WRITES.fetch_add(1, Ordering::Relaxed);
}

#[derive(Clone, Debug, PartialEq)]
struct RosterKey {
    generation: u64,
    guests: u64,
    writes: u64,
    place: u64,
}

fn roster_key() -> RosterKey {
    RosterKey {
        generation: generation(),
        guests: GUESTS_VERSION.load(Ordering::Relaxed),
        writes: ROSTER_WRITES.load(Ordering::Relaxed),
        place: roster_place(),
    }
}

/// 명부가 어디서 오는지(파일 자리·명부 env). 앱이 사는 동안 그대로라 한 번만 읽는다 — 열쇠는 거울 칸마다
/// 바퀴마다 재는데, 맞는 답을 줄 때도 env 를 네댓 번 읽었고 Windows 는 그때마다 env 잠금을 잡는다.
/// 시험은 env 를 바꿔 가며 돌아 매번 읽는다.
fn roster_place() -> u64 {
    fn read() -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        machines_path().hash(&mut hasher);
        std::env::var_os("KASATERM_MACHINES").hash(&mut hasher);
        hasher.finish()
    }
    if cfg!(test) {
        return read();
    }
    static PLACE: OnceLock<u64> = OnceLock::new();
    *PLACE.get_or_init(read)
}

struct Memo<T> {
    key: RosterKey,
    at: Instant,
    value: T,
}

type Slot<T> = Mutex<Option<Memo<T>>>;

static RAW_ROSTER: Slot<Arc<Vec<Machine>>> = Mutex::new(None);
static ROSTER: Slot<Arc<Vec<Machine>>> = Mutex::new(None);
static SNAPSHOT: Slot<Arc<Vec<Value>>> = Mutex::new(None);

/// 같은 열쇠로 `ttl` 안에 다시 물으면 지어 둔 것을 준다. 짓는 동안은 잠그지 않는다 — 두 스레드가 함께
/// 지어도 둘 다 맞는 답이고, 짓다가 상태가 바뀌면 열쇠가 달라져 다음 물음이 다시 짓는다.
fn memoized<T: Clone>(slot: &Slot<T>, key: RosterKey, ttl: Duration, now: Instant, build: impl FnOnce() -> T) -> T {
    if let Ok(memo) = slot.lock() {
        if let Some(memo) = memo.as_ref().filter(|m| m.key == key && now.saturating_duration_since(m.at) < ttl) {
            return memo.value.clone();
        }
    }
    let value = build();
    if let Ok(mut memo) = slot.lock() {
        *memo = Some(Memo { key, at: now, value: value.clone() });
    }
    value
}

fn raw_machines() -> Vec<Machine> {
    raw_shared().as_ref().clone()
}

/// 거울 칸마다 묻는 자리는 목록을 복사하지 않고 나눠 본다 — 부를 때마다 기기 줄 전체를 복제했다.
fn raw_shared() -> Arc<Vec<Machine>> {
    memoized(&RAW_ROSTER, roster_key(), ROSTER_MEMO_TTL, Instant::now(), || {
        let mut list = listed_machines();
        let taken: Vec<String> = list.iter().map(|m| m.label.clone()).collect();
        list.extend(guest_machines(&taken));
        list.extend(account_machines(&list));
        Arc::new(list)
    })
}

/// Keep both transport routes alive, but expose one device per confirmed ID.
/// Names, localhost ports and host aliases are not proof of machine identity.
pub fn machines() -> Vec<Machine> {
    machines_shared().as_ref().clone()
}

pub fn machines_shared() -> Arc<Vec<Machine>> {
    memoized(&ROSTER, roster_key(), ROSTER_MEMO_TTL, Instant::now(), || {
        let list = raw_machines();
        let Ok(c) = cache().lock() else { return Arc::new(list) };
        display::publish(&list, &c);
        Arc::new(canonical_roster(list, &c))
    })
}

fn canonical_roster(list: Vec<Machine>, c: &Cache) -> Vec<Machine> {
    let mut out: Vec<Machine> = Vec::new();
    for mut machine in list {
        machine.machine_id = machine.machine_id.or_else(|| c.get(&machine.label)?.machine_id.clone());
        let duplicate = machine.machine_id.as_ref().and_then(|id|
            out.iter().position(|other| other.machine_id.as_ref() == Some(id)));
        let Some(index) = duplicate else { out.push(machine); continue };
        let existing = &out[index];
        let online = |m: &Machine| c.get(&m.label).is_some_and(|s| s.at.elapsed() < STALE_AFTER);
        // Preserve the user's label, home flag, path rules and SSH settings.
        // If that route is down, the confirmed live reverse route can carry it.
        let (mut preferred, alternate) = if existing.guest && !machine.guest {
            (machine, existing.clone())
        } else { (existing.clone(), machine) };
        if !online(&preferred) && online(&alternate) { preferred.base = alternate.base; }
        out[index] = preferred;
    }
    out
}

fn seen_for_machine<'a>(machine: &Machine, c: &'a Cache) -> Option<&'a Seen> {
    let own = c.get(&machine.label);
    let id = machine.machine_id.as_deref().or_else(|| own?.machine_id.as_deref());
    id.and_then(|id| c.values().filter(|seen| seen.machine_id.as_deref() == Some(id))
        .max_by_key(|seen| seen.requested_at)).or(own)
}

/// 명부 파일(또는 env)의 항목만 — 알려 온 기계는 뺀다. 터널 스폰이 이걸 본다:
/// 알려 온 기계로는 이쪽이 터널을 들 필요가 없다(그쪽이 이미 들고 있다).
pub fn listed_machines() -> Vec<Machine> {
    parse(&Value::Array(listed_entries()))
}

/// 명부 파일(검증용 인스턴스는 env `KASATERM_MACHINES`)의 항목 그대로. 손님 항목·폴링으로 배운 id 가
/// 섞이지 않는다 — 사람이 적은 것만 믿어야 하는 판정(재시작 승인 위임)이 이것을 읽는다.
pub fn listed_entries() -> Vec<Value> {
    read_listed().unwrap_or_default()
}

/// 명부를 못 읽은 까닭까지 — 파일이 깨지면 명부의 기기가 한꺼번에 목록에서 빠지는데, 그때 사람에게
/// 「지워졌다」가 아니라 「못 읽었다」를 말해야 한다. 파일이 없는 것은 빈 명부다.
fn read_listed() -> Result<Vec<Value>, String> {
    if let Ok(s) = std::env::var("KASATERM_MACHINES") {
        if let Ok(v) = serde_json::from_str::<Value>(&s) {
            if !parse(&v).is_empty() {
                return Ok(v.as_array().cloned().unwrap_or_default());
            }
        }
    }
    let Some(path) = machines_path() else {
        return Ok(Vec::new());
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Array(list)) => Ok(list),
        Ok(_) => Err("배열이 아님".into()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn find(label: &str) -> Option<Machine> {
    machines_shared().iter().find(|m| m.label == label).cloned()
        // Saved mirror links may still use the auto-discovered alias.
        .or_else(|| raw_shared().iter().find(|m| m.label == label).cloned())
}

/// 폰의 새 경로는 `~<stable id>`, 옛 링크는 표시 label. stable id는 설정값이나
/// direct `/version`에서 배운 값이 정확히 한 기계와 맞을 때만 쓴다.
pub fn find_route(route: &str) -> Option<Machine> {
    let Some(id) = route.strip_prefix('~') else {
        return find(route);
    };
    let list = machines_shared();
    let cached = cache().lock().ok();
    let mut matches = list.iter().filter(|machine| {
        machine.machine_id.as_deref() == Some(id)
            || cached
                .as_ref()
                .and_then(|cache| cache.get(&machine.label))
                .and_then(|seen| seen.machine_id.as_deref())
                == Some(id)
    });
    let found = matches.next()?;
    matches.next().is_none().then(|| found.clone())
}

/// 본진(home:true) 기계 — 여럿이면 첫 항목이 이긴다(걸 일이 없어야 하는 상태라
/// 굳이 오류로 만들지 않는다).
pub fn home_machine() -> Option<Machine> {
    machines_shared().iter().find(|m| m.home).cloned()
}

/// 주소로 라벨 역조회 — surface.remote 처럼 주소만 들고 들어온 링크에 이름을
/// 붙여 준다. 명부 밖 주소면 None.
pub fn label_for_base(base: &str) -> Option<String> {
    let b = base.trim_end_matches('/');
    let raw = raw_shared();
    let target = raw.iter().find(|m| m.base == b)?;
    let id = target.machine_id.clone().or_else(|| cache().lock().ok()?.get(&target.label)?.machine_id.clone());
    machines_shared().iter().find(|m| m.base == b || id.as_deref().is_some_and(|id| m.machine_id.as_deref() == Some(id)))
        .map(|m| m.label.clone()).or_else(|| Some(target.label.clone()))
}

pub fn same_machine_bases(a: &str, b: &str) -> bool {
    if a.trim_end_matches('/') == b.trim_end_matches('/') { return true; }
    let list = raw_shared();
    let Ok(c) = cache().lock() else { return false };
    let id = |base: &str| list.iter().find(|m| m.base == base.trim_end_matches('/'))
        .and_then(|m| m.machine_id.as_deref().or_else(|| c.get(&m.label)?.machine_id.as_deref()));
    matches!((id(a), id(b)), (Some(a), Some(b)) if a == b)
}

/// 경로 접두 매핑. 경계가 path 성분이어야 한다 — `/a/bc` 가 `/a/b` 규칙에
/// 걸리면 엉뚱한 폴더가 된다.
///
/// Windows 쪽 경로(`C:\…`)는 `\`·`/` 를 같은 구분자로, 대소문자를 안 가리고 견준다 — 같은 폴더가
/// `c:\Users` 로도 `C:/Users` 로도 온다. 남은 꼬리의 구분자는 도착 쪽 OS 의 것으로 바꾼다.
fn map_prefix(path: &str, from: &str, to: &str) -> Option<String> {
    let windows = windows_path(from) || windows_path(path);
    let sep = |c: char| c == '/' || (windows && c == '\\');
    let mut rest = path;
    for want in from.chars() {
        let got = rest.chars().next()?;
        let same = got == want || (sep(got) && sep(want)) || (windows && got.eq_ignore_ascii_case(&want));
        if !same {
            return None;
        }
        rest = &rest[got.len_utf8()..];
    }
    if !(rest.is_empty() || rest.starts_with(sep)) {
        return None;
    }
    let rest = match (windows, windows_path(to)) {
        (false, true) => rest.replace('/', "\\"),
        (true, false) => rest.replace('\\', "/"),
        _ => rest.to_string(),
    };
    Some(format!("{to}{rest}"))
}

/// 드라이브 글자로 시작하거나 `\` 가 든 경로.
fn windows_path(path: &str) -> bool {
    let b = path.as_bytes();
    (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':') || path.contains('\\')
}

pub fn map_local_to_remote(m: &Machine, local: &str) -> Option<String> {
    m.roots.iter().find_map(|(l, r)| map_prefix(local, l, r))
}

pub fn map_remote_to_local(m: &Machine, remote: &str) -> Option<String> {
    // 역방향도 긴 접두 우선 — remote 쪽 길이로 다시 고른다(정렬은 local 기준이라).
    let mut hits: Vec<String> = Vec::new();
    let mut best_len = 0usize;
    for (l, r) in &m.roots {
        if let Some(mapped) = map_prefix(remote, r, l) {
            if r.len() > best_len {
                best_len = r.len();
                hits.clear();
                hits.push(mapped);
            }
        }
    }
    hits.into_iter().next()
}

/// 캐시: 라벨 → 마지막으로 닿은 시각, /term/panes 행들, 싱크 창구 유무, 그쪽 빌드.
/// `sync` 가 false 면 그 기계의 프로그램이 낡아(repo-sync 창구 없음) 변경 실은
/// 이사가 선다 — 이사 탭이 「프로그램 낡음」 경고를 그리는 근거다. `build` 는
/// `/version` 응답(없는 이전 버전이면 None) — 이쪽과 다르면 기계 탭·`to` 가 경고한다.
#[derive(Clone)]
struct Seen {
    /// `/term/panes` 한 번 왕복에 걸린 밀리초 — 하단바가 「얼마나 가까운가」로 쓴다.
    rtt_ms: Option<u64>,
    /// 그 기계의 기기색 표(`/term/device-colors`). 이전 버전은 None.
    device_colors: Option<Value>,
    /// 그 기계의 디스크 지키기 상태(`/term/disk`). 이전 버전은 None.
    disk: Option<Value>,
    /// 그 기계의 안 읽은 학생 쪽지(`/term/notes?unread=1`). 하단바 「학생 쪽지」가 기기 것을 모아 보인다. 이전 버전은 None.
    notes: Option<Value>,
    /// 그 기계의 메모(`/term/memos`, 지운 표식까지). 앱이 제 메모와 합친다. 이전 버전은 None.
    memos: Option<Value>,
    at: Instant,
    requested_at: Instant,
    panes: Vec<Value>,
    sync: bool,
    build: Option<String>,
    machine_id: Option<String>,
}
type Cache = HashMap<String, Seen>;

fn cache() -> &'static Mutex<Cache> {
    static C: OnceLock<Mutex<Cache>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(HashMap::new()))
}

fn merge_seen(c: &mut Cache, label: &str, seen: Seen) -> bool {
    // A poll can finish its metadata probes after a post-command pane refresh.
    if c.get(label).is_some_and(|old| old.requested_at >= seen.requested_at) {
        return false;
    }
    c.insert(label.to_string(), seen);
    true
}

fn refresh_target(list: &[Machine], base: &str) -> anyhow::Result<Machine> {
    let mut matches = list.iter().filter(|m| m.base == base);
    let target = matches.next().ok_or_else(|| anyhow::anyhow!("pane host is no longer registered"))?;
    anyhow::ensure!(matches.next().is_none(), "pane host has ambiguous registrations");
    Ok(target.clone())
}

fn merge_refreshed_panes(
    c: &mut Cache,
    list: &[Machine],
    target: &Machine,
    expected_id: Option<&str>,
    requested_at: Instant,
    panes: Option<Vec<Value>>,
) -> anyhow::Result<bool> {
    let current = refresh_target(list, &target.base)?;
    anyhow::ensure!(current.label == target.label && current.machine_id == target.machine_id
        && current.ssh == target.ssh && current.guest == target.guest,
        "pane host registration changed during refresh");
    let old = c.get(&target.label);
    let current_id = current.machine_id.as_deref().or_else(|| old?.machine_id.as_deref());
    anyhow::ensure!(current_id == expected_id, "pane host identity changed during refresh");
    let panes = panes.ok_or_else(|| anyhow::anyhow!("could not refresh remote panes"))?;
    let mut seen = old.cloned().unwrap_or(Seen {
        rtt_ms: None, device_colors: None, disk: None, notes: None, memos: None, at: requested_at, requested_at,
        panes: Vec::new(), sync: true, build: None, machine_id: current.machine_id,
    });
    seen.panes = panes;
    seen.at = requested_at;
    seen.requested_at = requested_at;
    Ok(merge_seen(c, &target.label, seen))
}

/// Worker-only: a confirmed move must reach the cache without waiting for metadata polling.
pub fn refresh_panes_now(base: &str) -> anyhow::Result<()> {
    anyhow::ensure!(tokio::runtime::Handle::try_current().is_err(),
        "pane refresh requires a blocking worker thread");
    let target = refresh_target(&raw_machines(), base.trim_end_matches('/'))?;
    let expected_id = {
        let c = cache().lock().map_err(|_| anyhow::anyhow!("machine cache unavailable"))?;
        target.machine_id.clone().or_else(|| c.get(&target.label)?.machine_id.clone())
    };
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let requested_at = Instant::now();
    let panes = runtime.block_on(async {
        fetch_panes(&reqwest::Client::new(), &target.base).await.ok()
    });
    let list = raw_machines();
    let mut c = cache().lock().map_err(|_| anyhow::anyhow!("machine cache unavailable"))?;
    if merge_refreshed_panes(&mut c, &list, &target, expected_id.as_deref(), requested_at, panes)? {
        GENERATION.fetch_add(1, Ordering::Relaxed);
    }
    Ok(())
}

/// 그 기계 프로그램에 repo-sync 창구가 있나 — 낡은 버전은 라우트 자체가 없어
/// 404 를 돌려준다(새 버전은 인자 오류라도 200 JSON). 판정 불능(타임아웃 등)은
/// 낡음으로 몰지 않는다 — 경고는 확신할 때만.
async fn probe_sync(client: &reqwest::Client, base: &str) -> bool {
    match client
        .get(format!("{base}/term/repo-sync"))
        .timeout(FETCH_TIMEOUT)
        .send()
        .await
    {
        Ok(r) => r.status().as_u16() != 404 && r.status().as_u16() != 405,
        Err(_) => true,
    }
}

/// 그 기계 프로그램의 빌드 표식. 이전 버전은 라우트가 없어 None — 「모름」도 경고 대상이다
/// (같다고 확인된 것만 조용하다).
#[derive(Default)]
struct VersionInfo {
    build: Option<String>,
    machine_id: Option<String>,
    /// 새 버전만 싣는다(`kasanet::info`). 이전 버전 상대는 None 이라 ssh 길 그대로다.
    kasanet: Option<Value>,
}

async fn fetch_version(client: &reqwest::Client, base: &str) -> Option<VersionInfo> {
    let resp = client
        .get(format!("{base}/version"))
        .timeout(FETCH_TIMEOUT)
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let v: Value = serde_json::from_str(&resp.text().await.ok()?).ok()?;
    Some(VersionInfo {
        build: v.get("build").and_then(|value| value.as_str()).map(str::to_string),
        machine_id: v
            .get("machine_id")
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|value| {
                (8..=128).contains(&value.len())
                    && value
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
            })
            .map(str::to_string),
        kasanet: v.get("kasanet").filter(|k| k.is_object()).cloned(),
    })
}

/// 이 기계에서 복사한 것을 온라인인 기계 전부에 밀어 준다 — 기계가 달라도 클립보드가
/// 하나가 되게(2026-09-14 지시 「기기 달라도 클립보드 같이 쓰고」). 받는 쪽은
/// `from_machine` 을 보고 되퍼뜨리지 않는다. 비밀값도 간다 — 그쪽에서 쓰라고 옮기는
/// 것이고, 가리는 일은 양쪽 화면이 각자 한다. 보내는 일은 딴 스레드에서 하고 결과를
/// 기다리지 않는다 — 복사 한 번에 화면이 멈추면 안 된다.
pub fn share_clipboard(text: String, secret: bool) {
    let targets: Vec<(String, String)> = snapshot()
        .into_iter()
        .filter(|m| m.get("online").and_then(Value::as_bool) == Some(true))
        .filter_map(|m| {
            let label = m.get("label")?.as_str()?.to_string();
            let base = m.get("base")?.as_str()?.trim_end_matches('/').to_string();
            (!base.is_empty()).then_some((label, base))
        })
        .collect();
    if targets.is_empty() {
        return;
    }
    let body = serde_json::json!({
        "text": text,
        "secret": secret,
        "from_machine": self_label(),
    })
    .to_string();
    std::thread::spawn(move || {
        let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else {
            return;
        };
        rt.block_on(async {
            let client = reqwest::Client::new();
            for (label, base) in targets {
                let base = crate::kasanet::route_base(&base);
                let sent = client
                    .post(format!("{base}/term/clipboard"))
                    .timeout(FETCH_TIMEOUT)
                    .header("content-type", "application/json")
                    .body(body.clone())
                    .send()
                    .await;
                if let Err(e) = sent {
                    eprintln!("[clipboard] {label} 에 못 보냈다: {e}");
                }
            }
        });
    });
}

/// 「나는 여기 있다」 — 이쪽이 터널을 든 기계에 이쪽 이름·되돌아오는 포트·빌드를
/// 알린다. 매 폴링마다 보내는 것이 곧 살아 있다는 신호다(저쪽은 반 분 못 받으면 뺀다).
async fn announce_to(client: &reqwest::Client, base: &str) {
    let Some(_) = local_mcp_port() else { return };
    let body = serde_json::json!({
        "label": self_label(),
        "port": reverse_port(&self_label()),
        "host": kasa_socket::process::no_window_command("hostname")
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default(),
        "home": kasa_socket::home_var().unwrap_or_default(),
        "build": build_id(),
        "kasanet": crate::kasanet::info(),
    });
    let base = crate::kasanet::route_base(base);
    let _ = client
        .post(format!("{base}/machines/announce"))
        .timeout(FETCH_TIMEOUT)
        .header("content-type", "application/json")
        .body(body.to_string())
        .send()
        .await;
}

async fn fetch_json(client: &reqwest::Client, base: &str, path: &str) -> Option<Value> {
    let resp = client.get(format!("{base}{path}")).timeout(FETCH_TIMEOUT).send().await.ok()?;
    if !resp.status().is_success() { return None; }
    serde_json::from_str(&resp.text().await.ok()?).ok()
}

/// 붙어 있는 기계들의 디스크 지키기 상태 — (이름, `/term/disk` 값). 캐시라 공짜다.
pub fn cached_disk() -> Vec<(String, Value)> {
    let Ok(c) = cache().lock() else { return Vec::new() };
    c.iter()
        .filter(|(_, seen)| seen.at.elapsed() < STALE_AFTER)
        .filter_map(|(label, seen)| seen.disk.clone().map(|v| (label.clone(), v)))
        .collect()
}

/// 붙어 있는 기계들의 안 읽은 학생 쪽지 — (명부 이름, 쪽지 배열). 같은 기계가 명부에 두 이름(손님·등록)으로 있어도
/// 한 번만 싣는다 — 두 번 실으면 같은 쪽지가 두 줄로 선다. 캐시라 공짜다.
pub fn cached_notes() -> Vec<(String, Value)> {
    let roster = machines_shared();
    let Ok(c) = cache().lock() else { return Vec::new() };
    roster.iter()
        .filter_map(|m| seen_for_machine(m, &c).filter(|seen| seen.at.elapsed() < STALE_AFTER)
            .and_then(|seen| seen.notes.clone()).map(|notes| (m.label.clone(), notes)))
        .collect()
}

/// 붙어 있는 기계들의 메모(`/term/memos` 배열). 캐시라 공짜다.
pub fn cached_memos() -> Vec<Value> {
    let Ok(c) = cache().lock() else { return Vec::new() };
    c.values().filter(|seen| seen.at.elapsed() < STALE_AFTER).filter_map(|seen| seen.memos.clone()).collect()
}

/// 붙어 있는 기계들의 기기색 표 — (이름, 표). 캐시라 공짜다.
pub fn cached_device_colors() -> Vec<(String, Value)> {
    let Ok(c) = cache().lock() else { return Vec::new() };
    c.iter()
        .filter(|(_, seen)| seen.at.elapsed() < STALE_AFTER)
        .filter_map(|(label, seen)| seen.device_colors.clone().map(|v| (label.clone(), v)))
        .collect()
}

async fn fetch_panes(client: &reqwest::Client, base: &str) -> Result<Vec<Value>, link::Failure> {
    let resp = client
        .get(format!("{base}/term/panes"))
        .timeout(FETCH_TIMEOUT)
        .send()
        .await
        .map_err(|e| link::Failure::from_error(&e))?;
    if !resp.status().is_success() {
        return Err(link::Failure::Status(resp.status().as_u16()));
    }
    let text = resp.text().await.map_err(|e| link::Failure::from_error(&e))?;
    let mut panes = serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|v| v.as_array().cloned())
        .ok_or_else(|| link::Failure::Body(text.chars().take(120).collect()))?;
    if !overlapping_rooms(&panes).is_empty() {
        if let Some(windows) = fetch_json(client, base, "/windows").await {
            repair_room_geometry(&mut panes, &windows);
        }
    }
    Ok(panes)
}

fn pane_rect(row: &Value) -> Option<[f64; 4]> {
    let values = row.get("rect")?.as_array()?;
    if values.len() != 4 { return None; }
    let rect = [values[0].as_f64()?, values[1].as_f64()?, values[2].as_f64()?, values[3].as_f64()?];
    (rect.iter().all(|v| v.is_finite()) && rect[2] > 0.0 && rect[3] > 0.0).then_some(rect)
}

fn overlapping_rooms(panes: &[Value]) -> std::collections::BTreeSet<u64> {
    let mut rooms = std::collections::BTreeSet::new();
    for (index, a) in panes.iter().enumerate() {
        if a.get("tab_of").is_some_and(|v| !v.is_null()) { continue; }
        let (Some(window), Some(ar)) = (a.get("window").and_then(Value::as_u64), pane_rect(a)) else { continue };
        for b in &panes[index + 1..] {
            if b.get("window").and_then(Value::as_u64) != Some(window)
                || b.get("tab_of").is_some_and(|v| !v.is_null()) { continue; }
            let Some(br) = pane_rect(b) else { continue };
            // Percent rectangles round at their edges; a one-point overlap is harmless.
            if (ar[0] + ar[2]).min(br[0] + br[2]) - ar[0].max(br[0]) > 1.0
                && (ar[1] + ar[3]).min(br[1] + br[3]) - ar[1].max(br[1]) > 1.0 {
                rooms.insert(window);
            }
        }
    }
    rooms
}

fn repair_room_geometry(panes: &mut Vec<Value>, overview: &Value) {
    let Some(windows) = overview.get("windows").and_then(Value::as_array) else { return };
    for room in overlapping_rooms(panes) {
        let Some(window) = windows.iter().find(|w| w.get("idx").and_then(Value::as_u64) == Some(room)) else { continue };
        let (Some(members), Some(rects)) = (window.get("surfaces").and_then(Value::as_array), window.get("panes").and_then(Value::as_array)) else { continue };
        let mut repaired = panes.clone();
        for row in repaired.iter_mut().filter(|r| r.get("window").and_then(Value::as_u64) == Some(room)) {
            let Some(id) = row.get("id").and_then(Value::as_str) else { continue };
            if id.starts_with('\0') || !members.iter().any(|m| m.as_str() == Some(id)) { continue; }
            let outer = row.get("tab_of").and_then(Value::as_str).unwrap_or(id);
            let Some(rect) = rects.iter().find(|r| r.get("surface_id").and_then(Value::as_str) == Some(outer)
                && members.iter().any(|m| m.as_str() == Some(outer))) else { continue };
            let candidate = serde_json::json!({"rect": [rect["x"], rect["y"], rect["w"], rect["h"]]});
            if pane_rect(&candidate).is_some() { row["rect"] = candidate["rect"].clone(); }
        }
        // Older sources can publish a settings marker as %0. Only a consistent
        // room-scoped overview may replace the colliding flattened geometry.
        if !overlapping_rooms(&repaired).contains(&room) { *panes = repaired; }
    }
}

#[cfg(test)]
mod room_geometry_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn old_source_settings_ghost_does_not_flip_the_mirrored_split() {
        let mut panes = vec![
            json!({"id":"%8","window":0,"rect":[0,0,100,50],"tab_of":null}),
            json!({"id":"%0","window":0,"rect":[0,0,100,100],"tab_of":null}),
        ];
        let overview = json!({"windows":[
            {"idx":0,"surfaces":["%0","%8"],"panes":[
                {"surface_id":"%8","x":0,"y":0,"w":100,"h":50},
                {"surface_id":"%0","x":0,"y":50,"w":100,"h":50}]},
            {"idx":1,"surfaces":["\u{0000}kasaterm-settings"],"panes":[
                {"surface_id":"%0","x":0,"y":0,"w":100,"h":100}]}
        ]});
        assert_eq!(overlapping_rooms(&panes).len(), 1);
        let original = panes.clone();
        repair_room_geometry(&mut panes, &json!({"windows":[overview["windows"][1]]}));
        assert_eq!(panes, original);
        repair_room_geometry(&mut panes, &overview);
        assert_eq!(panes[0]["rect"], json!([0,0,100,50]));
        assert_eq!(panes[1]["rect"], json!([0,50,100,50]));
        assert!(overlapping_rooms(&panes).is_empty());
        let valid = panes.clone();
        repair_room_geometry(&mut panes, &json!({"windows":[]}));
        assert_eq!(panes, valid);
    }

    #[test]
    fn tabs_and_distinct_rooms_may_share_rectangles() {
        let panes = vec![
            json!({"id":"%0","window":0,"rect":[0,0,100,100]}),
            json!({"id":"%1","window":0,"rect":[0,0,100,100],"tab_of":"%0"}),
            json!({"id":"%2","window":1,"rect":[0,0,100,100]}),
        ];
        assert!(overlapping_rooms(&panes).is_empty());
    }
}

/// 백그라운드 폴링. 명부는 **매 바퀴 다시 읽는다** — 부팅 때 한 번만 잡으면
/// machines.json 을 고쳐도 재시작 전까지 옛 주소를 두드린다(2026-08-29 실측:
/// 미니 창구를 옛 서버→본진 앱으로 바꿨는데 폴링만 옛 주소에 남았다).
/// 명부가 비어 있으면 바깥 fetch 는 안 나간다(remoteboard 규율) — 파일 한 번
/// 읽고 자는 것뿐이라 루프 자체는 싸다.
pub async fn poll_loop() {
    let client = reqwest::Client::new();
    let mut announced: Vec<String> = Vec::new();
    let mut watchers: HashMap<String, tokio::task::JoinHandle<()>> = HashMap::new();
    loop {
        let list = raw_machines();
        let labels: Vec<String> = list.iter().map(|m| m.label.clone()).collect();
        if let Ok(c) = cache().lock() { display::publish(&list, &c); }
        if labels != announced {
            eprintln!("[machines] {} 곳 폴링: {}", list.len(), labels.join(", "));
            announced = labels;
        }
        // 기계마다 따로, 한 기계 안의 요청도 함께 — 꺼진 기계 하나의 타임아웃(4초)이 다른
        // 기계의 갱신까지 붙잡았고, 요청 넷을 줄지어 보내 배치 하나가 늦게 왔다(2026-09-25).
        // 먼저 온 기계부터 캐시에 앉히고 번호를 올린다.
        let mut jobs: futures_util::stream::FuturesUnordered<_> = list.iter().map(|m| {
            let client = &client;
            async move {
                // 요청은 카사넷 입구로 — 왕복(rtt_ms)도 그 순간 실제로 탄 길의 값이 된다.
                let mut via = crate::kasanet::route_base(&m.base);
                let mut asked = std::time::Instant::now();
                let panes = match fetch_panes(client, &via).await {
                    Ok(panes) => panes,
                    // 직통은 저쪽 앱이 꺼져도 시간 초과로만 끝나 까닭을 못 가른다 — 원래 길로 한 번 더 물어
                    // 그 답(터널 끊김·앱 꺼짐)을 이유로 삼고, 원래 길이 살아 있으면 끊김으로 치지 않는다.
                    Err(failure) if via != m.base && !m.account && failure.transport() => {
                        via = m.base.clone();
                        asked = std::time::Instant::now();
                        match fetch_panes(client, &via).await {
                            Ok(panes) => panes,
                            Err(failure) => return Err((m, failure)),
                        }
                    }
                    Err(failure) => return Err((m, failure)),
                };
                let rtt_ms = Some(asked.elapsed().as_millis() as u64);
                let (sync, version, device_colors, disk, notes, memos) = tokio::join!(
                    probe_sync(client, &via),
                    fetch_version(client, &via),
                    fetch_json(client, &via, "/term/device-colors"),
                    fetch_json(client, &via, "/term/disk"),
                    fetch_json(client, &via, "/term/notes?unread=1"),
                    fetch_json(client, &via, "/term/memos"),
                );
                let version = version.unwrap_or_default();
                if let Some(kasanet) = &version.kasanet {
                    crate::kasanet::learn(&m.base, kasanet);
                }
                if let Some(id) = m.machine_id.as_ref().filter(|_| m.account && m.roots.is_empty()) {
                    if let Some(home) = fetch_json(client, &via, "/machines/home").await.and_then(|v| Some(v.get("home")?.as_str()?.to_string())) {
                        ACCOUNT_HOMES.lock().unwrap_or_else(|e| e.into_inner()).insert(id.clone(), home);
                        roster_written();
                    }
                }
                let seen = Seen {
                    rtt_ms,
                    device_colors: device_colors.filter(|v| v.get("at").is_some()),
                    disk: disk.filter(|v| v.get("free").is_some()),
                    notes: notes.filter(Value::is_array),
                    memos: memos.filter(Value::is_array),
                    at: asked,
                    requested_at: asked,
                    panes,
                    sync,
                    build: version.build.or_else(|| guest_build(&m.label)),
                    machine_id: version.machine_id,
                };
                Ok((m, seen))
            }
        }).collect();
        let mut announce = Vec::new();
        let mut failures = HashMap::new();
        while let Some(done) = futures_util::StreamExt::next(&mut jobs).await {
            let (m, seen) = match done {
                Ok(done) => done,
                Err((m, failure)) => {
                    failures.insert(m.label.clone(), failure);
                    continue;
                }
            };
            if let Ok(mut c) = cache().lock() {
                if merge_seen(&mut c, &m.label, seen) {
                    display::publish(&list, &c);
                    GENERATION.fetch_add(1, Ordering::Relaxed);
                }
            }
            if m.tunneled && m.serve_socket.is_none() {
                announce.push(m.base.clone());
            }
        }
        drop(jobs);
        // 답한 기기는 위에서 이미 번호를 올렸다. 바퀴 끝엔 붙음·끊김 기록이 바뀐 때만 — 바퀴마다 올리면
        // 번호로 「바뀐 게 없으면 건너뛰는」 자리(명부 공유·거울 맞추기·기기 열)가 모두 바퀴마다 다시 일했다.
        let links_changed = link::settle(&list, &failures);
        futures_util::future::join_all(announce.iter().map(|base| announce_to(&client, base))).await;
        if links_changed {
            GENERATION.fetch_add(1, Ordering::Relaxed);
        }
        sync_watchers(&client, &list, &mut watchers);
        tokio::select! {
            _ = tokio::time::sleep(POLL_EVERY) => {}
            _ = poke_signal().notified() => {}
        }
    }
}

static GENERATION: AtomicU64 = AtomicU64::new(0);

/// 캐시가 새로 채워진 횟수. GUI 는 이 번호가 바뀌면 스로틀을 건너뛰고 바로 다시 읽는다.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

fn poke_signal() -> &'static tokio::sync::Notify {
    static NOTIFY: OnceLock<tokio::sync::Notify> = OnceLock::new();
    NOTIFY.get_or_init(tokio::sync::Notify::new)
}

/// 다음 5초를 기다리지 않고 지금 한 바퀴 더 돈다.
pub fn poke() {
    poke_signal().notify_one();
}

/// 기계마다 `/term/changes` 에 매달려 있다가 배치 번호가 오르면 `poke` 한다.
/// 목록이 바뀌면 빠진 기계의 감시는 거두고 새 기계 것을 띄운다.
fn sync_watchers(
    client: &reqwest::Client,
    list: &[Machine],
    watchers: &mut HashMap<String, tokio::task::JoinHandle<()>>,
) {
    let bases: HashSet<&str> = list.iter().map(|m| m.base.as_str()).collect();
    watchers.retain(|base, task| {
        let keep = bases.contains(base.as_str()) && !task.is_finished();
        if !keep {
            task.abort();
        }
        keep
    });
    for m in list {
        if watchers.contains_key(&m.base) {
            continue;
        }
        let client = client.clone();
        let base = m.base.clone();
        watchers.insert(m.base.clone(), tokio::spawn(async move { watch_changes(client, base).await }));
    }
}

async fn watch_changes(client: reqwest::Client, base: String) {
    let mut since = 0u64;
    loop {
        let via = crate::kasanet::route_base(&base);
        let resp = client
            .get(format!("{via}/term/changes?since={since}&wait={CHANGES_WAIT_SECS}"))
            .timeout(Duration::from_secs(CHANGES_WAIT_SECS + 10))
            .send()
            .await;
        match resp {
            Ok(r) if r.status().is_success() => {
                let epoch = r
                    .json::<Value>()
                    .await
                    .ok()
                    .and_then(|v| v.get("epoch").and_then(Value::as_u64));
                match epoch {
                    Some(e) if since != 0 && e != since => {
                        since = e;
                        poke();
                    }
                    Some(e) => since = e,
                    // 답은 왔는데 모양이 다르면 이전 버전이다 — 5초 폴링으로 충분하다.
                    None => tokio::time::sleep(Duration::from_secs(60)).await,
                }
            }
            Ok(r) if r.status() == reqwest::StatusCode::NOT_FOUND => {
                tokio::time::sleep(Duration::from_secs(60)).await;
            }
            _ => tokio::time::sleep(Duration::from_secs(3)).await,
        }
    }
}

/// 그 기계의 `/term/panes` 행 하나(캐시). 거울 pane 은 몸통이 저쪽이라 이쪽 board 에
/// 줄이 없다 — 폰 목록이 거울을 「셸」로 그렸다(2026-09-08 지적 「이슬가 그냥 셸이라고
/// 떠, 미니 미러링된 건데」). 폴링 캐시라 기계가 방금 죽었어도 마지막 모습이 남는다.
pub fn cached_pane(label: &str, pane: &str) -> Option<Value> {
    let c = cache().lock().ok()?;
    cached_pane_from(&c, label, pane, false)
}

pub fn cached_fresh_pane(label: &str, pane: &str) -> Option<Value> {
    let c = cache().lock().ok()?;
    cached_pane_from(&c, label, pane, true)
}

/// 원본 행의 신원 칸(이름·하네스처럼 낡아도 지우지 않는 값)을 행을 복사하지 않고 읽는다. 거울 칸마다 그릴 때마다
/// 묻는 자리라 행 전체(대화 마지막 말까지)를 복사하면 프레임마다 쌓였다. 상태 칸은 낡으면 지워 주는 `cached_pane` 으로.
pub fn with_cached_pane_identity<R>(label: &str, pane: &str, read: impl FnOnce(&Value) -> R) -> Option<R> {
    let c = cache().lock().ok()?;
    cached_row(&c, label, pane).map(|(row, _)| read(row))
}

/// 같은 기기가 여러 이름(직통·ssh 별칭)으로 실렸으면 가장 최근에 물은 쪽의 행.
fn cached_row<'c>(c: &'c Cache, label: &str, pane: &str) -> Option<(&'c Value, bool)> {
    let own = c.get(label)?;
    let seen = own.machine_id.as_ref().and_then(|id| c.values()
        .filter(|s| s.machine_id.as_ref() == Some(id)).max_by_key(|s| s.requested_at)).unwrap_or(own);
    let fresh = seen.at.elapsed() < STALE_AFTER;
    let row = seen.panes.iter().find(|row| row.get("id").and_then(Value::as_str) == Some(pane))?;
    Some((row, fresh))
}

fn cached_pane_from(c: &Cache, label: &str, pane: &str, require_fresh: bool) -> Option<Value> {
    let (row, fresh) = cached_row(c, label, pane)?;
    if require_fresh && !fresh {
        return None;
    }
    let mut row = row.clone();
    // Retain the last identity for reconnecting, but never replay an old approval as current.
    row["state_fresh"] = Value::Bool(fresh);
    if !fresh {
        row["status"] = Value::String("unknown".into());
        for field in ["kind", "attention_kind", "waiting_for", "waiting_secs", "error", "idle_secs", "busy_secs", "compact_pct", "response_end"] {
            row[field] = Value::Null;
        }
    }
    Some(row)
}

/// Last known native seats on other devices, including temporarily offline
/// devices. Mirrors and duplicate SSH/discovery aliases are not extra workers.
/// This only reads the background poller's cache; it never blocks GUI spawn.
pub fn cached_character_assignments() -> Vec<String> {
    cached_character_assignments_beside("")
}

/// 위와 같되 `sid` 대화가 앉은 자리는 뺀다 — 이사하거나 다른 기기에서 이어 여는 대화가 제 옛 자리에 막히지 않게.
pub fn cached_character_assignments_beside(sid: &str) -> Vec<String> {
    let Ok(cache) = cache().lock() else { return Vec::new() };
    let mut seen: Vec<_> = cache.iter().collect();
    seen.sort_by_key(|(_, seen)| std::cmp::Reverse(seen.requested_at));
    let mut machines = HashSet::new();
    let rows = seen.into_iter().filter(|(label, seen)| machines.insert(seen.machine_id.as_deref().unwrap_or(label).to_string()))
        .flat_map(|(label, seen)| seen.panes.iter().map(move |pane| (seen.machine_id.as_deref().unwrap_or(label), pane)));
    native_character_names(rows, sid)
}

/// 숨긴 칸도 센다 — 이름은 하네스가 살아 있을 때만 실려 오고, 다시 꺼내면 그 이름으로 돌아온다.
fn native_character_names<'a>(rows: impl Iterator<Item = (&'a str, &'a Value)>, sid: &str) -> Vec<String> {
    let mut seats = HashSet::new();
    let mut names = Vec::new();
    for (machine, row) in rows {
        if row.get("mirror_of").is_some_and(|value| !value.is_null())
            || (!sid.is_empty() && row["response_end"]["session_id"] == sid) { continue; }
        let Some(id) = row.get("surface_key").and_then(Value::as_str)
            .or_else(|| row.get("id").and_then(Value::as_str)) else { continue };
        if !seats.insert((machine, id)) { continue; }
        if let Some(name) = row.get("name").and_then(Value::as_str).filter(|name| !name.is_empty()) {
            names.push(name.to_string());
        }
    }
    names
}

/// 다른 기기들이 그 대화에 묶어 둔 학생. 대화↔학생 묶음은 기기마다 따로 적혀서, 다른 기기에서
/// `claude --resume` 으로 이어 열면 이 기기는 그 대화를 몰라 다음 차례 학생을 앉혔다(2026-10-14 맥북 미나모
/// 대화를 맥미니 새 칸에서 열자 츠유가 되어 이름·말투·테마가 바뀌었다). 실행 직전 한 번이라 짧게만 기다린다.
pub async fn peer_session_character(sid: &str) -> Option<String> {
    let bases: Vec<String> = machines().into_iter().map(|m| m.base).collect();
    first_session_character(&bases, sid, PEER_CHARACTER_TIMEOUT).await
}

const PEER_CHARACTER_TIMEOUT: Duration = Duration::from_millis(1500);

/// 기기들에 한꺼번에 묻고 명부 차례로 첫 답을 쓴다 — 꺼진 기기 하나가 다른 기기의 답을 막지 않게.
async fn first_session_character(bases: &[String], sid: &str, timeout: Duration) -> Option<String> {
    use futures_util::StreamExt as _;
    let client = reqwest::Client::new();
    let mut asks: futures_util::stream::FuturesUnordered<_> = bases.iter().map(|base| {
        let request = client.get(format!("{}/session-character", base.trim_end_matches('/')))
            .query(&[("sid", sid)]).timeout(timeout);
        async move {
            let response = request.send().await.ok().filter(|r| r.status().is_success())?;
            let body: Value = response.json().await.ok()?;
            body.get("character").and_then(Value::as_str).filter(|name| !name.is_empty()).map(str::to_string)
        }
    }).collect();
    // 답이 온 순서대로 본다 — 다 기다리면 꺼진 기기 하나가 기다림을 늘린다(Windows 는 닫힌 포트 거절에도
    // 2초가 걸리고, 잠든 기기는 시간 한도까지 간다).
    while let Some(answer) = asks.next().await {
        if answer.is_some() {
            return answer;
        }
    }
    None
}

/// GET /machines 응답 본체. 캐시만 읽으므로 기계가 죽어 있어도 즉시다.
/// 명부에서 빠진 기기도 이유를 단 끊긴 행으로 끝에 붙는다 — 이 기기 화면(사이드바·Info·하단바·CLI)만.
/// 관문 너머(`/machines`)엔 안 싣는다: 폰·다른 기기는 제 명부로 판단한다.
pub fn snapshot() -> Vec<Value> {
    snapshot_shared().as_ref().clone()
}

/// 거울 칸마다 부르는 자리용 `snapshot` — 기기·칸 줄 전체를 복사하지 않고 나눠 본다.
pub fn snapshot_shared() -> Arc<Vec<Value>> {
    memoized(&SNAPSHOT, roster_key(), ROSTER_MEMO_TTL, Instant::now(), || {
        let mut rows = snapshot_with_uplinks(&[]);
        // 다시 들어온 기기는 다음 바퀴가 흔적을 걷기 전까지 두 줄로 설 수 있다 — 살아 있는 줄이 이긴다.
        let live: HashSet<String> = rows.iter().filter_map(|r| r["label"].as_str().map(str::to_string)).collect();
        rows.extend(link::ghosts().into_iter().filter(|g| g["label"].as_str().is_none_or(|l| !live.contains(l))));
        Arc::new(rows)
    })
}

fn availability(age: Option<Duration>, uplink: bool) -> (bool, Option<&'static str>) {
    if age.is_some_and(|value| value < STALE_AFTER) {
        (true, Some("direct"))
    } else if uplink {
        (true, Some("uplink"))
    } else {
        (false, None)
    }
}

fn known_aliases(m: &Machine) -> HashSet<String> {
    let mut aliases = HashSet::from([m.label.clone()]);
    for value in [m.ssh.as_deref(), Some(m.host.as_str())]
        .into_iter()
        .flatten()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        aliases.insert(value.to_string());
        let host = value.rsplit_once('@').map(|(_, host)| host).unwrap_or(value);
        aliases.insert(host.split(':').next().unwrap_or(host).to_string());
    }
    aliases
}

fn matching_uplink<'a>(
    m: &Machine,
    hit: Option<&Seen>,
    uplinks: &'a [crate::uplink::GatewayMachine],
) -> Option<&'a crate::uplink::GatewayMachine> {
    if let Some(id) = m
        .machine_id
        .as_deref()
        .or_else(|| hit.and_then(|seen| seen.machine_id.as_deref()))
    {
        return uplinks.iter().find(|uplink| uplink.id == id);
    }
    let aliases = known_aliases(m);
    let matches: Vec<&crate::uplink::GatewayMachine> = uplinks
        .iter()
        .filter(|uplink| {
            aliases.contains(&uplink.machine)
                || uplink.aliases.iter().any(|alias| aliases.contains(alias))
        })
        .collect();
    let last = matches.last()?;
    matches.iter().all(|uplink| uplink.id == last.id).then_some(*last)
}

fn snapshot_machine(
    m: Machine,
    hit: Option<&Seen>,
    uplink: Option<&crate::uplink::GatewayMachine>,
    local_build: &str,
) -> Value {
    use std::hash::{Hash, Hasher};
    let age = hit.map(|seen| seen.at.elapsed());
    let direct_online = age.is_some_and(|value| value < STALE_AFTER);
    let sample_id = hit.filter(|_| direct_online).map(|seen| {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        seen.at.hash(&mut hash);
        format!("{:016x}", hash.finish())
    });
    let (online, via) = availability(age, uplink.is_some());
    // 업링크 생존은 그 기계에 닿는다는 증거지만 버전 번호까지 말해 주진 않는다.
    // 직통이 stale이면 예전에 읽은 build를 현재 값처럼 되살리지 않는다.
    let build = direct_online
        .then(|| hit.and_then(|seen| seen.build.clone()))
        .flatten();
    // 왕복 시간도 직통으로 읽은 것만 쓴다 — 끊긴 뒤 남은 옛 값은 「가깝다」는 거짓말이다.
    let rtt = direct_online.then(|| hit.and_then(|seen| seen.rtt_ms)).flatten();
    let route_id = uplink
        .map(|value| value.id.as_str())
        .or(m.machine_id.as_deref())
        .or_else(|| hit.and_then(|seen| seen.machine_id.as_deref()));
    let route = route_id.map_or_else(|| m.label.clone(), |id| format!("~{id}"));
    // 지금 새 연결이 타는 길 — 카사넷 직통이면 QUIC 경로 왕복도 함께. 끊긴 기기는 길이 없다.
    let (path, path_rtt) = if direct_online {
        crate::kasanet::path(&m.base).unwrap_or(("ssh", None))
    } else {
        ("", None)
    };
    serde_json::json!({
        "label": m.label,
        "route": route,
        "base": m.base,
        "ssh": m.ssh,
        "guest": m.guest,
        "account": m.account,
        "online": online,
        "online_via": via,
        "rtt_ms": rtt,
        "path": (!path.is_empty()).then_some(path),
        "path_rtt_ms": path_rtt,
        "ago_secs": age.map(|value| value.as_secs()),
        "sample_id": sample_id,
        "sync_capable": hit.map(|seen| seen.sync).unwrap_or(true),
        // 빌드 대조 — 같다고 확인된 것만 true. 모르는 것(이전 버전·아직 못 물음)은
        // false 로 두어 경고가 서게 한다. 오프라인이면 물을 게 없어 true.
        "build": build,
        "build_match": !online || build.as_deref().is_some_and(|b| same_build(b, local_build)),
        "panes": if direct_online {
            hit.map(|seen| seen.panes.clone()).unwrap_or_default()
        } else {
            Vec::new()
        },
    })
}

/// 공용 주소 관문이 같은 slug/key 범위에서 확인한 살아 있는 업링크까지 합친 스냅샷.
/// 이름 목록은 `uplink::verified_machines`를 통과한 요청에서만 들어온다.
pub fn snapshot_with_uplinks(uplinks: &[crate::uplink::GatewayMachine]) -> Vec<Value> {
    let list = machines();
    let c = cache().lock().ok();
    let local_build = build_id();
    let mut rows: Vec<Value> = list
        .into_iter()
        .map(|m| {
            let hit = c.as_ref().and_then(|c| seen_for_machine(&m, c));
            let uplink = matching_uplink(&m, hit, uplinks);
            snapshot_machine(m, hit, uplink, &local_build)
        })
        .collect();
    drop(c);
    for row in &mut rows {
        if let Some(view) = row["label"].as_str().and_then(link::view_of) {
            row["link"] = view;
        }
    }
    rows
}

#[cfg(test)]
mod roster_memo_tests {
    use super::*;

    fn key(generation: u64) -> RosterKey {
        RosterKey { generation, guests: 0, writes: 0, place: 0 }
    }

    /// 거울 14칸이 한 바퀴(수 ms) 안에 물어도 목록은 한 번만 짓는다. 폴링이 새로 채우거나 잠깐이 지나면 다시 짓는다.
    #[test]
    fn fourteen_mirrors_in_one_turn_build_the_roster_once() {
        let slot: Slot<Vec<u32>> = Mutex::new(None);
        let builds = std::cell::Cell::new(0);
        let build = || { builds.set(builds.get() + 1); vec![builds.get()] };
        let turn = Instant::now();
        for mirror in 0..14 {
            memoized(&slot, key(3), ROSTER_MEMO_TTL, turn + Duration::from_millis(mirror), build);
        }
        assert_eq!(builds.get(), 1);
        assert_eq!(memoized(&slot, key(4), ROSTER_MEMO_TTL, turn + Duration::from_millis(20), build), vec![2], "폴링 갱신");
        assert_eq!(memoized(&slot, key(4), ROSTER_MEMO_TTL, turn + Duration::from_millis(30), build), vec![2]);
        let later = turn + Duration::from_millis(20) + ROSTER_MEMO_TTL;
        assert_eq!(memoized(&slot, key(4), ROSTER_MEMO_TTL, later, build), vec![3], "잠깐이 지남");
    }

    /// 이 앱이 명부를 쓰거나 손님이 알려 오거나 명부 자리가 바뀌면 열쇠가 달라진다.
    #[test]
    fn roster_inputs_change_the_key() {
        let base = key(1);
        assert_ne!(base, RosterKey { writes: 1, ..base.clone() });
        assert_ne!(base, RosterKey { guests: 1, ..base.clone() });
        assert_ne!(base, RosterKey { place: 1, ..base.clone() });
        let before = roster_key();
        roster_written();
        assert_ne!(roster_key().writes, before.writes);
    }

    /// 열쇠를 재는 데 파일을 열지 않는다 — 없는 자리를 가리켜도 같은 열쇠가 나온다.
    #[test]
    fn the_key_does_not_touch_the_roster_file() {
        let a = roster_key();
        let b = roster_key();
        assert!(a.writes != b.writes || a.generation != b.generation || a.guests != b.guests || a == b);
    }

    /// 실제 길도 같은 바퀴 안의 두 번째 물음에 같은 목록을 나눠 준다.
    #[test]
    fn snapshot_shared_is_shared_within_a_turn() {
        let (before, started) = (roster_key(), Instant::now());
        let (a, b) = (snapshot_shared(), snapshot_shared());
        if roster_key() == before && started.elapsed() < ROSTER_MEMO_TTL / 2 {
            assert!(Arc::ptr_eq(&a, &b));
        }
    }
}

#[cfg(test)]
mod tunnel_backoff_tests {
    use super::*;
    /// 연속 단명은 8→16→32→60초로 늦추고 거기서 멈춘다(첫 끊김은 예전처럼 8초).
    #[test]
    fn retry_after_backs_off_and_caps() {
        assert_eq!(retry_after(0), Duration::from_secs(8));
        assert_eq!(retry_after(1), Duration::from_secs(16));
        assert_eq!(retry_after(2), Duration::from_secs(32));
        assert_eq!(retry_after(3), Duration::from_secs(60));
        assert_eq!(retry_after(40), Duration::from_secs(60));
    }
}

#[cfg(test)]
mod tests {
    use super::same_build;

    #[test]
    fn account_computers_stand_without_an_address_and_never_share_a_name() {
        let one = |id: &str, label: &str| AccountMachine { machine_id: id.into(), label: label.into(), node: Value::Null };
        set_account_machines(vec![one("machine-living-room", "맥북"), one("machine-study", "맥북"), one("machine-blank", " ")]);
        let listed = parse(&serde_json::json!([{"label": "맥북 2", "base": "http://127.0.0.1:18791"}]));
        let got = account_machines(&listed);
        set_account_machines(Vec::new());
        let names: Vec<&str> = got.iter().map(|m| m.label.as_str()).collect();
        assert_eq!(names, ["맥북", "맥북 3", "이름 없는 기기"]);
        assert!(got.iter().all(|m| m.account && m.ssh.is_none() && !m.tunneled && m.machine_id.is_some()));
        assert_eq!(got[0].base, account_base("machine-living-room"), "앱을 다시 켜도 같은 자리 주소");
        assert_ne!(got[0].base, got[1].base);
    }

    #[test]
    fn short_hashes_of_different_lengths_are_the_same_build() {
        assert!(same_build("3a8c445", "3a8c4451"), "Windows 7자리와 맥 8자리");
        assert!(same_build("3A8C4451", "3a8c445"));
        assert!(!same_build("3a8c445", "3a8c4461"));
        assert!(!same_build("3a8c4451+", "3a8c4451"), "고친 작업 트리는 다른 버전이다");
        assert!(same_build("3a8c445+", "3a8c4451+"));
        assert!(same_build("0.2.241", "0.2.241") && !same_build("0.2.24", "0.2.241"), "해시가 아니면 그대로 견준다");
    }

    #[test]
    fn windows_and_mac_roots_map_both_ways_with_the_other_separator() {
        let win = r"C:\Users\2rami\Desktop\KASA";
        let mac = "/Users/kasa/Desktop/KASA";
        assert_eq!(super::map_prefix(r"C:\Users\2rami\Desktop\KASA\kasaterm\app", win, mac).as_deref(), Some("/Users/kasa/Desktop/KASA/kasaterm/app"));
        assert_eq!(super::map_prefix(r"c:/users/2rami/Desktop/KASA/kasaterm", win, mac).as_deref(), Some("/Users/kasa/Desktop/KASA/kasaterm"),
            "드라이브·대소문자·빗금 방향이 달라도 같은 폴더다");
        assert_eq!(super::map_prefix("/Users/kasa/Desktop/KASA/kasaterm/app", mac, win).as_deref(), Some(r"C:\Users\2rami\Desktop\KASA\kasaterm\app"));
        assert_eq!(super::map_prefix(win, win, mac).as_deref(), Some(mac));
        assert_eq!(super::map_prefix(r"C:\Users\2rami\Desktop\KASAX", win, mac), None, "경계는 경로 성분이다");
        assert_eq!(super::map_prefix("/Users/Kasa/Desktop/KASA/x", mac, win), None, "맥 경로는 대소문자를 가린다");
        assert_eq!(super::map_prefix("/a/b/c", "/a/b", "/x").as_deref(), Some("/x/c"));
    }

    use super::*;

    /// 이어 여는 대화의 학생은 그 대화를 아는 기기에서 온다. 모르는 기기(빈 답)와 꺼진 기기는 건너뛰고,
    /// 꺼진 기기가 기다림을 늘리지 않는다.
    #[tokio::test]
    async fn a_resumed_conversation_keeps_the_student_another_device_bound() {
        async fn serve(name: &'static str) -> String {
            let app = axum::Router::new().route("/session-character", axum::routing::get(
                move |q: axum::extract::Query<HashMap<String, String>>| async move {
                    let known = q.get("sid").map(String::as_str) == Some("aaf2028c-0da5-4419-892f-330ba9aa7ad2");
                    axum::Json(serde_json::json!({"ok": true, "character": if known { name } else { "" }}))
                }));
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
            base
        }
        let closed = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}", listener.local_addr().unwrap())
        };
        let bases = [closed, serve("").await, serve("미나모").await];
        let started = Instant::now();
        let found = first_session_character(&bases, "aaf2028c-0da5-4419-892f-330ba9aa7ad2", Duration::from_secs(2)).await;
        assert_eq!(found.as_deref(), Some("미나모"));
        assert!(started.elapsed() < Duration::from_secs(2), "a dead device must not hold the launch");
        assert_eq!(first_session_character(&bases, "unknown-session", Duration::from_secs(2)).await, None);
    }

    fn move_seen(requested_at: Instant, window: u64) -> Seen {
        Seen {
            at: requested_at, requested_at,
            panes: vec![serde_json::json!({"id":"%8", "window":window})],
            sync: false, build: Some("known-build".into()), machine_id: Some("device-one".into()),
            rtt_ms: Some(12), device_colors: Some(serde_json::json!({"at":123})), disk: None, notes: None, memos: None,
        }
    }

    #[test]
    fn move_refresh_rejects_delayed_poll_without_losing_metadata() {
        let target = m();
        let before = Instant::now() - Duration::from_secs(2);
        let after = Instant::now();
        let mut c = Cache::from([(target.label.clone(), move_seen(before, 1))]);
        let mut delayed_poll = move_seen(before + Duration::from_millis(1), 1);
        delayed_poll.at = after + Duration::from_millis(1);
        assert!(merge_refreshed_panes(&mut c, &[target.clone()], &target, Some("device-one"),
            after, Some(move_seen(after, 2).panes)).unwrap());
        assert!(!merge_seen(&mut c, &target.label, delayed_poll));
        let hit = &c[&target.label];
        assert_eq!(hit.panes[0]["window"], 2);
        assert_eq!(hit.build.as_deref(), Some("known-build"));
        assert_eq!(hit.rtt_ms, Some(12));
        assert_eq!(hit.device_colors, Some(serde_json::json!({"at":123})));
        assert!(!hit.sync);
        let mut older_alias = move_seen(before, 1);
        older_alias.at = Instant::now();
        c.insert("alternate".into(), older_alias);
        assert_eq!(seen_for_machine(&target, &c).unwrap().panes[0]["window"], 2);
        assert_eq!(cached_pane_from(&c, "alternate", "%8", true).unwrap()["window"], 2);
    }

    #[test]
    fn move_refresh_failure_or_route_change_preserves_cache() {
        let target = m();
        let before = Instant::now() - Duration::from_secs(1);
        let after = Instant::now();
        let mut c = Cache::from([(target.label.clone(), move_seen(before, 1))]);
        assert!(merge_refreshed_panes(&mut c, &[target.clone()], &target, Some("device-one"), after, None).is_err());
        let mut changed = target.clone();
        changed.base.push_str("/other");
        assert!(merge_refreshed_panes(&mut c, &[changed], &target, Some("device-one"), after,
            Some(move_seen(after, 2).panes)).is_err());
        let mut reused_route = target.clone();
        reused_route.label = "another host".into();
        assert!(merge_refreshed_panes(&mut c, &[reused_route], &target, Some("device-one"), after,
            Some(move_seen(after, 2).panes)).is_err());
        assert!(merge_refreshed_panes(&mut c, &[target.clone()], &target, Some("other-device"), after,
            Some(move_seen(after, 2).panes)).is_err());
        assert!(refresh_target(&[target.clone(), target.clone()], &target.base).is_err());
        assert_eq!(c[&target.label].requested_at, before);
        assert_eq!(c[&target.label].panes[0]["window"], 1);
        assert!(merge_refreshed_panes(&mut c, &[target.clone()], &target, Some("device-one"), after,
            Some(move_seen(after, 2).panes)).unwrap());
        assert_eq!(c[&target.label].panes[0]["window"], 2);
    }

    #[test]
    fn move_refresh_transport_reads_only_panes_for_valid_geometry() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut buffer = [0; 4096];
            let size = socket.read(&mut buffer).unwrap();
            assert!(String::from_utf8_lossy(&buffer[..size]).starts_with("GET /term/panes HTTP/1.1\r\n"));
            let body = r#"[{"id":"%8","window":2,"rect":[0,0,100,100]}]"#;
            write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
        });
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let panes = runtime.block_on(async {
            let client = reqwest::Client::builder().no_proxy().build().unwrap();
            fetch_panes(&client, &base).await
        }).unwrap();
        server.join().unwrap();
        assert_eq!(panes[0]["window"], 2);
    }

    #[test]
    fn expired_pane_keeps_identity_without_replaying_attention() {
        let seen = |age| Seen {
            at: Instant::now() - age,
            requested_at: Instant::now() - age,
            panes: vec![serde_json::json!({"id":"%8", "name":"test character",
                "status":"waiting", "kind":"permission", "waiting_for":"approve",
                "response_end":{"surface_id":"%8","source":"s","completion":"01","idle":true,"error":false,"background":false}})],
            sync: true, build: None, machine_id: Some("same-device".into()),
            rtt_ms: None, device_colors: None, disk: None, notes: None, memos: None,
        };
        let mut c = Cache::from([("mini".into(), seen(Duration::ZERO))]);
        assert_eq!(cached_pane_from(&c, "mini", "%8", true).unwrap()["kind"], "permission");
        c.get_mut("mini").unwrap().at = Instant::now() - STALE_AFTER;
        assert!(cached_pane_from(&c, "mini", "%8", true).is_none());
        let stale = cached_pane_from(&c, "mini", "%8", false).unwrap();
        assert_eq!(stale["name"], "test character");
        assert_eq!(stale["status"], "unknown");
        assert_eq!(stale["state_fresh"], false);
        assert!(stale["kind"].is_null() && stale["waiting_for"].is_null());
        assert!(stale["response_end"].is_null(), "끊긴 기기의 옛 종료를 새 완료 재료로 쓰지 않는다");
        // 복사하지 않는 신원 읽기도 낡은 행에서 같은 이름을 본다.
        assert_eq!(cached_row(&c, "mini", "%8").map(|(row, fresh)| (row["name"].clone(), fresh)),
            Some((stale["name"].clone(), false)));
        assert!(cached_row(&c, "mini", "%9").is_none());
        c.insert("new-route".into(), seen(Duration::ZERO));
        let recovered = cached_pane_from(&c, "mini", "%8", true).unwrap();
        assert_eq!(recovered["state_fresh"], true);
        assert_eq!(recovered["kind"], "permission");
    }

    #[test]
    fn character_inventory_ignores_mirrors_duplicate_routes_and_the_same_conversation() {
        let first = serde_json::json!({"id":"%1", "surface_key":"one", "name":"쿠모"});
        let second = serde_json::json!({"id":"%2", "surface_key":"two", "name":"아사히"});
        let mirror = serde_json::json!({"id":"%6", "surface_key":"one", "name":"쿠모", "mirror_of":"mini"});
        let hidden = serde_json::json!({"id":"%3", "name":"니지", "closed":true, "response_end":{"session_id":"moving"}});
        let empty = serde_json::json!({"id":"%4", "name":null, "closed":true});
        let rows = || [("mini", &first), ("mini", &first), ("book", &second), ("book", &mirror), ("mini", &hidden), ("mini", &empty)].into_iter();
        assert_eq!(native_character_names(rows(), ""), ["쿠모", "아사히", "니지"]);
        assert_eq!(native_character_names(rows(), "moving"), ["쿠모", "아사히"], "a conversation does not block itself");
    }

    #[test]
    fn confirmed_device_id_merges_guest_routes_preserving_user_metadata_and_fallback() {
        let configured = parse(&serde_json::json!([{
            "label":"Saved Mini", "ssh":"mini", "base":"http://127.0.0.1:18795", "home":true,
            "roots":{"/local":"/remote"}
        }])).remove(0);
        let mut guest = configured.clone();
        guest.label = "mini.local".into(); guest.guest = true; guest.ssh = None;
        guest.base = "http://127.0.0.1:19011".into(); guest.home = false; guest.roots.clear();
        let seen = |age| Seen { at: Instant::now() - age, requested_at: Instant::now() - age, panes: vec![], sync:true,
            build:Some("build".into()), machine_id:Some("same-stable-machine-id".into()),
            rtt_ms: None, device_colors: None, disk: None, notes: None, memos: None };
        let mut c = Cache::from([(configured.label.clone(), seen(Duration::ZERO)),
            (guest.label.clone(), seen(Duration::ZERO))]);
        for rows in [vec![configured.clone(), guest.clone()], vec![guest.clone(), configured.clone()]] {
            let merged = canonical_roster(rows, &c);
            assert_eq!(merged.len(), 1);
            assert_eq!(merged[0].label, configured.label);
            assert_eq!(merged[0].base, configured.base);
            assert_eq!(merged[0].roots, configured.roots);
            assert!(merged[0].home);
        }
        c.get_mut(&configured.label).unwrap().at = Instant::now() - STALE_AFTER;
        let merged = canonical_roster(vec![configured.clone(), guest.clone()], &c);
        assert_eq!(merged[0].label, configured.label);
        assert_eq!(merged[0].base, guest.base);
        assert!(seen_for_machine(&merged[0], &c).unwrap().at.elapsed() < STALE_AFTER);
        c.get_mut(&guest.label).unwrap().machine_id = Some("another-device".into());
        assert_eq!(canonical_roster(vec![configured.clone(), guest.clone()], &c).len(), 2);
        c.clear();
        assert_eq!(canonical_roster(vec![configured, guest], &c).len(), 2, "never merge by localhost or similar names");
    }

    #[test]
    fn announced_guest_joins_the_roster_without_a_file_entry() {
        std::env::set_var("KASATERM_MACHINES", r#"[{"label":"명부","ssh":"listed"}]"#);
        announce_guest("손님", 19123, "guest.local", "/Users/guest", "abc123", "");
        let all = machines();
        let g = all.iter().find(|m| m.label == "손님").expect("알려 온 기계가 목록에 선다");
        assert!(g.guest);
        assert_eq!(g.base, "http://127.0.0.1:19123");
        assert!(!g.tunneled, "알려 온 기계로는 이쪽이 터널을 들지 않는다");
        assert!(g.roots.iter().any(|(_, r)| r == "/Users/guest"));
        // 파일 항목과 이름이 겹치면 파일 쪽이 이긴다.
        announce_guest("명부", 19124, "", "", "", "");
        let listed = machines().into_iter().filter(|m| m.label == "명부").collect::<Vec<_>>();
        assert_eq!(listed.len(), 1);
        assert!(!listed[0].guest);
        std::env::remove_var("KASATERM_MACHINES");
    }

    #[test]
    fn a_repeated_announcement_is_not_news() {
        let say = |port, build, id| announce_guest("되풀이", port, "h.local", "/Users/h", build, id);
        assert!(say(19125, "aaa", "id1"), "처음 알려 오면 바로 배우러 간다");
        for _ in 0..3 {
            assert!(!say(19125, "aaa", "id1"), "바퀴마다 오는 같은 말에 한 바퀴를 앞당기면 두 기기가 서로를 끝없이 깨운다");
        }
        assert!(say(19125, "bbb", "id1"), "버전이 바뀌었다");
        assert!(say(19125, "bbb", "id2"), "카사넷 열쇠가 바뀌었다");
        assert!(say(19126, "bbb", "id2"), "오는 길이 바뀌었다");
        assert!(!say(19126, "bbb", "id2"));
    }

    #[test]
    fn reverse_port_is_stable_and_out_of_the_forward_range() {
        assert_eq!(reverse_port("맥북"), reverse_port("맥북"));
        let p = reverse_port("맥북");
        assert!((19000..19500).contains(&p));
        assert!(!(18900..18990).contains(&tunnel_port("맥북")) || p != tunnel_port("맥북"));
    }

    #[test]
    fn direct와_uplink_생존을_구분한다() {
        assert_eq!(availability(Some(Duration::from_secs(1)), false), (true, Some("direct")));
        assert_eq!(availability(Some(STALE_AFTER), true), (true, Some("uplink")));
        assert_eq!(availability(None, true), (true, Some("uplink")));
        assert_eq!(availability(None, false), (false, None));
    }

    #[test]
    fn uplink_only는_online이지만_stale_direct_자료를_되살리지_않는다() {
        let stale = Seen {
            at: Instant::now() - STALE_AFTER,
            requested_at: Instant::now() - STALE_AFTER,
            panes: vec![serde_json::json!({"id":"old"})],
            sync: true,
            build: Some("same-build".to_string()),
            machine_id: Some("stable-mini-1".to_string()),
            rtt_ms: None,
            device_colors: None, disk: None, notes: None, memos: None,
        };
        let uplink = crate::uplink::GatewayMachine {
            id: "stable-mini-1".to_string(),
            machine: "nachoneko".to_string(),
            aliases: vec!["nachoneko".to_string()],
        };
        let relayed = snapshot_machine(m(), Some(&stale), Some(&uplink), "same-build");
        assert_eq!(relayed["online"], true);
        assert_eq!(relayed["online_via"], "uplink");
        assert_eq!(relayed["route"], "~stable-mini-1");
        assert_eq!(relayed["panes"], serde_json::json!([]));
        assert!(relayed["build"].is_null());
        assert_eq!(relayed["build_match"], false);

        let down = snapshot_machine(m(), Some(&stale), None, "same-build");
        assert_eq!(down["online"], false);
        assert!(down["online_via"].is_null());
    }

    #[test]
    fn 표시별명과_달라도_학습한_stable_id로만_잇는다() {
        let seen = Seen {
            at: Instant::now() - STALE_AFTER,
            requested_at: Instant::now() - STALE_AFTER,
            panes: Vec::new(),
            sync: true,
            build: None,
            machine_id: Some("stable-mini-1".to_string()),
            rtt_ms: None,
            device_colors: None, disk: None, notes: None, memos: None,
        };
        let live = vec![crate::uplink::GatewayMachine {
            id: "stable-mini-1".to_string(),
            machine: "nachoneko".to_string(),
            aliases: vec!["nachoneko.local".to_string()],
        }];
        let machine = m();
        assert_eq!(machine.label, "미니");
        assert_eq!(matching_uplink(&machine, Some(&seen), &live).map(|up| up.id.as_str()), Some("stable-mini-1"));

        let wrong = vec![crate::uplink::GatewayMachine {
            id: "other-machine".to_string(),
            machine: "nachoneko".to_string(),
            aliases: Vec::new(),
        }];
        assert!(matching_uplink(&machine, Some(&seen), &wrong).is_none());
    }

    #[test]
    fn 같은_별명이_서로_다른_id면_uplink_online으로_치지_않는다() {
        let machine = m();
        let live = vec![
            crate::uplink::GatewayMachine {
                id: "mini-one".to_string(),
                machine: "미니".to_string(),
                aliases: Vec::new(),
            },
            crate::uplink::GatewayMachine {
                id: "mini-two".to_string(),
                machine: "미니".to_string(),
                aliases: Vec::new(),
            },
        ];
        assert!(matching_uplink(&machine, None, &live).is_none());
    }

    /// 앞 앱이 남긴 ssh 가 포트를 듣고 있으면 이 앱이 띄우지 않았어도 산 터널이다.
    #[test]
    fn a_tunnel_left_by_the_previous_app_counts_as_alive() {
        // 이 기기에서 도는 앱의 터널이 이미 쥔 포트는 건너뛴다.
        let (label, left) = (0..500)
            .map(|n| format!("이어 쓰는 터널 {n}"))
            .find_map(|label| Some((std::net::TcpListener::bind(("127.0.0.1", tunnel_port(&label))).ok()?, label)))
            .map(|(left, label)| (label, left))
            .unwrap();
        assert_eq!(tunnel_state(&label), (true, None));
        drop(left);
        assert!(!tunnel_state(&label).0);
    }

    #[test]
    fn ssh_only_entry_gets_a_tunnel_base() {
        let v = parse(&serde_json::json!([{"label": "나쵸네코", "ssh": "nachoneko"}]));
        assert_eq!(v.len(), 1);
        assert!(v[0].tunneled);
        assert_eq!(v[0].ssh.as_deref(), Some("nachoneko"));
        assert_eq!(v[0].base, format!("http://127.0.0.1:{}", tunnel_port("나쵸네코")));
        let p = tunnel_port("나쵸네코");
        assert!((18900..18990).contains(&p));
        assert_eq!(p, tunnel_port("나쵸네코"));
    }

    #[test]
    fn explicit_base_wins_over_ssh() {
        let v = parse(&serde_json::json!([{"label": "미니", "ssh": "mini", "base": "http://127.0.0.1:18795/"}]));
        assert!(!v[0].tunneled);
        assert_eq!(v[0].base, "http://127.0.0.1:18795");
    }

    #[test]
    fn entry_without_base_or_ssh_is_dropped() {
        assert!(parse(&serde_json::json!([{"label": "빈것"}])).is_empty());
    }

    fn m() -> Machine {
        parse(&serde_json::json!([{
            "label": "미니",
            "base": "http://127.0.0.1:18791/",
            "roots": {
                "/Users/kasa/Desktop/momewomo": "/Users/miku/momewomo",
                "/Users/kasa/Desktop/momewomo/nacho-neko": "/Users/miku/nacho-neko",
                "/Users/kasa/Desktop": "/Users/miku/Desktop",
            },
        }]))
        .remove(0)
    }

    #[test]
    fn kvm_field_parses_and_blank_means_none() {
        // kvm 이 있으면 「화면 보기」가 화면공유 대신 이 문을 연다 — 빈 문자열은
        // 없는 것과 같아야 한다(반쪽 설정으로 빈 주소를 열지 않게).
        let v = serde_json::json!([
            {"label":"팜","base":"http://127.0.0.1:1","kvm":"https://10.1.21.150/kvm/"},
            {"label":"빈값","base":"http://127.0.0.1:2","kvm":"  "},
            {"label":"없음","base":"http://127.0.0.1:3"},
        ]);
        let ms = parse(&v);
        assert_eq!(ms[0].kvm.as_deref(), Some("https://10.1.21.150/kvm/"));
        assert_eq!(ms[1].kvm, None);
        assert_eq!(ms[2].kvm, None);
    }

    #[test]
    fn longest_local_prefix_wins() {
        // nacho-neko 는 부모(momewomo) 규칙보다 자기 규칙을 먼저 받아야 한다.
        let m = m();
        assert_eq!(
            map_local_to_remote(&m, "/Users/kasa/Desktop/momewomo/nacho-neko").as_deref(),
            Some("/Users/miku/nacho-neko")
        );
        assert_eq!(
            map_local_to_remote(&m, "/Users/kasa/Desktop/momewomo/kasaterm").as_deref(),
            Some("/Users/miku/momewomo/kasaterm")
        );
        assert_eq!(
            map_local_to_remote(&m, "/Users/kasa/Desktop").as_deref(),
            Some("/Users/miku/Desktop")
        );
    }

    #[test]
    fn prefix_must_end_on_a_path_boundary() {
        // "/Users/kasa/Desktop" 규칙이 "/Users/kasa/Desktop2" 를 물면 안 된다.
        let m = m();
        assert_eq!(map_local_to_remote(&m, "/Users/kasa/Desktop2/x"), None);
    }

    #[test]
    fn reverse_mapping_prefers_the_longest_remote_prefix() {
        let m = m();
        assert_eq!(
            map_remote_to_local(&m, "/Users/miku/nacho-neko").as_deref(),
            Some("/Users/kasa/Desktop/momewomo/nacho-neko")
        );
        assert_eq!(
            map_remote_to_local(&m, "/Users/miku/momewomo/kasaterm").as_deref(),
            Some("/Users/kasa/Desktop/momewomo/kasaterm")
        );
    }

    #[test]
    fn base_trailing_slash_is_normalized() {
        assert_eq!(m().base, "http://127.0.0.1:18791");
    }
}
