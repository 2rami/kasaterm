#!/usr/bin/env python3
"""이 맥에서 서명을 끝낸 폰 앱을 집 컴퓨터의 관문에 놓는다(docs/home-gateway.md) — adhoc.sh 가 부른다: adhoc_home.py <버전 폴더> <토큰>

놓기 전에 등록된 기기가 서명에 다 들었는지 본다. 빠진 기기에서는 설치가 말없이 실패한다."""
import hashlib
import os
import pathlib
import plistlib
import re
import subprocess
import sys
import zipfile

HOME = os.environ.get("KASA_GATEWAY_HOME", "개인맥북")
CTL = ["sudo", "-n", "/usr/local/kasa-gateway/bin/ctl"]
FILES = ["kasaterm.ipa", "meta.json", "entitlements.plist"]
UDID = re.compile(r"\b(?:[0-9A-Fa-f]{8}-[0-9A-Fa-f]{16}|[0-9a-f]{40})\b")

def signed_devices(ipa):
    with zipfile.ZipFile(ipa) as z:
        name = next(n for n in z.namelist() if re.fullmatch(r"Payload/[^/]+\.app/embedded\.mobileprovision", n))
        profile = subprocess.run(["security", "cms", "-D"], input=z.read(name), capture_output=True, check=True).stdout
    return set(plistlib.loads(profile).get("ProvisionedDevices", []))


def main(out, token):
    out = pathlib.Path(out)
    ipa = out / FILES[0]
    listed = subprocess.run([sys.executable, str(pathlib.Path(__file__).with_name("asc.py")), "devices"], capture_output=True, text=True, check=True).stdout
    # 워치는 짝지은 아이폰으로 깔려 이 앱의 프로파일에 들 까닭이 없다.
    known = {udid for line in listed.splitlines() if re.search(r"\b(?:IPHONE|IPAD|IPOD)\b", line) for udid in UDID.findall(line)}
    inside = signed_devices(ipa)
    missing = known - inside
    print(f"서명에 든 기기 {len(inside)}대 · 등록된 기기 {len(known)}대")
    if not inside or missing:
        sys.exit(f"등록된 기기 {len(missing)}대가 서명에 없다 — 다시 구워 달라")
    place = ["kasaterm-cli", "sh", HOME, "--", *CTL, "install-app", token, hashlib.sha256(ipa.read_bytes()).hexdigest()]
    with subprocess.Popen(["tar", "-C", str(out), "-cf", "-", *FILES], stdout=subprocess.PIPE, env={**os.environ, "COPYFILE_DISABLE": "1"}) as tar:
        subprocess.run(place, stdin=tar.stdout, check=True)
    if tar.returncode:
        sys.exit("올릴 묶음을 못 만들었다")


if __name__ == "__main__":
    main(*sys.argv[1:3])
