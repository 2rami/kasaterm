//! `kasaterm-cli sh <기기> -- <명령>` 과 폴더 `cp`(docs/kasa-shell.md).
//!
//! ssh 처럼 한 줄로 끝난다 — 표준입력을 넘기고, 출력과 오류를 갈래째 그대로 내고, 종료 코드를 돌려준다. 그 기기에 칸을 만들지
//! 않는다. 기기로 가는 길과 열쇠는 앱이 쥐고 있어, 앱이 연 루프백 문에 붙어 틀(`shell_wire`)만 주고받는다.

mod over_ssh;

use super::*;
use crate::shell_wire::{kind, Start, What, MAX_FRAME};
use std::io::Read as _;
use std::net::TcpStream;

/// 길이 안 열렸거나 도중에 끊겼다 — 명령이 낸 코드와 섞이지 않게 ssh 와 같은 수를 쓴다.
const NO_WAY: i32 = 255;
const CHUNK: usize = 32 * 1024;

pub(super) const USAGE: &str = "sh <기기> [--cwd 폴더] [--ssh] -- <명령>";

struct Ask {
    machine: String,
    cwd: Option<String>,
    /// 카사텀 길을 안 쓰고 바로 ssh 로.
    ssh: bool,
    what: What,
}

/// 그 기기까지 길이 안 열렸다 — 명령은 아직 가지 않았다.
#[derive(Debug)]
struct Unreached {
    why: String,
    /// 앱이 찾은 명부 이름. 앱에 못 붙었으면 모른다.
    machine: Option<String>,
}

impl std::fmt::Display for Unreached {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.machine {
            Some(machine) => write!(f, "{machine}: {}", self.why),
            None => f.write_str(&self.why),
        }
    }
}

impl std::error::Error for Unreached {}

/// 인자가 하나면 셸 한 줄(`'cd x && y | z'`), 여럿이면 낱말 그대로 넘긴다 — ssh 는 빈칸으로 이어 붙여 따옴표가 사라진다.
fn ask(args: &[String]) -> Result<Ask> {
    let (machine, rest) = args.split_first().filter(|(m, _)| !m.starts_with('-')).ok_or_else(|| anyhow!("{USAGE}"))?;
    let (mut cwd, mut ssh) = (None, false);
    let mut i = 0;
    while let Some(arg) = rest.get(i) {
        match arg.as_str() {
            "--ssh" => { ssh = true; i += 1; }
            "--cwd" => {
                cwd = Some(rest.get(i + 1).cloned().ok_or_else(|| anyhow!("--cwd 뒤에 폴더가 필요해요"))?);
                i += 2;
            }
            "--" => { i += 1; break; }
            a if a.starts_with("--") => return Err(anyhow!("모르는 옵션: {a} — {USAGE}")),
            _ => break,
        }
    }
    let what = match &rest[i..] {
        [] => return Err(anyhow!("돌릴 명령이 없어요 — {USAGE}. 그 기기에 앉아 칠 칸이 필요하면 kasaterm-cli window-new --on '{machine}'")),
        [line] => What::Line(line.clone()),
        words => What::Words(words.to_vec()),
    };
    Ok(Ask { machine: machine.clone(), cwd, ssh, what })
}

pub(super) fn run(args: &[String]) -> Result<i32> {
    if args.first().is_some_and(|a| a == "--log") {
        return log(&args[1..]);
    }
    let Ask { machine, cwd, ssh, what } = ask(args)?;
    if ssh {
        return over_ssh::run(&over_ssh::find(&machine)?, cwd.as_deref(), &what);
    }
    let mut line = match Line::open(&machine, Start { what: what.clone(), cwd: cwd.clone(), from: Default::default() }) {
        Ok(line) => line,
        Err(error) => {
            eprintln!("kasaterm-cli: {error:#}");
            // 거절당한 것과 달리 못 닿은 것은 명령이 가지 않았고 표준입력도 그대로라 ssh 로 처음부터 돌릴 수 있다.
            let far = error.downcast_ref::<Unreached>().and_then(|no| over_ssh::find(no.machine.as_deref().unwrap_or(&machine)).ok());
            let Some(far) = far else { return Ok(NO_WAY) };
            eprintln!("kasaterm-cli: ssh({})로 돌려요. 그 기기의 기록에는 안 남아요", far.ssh);
            return over_ssh::run(&far, cwd.as_deref(), &what);
        }
    };
    line.feed_stdin()?;
    let (mut out, mut err) = (std::io::stdout().lock(), std::io::stderr().lock());
    Ok(match line.pump(|which, body| {
        let to: &mut dyn std::io::Write = if which == kind::STDERR { &mut err } else { &mut out };
        to.write_all(body)?;
        to.flush()
    }) {
        Ok(done) => done["code"].as_i64().unwrap_or(1) as i32,
        Err(error) => { eprintln!("kasaterm-cli: {error:#}"); NO_WAY }
    })
}

