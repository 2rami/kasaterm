#!/usr/bin/env python3
"""Build the static KASA homepage and legal pages with Python-Markdown."""

from hashlib import sha256
from html import escape
from pathlib import Path
import shutil
import sys

from markdown import Markdown

SOURCE = Path(__file__).resolve().parent
ORIGIN = "https://kasa.page"
LAUNCHER_URL = "https://github.com/2rami/kasalauncher/releases/latest"
# Names and one-line descriptions follow the KasaLauncher catalog (kasalauncher/catalog/catalog.json).
# Icons are the original app character art; the hero pair is mobile/assets/original/umbrella-pair.png.
APPS = (
    {"id": "kasaterm", "name": "KasaTerm", "ko": "카사텀", "tint": "#E3F1FA", "ring": "#19B7F2",
     "platforms": ("macOS", "Windows"), "url": "https://github.com/2rami/kasaterm", "action": "github",
     "line": ("AI 에이전트와 함께 쓰는 터미널", "A terminal you share with AI agents")},
    {"id": "kasaterm-mobile", "name": "Mobile", "ko": "카사텀 모바일", "tint": "#E9EEFB", "ring": "#8EA8EE",
     "platforms": ("iOS",), "url": "https://github.com/2rami/kasaterm/blob/main/docs/ios-adhoc-install.md", "action": "iphone",
     "line": ("폰에서 데스크톱 작업을 확인하고 승인하는 앱", "View and approve desktop work from your phone")},
    {"id": "kasa-browser", "name": "Browser", "ko": "카사브라우저", "tint": "#E2F5EA", "ring": "#6FD39B",
     "platforms": ("macOS", "Windows"), "url": "#launcher", "action": "launcher",
     "line": ("에이전트와 같이 쓰는 브라우저", "A browser you share with agents")},
    {"id": "kasadesk", "name": "Desk", "ko": "카사데스크", "tint": "#EEE8F8", "ring": "#B79BE6",
     "platforms": ("macOS", "Windows"), "url": "#launcher", "action": "launcher",
     "line": ("다른 기기 화면을 보는 뷰어", "View another device's screen")},
    {"id": "kasalite", "name": "Lite", "ko": "카사라이트", "tint": "#E8EEF6", "ring": "#9DB4D8", "tile": True,
     "platforms": ("macOS", "Windows"), "url": "#launcher", "action": "launcher",
     "line": ("터미널만 남긴 가벼운 카사텀", "KasaTerm, just the terminal")},
    {"id": "kasa-studio", "name": "Studio", "ko": "카사스튜디오", "tint": "#FCE6EC", "ring": "#FF7FA0", "tile": True,
     "platforms": ("macOS", "Windows"), "url": "#launcher", "action": "launcher",
     "line": ("Live2D 방송 작업실", "Live2D streaming studio")},
    {"id": "kasarig", "name": "Rig", "ko": "카사리그", "tint": "#F8E2E4", "ring": "#D9566B",
     "platforms": ("macOS", "Windows"), "url": "#launcher", "action": "launcher",
     "line": ("Live2D 리그를 살펴보고 고치는 작업실", "Inspect and correct Live2D rigs")},
)
# Rain streak positions are fixed so every build produces the same page.
RAIN = tuple(((ix * 37 + 11) % 100, (ix * 53) % 17 / 10, 0.9 + (ix * 29) % 7 / 10, 0.25 + (ix * 13) % 5 / 10) for ix in range(34))
LANGUAGES = {
    "ko": {
        "terms": "이용약관",
        "privacy": "개인정보처리방침",
        "home": "KASA",
        "account_label": "카사 계정",
        "apps": "카사 앱",
        "navigation": "주 메뉴",
        "contents": "이 문서에서",
        "skip": "본문으로 건너뛰기",
        "menu": "메뉴",
        "art": "우산을 함께 쓰는 카사의 츠유와 아메",
        "launcher_line": "카사 앱을 설치하고 업데이트를 관리하는 런처",
        "get_launcher": "런처 받기",
        "get_mac": "macOS용 받기",
        "get_windows": "Windows용 받기",
        "actions": {"github": "GitHub에서 보기", "iphone": "iPhone 설치 안내", "launcher": "런처로 설치"},
        "film": "카사 앱 소개 영상",
        "watch": "소리 켜고 처음부터 보기",
        "lang_ix": 0,
    },
    "en": {
        "terms": "Terms of Service",
        "privacy": "Privacy Policy",
        "home": "KASA",
        "account_label": "KASA Account",
        "apps": "KASA apps",
        "navigation": "Main menu",
        "contents": "On this page",
        "skip": "Skip to content",
        "menu": "Menu",
        "art": "KASA characters Tsuyu and Ame sharing an umbrella",
        "launcher_line": "Install KASA apps and manage their updates",
        "get_launcher": "Get the launcher",
        "get_mac": "Download for macOS",
        "get_windows": "Download for Windows",
        "actions": {"github": "View on GitHub", "iphone": "iPhone install guide", "launcher": "Install with the launcher"},
        "film": "KASA apps film",
        "watch": "Watch with sound",
        "lang_ix": 1,
    },
}


