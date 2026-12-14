#!/usr/bin/env python3
"""Build the static KASA homepage and legal pages with Python-Markdown."""

from pathlib import Path
import shutil
import sys

from markdown import markdown

SOURCE = Path(__file__).resolve().parent
ORIGIN = "https://kasa.page"
LANGUAGES = {
    "ko": {
        "terms": "이용약관",
        "privacy": "개인정보처리방침",
        "home": "KASA 계정",
        "intro": (
            "카사텀은 데스크톱의 터미널과 에이전트 작업을 관리하고, 카사 모바일은 "
            "연결한 기기의 작업을 보고 승인할 수 있게 합니다. 카사런처는 카사 앱을 "
            "설치하고 연결한 기기의 업데이트를 관리합니다."
        ),
        "account": "KASA 계정으로 기기를 연결하고 선택한 설정을 동기화할 수 있습니다.",
        "missing": "페이지를 찾을 수 없습니다",
    },
    "en": {
        "terms": "Terms of Service",
        "privacy": "Privacy Policy",
        "home": "KASA Account",
        "intro": (
            "KASA Terminal manages terminals and agent work on your desktop. "
            "KASA Mobile lets you view and approve work on connected devices. "
            "KasaLauncher installs KASA apps and manages updates for connected devices."
        ),
        "account": "Use your KASA Account to connect devices and sync selected settings.",
        "missing": "Page not found",
    },
}


def route(language, page):
    prefix = "en/" if language == "en" else ""
    return "/" + prefix + (f"{page}/" if page != "home" else "")


def write_page(output, language, page, content):
    path = route(language, page)
    terms = route(language, "terms")
    privacy = route(language, "privacy")
    alternate = "en" if language == "ko" else "ko"
    alt_label = "English" if language == "ko" else "한국어"
    title = LANGUAGES[language][page]
    destination = output / path.lstrip("/") / "index.html"
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.write_text(f"""<!doctype html>
<html lang="{language}">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{title} · KASA</title>
  <link rel="stylesheet" href="/site.css">
  <link rel="canonical" href="{ORIGIN}{path}">
  <link rel="alternate" hreflang="ko" href="{ORIGIN}{route('ko', page)}">
  <link rel="alternate" hreflang="en" href="{ORIGIN}{route('en', page)}">
</head>
<body>
  <header class="page-header">
    <a class="wordmark" href="{route(language, 'home')}">KASA</a>
    <a lang="{alternate}" hreflang="{alternate}" href="{route(alternate, page)}">{alt_label}</a>
  </header>
  <main>{content}</main>
  <footer>
    <a href="{terms}">{LANGUAGES[language]['terms']}</a>
    <a href="{privacy}">{LANGUAGES[language]['privacy']}</a>
  </footer>
</body>
</html>
""", encoding="utf-8")


def main(output):
    for language, labels in LANGUAGES.items():
        write_page(
            output, language, "home",
            f"<h1>{labels['home']}</h1><p>{labels['intro']}</p><p>{labels['account']}</p>",
        )
        for page in ("terms", "privacy"):
            content = (SOURCE / f"{page}.{language}.md").read_text(encoding="utf-8")
            write_page(output, language, page, markdown(content, extensions=["tables"]))
    shutil.copyfile(SOURCE / "site.css", output / "site.css")
    (output / "404.html").write_text(
        '<!doctype html><html lang="ko"><meta charset="utf-8">'
        '<meta name="viewport" content="width=device-width, initial-scale=1">'
        '<title>페이지를 찾을 수 없습니다 · KASA</title><link rel="stylesheet" href="/site.css">'
        '<main><h1>페이지를 찾을 수 없습니다</h1><p><a href="/">KASA</a></p></main></html>',
        encoding="utf-8",
    )


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit(f"Usage: {Path(sys.argv[0]).name} OUTPUT_DIR")
    main(Path(sys.argv[1]))
