//! 보고하지 않는 프로그램의 감지 규칙 — 전경 작업의 argv 를 규칙에 맞춰 되살릴 낱말로 가른다.
//!
//! 규칙 밖의 플래그가 하나라도 있으면 감지하지 않는다(모르는 플래그가 무엇을 하는지 모르니 다시 돌리지 않는다).
//! 낱말은 플래그와 그 값을 한 덩이로 묶어 돌려준다 — 「뺄 플래그」가 값까지 함께 빼야 하기 때문이다.

use super::Kind;

/// 되살릴 argv 의 한 덩이. `flag` 가 있으면 그 이름으로 뺄 수 있다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Token {
    pub flag: Option<String>,
    pub words: Vec<String>,
}

impl Token {
    fn word(w: &str) -> Self {
        Self { flag: None, words: vec![w.to_string()] }
    }
    fn flag(name: &str, value: Option<&str>) -> Self {
        let mut words = vec![name.to_string()];
        words.extend(value.map(str::to_string));
        Self { flag: Some(name.to_string()), words }
    }
}

/// 프로세스 argv 를 사람이 친 모양으로 편다. node 는 제목을 argv[0] 한 칸에 이어 써(`npm run dev`) 나머지를
/// 비우고, npm·pnpm 같은 노드 스크립트는 `node <경로>/pnpm dev` 로 뜬다.
pub(crate) fn normalize(argv: &[String]) -> Vec<String> {
    let mut argv: Vec<String> = argv.to_vec();
    if argv.first().is_some_and(|a| a.contains(' ')) && argv[1..].iter().all(String::is_empty) {
        argv = argv[0].split_whitespace().map(str::to_string).collect();
    }
    if argv.len() >= 2 && matches!(program_name(&argv[0]).as_str(), "node" | "nodejs") {
        let script = program_name(&argv[1]);
        let script = script.trim_end_matches(".js").trim_end_matches(".cjs").trim_end_matches(".mjs");
        if matches!(script, "npm" | "pnpm" | "yarn") {
            argv = std::iter::once(script.to_string()).chain(argv[2..].iter().cloned()).collect();
        }
    }
    argv
}

/// 경로를 뗀 실행 이름. Windows 확장자는 뗀다. macOS 의 `python3` 는 프레임워크의 `Python` 으로 exec 해 argv[0] 이
/// 그 경로로 바뀐다(2026-12-14 실측) — 다시 켤 때 PATH 에서 찾을 이름으로 되돌린다.
pub(crate) fn program_name(arg0: &str) -> String {
    let base = arg0.rsplit(['/', '\\']).next().unwrap_or(arg0).trim_start_matches('-');
    let lower = base.to_ascii_lowercase();
    match lower.strip_suffix(".exe") {
        Some(stem) => stem.to_string(),
        None if base == "Python" && arg0.contains("Python3.framework") => "python3".to_string(),
        None => base.to_string(),
    }
}

/// 이 규칙이 그 argv 를 되살릴 수 있으면 덩이들(첫 덩이는 프로그램 이름).
pub(crate) fn parse(kind: Kind, argv: &[String]) -> Option<Vec<Token>> {
    let (program, rest) = argv.split_first()?;
    let name = program_name(program);
    let mut tokens = match kind {
        Kind::Ssh if name == "ssh" => ssh(rest)?,
        Kind::Editor if matches!(name.as_str(), "nvim" | "vim" | "vi" | "view") => vim(rest)?,
        Kind::Editor if matches!(name.as_str(), "hx" | "nano" | "micro") => plain_files(rest)?,
        Kind::Tail if name == "tail" => tail(rest)?,
        Kind::Dev => dev(&name, rest)?,
        _ => return None,
    };
    tokens.insert(0, Token::word(&name));
    Some(tokens)
}

fn safe_word(w: &str) -> bool {
    !w.is_empty() && !w.chars().any(|c| c.is_control())
}

