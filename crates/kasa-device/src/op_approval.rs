//! 키체인 비밀 읽기 — 그 맥의 Touch ID 한 번으로(docs/secret-touchid-approval.md).
//!
//! 학생 칸의 `kasaterm-cli secret read|run`은 소켓을 거쳐 [`read`]에 닿는다. 사람이 그 맥 앞에서 Touch ID로 허락해야 키체인에서
//! 값을 꺼내고, 값은 소켓으로 요청한 프로세스에만 간다. 처음 꺼내는 항목은 macOS 가 접근 허용 창을 한 번 더 띄운다.
//! 폰 Face ID 로 넘기던 길은 걷었다(2026-12-25). 이름의 `op` 는 1Password 로 읽던 때의 것이다.

// 키체인과 Touch ID 는 맥에만 있다. 다른 기기에서는 거절하는 문만 남아 나머지가 안 쓰인다.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::io::Write as _;
use std::path::PathBuf;
use std::time::Instant;

use anyhow::{anyhow, bail};
use serde_json::{json, Value};

#[cfg(target_os = "macos")]
mod touch_id;

const MAX_REFS: usize = 16;
const AUDIT_ROTATE: u64 = 2 * 1024 * 1024;

/// 요청한 쪽 — 소켓이 peer 프로세스로 찾은 칸·학생과, 그 프로세스가 아직 살아 있나.
pub struct Origin {
    pub pane: String,
    pub student: String,
    pub alive: Box<dyn Fn() -> bool + Send>,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(target_os = "macos")]
mod keychain {
    const NOT_FOUND: i32 = -25300;

    /// 학생이 고른 항목의 값. 일반 암호를 먼저, 없으면 같은 이름의 인터넷 암호(서버)를 본다. 계정을 비우면 그 서비스의
    /// 아무 항목이나 잡힌다. 이 앱이 만들지 않은 항목은 macOS 가 이 맥에 접근 허용 창을 띄우고 답이 올 때까지 기다린다.
    pub fn value(service: &str, account: Option<&str>) -> anyhow::Result<Vec<u8>> {
        use security_framework::os::macos::passwords::{
            find_generic_password, find_internet_password, SecAuthenticationType, SecProtocolType,
        };
        let account = account.unwrap_or("");
        let refused = |code: i32| match code {
            USER_CANCELED | AUTH_FAILED => anyhow::anyhow!("keychain_denied"),
            code => anyhow::anyhow!("keychain: {code}"),
        };
        match find_generic_password(None, service, account) {
            Ok((password, _)) => return Ok(password.to_vec()),
            Err(error) if error.code() != NOT_FOUND => return Err(refused(error.code())),
            Err(_) => {}
        }
        match find_internet_password(None, service, None, account, "", None, SecProtocolType::Any, SecAuthenticationType::Any) {
            Ok((password, _)) => Ok(password.to_vec()),
            Err(error) if error.code() == NOT_FOUND => anyhow::bail!("not_found"),
            Err(error) => Err(refused(error.code())),
        }
    }

    const USER_CANCELED: i32 = -128;
    const AUTH_FAILED: i32 = -25293;
}

#[cfg(not(target_os = "macos"))]
mod keychain {
    pub fn value(_: &str, _: Option<&str>) -> anyhow::Result<Vec<u8>> {
        anyhow::bail!("unsupported")
    }
}

// ── 감사 ──────────────────────────────────────────────────────────────────────

fn audit_path() -> Option<PathBuf> {
    crate::device_auth::sync_environment_allowed().then(kasa_socket::home_dir).flatten().map(|home| home.join(".config/kasaterm/op-audit.jsonl"))
}

