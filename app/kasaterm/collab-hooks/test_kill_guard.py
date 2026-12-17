"""pkill·pgrep 「패턴 뒤 옵션」 가드 시험 — `python3 -m unittest test_kill_guard` (이 폴더에서)."""
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import unittest

SCRIPT = Path(__file__).with_name("kasaterm-kill-guard.py")
spec = importlib.util.spec_from_file_location("kill_guard", SCRIPT)
guard = importlib.util.module_from_spec(spec)
spec.loader.exec_module(guard)


class OffendingTests(unittest.TestCase):
    def hit(self, command):
        return guard.offending(command)

    def test_the_command_that_ended_eight_panes(self):
        cmd = ('pkill -f "idle-shoot.sh" -n 2>/dev/null; pgrep -fl idle-shoot || true; cd /tmp && '
               'NEED=30 nohup /tmp/x/idle-shoot.sh > /tmp/x/idle-shoot.log 2>&1 & echo restarted $!')
        tool, bad, fixed = self.hit(cmd)
        self.assertEqual((tool, bad), ("pkill", "-n"))
        self.assertEqual(fixed, "pkill -f -n idle-shoot.sh")

    def test_options_before_the_pattern_pass(self):
        for cmd in [
            "pkill -n -f idle-shoot.sh",
            "pkill -9 -f 'library/serve.mjs'",
            "pgrep -lf idle-shoot || true",
            "pkill -P 123 -f worker",
            "pkill -f -- -n",
            "pkill -f x 2>/dev/null",
            "pkill -f x >/dev/null 2>&1",
        ]:
            self.assertIsNone(self.hit(cmd), cmd)

    def test_signal_or_other_letters_after_the_pattern_are_caught(self):
        self.assertEqual(self.hit("pkill -f serve.mjs -9")[1], "-9")
        self.assertEqual(self.hit("/usr/bin/pkill -f 'library/serve.mjs' -n")[1], "-n")
        self.assertEqual(self.hit("sudo pkill -f node -x")[1], "-x")
        self.assertEqual(self.hit("kill $(pgrep -f worker -n)")[0], "pgrep")
        self.assertEqual(self.hit("kill `pgrep -f worker -n`")[0], "pgrep")

    def test_nested_shells_and_remote_macs(self):
        self.assertIsNotNone(self.hit("bash -lc 'pkill -f x -n'"))
        self.assertIsNotNone(self.hit("ssh mini 'cd /tmp && pkill -f x -n'"))
        self.assertIsNotNone(self.hit("ssh mini pkill -f x -n"))
        self.assertIsNotNone(self.hit("eval \"pkill -f x -n\""))

    def test_text_that_only_mentions_it_passes(self):
        for cmd in [
            "echo 'pkill -f x -n'",
            "git commit -m 'guard pkill -f x -n'",
            "grep -rn 'pkill -f' . -n",
            "cat > note.md <<'EOF'\npkill -f x -n\nEOF\necho done",
            "true # pkill -f x -n",
        ]:
            self.assertIsNone(self.hit(cmd), cmd)

    def test_next_line_is_a_new_command(self):
        self.assertIsNone(self.hit("pkill -f x\necho -n hi"))
        self.assertIsNotNone(self.hit("echo hi\npkill -f x -n"))


@unittest.skipUnless(sys.platform == "darwin", "BSD pkill 기기에서만 막는다")
class HookTests(unittest.TestCase):
    def run_hook(self, payload):
        out = subprocess.run([sys.executable, str(SCRIPT)], input=json.dumps(payload),
                             capture_output=True, text=True, timeout=10)
        self.assertEqual(out.returncode, 0, out.stderr)
        return out.stdout.strip()

    def test_denies_with_a_fix(self):
        out = self.run_hook({"tool_name": "Bash", "tool_input": {"command": "pkill -f idle-shoot.sh -n"}})
        decision = json.loads(out)["hookSpecificOutput"]
        self.assertEqual(decision["permissionDecision"], "deny")
        self.assertIn("pkill -f -n idle-shoot.sh", decision["permissionDecisionReason"])

    def test_passes_other_tools_and_bad_input(self):
        self.assertEqual(self.run_hook({"tool_name": "Edit", "tool_input": {"command": "pkill -f x -n"}}), "")
        self.assertEqual(self.run_hook({"tool_name": "Bash", "tool_input": {"command": "pkill -f 'x"}}), "")
        out = subprocess.run([sys.executable, str(SCRIPT)], input="not json", capture_output=True, text=True, timeout=10)
        self.assertEqual((out.returncode, out.stdout), (0, ""))


if __name__ == "__main__":
    unittest.main()
