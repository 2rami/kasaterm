//! macOS `pkill`·`pgrep` 의 「패턴 뒤 옵션」 찾기.
//!
//! BSD getopt 는 첫 패턴에서 옵션 읽기를 멈춘다. 그래서 `pkill -f idle-shoot.sh -n` 의 `-n` 은 「가장 새 것만」이
//! 아니라 두 번째 패턴이 되고, `-f` 와 겹쳐 명령줄에 「-n」이 든 프로세스를 모두 끈다. 칸 claude 는
//! `--plugin-dir …/session-name` 같은 인자를 달고 있어 한 칸의 그 한 줄이 옆 칸 claude 를 전부 끈다(2026-11-18 맥미니,
//! 2026-12-17 맥북에서 여덟 칸씩). 리눅스(GNU)는 옵션 순서를 섞어 받아 이 일이 없다.
//!
//! 칸의 PATH 앞에 선 `pkill`·`pgrep` 이 [`trailing_option`] 으로 막는다 — 어느 에이전트든, 사람이 쳐도 같다. 다른 맥으로
//! 보내는 `ssh 기기 'pkill …'` 은 그 감싼 명령을 안 거치므로, 도구 호출을 미리 볼 수 있는 하네스는 [`offending`] 으로 명령
//! 글을 본다. 판정이 안 서면 통과시킨다 — 해석 실수로 멀쩡한 명령을 막는 것이 더 나쁘다.

const TOOLS: [&str; 2] = ["pkill", "pgrep"];
/// 값을 따로 받는 옵션(macOS 맨 페이지). 붙여 쓴 꼴(`-P123`)은 한 낱말이라 셀 필요가 없다.
const TAKES_VALUE: &str = "FGPUdgtu";
const REDIRECTS: [&str; 10] = [">", ">>", "<", "<<", "<<<", ">&", "<&", "&>", "&>>", ">|"];
/// 명령 자리 앞에 붙어도 뒤 낱말이 실제 명령인 것들.
const PREFIXES: [&str; 16] = ["sudo", "command", "exec", "nohup", "time", "env", "then", "do", "else", "elif", "if", "while", "until", "!", "{", "caffeinate"];
const SHELLS: [&str; 4] = ["sh", "bash", "zsh", "dash"];
const PUNCT: &str = ";&|()<>\n";

#[derive(Debug, PartialEq, Eq)]
pub struct Offence {
    pub tool: String,
    pub option: String,
    pub fixed: String,
}

fn is_option(word: &str) -> bool {
    word.len() > 1 && word.starts_with('-')
}

fn takes_value(word: &str) -> bool {
    word.len() == 2 && word[1..].chars().all(|c| TAKES_VALUE.contains(c))
}

/// 패턴 뒤에 온 첫 옵션 낱말. `--` 뒤는 일부러 쓴 패턴이다.
pub fn trailing_option(args: &[String]) -> Option<&str> {
    let mut rest = args.iter();
    loop {
        let word = rest.next()?;
        if word == "--" {
            return None;
        }
        if !is_option(word) {
            break;
        }
        if takes_value(word) {
            rest.next();
        }
    }
    rest.map(String::as_str).find(|word| is_option(word))
}

fn quoted(word: &str) -> String {
    let plain = !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric() || "@%+=:,./-_".contains(c));
    if plain { word.to_string() } else { format!("'{}'", word.replace('\'', "'\"'\"'")) }
}

/// 옵션을 패턴 앞으로 옮긴 꼴.
fn reordered(tool: &str, args: &[String]) -> String {
    let (mut options, mut patterns) = (vec![tool.to_string()], Vec::new());
    let mut rest = args.iter();
    while let Some(word) = rest.next() {
        if is_option(word) {
            options.push(word.clone());
            if takes_value(word) {
                options.extend(rest.next().cloned());
            }
        } else {
            patterns.push(quoted(word));
        }
    }
    options.extend(patterns);
    options.join(" ")
}

/// 이 인자로 부르면 안 되는 까닭 — `pkill`·`pgrep` 자리에 선 감싼 명령이 쓴다.
pub fn check(tool: &str, args: &[String]) -> Option<Offence> {
    let option = trailing_option(args)?.to_string();
    Some(Offence { tool: tool.to_string(), option, fixed: reordered(tool, args) })
}