def route(language, page):
    prefix = "en/" if language == "en" else ""
    return "/" + prefix + (f"{page}/" if page != "home" else "")


def home_content(labels):
    ix = labels["lang_ix"]
    rain = "".join(
        f'<i style="--x:{x}%;--d:{delay}s;--t:{speed}s;--o:{opacity}"></i>' for x, delay, speed, opacity in RAIN
    )
    rows = []
    for app in APPS:
        platforms = "".join(f"<li>{name}</li>" for name in app["platforms"])
        local_name = f'<span class="ap-ko">{app["ko"]}</span>' if ix == 0 else ""
        tile = " is-tile" if app.get("tile") else ""
        rows.append(f"""        <li class="ap-row" style="--tint:{app['tint']};--ring:{app['ring']}">
          <a class="ap-link" href="{app['url']}">
            <span class="ap-icon{tile}" aria-hidden="true"><img src="/assets/apps/{app['id']}.webp" width="256" height="256" alt="" loading="lazy"></span>
            <span class="ap-name"><span class="slant">{app['name']}</span></span>
            <span class="ap-meta">
              <span class="ap-line">{local_name}{app['line'][ix]}</span>
              <ul class="ap-os" aria-label="OS">{platforms}</ul>
              <span class="ap-go">{labels['actions'][app['action']]}<svg viewBox="0 0 16 16" aria-hidden="true"><path d="M3 13 13 3M6 3h7v7"/></svg></span>
            </span>
          </a>
        </li>""")
    rows_html = "\n".join(rows)
    return f"""  <section class="hr" id="top">
      <h1 class="sr-only">KASA</h1>
      <div class="hr-rain" aria-hidden="true">{rain}</div>
      <img class="hr-pair" src="/assets/kasa-pair.webp" width="880" height="971" alt="{labels['art']}" fetchpriority="high">
      <p class="hr-word" aria-hidden="true"><span>K</span><span>A</span><span>S</span><span>A</span></p>
      <a class="hr-get" href="#launcher"><span>{labels['get_launcher']}</span><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 2v11M3 8l5 5 5-5"/></svg></a>
    </section>
    <section class="fm" id="film" aria-labelledby="film-title">
      <div class="fm-head">
        <h2 class="fm-title" id="film-title"><span class="slant">Film</span><span class="sr-only"> · {labels['film']}</span></h2>
        <a class="fm-play" href="/assets/film/kasa.mp4"><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M5 3v10l8-5z"/></svg>{labels['watch']}</a>
      </div>
      <div class="fm-frame">
        <video class="fm-video" muted loop playsinline preload="none" width="1280" height="720" poster="/assets/film/kasa-poster.webp" aria-label="{labels['film']}">
          <source src="/assets/film/kasa-loop.mp4" type="video/mp4">
        </video>
      </div>
    </section>
    <section class="ap" id="apps" aria-labelledby="apps-title">
      <h2 class="ap-title" id="apps-title"><span class="slant">Apps</span><span class="ap-sub">{labels['apps']}</span></h2>
      <ol class="ap-list">
{rows_html}
      </ol>
    </section>
    <section class="ln" id="launcher" aria-labelledby="launcher-title">
      <div class="ln-card" aria-hidden="true"><img src="/assets/apps/kasalauncher.webp" width="256" height="256" alt=""></div>
      <div class="ln-copy">
        <h2 id="launcher-title"><span class="slant">KasaLauncher</span></h2>
        <p>{labels['launcher_line']}</p>
        <div class="ln-get">
          <a href="{LAUNCHER_URL}"><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 2v9M4 7l4 4 4-4M2.5 14h11"/></svg>{labels['get_mac']}</a>
          <a href="{LAUNCHER_URL}"><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 2v9M4 7l4 4 4-4M2.5 14h11"/></svg>{labels['get_windows']}</a>
        </div>
      </div>
    </section>"""


def legal_content(content, labels):
    markdown = Markdown(extensions=["tables", "toc"])
    article = markdown.convert(content)
    headings = [child for heading in markdown.toc_tokens for child in heading["children"]]
    links = "\n".join(
        f'        <li><a href="#{escape(heading["id"], quote=True)}">{escape(heading["name"])}</a></li>'
        for heading in headings
    )
    return f"""  <div class="document">
    <article class="document-copy">{article}</article>
    <nav class="contents" aria-label="{labels['contents']}">
      <p>{labels['contents']}</p>
      <ul>
{links}
      </ul>
    </nav>
  </div>"""


