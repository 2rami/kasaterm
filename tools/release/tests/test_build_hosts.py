import hashlib
from pathlib import Path
import shutil
import tempfile
import unittest

from tools.release import build_hosts as bh
from tools.release.common import Pending, Refused
from tools.release.proc import Result
from tools.release.tests.test_verify_hosts import MACBOOK, MINI, lines, script_of

COMMIT = "c" * 40
BUMP = "b" * 40
PLAN = {"plan_id": "0123456789abcdef", "commit": COMMIT}
BINARY = {name: f"{name} binary".encode() for name in bh.BINS}


class FakeHosts:
    """controller 와 원격 맥. 원격 굽기의 상태는 status 로, 받아 올 바이너리는 served 로 정한다."""

    def __init__(self):
        self.local, self.remote, self.reachable = dict(MINI), dict(MACBOOK), True
        self.status, self.served = None, dict(BINARY)
        self.launched, self.uploaded, self.prepared = [], [], []

    def run(self, argv, cwd=None, timeout=60, env=None, kind="read"):
        if argv[:2] == ["sh", "-c"]:
            return Result(0, lines(self.local))
        if argv[0].endswith("rustc"):
            return Result(0, "rustc 1.98.1 (48a229cea 2026-09-01)\n")
        if not self.reachable and argv[0] in ("ssh", "scp"):
            return Result(255, "", "ssh: connect to host localhost port 2222: Connection refused")
        if argv[0] == "scp":
            source, target = argv[-2], argv[-1]
            if ":" in target:
                self.uploaded.append([Path(a).name for a in argv[len(bh.SCP):-1]])
                return Result(0)
            Path(target).write_bytes(self.served[source.rsplit("/", 1)[1]])
            return Result(0)
        script = script_of(argv)
        if script == bh.vh.PROBE:
            return Result(0, lines(self.remote))
        if script == bh.PREPARE:
            self.prepared.append(argv[-1].split("sh -s -- ")[1].split())
            return Result(0, "state=prepared\n")
        if script == bh.LAUNCH:
            self.launched.append(argv[-1].split("sh -s -- ")[1].split())
            self.status = {"plan": PLAN["plan_id"], "bump": BUMP, "state": "running"}
            return Result(0, "state=started\n")
        if script == bh.STATUS:
            return Result(0, lines(self.status or {"state": "missing"}))
        return Result(127, "", f"없는 명령: {argv}")

    def finish(self, **extra):
        sums = {f"sum.{n}": hashlib.sha256(b).hexdigest() for n, b in BINARY.items()}
        self.status = {"plan": PLAN["plan_id"], "bump": BUMP, "head": BUMP, "exit": "0", **sums, **extra}


