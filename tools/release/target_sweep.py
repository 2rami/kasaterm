"""격리 cargo target 의 옛 산출물 거두기.

tick 들은 빌드 시간을 줄이려고 `<state>/target` 하나를 같이 쓴다. 버전마다 워크스페이스 버전이 올라가 우리 크레이트는 매번
새 해시로 다시 구워지고, 옛 해시는 다시 읽히지 않는데도 남는다 — 맥미니에서 하루 2GB 남짓씩 늘어 11GB 가 됐다
(2026-12-17, 데이터 볼륨 여유 7GB). 이 볼륨은 파일을 읽어도 atime 이 안 바뀌어서 `cargo sweep --time` 처럼 「마지막으로
쓴 때」를 볼 수 없다. 그래서 워크스페이스 크레이트만, 만든 때(mtime)가 `DAYS` 보다 오래된 해시를 거둔다. 바깥 크레이트는
오래돼도 매 굽기에 그대로 쓰이므로 건드리지 않는다. 기준 시각은 지금이 아니라 target 안에서 가장 새 산출물이라, 며칠
굽지 않아도 캐시를 비우지 않는다. tick 끝에 붙고 그 tick 의 결과를 바꾸지 않는다. 다음 tick 은 그 뒤에야 뜨므로 굽는 중에는
돌지 않는다.
"""

import re
import shutil
import tomllib

from tools.release import policy
from tools.release.common import Refused

DAYS = 1
UNIT = re.compile(r"(.+)-([0-9a-f]{16})")
HASHED = re.compile(r"-([0-9a-f]{16})(?=[.-]|$)")
OUTPUTS = ("deps", "build", "examples", "incremental")


def workspace_names(checkout):
    manifest = checkout / "Cargo.toml"
    if not manifest.is_file():
        return set()
    names = set()
    for member in tomllib.loads(manifest.read_text()).get("workspace", {}).get("members", []):
        for path in checkout.glob(member):
            package = path / "Cargo.toml"
            if package.is_file():
                name = tomllib.loads(package.read_text()).get("package", {}).get("name")
                if name:
                    names.add(name)
    return names


def stale_hashes(fingerprints, members, days=DAYS):
    units = []
    for unit in fingerprints.iterdir():
        match = UNIT.fullmatch(unit.name)
        if match and unit.is_dir() and not unit.is_symlink():
            built = max((f.stat().st_mtime for f in unit.iterdir() if f.is_file()), default=0.0)
            units.append((match.group(1), match.group(2), built))
    newest = max((built for _, _, built in units), default=0.0)
    aged = [name in members and newest - built > days * 86400 for name, _, built in units]
    old = {u[1] for u, a in zip(units, aged) if a}
    return old - {u[1] for u, a in zip(units, aged) if not a}


def _size(path):
    if path.is_symlink() or not path.is_dir():
        return path.lstat().st_blocks * 512
    return sum(f.lstat().st_blocks * 512 for f in path.rglob("*") if f.is_symlink() or not f.is_dir())


def sweep(state_dir, days=DAYS):
    root = policy.private_dir(state_dir)
    target = root / "target"
    if not target.is_dir() or target.is_symlink():
        return {}
    members = workspace_names(root / "checkout")
    gone = 0
    freed = 0
    for fingerprints in sorted(target.glob("*/.fingerprint")) + sorted(target.glob("*/*/.fingerprint")):
        profile = fingerprints.parent
        if fingerprints.is_symlink() or profile.is_symlink() or target.resolve() not in profile.resolve().parents:
            continue
        old = stale_hashes(fingerprints, members, days)
        if not old:
            continue
        doomed = [fingerprints / u.name for u in fingerprints.iterdir() if (m := UNIT.fullmatch(u.name)) and m.group(2) in old]
        for name in OUTPUTS:
            folder = profile / name
            if folder.is_dir() and not folder.is_symlink():
                doomed += [p for p in folder.iterdir() if (m := HASHED.search(p.name)) and m.group(1) in old]
        for path in doomed:
            freed += _size(path)
            if path.is_dir() and not path.is_symlink():
                shutil.rmtree(path, ignore_errors=True)
            else:
                path.unlink(missing_ok=True)
        gone += len(old)
    return {"units": gone, "freed_mb": freed // 2**20} if gone else {}


def sweep_quietly(state_dir):
    """tick 끝에 붙인다 — 거두기에 실패해도 그 tick 의 출시 결과는 그대로다."""
    try:
        return sweep(state_dir)
    except (OSError, ValueError, Refused) as error:
        return {"error": str(error)}
