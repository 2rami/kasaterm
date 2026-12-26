"""검증한 산출물은 고정하고 main 경합만 다시 읽는 appcast 게시자."""

import argparse
from dataclasses import dataclass
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time
import xml.etree.ElementTree as ET

from tools.release import deps, update_manifest
from tools.release.backend import ed25519_ok
from tools.release.common import (CHANNEL_MANIFEST, FEED_PATHS, LEGACY_ED_PUBLIC_KEY, LEGACY_FEED_PATHS, PAGES_URL, Refused,
                                  sha256_file, validate_channel_manifest, version_tuple)
from tools.release.proc import Http, Runner

SLUG = "2rami/kasaterm"
FEED_SIGNATURES = b"<!-- sparkle-signatures:\n"
SPARKLE = "{http://www.andymatuschak.org/xml-namespaces/sparkle}"


class CasExhausted(Refused):
    """산출물 검사가 아니라 main 경합만 재시도 한도를 넘었다."""


class PagesUnfinished(Refused):
    """피드 커밋은 올라갔고 Pages 빌드·공개 피드 확인만 못 끝냈다 — 게시 job 만 다시 돌리면 된다."""


class PromoteUnfinished(Refused):
    """피드는 정식까지 나갔고 릴리스의 정식·Latest 전환만 못 끝냈다 — 게시 job 만 다시 돌리면 된다."""


# legacy Pages 빌드는 가끔 까닭 없이 실패하거나 15분씩 「빌드 중」에 머문다(2026-10-02·10-05). 다음 빌드는 대개 된다.
PAGES_REBUILDS = 2
PAGES_STALL = 18


def item(raw, empty=False):
    if not raw and empty:
        return None
    try:
        root = ET.fromstring(raw)
        channels = root.findall("channel")
        if root.tag != "rss" or len(channels) != 1:
            raise ValueError("channel")
        items = channels[0].findall("item")
        if not items and empty:
            return None
        if len(items) != 1:
            raise ValueError("item")
        versions = items[0].findall(SPARKLE + "version")
        enclosures = items[0].findall("enclosure")
        if len(versions) != 1 or len(enclosures) != 1:
            raise ValueError("version/enclosure")
        enclosure = enclosures[0]
        result = {"version": versions[0].text, "url": enclosure.get("url"),
                  "signature": enclosure.get(SPARKLE + "edSignature"), "length": int(enclosure.get("length", "0"))}
        if not version_tuple(result["version"]) or not result["signature"] or result["length"] <= 0:
            raise ValueError("identity")
        return result
    except (ET.ParseError, ValueError, TypeError) as error:
        raise Refused("appcast의 단일 항목·버전·서명·길이를 읽지 못했다") from error


def legacy_feed(raw, signature):
    """같은 항목을 예전 열쇠의 파일 서명으로 — 예전 앱은 피드 서명을 안 보고, 새 열쇠의 피드 서명은 바꾼 원문과 맞지 않는다."""
    body = re.sub(rb"<!-- sparkle-sign(-warning|atures):.*?-->\s*", b"", raw, flags=re.S)
    return re.sub(rb'(sparkle:edSignature=")[^"]*(")', lambda m: m[1] + signature.encode() + m[2], body)


@dataclass(frozen=True)
class Candidate:
    platform: str
    raw: bytes
    asset: Path
    sha256: str
    legacy_signature: str = ""

    @classmethod
    def read(cls, platform, feed, asset, digest, legacy_signature=None):
        if not re.fullmatch(r"(?:sha256:)?[0-9a-f]{64}", digest or ""):
            raise Refused("검증된 산출물의 SHA-256이 없다")
        return cls(platform, Path(feed).read_bytes(), Path(asset).resolve(),
                   digest if digest.startswith("sha256:") else "sha256:" + digest,
                   Path(legacy_signature).read_text().strip() if legacy_signature else "")

    def destination(self, channel):
        return FEED_PATHS[(channel, self.platform)]


