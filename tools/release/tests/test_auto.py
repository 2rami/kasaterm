import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

from tools.release import auto, fastpatch, policy
from tools.release.common import Pending, Refused, sha256_bytes, version_tuple
from tools.release.proc import Result, Runner

A, B, C = "a" * 40, "b" * 40, "c" * 40
CONTROLLER = "mini-controller"


def plan_for(config, commit=A):
    core = {"schema": fastpatch.SCHEMA, "commit": commit, "branch": "main", "remote": "origin",
            "version": "0.2.2", "tag": "v0.2.2", "channel": "preview", "platforms": ["macos"],
            "ios_build": None, "devices": [], "device_ids": [], "controller": CONTROLLER,
            "feed_base": "sha256:feed", "stages": list(fastpatch.STAGES)}
    return {**core, "plan_id": sha256_bytes(fastpatch.canonical(core))[7:23], "errors": [], "live_blocks": [],
            "base": {"tag": "v0.2.1"}, "feed": {"source": policy.PREVIEW_FEED, "windows": None},
            "mac_artifact": {"mode": "local", "identity": {"team": policy.TEAM}, "keychain": config["keychain"],
                             "notary_profile": config["notary_profile"], "problems": []}}


def rehash(plan):
    plan["plan_id"] = sha256_bytes(fastpatch.canonical(fastpatch.core_of(plan)))[7:23]
    return plan


class FakeBackend:
    slug = policy.REPOSITORY

    def __init__(self, engine, mode="live"):
        self.engine, self.runner = engine, Runner(mode)

    def git(self, *args):
        assert args == ("remote", "get-url", "origin")
        return Result(0, self.engine.remote_url)

    def feed_base(self, _plan):
        return self.engine.feed

    def resume_facts(self, plan):
        facts = {"main": self.engine.head, "tag_parent": self.engine.tags.get(plan["tag"])}
        if plan["tag"] in self.engine.tag_commits:
            facts["tag"] = self.engine.tag_commits[plan["tag"]]
        return facts

    def contains(self, older, newer):
        return self.engine.contains(older, newer)

    def release_versions(self):
        return {version_tuple(tag) for tag in self.engine.tags}

    def tag(self, plan, _state):
        if self.engine.tag_error:
            self.engine.tag_error, error = None, self.engine.tag_error
            raise Refused(error)
        self.engine.calls.append("tag")
        self.engine.tags[plan["tag"]] = plan["commit"]
        if self.engine.disable_after_tag:
            policy.disable(self.engine.root)
        return {}

    def release(self, _plan, _state):
        self.engine.calls.append("release")
        if self.engine.waiting:
            raise Pending("CI is still building")
        return {}

    def feed(self, _plan, _state):
        self.engine.calls.append("feed")
        return {}

    def devices(self, _plan, _state):
        return {}


class FakeEngine:
    def __init__(self, root):
        self.root = Path(root)
        self.plans = self.root / "plans"
        self.head, self.ready = A, [A]
        self.history = [A, B, C]
        self.feed = "sha256:feed"
        self.remote_url = policy.REMOTE_URL
        self.tags, self.calls = {}, []
        self.tag_commits = {}
        self.waiting = False
        self.disable_after_tag = False
        self.tag_error = None
        self.orphan = None
        self.local_ready = True
        self.verifying = False
        self.created = 0
        self.signature_ok = True
        self.revalidated = 0

    def controller(self):
        return CONTROLLER

    def queue(self, _policy):
        return self.head, self.ready

    def contains(self, older, newer):
        return older in self.history and newer in self.history and self.history.index(older) <= self.history.index(newer)

    def lineage(self, base, head):
        if head not in self.history or base and not self.contains(base, head):
            return []
        return self.history[self.history.index(base) + 1 if base else 0:self.history.index(head) + 1][::-1]

    def orphaned_publication(self, _requested, _planned):
        return self.orphan

    def make_plan(self, config, commit):
        self.created += 1
        plan = plan_for(config, commit)
        plan["version"] = f"0.2.{1 + self.created}"
        plan["tag"] = "v" + plan["version"]
        plan["feed_base"] = self.feed
        rehash(plan)
        fastpatch.save_plan(plan, self.plans)
        return plan

    def load_plan(self, plan_id):
        return fastpatch.load(plan_id, self.plans)

    def facts(self, plan, _config):
        return FakeBackend(self).resume_facts(plan)

    def backend(self, _plan, mode, _config):
        return FakeBackend(self, mode)

    def run_local(self, plan, _config):
        _, state = self.load_plan(plan["plan_id"])
        if self.verifying:
            state["stages"]["verify"] = {"status": "waiting", "detail": "macbook 에서 검사 중(일꾼 5) · 3분째"}
            fastpatch.save_state(plan["plan_id"], state, self.plans)
            return state
        for stage in ("verify", "build"):
            state["stages"][stage] = {"status": "done" if self.local_ready else "failed"}
        fastpatch.save_state(plan["plan_id"], state, self.plans)
        return state

    def run_live(self, plan, _config, authorizer):
        return fastpatch.run(plan["plan_id"], FakeBackend(self), self.plans, publisher_authorizer=authorizer)

    def save_state(self, plan, state):
        fastpatch.save_state(plan["plan_id"], state, self.plans)

    def revalidate_started(self, _plan, _state, _config):
        self.revalidated += 1
        if not self.signature_ok:
            raise Refused("original signed artifact changed")
        return {"dmg_sha256": "sha256:fixture", "notarized": True}

    def observe(self, _plan, _config):
        return {"tag": next(iter(self.tags), None)}


