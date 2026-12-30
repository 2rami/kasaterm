//! 카사텀 길이 안 열릴 때 `sh` 가 쓰는 비상 길.
//!
//! 카사셸은 두 기기의 앱이 다 살아 있어야 한다. 앱이 업데이트로 다시 뜨는 동안이나 저쪽 앱이 멎었을 때, 고치러 들어갈
//! 길까지 같이 막힌다. 명부에 ssh 주소가 적힌 맥·리눅스 기기면 그 주소로 같은 명령을 돌린다. 앱을 안 거치므로 명부는
//! 파일에서 읽고, 받는 기기의 기록에는 남지 않는다.

use super::*;
use crate::ssh_host;
use std::process::{Command, Stdio};

#[derive(Debug, PartialEq)]
pub(super) struct Far {
    pub ssh: String,
    key: Option<String>,
    /// 비밀번호로 들어가는 기기 — 사람이 칸에서 연 연결을 이어 쓴다.
    shared: bool,
}

pub(super) fn find(machine: &str) -> Result<Far> {
    let path = crate::machines_path().ok_or_else(|| anyhow!("이 실행은 기기 명부를 쓰지 않아요"))?;
    let text = std::fs::read_to_string(&path).with_context(|| format!("기기 명부({})를 못 읽었어요", path.display()))?;
    pick(&serde_json::from_str::<Vec<Value>>(&text)?, machine)
}

/// 보드와 같은 규칙 — 이름 그대로, 없으면 하나로 갈리는 앞부분.
fn pick(roster: &[Value], machine: &str) -> Result<Far> {
    let wanted = spaced(machine);
    let label = |m: &Value| spaced(row_text(m, "label"));
    let mut found: Vec<&Value> = roster.iter().filter(|m| label(m) == wanted).collect();
    if found.is_empty() {
        found = roster.iter().filter(|m| label(m).starts_with(&wanted)).collect();
    }
    let [one] = found[..] else { return Err(anyhow!("명부에서 「{machine}」 기기를 하나로 못 골랐어요")) };
    let text = |key: &str| Some(row_text(one, key).trim()).filter(|t| !t.is_empty()).map(str::to_owned);
    // 앞이 `-` 인 주소는 ssh 가 옵션으로 읽는다.
    let ssh = text("ssh").filter(|t| !t.starts_with('-')).ok_or_else(|| anyhow!("「{machine}」 에는 ssh 주소가 없어요"))?;
    Ok(Far { ssh, key: text("key"), shared: text("serve_socket").is_some() })
}

impl Far {
    fn command(&self) -> Command {
        let mut c = Command::new("ssh");
        c.args(["-T", "-o", "BatchMode=yes", "-o", "ConnectTimeout=8", "-o", "ServerAliveInterval=15", "-o", "ServerAliveCountMax=3"]);
        if let Some(key) = &self.key {
            c.args(["-i", key, "-o", "IdentitiesOnly=yes"]);
        }
        if self.shared {
            c.args(ssh_host::control_args());
        }
        c.arg(&self.ssh);
        c
    }

    /// 그 기기의 홈. Windows 의 cmd 는 작은따옴표를 몰라 감싼 줄을 쪼개 돌리므로, sh 꼴로 답한 기기에만 명령을 보낸다.
    fn home(&self) -> Result<String> {
        let out = self.command().arg("printf %s \"$HOME\"").stdin(Stdio::null()).output().context("ssh 를 못 띄웠어요")?;
        let home = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if out.status.success() && home.starts_with('/') {
            return Ok(home);
        }
        if out.status.code() == Some(NO_WAY) {
            let said = String::from_utf8_lossy(&out.stderr);
            let why = said.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("아무 말 없이 끊겼어요");
            return Err(anyhow!("ssh({})로도 못 닿았어요: {why}", self.ssh));
        }
        Err(anyhow!("맥·리눅스가 아니라 대신 못 돌려요. 직접 들어가려면: ssh {}", self.ssh))
    }
}

