//! `kasa-relay` — 폰 관문 서버. 앱이 업링크로 붙고 폰은 `/u/<slug>/…` 로 들어온다.
//! 배포 위치(넷버드망·클러스터)와 무관 — 어디서 실행하든 코드는 같다.
//!
//!   kasa-relay [--bind <주소>] [--port <n>] [--state <파일>] [--database <파일>]
//!   (기본 127.0.0.1 · 8790 · ~/.config/kasaterm/relay-state.json)
//!
//!   kasa-relay account add|passwd|disable|enable|list [<이름>] [--database <파일> | --accounts <파일>]
//!   (기본 ~/.config/kasaterm/relay-accounts.json — 돌고 있는 관문이 바뀐 것을 알아서 다시 읽는다)
//!
//! 관문 자체는 주소(slug)를 인증하지 않는다 — 그건 각 앱이 한다(`gateway.rs` 머리말). 계정은
//! 기기 로그인(`POST /relay/login`)에만 쓴다.

use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use kasa_gateway::relay_migration;
use kasa_identity::relay_auth::{self, Account, Accounts};
use kasa_identity::relay_db::Db;

fn config_file(name: &str) -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config/kasaterm").join(name))
}

fn main() -> anyhow::Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let database = take_flag(&mut args, "--database")?.map(PathBuf::from)
        .or_else(|| std::env::var_os("KASA_RELAY_DATABASE").filter(|s| !s.is_empty()).map(PathBuf::from));
    match args.first().map(String::as_str) {
        Some("account") => return account_cmd(&mut args[1..].to_vec(), database.as_deref()),
        Some("database") => return database_cmd(&mut args[1..].to_vec(), database.as_deref()),
        _ => {}
    }
    let bind = take_flag(&mut args, "--bind")?.unwrap_or_else(|| "127.0.0.1".to_string());
    let port: u16 = take_flag(&mut args, "--port")?.map_or(Ok(8790), |port| port.parse())
        .context("invalid relay port")?;
    let state = take_flag(&mut args, "--state")?.map(PathBuf::from)
        .or_else(|| config_file("relay-state.json"));
    anyhow::ensure!(args.is_empty(), "kasa-relay [--bind ADDR] [--port PORT] [--state FILE] [--database FILE]");
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build()?;
    rt.block_on(kasa_gateway::relay::serve_with_database(&bind, port, state, database))
}

fn take_flag(args: &mut Vec<String>, flag: &str) -> anyhow::Result<Option<String>> {
    let Some(index) = args.iter().position(|arg| arg == flag) else { return Ok(None); };
    args.remove(index);
    anyhow::ensure!(index < args.len() && !args[index].starts_with("--"), "{flag} requires a value");
    Ok(Some(args.remove(index)))
}

fn database_cmd(args: &mut Vec<String>, database: Option<&Path>) -> anyhow::Result<()> {
    let database = database.context("select the SQLite database with --database FILE")?;
    let from = take_flag(args, "--from")?.map(PathBuf::from);
    let to = take_flag(args, "--to")?.map(PathBuf::from);
    match (args.as_slice(), from.as_deref(), to.as_deref()) {
        ([verb], Some(dir), None) if verb == "import" => relay_migration::import(dir, database),
        ([verb], None, Some(dir)) if verb == "export" => relay_migration::export(database, dir),
        ([verb], None, Some(file)) if verb == "backup" => Db::backup(database, file),
        ([verb], None, None) if verb == "check" => Db::check(database),
        _ => bail!("kasa-relay database import --from DIR | export --to DIR | backup --to FILE | check (pass --database FILE)"),
    }
}

fn account_cmd(args: &mut Vec<String>, database: Option<&Path>) -> anyhow::Result<()> {
    let legacy = take_flag(args, "--accounts")?.map(PathBuf::from);
    anyhow::ensure!(legacy.is_none() || database.is_none(), "choose --database or --accounts");
    let accounts = if let Some(path) = database {
        Accounts::from_db(Db::open(path)?)
    } else {
        let path = legacy.or_else(|| config_file("relay-accounts.json")).context("select --database or --accounts")?;
        relay_migration::ensure_legacy_mode(Some(&path))?;
        Accounts::new(Some(path))
    };
    let verb = args.first().map(String::as_str).unwrap_or_default();
    let need_name = || -> anyhow::Result<String> {
        let name = args.get(1).context("계정 이름을 주세요")?.trim().to_lowercase();
        anyhow::ensure!(args.len() == 2 && relay_auth::valid_account_name(&name), "계정 이름은 소문자·숫자·-·_ 2~32자예요");
        Ok(name)
    };
    match verb {
        "add" | "passwd" => {
            let name = need_name()?;
            if verb == "passwd" && !accounts.exists(&name) {
                bail!("계정이 없어요 — 먼저 add");
            }
            if verb == "add" && accounts.exists(&name) {
                bail!("계정이 이미 있어요 — 비밀번호를 바꾸려면 passwd");
            }
            let password = read_new_password()?;
            let hash = relay_auth::hash_password(&password);
            accounts.update(|file| {
                if verb == "add" {
                    if relay_auth::login_owner(file, &name).is_some() {
                        return Err("login_taken");
                    }
                    file.accounts.insert(name.clone(), Account {
                        pbkdf2_sha256: hash, created: relay_auth::now_secs(), disabled: false, login: None,
                    });
                } else {
                    file.accounts.get_mut(&name).ok_or("no_such_account")?.pbkdf2_sha256 = hash;
                }
                Ok(())
            }).map_err(anyhow::Error::msg)?;
            println!("{name} 계정을 {}어요.", if verb == "add" { "만들었" } else { "고쳤" });
        }
        "disable" | "enable" => {
            let name = need_name()?;
            accounts.update(|file| {
                file.accounts.get_mut(&name).ok_or("no_such_account")?.disabled = verb == "disable";
                Ok(())
            }).map_err(anyhow::Error::msg)?;
            println!("{name} 계정을 {}어요.", if verb == "disable" { "막았" } else { "다시 열었" });
        }
        "list" if args.len() == 1 => {
            let mut entries = accounts.summary();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            for (name, _, disabled) in entries {
                let login = accounts.login_of(&name).filter(|login| login != &name);
                let login = login.map(|login| format!("  (로그인 아이디 {login})")).unwrap_or_default();
                println!("{name}{login}{}", if disabled { "  (막힘)" } else { "" });
            }
        }
        _ => bail!("kasa-relay account add|passwd|disable|enable|list [NAME] [--database FILE | --accounts FILE]"),
    }
    Ok(())
}

fn read_new_password() -> anyhow::Result<String> {
    let pw = relay_auth::read_secret("새 비밀번호: ")?;
    if pw.chars().count() < relay_auth::MIN_PASSWORD_CHARS {
        anyhow::bail!("비밀번호는 {}자 이상이어야 해요", relay_auth::MIN_PASSWORD_CHARS);
    }
    if relay_auth::stdin_is_tty() && relay_auth::read_secret("한 번 더: ")? != pw {
        anyhow::bail!("두 번 친 비밀번호가 달라요");
    }
    Ok(pw)
}
