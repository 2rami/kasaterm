"""굽기 자리 — 공증에 낼 버전의 Rust 바이너리를 ssh 로 닿는 맥(맥북)에서 굽고, 번들·서명·공증은 controller(미니)가 한다.

미니는 계획마다 일꾼 하나로 release 를 구워 굽기만 40분을 넘겼다(2026-12-10 0.2.312, 「빌드 하루종일 걸려? 맥북이나 여기서 해」).
원격은 그 기기 전용 사본(`~/.local/share/kasaterm-build`)과 이어 쓰는 target 에서 바뀐 크레이트만 다시 굽는다. 자리 고르기는
검사(verify_hosts)와 같다 — controller 보다 일꾼을 더 낼 수 있는 원격만, 사람의 맥북은 전원에 꽂혀 있고 디스크가 넉넉할 때만.

바이너리는 버전 커밋 그대로여야 한다. 버전 커밋은 controller 의 격리 워크트리에만 있으므로 git bundle 로 보내고, 레포가 무시하는
Cargo.lock 도 controller 의 것을 보내 `--locked` 로 같은 의존성 버전을 굽는다. 원격은 HEAD 가 그 버전 커밋이고 트리가 깨끗할 때만
굽고 바이너리 sha256 을 적는다. controller 는 받아 온 바이너리를 그 목록과 맞춘 뒤 build-app.sh 에 `KASATERM_PREBUILT_BINDIR` 로
넘긴다. 원격이 닿지 않거나 준비·굽기가 실패하면 예전처럼 controller 에서 굽는다 — 굽기 실패는 controller 에서 다시 드러난다.
"""

import hashlib
from pathlib import Path

from tools.release import verify_hosts as vh
from tools.release.common import Pending, Refused

ROOT = ".local/share/kasaterm-build"
RECORD = "build-remote.json"
# build-app.sh 가 번들에 넣는 것만 받아 온다. 굽는 꾸러미는 build-app.sh 와 같아야 한다.
BINS = ("kasaterm", "kasaterm-cli", "kasa-acp", "kasaterm-screen")
PACKAGES = ("kasaterm", "kasa-socket", "kasa-gateway", "kasa-device", "kasa-serve", "kasa-acp", "kasaterm-screen")
UPLOADS = ("bump.bundle", "Cargo.lock")
SCP = ("scp", "-q", "-o", "BatchMode=yes", "-o", "ConnectTimeout=8")
# 사람이 쓰는 맥북은 늘 부하가 10 안팎이라(2026-12-10 실측 14코어에 5분 부하 10.7) 검사 규칙으로는 일꾼 하나뿐이다. 굽기는
# nice 10 이라 사람 일에 밀리므로, 전원·디스크가 되면 메모리가 허락하는 만큼 이만큼은 쓴다.
BUILD_MIN_JOBS = 4

