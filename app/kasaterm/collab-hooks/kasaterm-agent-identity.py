#!/usr/bin/env python3
"""Ask this pane's app for one name/persona snapshot before the harness execs.

Stdout is only an immutable launch directory; shell consumers never eval text.
Failure stops bootstrap instead of quietly launching the previous student's voice.
"""
import errno
from http.client import IncompleteRead
import json
import os
from pathlib import Path
import re
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid

RESTART_PATIENCE = 20.0
# A peer lookup can take 1.5s before the GUI's 4s deadline starts.
REQUEST_TIMEOUT = 7.0
RETRYABLE_STATUS = {502, 503, 504}
RETRYABLE_ERRNO = {errno.EAGAIN, errno.EMFILE, errno.ENFILE, errno.ETIMEDOUT}
LOCAL_APP = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def fresh_conversation(harness, args):
    flags = {"claude": ("--resume", "-r", "--continue", "-c"),
             "codex": ("resume", "fork"), "agy": ("--conversation",)}[harness]
    return not any(arg in flags for arg in args)


def session_id(harness, args, anchor):
    if harness == "agy":
        for i, arg in enumerate(args[:-1]):
            if arg == "--conversation":
                return args[i + 1]
        return ""
    if harness == "claude":
        for i, arg in enumerate(args[:-1]):
            if arg in ("--resume", "-r", "--session-id"):
                value = args[i + 1]
                if not value.startswith("-"):
                    return Path(value).stem if value.endswith(".jsonl") else value
        return anchor
    # Codex's positional resume/fork UUID, including exec resume. Do not mistake
    # a model/config value or an arbitrary prompt for the selected conversation.
    for i, arg in enumerate(args[:-1]):
        if arg in ("resume", "fork"):
            for value in args[i + 1:]:
                if re.fullmatch(r"[0-9a-fA-F]{8}(?:-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}", value):
                    return value
            return ""
    return ""


def app_port():
    socket = os.environ.get("KASATERM_SOCKET_PATH", "")
    port = ""
    if socket:
        portfile = Path((socket[:-5] if socket.endswith(".sock") else socket) + ".mcp_port")
        try:
            port = portfile.read_text().strip()
        except FileNotFoundError:
            pass
    port = port or os.environ.get("KASASPACE_MCP_PORT", "").strip()
    if not port:
        raise ConnectionError("pane app port unavailable")
    if not port.isascii() or not port.isdigit() or not 0 < int(port) <= 65535:
        raise ValueError("invalid pane app port")
    return int(port)


def ask_app(query, patience=RESTART_PATIENCE):
    # Read the port on each attempt because the old server may have closed
    # before the new process publishes its listener.
    deadline = time.monotonic() + patience
    delay = 0.25
    while True:
        try:
            request = urllib.request.Request(
                f"http://127.0.0.1:{app_port()}/agent-identity?{query}", data=b"", method="POST"
            )
            remaining = max(0.001, deadline - time.monotonic())
            with LOCAL_APP.open(request, timeout=min(REQUEST_TIMEOUT, remaining)) as response:
                return json.load(response)
        except urllib.error.HTTPError as error:
            with error:
                try:
                    body = json.load(error)
                except (ValueError, OSError, IncompleteRead):
                    body = {}
            reason = body.get("error") if isinstance(body, dict) else None
            failure = ValueError(f"앱이 거절함: {reason}" if reason else str(error))
            if error.code not in RETRYABLE_STATUS:
                raise failure from None
        except (OSError, IncompleteRead) as error:
            failure = getattr(error, "reason", error)
            if not isinstance(failure, (ConnectionError, TimeoutError, IncompleteRead)) and (
                not isinstance(failure, OSError) or failure.errno not in RETRYABLE_ERRNO
            ):
                raise
        if time.monotonic() + delay >= deadline:
            raise failure from None
        time.sleep(delay)
        delay = min(delay * 2, 2.0)


def main():
    harness, shim, anchor, *args = sys.argv[1:]
    pane = os.environ.get("KASATERM_PANE_ID", "")
    if not pane:
        raise ValueError("missing pane identity")
    shim = Path(shim)
    override = shim / f"repersona-{pane}.character"
    requested = override.read_text().strip() if override.is_file() else ""
    fresh = fresh_conversation(harness, args)
    sid = session_id(harness, args, str(uuid.uuid4()) if fresh else anchor)
    # resumed: 이 기기가 그 대화의 학생을 모르면 앱이 다른 기기에 묻는다 — 새 대화는 물을 것이 없다.
    query = urllib.parse.urlencode({"surface": pane, "sid": sid, "character": requested,
                                   "resumed": "" if fresh else "1",
                                   "launch_id": str(uuid.uuid4()),
                                   "pid": os.environ.get("KASATERM_LAUNCH_PID", str(os.getppid()))})
    identity = ask_app(query)
    if not all(isinstance(identity.get(key), str) for key in ("character", "persona", "slug")) or not identity["character"]:
        raise ValueError("incomplete launch identity")
    # 다시 켠 앱에 붙은 셸은 옛 번호를 쥐고 있을 수 있다 — 앱이 알려 준 지금 칸으로 뜬다.
    seat = identity.get("pane") or pane
    destination = Path(tempfile.mkdtemp(prefix="agent-identity-", dir=shim))
    (destination / "pane").write_text(seat, encoding="utf-8")
    for key in ("character", "persona", "slug", "model", "backend"):
        (destination / key).write_text(identity.get(key, ""), encoding="utf-8")
    # Only fresh Claude runs get an injected UUID. A picker/continue must keep
    # its own session selection and must never inherit a pane-creation UUID.
    injected_sid = sid if harness == "claude" and fresh and "--session-id" not in args else ""
    (destination / "session_id").write_text(injected_sid, encoding="utf-8")
    # The viewer follows this exact run, never a newly edited character preset.
    (destination / "append.md").write_text(
        f"# {identity['character']}의 추가 지침\n\n"
        "실행 당시 카사텀이 전달한 추가 지침 사본이에요. 전체 시스템 지침은 아니에요.\n"
        "수정해도 실행 중인 대화에는 반영되지 않아요.\n\n"
        + (identity["persona"] or "이 실행은 캐릭터 추가 지침을 사용하지 않아요."),
        encoding="utf-8",
    )
    safe_pane = "".join(c if c.isascii() and c.isalnum() else "_" for c in seat)
    marker = shim / ("instruction-" + safe_pane + ".json")
    temporary = destination / "instruction.json"
    temporary.write_text(json.dumps({"launch_token": identity.get("launch_token", ""),
                                     "path": str(destination / "append.md")}), encoding="utf-8")
    temporary.replace(marker)
    if requested:
        for ext in ("character", "persona", "model", "backend", "slug"):
            (shim / f"repersona-{pane}.{ext}").unlink(missing_ok=True)
    print(destination)


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        print(f"kasaterm: 캐릭터 지침을 맞추지 못해 실행을 멈췄어요 ({error}).", file=sys.stderr)
        sys.exit(1)
