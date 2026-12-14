from copy import deepcopy
from datetime import datetime, timezone
import unittest

from tools.release.promotion_candidate import evaluate


class PromotionTests(unittest.TestCase):
    def setUp(self):
        self.now = datetime(2026, 12, 11, tzinfo=timezone.utc)
        artifact = {"version": "0.2.316", "revision": "a" * 40,
                    "published_at": "2026-12-01T00:00:00Z", "sha256": "b" * 64}
        self.preview = {"darwin-arm64": artifact, "windows-amd64": {**artifact, "sha256": "c" * 64}}
        devices = [{"id": name, "last_used_at": "2026-12-08T12:00:00Z",
                    "launches": 1, "crashes": 0, "install_failures": 0} for name in ("test-1", "test-2")]
        self.evidence = {"platforms": {platform: {
            "revision": asset["revision"], "sha256": asset["sha256"], "devices": deepcopy(devices),
            "observed_from": "2026-12-01T00:00:00Z", "observed_through": "2026-12-09T00:00:00Z",
        } for platform, asset in self.preview.items()}}
        self.stable = {"darwin-arm64": {"version": "0.2.1"}, "windows-amd64": {"version": "0.2.0"}}

    def test_same_tag_with_two_observed_devices_on_each_platform(self):
        self.assertEqual(evaluate(self.preview, self.stable, self.evidence, self.now), [])

    def test_missing_observation_or_duplicate_devices_wait(self):
        evidence = self.evidence["platforms"]["windows-amd64"]
        evidence["devices"][1]["id"] = evidence["devices"][0]["id"]
        windows = evaluate(self.preview, self.stable, self.evidence, self.now)
        self.assertTrue(any("2대" in reason for reason in windows))
        self.assertTrue(evaluate(self.preview, self.stable, {}, self.now))

    def test_observed_crash_or_install_failure_blocks_candidate(self):
        for kind in ("crashes", "install_failures"):
            with self.subTest(kind=kind):
                evidence = deepcopy(self.evidence)
                evidence["platforms"]["windows-amd64"]["devices"][0][kind] = 1
                self.assertTrue(any("크래시" in reason for reason in evaluate(self.preview, self.stable, evidence, self.now)))

    def test_old_or_partial_release_never_replaces_stable(self):
        self.stable["windows-amd64"]["version"] = "0.2.317"
        self.assertTrue(evaluate(self.preview, self.stable, self.evidence, self.now))
        self.preview["windows-amd64"]["version"] = "0.2.315"
        self.assertTrue(any("같은 preview 태그" in reason for reason in evaluate(self.preview, {}, self.evidence, self.now)))

    def test_observation_does_not_transfer_between_artifacts(self):
        self.preview["windows-amd64"]["sha256"] = "d" * 64
        self.assertTrue(any("자산이 다르다" in reason for reason in evaluate(self.preview, {}, self.evidence, self.now)))
