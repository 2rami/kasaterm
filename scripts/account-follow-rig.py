#!/usr/bin/env python3
"""Account follow rig: a running claude keeps sending its old token, the app proxy sends the chosen account's.

Launches an isolated debug app (docs/verify-app.md) with a fake upstream (KASATERM_PROXY_UPSTREAM) and a synthetic
workbench file (KASATERM_RIG_WORKBENCH_FILE), then drives a real `claude -p` through the pane proxy. Every token is
synthetic; the real keychain and credentials are never read. See docs/agent-chains.md "작업대를 따르는 칸".

usage: scripts/account-follow-rig.py <kasaterm-debug-binary> <claude-binary> [run-dir]
"""
import json
import os
import secrets
import signal
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

app_bin, claude = sys.argv[1], sys.argv[2]
run = sys.argv[3] if len(sys.argv) > 3 else tempfile.mkdtemp(prefix="kt-account-follow-")
os.makedirs(run, exist_ok=True)

seen = []
rules = {"429": set()}


class Upstream(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def _send(self, status, body, ctype="application/json", extra=()):
        self.send_response(status)
        self.send_header("content-type", ctype)
        self.send_header("content-length", str(len(body)))
        for key, value in extra:
            self.send_header(key, value)
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        seen.append({"m": "GET", "path": self.path, "tail": "", "store": None, "status": 404})
        self._send(404, b'{"type":"error","error":{"type":"not_found_error","message":"fake"}}')

    def do_POST(self):
        raw = self.rfile.read(int(self.headers.get("content-length", "0") or 0))
        body = json.loads(raw or b"{}")
        tail = (self.headers.get("authorization") or "")[-6:]
        path = self.path.split("?")[0]
        limited = path.endswith("/v1/messages") and tail in rules["429"]
        seen.append({"m": "POST", "path": path, "tail": tail, "store": self.headers.get("x-kasaterm-claude-store"),
                     "status": 429 if limited else 200})
        if limited:
            reset = str(int(time.time() + 3600))
            return self._send(429, b'{"type":"error","error":{"type":"rate_limit_error","message":"weekly limit"}}', extra=(
                ("anthropic-ratelimit-unified-status", "rejected"),
                ("anthropic-ratelimit-unified-representative-claim", "seven_day"),
                ("anthropic-ratelimit-unified-7d-utilization", "1.0"),
                ("anthropic-ratelimit-unified-7d-reset", reset),
                ("anthropic-ratelimit-unified-reset", reset)))
        if path.endswith("/count_tokens"):
            return self._send(200, b'{"input_tokens":10}')
        model = body.get("model", "claude-opus-5-5")
        if body.get("stream"):
            events = [
                ("message_start", {"type": "message_start", "message": {"id": "msg_rig", "type": "message", "role": "assistant",
                                   "model": model, "content": [], "stop_reason": None, "stop_sequence": None,
                                   "usage": {"input_tokens": 10, "output_tokens": 1}}}),
                ("content_block_start", {"type": "content_block_start", "index": 0, "content_block": {"type": "text", "text": ""}}),
                ("content_block_delta", {"type": "content_block_delta", "index": 0, "delta": {"type": "text_delta", "text": "ok"}}),
                ("content_block_stop", {"type": "content_block_stop", "index": 0}),
                ("message_delta", {"type": "message_delta", "delta": {"stop_reason": "end_turn", "stop_sequence": None},
                                   "usage": {"output_tokens": 1}}),
                ("message_stop", {"type": "message_stop"}),
            ]
            return self._send(200, "".join(f"event: {e}\ndata: {json.dumps(d)}\n\n" for e, d in events).encode(), "text/event-stream")
        return self._send(200, json.dumps({"id": "msg_rig", "type": "message", "role": "assistant", "model": model,
                                           "content": [{"type": "text", "text": "ok"}], "stop_reason": "end_turn",
                                           "stop_sequence": None, "usage": {"input_tokens": 10, "output_tokens": 1}}).encode())


def token(tail):
    return "sk-ant-oat01-" + secrets.token_urlsafe(60) + tail


def blob(tok):
    return {"claudeAiOauth": {"accessToken": tok, "refreshToken": None, "expiresAt": int((time.time() + 8 * 3600) * 1000),
                              "scopes": ["user:inference", "user:profile", "user:sessions:claude_code"], "subscriptionType": "max"}}


def write_json(path, value):
    tmp = path + ".tmp"
    with open(tmp, "w") as f:
        json.dump(value, f)
    os.chmod(tmp, 0o600)
    os.replace(tmp, path)


upstream = ThreadingHTTPServer(("127.0.0.1", 0), Upstream)
threading.Thread(target=upstream.serve_forever, daemon=True).start()

OLD, CHOSEN, NEXT = token("OLDOLD"), token("CHOSE1"), token("CHOSE2")
workbench = os.path.join(run, "workbench.json")
write_json(workbench, blob(CHOSEN))
settings = os.path.join(run, "settings.json")
write_json(settings, {"shim_inject": False})
env = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "ANTHROPIC", "KASATERM", "CMUX", "NO_COLOR"))}
env.update({
    "KASATERM_SESSION_FILE": os.path.join(run, "session.json"),
    "KASATERM_SETTINGS_FILE": settings,
    "KASATERM_WINDOW_FILE": os.path.join(run, "window.json"),
    "KASATERM_AUTORESTORE": "fresh",
    "KASATERM_STUDENTS_DIR": os.path.join(run, "students"),
    "KASATERM_KASANET_KEY": os.path.join(run, "kasanet.key"),
    "KASATERM_KASANET": "off",
    "KASATERM_MACHINES": "[]",
    "KASATERM_AUTOQUIT_MS": "120000",
    "KASATERM_WINDOW_SIZE": "900,600",
    "KASATERM_DEVICE_FILE": os.path.join(run, "device.json"),
    "KASATERM_COLLAB_ROOT": os.path.join(run, "collab"),
    "KASATERM_PET_DIR": os.path.join(run, "pet"),
    "KASATERM_SOCKET_PATH": os.path.join(run, "rig.sock"),
    "KASATERM_BIND": "127.0.0.1",
    "KASATERM_HTTP_PORT": "0",
    "KASATERM_PROXY_UPSTREAM": f"http://127.0.0.1:{upstream.server_address[1]}",
    "KASATERM_RIG_WORKBENCH_FILE": workbench,
})