JOB = vh.SWEEP + r"""
set -u
commit=$1 bump=$2 jobs=$3 toolchain=$4
shift 4
root="$HOME/@ROOT@"
run="$root/run"
export PATH="$HOME/.cargo/bin:$HOME/.local/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"
setup() { printf '%s\n' "$1" > "$run/why"; printf 'setup\n' > "$run/exit"; exit 0; }
git lfs version >/dev/null 2>&1 || setup "git-lfs 가 없다"
command -v rustup >/dev/null 2>&1 || setup "rustup 이 없다"
if [ ! -d "$root/repo/.git" ]; then
  rm -rf "${root:?}/repo"
  git clone -q --filter=blob:none --no-checkout "@REPO@" "$root/repo" || setup "clone 실패"
fi
cd "$root/repo" || setup "사본이 없다"
git lfs install --local >/dev/null 2>&1 || setup "git lfs install 실패"
git fetch -q --filter=blob:none origin "$commit" || setup "계획 커밋을 못 받았다"
git fetch -q "$run/bump.bundle" HEAD || setup "버전 커밋 묶음을 못 풀었다"
[ "$(git rev-parse FETCH_HEAD)" = "$bump" ] || setup "묶음이 버전 커밋이 아니다"
git show "$bump:.lfsconfig" > "$run/lfsconfig" 2>/dev/null && url=$(git config -f "$run/lfsconfig" lfs.url) \
  && git config lfs.url "$url" || setup "LFS 주소를 못 읽었다"
git checkout -q -f --detach "$bump" || setup "checkout 실패"
git clean -ffdxq
[ "$(git rev-parse HEAD)" = "$bump" ] || setup "HEAD 가 버전 커밋이 아니다"
[ -z "$(git status --porcelain)" ] || setup "사본이 깨끗하지 않다"
cp "$run/Cargo.lock" Cargo.lock || setup "Cargo.lock 을 못 놓았다"
rustup toolchain list | grep -q "^$toolchain-" || rustup toolchain install --no-self-update --profile minimal "$toolchain" >/dev/null 2>&1
rustup toolchain list | grep -q "^$toolchain-" || setup "rust $toolchain 을 못 깔았다"
printf '%s\n' "$bump" > "$run/head"
sweep "$bump"
CARGO_TARGET_DIR="$root/target" CARGO_BUILD_JOBS="$jobs" \
  nice -n 10 cargo "+$toolchain" build --locked --release "$@" --bins > "$run/build.log" 2>&1
code=$?
if [ "$code" = 0 ]; then
  mkdir -p "$run/bin"
  for name in @BINS@; do
    cp "$root/target/release/$name" "$run/bin/$name" || { code=1; break; }
    printf '%s=%s\n' "$name" "$(shasum -a 256 "$run/bin/$name" | awk '{print $1}')" >> "$run/sums"
  done
fi
printf '%s\n' "$code" > "$run/exit"
""".replace("@REPO@", vh.REPO_URL).replace("@ROOT@", ROOT).replace("@BINS@", " ".join(BINS))

# 한 기기에 굽기 자리는 하나다. 다른 계획의 굽기가 남아 있으면 그 계획은 이미 버려진 것이라 멈추고 비운다.
PREPARE = r"""
set -u
plan=$1 bump=$2
root="$HOME/@ROOT@"
run="$root/run"
mkdir -p "$root"
pid=$(cat "$run/pid" 2>/dev/null || true)
if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then
  kill -TERM -- "-$pid" 2>/dev/null
  i=0; while kill -0 "$pid" 2>/dev/null && [ $i -lt 20 ]; do sleep 1; i=$((i+1)); done
  kill -KILL -- "-$pid" 2>/dev/null
fi
rm -rf "${root:?}/run"
mkdir -p "$run"
printf '%s\n' "$plan" > "$run/plan"
printf '%s\n' "$bump" > "$run/bump"
echo "state=prepared"
""".replace("@ROOT@", ROOT)

LAUNCH = r"""
set -u
plan=$1 commit=$2 bump=$3
shift 3
root="$HOME/@ROOT@"
run="$root/run"
[ "$(cat "$run/plan" 2>/dev/null)" = "$plan" ] && [ "$(cat "$run/bump" 2>/dev/null)" = "$bump" ] || { echo "state=lost"; exit 0; }
[ -s "$run/bump.bundle" ] && [ -s "$run/Cargo.lock" ] || { echo "state=lost"; exit 0; }
cat > "$run/job.sh" <<'KASATERM_JOB'
@JOB@
KASATERM_JOB
nohup perl -e 'setpgrp(0, 0); exec @ARGV' sh "$run/job.sh" "$commit" "$bump" "$@" </dev/null >"$run/job.log" 2>&1 &
printf '%s\n' "$!" > "$run/pid"
echo "state=started"
""".replace("@ROOT@", ROOT).replace("@JOB@", JOB.strip())

STATUS = r"""
run="$HOME/@ROOT@/run"
[ -f "$run/plan" ] || { echo "state=missing"; exit 0; }
echo "plan=$(cat "$run/plan")"
echo "bump=$(cat "$run/bump")"
[ -f "$run/head" ] && echo "head=$(cat "$run/head")"
if [ -f "$run/exit" ]; then
  echo "exit=$(cat "$run/exit")"
  [ -f "$run/why" ] && echo "why=$(head -n 1 "$run/why")"
  [ -f "$run/sums" ] && sed 's/^/sum./' "$run/sums"
  [ -f "$run/build.log" ] && tail -n 30 "$run/build.log" | sed 's/^/log=/'
elif [ -f "$run/pid" ] && kill -0 "$(cat "$run/pid")" 2>/dev/null; then
  echo "state=running"
else
  echo "state=dead"
fi
# 마지막 [ -f 로그 ] 가 거짓이면(준비 실패라 로그가 없을 때) 종료 코드 1 이 되어 controller 가 「닿지 않음」으로 읽는다.
exit 0
""".replace("@ROOT@", ROOT)