def write_page(output, language, page, content, stylesheet, script):
    path = route(language, page)
    terms = route(language, "terms")
    privacy = route(language, "privacy")
    alternate = "en" if language == "ko" else "ko"
    alt_label = "English" if language == "ko" else "한국어"
    labels = LANGUAGES[language]
    home = page == "home"
    title = labels[page] if home else f"{labels[page]} · KASA"
    body_class = ' class="landing"' if home else ' class="paper"'
    script_tag = f'<script src="{script}" defer></script>' if home else ""
    language_link = f'<a class="language" lang="{alternate}" hreflang="{alternate}" href="{route(alternate, page)}">{alt_label}</a>'
    terms_current = ' aria-current="page"' if page == "terms" else ""
    privacy_current = ' aria-current="page"' if page == "privacy" else ""
    legal_links = (
        f'<a href="{terms}"{terms_current}>{labels["terms"]}</a> '
        f'<a href="{privacy}"{privacy_current}>{labels["privacy"]}</a>'
    )
    apps_link = "#apps" if home else f"{route(language, 'home')}#apps"
    header = f"""<header class="top-bar">
    <a class="top-brand" href="{route(language, 'home')}"><span class="slant">KASA</span></a>
    <p class="top-meta">{labels['apps']} · {labels['account_label']}</p>
    <nav class="top-links" aria-label="{labels['navigation']}">
      <a class="top-link" href="{apps_link}"><span class="slant">Apps</span></a>
      <details class="top-nav">
        <summary class="top-link" aria-label="{labels['menu']}"><span class="slant">Menu</span> +</summary>
        <div class="top-menu">{legal_links}{language_link}</div>
      </details>
    </nav>
  </header>"""
    destination = output / path.lstrip("/") / "index.html"
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_text(f"""<!doctype html>
<html lang="{language}">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{title}</title>
  <meta name="theme-color" content="#FBFAF6">
  <meta property="og:title" content="{title}">
  <meta property="og:image" content="{ORIGIN}/assets/og.png">
  <link rel="icon" type="image/png" href="/assets/kasa-landing-icon.png">
  <link rel="stylesheet" href="{stylesheet}">
  <link rel="canonical" href="{ORIGIN}{path}">
  <link rel="alternate" hreflang="ko" href="{ORIGIN}{route('ko', page)}">
  <link rel="alternate" hreflang="en" href="{ORIGIN}{route('en', page)}">
  {script_tag}
</head>
<body{body_class}>
  <a class="skip-link" href="#main">{labels['skip']}</a>
  {header}
  <main id="main">
{content}
  </main>
  <footer class="site-footer">
    <a class="ft-word" href="{route(language, 'home')}"><span class="slant">KASA</span></a>
    <div class="footer-links">{legal_links}{language_link}<a href="https://github.com/2rami">GitHub</a></div>
  </footer>
</body>
</html>
""", encoding="utf-8")


def main(output):
    css = (SOURCE / "site.css").read_bytes() + b"\n" + (SOURCE / "landing.css").read_bytes()
    js = (SOURCE / "landing.js").read_bytes()
    stylesheet = f"/assets/site-{sha256(css).hexdigest()[:12]}.css"
    script = f"/assets/landing-{sha256(js).hexdigest()[:12]}.js"
    shutil.copytree(SOURCE / "assets", output / "assets", dirs_exist_ok=True)
    # Older cached pages still point to the original stylesheet URL.
    (output / "site.css").write_bytes(css)
    (output / stylesheet.lstrip("/")).write_bytes(css)
    (output / script.lstrip("/")).write_bytes(js)
    for language, labels in LANGUAGES.items():
        write_page(output, language, "home", home_content(labels), stylesheet, script)
        for page in ("terms", "privacy"):
            content = (SOURCE / f"{page}.{language}.md").read_text(encoding="utf-8")
            write_page(output, language, page, legal_content(content, labels), stylesheet, script)
    (output / "404.html").write_text(
        '<!doctype html><html lang="ko"><meta charset="utf-8">'
        '<meta name="viewport" content="width=device-width, initial-scale=1">'
        f'<title>페이지를 찾을 수 없습니다 · KASA</title><link rel="stylesheet" href="{stylesheet}">'
        '<main class="error-page"><h1>페이지를 찾을 수 없습니다</h1>'
        '<p><a href="/">KASA</a></p></main></html>',
        encoding="utf-8",
    )


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit(f"Usage: {Path(sys.argv[0]).name} OUTPUT_DIR")
    main(Path(sys.argv[1]))
