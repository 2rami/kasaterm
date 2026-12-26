import hashlib
import json
import os
import re
from pathlib import Path
import subprocess
import tempfile

CHANNEL_MANIFEST = ".github/release-channel.json"
CHANNEL_SCHEMA = "kasaterm-release-channel/1"
PAGES_URL = "https://2rami.github.io/kasaterm/"
# 채널마다 플랫폼 피드가 따로다. preview 게시는 앞의 둘(안정 버전 피드)을 어떤 길로도 바꾸지 않는다.
FEED_PATHS = {(channel, platform): f"docs/kasaterm/v2/{channel}/{platform}.xml"
              for channel in ("stable", "preview") for platform in ("macos", "windows")}
MAC_FEED, WIN_FEED, PREVIEW_FEED, WIN_PREVIEW_FEED = (PAGES_URL + path.removeprefix("docs/") for path in FEED_PATHS.values())
# 이음 버전 전까지의 앱은 예전 열쇠를 믿고 이 주소를 읽는다. 새 열쇠를 처음 실은 이음 버전에서 멈춘다(docs/update-keys.md).
LEGACY_ED_PUBLIC_KEY = "E4tFAb2UND+0QhgTSv2pFYKIC3ReT/dLia20KHfZxKw="
LEGACY_PREVIEW_FEED, LEGACY_MAC_FEED = PAGES_URL + "appcast-preview.xml", PAGES_URL + "appcast.xml"
LEGACY_FEED_PATHS = {("stable", "macos"): ("docs/appcast.xml", "docs/kasaterm/stable/macos.xml"),
                     ("stable", "windows"): ("docs/appcast-win.xml", "docs/kasaterm/stable/windows.xml"),
                     ("preview", "macos"): ("docs/appcast-preview.xml", "docs/kasaterm/preview/macos.xml"),
                     ("preview", "windows"): ("docs/appcast-win-preview.xml", "docs/kasaterm/preview/windows.xml")}


class Refused(Exception):
    """단계를 움직이지 않은 까닭 — 사람에게 그대로 보인다."""


class Pending(Exception):
    """아직 차례가 아니다(CI 가 도는 중, 피드가 아직 안 올라옴). 실패가 아니고, 다시 돌리면 이어서 본다."""


def version_tuple(text):
    m = re.fullmatch(r"v?(\d+)\.(\d+)\.(\d+)", (text or "").strip())
    return tuple(int(x) for x in m.groups()) if m else None


def version_text(parts):
    return ".".join(str(x) for x in parts)


def sha256_bytes(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return "sha256:" + h.hexdigest()


def save_json_atomic(path, document):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = None
    try:
        with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", dir=path.parent,
                                         prefix=f".{path.name}.", delete=False) as output:
            temporary = Path(output.name)
            os.fchmod(output.fileno(), 0o600)
            json.dump(document, output, ensure_ascii=False, indent=2)
            output.flush()
            os.fsync(output.fileno())
        os.replace(temporary, path)
    finally:
        if temporary is not None:
            temporary.unlink(missing_ok=True)


def fetch_feed(http, src, allow_missing=False):
    """피드 원문 bytes. 파일 경로도 받는다(검사·로컬 확인용). 못 읽으면 None."""
    if not src:
        return None
    if re.match(r"https?://", src):
        status, raw = http.get(src, timeout=15)
        return raw if status == 200 else (b"" if allow_missing and status == 404 else None)
    try:
        return Path(src).read_bytes()
    except FileNotFoundError:
        return b"" if allow_missing else None
    except OSError:
        return None


def feed_item(xml):
    """appcast 의 최신 항목 — CI 는 한 건만 싣는다(release.yml). 속성 순서는 mac·win 이 다르다."""
    text = xml.decode(errors="replace") if isinstance(xml, bytes) else (xml or "")
    ver = re.search(r"<sparkle:version>([^<]+)</sparkle:version>", text)
    enc = re.search(r"<enclosure\b([^>]*)/?>", text, re.S)
    attrs = dict(re.findall(r'([\w:]+)="([^"]*)"', enc.group(1))) if enc else {}
    length = attrs.get("length", "")
    return {"version": ver.group(1).strip() if ver else None, "url": attrs.get("url"),
            "length": int(length) if length.isdigit() else None, "signature": attrs.get("sparkle:edSignature")}


def feed_fingerprint(http, mac, win=None):
    sources = {"macos": fetch_feed(http, mac, allow_missing=win is None)}
    if win is not None:
        sources["windows"] = fetch_feed(http, win)
    if any(raw is None for raw in sources.values()):
        return None, None, None
    digest = sha256_bytes(json.dumps({key: sha256_bytes(raw) for key, raw in sources.items()}, sort_keys=True).encode())
    return digest, feed_item(sources["macos"])["version"], feed_item(sources.get("windows"))["version"]