def _memory_jobs(facts):
    try:
        return int(int(facts["mem"]) * int(facts["free_pct"]) / 100 / 2**30 // vh.GB_PER_JOB)
    except (KeyError, ValueError):
        return 0


def choose(runner, hosts, fixed=None):
    """{"host": None(controller)|이름, "jobs", "seen"}. 검사와 같이 재되, 원격이 controller 만큼만 낼 수 있어도 원격이다 — 원격 사본은
    자리가 고정돼 바뀐 크레이트만 다시 굽고, controller 는 계획마다 새 워크트리라 워크스페이스 크레이트를 처음부터 굽는다."""
    r = runner.run(["sh", "-c", vh.PROBE], timeout=20)
    jobs, why = vh.capacity(vh.parse(r.out) if r.ok else {}, personal=False)
    if fixed:
        jobs, why = fixed, "CARGO_BUILD_JOBS 로 고정"
    jobs = max(1, jobs)
    seen = [{"host": "controller", "jobs": jobs, "why": why}]
    best = {"host": None, "jobs": jobs}
    for host in hosts:
        r = runner.run([*vh.SSH, host, vh.remote_command(vh.PROBE)], timeout=30)
        if not r.ok:
            seen.append({"host": host, "jobs": 0, "why": "닿지 않는다"})
            continue
        facts = vh.parse(r.out)
        cap, why = vh.capacity(facts, personal=True)
        if why.startswith("코어"):
            cap = max(cap, min(BUILD_MIN_JOBS, _memory_jobs(facts)))
        seen.append({"host": host, "jobs": cap, "why": why})
        if cap > 0 and (cap > best["jobs"] or (best["host"] is None and cap == best["jobs"])):
            best = {"host": host, "jobs": cap}
    return {**best, "seen": seen}


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def place(runner, workdir, wt, plan, bump, git, cargo, hosts=None, fixed=None, clock=vh.now_ms, timeout_ms=5400 * 1000):
    """{"bindir", "evidence"} — 원격이 구운 바이너리를 받아 왔다. None — controller 에서 굽는다(까닭은 기록에 남는다).
    원격이 굽는 중이면 Pending."""
    hosts = vh.configured_hosts() if hosts is None else hosts
    workdir = Path(workdir)
    path = workdir / RECORD
    record = vh._load(path) or {}
    if record.get("bump") != bump:
        record = {}
    if record.get("fallback"):
        return None
    if record.get("done"):
        bindir = Path(record["done"]["bindir"])
        if all((bindir / n).is_file() and sha256(bindir / n) == record["done"]["sums"].get(n) for n in BINS):
            return {"bindir": str(bindir), "evidence": record["done"]}
        record = {}
    if record.get("host"):
        outcome = _poll(runner, workdir, path, record, plan, bump, clock, timeout_ms)
        if outcome is not None or fallback_reason(workdir):
            return outcome
        record = {}
    choice = choose(runner, hosts, fixed)
    host = choice["host"]
    if not host:
        return _fallback(path, bump, "controller 만큼 일꾼을 낼 원격이 없다", choice)
    version = vh.toolchain(runner, cargo)
    if not version:
        return _fallback(path, bump, "controller 의 rust 버전을 못 읽었다", choice)
    lock = Path(wt) / "Cargo.lock"
    if not lock.is_file():
        return _fallback(path, bump, "controller 의 Cargo.lock 이 없다", choice)
    upload = workdir / "build-upload"
    upload.mkdir(parents=True, exist_ok=True)
    bundle = git("bundle", "create", str(upload / "bump.bundle"), "HEAD", f"^{plan['commit']}", cwd=wt)
    if not bundle.ok:
        return _fallback(path, bump, "버전 커밋 묶음을 못 만들었다", choice)
    (upload / "Cargo.lock").write_bytes(lock.read_bytes())
    prepared = runner.run([*vh.SSH, host, vh.remote_command(PREPARE, plan["plan_id"], bump)], timeout=60)
    if not prepared.ok or vh.parse(prepared.out).get("state") != "prepared":
        return _fallback(path, bump, f"{host} 에 굽기 자리를 못 만들었다", choice)
    sent = runner.run([*SCP, *[str(upload / n) for n in UPLOADS], f"{host}:{ROOT}/run/"], timeout=120)
    if not sent.ok:
        return _fallback(path, bump, f"{host} 에 버전 커밋을 못 보냈다", choice)
    started = runner.run([*vh.SSH, host, vh.remote_command(LAUNCH, plan["plan_id"], plan["commit"], bump,
                                                           str(choice["jobs"]), version,
                                                           *[a for p in PACKAGES for a in ("-p", p)])], timeout=60)
    if not started.ok or vh.parse(started.out).get("state") != "started":
        return _fallback(path, bump, f"{host} 에서 굽기를 못 띄웠다", choice)
    vh._save(path, {"host": host, "jobs": choice["jobs"], "toolchain": version, "bump": bump, "started_ms": clock(),
                    "seen_ms": clock(), "choice": choice})
    raise Pending(f"{host} 에서 굽기 시작(일꾼 {choice['jobs']})")


def fallback_reason(workdir):
    return (vh._load(Path(workdir) / RECORD) or {}).get("fallback")


def _fallback(path, bump, why, choice=None):
    vh._save(path, {"bump": bump, "fallback": why, "choice": choice})
    return None


def _poll(runner, workdir, path, record, plan, bump, clock, timeout_ms):
    """받은 바이너리면 그 자리. None 이면 controller 로 넘겼거나(기록에 fallback) 원격 굽기가 사라져 새로 고른다."""
    host = record["host"]
    r = runner.run([*vh.SSH, host, vh.remote_command(STATUS)], timeout=30)
    if not r.ok:
        if clock() - record["seen_ms"] > vh.UNREACHABLE_GRACE_MS:
            return _fallback(path, bump, f"{host} 에 {vh.UNREACHABLE_GRACE_MS // 60000}분 닿지 않았다", record.get("choice"))
        raise Pending(f"{host} 굽기를 확인하지 못했다 — 다음 tick 에 다시 본다")
    record["seen_ms"] = clock()
    vh._save(path, record)
    st = vh.parse(r.out)
    if st.get("plan") != plan["plan_id"] or st.get("bump") != bump or st.get("state") in ("missing", "dead"):
        return None
    minutes = (clock() - record["started_ms"]) // 60000
    if "exit" not in st:
        if clock() - record["started_ms"] > timeout_ms:
            return _fallback(path, bump, f"{host} 굽기 시간 초과({minutes}분)", record.get("choice"))
        raise Pending(f"{host} 에서 굽는 중(일꾼 {record['jobs']}) · {minutes}분째")
    if st["exit"] == "setup":
        return _fallback(path, bump, f"{host} 준비 실패 — {st.get('why') or '까닭 없음'}", record.get("choice"))
    if st["exit"] != "0" or st.get("head") != bump:
        tail = " / ".join(st.get("log", [])[-3:])
        return _fallback(path, bump, f"{host} 굽기 실패 — {tail}", record.get("choice"))
    sums = {n: st.get(f"sum.{n}", "") for n in BINS}
    bindir = Path(workdir) / "prebuilt"
    bindir.mkdir(parents=True, exist_ok=True)
    for name in BINS:
        target = bindir / name
        got = runner.run([*SCP, f"{host}:{ROOT}/run/bin/{name}", str(target)], timeout=300)
        if not got.ok or not target.is_file():
            raise Pending(f"{host} 에서 {name} 을 받아 오지 못했다 — 다음 tick 에 다시")
        if sha256(target) != sums[name]:
            target.unlink()
            raise Refused(f"{host} 에서 받은 {name} 의 해시가 원격 기록과 다르다")
        target.chmod(0o755)
    evidence = {"host": host, "jobs": record["jobs"], "toolchain": record["toolchain"], "minutes": minutes,
                "bindir": str(bindir), "sums": sums, "seen": (record.get("choice") or {}).get("seen")}
    vh._save(path, {**record, "done": evidence})
    return {"bindir": str(bindir), "evidence": evidence}
