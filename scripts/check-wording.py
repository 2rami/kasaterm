#!/usr/bin/env python3
"""버전을 「판」이라 부른 글을 찾는다. 화면의 네모난 판·글자판·판정 같은 다른 뜻은 건드리지 않는다.

    python3 scripts/check-wording.py   # 있으면 자리를 나열하고 1로 끝난다
"""

import re
import subprocess
import sys

LEAD = "새|옛|이전|최신|구|신|안정|미리보기|설치|릴리스|배포"
WORD = re.compile(rf"(?<![가-힣])(?:{LEAD}) ?판(?![단넬정매독별결례권자소서])|<판>|(?<![가-힣])판 번호")
# 찾는 낱말을 스스로 적는 파일과, 실제 터미널 출력을 그대로 옮긴 시험 재료.
SKIP = {"scripts/check-wording.py", "skills/kasapane/references/develop.md", "crates/kasa-screen/src/reflow.rs"}


def main():
    out = subprocess.run(["git", "grep", "-nI", "판", "--", ".", ":!*.lock"], capture_output=True, encoding="utf-8").stdout
    hits = []
    for line in out.splitlines():
        path, number, text = line.split(":", 2)
        found = WORD.search(text)
        if found and path not in SKIP:
            hits.append(f"  - {path}:{number} 「{found.group(0)}」")
    for hit in hits:
        print(hit, file=sys.stderr)
    if hits:
        print(f"「판」 대신 「버전」으로 쓴다 — {len(hits)}곳", file=sys.stderr)
        return 1
    print("표현 검사 통과")
    return 0


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")
    sys.exit(main())