def run_claude(port, store, tag):
    cfg, proj = os.path.join(run, f"cfg-{tag}"), os.path.join(run, f"proj-{tag}")
    os.makedirs(cfg, exist_ok=True)
    os.makedirs(proj, exist_ok=True)
    write_json(os.path.join(cfg, ".credentials.json"), blob(OLD))
    write_json(os.path.join(cfg, ".claude.json"), {"hasCompletedOnboarding": True, "projects": {proj: {"hasTrustDialogAccepted": True}}})
    cenv = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "ANTHROPIC", "KASATERM"))}
    cenv.update({
        # Its own config dir keeps the real login out of reach; the marker is what the pane shim would stamp.
        "CLAUDE_CONFIG_DIR": cfg,
        "ANTHROPIC_BASE_URL": f"http://127.0.0.1:{port}/p/rig1",
        "ANTHROPIC_CUSTOM_HEADERS": f"X-Kasaterm-Claude-Store: {store}",
        "HTTPS_PROXY": "http://127.0.0.1:9", "HTTP_PROXY": "http://127.0.0.1:9",
        "NO_PROXY": "127.0.0.1,localhost", "no_proxy": "127.0.0.1,localhost",
        "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1", "DISABLE_AUTOUPDATER": "1",
        "DISABLE_TELEMETRY": "1", "DISABLE_ERROR_REPORTING": "1",
    })
    before = len(seen)
    done = subprocess.run([claude, "-p", "hello", "--model", "claude-opus-5-5", "--max-turns", "1", "--tools", ""],
                          cwd=proj, env=cenv, capture_output=True, text=True, timeout=120)
    return done.returncode, [e for e in seen[before:] if e["path"].endswith("/v1/messages")]


def raw(port, store):
    headers = {"authorization": f"Bearer {OLD}", "content-type": "application/json", "anthropic-version": "2023-06-01"}
    if store:
        headers["x-kasaterm-claude-store"] = store
    body = json.dumps({"model": "m", "max_tokens": 8, "messages": [{"role": "user", "content": "hi"}]}).encode()
    request = urllib.request.Request(f"http://127.0.0.1:{port}/p/rig1/v1/messages", data=body, headers=headers, method="POST")
    with urllib.request.urlopen(request, timeout=20) as response:
        response.read()
    return seen[-1]


results = []
app = None
try:
    app = subprocess.Popen([app_bin], env=env, stdout=open(os.path.join(run, "app.log"), "w"), stderr=subprocess.STDOUT)
    port = None
    deadline = time.time() + 60
    while port is None and time.time() < deadline and app.poll() is None:
        try:
            port = open(os.path.join(run, "rig.mcp_port")).read().strip() or None
        except FileNotFoundError:
            time.sleep(0.2)
    assert port, "the rig app did not open its HTTP port"

    # The departed account is at its weekly limit, as on the mini on 2026-12-16.
    rules["429"] = {"OLDOLD"}
    code, sent = run_claude(port, "workbench", "follow")
    results.append(("workbench pane goes out on the chosen account past the departed account's limit",
                    code == 0 and bool(sent) and all(e["tail"] == "CHOSE1" and e["status"] == 200 for e in sent), sent))
    rules["429"] = set()
    code, sent = run_claude(port, "own", "pinned")
    results.append(("own-credentials pane keeps its token", code == 0 and bool(sent) and all(e["tail"] == "OLDOLD" for e in sent), sent))
    e = raw(port, None)
    results.append(("unmarked request with no claude pane is untouched", e["tail"] == "OLDOLD", e))
    write_json(workbench, blob(NEXT))
    time.sleep(11)
    e = raw(port, "workbench")
    results.append(("workbench changed outside the app: the next request follows", e["tail"] == "CHOSE2", e))
    results.append(("the marker never reaches the upstream", all(e["store"] is None for e in seen), None))
    results.append(("only rig tokens reached the upstream", all(e["tail"] in ("", "OLDOLD", "CHOSE1", "CHOSE2") for e in seen), None))
finally:
    if app is not None and app.poll() is None:
        app.send_signal(signal.SIGTERM)
        try:
            app.wait(timeout=20)
        except subprocess.TimeoutExpired:
            app.kill()
    upstream.shutdown()

ok = bool(results)
for name, passed, detail in results:
    ok &= bool(passed)
    print("PASS" if passed else "FAIL", name, "" if passed else detail)
print("run dir", run)
sys.exit(0 if ok else 1)
