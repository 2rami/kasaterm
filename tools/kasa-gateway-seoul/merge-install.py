"""미니에서 가져온 설치 버전에 서울에만 있는 버전을 합친다. 인자: 지금 폴더, 새 폴더.

「지금 버전」 표시(latest…)는 더 늦게 올라온 쪽을 남긴다."""
import json
import pathlib
import shutil
import sys

now, new = map(pathlib.Path, sys.argv[1:3])


def uploaded(root, mark):
    try:
        return json.loads((root / (root / mark).read_text().strip() / "meta.json").read_text())["uploaded"]
    except (OSError, ValueError, KeyError):
        return 0


newer = [m.name for m in now.glob("latest*") if uploaded(now, m.name) > uploaded(new, m.name)]
for version in now.iterdir():
    if version.is_dir() and not version.name.startswith(".up-") and not (new / version.name).exists():
        shutil.copytree(version, new / version.name)
for mark in newer:
    shutil.copy2(now / mark, new / mark)
