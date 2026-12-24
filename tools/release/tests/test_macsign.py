"""로그인 열쇠고리로 서명하는 맥 — 팀이 여럿이어도 정책의 팀을 고르고, 공증 프로필을 저장된 자리에서 찾는다."""

from types import SimpleNamespace
import unittest

from tools.release import macsign

OURS, OTHER = "A" * 40, "B" * 40
LISTED = f'''  1) {OURS} "Developer ID Application: Our Name (AAAAAAAAAA)"
  2) {OTHER} "Developer ID Application: Other Corp (BBBBBBBBBB)"
     2 valid identities found'''
TOOLS = {name: {"path": "/usr/bin/" + name} for name in ("security", "xcrun", "ditto", "xattr")}


class LocalSigning(unittest.TestCase):
    def signing(self, **env):
        runner = SimpleNamespace(run=lambda *_args, **_kw: SimpleNamespace(out=LISTED, ok=True))
        return macsign.local_signing(runner, TOOLS, {"KASATERM_SIGN_KEYCHAIN": "/k", **env}, exists=lambda _path: True)

    def test_policy_team_picks_one_of_several_identities(self):
        found = self.signing(KASATERM_SIGN_TEAM="AAAAAAAAAA")
        self.assertEqual(found["identity"]["sha1"], OURS)
        self.assertEqual(found["problems"], [])

    def test_several_identities_without_a_team_still_stop(self):
        found = self.signing()
        self.assertIsNone(found["identity"])
        self.assertIn("여럿", found["problems"][0])

    def test_a_missing_team_never_falls_back_to_another(self):
        found = self.signing(KASATERM_SIGN_TEAM="CCCCCCCCCC")
        self.assertIsNone(found["identity"])
        self.assertTrue(found["problems"])


class Notarize(unittest.TestCase):
    def test_only_a_dedicated_keychain_is_named(self):
        local = {"notary_profile": "P", "keychain": "/dedicated.keychain-db"}
        self.assertIn("/dedicated.keychain-db", macsign.notarize_command("xcrun", "a.dmg", local))
        login = macsign.notarize_command("xcrun", "a.dmg", {**local, "keychain": macsign.LOGIN_KEYCHAIN})
        self.assertNotIn("--keychain", login)
        self.assertIn("--wait", login)


if __name__ == "__main__":
    unittest.main()
