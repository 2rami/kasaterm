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
PRODUCTS = (
    ("KasaTerm", "terminal", "/assets/terminal.webp", 768, 589, "https://github.com/2rami/kasaterm"),
    ("KASA Mobile", "mobile", "/assets/mobile-screen.webp", 390, 520, "https://github.com/2rami/kasaterm/blob/main/docs/ios-adhoc-install.md"),
    ("KasaLauncher", "launcher", "/assets/launcher-screen.webp", 640, 1203, "https://github.com/2rami/kasalauncher/releases/latest"),
)
ICON_SVG = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"'
SUN = ICON_SVG + ' data-sun><circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/></svg>'
MOON = ICON_SVG + ' data-moon hidden><path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z"/></svg>'
ARROW_UP_RIGHT = ICON_SVG + '><path d="M7 17L17 7M9 7h8v8"/></svg>'
LANGUAGES = {
    "ko": {
        "terms": "이용약관",
        "privacy": "개인정보처리방침",
        "home": "KASA",
        "account_label": "카사 계정",
        "account": "데스크톱의 작업을 폰에서 확인하고, 런처에서 카사 앱을 관리하세요.",
        "apps": "카사 앱",
        "navigation": "주 메뉴",
        "contents": "이 문서에서",
        "skip": "본문으로 건너뛰기",
        "previous": "이전 페이지",
        "next": "다음 페이지",
        "theme": "테마 전환",
        "sections": "홈페이지 섹션",
        "art": "빗속에서 우산을 함께 쓰는 카사의 츠유와 아메",
        "products": (
            ("터미널과 코딩 에이전트 작업을 한곳에서 관리하는 데스크톱 앱", "GitHub에서 보기"),
            ("폰에서 데스크톱의 작업을 확인하고 승인하는 모바일 앱", "iPhone 설치 안내"),
            ("카사 앱을 설치하고 연결된 기기의 업데이트를 관리하는 런처", "런처 다운로드"),
        ),
    },
    "en": {
        "terms": "Terms of Service",
        "privacy": "Privacy Policy",
        "home": "KASA",
        "account_label": "KASA Account",
        "account": "Follow your desktop work on your phone and manage your KASA apps from the launcher.",
        "apps": "KASA apps",
        "navigation": "Main menu",
        "contents": "On this page",
        "skip": "Skip to content",
        "previous": "Previous page",
        "next": "Next page",
        "theme": "Switch theme",
        "sections": "Homepage sections",
        "art": "KASA characters Tsuyu and Ame sharing an umbrella in the rain",
        "products": (
            ("A desktop terminal for managing sessions and coding agents", "View on GitHub"),
            ("View and approve work on your desktop from your phone", "iPhone installation guide"),
            ("Install KASA apps and manage updates across connected devices", "Download KasaLauncher"),
        ),
    },
}


def route(language, page):
    prefix = "en/" if language == "en" else ""
    return "/" + prefix + (f"{page}/" if page != "home" else "")