class Publisher:
    def __init__(self, repo, tag, channel, commit, candidates, *, remote="origin", openssl=None, signer=None, promote=False):
        self.repo, self.tag, self.channel, self.commit = Path(repo), tag, channel, commit
        self.candidates, self.remote = tuple(candidates), remote
        if (not re.fullmatch(r"v\d+\.\d+\.\d+", tag or "") or channel not in ("stable", "preview")
                or not re.fullmatch(r"[0-9a-f]{40}", commit or "")):
            raise Refused("게시 태그·채널·검증 커밋이 올바르지 않다")
        if promote and channel != "preview":
            raise Refused("정식 승격은 preview 버전에만 있다 — 안정 버전 태그는 그대로 안정 버전 피드를 낸다")
        self.promote = promote
        platforms = [candidate.platform for candidate in self.candidates]
        # 안정 버전은 두 피드를 한 커밋으로 함께 바꾼다. preview 의 Windows 는 mac 게시 뒤 따로 도는 실행이 혼자 낸다.
        # 이미 나간 preview 버전을 손으로 승격할 때만 두 플랫폼을 한 번에 싣는다.
        allowed = (["macos"], ["macos", "windows"]) if channel == "stable" else (
            (["macos"], ["windows"], ["macos", "windows"]) if promote else (["macos"], ["windows"]))
        if platforms not in allowed:
            raise Refused("게시할 피드 묶음이 올바르지 않다 — 안정 버전은 macos 또는 macos+windows, preview 는 macos 나 windows 하나씩")
        stable = {FEED_PATHS[("stable", platform)] for platform in ("macos", "windows")}
        if channel == "preview" and any(candidate.destination(channel) in stable for candidate in self.candidates):
            raise Refused("preview 가 안정 버전 피드를 바꿀 수 없다")
        self.runner = Runner("local")
        tool = {"path": openssl} if openssl else deps.find_openssl(self.runner)
        if not tool.get("path"):
            raise Refused(tool["why"])
        self.openssl = tool["path"]
        self.signer, self.legacy_signer = signer, None

    @property
    def channels(self):
        # 승격은 preview 와 같은 산출물·같은 서명 항목을 안정 버전 피드에도 같은 커밋으로 싣는다(2026-12-17 결정).
        return ("preview", "stable") if self.promote else (self.channel,)

    def git(self, *args, data=None, extra=None, check=True):
        # CI의 피드 전용 push가 사용자 hook을 실행하면 고정 산출물 밖의 작업까지 게시할 수 있다.
        result = subprocess.run(["git", "-c", "core.hooksPath=/dev/null", "-C", str(self.repo), *args],
                                input=data, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=120,
                                env={**os.environ, "GIT_TERMINAL_PROMPT": "0", **(extra or {})})
        if check and result.returncode:
            raise Refused("피드 게시 git 단계 실패: " + args[0])
        return result

    def read(self, *args):
        return self.git(*args).stdout.decode().strip()

    def current_main(self):
        self.git("fetch", "-q", "--no-tags", self.remote, "refs/heads/main")
        return self.read("rev-parse", "FETCH_HEAD^{commit}")

    def file_at(self, commit, relative):
        row = self.read("ls-tree", commit, "--", relative)
        if not row:
            return b""
        if not row.startswith("100644 blob "):
            raise Refused(f"{relative}가 일반 파일이 아니다")
        return self.git("show", f"{commit}:{relative}").stdout

    def release_view(self):
        result = self.runner.run(["gh", "release", "view", self.tag, "--repo", SLUG,
                                  "--json", "assets,isDraft,isPrerelease"], timeout=60)
        if not result.ok:
            raise Refused("게시 전 릴리스 신원·산출물을 다시 읽지 못했다")
        try:
            return json.loads(result.out)
        except ValueError as error:
            raise Refused("릴리스 응답이 JSON이 아니다") from error

    def validate(self, base, scratch):
        self.git("fetch", "-q", "--no-tags", "--depth=2", self.remote, "refs/tags/" + self.tag)
        if self.read("rev-parse", "FETCH_HEAD^{commit}") != self.commit:
            raise Refused("검증 뒤 릴리스 태그 커밋이 바뀌었다")
        cargo = self.git("show", f"{self.commit}:Cargo.toml").stdout.decode()
        version = re.search(r'^version = "([^\"]+)"', cargo, re.M)
        if not version or version[1] != self.tag[1:]:
            raise Refused("릴리스 태그와 Cargo 버전이 다르다")
        raw_manifest = self.file_at(self.commit, CHANNEL_MANIFEST)
        try:
            manifest = json.loads(raw_manifest) if raw_manifest else None
        except ValueError as error:
            raise Refused("릴리스 채널 manifest가 올바르지 않다") from error
        parent = self.read("rev-parse", self.commit + "^") if manifest else None
        channel, platforms = validate_channel_manifest(manifest, self.tag, parent)
        if channel != self.channel or any(candidate.platform not in platforms for candidate in self.candidates):
            raise Refused("검증한 태그의 채널·플랫폼과 게시 요청이 다르다")
        public = self.public_key(self.commit)
        if public == LEGACY_ED_PUBLIC_KEY:
            raise Refused("예전 열쇠를 실은 버전은 더 내지 않는다")
        release = self.release_view()
        # 승격하는 버전은 CI 검증 동안 prerelease 였다가 게시 뒤 정식이 된다 — 다시 돌린 실행은 어느 쪽이든 본다.
        prerelease = (False, True) if self.promote else (self.channel == "preview",)
        if (not isinstance(release, dict) or release.get("isDraft") is not False
                or release.get("isPrerelease") not in prerelease
                or not isinstance(release.get("assets"), list) or any(not isinstance(asset, dict) for asset in release["assets"])):
            raise Refused("릴리스의 공개 상태·채널이 다르다")
        values = {}
        for candidate in self.candidates:
            suffix = ".dmg" if candidate.platform == "macos" else "-windows-x86_64.msi"
            name = f"kasaterm-{self.tag}{suffix}"
            value = item(candidate.raw)
            if (value["version"] != self.tag[1:] or value["url"] != f"https://github.com/{SLUG}/releases/download/{self.tag}/{name}"
                    or value["length"] != candidate.asset.stat().st_size or sha256_file(candidate.asset) != candidate.sha256):
                raise Refused("고정한 appcast의 버전·주소·크기·산출물 해시가 다르다")
            assets = [asset for asset in release.get("assets", []) if asset.get("name") == name]
            if (len(assets) != 1 or assets[0].get("digest") != candidate.sha256 or assets[0].get("size") != value["length"]):
                raise Refused("릴리스 산출물이 검증한 해시·크기와 다르다")
            if not ed25519_ok(self.runner, self.openssl, public, value["signature"], candidate.asset, scratch):
                raise Refused("appcast EdDSA 서명이 고정한 산출물과 다르다")
            if candidate.platform == "macos" and not self.feed_signed(candidate.raw, public, scratch):
                raise Refused("맥 피드 자체의 서명이 없거나 태그의 공개키와 맞지 않다 — 앱이 이 피드를 거절한다")
            values[candidate.platform] = value
        replacements = []
        for channel in self.channels:
            replacements.extend(self.stage(channel, base, scratch, values))
            replacements.extend(self.bridge(channel, base, scratch))
        return replacements

    def feed_signed(self, raw, public, scratch):
        """앱과 같은 규칙(Sparkle 2.9.3 `SPUExtractAppcastContent`) — 마지막 서명 블록 앞의 바이트 전부가 서명 대상이다."""
        at = raw.rfind(FEED_SIGNATURES)
        end = raw.find(b"-->", at)
        if at < 0 or end < 0:
            return False
        lines = raw[at + len(FEED_SIGNATURES):end].decode(errors="replace").splitlines()
        fields = {name.strip(): value.strip() for name, _, value in (line.partition(":") for line in lines)}
        content = scratch / "feed-content"
        content.write_bytes(raw[:at])
        return (fields.get("length") == str(at)
                and ed25519_ok(self.runner, self.openssl, public, fields.get("edSignature", ""), content, scratch))

    def public_key(self, commit):
        script = self.git("show", f"{commit}:scripts/build-app.sh").stdout.decode()
        public = re.search(r"<key>SUPublicEDKey</key>\s*<string>([^<]+)</string>", script)
        if not public:
            raise Refused("검증한 태그의 Sparkle 공개키가 없다")
        return public[1].strip()

    def bridge(self, channel, base, scratch):
        """예전 열쇠를 믿는 앱과 런처가 읽는 주소에 새 열쇠를 처음 실은 버전을 예전 열쇠로 서명해 올리고, 그 뒤로는 멈춰 둔다."""
        replacements, moved = [], {}
        for candidate in self.candidates:
            raw = self.bridged(channel, candidate, base, scratch)
            if raw:
                replacements.extend((path, raw) for path in LEGACY_FEED_PATHS[channel, candidate.platform])
                moved[update_manifest.PLATFORMS[candidate.platform]] = update_manifest.artifact(
                    raw, candidate.platform, self.commit, candidate.sha256)
        if moved and self.signer:
            if not self.legacy_signer:
                raise Refused("예전 매니페스트 서명 키가 없다 — 이대로 내면 예전 런처가 이음 버전을 못 받는다")
            path = update_manifest.channel_path(channel, update_manifest.LEGACY_ROOT)
            assets = self.legacy_signer.verify(self.file_at(base, path), channel, scratch)
            replacements.append((path, self.legacy_signer.sign(channel, {**assets, **moved}, scratch)))
        return replacements

    def bridged(self, channel, candidate, base, scratch):
        """이번 버전이 이 플랫폼의 이음 버전이면 예전 주소에 실을 피드."""
        paths = LEGACY_FEED_PATHS[channel, candidate.platform]
        previous = item(self.file_at(base, paths[0]), empty=True)
        if not previous:
            return None
        self.git("fetch", "-q", "--no-tags", "--depth=1", self.remote, "refs/tags/v" + previous["version"])
        if self.public_key("FETCH_HEAD") != LEGACY_ED_PUBLIC_KEY:
            return None
        if not candidate.legacy_signature:
            raise Refused(f"{paths[0]} 에 실을 예전 열쇠 서명이 없다 — 이대로 내면 이미 깔린 앱이 업데이트를 못 받는다")
        if not ed25519_ok(self.runner, self.openssl, LEGACY_ED_PUBLIC_KEY, candidate.legacy_signature, candidate.asset, scratch):
            raise Refused("예전 열쇠의 서명이 산출물과 다르다")
        raw = legacy_feed(candidate.raw, candidate.legacy_signature)
        if item(raw) != {**item(candidate.raw), "signature": candidate.legacy_signature}:
            raise Refused("예전 주소의 항목이 새 주소의 항목과 다르다")
        if version_tuple(previous["version"]) >= version_tuple(self.tag):
            raise Refused(f"{paths[0]} 에 더 새 버전이 있다")
        return raw

    def stage(self, channel, base, scratch, values):
        """한 채널의 피드·서명 매니페스트에 검증한 후보를 싣는다. 바뀌는 파일만 돌려준다."""
        replacements = []
        manifest_assets = {}
        manifest_path = update_manifest.channel_path(channel)
        if self.signer:
            manifest_assets = self.signer.verify(self.file_at(base, manifest_path), channel, scratch)
        staged_platforms = set()
        for candidate in self.candidates:
            value = values[candidate.platform]
            relative = FEED_PATHS[channel, candidate.platform]
            previous_raw = self.file_at(base, relative)
            previous = item(previous_raw, empty=True)
            published_raw = candidate.raw
            if previous and version_tuple(previous["version"]) >= version_tuple(value["version"]):
                if previous != value:
                    raise Refused(f"{relative}의 더 새 버전이나 같은 버전의 다른 파일을 덮을 수 없다")
                published_raw = previous_raw
            else:
                replacements.append((relative, candidate.raw))
            if self.signer:
                name = update_manifest.PLATFORMS[candidate.platform]
                staged_platforms.add(name)
                manifest_assets[name] = update_manifest.artifact(published_raw, candidate.platform, self.commit, candidate.sha256)
        if self.signer:
            for platform, name in update_manifest.PLATFORMS.items():
                if name in staged_platforms:
                    continue
                raw = self.file_at(base, FEED_PATHS[channel, platform])
                if not item(raw, empty=True):
                    if name in manifest_assets:
                        raise Refused("매니페스트에만 남은 플랫폼이 있다")
                    continue
                existing = manifest_assets.get(name)
                if (not existing or update_manifest.artifact(raw, platform, existing["revision"],
                                                             "sha256:" + existing["sha256"]) != existing):
                    raise Refused("다른 플랫폼의 매니페스트와 피드가 다르다")
            signed = self.signer.sign(channel, manifest_assets, scratch)
            if self.file_at(base, manifest_path) != signed:
                replacements.append((manifest_path, signed))
        return replacements

    def commit_feeds(self, base, replacements, scratch):
        index = scratch / "index"
        index.unlink(missing_ok=True)
        env = {"GIT_INDEX_FILE": str(index), "GIT_AUTHOR_NAME": "github-actions[bot]",
               "GIT_AUTHOR_EMAIL": "github-actions[bot]@users.noreply.github.com",
               "GIT_COMMITTER_NAME": "github-actions[bot]", "GIT_COMMITTER_EMAIL": "github-actions[bot]@users.noreply.github.com"}
        self.git("read-tree", base, extra=env)
        for relative, raw in replacements:
            blob = self.git("hash-object", "-w", "--stdin", data=raw).stdout.decode().strip()
            self.git("update-index", "--add", "--cacheinfo", f"100644,{blob},{relative}", extra=env)
        tree = self.git("write-tree", extra=env).stdout.decode().strip()
        return self.git("commit-tree", tree, "-p", base, "-m", f"chore(release): {'+'.join(self.channels)} appcast {self.tag}",
                        extra=env).stdout.decode().strip()

    def push(self, commit):
        return self.git("push", self.remote, f"{commit}:refs/heads/main", check=False).returncode == 0

    def publish(self, attempts=5):
        if type(attempts) is not int or not 1 <= attempts <= 10:
            raise Refused("게시 재시도 횟수는 1~10이어야 한다")
        with tempfile.TemporaryDirectory(prefix="kasaterm-feed-") as directory:
            scratch = Path(directory)
            base = self.current_main()
            for attempt in range(1, attempts + 1):
                replacements = self.validate(base, scratch)
                if not replacements:
                    return {"state": "already_published", "attempts": attempt, "commit": base}
                commit = self.commit_feeds(base, replacements, scratch)
                if self.push(commit):
                    return {"state": "published", "attempts": attempt, "commit": commit}
                latest = self.current_main()
                if latest == base:
                    raise Refused("피드 push가 거절됐지만 main은 그대로다 — 권한·네트워크를 확인한다")
                base = latest
            if not self.validate(base, scratch):
                return {"state": "already_published", "attempts": attempts, "commit": base}
        raise CasExhausted(f"main 경합 {attempts}회 — 이 실행의 appcast job만 명시적으로 다시 실행할 수 있다")

    def pages_api(self, method, suffix=""):
        result = Runner("live").run(
            ["gh", "api", "--method", method, f"repos/{SLUG}/pages{suffix}",
             "-H", "Accept: application/vnd.github+json", "-H", "X-GitHub-Api-Version: 2022-11-28"],
            timeout=30, kind="publish" if method == "POST" else "read")
        if not result.ok:
            raise Refused(f"Pages {method} {suffix or '/'} 실패 — 피드 커밋은 유지되며 배포 완료가 아니다")
        try:
            value = json.loads(result.out)
        except ValueError as error:
            raise Refused("Pages 응답이 JSON이 아니다") from error
        if not isinstance(value, dict):
            raise Refused("Pages 응답이 객체가 아니다")
        return value

    def published_feeds(self, commit):
        """이 게시 커밋에서 이 태그를 가리키는 새 주소·예전 주소의 피드."""
        paths = [path for channel in self.channels for candidate in self.candidates
                 for path in (FEED_PATHS[channel, candidate.platform], *LEGACY_FEED_PATHS[channel, candidate.platform])]
        values = {path: item(self.file_at(commit, path), empty=True) for path in paths}
        return [path for path, value in values.items() if value and value["version"] == self.tag[1:]]

    def deploy_pages(self, publication, attempts=60, delay=10, http=None, wait=None):
        if (type(attempts) is not int or not 1 <= attempts <= 120
                or type(delay) is not int or not 1 <= delay <= 30):
            raise Refused("Pages 확인은 1~120회, 간격은 1~30초여야 한다")
        commit = publication.get("commit")
        if (publication.get("state") not in ("published", "already_published")
                or not re.fullmatch(r"[0-9a-f]{40}", commit or "")):
            raise Refused("검증된 피드 게시 결과가 없어 Pages를 요청하지 않는다")
        # 피드 서명은 원문 바이트에 달려 있어 항목만 같아서는 모자라다. 이음 버전은 예전 주소에도 나가야 한다.
        expected = {path: self.file_at(commit, path) for path in self.published_feeds(commit)}
        if any(item(expected.get(FEED_PATHS[channel, candidate.platform]), empty=True) != item(candidate.raw)
               for channel in self.channels for candidate in self.candidates):
            raise Refused("게시 커밋의 피드가 검증한 후보와 다르다")
        if self.signer:
            for channel in self.channels:
                roots = [update_manifest.ROOT]
                if any(path in expected for candidate in self.candidates for path in LEGACY_FEED_PATHS[channel, candidate.platform]):
                    roots.append(update_manifest.LEGACY_ROOT)
                for root in roots:
                    manifest = update_manifest.channel_path(channel, root)
                    expected[manifest] = self.file_at(commit, manifest)
        site = self.pages_api("GET")
        if (site.get("build_type") != "legacy" or site.get("source") != {"branch": "main", "path": "/docs"}
                or site.get("html_url") != PAGES_URL):
            raise Refused("Pages가 main:/docs의 기존 사이트가 아니다 — 설정을 자동 변경하지 않는다")
        # GITHUB_TOKEN의 push는 legacy Pages를 깨우지 않아 명시적 요청이 필요하다.
        requested = self.pages_api("POST", "/builds")
        if requested.get("status") not in ("queued", "building", "built"):
            raise Refused("Pages 빌드 요청이 접수되지 않았다")
        http, wait, checked = http or Http(), wait or time.sleep, {}
        rebuilds, last, still = 0, None, 0
        for attempt in range(1, attempts + 1):
            build = self.pages_api("GET", "/builds/latest")
            status, built = build.get("status"), build.get("commit")
            seen = (status, built, build.get("created_at"))
            still = still + 1 if seen == last and status in ("queued", "building") else 0
            last = seen
            if status not in ("queued", "building", "built", "errored"):
                raise Refused("Pages 빌드 상태를 확인하지 못했다")
            if built and (not isinstance(built, str) or not re.fullmatch(r"[0-9a-f]{40}", built)):
                raise Refused("Pages 빌드 커밋이 올바르지 않다")
            if built and built not in checked:
                if self.git("cat-file", "-e", built + "^{commit}", check=False).returncode != 0:
                    self.git("fetch", "-q", "--no-tags", self.remote, built)
                checked[built] = self.git("merge-base", "--is-ancestor", commit, built, check=False).returncode == 0
            relevant = built and checked[built]
            if (relevant and status == "errored") or still >= PAGES_STALL:
                if rebuilds >= PAGES_REBUILDS:
                    if status == "errored":
                        raise PagesUnfinished("게시 커밋의 Pages 빌드 실패 — 피드 커밋은 유지된다")
                else:
                    rebuilds += 1
                    if self.pages_api("POST", "/builds").get("status") not in ("queued", "building", "built"):
                        raise Refused("Pages 빌드 재요청이 접수되지 않았다")
                    still, last = 0, None
                    if attempt < attempts:
                        wait(delay)
                    continue
            if relevant and status == "built":
                if any(not value or self.file_at(built, path) != value for path, value in expected.items()):
                    raise Refused("Pages가 빌드한 피드·매니페스트가 검증한 후보에서 바뀌었다")
                matches = True
                for path, value in expected.items():
                    url = PAGES_URL + path.removeprefix("docs/")
                    code, raw = http.get(url, headers={"Cache-Control": "no-cache"}, timeout=15)
                    matches = code == 200 and raw == value and matches
                if matches:
                    return {"state": "deployed", "commit": built, "attempts": attempt,
                            "feeds": [PAGES_URL + path.removeprefix("docs/") for path in expected]}
            if attempt < attempts:
                wait(delay)
        raise PagesUnfinished(f"Pages 배포·공개 피드 확인 {attempts}회 소진 — 피드 커밋은 유지되며 배포 완료가 아니다")

    def latest_tag(self):
        result = Runner("live").run(["gh", "api", f"repos/{SLUG}/releases/latest", "--jq", ".tag_name"], timeout=60)
        if result.ok:
            return result.out.strip() or None
        if "404" in (result.err or ""):
            return None
        raise Refused("지금 Latest 릴리스를 읽지 못했다")

    def promote_release(self):
        """피드가 정식으로 나간 뒤 릴리스도 정식으로 — prerelease 를 떼고, 더 새 정식이 없을 때만 Latest 로 올린다.
        늦게 끝난 Windows 덤·다시 돌린 실행이 더 새 버전의 Latest 를 빼앗지 않는다."""
        release = self.release_view()
        if not isinstance(release, dict) or release.get("isDraft") is not False:
            raise Refused("공개 릴리스가 아니라 정식으로 올리지 않는다")
        before = self.latest_tag()
        latest = before is None or version_tuple(before) <= version_tuple(self.tag)
        edit = Runner("live").run(["gh", "release", "edit", self.tag, "--repo", SLUG, "--prerelease=false",
                                   f"--latest={str(latest).lower()}"], timeout=60, kind="publish")
        if not edit.ok:
            raise PromoteUnfinished("피드는 정식으로 나갔지만 릴리스를 정식으로 바꾸지 못했다 — 이 job 만 다시 돌린다")
        after = self.release_view()
        if not isinstance(after, dict) or after.get("isPrerelease") is not False or (latest and self.latest_tag() != self.tag):
            raise PromoteUnfinished("정식 전환 뒤 릴리스의 prerelease·Latest 가 기대와 다르다 — 이 job 만 다시 돌린다")
        return {"tag": self.tag, "latest": latest, "previous_latest": before}