class PolicyFixture(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name) / "publisher"
        self.config = policy.enable(self.root, CONTROLLER, "0.2", controller_identity=lambda: CONTROLLER)
        self.engine = FakeEngine(self.root)

    def tearDown(self):
        self.temp.cleanup()

    def auth(self, plan=None):
        plan = plan or plan_for(self.config)
        return policy.Authorizer(self.root, self.config["policy_hash"], A, plan["commit"], lambda: CONTROLLER)

    def test_policy_has_private_owner_files_and_no_secret_fields(self):
        self.assertEqual((self.root / "policy.json").stat().st_mode & 0o777, 0o600)
        self.assertEqual(self.root.stat().st_mode & 0o777, 0o700)
        self.assertEqual(set(self.config), policy.FIELDS)
        self.assertEqual(policy.load(self.root), self.config)

    def test_serialized_plans_share_private_compile_cache_not_plan_artifacts(self):
        engine = auto.Engine(self.root)
        one = {**plan_for(self.config), "tools": {}}
        two = {**plan_for(self.config, B), "tools": {}}
        dry = engine.backend(one, "dry", self.config)
        self.assertFalse((self.root / "target").exists())
        first = engine.backend(one, "local", self.config)
        second = engine.backend(two, "local", self.config)
        self.assertEqual(first.env()["CARGO_TARGET_DIR"], second.env()["CARGO_TARGET_DIR"])
        self.assertEqual(dry.env()["CARGO_TARGET_DIR"], first.env()["CARGO_TARGET_DIR"])
        self.assertNotEqual(first.workdir, second.workdir)
        self.assertEqual((self.root / "target").stat().st_mode & 0o777, 0o700)

    def test_publisher_refuses_a_symlink_compile_cache(self):
        elsewhere = Path(self.temp.name) / "elsewhere"
        elsewhere.mkdir()
        (self.root / "target").symlink_to(elsewhere, target_is_directory=True)
        with self.assertRaises(Refused):
            auto.Engine(self.root).backend({**plan_for(self.config), "tools": {}}, "local", self.config)

    def test_controller_identity_ignores_inherited_home_and_pane_environment(self):
        account = mock.Mock(pw_dir=str(self.root))
        machine = self.root / ".config/kasaterm/machine-id"
        machine.parent.mkdir(parents=True)
        machine.write_text(CONTROLLER)
        # identity() 는 Windows 에서도 enqueue 가 서도록 pwd 를 함수 안에서 들여온다 — 모듈 속성이 아니라 pwd 자체를 바꾼다.
        with mock.patch("pwd.getpwuid", return_value=account), mock.patch.dict(os.environ, {
                "HOME": "/not-the-account-home", "KASATERM_MACHINE_ID": "another-machine"}):
            self.assertEqual(policy.identity(), CONTROLLER)

    def test_permission_and_symlink_changes_are_refused(self):
        path = self.root / "policy.json"
        path.chmod(0o644)
        with self.assertRaises(Refused): policy.load(self.root)
        path.chmod(0o600)
        path.rename(self.root / "saved.json")
        path.symlink_to(self.root / "saved.json")
        with self.assertRaises(Refused): policy.load(self.root)

    def test_wrong_owner_is_refused(self):
        with mock.patch.object(policy.os, "getuid", return_value=os.getuid() + 1):
            with self.assertRaises(Refused): policy.load(self.root)

    def test_disabled_or_revised_policy_stops_existing_authorizer(self):
        authorizer = self.auth()
        plan = plan_for(self.config)
        policy.disable(self.root)
        with self.assertRaises(Refused): authorizer(plan, {}, FakeBackend(self.engine), "tag")
        policy.enable(self.root, CONTROLLER, "0.2", controller_identity=lambda: CONTROLLER)
        with self.assertRaisesRegex(Refused, "policy changed"):
            authorizer(plan, {}, FakeBackend(self.engine), "tag")

    def test_tampered_policy_hash_and_unknown_fields_are_refused(self):
        value = dict(self.config, team="DIFFERENT")
        policy.atomic_json(self.root / "policy.json", value)
        with self.assertRaises(Refused): policy.load(self.root)

    def test_resealed_wrong_types_and_in_repo_policy_are_refused(self):
        for key in ("controller", "minor", "keychain", "notary_profile", "created_at_ms"):
            with self.subTest(key=key), self.assertRaises(Refused):
                policy.validate(policy.seal({**self.config, key: []}))
        repo = self.root / "source"
        (repo / ".git").mkdir(parents=True)
        alias = self.root / "source-alias"
        alias.symlink_to(repo, target_is_directory=True)
        with self.assertRaisesRegex(Refused, "outside"):
            policy.enable(alias / "publisher", CONTROLLER, "0.2", controller_identity=lambda: CONTROLLER)
        value = policy.seal({**self.config, "private_key": "not-a-key"})
        policy.atomic_json(self.root / "policy.json", value)
        with self.assertRaises(Refused): policy.load(self.root)

    def test_policy_scope_rejects_stable_windows_new_minor_and_foreign_remote(self):
        for change in ({"channel": "stable"}, {"platforms": ["windows"]}, {"platforms": ["macos", "windows", "ios"]},
                       {"version": "0.3.0", "tag": "v0.3.0"}, {"device_ids": ["foreign"]},
                       {"feed": {"source": fastpatch.MAC_FEED, "windows": None}}):
            plan = rehash({**plan_for(self.config), **change})
            with self.subTest(change=change), self.assertRaises(Refused):
                self.auth(plan)(plan, {}, FakeBackend(self.engine), "tag")
        self.engine.remote_url = "https://example.invalid/another.git"
        with self.assertRaises(Refused): self.auth()(plan_for(self.config), {}, FakeBackend(self.engine), "tag")

    def test_a_plan_from_before_the_feed_address_changed_finishes_only_when_already_tagged(self):
        plan = rehash({**plan_for(self.config), "feed": {"source": policy.LEGACY_PREVIEW_FEED, "windows": None, "stable": policy.LEGACY_MAC_FEED}})
        with self.assertRaisesRegex(Refused, "feed address changed"):
            self.auth(plan)(plan, {}, FakeBackend(self.engine), "tag")
        self.engine.tags[plan["tag"]] = plan["commit"]
        self.assertEqual(self.auth(plan)(plan, {}, FakeBackend(self.engine), "tag")["stage"], "tag")
        mixed = rehash({**plan, "feed": {**plan["feed"], "stable": policy.MAC_FEED}})
        with self.assertRaisesRegex(Refused, "scope"):
            self.auth(mixed)(mixed, {}, FakeBackend(self.engine), "tag")

    def test_windows_rides_only_under_a_policy_sealed_with_windows(self):
        self.assertEqual(self.config["platforms"], ["macos", "windows"])
        both = rehash({**plan_for(self.config), "platforms": ["macos", "windows"]})
        self.assertEqual(self.auth(both)(both, {}, FakeBackend(self.engine), "tag")["stage"], "tag")
        # 이 버전 전에 봉인한 mac 전용 정책은 그대로 유효하다 — 코드가 허가 범위를 넓히지 않으니 그 정책으로는 Windows 를 못 싣는다.
        old = policy.seal({**self.config, "platforms": ["macos"], "revision": self.config["revision"] + 1})
        policy.atomic_json(self.root / "policy.json", old)
        self.assertEqual(policy.load(self.root)["platforms"], ["macos"])
        authorizer = policy.Authorizer(self.root, old["policy_hash"], A, both["commit"], lambda: CONTROLLER)
        with self.assertRaisesRegex(Refused, "scope"):
            authorizer(both, {}, FakeBackend(self.engine), "tag")
        self.assertEqual(authorizer(plan_for(old), {}, FakeBackend(self.engine), "tag")["stage"], "tag")
        for platforms in (["windows"], ["macos", "ios"]):
            policy.atomic_json(self.root / "policy.json", policy.seal({**self.config, "platforms": platforms}))
            with self.subTest(platforms=platforms), self.assertRaises(Refused):
                policy.load(self.root)

    def test_engine_plans_windows_only_when_the_policy_carries_it(self):
        engine = auto.Engine(self.root)
        for platforms, expected in ((["macos", "windows"], True), (["macos"], False)):
            with mock.patch.object(engine, "prepare"), mock.patch.object(auto, "git", return_value=""), \
                    mock.patch.object(fastpatch, "make_plan", return_value=plan_for(self.config)) as make, \
                    mock.patch.object(fastpatch, "save_plan"):
                engine.make_plan({**self.config, "platforms": platforms}, A)
            with self.subTest(platforms=platforms):
                self.assertIs(make.call_args.kwargs["preview_windows"], expected)
                self.assertIsNone(make.call_args.kwargs["feed_win"])

    def test_plan_hash_and_exact_sha_are_checked(self):
        plan = plan_for(self.config)
        authorizer = self.auth(plan)
        plan["commit"] = B
        with self.assertRaises(Refused): authorizer(plan, {}, FakeBackend(self.engine), "tag")
        rehash(plan)
        with self.assertRaises(Refused): authorizer(plan, {}, FakeBackend(self.engine), "tag")

    def test_authorization_records_policy_plan_sha_and_rechecks_remote(self):
        plan = plan_for(self.config)
        authorizer = self.auth(plan)
        first = authorizer(plan, {}, FakeBackend(self.engine), "tag")
        self.assertEqual(first["policy_hash"], self.config["policy_hash"])
        self.assertEqual(first["commit"], A)
        self.assertEqual(first["plan_id"], plan["plan_id"])
        self.engine.tags[plan["tag"]] = A
        self.engine.feed = "sha256:already-published"
        resumed = authorizer(plan, {"authorization": first}, FakeBackend(self.engine), "feed")
        self.assertEqual(resumed["stage"], "feed")
        first["commit"] = B
        with self.assertRaises(Refused): authorizer(plan, {"authorization": first}, FakeBackend(self.engine), "feed")

    def test_main_moving_past_the_plan_is_published_but_a_dropped_plan_or_newer_tag_is_refused(self):
        self.engine.head = B
        self.assertEqual(self.auth()(plan_for(self.config), {}, FakeBackend(self.engine), "tag")["commit"], A)
        self.engine.history = [B]
        with self.assertRaisesRegex(Refused, "no longer contains"):
            self.auth()(plan_for(self.config), {}, FakeBackend(self.engine), "tag")
        self.engine.history = [A, B]
        self.engine.tags["v0.2.3"] = B
        with self.assertRaisesRegex(Refused, "at or above"):
            self.auth()(plan_for(self.config), {}, FakeBackend(self.engine), "tag")

    def test_queue_reference_mismatch_is_refused(self):
        with self.assertRaises(Refused):
            auto.parse_refs(f"{A}\trefs/heads/main\n{B}\t{auto.READY_PREFIX}{A}\n")
        self.assertEqual(auto.parse_refs(f"{A}\trefs/heads/main\n{A}\t{auto.READY_PREFIX}{A}\n"), (A, [A]))

    def test_enqueue_is_idempotent_and_uses_only_the_ready_ref(self):
        calls = []
        def fake_git(_repo, *args, **_kwargs):
            calls.append(args)
            if args[:3] == ("remote", "get-url", "origin"): return policy.REMOTE_URL
            if args[0] == "ls-remote": return f"{A}\trefs/heads/main\n{A}\t{auto.READY_PREFIX}{A}"
            if args[0] == "rev-parse": return A
            return ""
        with mock.patch.object(auto, "git", side_effect=fake_git):
            self.assertEqual(auto.enqueue(self.root, A)["state"], "already_queued")
        self.assertFalse(any(call[0] == "push" for call in calls))

    def test_enqueue_pushes_only_exact_sha_ready_ref(self):
        calls = []
        def fake_git(_repo, *args, **_kwargs):
            calls.append(args)
            if args[:3] == ("remote", "get-url", "origin"): return policy.REMOTE_URL
            if args[0] == "ls-remote":
                suffix = f"\n{A}\t{auto.READY_PREFIX}{A}" if any(call[0] == "push" for call in calls) else ""
                return f"{A}\trefs/heads/main" + suffix
            if args[0] == "rev-parse": return A
            return ""
        with mock.patch.object(auto, "git", side_effect=fake_git):
            self.assertEqual(auto.enqueue(self.root, A)["state"], "queued")
        self.assertEqual([call for call in calls if call[0] == "push"], [("push", "origin", A + ":" + auto.READY_PREFIX + A)])

    def test_single_flock_blocks_another_tick(self):
        with auto.locked(self.root):
            with self.assertRaises(auto.Locked):
                with auto.locked(self.root): pass

    def test_completed_queue_is_not_published_twice(self):
        self.assertEqual(auto.tick(self.root, self.engine)["state"], "done")
        self.assertEqual(auto.tick(self.root, self.engine)["state"], "idle")
        self.assertEqual(self.engine.calls, ["tag", "release", "feed"])
        self.assertEqual(self.engine.created, 1)

    def test_waiting_ci_is_not_completion_and_resumes_same_plan(self):
        self.engine.waiting = True
        first = auto.tick(self.root, self.engine)
        self.assertEqual(first["state"], "waiting")
        self.engine.head, self.engine.waiting = B, False
        second = auto.tick(self.root, self.engine)
        self.assertEqual(second["state"], "done")
        self.assertEqual(first["plan_id"], second["plan_id"])
        self.assertEqual(self.engine.created, 1)
        self.assertEqual(self.engine.calls.count("tag"), 1)

    def test_pre_tag_feed_change_replans_but_never_resigns_published_tag(self):
        self.engine.local_ready = False
        first = auto.tick(self.root, self.engine)
        self.engine.feed, self.engine.local_ready = "sha256:preview-now-exists", True
        second = auto.tick(self.root, self.engine)
        self.assertEqual(second["state"], "done")
        self.assertNotEqual(first["plan_id"], second["plan_id"])
        self.assertEqual(self.engine.created, 2)
        self.assertEqual(self.engine.calls.count("tag"), 1)

    def test_ready_commits_inside_a_publication_are_covered_not_republished(self):
        self.engine.head, self.engine.ready = B, [A, B]
        self.assertEqual(auto.tick(self.root, self.engine)["state"], "done")
        self.assertEqual(auto.tick(self.root, self.engine)["state"], "idle")
        self.assertEqual(auto.load_ledger(self.root)["requests"][A]["reason"], "already covered by a completed publication")
        self.assertEqual(self.engine.created, 1)

    def test_main_moving_during_the_build_still_publishes_the_built_plan(self):
        build = self.engine.run_local
        def students_push_while_baking(plan, config):
            self.engine.head = C
            return build(plan, config)
        self.engine.run_local = students_push_while_baking
        result = auto.tick(self.root, self.engine)
        self.assertEqual((result["state"], result["request"]), ("done", A))
        self.assertEqual(self.engine.calls, ["tag", "release", "feed"])
        self.assertEqual(self.engine.created, 1)

    def test_unbuilt_plan_yields_to_a_newer_ready_commit(self):
        self.engine.local_ready = False
        self.assertEqual(auto.tick(self.root, self.engine)["state"], "blocked")
        self.engine.head, self.engine.ready, self.engine.local_ready = B, [A, B], True
        second = auto.tick(self.root, self.engine)
        self.assertEqual((second["state"], self.engine.load_plan(second["plan_id"])[0]["commit"]), ("done", B))
        self.assertEqual(auto.tick(self.root, self.engine)["state"], "idle")
        self.assertEqual(self.engine.calls, ["tag", "release", "feed"])

    def test_a_plan_checking_on_another_machine_finishes_before_a_newer_ready_commit(self):
        self.engine.verifying = True
        first = auto.tick(self.root, self.engine)
        self.assertEqual(first["state"], "waiting")
        self.assertEqual(auto.load_ledger(self.root)["requests"][A]["reason"], "macbook 에서 검사 중(일꾼 5) · 3분째")
        self.engine.head, self.engine.ready = B, [A, B]
        second = auto.tick(self.root, self.engine)
        self.assertEqual((second["state"], second["plan_id"]), ("waiting", first["plan_id"]))
        self.engine.verifying = False
        third = auto.tick(self.root, self.engine)
        self.assertEqual((third["state"], third["request"]), ("done", A))
        self.assertEqual(auto.tick(self.root, self.engine)["request"], B)

    def test_built_plan_ships_before_a_newer_ready_commit(self):
        self.engine.tag_error = "push 실패 — 원격은 그대로다"
        with self.assertRaisesRegex(Refused, "push"):
            auto.tick(self.root, self.engine)
        self.engine.head, self.engine.ready = B, [A, B]
        first = auto.tick(self.root, self.engine)
        self.assertEqual((first["state"], first["request"]), ("done", A))
        second = auto.tick(self.root, self.engine)
        self.assertEqual((second["state"], second["request"]), ("done", B))
        self.assertEqual((self.engine.created, self.engine.calls.count("tag")), (2, 2))

    def test_invalid_queue_and_plan_id_are_rejected(self):
        policy.atomic_json(self.root / "queue.json", {"schema": "kasaterm-preview-queue/1", "requests": {}, "active": A})
        with self.assertRaisesRegex(Refused, "queue"):
            auto.tick(self.root, self.engine)
        with self.assertRaisesRegex(Refused, "plan identity"):
            auto.Engine(self.root).load_plan("../../policy")

    def test_revoke_between_stages_prevents_later_publication(self):
        self.engine.disable_after_tag = True
        with self.assertRaises(Refused): auto.tick(self.root, self.engine)
        self.assertEqual(self.engine.calls, ["tag"])

    def test_explicit_same_scope_reauthorization_resumes_original_tag(self):
        self.engine.waiting = True
        first = auto.tick(self.root, self.engine)
        policy.disable(self.root)
        policy.enable(self.root, CONTROLLER, "0.2", controller_identity=lambda: CONTROLLER)
        with self.assertRaisesRegex(Refused, "older policy"):
            auto.tick(self.root, self.engine)
        got = auto.recover(self.root, first["plan_id"], engine=self.engine)
        self.assertEqual(got["state"], "reauthorized")
        self.engine.waiting = False
        self.assertEqual(auto.tick(self.root, self.engine)["state"], "done")
        self.assertEqual(self.engine.revalidated, 1)
        self.assertEqual(self.engine.created, 1)
        self.assertEqual(self.engine.calls.count("tag"), 1)

    def test_reauthorization_refuses_scope_change_and_damaged_signature(self):
        self.engine.waiting = True
        first = auto.tick(self.root, self.engine)
        policy.disable(self.root)
        policy.enable(self.root, CONTROLLER, "0.2", controller_identity=lambda: CONTROLLER)
        self.engine.signature_ok = False
        with self.assertRaisesRegex(Refused, "signed artifact"):
            auto.recover(self.root, first["plan_id"], engine=self.engine)
        policy.enable(self.root, CONTROLLER, "0.3", controller_identity=lambda: CONTROLLER)
        with self.assertRaisesRegex(Refused, "same policy scope"):
            auto.recover(self.root, first["plan_id"], engine=self.engine)
        with self.assertRaisesRegex(Refused, "existing tag"):
            auto.recover(self.root, first["plan_id"], replan=True, engine=self.engine)

    def test_pre_tag_reauthorization_requires_fresh_verification(self):
        self.engine.local_ready = False
        first = auto.tick(self.root, self.engine)
        policy.disable(self.root)
        policy.enable(self.root, CONTROLLER, "0.2", controller_identity=lambda: CONTROLLER)
        auto.recover(self.root, first["plan_id"], engine=self.engine)
        _, state = self.engine.load_plan(first["plan_id"])
        self.assertNotIn("verify", state["stages"])
        self.assertNotIn("build", state["stages"])
        self.assertEqual(auto.tick(self.root, self.engine)["state"], "blocked")
        self.assertEqual(self.engine.calls, [])

    def test_replan_moves_past_a_version_someone_else_tagged_first(self):
        self.engine.local_ready = False
        first = auto.tick(self.root, self.engine)
        plan, state = self.engine.load_plan(first["plan_id"])
        state["stages"]["build"] = {"status": "done", "detail": {"commit": B}}
        fastpatch.save_state(plan["plan_id"], state, self.engine.plans)
        self.engine.tags[plan["tag"]] = plan["commit"]
        self.engine.tag_commits[plan["tag"]] = B
        with self.assertRaisesRegex(Refused, "existing tag"):
            auto.recover(self.root, first["plan_id"], replan=True, engine=self.engine)
        self.engine.tag_commits[plan["tag"]] = C
        got = auto.recover(self.root, first["plan_id"], replan=True, engine=self.engine)
        self.assertEqual(got["state"], "queued_for_replanning")
        self.assertEqual(got["foreign_tag"], C)

    def test_untagged_replan_recovers_changed_feed_after_reenable(self):
        self.engine.local_ready = False
        first = auto.tick(self.root, self.engine)
        policy.disable(self.root)
        policy.enable(self.root, CONTROLLER, "0.2", controller_identity=lambda: CONTROLLER)
        self.engine.feed, self.engine.local_ready = "sha256:new-base", True
        auto.recover(self.root, first["plan_id"], replan=True, engine=self.engine)
        second = auto.tick(self.root, self.engine)
        self.assertEqual(second["state"], "done")
        self.assertNotEqual(first["plan_id"], second["plan_id"])

    def test_replan_forgets_the_remote_failures(self):
        self.engine.local_ready = False
        first = auto.tick(self.root, self.engine)
        work = fastpatch.plan_dir(first["plan_id"], self.engine.plans) / "work"
        work.mkdir(parents=True, exist_ok=True)
        records = [work / "verify-remote.json", work / "build-remote.json"]
        for record in records:
            record.write_text('{"attempts": 2, "failure": "failed"}')
        auto.recover(self.root, first["plan_id"], replan=True, engine=self.engine)
        self.assertEqual([r.exists() for r in records], [False, False])

    def test_disable_exposes_commit_point_and_observe_never_resumes(self):
        self.engine.disable_after_tag = True
        with self.assertRaises(Refused): auto.tick(self.root, self.engine)
        got = auto.status(self.root, observe=True, engine=self.engine)
        self.assertFalse(got["policy"]["enabled"])
        self.assertTrue(got["publication"]["ci_may_finish_after_disable"])
        self.assertEqual(got["remote"]["tag"], "v0.2.2")
        self.assertEqual(self.engine.calls, ["tag"])

    def test_a_policy_sealed_while_the_repository_used_lfs_can_still_be_disabled_and_renewed(self):
        old = policy.seal({**self.config, "lfs_storage": "/Users/fixture/.local/share/kasaterm-lfs"})
        policy.atomic_json(self.root / "policy.json", old)
        self.assertFalse(policy.disable(self.root)["enabled"])
        renewed = policy.enable(self.root, CONTROLLER, "0.2", controller_identity=lambda: CONTROLLER)
        self.assertNotIn("lfs_storage", renewed)
        self.assertEqual(renewed["revision"], old["revision"] + 2)

    def test_existing_unreadable_tag_cannot_be_discarded_as_unpublished(self):
        engine = auto.Engine(self.root)
        backend = mock.Mock()
        backend.resume_facts.return_value = {"main": A, "tag_parent": None}
        backend.remote_ref.return_value = B
        with mock.patch.object(engine, "backend", return_value=backend):
            with self.assertRaisesRegex(Refused, "preserve the original plan"):
                engine.facts(plan_for(self.config), self.config)

    def test_recovery_checks_actual_saved_artifact_hash_before_signature_probe(self):
        engine = auto.Engine(self.root)
        backend = mock.Mock()
        backend.remote_ref.return_value = B
        dmg = self.root / "artifact.dmg"
        dmg.write_bytes(b"modified bytes")
        state = {"stages": {"build": {"detail": {"commit": B}}, "tag": {"detail": {
            "commit": B, "notarized": {"dmg": str(dmg), "dmg_sha256": "sha256:old"}}}}}
        with mock.patch.object(engine, "backend", return_value=backend):
            with self.assertRaisesRegex(Refused, "artifact evidence"):
                engine.revalidate_started(plan_for(self.config), state, self.config)
        backend.verify_notarized.assert_not_called()
        state["stages"]["tag"]["detail"]["notarized"]["dmg_sha256"] = sha256_bytes(dmg.read_bytes())
        backend.verify_notarized.return_value = {"notarized": True}
        with mock.patch.object(engine, "backend", return_value=backend):
            engine.revalidate_started(plan_for(self.config), state, self.config)
        backend.verify_notarized.assert_called_once_with(plan_for(self.config), plan_for(self.config)["mac_artifact"], dmg)

    def test_git_helper_preserves_repository_hooks(self):
        with mock.patch.object(auto.subprocess, "run", return_value=mock.Mock(returncode=0, stdout="")) as run:
            auto.git(self.root, "push", "origin", "fixture")
        self.assertNotIn("core.hooksPath=/dev/null", run.call_args.args[0])

    def test_verification_failure_never_enters_live_backend(self):
        self.engine.local_ready = False
        self.assertEqual(auto.tick(self.root, self.engine)["state"], "blocked")
        self.assertEqual(self.engine.calls, [])

    def test_unregistered_main_tip_publishes_the_newest_registered_commit_exactly(self):
        self.engine.head, self.engine.ready = C, [A, B]
        result = auto.tick(self.root, self.engine)
        plan, state = self.engine.load_plan(result["plan_id"])
        self.assertEqual((result["state"], result["request"], plan["commit"]), ("done", B, B))
        self.assertEqual((state["authorization"]["requested_commit"], state["authorization"]["commit"]), (B, B))

    def test_ready_commit_off_main_waits_without_planning(self):
        self.engine.head, self.engine.ready, self.engine.history = B, [C], [A, B]
        self.assertEqual(auto.tick(self.root, self.engine)["state"], "waiting_ready")
        self.assertEqual(self.engine.created, 0)

    def test_orphaned_preview_tag_does_not_create_another_release(self):
        self.engine.orphan = "v0.2.2"
        with self.assertRaisesRegex(Refused, "original plan"):
            auto.tick(self.root, self.engine)
        self.assertEqual(self.engine.created, 0)

    def test_default_fastpatch_still_requires_nacho_approval(self):
        plan = self.engine.make_plan(self.config, A)
        self.engine.run_local(plan, self.config)
        with self.assertRaises(Refused):
            fastpatch.run(plan["plan_id"], FakeBackend(self.engine), self.engine.plans)
        self.assertEqual(self.engine.calls, [])

    def test_launch_agent_has_absolute_paths_and_no_fake_nacho_environment(self):
        source = Path(__file__).resolve().parents[3]
        import sys
        spec = auto.service_spec(source, self.root, sys.executable)
        self.assertTrue(Path(spec["ProgramArguments"][0]).is_absolute())
        self.assertTrue(Path(spec["WorkingDirectory"]).is_absolute())
        self.assertEqual(spec["StartInterval"], 60)
        self.assertEqual(spec["ProcessType"], "Standard", "Background 는 바쁜 맥에서 CPU 를 거의 못 받는다")
        self.assertNotIn("KASATERM_RELEASE_INVOKER", spec["EnvironmentVariables"])
        self.assertNotIn("KeepAlive", spec)

    def test_launch_agent_refuses_state_in_tcc_protected_folder(self):
        source = Path(__file__).resolve().parents[3]
        import sys
        protected = Path(self.temp.name).resolve() / "Desktop/publisher"
        policy.enable(protected, CONTROLLER, "0.2", controller_identity=lambda: CONTROLLER)
        with mock.patch.object(auto.Path, "home", return_value=Path(self.temp.name).resolve()):
            with self.assertRaisesRegex(Refused, "TCC"):
                auto.service_spec(source, protected, sys.executable)