/// heredoc 본문은 셸 명령이 아니다 — 문서·스크립트에 적힌 예시를 막지 않게 걷는다.
fn strip_heredocs(text: &str) -> String {
    let mut out = Vec::new();
    let mut end: Option<String> = None;
    for line in text.split('\n') {
        if let Some(mark) = &end {
            if line.trim() == mark {
                end = None;
            }
            continue;
        }
        out.push(line);
        end = heredoc_mark(line);
    }
    out.join("\n")
}

fn heredoc_mark(line: &str) -> Option<String> {
    let mut from = 0;
    while let Some(at) = line[from..].find("<<") {
        let rest = &line[from + at + 2..];
        if let Some(rest) = rest.strip_prefix('<') {
            from = line.len() - rest.len();
            continue;
        }
        let rest = rest.strip_prefix('-').unwrap_or(rest).trim_start();
        let rest = rest.strip_prefix(['\'', '"']).unwrap_or(rest);
        let mark: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        return mark.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_').then_some(mark);
    }
    None
}

enum Token {
    Word(String),
    Punct(String),
}

/// 셸 낱말 나누기. 따옴표가 안 맞으면 `None` — 판정하지 않는다.
fn tokens(text: &str) -> Option<Vec<Token>> {
    let mut out = Vec::new();
    let mut word: Option<String> = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\r' => out.extend(word.take().map(Token::Word)),
            '\'' => {
                let held = word.get_or_insert_default();
                loop {
                    match chars.next()? {
                        '\'' => break,
                        c => held.push(c),
                    }
                }
            }
            '"' => {
                let held = word.get_or_insert_default();
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' => match chars.next()? {
                            c @ ('"' | '\\') => held.push(c),
                            c => held.extend(['\\', c]),
                        },
                        c => held.push(c),
                    }
                }
            }
            '\\' => word.get_or_insert_default().push(chars.next()?),
            c if PUNCT.contains(c) => {
                out.extend(word.take().map(Token::Word));
                let mut run = String::from(c);
                while let Some(c) = chars.next_if(|c| PUNCT.contains(*c)) {
                    run.push(c);
                }
                out.push(Token::Punct(run));
            }
            c => word.get_or_insert_default().push(c),
        }
    }
    out.extend(word.map(Token::Word));
    Some(out)
}

fn simple_commands(text: &str) -> Option<Vec<Vec<String>>> {
    let mut out = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let (mut skip, mut comment) = (false, false);
    // 백틱 명령 치환도 따로 도는 명령이다.
    for token in tokens(&strip_heredocs(text).replace('`', ";"))? {
        match token {
            Token::Punct(run) if REDIRECTS.contains(&run.as_str()) => {
                // `2>/dev/null` 의 2 는 패턴이 아니라 파일 번호다.
                if words.last().is_some_and(|w| w.chars().all(|c| c.is_ascii_digit())) {
                    words.pop();
                }
                skip = true;
            }
            Token::Punct(run) => {
                if !words.is_empty() {
                    out.push(std::mem::take(&mut words));
                }
                comment = comment && !run.contains('\n');
            }
            Token::Word(_) if comment => {}
            Token::Word(_) if skip => skip = false,
            Token::Word(word) if word.starts_with('#') => comment = true,
            Token::Word(word) => words.push(word),
        }
    }
    if !words.is_empty() {
        out.push(words);
    }
    Some(out)
}

