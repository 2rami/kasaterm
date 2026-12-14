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
        "scroll": "앱 목록으로 스크롤",
        "menu": "메뉴",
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
        "scroll": "Scroll to the apps",
        "menu": "Menu",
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
    words, details = [], []
    for ix, ((name, product, image, width, height, url), (description, action)) in enumerate(zip(PRODUCTS, labels["products"])):
        words.append(f"""        <li class="wd-item"{' data-on' if ix == 0 else ''}>
          <a class="wd-word" href="{url}" aria-label="{name} · {action}"><span class="slant">{name}</span></a>
          <span class="wd-sticker is-art" aria-hidden="true"><img src="/assets/{product}-painted.webp" width="320" height="320" alt="" loading="lazy"></span>
        </li>""")
        details.append(f"""      <li>
        <a href="{url}">
          <img src="{image}" width="{width}" height="{height}" alt="" loading="lazy">
          <span><strong>{name}</strong><span>{description}</span></span>
        </a>
      </li>""")

    words_html = "\n".join(words)
    details_html = "\n".join(details)
    return f"""  <section class="op" id="top">
      <div class="op-frame">
        <h1 class="sr-only">KASA</h1>
        <p class="op-word op-ka" aria-hidden="true"><span class="slant">Ka</span></p>
        <div class="op-in">
          <a class="op-card" href="#apps" aria-label="{labels['apps']}">
            <div class="op-reel">
              <img data-on src="/assets/hero-rain.webp" width="1200" height="800" alt="{labels['art']}" fetchpriority="high">
            </div>
          </a>
        </div>
        <p class="op-word op-sa" aria-hidden="true"><span class="slant">Sa</span></p>
        <a class="op-scroll" href="#apps" aria-label="{labels['scroll']}">
          <span aria-hidden="true"><i>Scroll</i><i>Scroll</i><i>Scroll</i><i>Scroll</i></span>
        </a>
      </div>
    </section>
    <section class="wd" id="apps" aria-labelledby="apps-title">
      <div class="wd-frame">
        <h2 class="label wd-label" id="apps-title">{labels['apps']}</h2>
        <ul class="wd-list">
{words_html}
        </ul>
      </div>
    </section>
    <section class="app-guide">
      <div>
        <h2>{labels['account_label']}</h2>
        <p class="account-description">{labels['account']}</p>
      </div>
      <ul>
{details_html}
      </ul>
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
    body_class = ' class="landing" data-scene="top"' if home else ""
    script_tag = f'<script src="{script}" defer></script>' if home else ""
    language_link = f'<a class="language" lang="{alternate}" hreflang="{alternate}" href="{route(alternate, page)}">{alt_label}</a>'
    terms_current = ' aria-current="page"' if page == "terms" else ""
    privacy_current = ' aria-current="page"' if page == "privacy" else ""
    legal_links = (
        f'<a href="{terms}"{terms_current}>{labels["terms"]}</a> '
        f'<a href="{privacy}"{privacy_current}>{labels["privacy"]}</a>'
    )
    if home:
        header = f"""<header class="top-bar">
    <a class="top-brand" href="#top"><span class="slant">KASA</span></a>
    <p class="label top-meta">{labels['account_label']} · KASA</p>
    <nav class="top-links" aria-label="{labels['navigation']}">
      <a class="top-link" href="#apps">Apps</a>
      <details class="top-nav">
        <summary class="top-link" aria-label="{labels['menu']}">Menu +</summary>
        <div class="top-menu">{legal_links}{language_link}</div>
      </details>
    </nav>
  </header>"""
    else:
        header = f"""<header class="nav-inner">
    <a class="wordmark" href="{route(language, 'home')}"><span class="mark" aria-hidden="true"></span>KASA</a>
    <nav class="nav-links" aria-label="{labels['navigation']}">
      <a class="apps-link" href="{route(language, 'home')}#apps">{labels['apps']}</a>
      {legal_links}{language_link}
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
  <meta name="theme-color" content="#fbfaf6">
  <meta property="og:title" content="{title}">
  <meta property="og:image" content="{ORIGIN}/assets/hero-rain.webp">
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
    <a class="wordmark" href="{route(language, 'home')}">KASA</a>
    <div class="footer-links">{legal_links}</div>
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
