use std::ops::Range;
use swash::{CacheKey, shape::ShapeContext, tag_from_bytes, text::Script};

use super::{Content, Format, Rasterized, Render, ScaleContext, Shaper, Source, StrikeWith,
    StyledFace, styled_face, widen_alpha_horizontal};

#[derive(Debug)]
pub struct Ligature {
    pub columns: Range<usize>,
    pub glyphs: Vec<LigatureGlyph>,
    pub advance_em: f32,
}

#[derive(Debug)]
pub struct LigatureGlyph {
    pub id: u16,
    pub x_em: f32,
    pub y_em: f32,
}

/// Context for one terminal font. The same face keys keep Swash's OpenType
/// plans warm across rows, independent of the font size or atlas generation.
pub struct LigatureShaper {
    context: ShapeContext,
    scale: ScaleContext,
    keys: [CacheKey; 4],
}

impl Default for LigatureShaper {
    fn default() -> Self {
        Self { context: ShapeContext::new(), scale: ScaleContext::new(), keys: std::array::from_fn(|_| CacheKey::new()) }
    }
}

impl LigatureShaper {
    pub(crate) fn face_key(&self, bold: bool, italic: bool) -> CacheKey {
        self.keys[usize::from(bold) * 2 + usize::from(italic)]
    }

    pub fn shape(&mut self, shaper: &Shaper, text: &str, bold: bool, italic: bool) -> Vec<Ligature> {
        if text.len() < 2 || !text.is_ascii() {
            return Vec::new();
        }
        let StyledFace { mut font, weight, .. } = shaper.ligature_face(bold, italic);
        font.key = self.face_key(bold, italic);
        let charmap = font.charmap();
        if text.bytes().any(|ch| charmap.map(ch as u32) == 0) {
            return Vec::new();
        }
        let builder = self.context.builder(font)
            .script(Script::Latin)
            .size(1.0)
            .features([("liga", 1), ("calt", 1), ("kern", 0)]);
        let mut run = match weight {
            Some(weight) => builder.variations([("wght", weight)]).build(),
            None => builder.build(),
        };
        run.add_str(text);
        let mut groups: Vec<Ligature> = Vec::new();
        run.shape_with(|cluster| {
            let start = cluster.source.start as usize;
            let end = cluster.source.end as usize;
            if cluster.glyphs.is_empty()
                || (end == start + 1 && cluster.glyphs.len() == 1
                    && cluster.glyphs[0].id == charmap.map(text.as_bytes()[start] as u32))
            {
                return;
            }
            // Contextual ligatures in fonts such as Fira Code can put the ink
            // in the last glyph with a negative bearing and leave spacers in
            // earlier clusters. Draw consecutive substitutions together.
            if groups.last().is_none_or(|group| group.columns.end != start) {
                groups.push(Ligature { columns: start..start, glyphs: Vec::new(), advance_em: 0.0 });
            }
            let group = groups.last_mut().unwrap();
            group.columns.end = end;
            for glyph in cluster.glyphs {
                group.glyphs.push(LigatureGlyph {
                    id: glyph.id,
                    x_em: group.advance_em + glyph.x,
                    y_em: glyph.y,
                });
                group.advance_em += glyph.advance;
            }
        });
        groups.retain(|group| group.advance_em > 0.0);
        groups
    }

    pub(crate) fn rasterize_ligature(
        &mut self, shaper: &Shaper, id: u16, size_px: f32, bold: bool, italic: bool,
    ) -> Option<Rasterized> {
        let StyledFace { mut font, weight, real_bold, real_italic } = shaper.ligature_face(bold, italic);
        font.key = self.face_key(bold, italic);
        let builder = self.scale.builder(font).size(size_px).hint(true);
        let mut scaler = match weight {
            Some(weight) => builder.variations([("wght", weight)]).build(),
            None => builder.build(),
        };
        let mut render = Render::new(&[Source::Outline, Source::Bitmap(StrikeWith::BestFit)]);
        render.format(Format::Alpha);
        if italic && shaper.synthesize_italic && !real_italic {
            use swash::zeno::{Angle, Transform};
            render.transform(Some(Transform::skew(Angle::from_degrees(10.0), Angle::from_degrees(0.0))));
        }
        let mut image = render.render(&mut scaler, id)?;
        let width = image.placement.width;
        let height = image.placement.height;
        if width == 0 || height == 0 {
            return None;
        }
        if bold && shaper.synthesize_bold && !real_bold && image.content == Content::Mask {
            widen_alpha_horizontal(&mut image.data, width as usize, height as usize);
        }
        Some(Rasterized {
            data: image.data,
            width,
            height,
            bearing_x: image.placement.left,
            bearing_y: image.placement.top,
            advance: 0.0,
            is_color: false,
        })
    }
}

impl Shaper {
    fn ligature_face(&self, bold: bool, italic: bool) -> StyledFace<'_> {
        styled_face(
            &self.faces[0],
            [self.bold_italic_faces.first(), self.bold_faces.first(), self.italic_faces.first()],
            (bold, italic), 0, self.variation_weight, |_| Some(()),
        ).unwrap().0
    }

    pub fn supports_ligatures(&self, bold: bool, italic: bool) -> bool {
        self.ligature_face(bold, italic).font.features().any(|feature| {
            let tag = feature.tag();
            tag == tag_from_bytes(b"liga") || tag == tag_from_bytes(b"calt")
        })
    }
}