/// `ssh [플래그] 호스트` — 원격 명령이 붙은 실행은 다시 돌리지 않는다(같은 명령을 원격에서 또 실행하게 된다).
/// 배경으로 가거나(`-f`) 한 번 묻고 끝나는 것(`-G`·`-V`·`-O`·`-Q`)·표준 입출력 중계(`-W`·`-s`)는 받지 않는다.
fn ssh(rest: &[String]) -> Option<Vec<Token>> {
    const PLAIN: &str = "46AaCgKkMNqTtvXxYy";
    const VALUED: &str = "BbcDEeFIiJLlmoPpRSw";
    let mut out = Vec::new();
    let mut host: Option<&str> = None;
    let mut it = rest.iter();
    while let Some(arg) = it.next() {
        if host.is_some() {
            return None;
        }
        if arg == "--" {
            host = Some(it.next()?);
            continue;
        }
        if let Some(chars) = arg.strip_prefix('-').filter(|c| !c.is_empty()) {
            for (i, c) in chars.char_indices() {
                if PLAIN.contains(c) {
                    out.push(Token::flag(&format!("-{c}"), None));
                } else if VALUED.contains(c) {
                    let tail = &chars[i + c.len_utf8()..];
                    let value = if tail.is_empty() { it.next()?.as_str() } else { tail };
                    if !safe_word(value) {
                        return None;
                    }
                    out.push(Token::flag(&format!("-{c}"), Some(value)));
                    break;
                } else {
                    return None;
                }
            }
            continue;
        }
        host = Some(arg);
    }
    let host = host?;
    let host_ok = host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "._@:%[]-".contains(c))
        && !host.starts_with('-');
    if !host_ok {
        return None;
    }
    out.push(Token::word(host));
    Some(out)
}

/// `nvim [창 나누기·읽기 전용·세션] 파일…`. 명령을 실행하는 플래그(`-c`·`--cmd`·`-u`·`--listen`·`-l`)는 받지 않는다.
fn vim(rest: &[String]) -> Option<Vec<Token>> {
    let mut out = Vec::new();
    let mut files_only = false;
    let mut it = rest.iter().peekable();
    while let Some(arg) = it.next() {
        if !safe_word(arg) {
            return None;
        }
        if files_only {
            out.push(Token::word(arg));
        } else if arg == "--" {
            files_only = true;
            out.push(Token::word(arg));
        } else if arg == "-S" {
            let value = it.next_if(|next| !next.starts_with(['-', '+'])).map(String::as_str);
            out.push(Token::flag("-S", value));
        } else if let Some(flag) = arg.strip_prefix('-') {
            let mut chars = flag.chars();
            let ok = match chars.next() {
                Some('O' | 'o' | 'p') => chars.all(|c| c.is_ascii_digit()),
                Some('R' | 'd' | 'b' | 'n' | 'Z') => chars.next().is_none(),
                _ => false,
            };
            if !ok {
                return None;
            }
            out.push(Token::flag(arg, None));
        } else if let Some(line) = arg.strip_prefix('+') {
            if !line.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            out.push(Token::word(arg));
        } else {
            out.push(Token::word(arg));
        }
    }
    Some(out)
}

/// 플래그 없이 파일만(줄 번호 `+N` 은 받는다) — hx·nano·micro.
fn plain_files(rest: &[String]) -> Option<Vec<Token>> {
    rest.iter()
        .map(|arg| {
            let ok = safe_word(arg)
                && !arg.starts_with('-')
                && arg.strip_prefix('+').is_none_or(|n| n.chars().all(|c| c.is_ascii_digit()));
            ok.then(|| Token::word(arg))
        })
        .collect()
}

