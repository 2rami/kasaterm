"""Signed catalog metadata for the assets already published through appcasts."""

import argparse
import base64
from datetime import timezone
from email.utils import parsedate_to_datetime
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import xml.etree.ElementTree as ET

from tools.release import deps
from tools.release.backend import ed25519_ok
from tools.release.common import FEED_PATHS, LEGACY_FEED_PATHS, Refused
from tools.release.proc import Runner

SLUG = "2rami/kasaterm"
ROOT = "docs/kasaterm/v2"
SCHEMA = "kasa-update/1"
KEY_ID = "kasaterm-v2"
PUBLIC_KEY = "+sI4SafNEDZ5uEd/MX1w816hZUK1Ldze7Bhfnx0uiYI="
KEY_ENV = "KASA_UPDATE_MANIFEST_ED25519"
# 예전 카사런처(~0.1.7)가 읽는 목록. 예전 피드와 함께 이음 버전에서 멈춘다(docs/update-keys.md).
LEGACY_ROOT = "docs/kasaterm"
LEGACY_KEY_ID = "kasaterm-v1"
LEGACY_PUBLIC_KEY = "66fX+L2IgYIUqY3LQVpe++8D5K9ASwyraB0sN3obqrk="
LEGACY_KEY_ENV = "KASA_UPDATE_MANIFEST_LEGACY_ED25519"
SPARKLE = "{http://www.andymatuschak.org/xml-namespaces/sparkle}"
PLATFORMS = {"macos": "darwin-arm64", "windows": "windows-amd64"}


def channel_path(channel, root=ROOT):
    return f"{root}/{channel}.json"


def document(channel, artifacts):
    return {"schema": SCHEMA, "app": "kasaterm", "channel": channel, "artifacts": artifacts}


def encoded(value):
    return (json.dumps(value, sort_keys=True, separators=(",", ":")) + "\n").encode()


def b64(data):
    return base64.b64encode(data).decode("ascii")


def artifact(raw, platform, revision, sha256):
    try:
        entry = ET.fromstring(raw).find("channel/item")
        version = entry.findtext(SPARKLE + "version")
        enclosure = entry.find("enclosure")
        file = f"kasaterm-v{version}" + (".dmg" if platform == "macos" else "-windows-x86_64.msi")
        url = f"https://github.com/{SLUG}/releases/download/v{version}/{file}"
        minimum = entry.findtext(SPARKLE + "minimumSystemVersion") or {"macos": "11.0", "windows": "10.0"}[platform]
        date = parsedate_to_datetime(entry.findtext("pubDate"))
        size = int(enclosure.get("length", ""))
        signature = enclosure.get(SPARKLE + "edSignature")
        if (not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version or "")
                or not re.fullmatch(r"[0-9]+(?:\.[0-9]+){1,3}", minimum)
                or not re.fullmatch(r"[0-9a-f]{40}", revision)
                or not re.fullmatch(r"sha256:[0-9a-f]{64}", sha256)
                or size <= 0 or date.tzinfo is None or enclosure.get("url") != url
                or len(base64.b64decode(signature, validate=True)) != 64):
            raise ValueError("invalid appcast artifact")
        return {"version": version, "revision": revision, "published_at": date.astimezone(timezone.utc)
                .isoformat(timespec="seconds").replace("+00:00", "Z"),
                "file": file, "url": url, "size": size, "sha256": sha256.removeprefix("sha256:"),
                "minimum_os": minimum, "sparkle_ed25519": signature}
    except (AttributeError, ET.ParseError, TypeError, ValueError) as error:
        raise Refused(f"매니페스트용 {platform} appcast 산출물이 올바르지 않다") from error


