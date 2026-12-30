{{flutter_js}}
{{flutter_build_config}}

// 싣지 않은 글자의 글꼴을 구글에 묻지 않고 우리 쪽 사본에서 받는다(tools/share-web/trim.py) — 무엇을 보고 있는지가 바깥에 남지 않게.
_flutter.loader.load({ config: { fontFallbackBaseUrl: 'fallback-fonts/' } });