/// `tail -f|-F … 파일…` — 따라보기가 아닌 tail 은 곧 끝나니 다시 켤 것이 없다. 파일이 없으면(파이프 입력) 받지 않는다.
/// `--pid` 는 옛 프로세스를 가리키므로 받지 않는다.
fn tail(rest: &[String]) -> Option<Vec<Token>> {
    let mut out = Vec::new();
    let mut follow = false;
    let mut files = 0;
    let mut it = rest.iter();
    let number = |v: &str| !v.is_empty() && v.trim_start_matches(['+', '-']).chars().all(|c| c.is_ascii_alphanumeric());
    while let Some(arg) = it.next() {
        if !safe_word(arg) {
            return None;
        }
        if let Some(long) = arg.strip_prefix("--") {
            let (name, value) = long.split_once('=').map_or((long, None), |(n, v)| (n, Some(v)));
            match (name, value) {
                ("follow", None | Some("name" | "descriptor")) => follow = true,
                ("retry" | "quiet" | "silent" | "verbose", None) => {}
                ("lines" | "bytes" | "sleep-interval", Some(v)) if number(v) => {}
                _ => return None,
            }
            out.push(Token { flag: Some(format!("--{name}")), words: vec![arg.clone()] });
        } else if let Some(chars) = arg.strip_prefix('-').filter(|c| !c.is_empty()) {
            if chars.chars().all(|c| c.is_ascii_digit()) {
                out.push(Token::flag(arg, None));
                continue;
            }
            for (i, c) in chars.char_indices() {
                match c {
                    'f' | 'F' => {
                        follow = true;
                        out.push(Token::flag(&format!("-{c}"), None));
                    }
                    'r' | 'q' | 'v' => out.push(Token::flag(&format!("-{c}"), None)),
                    'n' | 'c' | 'b' | 's' => {
                        let tail = &chars[i + 1..];
                        let value = if tail.is_empty() { it.next()?.as_str() } else { tail };
                        if !number(value) {
                            return None;
                        }
                        out.push(Token::flag(&format!("-{c}"), Some(value)));
                        break;
                    }
                    _ => return None,
                }
            }
        } else {
            files += 1;
            out.push(Token::word(arg));
        }
    }
    (follow && files > 0).then_some(out)
}

/// 개발 서버 — 패키지 스크립트 이름이 dev·start·serve·watch·preview(와 그 변형 `dev:web`)인 것, 그리고
/// `python3 -m http.server`. 빌드·배포·설치처럼 다시 돌리면 일이 생기는 스크립트는 받지 않는다.
fn dev(name: &str, rest: &[String]) -> Option<Vec<Token>> {
    let words: Vec<&str> = rest.iter().map(String::as_str).collect();
    if name.starts_with("python") && name[6..].chars().all(|c| c.is_ascii_digit() || c == '.') {
        return http_server(&words);
    }
    let (script, passthrough) = match (name, words.as_slice()) {
        // npm 은 제목에서 `--` 를 지워 인자가 npm 것인지 스크립트 것인지 못 가른다 — 인자 없는 것만.
        ("npm", ["run" | "run-script", script]) => (*script, &[][..]),
        ("npm", ["start"]) => ("start", &[][..]),
        ("pnpm" | "yarn" | "bun", ["run", script, rest @ ..]) => (*script, rest),
        ("pnpm" | "yarn" | "bun", [script, rest @ ..]) => (*script, rest),
        _ => return None,
    };
    if !dev_script(script) {
        return None;
    }
    let passthrough = match passthrough {
        [] => &[][..],
        ["--", args @ ..] if !args.is_empty() => args,
        _ => return None,
    };
    let safe = |w: &&str| !w.is_empty() && w.chars().all(|c| c.is_ascii_alphanumeric() || "._:=/@,+-".contains(c));
    if !passthrough.iter().all(safe) {
        return None;
    }
    let mut out: Vec<Token> = words[..words.len() - passthrough.len()].iter().map(|w| Token::word(w)).collect();
    out.extend(passthrough.iter().map(|w| if w.starts_with('-') { Token::flag(w, None) } else { Token::word(w) }));
    Some(out)
}

fn dev_script(script: &str) -> bool {
    let base = script.split([':', '-', '.', '_']).next().unwrap_or("");
    matches!(base, "dev" | "start" | "serve" | "watch" | "preview")
        && script.chars().all(|c| c.is_ascii_alphanumeric() || ":._-".contains(c))
}