/// 앱이 이어 준 줄 하나. `lost` 면 끝 말을 못 듣고 끊겼다.
struct Line {
    tcp: TcpStream,
    lost: bool,
}

fn put(tcp: &mut TcpStream, which: u8, body: &[u8]) -> std::io::Result<()> {
    let mut head = [which, 0, 0, 0, 0];
    head[1..].copy_from_slice(&(body.len() as u32).to_be_bytes());
    tcp.write_all(&head)?;
    tcp.write_all(body)
}

impl Line {
    fn open(machine: &str, start: Start) -> Result<Self> {
        if API_TARGET.get().is_some() {
            return Err(anyhow!("sh 는 이 기기 앱을 거쳐요 — --api 와 같이 못 써요"));
        }
        // 보드가 아는 이름(「회사 맥북」의 앞부분)도 받는다. 보드에 없는 명부 이름은 앱이 찾는다.
        let id = machine_source(machine).ok().map(|s| row_text(&s, "machine_id").to_string());
        let resp = resolve_socket_path().and_then(|socket| roundtrip(&socket, &Request { id: json!("sh"), method: "shell.open".into(),
            params: json!({ "machine": machine, "machine_id": id, "pane": std::env::var("KASATERM_PANE_ID").ok(), "start": start }) }))
            .map_err(|e| Unreached { why: format!("이 기기 카사텀에 못 붙었어요({e:#})"), machine: None })?;
        let found = resp.result.filter(|_| resp.ok).ok_or_else(|| anyhow!(resp.error.map(|e| e.message).unwrap_or_else(|| "앱이 답하지 않았어요".into())))?;
        if let Some(why) = found["unreached"].as_str() {
            return Err(Unreached { why: why.into(), machine: found["machine"].as_str().map(str::to_owned) }.into());
        }
        let port = found["port"].as_u64().and_then(|p| u16::try_from(p).ok()).ok_or_else(|| anyhow!("앱이 이전 버전이라 카사셸을 몰라요"))?;
        let mut tcp = TcpStream::connect(("127.0.0.1", port))?;
        tcp.set_nodelay(true)?;
        tcp.write_all(found["key"].as_str().unwrap_or_default().as_bytes())?;
        Ok(Self { tcp, lost: false })
    }

    /// 터미널에서 직접 치는 입력은 넘기지 않는다 — 칸 없는 명령이라 되물을 자리가 없다. 파이프·파일만 뒤에서 읽어 넘기고,
    /// 명령이 먼저 끝나면 읽던 채로 두고 나간다(닫히지 않는 파이프를 기다리지 않는다).
    fn feed_stdin(&mut self) -> Result<()> {
        if std::io::IsTerminal::is_terminal(&std::io::stdin()) {
            return Ok(put(&mut self.tcp, kind::EOF, &[])?);
        }
        let mut to = self.tcp.try_clone()?;
        std::thread::spawn(move || {
            let (mut from, mut buf) = (std::io::stdin(), vec![0u8; CHUNK]);
            while let Ok(n @ 1..) = from.read(&mut buf) {
                if put(&mut to, kind::STDIN, &buf[..n]).is_err() { return; }
            }
            let _ = put(&mut to, kind::EOF, &[]);
        });
        Ok(())
    }

    fn next(&mut self) -> Result<Said> {
        let mut head = [0u8; 5];
        self.tcp.read_exact(&mut head).map_err(|_| { self.lost = true; anyhow!("앱과 끊겼어요. 끝났는지는 몰라요") })?;
        let len = u32::from_be_bytes([head[1], head[2], head[3], head[4]]) as usize;
        anyhow::ensure!(len <= MAX_FRAME, "틀이 너무 커요");
        let mut body = vec![0u8; len];
        self.tcp.read_exact(&mut body)?;
        match head[0] {
            kind::EXIT => Ok(Said::End(serde_json::from_slice(&body)?)),
            kind::ERROR => Err(anyhow!(String::from_utf8_lossy(&body).into_owned())),
            which => Ok(Said::Piece(which, body)),
        }
    }

