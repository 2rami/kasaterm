import os
import shutil
import tempfile
import unittest
from pathlib import Path

from tools.release import target_sweep

NOW = 2_000_000_000


class TargetSweepTest(unittest.TestCase):
    def setUp(self):
        self.root = Path(tempfile.mkdtemp(prefix="target-sweep-")).resolve()
        os.chmod(self.root, 0o700)
        checkout = self.root / "checkout"
        (checkout / "crates/kasa-socket").mkdir(parents=True)
        (checkout / "Cargo.toml").write_text('[workspace]\nmembers = ["crates/*"]\n')
        (checkout / "crates/kasa-socket/Cargo.toml").write_text('[package]\nname = "kasa-socket"\n')
        self.release = self.root / "target" / "release"

    def tearDown(self):
        shutil.rmtree(self.root, ignore_errors=True)

    def unit(self, name, digest, age_h):
        stamp = NOW - age_h * 3600
        fp = self.release / ".fingerprint" / f"{name}-{digest}"
        fp.mkdir(parents=True)
        made = [fp / f"lib-{name}.json"]
        lib = name.replace("-", "_")
        (self.release / "deps").mkdir(exist_ok=True)
        made += [self.release / "deps" / f"lib{lib}-{digest}.rlib", self.release / "deps" / f"{lib}-{digest}.d"]
        out = self.release / "build" / f"{name}-{digest}" / "out"
        out.mkdir(parents=True)
        made.append(out / "gen.rs")
        for path in made:
            path.write_bytes(b"x" * 4096)
            os.utime(path, (stamp, stamp))
        return made

    def test_old_workspace_builds_go_and_everything_in_use_stays(self):
        old = self.unit("kasa-socket", "1" * 16, 50)
        fresh = self.unit("kasa-socket", "2" * 16, 2)
        third_party = self.unit("serde", "3" * 16, 24 * 30)
        result = target_sweep.sweep(self.root, days=1)
        self.assertEqual(result["units"], 1)
        for path in old:
            self.assertFalse(path.exists(), path)
        self.assertFalse((self.release / "build" / f"kasa-socket-{'1' * 16}").exists())
        for path in fresh + third_party:
            self.assertTrue(path.exists(), path)
        self.assertEqual(target_sweep.sweep(self.root, days=1), {})

    def test_a_quiet_week_does_not_empty_the_cache(self):
        kept = self.unit("kasa-socket", "4" * 16, 24 * 9)
        self.unit("serde", "5" * 16, 24 * 30)
        self.assertEqual(target_sweep.sweep(self.root, days=1), {})
        for path in kept:
            self.assertTrue(path.exists(), path)

    def test_without_a_workspace_manifest_nothing_is_removed(self):
        shutil.rmtree(self.root / "checkout")
        old = self.unit("kasa-socket", "6" * 16, 50)
        self.unit("kasa-socket", "7" * 16, 1)
        self.assertEqual(target_sweep.sweep(self.root, days=1), {})
        self.assertTrue(all(path.exists() for path in old))


if __name__ == "__main__":
    unittest.main()
