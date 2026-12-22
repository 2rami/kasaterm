"""Regression tests for pre-exec identity delivery. No real harness or user files."""
import errno
import importlib.util
import io
import json
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import threading
import unittest
from unittest.mock import patch
from http.server import BaseHTTPRequestHandler, HTTPServer
from urllib.parse import parse_qs, urlparse

SCRIPT = Path(__file__).with_name("kasaterm-agent-identity.py")
spec = importlib.util.spec_from_file_location("identity", SCRIPT)
identity = importlib.util.module_from_spec(spec)
spec.loader.exec_module(identity)
SID = "01234567-1234-1234-1234-123456789abc"


class IdentityTests(unittest.TestCase):
    def test_resume_parser_uses_selected_session_not_spawn_anchor(self):
        self.assertEqual(identity.session_id("codex", ["-m", "model", "resume", SID], "old"), SID)
        self.assertEqual(identity.session_id("codex", ["exec", "resume", SID], "old"), SID)
        self.assertEqual(identity.session_id("codex", ["resume", "--last"], "old"), "")
        self.assertEqual(identity.session_id("codex", [], "old"), "")
        self.assertEqual(identity.session_id("claude", ["--resume", SID], "old"), SID)
        self.assertEqual(identity.session_id("claude", ["-r", SID], "old"), SID)
        self.assertEqual(identity.session_id("claude", [], "new-anchor"), "new-anchor")

    def test_both_harnesses_take_one_fresh_snapshot_and_respect_the_pane_port(self):
        queries = []
        class Handler(BaseHTTPRequestHandler):
            def do_POST(self):
                queries.append(parse_qs(urlparse(self.path).query))
                self.send_response(200)
                self.end_headers()
                self.wfile.write(json.dumps({"character": "코사메", "persona": "너는 코사메.", "slug": "kasa_kosame", "launch_token": str(len(queries))}).encode())
            def log_message(self, *args):
                pass
        server = HTTPServer(("127.0.0.1", 0), Handler)
        worker = threading.Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            with tempfile.TemporaryDirectory(prefix="kasaterm-identity-test-") as tmp:
                root = Path(tmp)
                (root / "socket.mcp_port").write_text(str(server.server_port))
                env = dict(os.environ, KASATERM_PANE_ID="%test", KASATERM_SOCKET_PATH=str(root / "socket.sock"),
                           KASASPACE_MCP_PORT="1", KASATERM_CHARACTER="니지", KASATERM_PERSONA="너는 니지.")
                for harness, args in [("codex", ["resume", SID]), ("claude", ["--resume", SID])]:
                    result = subprocess.run(["python3", str(SCRIPT), harness, str(root), "old", *args],
                                            env=env, capture_output=True, text=True, check=True)
                    target = Path(result.stdout.strip())
                    self.assertEqual(target.parent, root)
                    self.assertEqual((target / "character").read_text(encoding="utf-8"), "코사메")
                    self.assertEqual((target / "persona").read_text(encoding="utf-8"), "너는 코사메.")
                    self.assertIn("너는 코사메.", (target / "append.md").read_text(encoding="utf-8"))
                    self.assertIn("전체 시스템 지침은 아니에요", (target / "append.md").read_text(encoding="utf-8"))
                    marker = json.loads((root / "instruction-_test.json").read_text())
                    self.assertEqual(marker["path"], str(target / "append.md"))
                    self.assertEqual(marker["launch_token"], str(len(queries)))
                    self.assertEqual(queries[-1]["sid"], [SID])
                    self.assertEqual(queries[-1].get("resumed"), ["1"], "a resume lets the app ask other devices")
                self.assertEqual(len(queries), 2, "one request per launch, not separate name/persona reads")
                fresh_sids = []
                for _ in range(2):
                    result = subprocess.run(["python3", str(SCRIPT), "claude", str(root), "stale-pane-anchor"],
                                            env=env, capture_output=True, text=True, check=True)
                    target = Path(result.stdout.strip())
                    fresh_sids.append((target / "session_id").read_text())
                    self.assertEqual(queries[-1]["sid"], [fresh_sids[-1]])
                    self.assertNotIn("resumed", queries[-1], "a fresh conversation has nothing to look up")
                    self.assertNotEqual(fresh_sids[-1], "stale-pane-anchor")
                self.assertNotEqual(*fresh_sids, "two fresh runs in one pane need distinct conversation IDs")
        finally:
            server.shutdown()
            worker.join()
            server.server_close()

    def test_shell_with_an_outdated_number_launches_as_the_pane_the_app_names(self):
        class Handler(BaseHTTPRequestHandler):
            def do_POST(self):
                self.send_response(200)
                self.end_headers()
                self.wfile.write(json.dumps({"character": "코사메", "persona": "", "slug": "kasa_kosame", "pane": "%1"}).encode())
            def log_message(self, *args):
                pass
        server = HTTPServer(("127.0.0.1", 0), Handler)
        worker = threading.Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            with tempfile.TemporaryDirectory(prefix="kasaterm-identity-seat-") as tmp:
                root = Path(tmp)
                (root / "socket.mcp_port").write_text(str(server.server_port))
                env = dict(os.environ, KASATERM_PANE_ID="%29", KASATERM_SOCKET_PATH=str(root / "socket.sock"))
                result = subprocess.run(["python3", str(SCRIPT), "claude", str(root), "", "--resume", SID],
                                        env=env, capture_output=True, text=True, check=True)
                self.assertEqual((Path(result.stdout.strip()) / "pane").read_text(), "%1")
                self.assertTrue((root / "instruction-_1.json").is_file(), "the viewer looks under the live number")
                self.assertFalse((root / "instruction-_29.json").exists())
        finally:
            server.shutdown()
            worker.join()
            server.server_close()

    def test_unreachable_identity_does_not_launch_with_stale_persona(self):
        with tempfile.TemporaryDirectory(prefix="kasaterm-identity-fail-") as tmp:
            env = dict(os.environ, KASATERM_PANE_ID="%test", KASATERM_SOCKET_PATH=str(Path(tmp) / "missing.sock"),
                       KASASPACE_MCP_PORT="0", KASATERM_PERSONA="너는 니지.")
            result = subprocess.run(["python3", str(SCRIPT), "codex", tmp, "", "resume", SID],
                                    env=env, capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertEqual(result.stdout, "")
            self.assertIn("실행을 멈췄어요", result.stderr)

    def test_launch_during_app_restart_waits_for_the_new_app(self):
        class Handler(BaseHTTPRequestHandler):
            def do_POST(self):
                self.send_response(200)
                self.end_headers()
                self.wfile.write(json.dumps({"character": "코가라시", "persona": "", "slug": "kogarashi"}).encode())
            def log_message(self, *args):
                pass
        new_app = HTTPServer(("127.0.0.1", 0), Handler)
        worker = threading.Thread(target=new_app.serve_forever, daemon=True)
        worker.start()
        old_app = socket.socket()
        old_app.bind(("127.0.0.1", 0))
        old_app.listen(1)
        try:
            with tempfile.TemporaryDirectory(prefix="kasaterm-identity-restart-") as tmp:
                root = Path(tmp)
                portfile = root / "socket.mcp_port"
                portfile.write_text(str(old_app.getsockname()[1]))
                def quit_old_app():
                    # Closing without reading the request is what a quitting app does: the pane sees ECONNRESET.
                    conn, _ = old_app.accept()
                    conn.close()
                    old_app.close()
                    portfile.write_text(str(new_app.server_port))
                threading.Thread(target=quit_old_app, daemon=True).start()
                env = dict(os.environ, KASATERM_PANE_ID="%test", KASATERM_SOCKET_PATH=str(root / "socket.sock"))
                result = subprocess.run(["python3", "-X", "utf8", str(SCRIPT), "claude", str(root), "anchor"],
                                        env=env, capture_output=True, text=True, encoding="utf-8", timeout=30)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual((Path(result.stdout.strip()) / "character").read_text(encoding="utf-8"), "코가라시")
        finally:
            old_app.close()
            new_app.shutdown()
            worker.join()
            new_app.server_close()

    def test_busy_app_retries_the_same_launch_then_uses_its_identity(self):
        queries = []
        class Handler(BaseHTTPRequestHandler):
            def do_POST(self):
                queries.append(parse_qs(urlparse(self.path).query))
                busy = len(queries) == 1
                self.send_response(503 if busy else 200)
                self.end_headers()
                payload = {"error": "identity launch timed out"} if busy else {
                    "character": "fixture", "persona": "current instructions", "slug": "fixture",
                }
                self.wfile.write(json.dumps(payload).encode())
            def log_message(self, *args):
                pass
        with HTTPServer(("127.0.0.1", 0), Handler) as server:
            worker = threading.Thread(target=server.serve_forever, daemon=True)
            worker.start()
            try:
                with tempfile.TemporaryDirectory(prefix="kasaterm-identity-busy-") as tmp:
                    env = dict(os.environ, KASATERM_PANE_ID="%test", KASATERM_SOCKET_PATH="",
                               KASASPACE_MCP_PORT=str(server.server_port),
                               KASATERM_PERSONA="stale instructions",
                               HTTP_PROXY="http://127.0.0.1:1", NO_PROXY="", no_proxy="")
                    result = subprocess.run([sys.executable, str(SCRIPT), "codex", tmp, "", "resume", SID],
                                            env=env, capture_output=True, text=True, timeout=10, check=True)
                    self.assertEqual((Path(result.stdout.strip()) / "persona").read_text(), "current instructions")
                    self.assertEqual(len(queries), 2)
                    self.assertEqual(queries[0], queries[1])
                    self.assertTrue(queries[0]["launch_id"][0])
                    self.assertEqual(queries[0]["sid"], [SID])
            finally:
                server.shutdown()
                worker.join()

    def test_temporary_transport_errors_and_unpublished_port_are_retried(self):
        response = b'{"character":"fixture","persona":"","slug":"fixture"}'
        busy = identity.urllib.error.URLError(OSError(errno.EMFILE, "too many open files"))
        with (
            patch.object(identity, "app_port", side_effect=[ConnectionError("port pending"), 8765, 8765, 8765]),
            patch.object(identity.LOCAL_APP, "open", side_effect=[busy, TimeoutError(), io.BytesIO(response)]) as call,
            patch.object(identity.time, "sleep"),
        ):
            self.assertEqual(identity.ask_app("surface=fixture")["character"], "fixture")
            self.assertEqual(call.call_count, 3)

    def test_refused_identity_shows_the_app_reason(self):
        class Handler(BaseHTTPRequestHandler):
            def do_POST(self):
                self.send_response(400)
                self.end_headers()
                self.wfile.write(json.dumps({"error": "identity launch timed out"}).encode())
            def log_message(self, *args):
                pass
        server = HTTPServer(("127.0.0.1", 0), Handler)
        worker = threading.Thread(target=server.serve_forever, daemon=True)
        worker.start()
        try:
            with tempfile.TemporaryDirectory(prefix="kasaterm-identity-refused-") as tmp:
                root = Path(tmp)
                (root / "socket.mcp_port").write_text(str(server.server_port))
                env = dict(os.environ, KASATERM_PANE_ID="%test", KASATERM_SOCKET_PATH=str(root / "socket.sock"))
                result = subprocess.run(["python3", "-X", "utf8", str(SCRIPT), "claude", str(root), "anchor"],
                                        env=env, capture_output=True, text=True, encoding="utf-8")
                self.assertEqual(result.returncode, 1)
                self.assertEqual(result.stdout, "")
                self.assertIn("identity launch timed out", result.stderr, "the app's refusal reason must reach the pane")
        finally:
            server.shutdown()
            worker.join()
            server.server_close()


if __name__ == "__main__":
    unittest.main()