def published_preview(repo, tag, scratch, remote="origin"):
    """이미 나간 preview 버전을 다시 굽지 않고 정식으로 — main 의 preview 피드가 이 태그를 가리키는 플랫폼마다 그 항목 원문과
    릴리스 산출물을 후보로 삼는다. 검증은 Publisher 가 산출물 해시·크기·EdDSA 로 다시 한다."""
    def git(*args):
        result = subprocess.run(["git", "-c", "core.hooksPath=/dev/null", "-C", str(repo), *args], capture_output=True,
                                timeout=120, env={**os.environ, "GIT_TERMINAL_PROMPT": "0"})
        if result.returncode:
            raise Refused("승격 후보를 읽는 git 단계 실패: " + args[0])
        return result.stdout

    git("fetch", "-q", "--no-tags", remote, "refs/heads/main")
    main = git("rev-parse", "FETCH_HEAD^{commit}").decode().strip()
    git("fetch", "-q", "--no-tags", remote, "refs/tags/" + tag)
    commit = git("rev-parse", "FETCH_HEAD^{commit}").decode().strip()
    candidates = []
    for platform in ("macos", "windows"):
        relative = FEED_PATHS["preview", platform]
        raw = git("show", f"{main}:{relative}") if git("ls-tree", main, "--", relative).strip() else b""
        value = item(raw, empty=True)
        if not value or value["version"] != tag[1:]:
            continue
        name = value["url"].rsplit("/", 1)[-1]
        download = Runner("live").run(["gh", "release", "download", tag, "--repo", SLUG, "--pattern", name,
                                       "--dir", str(scratch), "--clobber"], timeout=900)
        asset = Path(scratch) / name
        if not download.ok or not asset.is_file():
            raise Refused(f"{name} 를 받지 못했다")
        legacy = LEGACY_FEED_PATHS["preview", platform][0]
        bridged = item(git("show", f"{main}:{legacy}"), empty=True) if git("ls-tree", main, "--", legacy).strip() else None
        candidates.append(Candidate(platform, raw, asset.resolve(), sha256_file(asset),
                                    bridged["signature"] if bridged and bridged["version"] == tag[1:] else ""))
    if not candidates:
        raise Refused(f"main 의 preview 피드가 {tag} 를 가리키지 않는다 — 나간 preview 버전만 정식으로 올린다")
    return commit, candidates