/// 카사셸과 같은 뜻으로 돌 한 줄 — 로그인 셸, 폴더 기본은 홈, 낱말은 다시 쪼개지지 않게.
fn line(home: &str, cwd: Option<&str>, what: &What) -> Result<String> {
    let run = match what {
        What::Line(line) => line.clone(),
        What::Words(words) => words.iter().map(|w| ssh_host::quote(w)).collect::<Vec<_>>().join(" "),
        What::Unpack { .. } | What::Pack { .. } => return Err(anyhow!("폴더 묶음은 ssh 로 안 보내요")),
    };
    let dir = match cwd.unwrap_or("~") {
        "~" => home.to_owned(),
        dir if dir.starts_with('/') => dir.to_owned(),
        dir => format!("{}/{}", home.trim_end_matches('/'), dir.strip_prefix("~/").unwrap_or(dir)),
    };
    Ok(format!("cd {} && exec \"$SHELL\" -l -c {}", ssh_host::quote(&dir), ssh_host::quote(&run)))
}

pub(super) fn run(far: &Far, cwd: Option<&str>, what: &What) -> Result<i32> {
    let home = match far.home() {
        Ok(home) => home,
        Err(error) => { eprintln!("kasaterm-cli: {error:#}"); return Ok(NO_WAY); }
    };
    let typed = std::io::IsTerminal::is_terminal(&std::io::stdin());
    let status = far.command().arg(line(&home, cwd, what)?)
        .stdin(if typed { Stdio::null() } else { Stdio::inherit() })
        .status().context("ssh 를 못 띄웠어요")?;
    Ok(status.code().unwrap_or(NO_WAY))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_machine_with_an_ssh_address_can_fall_back() {
        let roster = [
            json!({ "label": "개인 맥북", "ssh": "home-wan", "key": "/k" }),
            json!({ "label": "개인 서버", "ssh": "me@box", "serve_socket": "/home/me/s.sock" }),
            json!({ "label": "폰 핫스팟", "base": "http://10.0.0.2:8765" }),
            json!({ "label": "이상한 주소", "ssh": "-oProxyCommand=x" }),
        ];
        assert_eq!(pick(&roster, "개인  맥북").unwrap(), Far { ssh: "home-wan".into(), key: Some("/k".into()), shared: false });
        assert_eq!(pick(&roster, "개인 서").unwrap(), Far { ssh: "me@box".into(), key: None, shared: true });
        for none in ["개인", "폰 핫스팟", "이상한 주소", "없는 기기"] {
            assert!(pick(&roster, none).is_err(), "{none}");
        }
    }

    /// 저쪽 로그인 셸이 받는 그대로 돌려 본다.
    #[cfg(unix)]
    #[test]
    fn the_far_shell_reads_folder_words_and_line_as_given() {
        let home = std::env::temp_dir().join(format!("kasa over's ssh {}", std::process::id()));
        std::fs::create_dir_all(home.join("두 폴더")).unwrap();
        let home = home.canonicalize().unwrap();
        let far = |cwd: Option<&str>, what: What| {
            let out = Command::new("/bin/sh").arg("-c").arg(line(home.to_str().unwrap(), cwd, &what).unwrap())
                .env("SHELL", "/bin/sh").env("HOME", &home).output().unwrap();
            (String::from_utf8_lossy(&out.stdout).into_owned(), out.status.code())
        };
        let words = ["printf", "[%s]", "두 낱말", "$HOME", "a'b", "*", ""].map(String::from).to_vec();
        assert_eq!(far(None, What::Words(words)), ("[두 낱말][$HOME][a'b][*][]".into(), Some(0)));
        let inside = format!("{}\n", home.join("두 폴더").display());
        for cwd in ["~/두 폴더", "두 폴더", home.join("두 폴더").to_str().unwrap()] {
            assert_eq!(far(Some(cwd), What::Line("pwd | cat; exit 7".into())), (inside.clone(), Some(7)), "{cwd}");
        }
        assert_ne!(far(Some("없는 폴더"), What::Line("echo ran".into())), ("ran\n".into(), Some(0)));
        std::fs::remove_dir_all(home).unwrap();
    }
}
