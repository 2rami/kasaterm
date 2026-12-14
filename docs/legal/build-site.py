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
        cards.append(f"""    <article class="product product-{product}">
      <div class="product-image">
        <img src="{image}" width="{width}" height="{height}" alt="" loading="lazy">
      </div>
      <h3>{name}</h3>
      <p>{description}</p>
      <a class="product-link" href="{url}">{action}<span aria-hidden="true"> ↗</span></a>
    </article>""")

    cards_html = "\n".join(cards)
    return f"""  <section class="hero">
    <div class="hero-copy">
      <p class="prompt"><span aria-hidden="true">~/kasa <b>$</b></span> {labels['account_label']}</p>
      <h1>KASA<span aria-hidden="true">.</span></h1>
      <p class="hero-detail">{labels['account']}</p>
      <a class="primary-link" href="#apps">{labels['apps']}<span aria-hidden="true"> ↓</span></a>
    </div>
    <div class="hero-art">
      <img src="/assets/hero-rain.webp" width="1200" height="800" alt="{labels['art']}" fetchpriority="high">
    </div>
  </section>
  <section class="apps" id="apps" aria-labelledby="apps-title">
    <h2 id="apps-title">{labels['apps']}</h2>
    <div class="products">
{cards_html}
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


def write_page(output, language, page, content, stylesheet):
    path = route(language, page)
    terms = route(language, "terms")
    privacy = route(language, "privacy")
    alternate = "en" if language == "ko" else "ko"
    alt_label = "English" if language == "ko" else "한국어"
    labels = LANGUAGES[language]
    title = labels[page] if page == "home" else f"{labels[page]} · KASA"
    destination = output / path.lstrip("/") / "index.html"
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_text(f"""<!doctype html>
<html lang="{language}">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{title}</title>
  <meta name="theme-color" content="#0f0f0f">
  <meta property="og:title" content="{title}">
  <meta property="og:image" content="{ORIGIN}/assets/hero-rain.webp">
  <link rel="icon" type="image/png" href="/assets/kasa-icon.png">
  <link rel="stylesheet" href="{stylesheet}">
  <link rel="canonical" href="{ORIGIN}{path}">
  <link rel="alternate" hreflang="ko" href="{ORIGIN}{route('ko', page)}">
  <link rel="alternate" hreflang="en" href="{ORIGIN}{route('en', page)}">
</head>
<body>
  <a class="skip-link" href="#main">{labels['skip']}</a>
  <header class="site-header">
    <nav class="nav-inner" aria-label="{labels['navigation']}">
      <a class="wordmark" href="{route(language, 'home')}"><span class="mark" aria-hidden="true"></span>KASA</a>
      <div class="nav-links">
        <a class="apps-nav" href="{route(language, 'home')}#apps">{labels['apps']}</a>
        <a href="{terms}"{' aria-current="page"' if page == 'terms' else ''}>{labels['terms']}</a>
        <a href="{privacy}"{' aria-current="page"' if page == 'privacy' else ''}>{labels['privacy']}</a>
        <a class="language" lang="{alternate}" hreflang="{alternate}" href="{route(alternate, page)}">{alt_label}</a>
      </div>
    </nav>
  </header>
  <main id="main" class="{'home' if page == 'home' else 'legal'}">
{content}
  </main>
  <footer class="site-footer">
    <a class="wordmark" href="{route(language, 'home')}">KASA</a>
    <div class="footer-links">
      <a href="{terms}">{labels['terms']}</a>
      <a href="{privacy}">{labels['privacy']}</a>
    </div>
  </footer>
</body>
</html>
""", encoding="utf-8")


def main(output):
    css = (SOURCE / "site.css").read_bytes()
    stylesheet = f"/assets/site-{sha256(css).hexdigest()[:12]}.css"
    shutil.copytree(SOURCE / "assets", output / "assets", dirs_exist_ok=True)
    # Older cached pages still point to the original stylesheet URL.
    (output / "site.css").write_bytes(css)
    (output / stylesheet.lstrip("/")).write_bytes(css)
    for language, labels in LANGUAGES.items():
        write_page(output, language, "home", home_content(labels), stylesheet)
        for page in ("terms", "privacy"):
            content = (SOURCE / f"{page}.{language}.md").read_text(encoding="utf-8")
            write_page(output, language, page, legal_content(content, labels), stylesheet)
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
