#!/usr/bin/env python3
"""Package desktop icon paintings as iOS alternate icons, Android aliases and mobile previews."""
import json
from pathlib import Path

from PIL import Image

MOBILE = Path(__file__).resolve().parents[1]
CATALOG = MOBILE / 'ios/Runner/Assets.xcassets'
PAINTINGS = MOBILE.parent / 'assets/AppIcon-variants'
PREVIEWS = MOBILE / 'assets/app_icons'
ANDROID = MOBILE / 'android/app/src/main/res'


def main():
    PREVIEWS.mkdir(exist_ok=True)
    primary = Image.open(CATALOG / 'AppIcon.appiconset/Icon-App-1024x1024@1x.png').convert('RGB')
    primary.resize((128, 128), Image.Resampling.LANCZOS).save(PREVIEWS / 'original.png', optimize=True)
    for density, size in [('mdpi', 48), ('hdpi', 72), ('xhdpi', 96), ('xxhdpi', 144), ('xxxhdpi', 192)]:
        primary.resize((size, size), Image.Resampling.LANCZOS).save(ANDROID / f'mipmap-{density}/ic_launcher.png', optimize=True)
    for painting in sorted(PAINTINGS.glob('*.jpg')):
        key = painting.stem
        image = Image.open(painting).convert('RGB')
        image.resize((128, 128), Image.Resampling.LANCZOS).save(PREVIEWS / f'{key}.png', optimize=True)
        image.resize((192, 192), Image.Resampling.LANCZOS).save(ANDROID / f'mipmap-xxxhdpi/ic_launcher_{key}.png', optimize=True)
        appicon = CATALOG / f'AppIcon-{key}.appiconset'
        appicon.mkdir(exist_ok=True)
        image.resize((1024, 1024), Image.Resampling.LANCZOS).save(appicon / 'Icon.png', optimize=True)
        (appicon / 'Contents.json').write_text(json.dumps({
            'images': [{'filename': 'Icon.png', 'idiom': 'universal', 'platform': 'ios', 'size': '1024x1024'}],
            'info': {'author': 'xcode', 'version': 1},
        }, indent=2) + '\n')


if __name__ == '__main__':
    main()