class Signer:
    def __init__(self, openssl, private=None, public=PUBLIC_KEY, key_id=KEY_ID):
        self.openssl, self.private, self.public, self.key_id = openssl, private, public, key_id
        self.runner = Runner("local")

    def verify(self, raw, channel, scratch):
        try:
            envelope = json.loads(raw)
            if envelope["key_id"] != self.key_id:
                raise ValueError("key_id")
            payload = base64.b64decode(envelope["payload"], validate=True)
            signature = envelope["signature"]
            path = scratch / "manifest-payload"
            path.write_bytes(payload)
            if not ed25519_ok(self.runner, self.openssl, self.public, signature, path, scratch / "manifest-verify"):
                raise ValueError("signature")
            value = json.loads(payload)
            artifacts = value["artifacts"]
            if (not isinstance(artifacts, dict) or not artifacts.keys() <= set(PLATFORMS.values())
                    or value != document(channel, artifacts)):
                raise ValueError("identity")
            return artifacts
        except (KeyError, TypeError, ValueError) as error:
            raise Refused(f"{channel} 매니페스트 서명·형식·채널을 확인하지 못했다") from error

    def sign(self, channel, artifacts, scratch):
        if not self.private:
            raise Refused(f"{self.key_id} 매니페스트 서명 키가 없다")
        payload = scratch / "manifest-payload"
        payload.write_bytes(encoded(document(channel, artifacts)))
        key = scratch / "manifest-private.pem"
        fd = os.open(key, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        try:
            with os.fdopen(fd, "w") as stream:
                stream.write(self.private)
            result = subprocess.run([self.openssl, "pkeyutl", "-sign", "-inkey", str(key),
                                     "-rawin", "-in", str(payload)], capture_output=True, timeout=30)
        finally:
            key.unlink(missing_ok=True)
        if result.returncode or len(result.stdout) != 64:
            raise Refused("매니페스트 Ed25519 서명 실패")
        raw = encoded({"key_id": self.key_id, "payload": b64(payload.read_bytes()), "signature": b64(result.stdout)})
        self.verify(raw, channel, scratch)
        return raw


def preexisting(repo, channel, platform, raw):
    """Bind already published appcasts to the corresponding immutable release asset."""
    from tools.release.feed_publish import item

    value = item(raw, empty=True)
    if not value:
        return None
    tag = "v" + value["version"]
    ref = "refs/tags/" + tag
    refs = subprocess.run(["git", "-C", str(repo), "ls-remote", "origin", ref, ref + "^{}"],
                          capture_output=True, timeout=30, check=True, text=True)
    commits = {name: sha for sha, name in (line.split() for line in refs.stdout.splitlines())}
    release = subprocess.run(["gh", "api", f"repos/{SLUG}/releases/tags/{tag}"],
                             capture_output=True, timeout=30, check=True)
    data = json.loads(release.stdout)
    matches = [asset for asset in data["assets"] if asset["browser_download_url"] == value["url"]]
    # 2026-12-17 부터 preview 버전도 게시 뒤 정식이 되므로 preview 피드는 정식 릴리스를 가리킬 수 있다. 안정 버전 피드는 정식만.
    if (data["draft"] or (channel == "stable" and data["prerelease"])
            or len(matches) != 1 or matches[0]["size"] != value["length"]):
        raise Refused(f"기존 {channel} {platform} 피드와 공개 릴리스가 다르다")
    return artifact(raw, platform, commits.get(ref + "^{}", commits.get(ref, "")), matches[0].get("digest") or "")


def bootstrap(repo, signer, scratch):
    """새 열쇠의 주소를 예전 주소의 마지막 항목으로 시작한다 — 이음 버전을 내기 전에 한 번."""
    pending = {}
    for channel in ("stable", "preview"):
        paths = [channel_path(channel), *(FEED_PATHS[channel, platform] for platform in PLATFORMS)]
        if any((repo / relative).exists() for relative in paths):
            raise Refused("중앙 매니페스트가 이미 있다 — 최초 생성만 지원한다")
        artifacts = {}
        for platform, name in PLATFORMS.items():
            raw = (repo / LEGACY_FEED_PATHS[channel, platform][0]).read_bytes()
            existing = preexisting(repo, channel, platform, raw)
            if existing:
                artifacts[name] = existing
                pending[FEED_PATHS[channel, platform]] = raw
        if not artifacts:
            raise Refused(f"기존 {channel} 피드에서 이관할 자산이 없다")
        pending[channel_path(channel)] = signer.sign(channel, artifacts, scratch)
    for relative, raw in pending.items():
        dest = repo / relative
        dest.parent.mkdir(parents=True, exist_ok=True)
        with dest.open("xb") as stream:
            stream.write(raw)


def signing_tool():
    tool = deps.find_openssl(Runner("local"))
    if not tool["path"]:
        raise Refused(tool["why"])
    return tool["path"]


def main():
    parser = argparse.ArgumentParser(description="예전 주소의 공개 피드에서 새 주소의 피드와 서명된 매니페스트를 로컬에 생성")
    parser.add_argument("--bootstrap", action="store_true", required=True)
    parser.add_argument("--repo", type=Path, default=Path("."))
    args = parser.parse_args()
    try:
        private = os.environ.pop(KEY_ENV, None)
        signer = Signer(signing_tool(), private)
        with tempfile.TemporaryDirectory(prefix="kasa-update-manifest-") as directory:
            bootstrap(args.repo, signer, Path(directory))
    except (OSError, Refused, ValueError, subprocess.SubprocessError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