class PlaceTests(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix="build-hosts-"))
        self.wt = self.tmp / "wt"
        self.wt.mkdir()
        (self.wt / "Cargo.lock").write_text("# lock\n")
        self.hosts = FakeHosts()
        self.bundles = []
        self.now = 1_000_000

    def tearDown(self):
        shutil.rmtree(self.tmp)

    def git(self, *args, cwd):
        self.bundles.append(args)
        Path(args[2]).write_bytes(b"bundle")
        return Result(0)

    def place(self):
        return bh.place(self.hosts, self.tmp / "work", self.wt, PLAN, BUMP, self.git, "/x/.cargo/bin/cargo",
                        hosts=("macbook",), clock=lambda: self.now)

    def test_the_macbook_builds_the_version_commit_and_its_binaries_come_back_checked(self):
        with self.assertRaisesRegex(Pending, "macbook 에서 굽기 시작\\(일꾼 5\\)"):
            self.place()
        self.assertEqual(self.bundles[0][3:], ("HEAD", f"^{COMMIT}"))
        self.assertEqual(self.hosts.prepared, [[PLAN["plan_id"], BUMP]])
        self.assertEqual(self.hosts.uploaded, [list(bh.UPLOADS)])
        launched = self.hosts.launched[0]
        self.assertEqual(launched[:5], [PLAN["plan_id"], COMMIT, BUMP, "5", "1.98.1"])
        self.assertEqual(launched[5:], [a for p in bh.PACKAGES for a in ("-p", p)])
        self.now += 6 * 60000
        with self.assertRaisesRegex(Pending, "굽는 중\\(일꾼 5\\) · 6분째"):
            self.place()
        self.hosts.finish()
        got = self.place()
        bindir = Path(got["bindir"])
        self.assertEqual({n: (bindir / n).read_bytes() for n in bh.BINS}, BINARY)
        self.assertEqual((got["evidence"]["host"], got["evidence"]["minutes"]), ("macbook", 6))
        self.hosts.status = None
        self.assertEqual(self.place()["bindir"], str(bindir), "받아 둔 바이너리는 다시 받지 않는다")

    def test_a_binary_that_does_not_match_the_remote_sum_is_refused(self):
        with self.assertRaises(Pending):
            self.place()
        self.hosts.finish()
        self.hosts.served["kasa-acp"] = b"tampered"
        with self.assertRaisesRegex(Refused, "kasa-acp 의 해시"):
            self.place()

    def test_setup_or_build_failure_and_silence_hand_the_build_back_to_the_controller(self):
        cases = [({"plan": PLAN["plan_id"], "bump": BUMP, "exit": "setup", "why": "clone 실패"}, "준비 실패 — clone 실패"),
                 ({"plan": PLAN["plan_id"], "bump": BUMP, "head": BUMP, "exit": "101", "log": "error[E0432]"}, "굽기 실패")]
        for status, why in cases:
            with self.subTest(why=why):
                shutil.rmtree(self.tmp / "work", ignore_errors=True)
                with self.assertRaises(Pending):
                    self.place()
                self.hosts.status = status
                self.assertIsNone(self.place())
                self.assertIn(why, bh.fallback_reason(self.tmp / "work"))
                self.assertIsNone(self.place(), "한 번 넘긴 계획은 controller 에서 끝낸다")
        shutil.rmtree(self.tmp / "work")
        with self.assertRaises(Pending):
            self.place()
        self.hosts.reachable = False
        with self.assertRaisesRegex(Pending, "확인하지 못했다"):
            self.place()
        self.now += bh.vh.UNREACHABLE_GRACE_MS + 1
        self.assertIsNone(self.place())
        self.assertIn("닿지 않았다", bh.fallback_reason(self.tmp / "work"))

    def test_a_loaded_macbook_still_builds_but_battery_or_silence_keeps_the_controller(self):
        busy = {**MACBOOK, "load": "10.7"}
        self.assertEqual(bh.vh.capacity(busy, personal=True)[0], bh.vh.PERSONAL_MIN_JOBS)
        self.hosts.remote = busy
        choice = bh.vh.choose(self.hosts, ("macbook",))
        self.assertEqual((choice["host"], choice["jobs"]), ("macbook", bh.vh.PERSONAL_MIN_JOBS))
        self.hosts.remote = {**busy, "free_pct": "5"}
        self.assertEqual(bh.vh.choose(self.hosts, ("macbook",))["host"], None, "메모리가 없으면 controller")
        self.hosts.remote = {**busy, "power": "Now drawing from 'Battery Power'"}
        self.assertIsNone(self.place())
        self.assertEqual(self.hosts.launched, [])
        self.assertIn("원격이 없다", bh.fallback_reason(self.tmp / "work"))
        self.hosts.remote = dict(MACBOOK)
        self.hosts.local = {**MINI, "ncpu": "16", "load": "0", "mem": str(64 * 2**30), "free_pct": "100"}
        self.assertEqual(bh.vh.choose(self.hosts, ("macbook",))["host"], "macbook", "controller 가 더 낼 수 있어도 원격")

    def test_a_new_version_commit_starts_over(self):
        with self.assertRaises(Pending):
            self.place()
        self.hosts.status = {"plan": PLAN["plan_id"], "bump": "d" * 40, "state": "running"}
        with self.assertRaisesRegex(Pending, "굽기 시작"):
            self.place()
        self.assertEqual(len(self.hosts.launched), 2)

    def test_a_setup_failure_without_a_log_reads_as_reached(self):
        from tools.release import verify_hosts as vh
        import subprocess

        for status, root in ((bh.STATUS, bh.ROOT), (vh.STATUS, ".local/share/kasaterm-verify")):
            home = Path(tempfile.mkdtemp())
            self.addCleanup(shutil.rmtree, home)
            run = home / root / "run"
            run.mkdir(parents=True)
            for name, text in (("plan", PLAN["plan_id"]), ("bump", BUMP), ("commit", COMMIT), ("exit", "setup"), ("why", "checkout 실패")):
                (run / name).write_text(text + "\n")
            got = subprocess.run(["sh", "-c", status], env={"HOME": str(home), "PATH": "/usr/bin:/bin"}, capture_output=True, text=True)
            self.assertEqual(got.returncode, 0, got.stderr)
            self.assertIn("exit=setup", got.stdout)

    def test_the_remote_scripts_build_exactly_what_build_app_bundles(self):
        script = (Path(__file__).resolve().parents[3] / "scripts/build-app.sh").read_text()
        packages = " ".join(f"-p {p}" for p in bh.PACKAGES)
        self.assertIn(f"cargo build --locked --release {packages} --bins", script)
        for name in bh.BINS:
            self.assertIn(f'cp "$BINDIR/{name}"', script)
        self.assertIn('git fetch -q "$run/bump.bundle" HEAD', bh.LAUNCH)
        self.assertIn('[ -z "$(git status --porcelain)" ]', bh.LAUNCH)


if __name__ == "__main__":
    unittest.main()