fn tool_name(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// `-lc` 처럼 글을 명령으로 받는 셸 옵션.
fn runs_text(word: &str) -> bool {
    word.strip_prefix('-').is_some_and(|flags| flags.contains('c') && flags.chars().all(|c| c.is_ascii_lowercase()))
}

/// 셸 명령 글에서 막을 호출.
pub fn offending(text: &str) -> Option<Offence> {
    if !TOOLS.iter().any(|tool| text.contains(tool)) {
        return None;
    }
    nested(text, 0)
}

fn nested(text: &str, depth: usize) -> Option<Offence> {
    if depth > 2 {
        return None;
    }
    simple_commands(text)?.iter().find_map(|words| {
        let at = words.iter().position(|w| !PREFIXES.contains(&w.as_str()) && !is_assignment(w))?;
        let (command, args) = (tool_name(&words[at]), &words[at + 1..]);
        if TOOLS.contains(&command) {
            return check(command, args);
        }
        if SHELLS.contains(&command) {
            let at = args.iter().position(|a| runs_text(a))?;
            return nested(args.get(at + 1)?, depth + 1);
        }
        if !matches!(command, "ssh" | "eval") {
            return None;
        }
        // 원격 맥도 같은 BSD pkill 이다. 따옴표로 묶은 한 덩어리와 풀어 쓴 꼴을 다 본다.
        for (at, word) in args.iter().enumerate() {
            if TOOLS.contains(&tool_name(word)) {
                return check(tool_name(word), &args[at + 1..]);
            }
            if word.contains([' ', '\n', ';']) {
                if let Some(hit) = nested(word, depth + 1) {
                    return Some(hit);
                }
            }
        }
        None
    })
}

/// 막은 까닭과 고친 꼴. 에이전트도 사람도 읽는다.
pub fn reason(hit: &Offence, lang: crate::guidance::Lang) -> String {
    let Offence { tool, option, fixed } = hit;
    match lang {
        crate::guidance::Lang::Ko => format!(
            "macOS {tool}: 패턴 뒤에 온 `{option}` 도 옵션이 아니라 또 하나의 패턴으로 읽혀요. `-f` 와 겹치면 명령줄에 「{option}」 글자가 든 \
             프로세스를 모두 잡아, 옆 칸 에이전트와 사람 앱까지 꺼집니다. 옵션을 패턴 앞으로 옮기세요(`{fixed}`). 먼저 같은 인자로 \
             `pgrep -lf` 를 돌려 잡히는 목록을 보거나, 띄울 때 받아 둔 PID 로 `kill <PID>` 하는 편이 안전해요."
        ),
        crate::guidance::Lang::En => format!(
            "macOS {tool} reads `{option}` after the pattern as one more pattern, not as an option. With `-f` it matches every process whose command \
             line contains \"{option}\", including agents in other panes and the user's apps. Put options before the pattern (`{fixed}`). It is \
             safer to list the matches first with `pgrep -lf` and the same arguments, or to `kill <PID>` with a PID you saved at launch."
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_that_ended_eight_panes() {
        let hit = offending(
            "pkill -f \"idle-shoot.sh\" -n 2>/dev/null; pgrep -fl idle-shoot || true; cd /tmp && \
             NEED=30 nohup /tmp/x/idle-shoot.sh > /tmp/x/idle-shoot.log 2>&1 & echo restarted $!",
        )
        .unwrap();
        assert_eq!((hit.tool.as_str(), hit.option.as_str(), hit.fixed.as_str()), ("pkill", "-n", "pkill -f -n idle-shoot.sh"));
        for lang in [crate::guidance::Lang::Ko, crate::guidance::Lang::En] {
            assert!(reason(&hit, lang).contains("pkill -f -n idle-shoot.sh"));
        }
    }

    #[test]
    fn options_before_the_pattern_pass() {
        for text in [
            "pkill -n -f idle-shoot.sh",
            "pkill -9 -f 'library/serve.mjs'",
            "pgrep -lf idle-shoot || true",
            "pkill -P 123 -f worker",
            "pkill -f -- -n",
            "pkill -f x 2>/dev/null",
            "pkill -f x >/dev/null 2>&1",
            "pkill -f 'x",
        ] {
            assert_eq!(offending(text), None, "{text}");
        }
    }

    #[test]
    fn options_after_the_pattern_are_caught_wherever_the_command_hides() {
        for (text, option) in [
            ("pkill -f serve.mjs -9", "-9"),
            ("/usr/bin/pkill -f 'library/serve.mjs' -n", "-n"),
            ("sudo pkill -f node -x", "-x"),
            ("kill $(pgrep -f worker -n)", "-n"),
            ("kill `pgrep -f worker -n`", "-n"),
            ("bash -lc 'pkill -f x -n'", "-n"),
            ("ssh mini 'cd /tmp && pkill -f x -n'", "-n"),
            ("ssh mini pkill -f x -n", "-n"),
            ("eval \"pkill -f x -n\"", "-n"),
            ("echo hi\npkill -f x -n", "-n"),
        ] {
            assert_eq!(offending(text).map(|hit| hit.option).as_deref(), Some(option), "{text}");
        }
    }

    #[test]
    fn text_that_only_mentions_it_passes() {
        for text in [
            "echo 'pkill -f x -n'",
            "git commit -m 'guard pkill -f x -n'",
            "grep -rn 'pkill -f' . -n",
            "cat > note.md <<'EOF'\npkill -f x -n\nEOF\necho done",
            "true # pkill -f x -n",
            "pkill -f x\necho -n hi",
        ] {
            assert_eq!(offending(text), None, "{text}");
        }
    }
}
