# Original KASA artwork

## Mobile illustrations

The mobile app bundles the approved full-body illustrations of Tsuyu and Ame as
1024×1024 RGBA PNGs. It uses them for loading and empty states, and crops the
same faces for the hub, refresh indicator and account card.
The native iOS launch storyboard uses identical PNGs in its asset catalog.

| File | Character | SHA-256 |
|---|---|---|
| `mobile/assets/original/tsuyu.png` | Tsuyu (`kasa_tsuyu`) | `4ee5aff546270bb5d4170aa0be8414bd285ee4bec31b7f566ec3fa2cf818c847` |
| `mobile/assets/original/ame.png` | Ame (`kasa_ame`) | `205ba83dd604c1547f65354e32fb7261f6089ce7d1382b9fb05f1b9635ab1c3d` |

## Earlier Sky and Amber artwork

These three static illustrations were generated on 2026-09-28 with
`openai/gpt-image-2.5-sunburst` through OpenGateway, using the project's original
umbrella-twin reference. The school-style clothing was replaced with original
blue and amber rainwear. The reference itself is not redistributed here.

| File | Purpose | SHA-256 |
|---|---|---|
| `twins.png` | Shared KASA identity | `7fdd93e2afcfef8c178ac4554f7d30d16fc758ca3dde68ad025ac7af39266dbf` |
| `sky.png` | Sky, internal slug `kasa_sky` | `23337f1558858300cb92a7c73b77c0fd2f29d7418c9a756cc792df256ef12d0c` |
| `amber.png` | Amber, internal slug `kasa_amber` | `1570b5ce9abaa7d80a162b3f2d628e7f81170b1d1e03318517606f1432d2612c` |

The archived files are under `mobile/assets/original/` at commit `a215d4c1`.
All three files are 1024×1024 RGBA PNGs. Their four corners have alpha zero;
transparent-pixel counts are 509,920, 632,348 and 741,059 respectively.
RGB color under alpha-zero pixels is invisible data, not a backdrop.
The images were visually inspected and contain no school insignia or halos.

The exact prompts are in `prompts/`. The first pair draft contained a printed
checkerboard; the separate transparency edit produced the final alpha channel.
The earlier app shipped these static illustrations. Runtime status indicators
distinguished work, waiting and idle states.

The generator used the existing Nacho image entrypoint with an explicitly
approved per-process adapter for `background=transparent` and PNG output.
The model was pinned without fallback. Credentials and the adapter's private
runtime paths are not part of the asset bundle.

### Earlier character references

Sky and Amber, the umbrella twins, are the KASA characters. New artwork follows
the identity in `prompts/kasa-twins-identity.prompt.txt`. Two looks are canonical
and show the same two characters:

| Look | Where it appears | Reference |
|---|---|---|
| Outfit A, rainwear (default) | KASA browser new-tab background (`kasabrowser-go` `internal/home/assets/kasa-garden.png`), earlier mobile builds | `twins.png`, `sky.png`, `amber.png` |
| Outfit B, everyday white blouse, ribbon tie and skirt | Personal site hero illustration | Not in this repository |

`assets/icon_src.png`, the app icon before the twins, shows Sky alone with short
twin tails, a wink and a white dress. It is not an identity reference for new
artwork.

The earlier desktop icon used Sky in outfit B, based on the personal site artwork. She holds a shallow
sky-blue umbrella with a pale yellow underside and a teardrop charm. The
terminal `>_` expression pairs a closed left eye and straight mouth with the
reference-based open right eye. The crop frames the umbrella, face, hands and
charm. The layer is transparent so the system can supply the tile background.

### Archived prompt guidance

1. Start with the whole identity block from `prompts/kasa-twins-identity.prompt.txt`.
2. Attach the reference image as an input image. Text alone drifts: hair length,
   bun shape and the umbrella split change between runs.
3. Add only the use: scene, framing, pose, outfit A or B, background.

For app icons and other small sizes, generated drafts that stay readable at
32 px share these traits: a saturated flat background instead of white, the
figures filling about 85% of the canvas, outlines somewhat bolder than the
illustration, and a white rim around the figures. Asking for thicker outlines,
a sticker rim and more contrast pushes the generator toward a glossy vinyl look
with shine streaks; the matte line in the identity block keeps the surface flat,
and repeating it in the use part helps. Check every draft downscaled to 64 px
and 32 px before choosing.
