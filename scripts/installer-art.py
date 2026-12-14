#!/usr/bin/env python3
"""설치 화면 그림(Windows MSI 의 Banner·Dialog, 맥 DMG 배경)을 앱 겉모습으로 다시 그린다.

결과는 레포에 넣는다 — 빌드는 그림을 읽기만 한다. 아이콘(assets/AppIcon.png)이나 색을 바꾸면 이 맥에서 다시 돌린다:

    python3 scripts/installer-art.py

색은 DESIGN.md 클린 블루(바탕 #F5FAFE→#EAF3FC, 글자 #15294A, 강조 #2F6FD4). DMG 는 design.md 다음 방향인 「비에 젖은 유리」 —
하늘색 바탕·유리 판(호박색은 앱 아이콘의 우산이 맡는다). 글꼴은 macOS 의 Apple SD Gothic Neo.
"""
from pathlib import Path
import subprocess
import tempfile

from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent.parent
ICON = ROOT / "assets" / "AppIcon.png"
WIX = ROOT / "app" / "kasaterm" / "wix"
DMG = ROOT / "assets" / "dmg"
FONT = "/System/Library/Fonts/AppleSDGothicNeo.ttc"

INK = (21, 41, 74)
MUTE = (74, 99, 143)
ACCENT = (47, 111, 212)
ACCENT_2 = (74, 144, 226)
WASH = (234, 243, 252)
PAPER = (245, 250, 254)
LINE = (214, 230, 245)


def font(size, weight="Bold"):
    index = {"Regular": 0, "Medium": 2, "SemiBold": 4, "Bold": 6}[weight]
    return ImageFont.truetype(FONT, size, index=index)


def vertical(size, top, bottom):
    w, h = size
    img = Image.new("RGB", size, top)
    px = img.load()
    for y in range(h):
        t = y / max(h - 1, 1)
        c = tuple(round(a + (b - a) * t) for a, b in zip(top, bottom))
        for x in range(w):
            px[x, y] = c
    return img


def icon(side):
    """앱 아이콘(흰 둥근 판 위 우산 든 아이) — 투명 테두리를 걷어 판이 칸을 채우게."""
    src = Image.open(ICON).convert("RGBA")
    return src.crop(src.getbbox()).resize((side, side), Image.LANCZOS)


def shadow_under(canvas, box, radius, blur, alpha):
    layer = Image.new("RGBA", canvas.size, (0, 0, 0, 0))
    ImageDraw.Draw(layer).rounded_rectangle(box, radius, fill=(21, 41, 74, alpha))
    canvas.alpha_composite(layer.filter(ImageFilter.GaussianBlur(blur)))


def spaced(draw, xy, text, fnt, fill, tracking):
    x, y = xy
    for ch in text:
        draw.text((x, y), ch, font=fnt, fill=fill)
        x += draw.textlength(ch, font=fnt) + tracking
    return x


def spaced_width(draw, text, fnt, tracking):
    return sum(draw.textlength(ch, font=fnt) for ch in text) + tracking * (len(text) - 1)


def umbrella(draw, cx, cy, r, color, width):
    """하단바·웹 QR 과 같은 우산(Lucide 모양)을 선으로."""
    draw.arc((cx - r, cy - r, cx + r, cy + r), 180, 360, fill=color, width=width)
    draw.line((cx - r, cy, cx + r, cy), fill=color, width=width)
    draw.line((cx, cy - r - width, cx, cy - r + width), fill=color, width=width)
    draw.line((cx, cy, cx, cy + r * 0.62), fill=color, width=width)
    hook = r * 0.32
    draw.arc((cx, cy + r * 0.62 - hook, cx + hook * 2, cy + r * 0.62 + hook), 0, 180, fill=color, width=width)


# Windows 대화상자 바탕색(COLOR_BTNFACE). 끝 화면의 「바로 열기」 체크 상자는 투명하게 못 그려 이 색 사각형으로 뜬다 —
# 그림 오른쪽을 같은 색으로 두어야 흰 바탕 위에 회색 상자가 떠 보이지 않는다.
DIALOG_FACE = (240, 240, 240)


def dialog():
    """WixUI 환영·끝 화면 바탕(493×312). 왼쪽 164px 만 그림 자리 — 오른쪽에는 설치기가 검은 글자와 끝 화면 체크 상자를 얹는다."""
    w, h, panel = 493, 312, 164
    img = Image.new("RGBA", (w, h), (*DIALOG_FACE, 255))
    left = vertical((panel, h), ACCENT, ACCENT_2)
    # 판 아래 큰 우산 — 강조색보다 한 단계 밝은 선이라 물러나 보인다. 왼쪽 판 안에서만 그린다.
    umbrella(ImageDraw.Draw(left), panel - 30, h - 30, 58, (88, 146, 224), 5)
    img.paste(left, (0, 0))
    side = 92
    x, y = (panel - side) // 2, 62
    shadow_under(img, (x, y + 6, x + side, y + side + 6), 24, 8, 70)
    img.alpha_composite(icon(side), (x, y))
    d = ImageDraw.Draw(img)
    name = font(15)
    nw = spaced_width(d, "KASATERM", name, 1.6)
    spaced(d, ((panel - nw) / 2, y + side + 22), "KASATERM", name, (255, 255, 255), 1.6)
    sub = font(11, "Medium")
    tw = d.textlength("작업 OS", font=sub)
    d.text(((panel - tw) / 2, y + side + 45), "작업 OS", font=sub, fill=(222, 234, 250))
    d.line((panel, 0, panel, h), fill=LINE, width=1)
    return img.convert("RGB")


