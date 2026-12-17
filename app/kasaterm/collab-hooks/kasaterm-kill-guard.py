#!/usr/bin/env python3
"""PreToolUse(Bash) — macOS pkill·pgrep 의 「패턴 뒤 옵션」을 실행 전에 막는다.

BSD getopt 는 첫 패턴에서 옵션 읽기를 멈춘다. 그래서 `pkill -f idle-shoot.sh -n` 의 `-n` 은 「가장 새 것만」이
아니라 두 번째 패턴이 되고, `-f` 와 겹쳐 명령줄에 「-n」이 든 프로세스를 모두 끈다. 칸 claude 는
`--plugin-dir …/claude-mods/session-name` 같은 인자를 달고 있어 한 칸의 그 한 줄이 옆 칸 claude 를 전부 끈다
(2026-12-17 맥북 8칸 — 끈 칸 자신은 pkill 이 조상을 빼서 살았다. 2026-11-18 맥미니 8칸). `-9` 같은 신호·다른
한 글자 옵션도 같은 일이 난다. 리눅스(GNU)는 옵션 순서를 섞어 받아 막지 않는다.

판정이 안 서면 통과시킨다 — 가드 자신의 해석 실수로 멀쩡한 명령을 막는 것이 더 나쁘다.
"""
import json
import re
import shlex
import sys

TOOLS = {"pkill", "pgrep"}
# 값을 따로 받는 옵션(macOS 맨 페이지). 붙여 쓴 꼴(`-P123`)은 한 낱말이라 셀 필요가 없다.
TAKES_VALUE = set("FGPUdgtu")
REDIRECTS = {">", ">>", "<", "<<", "<<<", ">&", "<&", "&>", "&>>", ">|"}
# 명령 자리 앞에 붙어도 뒤 낱말이 실제 명령인 것들.
PREFIXES = {"sudo", "command", "exec", "nohup", "time", "env", "then", "do", "else", "elif", "if", "while", "until", "!", "{"}
SHELLS = {"sh", "bash", "zsh", "dash"}
PUNCT = ";&|()<>\n"
HEREDOC = re.compile(r"<<-?\s*(['\"]?)([A-Za-z_][A-Za-z0-9_]*)\1")
ASSIGN = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*=")


def strip_heredocs(text):
    """heredoc 본문은 셸 명령이 아니다 — 문서·스크립트에 적힌 예시를 막지 않게 걷는다."""
    out, end = [], None
    for line in text.split("\n"):
        if end is not None:
            if line.strip() == end:
                end = None
            continue
        out.append(line)
        m = HEREDOC.search(line)
        if m:
            end = m.group(2)
    return "\n".join(out)


def simple_commands(text):
    # 백틱 명령 치환도 따로 도는 명령이다.
    lex = shlex.shlex(strip_heredocs(text).replace("`", ";"), posix=True, punctuation_chars=PUNCT)
    lex.whitespace = " \t\r"
    lex.whitespace_split = True
    lex.commenters = ""
    words, skip_next, comment = [], False, False
    for tok in lex:
        if tok and all(c in PUNCT for c in tok):
            if tok in REDIRECTS:
                # `2>/dev/null` 의 2 는 패턴이 아니라 파일 번호다.
                if words and words[-1].isdigit():
                    words.pop()
                skip_next = True
                continue
            if words:
                yield words
            words, comment = [], comment and "\n" not in tok
            continue
        if comment:
            continue
        if skip_next:
            skip_next = False
            continue
        if tok.startswith("#"):
            comment = True
            continue
        words.append(tok)
    if words:
        yield words


def trailing_option(args):
    """패턴 뒤에 온 첫 옵션 낱말. `--` 뒤는 일부러 쓴 패턴이다."""
    seen_pattern, i = False, 0
    while i < len(args):
        a = args[i]
        if not seen_pattern:
            if a == "--":
                return None
            if a.startswith("-") and len(a) > 1:
                i += 2 if len(a) == 2 and a[1] in TAKES_VALUE else 1
                continue
            seen_pattern = True
        elif a.startswith("-") and len(a) > 1:
            return a
        i += 1
    return None


def reordered(tool, args):
    opts, pats, i = [], [], 0
    while i < len(args):
        a = args[i]
        if a.startswith("-") and len(a) > 1:
            opts.append(a)
            if len(a) == 2 and a[1] in TAKES_VALUE and i + 1 < len(args):
                opts.append(args[i + 1])
                i += 1
        else:
            pats.append(a)
        i += 1
    return " ".join([tool, *opts, *(shlex.quote(p) for p in pats)])


def offending(text, depth=0):
    """막을 호출이면 (도구, 걸린 옵션, 고친 꼴)."""
    if depth > 2:
        return None
    for words in simple_commands(text):
        i = 0
        while i < len(words) and (words[i] in PREFIXES or ASSIGN.match(words[i])):
            i += 1
        if i >= len(words):
            continue
        cmd, args = tool_name(words[i]), words[i + 1:]
        if cmd in TOOLS:
            bad = trailing_option(args)
            if bad:
                return cmd, bad, reordered(cmd, args)
        elif cmd in SHELLS:
            for j, a in enumerate(args[:-1]):
                if re.fullmatch(r"-[a-z]*c[a-z]*", a):
                    hit = offending(args[j + 1], depth + 1)
                    if hit:
                        return hit
                    break
        elif cmd in ("ssh", "eval"):
            # 원격 맥도 같은 BSD pkill 이다. 따옴표로 묶은 한 덩어리와 풀어 쓴 꼴을 다 본다.
            for k, a in enumerate(args):
                if tool_name(a) in TOOLS:
                    bad = trailing_option(args[k + 1:])
                    if bad:
                        return tool_name(a), bad, reordered(tool_name(a), args[k + 1:])
                    break
                if any(c in a for c in " \n;"):
                    hit = offending(a, depth + 1)
                    if hit:
                        return hit
    return None


def tool_name(word):
    return word.rsplit("/", 1)[-1]


def main():
    if not sys.platform.startswith(("darwin", "freebsd", "openbsd", "netbsd")):
        return
    try:
        payload = json.load(sys.stdin)
    except Exception:
        return
    if payload.get("tool_name") != "Bash":
        return
    command = (payload.get("tool_input") or {}).get("command")
    if not isinstance(command, str) or not ("pkill" in command or "pgrep" in command):
        return
    try:
        hit = offending(command)
    except Exception:
        return
    if not hit:
        return
    tool, bad, fixed = hit
    reason = (
        f"macOS {tool}: 패턴 뒤에 온 `{bad}` 도 옵션이 아니라 또 하나의 패턴으로 읽혀요. "
        f"`-f` 와 겹치면 명령줄에 「{bad}」 글자가 든 프로세스를 모두 잡아, 옆 칸 claude 와 사람 앱까지 꺼집니다. "
        f"옵션을 패턴 앞으로 옮기세요(`{fixed}`). 먼저 같은 인자로 `pgrep -lf` 를 돌려 잡히는 목록을 보거나, "
        "띄울 때 받아 둔 PID 로 `kill <PID>` 하는 편이 안전해요."
    )
    print(json.dumps({"hookSpecificOutput": {
        "hookEventName": "PreToolUse",
        "permissionDecision": "deny",
        "permissionDecisionReason": reason,
    }}, ensure_ascii=False))


if __name__ == "__main__":
    main()