def home_content(labels):
    cards = []
    for (name, product, image, width, height, url), (description, action) in zip(PRODUCTS, labels["products"]):
        cards.append(f"""          <a class="proj reveal" data-d="{len(cards) + 1}" href="{url}">
            <figure class="proj-shot">
              <img class="{product}-preview" src="{image}" width="{width}" height="{height}" alt="" loading="lazy">
            </figure>
            <div class="proj-body">
              <div class="proj-head">
                <img class="proj-icon" src="/assets/{product}-icon.webp" width="320" height="320" alt="">
                <h3>{name}</h3>
              </div>
              <p class="desc">{description}</p>
            </div>
            <span class="go">{action}{ARROW_UP_RIGHT}</span>
          </a>""")

    cards_html = "\n".join(cards)
    return f"""  <div class="deck-progress" aria-hidden="true"></div>
    <nav class="navdots" aria-label="{labels['sections']}" hidden>
      <button type="button" data-go="0" data-label="KASA" aria-label="KASA"></button>
      <button type="button" data-go="1" data-label="{labels['apps']}" aria-label="{labels['apps']}"></button>
    </nav>
    <div class="deck">
      <div class="track">
        <section class="slide active" id="hero" aria-labelledby="hero-title">
          <div class="wrap hero-layout">
            <div>
              <p class="prompt reveal"><span class="sig">~/kasa</span> <span class="cmd">$</span> whoami</p>
              <h1 class="hero-name reveal" id="hero-title" data-d="1" tabindex="-1">KASA<span class="surname">.</span></h1>
              <p class="typed-wrap reveal" data-d="2"><span class="typed">{labels['account_label']}</span><span class="caret" aria-hidden="true"></span></p>
              <div class="hero-meta reveal" data-d="3">
                <p class="desc">{labels['account']}</p>
                <a href="#apps" data-go="1">{labels['apps']}{ARROW_UP_RIGHT}</a>
              </div>
            </div>
            <figure class="hero-art reveal" data-d="2">
              <img src="/assets/hero-rain.webp" width="1200" height="800" alt="{labels['art']}" fetchpriority="high">
            </figure>
          </div>
        </section>
        <section class="slide" id="apps" aria-labelledby="apps-title">
          <div class="wrap">
            <h2 class="reveal" id="apps-title" tabindex="-1">{labels['apps']}</h2>
            <div class="proj-list">
{cards_html}
            </div>
          </div>
        </section>
      </div>
    </div>
    <nav class="deck-nav" aria-label="{labels['sections']}" hidden>
      <button type="button" data-prev aria-label="{labels['previous']}">←</button>
      <span class="counter" aria-live="polite">01 / 02</span>
      <button type="button" data-next aria-label="{labels['next']}">→</button>
    </nav>"""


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
    title = labels[page] if page == "home" else f"{labels[page]} · KASA"
    body_class = ' class="whoami-root" data-wa="dark"' if home else ""
    script_tag = f'<script src="{script}" defer></script>' if home else ""
    theme_toggle = (
        f'        <button class="theme-toggle" type="button" data-theme aria-label="{labels["theme"]}" hidden>{SUN}{MOON}<span data-theme-label>light</span></button>'
        if home else ""
    )
    header_class = "topbar" if home else "nav-inner"
    brand = '<span class="dot-live" aria-hidden="true"></span><b>kasa</b>' if home else '<span class="mark" aria-hidden="true"></span>KASA'
    footer = f"""  <footer class="site-footer">
    <a class="wordmark" href="{route(language, 'home')}">KASA</a>
    <div class="footer-links">
      <a href="{terms}">{labels['terms']}</a>
      <a href="{privacy}">{labels['privacy']}</a>
    </div>
  </footer>""" if not home else ""
    destination = output / path.lstrip("/") / "index.html"
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_text(f"""<!doctype html>
<html lang="{language}">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{title}</title>
  <meta name="theme-color" content="#0b0c0e">
  <meta property="og:title" content="{title}">
  <meta property="og:image" content="{ORIGIN}/assets/hero-rain.webp">
  <link rel="icon" type="image/png" href="/assets/kasa-icon.png">
  <link rel="stylesheet" href="{stylesheet}">
  <link rel="canonical" href="{ORIGIN}{path}">
  <link rel="alternate" hreflang="ko" href="{ORIGIN}{route('ko', page)}">
  <link rel="alternate" hreflang="en" href="{ORIGIN}{route('en', page)}">
  {script_tag}
</head>
<body{body_class}>
  <a class="skip-link" href="#main">{labels['skip']}</a>
  <header class="{header_class}">
      <a class="{'brand' if home else 'wordmark'}" href="{route(language, 'home')}">{brand}</a>
      <nav class="nav-links" aria-label="{labels['navigation']}">
        <a class="apps-link" href="{route(language, 'home')}#apps">{labels['apps']}</a>
        <a href="{terms}"{' aria-current="page"' if page == 'terms' else ''}>{labels['terms']}</a>
        <a href="{privacy}"{' aria-current="page"' if page == 'privacy' else ''}>{labels['privacy']}</a>
        <a class="language" lang="{alternate}" hreflang="{alternate}" href="{route(alternate, page)}">{alt_label}</a>
{theme_toggle}
      </nav>
  </header>
  <main id="main"{' class="deck-main"' if home else ""}>
{content}
  </main>
{footer}
</body>
</html>
""", encoding="utf-8")


def main(output):
    css = (SOURCE / "site.css").read_bytes() + b"\n" + (SOURCE / "profile.css").read_bytes()
    js = (SOURCE / "profile.js").read_bytes()
    stylesheet = f"/assets/site-{sha256(css).hexdigest()[:12]}.css"
    script = f"/assets/profile-{sha256(js).hexdigest()[:12]}.js"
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
