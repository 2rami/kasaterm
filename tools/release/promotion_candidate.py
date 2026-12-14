"""Read-only eligibility check for promoting a preview release."""

import argparse
from datetime import datetime, timedelta, timezone
import json
import os
from pathlib import Path
import sys
import tempfile

from tools.release.common import FEED_PATHS, Refused, version_tuple
from tools.release.update_manifest import (KEY_ENV, PLATFORMS, Signer, appcast_path, artifact,
                                           channel_path, signing_tool)

OBSERVATION = timedelta(days=7)
DEVICES_PER_PLATFORM = 2


def utc(value):
    stamp = datetime.fromisoformat(value.replace("Z", "+00:00"))
    if stamp.utcoffset() != timedelta(0):
        raise ValueError("timestamp must be UTC")
    return stamp


def platform_reasons(platform, artifact, observations, now):
    try:
        published = utc(artifact["published_at"])
        if published + OBSERVATION > now:
            return [f"{platform}: 게시 후 7일이 지나지 않았다"]
        if (observations["revision"], observations["sha256"]) != (artifact["revision"], artifact["sha256"]):
            return [f"{platform}: 관측한 자산과 공개 preview 자산이 다르다"]
        start = utc(observations["observed_from"])
        end = utc(observations["observed_through"])
        if start < published or end > now or end - start < OBSERVATION:
            return [f"{platform}: 게시 후 7일간의 관측 기록이 필요하다"]
        devices = set()
        reasons = []
        for device in observations["devices"]:
            name = device["id"]
            if not isinstance(name, str) or not name.strip():
                raise ValueError("device id")
            use = utc(device["last_used_at"])
            counts = [device[key] for key in ("launches", "crashes", "install_failures")]
            if any(type(count) is not int or count < 0 for count in counts) or not start <= use <= end:
                raise ValueError("observation")
            if counts[1] or counts[2]:
                reasons.append(f"{platform}: 크래시 또는 설치 실패가 기록돼 있다")
            if counts[0]:
                devices.add(name.strip())
        if len(devices) < DEVICES_PER_PLATFORM:
            reasons.append(f"{platform}: 실제 사용한 서로 다른 기기 {DEVICES_PER_PLATFORM}대가 필요하다")
        return reasons
    except (AttributeError, KeyError, TypeError, ValueError):
        return [f"{platform}: 유효한 관측 기록이 필요하다"]


def evaluate(preview, stable, evidence, now):
    required = set(PLATFORMS.values())
    if set(preview) != required:
        return ["macOS와 Windows의 preview 자산이 모두 필요하다"]
    releases = {(asset["version"], asset["revision"]) for asset in preview.values()}
    if len(releases) != 1:
        return ["macOS와 Windows가 같은 preview 태그에 모일 때까지 대기"]
    observations = evidence.get("platforms") or {}
    reasons = []
    for platform in sorted(required):
        artifact = preview[platform]
        current = stable.get(platform)
        if current and version_tuple(artifact["version"]) <= version_tuple(current["version"]):
            reasons.append(f"{platform}: preview가 정식보다 새 버전이어야 한다")
        reasons.extend(platform_reasons(platform, artifact, observations.get(platform), now))
    return reasons


def prepare(preview, directory, source, signer, scratch):
    files = {}
    for platform, name in PLATFORMS.items():
        expected = preview[name]
        raw = (source / appcast_path("preview", platform)).read_bytes()
        if artifact(raw, platform, expected["revision"], "sha256:" + expected["sha256"]) != expected:
            raise Refused(f"{platform} XML과 서명된 preview 매니페스트가 다르다")
        files[FEED_PATHS["stable", platform]] = raw
        files[appcast_path("stable", platform)] = raw
    files[channel_path("stable")] = signer.sign("stable", preview, scratch)
    directory.mkdir()
    for relative, raw in files.items():
        target = directory / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(raw)


def main():
    parser = argparse.ArgumentParser(description="기록과 서명된 피드로 정식 승격 후보 판정")
    parser.add_argument("--preview", type=Path, required=True)
    parser.add_argument("--stable", type=Path, required=True)
    parser.add_argument("--evidence", type=Path, required=True)
    parser.add_argument("--prepare-dir", type=Path, help="검토용 정식 피드와 매니페스트를 새 폴더에 생성")
    parser.add_argument("--repo", type=Path, default=Path("."), help="preview XML이 있는 체크아웃")
    args = parser.parse_args()
    try:
        signer = Signer(signing_tool(), os.environ.get(KEY_ENV))
        with tempfile.TemporaryDirectory(prefix="kasa-promotion-") as directory:
            scratch = Path(directory)
            preview = signer.verify(args.preview.read_bytes(), "preview", scratch)
            stable = signer.verify(args.stable.read_bytes(), "stable", scratch)
            evidence = json.loads(args.evidence.read_bytes())
            reasons = evaluate(preview, stable, evidence, datetime.now(timezone.utc))
            if reasons:
                print(json.dumps({"state": "waiting", "reasons": reasons}, ensure_ascii=False))
                return 2
            if args.prepare_dir:
                prepare(preview, args.prepare_dir, args.repo, signer, scratch)
        print(json.dumps({"state": "candidate", "approval_required": True, "artifacts": preview}, ensure_ascii=False))
        return 0
    except (AttributeError, KeyError, OSError, Refused, TypeError, ValueError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    sys.exit(main())