/// `python3 -m http.server [포트] [--bind 주소] [--directory 폴더]`. CGI 는 스크립트를 실행하므로 받지 않는다.
fn http_server(words: &[&str]) -> Option<Vec<Token>> {
    let ["-m", "http.server", rest @ ..] = words else { return None };
    let mut out = vec![Token::word("-m"), Token::word("http.server")];
    let mut it = rest.iter();
    let mut port = false;
    while let Some(arg) = it.next() {
        match *arg {
            "-b" | "--bind" | "-d" | "--directory" | "-p" | "--protocol" => {
                let value = it.next()?;
                if !safe_word(value) {
                    return None;
                }
                out.push(Token::flag(arg, Some(value)));
            }
            p if !port && !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()) => {
                port = true;
                out.push(Token::word(p));
            }
            _ => return None,
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(line: &str) -> Vec<String> {
        line.split_whitespace().map(str::to_string).collect()
    }

    fn back(kind: Kind, line: &str) -> Option<String> {
        parse(kind, &normalize(&argv(line))).map(|t| t.into_iter().flat_map(|t| t.words).collect::<Vec<_>>().join(" "))
    }

    #[test]
    fn ssh_keeps_interactive_logins_and_refuses_remote_commands() {
        assert_eq!(back(Kind::Ssh, "ssh devbox").as_deref(), Some("ssh devbox"));
        assert_eq!(back(Kind::Ssh, "/usr/bin/ssh -At -p2222 user@devbox").as_deref(), Some("ssh -A -t -p 2222 user@devbox"));
        assert_eq!(back(Kind::Ssh, "ssh -L 8080:localhost:80 -N mini").as_deref(), Some("ssh -L 8080:localhost:80 -N mini"));
        for refused in ["ssh devbox uptime", "ssh -f -N devbox", "ssh -G devbox", "ssh -W host:22 jump", "ssh", "ssh -Z x"] {
            assert_eq!(back(Kind::Ssh, refused), None, "{refused}");
        }
    }

    #[test]
    fn editors_reopen_files_but_never_run_command_flags() {
        assert_eq!(back(Kind::Editor, "nvim src/main.rs").as_deref(), Some("nvim src/main.rs"));
        assert_eq!(back(Kind::Editor, "vim -O2 +42 a.rs b.rs").as_deref(), Some("vim -O2 +42 a.rs b.rs"));
        assert_eq!(back(Kind::Editor, "nvim -S Session.vim").as_deref(), Some("nvim -S Session.vim"));
        assert_eq!(back(Kind::Editor, "hx notes.md").as_deref(), Some("hx notes.md"));
        for refused in ["nvim -c qa! x", "nvim --cmd x", "vim -u NONE x", "nvim --listen /tmp/s", "nvim +:!rm x", "nano -x f"] {
            assert_eq!(back(Kind::Editor, refused), None, "{refused}");
        }
    }

    #[test]
    fn tail_needs_follow_and_a_file() {
        assert_eq!(back(Kind::Tail, "tail -f app.log").as_deref(), Some("tail -f app.log"));
        assert_eq!(back(Kind::Tail, "tail -fn100 a.log b.log").as_deref(), Some("tail -f -n 100 a.log b.log"));
        assert_eq!(back(Kind::Tail, "tail --follow=name --retry x.log").as_deref(), Some("tail --follow=name --retry x.log"));
        for refused in ["tail app.log", "tail -f", "tail -f --pid=42 x.log", "tail -Z -f x"] {
            assert_eq!(back(Kind::Tail, refused), None, "{refused}");
        }
    }

    #[test]
    fn dev_servers_cover_package_scripts_and_python_http_server() {
        assert_eq!(back(Kind::Dev, "npm run dev").as_deref(), Some("npm run dev"));
        assert_eq!(
            parse(Kind::Dev, &normalize(&["npm run dev".to_string(), String::new(), String::new()]))
                .map(|t| t.len()),
            Some(3)
        );
        assert_eq!(back(Kind::Dev, "node /opt/homebrew/bin/pnpm dev:web").as_deref(), Some("pnpm dev:web"));
        assert_eq!(back(Kind::Dev, "yarn run start -- --port 3000").as_deref(), Some("yarn run start -- --port 3000"));
        assert_eq!(back(Kind::Dev, "python3 -m http.server 8000 --bind 127.0.0.1").as_deref(), Some("python3 -m http.server 8000 --bind 127.0.0.1"));
        assert_eq!(
            back(Kind::Dev, "/Applications/Xcode.app/Contents/Developer/Library/Frameworks/Python3.framework/Versions/3.9/Resources/Python.app/Contents/MacOS/Python -m http.server").as_deref(),
            Some("python3 -m http.server")
        );
        for refused in [
            "npm run build",
            "npm run dev --port 3000",
            "npm install",
            "pnpm deploy",
            "yarn dev --port 3000",
            "python3 -m http.server --cgi",
            "python3 manage.py runserver",
            "bun run dev -- $(rm)",
        ] {
            assert_eq!(back(Kind::Dev, refused), None, "{refused}");
        }
    }
}