/// 값·토큰은 안 적는다 — 누가·언제·어느 칸에서·어떤 참조를·누가 허락했고 결과가 무엇인지만.
fn audit(line: Value) {
    let Some(path) = audit_path() else { return };
    if std::fs::metadata(&path).is_ok_and(|meta| meta.len() > AUDIT_ROTATE) {
        let _ = std::fs::rename(&path, path.with_extension("jsonl.1"));
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    if let Ok(mut file) = options.open(&path) {
        let mut line = line;
        line["at"] = json!(now_ms());
        let _ = writeln!(file, "{line}");
    }
}

// ── 참조 ──────────────────────────────────────────────────────────────────────

/// 참조 꼴 — `keychain://<서비스>` 또는 `keychain://<서비스>#<계정>`. 서비스 이름에 `#` 이 들어갈 수 있어 계정은
/// 마지막 `#` 뒤다.
pub const REF_PREFIX: &str = "keychain://";

pub fn parse_ref(reference: &str) -> Option<(&str, Option<&str>)> {
    let rest = reference.strip_prefix(REF_PREFIX)?;
    let (service, account) = match rest.rsplit_once('#') {
        Some((service, account)) => (service, Some(account)),
        None => (rest, None),
    };
    (!service.is_empty() && account.is_none_or(|a| !a.is_empty())).then_some((service, account))
}

fn check_refs(refs: &[String]) -> anyhow::Result<()> {
    if refs.is_empty() || refs.len() > MAX_REFS {
        bail!("bad_ref");
    }
    for reference in refs {
        if reference.len() > 256 || reference.chars().any(char::is_control) || parse_ref(reference).is_none() {
            bail!("bad_ref");
        }
    }
    Ok(())
}

/// 허락이 난 뒤에 값을 꺼낸다.
fn resolve(refs: &[String]) -> anyhow::Result<Vec<String>> {
    refs.iter()
        .map(|reference| {
            let (service, account) = parse_ref(reference).ok_or_else(|| anyhow!("bad_ref"))?;
            String::from_utf8(keychain::value(service, account)?).map_err(|_| anyhow!("not_text"))
        })
        .collect()
}

fn clip(text: &str, max_chars: usize) -> String {
    text.chars().map(|c| if c.is_control() { ' ' } else { c }).take(max_chars).collect()
}

fn nonce() -> String {
    use ring::rand::SecureRandom as _;
    let mut bytes = [0u8; 16];
    ring::rand::SystemRandom::new().fill(&mut bytes).expect("system random");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

// ── 소켓 쪽 ───────────────────────────────────────────────────────────────────

struct ReadAudit(Value);

impl ReadAudit {
    fn new(id: &str, origin: &Origin, cwd: &str, refs: &[String], route: &str) -> Self {
        Self(json!({"id": id, "student": origin.student, "pane": origin.pane, "cwd": cwd, "refs": refs, "route": route}))
    }

    fn event(&self, event: &str, extra: Value) {
        let mut line = self.0.clone();
        if let (Some(fields), Value::Object(extra)) = (line.as_object_mut(), extra) {
            fields.extend(extra);
        }
        line["event"] = json!(event);
        audit(line);
    }

    fn approved(&self, origin: &Origin, refs: &[String], by: Value) -> anyhow::Result<Vec<String>> {
        if !(origin.alive)() {
            self.event("cancelled", json!({"reason": "requester_gone", "by": by}));
            bail!("cancelled");
        }
        let started = Instant::now();
        match resolve(refs) {
            Ok(values) => {
                self.event("resolved", json!({"by": by, "ms": started.elapsed().as_millis() as u64}));
                Ok(values)
            }
            Err(error) => {
                self.event("failed", json!({"reason": clip(&error.to_string(), 300), "by": by}));
                Err(error)
            }
        }
    }
}

/// 사람이 그 맥 앞에서 Touch ID 로 허락해야 읽는다. 격리 실행은 사람을 부르지 않고 거절한다.
pub fn read(refs: &[String], cwd: &str, origin: &Origin) -> anyhow::Result<Vec<String>> {
    check_refs(refs)?;
    anyhow::ensure!(crate::device_auth::sync_environment_allowed(), "isolated_run");
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (cwd, origin);
        bail!("touch_id_missing")
    }
    #[cfg(target_os = "macos")]
    {
        use touch_id::Decision;
        let audit = ReadAudit::new(&nonce(), origin, cwd, refs, "touch_id");
        let refused = match touch_id::approve(origin, refs) {
            Decision::Approved => return audit.approved(origin, refs, json!({"label": "Touch ID"})),
            Decision::Busy => bail!("approval_busy"),
            Decision::Cancelled => "cancelled",
            Decision::Denied => "touch_id_denied",
            Decision::Missing => "touch_id_missing",
            Decision::Away => "nobody_here",
            Decision::TooMany => "too_many_items",
            Decision::Expired => "expired",
        };
        audit.event("refused", json!({"reason": refused}));
        bail!("{refused}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keychain_refs_name_a_service_and_maybe_an_account() {
        assert_eq!(parse_ref("keychain://github.com"), Some(("github.com", None)));
        assert_eq!(parse_ref("keychain://db#me@x.com"), Some(("db", Some("me@x.com"))));
        assert_eq!(parse_ref("keychain://a#b#c"), Some(("a#b", Some("c"))), "계정은 마지막 # 뒤");
        for bad in ["keychain://", "keychain://#me", "keychain://svc#", "op://vault/item/field", "github.com"] {
            assert!(parse_ref(bad).is_none(), "{bad}");
        }
        let ok = |r: &[&str]| check_refs(&r.iter().map(|x| x.to_string()).collect::<Vec<_>>()).map_err(|e| e.to_string());
        assert!(ok(&["keychain://db#deploy", "keychain://api"]).is_ok());
        assert_eq!(ok(&[]).unwrap_err(), "bad_ref");
        assert_eq!(ok(&["op://kasaterm-agents/db/password"]).unwrap_err(), "bad_ref", "1Password 참조는 더 안 받는다");
        assert_eq!(ok(&["keychain://a\nb"]).unwrap_err(), "bad_ref");
    }

    /// 손으로 돌리는 시험 — `security add-generic-password -A -s kasaterm.probe -a probe -w probe-value` 로 넣은 항목을 읽는다
    /// (`-A` 라 허용 창이 안 뜬다). `cargo test -p kasa-device real_keychain -- --ignored`.
    #[test]
    #[ignore]
    #[cfg(target_os = "macos")]
    fn a_real_keychain_item_is_read_by_service_and_account() {
        assert_eq!(keychain::value("kasaterm.probe", Some("probe")).unwrap(), b"probe-value");
        assert_eq!(keychain::value("kasaterm.probe", None).unwrap(), b"probe-value");
        assert_eq!(keychain::value("kasaterm.probe", Some("nobody")).unwrap_err().to_string(), "not_found");
        assert_eq!(keychain::value("kasaterm.no-such-service", None).unwrap_err().to_string(), "not_found");
    }
}
