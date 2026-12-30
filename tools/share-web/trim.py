#!/usr/bin/env python3
"""링크로 보기의 웹 결과물을 폰이 받을 만큼으로 줄인다.

Flutter 웹은 적힌 글꼴을 첫 화면 전에 모두 받는다. 앱에 싣는 글꼴 20MB 를 그대로 두면 이동망에서 첫 화면이 수십 초 걸린다.
글자를 빼면 네모로 보이므로 한글 음절은 다 두고, 터미널이 안 쓰는 아이콘·한자·손질 정보만 덜어 낸다.
"""

import json
import re
import sys
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from fontTools import subset

ASCII = range(0x20, 0x250)
SYMBOLS = [*range(0x2000, 0x2070), *range(0x20A0, 0x20D0), *range(0x2100, 0x2400), *range(0x2460, 0x2C00), *range(0x2E00, 0x2E80)]
GREEK_CYRILLIC = range(0x370, 0x530)
POWERLINE = range(0xE0A0, 0xE0D5)
HANGUL = [*range(0x1100, 0x1200), *range(0x3000, 0x3100), *range(0x3130, 0x3190), *range(0x3200, 0x3400), *range(0xAC00, 0xD7A4), *range(0xFF00, 0xFFF0)]

KEEP = {
    "JetBrainsMonoNerdFontMono-Regular.ttf": [*ASCII, *GREEK_CYRILLIC, *SYMBOLS, *POWERLINE],
    "JetBrainsMonoNerdFontMono-Bold.ttf": [*ASCII, *GREEK_CYRILLIC, *SYMBOLS, *POWERLINE],
    "D2CodingLigatureNerdFontMono-Regular.ttf": [*HANGUL, *SYMBOLS],
    "STIXTwoMath.otf": SYMBOLS,
}
# 한글 굵은 글꼴 하나가 6MB 다. 폰 화면에서는 보통 굵기로 그려도 읽는 데 지장이 없다.
DROP = {"D2CodingLigatureNerdFontMono-Bold.ttf"}


def shrink(path: Path, codes) -> None:
    options = subset.Options(hinting=False, desubroutinize=False, layout_features=["*"], name_IDs=[0, 1, 2, 13, 14], notdef_outline=True)
    font = subset.load_font(str(path), options)
    cutter = subset.Subsetter(options)
    cutter.populate(unicodes=codes)
    cutter.subset(font)
    subset.save_font(font, str(path), options)


# 싣지 않은 글자(이모지·한자·기호)를 만나면 Flutter 는 구글에서 글꼴 조각을 받는다. 폰이 무엇을 보는지 바깥에 묻지 않게 조각을
# 우리 쪽에 둔다 — 그 글자가 나올 때만 받는다. 자리는 `mobile/web/flutter_bootstrap.js` 의 fontFallbackBaseUrl 이다.
# 자리가 비면 Flutter 가 같은 조각을 쉬지 않고 다시 물어(한 글자에 수백 번) 고를 만한 한자 글꼴을 다 둔다.
FALLBACK = "fallback-fonts"
FAMILIES = "roboto|notocoloremoji|notosanssymbols2?|notosansmath|notosanskr|notosanssc|notosanshk|notosansjp"


def mirror(web: Path, cache: Path) -> None:
    names = sorted(set(re.findall(rf'"((?:{FAMILIES})/[\w./-]+)"', (web / "main.dart.js").read_text())))
    if len(names) < 100:
        raise SystemExit(f"글꼴 조각 목록을 못 찾았어요({len(names)}개) — Flutter 가 적는 모양이 바뀌었는지 보세요")

    def fetch(name: str) -> None:
        held = cache / name
        if not held.exists():
            held.parent.mkdir(parents=True, exist_ok=True)
            with urllib.request.urlopen(f"https://fonts.gstatic.com/s/{name}", timeout=30) as answer:
                body = answer.read()
            if body[:4] not in (b"wOF2", b"\0\1\0\0", b"OTTO"):
                raise SystemExit(f"글꼴이 아닌 것을 받았어요: {name}")
            held.write_bytes(body)
        to = web / FALLBACK / name
        to.parent.mkdir(parents=True, exist_ok=True)
        to.write_bytes(held.read_bytes())

    with ThreadPoolExecutor(8) as pool:
        list(pool.map(fetch, names))


def main(web: Path, cache: Path) -> None:
    before = size(web)
    fonts = web / "assets/assets/fonts"
    for name, codes in KEEP.items():
        shrink(fonts / name, codes)
    manifest = web / "assets/FontManifest.json"
    families = json.loads(manifest.read_text())
    for family in families:
        family["fonts"] = [font for font in family["fonts"] if Path(font["asset"]).name not in DROP]
    manifest.write_text(json.dumps(families, ensure_ascii=False))
    for name in DROP:
        (fonts / name).unlink()
    for pattern in ("canvaskit/**/*.symbols", "canvaskit/skwasm*", "canvaskit/wimp*"):
        for path in web.glob(pattern):
            path.unlink()
    mirror(web, cache)
    print(f"웹 결과물 {before / 1e6:.0f}MB → {size(web) / 1e6:.0f}MB(글꼴 조각 {size(web / FALLBACK) / 1e6:.0f}MB 는 그 글자가 나올 때만)")
    for path in sorted(fonts.iterdir()):
        print(f"  {path.name} {path.stat().st_size / 1e3:.0f}KB")


def size(folder: Path) -> int:
    return sum(path.stat().st_size for path in folder.rglob("*") if path.is_file())


if __name__ == "__main__":
    main(Path(sys.argv[1]), Path(sys.argv[2]))