def channel_manifest(channel, tag, source_commit, platforms=None, promote=False):
    manifest = {"schema": CHANNEL_SCHEMA, "channel": channel, "tag": tag,
                "source_commit": source_commit, "platforms": ["macos", "windows"] if platforms is None else platforms}
    if promote:
        manifest["promote"] = True
    validate_channel_manifest(manifest, tag, source_commit)
    return manifest


def promotes(manifest):
    """자동 줄의 preview 태그가 검증·게시를 마친 같은 산출물을 정식(안정 버전 피드·Latest)으로도 내는가(2026-12-17 결정).
    표식은 태그 커밋에 박혀 그 태그의 모든 실행(태그 push·Windows 덤·마무리)이 같은 답을 본다. 표식 없는 옛 태그는 preview 만이다."""
    return isinstance(manifest, dict) and manifest.get("promote") is True


def validate_channel_manifest(manifest, tag, source_commit):
    if not re.fullmatch(r"v\d+\.\d+\.\d+", tag or ""):
        raise Refused("릴리스 태그는 vX.Y.Z 여야 한다")
    if manifest is None:
        return "stable", ["macos", "windows"]
    keys = {"schema", "channel", "tag", "source_commit", "platforms"}
    if not isinstance(manifest, dict) or set(manifest) not in (keys, keys | {"promote"}):
        raise Refused("release channel manifest 형식이 다르다")
    if manifest["schema"] != CHANNEL_SCHEMA or manifest["channel"] not in ("stable", "preview"):
        raise Refused("release channel manifest 채널·schema가 다르다")
    if "promote" in manifest and (manifest["promote"] is not True or manifest["channel"] != "preview"):
        raise Refused("정식 승격 표식은 preview 태그에만 true 로 붙는다")
    if manifest["tag"] != tag or manifest["source_commit"] != source_commit or not re.fullmatch(r"[0-9a-f]{40}", source_commit or ""):
        raise Refused("release channel manifest가 태그·버전 커밋의 부모와 다르다")
    platforms = manifest["platforms"]
    if platforms not in (["macos"], ["macos", "windows"]):
        raise Refused("release channel manifest 플랫폼은 macos 또는 macos+windows 다")
    return manifest["channel"], platforms


def ci_release_context(repo, tag, requested_platforms="both"):
    """preview 의 Windows 는 태그 실행에서 굽지 않는다 — mac 피드가 나간 뒤 같은 태그의 `windows` 실행이 따로 굽고 게시한다.
    Windows 굽기가 느리거나 실패해도 mac preview 와 그 실행을 기다리는 controller 가 늦거나 막히지 않게 한다."""
    repo = Path(repo)
    if requested_platforms not in ("both", "macos", "windows"):
        raise Refused("모르는 릴리스 플랫폼")
    commit = subprocess.check_output(["git", "-C", str(repo), "rev-parse", "HEAD"], text=True).strip()
    channel, platforms, manifest = "stable", ["macos", "windows"], None
    if tag:
        cargo = re.search(r'^version = "([^"]+)"', (repo / "Cargo.toml").read_text(), re.M)
        if not cargo or "v" + cargo.group(1) != tag or not re.fullmatch(r"v\d+\.\d+\.\d+", tag):
            raise Refused("태그와 Cargo.toml 버전이 다르다")
        manifest_path = repo / CHANNEL_MANIFEST
        if manifest_path.exists():
            try:
                manifest = json.loads(manifest_path.read_text())
            except (OSError, ValueError) as error:
                raise Refused("release channel manifest를 읽지 못했다") from error
            parent = subprocess.check_output(["git", "-C", str(repo), "rev-parse", "HEAD^"], text=True).strip()
            channel, platforms = validate_channel_manifest(manifest, tag, parent)
    windows = "windows" in platforms
    if requested_platforms == "windows":
        if channel != "preview" or not windows or not tag:
            raise Refused("Windows 만 따로 도는 실행은 Windows 를 싣는 preview 태그뿐이다 — 안정 버전은 두 피드를 함께 낸다")
        effective = "windows"
    elif channel == "preview":
        effective = "macos"
    else:
        effective = "macos" if platforms == ["macos"] or requested_platforms == "macos" else "both"
    return {"channel": channel, "platforms": effective, "commit": commit,
            "prerelease": "true" if channel == "preview" else "false",
            "promote": "true" if promotes(manifest) else "false",
            "windows_followup": "true" if channel == "preview" and windows and requested_platforms != "windows" else "false"}


def main(argv=None):
    import argparse
    parser = argparse.ArgumentParser(description="릴리스 manifest 로컬 검증")
    sub = parser.add_subparsers(dest="command", required=True)
    context = sub.add_parser("ci-context")
    context.add_argument("--repo", default=".")
    context.add_argument("--tag", default="")
    context.add_argument("--platforms", default="both")
    args = parser.parse_args(argv)
    try:
        for key, value in ci_release_context(args.repo, args.tag, args.platforms).items():
            print(f"{key}={value}")
    except (Refused, OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