    /// 끝을 알릴 때까지 출력을 건넨다. 돌려주는 것은 끝 말(`{"code", "path"?}`)이다.
    fn pump(&mut self, mut each: impl FnMut(u8, &[u8]) -> std::io::Result<()>) -> Result<Value> {
        loop {
            match self.next()? {
                Said::Piece(which, body) => each(which, &body)?,
                Said::End(done) => return Ok(done),
            }
        }
    }
}

enum Said {
    Piece(u8, Vec<u8>),
    End(Value),
}

/// `sh --log [기기] [N]` — 다른 기기가 돌린 것. 기기를 안 주면 이 기기에 남은 기록이다.
fn log(args: &[String]) -> Result<i32> {
    let limit = args.iter().find_map(|a| a.parse::<u32>().ok()).unwrap_or(20);
    let machine = args.iter().find(|a| a.parse::<u32>().is_err());
    let resp = roundtrip(&resolve_socket_path()?, &Request { id: json!("sh"), method: "shell.log".into(),
        params: json!({ "machine": machine, "machine_id": machine.and_then(|m| machine_source(m).ok()).map(|s| row_text(&s, "machine_id").to_string()), "limit": limit }) })?;
    let found = resp.result.filter(|_| resp.ok).ok_or_else(|| anyhow!(resp.error.map(|e| e.message).unwrap_or_else(|| "기록을 못 읽었어요".into())))?;
    let runs = found["runs"].as_array().cloned().unwrap_or_default();
    if runs.is_empty() {
        println!("아직 다른 기기가 돌린 것이 없어요.");
    }
    for run in runs {
        println!("{}", log_line(&run));
    }
    Ok(0)
}

fn log_line(run: &Value) -> String {
    let at = run["at_ms"].as_u64().and_then(crate::tell::clock_hm).unwrap_or_default();
    let end = match run.get("code") {
        None => "도는 중".to_string(),
        Some(Value::Null) => "끊겨서 멈춤".into(),
        Some(code) if code == 0 => "끝남".into(),
        Some(code) => format!("실패({code})"),
    };
    let who = [row_text(run, "who"), row_text(run, "machine")].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join("@");
    let what = match row_text(run, "what") { "receive" => "받음 ", "send" => "보냄 ", _ => "" };
    format!("{at}  {end:<8} {who:<18} {what}{}", row_text(run, "line"))
}

// ── cp ───────────────────────────────────────────────────────────────────────

/// 폴더가 끼었거나 다른 기기에서 가져오는 `cp`. 파일만 보내는 것은 끊겨도 이어지는 조각 올리기(`cp.rs`)가 맡는다.
pub(super) fn copy(args: &[String]) -> Result<Option<i32>> {
    let merge = args.iter().any(|a| a == "--merge");
    let args: Vec<String> = args.iter().filter(|a| !matches!(a.as_str(), "--merge" | "-r" | "-R" | "-a")).cloned().collect();
    let Some((last, sources)) = args.split_last().filter(|(_, s)| !s.is_empty()) else { return Ok(None) };
    let remote: Vec<(&str, &str)> = sources.iter().filter_map(|s| far(s)).collect();
    if !remote.is_empty() {
        let machine = remote[0].0;
        if remote.len() != sources.len() || remote.iter().any(|(m, _)| *m != machine) || far(last).is_some() {
            return Err(anyhow!("한 기기에서 이쪽으로 가져오거나, 이쪽에서 한 기기로 보내는 것만 돼요"));
        }
        return fetch(machine, remote.iter().map(|(_, p)| p.to_string()).collect(), last, merge).map(Some);
    }
    let Some((machine, dest)) = far(last) else { return Ok(None) };
    if !merge && !sources.iter().any(|s| std::path::Path::new(s).is_dir()) {
        return Ok(None);
    }
    send(machine, sources, dest, merge).map(Some)
}