def main(argv=None):
    parser = argparse.ArgumentParser(description="서명된 appcast의 bounded CAS 게시")
    parser.add_argument("--repo", default=".")
    parser.add_argument("--tag", required=True)
    parser.add_argument("--channel")
    parser.add_argument("--commit")
    parser.add_argument("--mac")
    parser.add_argument("--dmg")
    parser.add_argument("--dmg-sha256")
    parser.add_argument("--mac-legacy-signature")
    parser.add_argument("--windows")
    parser.add_argument("--msi")
    parser.add_argument("--msi-sha256")
    parser.add_argument("--windows-legacy-signature")
    parser.add_argument("--attempts", type=int, default=5)
    parser.add_argument("--deploy-pages", action="store_true")
    parser.add_argument("--sign-manifest", action="store_true")
    parser.add_argument("--promote", action="store_true", help="같은 산출물을 안정 버전 피드에도 싣고 릴리스를 정식으로")
    parser.add_argument("--from-preview", action="store_true",
                        help="굽지 않고 main 의 preview 피드가 가리키는 이 태그의 산출물로 후보를 만든다(--promote 와 함께)")
    args = parser.parse_args(argv)
    held = tempfile.TemporaryDirectory(prefix="kasaterm-promote-")
    try:
        candidates = []
        if any((args.mac, args.dmg, args.dmg_sha256)):
            if not all((args.mac, args.dmg, args.dmg_sha256)):
                raise Refused("mac 피드·산출물·검증 해시가 모두 필요하다")
            candidates.append(Candidate.read("macos", args.mac, args.dmg, args.dmg_sha256, args.mac_legacy_signature))
        if any((args.windows, args.msi, args.msi_sha256)):
            if not all((args.windows, args.msi, args.msi_sha256)):
                raise Refused("Windows 피드·산출물·검증 해시가 모두 필요하다")
            candidates.append(Candidate.read("windows", args.windows, args.msi, args.msi_sha256, args.windows_legacy_signature))
        if args.from_preview:
            if candidates or not args.promote or args.channel not in (None, "preview") or args.commit:
                raise Refused("--from-preview 는 --promote 와 함께, 후보·채널·커밋 인자 없이 쓴다")
            args.channel = "preview"
            args.commit, candidates = published_preview(args.repo, args.tag, held.name)
        private, legacy = (os.environ.pop(name, None) for name in (update_manifest.KEY_ENV, update_manifest.LEGACY_KEY_ENV))
        publisher = Publisher(args.repo, args.tag, args.channel, args.commit, candidates, promote=args.promote)
        if args.sign_manifest:
            if not private:
                raise Refused(f"{update_manifest.KEY_ENV} 서명 키가 없다")
            publisher.signer = update_manifest.Signer(publisher.openssl, private)
            if legacy:
                publisher.legacy_signer = update_manifest.Signer(publisher.openssl, legacy, update_manifest.LEGACY_PUBLIC_KEY,
                                                                 update_manifest.LEGACY_KEY_ID)
        result = publisher.publish(args.attempts)
        if args.deploy_pages:
            result["pages"] = publisher.deploy_pages(result)
        if args.promote:
            result["release"] = publisher.promote_release()
        print(json.dumps(result))
    except CasExhausted as error:
        parser.exit(75, f"KASATERM_APPCAST_CAS_EXHAUSTED\n::error title=Appcast CAS retries exhausted::{error}\n")
    except PagesUnfinished as error:
        parser.exit(1, f"KASATERM_APPCAST_PAGES_UNFINISHED\n{error}\n")
    except PromoteUnfinished as error:
        parser.exit(1, f"KASATERM_APPCAST_PROMOTE_UNFINISHED\n{error}\n")
    except (Refused, OSError, ValueError, subprocess.TimeoutExpired) as error:
        parser.exit(1, f"{error}\n")
    finally:
        held.cleanup()


if __name__ == "__main__":
    main()