def banner():
    """WixUI 진행 화면 머리(493×58). 왼쪽에 설치기가 검은 제목을 쓰니 밝게 두고, 오른쪽 끝에 아이콘."""
    w, h = 493, 58
    img = Image.new("RGBA", (w, h), (255, 255, 255, 255))
    grad = Image.new("RGB", (w, h))
    px = grad.load()
    for x in range(w):
        t = max(0.0, (x - 200) / (w - 200))
        c = tuple(round(a + (b - a) * t) for a, b in zip((255, 255, 255), WASH))
        for y in range(h):
            px[x, y] = c
    img.paste(grad, (0, 0))
    side = 40
    x, y = w - side - 12, (h - side) // 2
    shadow_under(img, (x, y + 3, x + side, y + side + 3), 10, 4, 50)
    img.alpha_composite(icon(side), (x, y))
    return img.convert("RGB")


def screen_glow(img, center, radius, color, strength):
    """번진 빛 한 점을 스크린 합성으로 얹는다 — 알파로 섞으면 하늘색과 호박색이 회색으로 탁해진다."""
    layer = Image.new("RGB", img.size, (0, 0, 0))
    cx, cy = center
    tint = tuple(round(c * strength) for c in color)
    ImageDraw.Draw(layer).ellipse((cx - radius, cy - radius, cx + radius, cy + radius), fill=tint)
    lit = ImageChops.screen(img.convert("RGB"), layer.filter(ImageFilter.GaussianBlur(radius * 0.5)))
    return lit.convert("RGBA")


DMG_W, DMG_H, DMG_ICON = 660, 400, 128
DMG_SLOTS = ((170, 215), (490, 215))
# 다크 모드 Finder 는 아이콘 이름을 흰 글씨로, 라이트 모드는 검은 글씨로 쓴다. 이름 자리의 밝기(상대 휘도)를 0.18 근처에 두면
# 둘 다 4.5:1 언저리로 읽힌다 — 예전 밝은 바탕은 다크 모드에서 흰 이름이 사라졌다.
DMG_TOP, DMG_BOTTOM = (62, 104, 176), (56, 96, 166)


def dmg_background(scale):
    """DMG 창(660×400) 바탕 — 비에 젖은 유리. 두 칸 판 위에 앱·Applications(아이콘 128, 자리는 DMG_SLOTS).
    아래 30px 은 Finder 제목줄 높이에 따라 잘릴 수 있어 그림 없이 바탕만 둔다."""
    s = scale
    w, h = DMG_W * s, DMG_H * s
    img = vertical((w, h), DMG_TOP, DMG_BOTTOM).convert("RGBA")
    img = screen_glow(img, (40 * s, -20 * s), 170 * s, (150, 196, 244), 0.14)
    d = ImageDraw.Draw(img)
    mark = 24 * s
    mx, my = 28 * s, 22 * s
    d.rounded_rectangle((mx, my, mx + mark, my + mark), 7 * s, fill=(255, 255, 255, 235))
    umbrella(d, mx + mark / 2, my + mark * 0.52, 7 * s, ACCENT, max(2, round(1.6 * s)))
    spaced(d, (mx + mark + 9 * s, my + 3 * s), "KASATERM", font(13 * s), (255, 255, 255), 1.4 * s)
    title = font(20 * s)
    msg = "Applications 폴더로 끌어다 놓으면 설치돼요"
    tw = d.textlength(msg, font=title)
    d.text(((w - tw) / 2, 52 * s), msg, font=title, fill=(255, 255, 255))
    hint = font(12 * s, "Medium")
    sub = "설치한 뒤에는 이 창을 닫고 디스크를 꺼내도 돼요"
    hw = d.textlength(sub, font=hint)
    d.text(((w - hw) / 2, 81 * s), sub, font=hint, fill=(232, 241, 252))
    panels = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    shade = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    pd, sd = ImageDraw.Draw(panels), ImageDraw.Draw(shade)
    half_w, top, bottom = 126, 108, 346
    for cx, _ in DMG_SLOTS:
        box = ((cx - half_w) * s, top * s, (cx + half_w) * s, bottom * s)
        sd.rounded_rectangle((box[0], box[1] + 8 * s, box[2], box[3] + 8 * s), 26 * s, fill=(16, 38, 80, 60))
        pd.rounded_rectangle(box, 26 * s, fill=(255, 255, 255, 50), outline=(255, 255, 255, 120), width=max(1, round(1.2 * s)))
    img.alpha_composite(shade.filter(ImageFilter.GaussianBlur(12 * s)))
    img.alpha_composite(panels)
    d = ImageDraw.Draw(img)
    y = DMG_SLOTS[0][1] * s
    x0, x1 = 312 * s, 348 * s
    head = 9 * s
    arrow = dict(fill=(255, 255, 255, 235), width=round(3.4 * s))
    d.line((x0, y, x1, y), **arrow)
    d.line((x1 - head, y - head, x1, y), **arrow)
    d.line((x1 - head, y + head, x1, y), **arrow)
    for px, py in ((x0, y), (x1, y), (x1 - head, y - head), (x1 - head, y + head)):
        r = 1.7 * s
        d.ellipse((px - r, py - r, px + r, py + r), fill=(255, 255, 255, 235))
    return img.convert("RGB")


def main():
    WIX.mkdir(parents=True, exist_ok=True)
    DMG.mkdir(parents=True, exist_ok=True)
    dialog().save(WIX / "Dialog.bmp")
    banner().save(WIX / "Banner.bmp")
    with tempfile.TemporaryDirectory() as tmp:
        one, two = Path(tmp) / "background.png", Path(tmp) / "background@2x.png"
        dmg_background(1).save(one)
        dmg_background(2).save(two)
        subprocess.run(["tiffutil", "-cathidpicheck", str(one), str(two), "-out", str(DMG / "background.tiff")],
                       check=True, capture_output=True)


if __name__ == "__main__":
    main()