/// `기기:경로`. 이 기기에 그 이름의 파일이 있거나 윈도우 드라이브(`C:\`)면 이 기기 경로다.
fn far(arg: &str) -> Option<(&str, &str)> {
    let (machine, path) = arg.split_once(':')?;
    let drive = machine.len() == 1 && machine.bytes().all(|b| b.is_ascii_alphabetic());
    (!machine.is_empty() && !machine.contains(['/', '\\']) && !drive && !std::path::Path::new(arg).exists()).then_some((machine, path))
}

/// 묶은 것을 틀로 넘긴다. 끝까지 묶었을 때만 끝을 알린다 — 도중에 멎으면 받는 쪽이 버린다.
struct Sending {
    tcp: TcpStream,
    bytes: u64,
}

impl std::io::Write for Sending {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        put(&mut self.tcp, kind::STDIN, buf)?;
        self.bytes += buf.len() as u64;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn send(machine: &str, sources: &[String], dest: &str, merge: bool) -> Result<i32> {
    let mut paths = Vec::new();
    for source in sources {
        paths.push(std::fs::canonicalize(source).map_err(|e| anyhow!("{source}: {e}"))?);
    }
    let names = paths.iter().zip(sources).map(|(p, s)| crate::folder_tar::top_name(p).ok_or_else(|| anyhow!("{s} 은(는) 통째로 못 보내요"))).collect::<Result<Vec<_>>>()?;
    let dest = if dest.is_empty() { "~/Downloads" } else { dest };
    let mut line = Line::open(machine, Start { what: What::Unpack { dest: dest.into(), names, merge }, cwd: None, from: Default::default() })?;
    let to = line.tcp.try_clone()?;
    let packing = std::thread::spawn(move || -> Result<u64> {
        let mut buffered = std::io::BufWriter::with_capacity(CHUNK, Sending { tcp: to, bytes: 0 });
        let packed = crate::folder_tar::pack(&paths, &mut buffered);
        let mut sending = buffered.into_inner().map_err(|e| anyhow!("{}", e.error()))?;
        if let Err(error) = packed {
            let _ = sending.tcp.shutdown(std::net::Shutdown::Both);
            return Err(error);
        }
        put(&mut sending.tcp, kind::EOF, &[])?;
        Ok(sending.bytes)
    });
    let done = line.pump(|_, _| Ok(()));
    let packed = packing.join().map_err(|_| anyhow!("묶다가 멈췄어요"))?;
    // 받는 쪽이 거절하면 묶기도 끊기고, 이쪽 파일을 못 읽으면 줄도 끊긴다 — 먼저 틀어진 쪽의 말을 전한다.
    let (done, bytes) = match (done, packed) {
        (Err(told), _) if !line.lost => return Err(told),
        (_, Err(broke)) => return Err(broke),
        (done, Ok(bytes)) => (done?, bytes),
    };
    println!("{machine}:{} ({})", row_text(&done, "path"), crate::folder_tar::size_label(bytes));
    Ok(0)
}

/// 틀에서 표준출력 몫만 이어 읽는다. 끝 말을 들어야 다 온 것이다.
struct Receiving {
    line: Line,
    held: Vec<u8>,
    at: usize,
    bytes: u64,
    ended: bool,
}

impl std::io::Read for Receiving {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        while self.at == self.held.len() && !self.ended {
            match self.line.next().map_err(std::io::Error::other)? {
                Said::Piece(kind::STDOUT, body) => { self.bytes += body.len() as u64; (self.held, self.at) = (body, 0); }
                Said::Piece(..) => {}
                Said::End(_) => self.ended = true,
            }
        }
        let n = buf.len().min(self.held.len() - self.at);
        buf[..n].copy_from_slice(&self.held[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

fn fetch(machine: &str, paths: Vec<String>, to: &str, merge: bool) -> Result<i32> {
    use unicode_normalization::UnicodeNormalization as _;
    let to = std::env::current_dir()?.join(to);
    let names: Vec<String> = paths.iter().map(|p| p.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or("").nfc().collect()).collect();
    if names.iter().any(|n| n.is_empty() || n == "~" || n == "." || n == "..") {
        return Err(anyhow!("가져올 파일이나 폴더 이름까지 적어 주세요(예: {machine}:~/결과)"));
    }
    // 받을 자리가 폴더면 그 안에 같은 이름으로, 아니면 그 이름으로(scp 와 같다).
    let inside = to.is_dir() || names.len() > 1 || to.to_string_lossy().ends_with(['/', '\\']);
    let folder = if inside { to.clone() } else { to.parent().unwrap_or(&to).to_path_buf() };
    let target = |name: &str| if inside { to.join(name) } else { to.clone() };
    if let Some(held) = names.iter().map(|n| target(n)).find(|p| p.is_dir() && !merge) {
        return Err(anyhow!("{} 폴더가 이미 있어요. 덮어서 합치려면 --merge 를 붙이세요", held.display()));
    }
    let straight = merge && inside;
    let staging = if straight { folder.clone() } else { folder.join(format!(".kasa-받는중-{}", std::process::id())) };
    std::fs::create_dir_all(&staging)?;
    let result = (|| {
        let mut line = Line::open(machine, Start { what: What::Pack { paths }, cwd: None, from: Default::default() })?;
        put(&mut line.tcp, kind::EOF, &[])?;
        let mut from = Receiving { line, held: Vec::new(), at: 0, bytes: 0, ended: false };
        crate::folder_tar::unpack(&mut from, &staging, &names)?;
        std::io::copy(&mut from, &mut std::io::sink())?;
        if !straight {
            for name in &names { std::fs::rename(staging.join(name), target(name))?; }
        }
        Ok::<_, anyhow::Error>(from.bytes)
    })();
    if !straight { let _ = std::fs::remove_dir_all(&staging); }
    let bytes = result?;
    for name in &names { println!("{}", target(name).display()); }
    eprintln!("{} 가져옴", crate::folder_tar::size_label(bytes));
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(args: &[&str]) -> Vec<String> {
        args.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn one_argument_is_a_shell_line_and_several_are_words() {
        let one = ask(&v(&["맥미니", "--", "cd x && ls | wc -l"])).unwrap();
        assert_eq!((one.machine.as_str(), one.what), ("맥미니", What::Line("cd x && ls | wc -l".into())));
        let words = ask(&v(&["맥미니", "--cwd", "~/레포", "--", "git", "commit", "-m", "두 낱말"])).unwrap();
        assert_eq!((words.cwd.as_deref(), words.what), (Some("~/레포"), What::Words(v(&["git", "commit", "-m", "두 낱말"]))));
        assert_eq!(ask(&v(&["맥미니", "uptime"])).unwrap().what, What::Line("uptime".into()));
        let ssh = ask(&v(&["맥미니", "--ssh", "--cwd", "/tmp", "--", "ls"])).unwrap();
        assert!(ssh.ssh && !words.ssh && ssh.cwd.as_deref() == Some("/tmp") && ssh.what == What::Line("ls".into()));
        for bad in [&["맥미니"][..], &["맥미니", "--"], &["--", "ls"], &[], &["맥미니", "--tty", "ls"], &["맥미니", "--cwd"]] {
            assert!(ask(&v(bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_colon_names_a_machine_unless_it_is_a_path_here() {
        assert_eq!(far("맥미니:~/결과"), Some(("맥미니", "~/결과")));
        assert_eq!(far("맥미니:"), Some(("맥미니", "")));
        for here in ["a.txt", "./a:b", "/tmp/a:b", r"C:\work\a", ":x"] { assert_eq!(far(here), None, "{here}"); }
    }

    #[test]
    fn plain_file_pushes_keep_the_resumable_way() {
        let dir = std::env::temp_dir().join(format!("kasa-sh-cp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.txt");
        std::fs::write(&file, "a").unwrap();
        assert!(copy(&v(&[file.to_str().unwrap(), "맥미니:~/"])).unwrap().is_none());
        assert!(copy(&v(&["맥미니:a", "집:b"])).is_err() && copy(&v(&["맥미니:a", "집:b", "."])).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_log_line_reads_who_what_and_how_it_ended() {
        let run = |code: Value| json!({ "at_ms": 0, "who": "시오", "machine": "회사 맥북", "what": "run", "line": "git status", "code": code });
        assert!(log_line(&run(json!(0))).ends_with("끝남       시오@회사 맥북           git status"), "{}", log_line(&run(json!(0))));
        assert!(log_line(&run(json!(101))).contains("실패(101)") && log_line(&run(Value::Null)).contains("끊겨서 멈춤"));
        let mut live = run(json!(0));
        live.as_object_mut().unwrap().remove("code");
        assert!(log_line(&live).contains("도는 중"));
    }
}