class GitFixture(unittest.TestCase):
    def test_lineage_follows_only_commits_after_the_last_publication(self):
        with tempfile.TemporaryDirectory() as directory:
            repo = Path(directory)
            auto.git(repo, "init", "--initial-branch=main")
            auto.git(repo, "config", "user.name", "Fixture")
            auto.git(repo, "config", "user.email", "fixture@example.invalid")
            def commit(message):
                auto.git(repo, "commit", "--allow-empty", "-m", message)
                return auto.git(repo, "rev-parse", "HEAD")
            root = commit("root")
            published = commit("published")
            after = commit("after")
            auto.git(repo, "checkout", "-b", "side", root)
            side = commit("side branch that never saw the publication")
            auto.git(repo, "checkout", "main")
            auto.git(repo, "merge", "--no-ff", "-m", "merge side", "side")
            merged = auto.git(repo, "rev-parse", "HEAD")
            tip = commit("tip")
            self.assertEqual(auto.lineage(repo, published, tip), [tip, merged, after])
            self.assertEqual(auto.lineage(repo, None, after), [after, published, root])
            self.assertEqual(auto.lineage(repo, side, after), [])
            self.assertTrue(auto.contains(repo, published, tip))
            self.assertFalse(auto.contains(repo, side, published))
            self.assertFalse(auto.contains(repo, "f" * 40, tip))

    def test_enqueue_registers_without_unix_only_modules(self):
        # 등록은 Windows 에서도 한다. 맥에서 돌려도 걸리게, 유닉스 전용 모듈이 없는 파이썬으로 실제 저장소에 등록한다.
        child = (
            "import sys\n"
            "for name in ('fcntl', 'grp', 'pwd', 'resource', 'termios'): sys.modules[name] = None\n"
            "from tools.release import auto, policy\n"
            "policy.REMOTE_URL = sys.argv[1]\n"
            "raise SystemExit(auto.main(['enqueue', sys.argv[3], '--repo', sys.argv[2]]))\n")
        with tempfile.TemporaryDirectory() as directory:
            origin, repo = Path(directory) / "origin.git", Path(directory) / "work"
            auto.git(directory, "init", "--bare", "--initial-branch=main", str(origin))
            auto.git(directory, "init", "--initial-branch=main", str(repo))
            auto.git(repo, "config", "user.name", "Fixture")
            auto.git(repo, "config", "user.email", "fixture@example.invalid")
            auto.git(repo, "remote", "add", "origin", str(origin))
            auto.git(repo, "commit", "--allow-empty", "-m", "ready")
            auto.git(repo, "push", "origin", "main")
            commit = auto.git(repo, "rev-parse", "HEAD")
            for state in ("queued", "already_queued"):
                result = subprocess.run([sys.executable, "-c", child, str(origin), str(repo), commit],
                                        cwd=Path(auto.__file__).parents[2], capture_output=True, text=True, timeout=120)
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                self.assertEqual(json.loads(result.stdout), {"commit": commit, "state": state})
            self.assertEqual(auto.git(origin, "rev-parse", auto.READY_PREFIX + commit), commit)


if __name__ == "__main__":
    unittest.main()
