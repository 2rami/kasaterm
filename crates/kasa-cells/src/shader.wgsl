// Phase 1 cell pipeline. One quad per glyph instance, indexed via
// `vertex_index % 6` so we don't ship a vertex buffer at all. The
// instance carries the cell's pixel rect, the glyph's atlas UV rect,
// and the foreground colour. R8 atlas sampled as alpha; B&W path
// outputs (fg.rgb, fg.a * alpha).

struct Uniforms {
    // Screen size in physical pixels — used to project pixel-space
    // cell rects into clip space without a CPU-side matrix multiply.
    screen_px: vec2<f32>,
    // text_gamma: WezTerm-style alpha curve on the glyph coverage mask.
    //   >1.0 boosts mid-tones (crisper, "darker" antialiased edges)
    //   1.0  passthrough (legacy behavior)
    //   <1.0 lifts mids (softer, foggy)
    // 1.3 = WezTerm's default. We apply pow(alpha, 1/gamma).
    // text_contrast: extra multiplier on the post-gamma alpha. 1.0 = no
    // change; small bumps (1.05) sharpen further without crushing mids.
    text_gamma: f32,
    text_contrast: f32,
    // color_sat: HSL-style saturation multiplier applied to fg.rgb (and
    // the colored-glyph texel.rgb). 1.0 = passthrough. >1 punches up
    // colours toward their primaries (sRGB green that lands at the same
    // chromaticity as P3 green after the layer tag, etc). Cells whose
    // bg/fg are pure white / black stay neutral because they have zero
    // chroma to scale.
    color_sat: f32,
    // 0.0 = passthrough (sRGB stays sRGB).
    // 1.0 = sRGB→DisplayP3 Bradford matrix in linear light, re-encode.
    //   Only meaningful when the host's CAMetalLayer is actually tagged
    //   DisplayP3 (KASATERM_P3_ROOT path). Without the layer tag, this
    //   washes colours out — the bytes become P3-encoded but the layer
    //   is still treated as sRGB by macOS, so they display dim.
    p3_convert: f32,
    // Monotonic seconds for GPU-driven animation (the decoration bands). The
    // CPU rewrites only this each present, so a busy pane animates without
    // re-emitting any chrome instances — idle stays at 0 CPU rebuild work.
    time: f32,
    _pad: f32,
};

// sRGB ↔ linear-light conversions (the IEC 61966-2-1 piecewise curve).
// We split scalar / vector forms so the matrix dot products below stay
// readable.
fn srgb_to_linear_s(c: f32) -> f32 {
    if (c <= 0.04045) { return c / 12.92; }
    return pow((c + 0.055) / 1.055, 2.4);
}
fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(srgb_to_linear_s(c.r), srgb_to_linear_s(c.g), srgb_to_linear_s(c.b));
}
fn linear_to_srgb_s(c: f32) -> f32 {
    let cc = max(c, 0.0);
    if (cc <= 0.0031308) { return cc * 12.92; }
    return 1.055 * pow(cc, 1.0 / 2.4) - 0.055;
}
fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(linear_to_srgb_s(c.r), linear_to_srgb_s(c.g), linear_to_srgb_s(c.b));
}

// Bradford-adapted sRGB D65 primaries → DisplayP3 D65 primaries, in
// linear light. Lifted directly from sugarloaf's renderer.metal so the
// byte-level output matches what kasaterm's sugarloaf opt-in path
// produces — same numbers, same gamut.
fn srgb_to_p3(linear_srgb: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        dot(linear_srgb, vec3<f32>(0.82246197, 0.17753803, 0.0)),
        dot(linear_srgb, vec3<f32>(0.03319420, 0.96680580, 0.0)),
        dot(linear_srgb, vec3<f32>(0.01708263, 0.07239744, 0.91051993))
    );
}

// One-shot wrapper. When `u.p3_convert > 0.5`, walk the colour through
// the matrix; otherwise pass through. Branching cost is negligible
// (uniform predicate, fully predicated by the driver).
fn prepare_output(srgb: vec3<f32>) -> vec3<f32> {
    if (u.p3_convert > 0.5) {
        let lin = srgb_to_linear(srgb);
        let p3_lin = srgb_to_p3(lin);
        return linear_to_srgb(p3_lin);
    }
    return srgb;
}

// Push fg toward its primary chromaticity by `sat`. 1.0 = identity. We
// move the chroma component (rgb - luma) outward and re-add luma so
// brightness is preserved. Numerically stable for sat in [0, ~3].
fn boost_saturation(rgb: vec3<f32>, sat: f32) -> vec3<f32> {
    // BT.709 luma weights — terminal cells are dominantly mono / pastel
    // so this is "good enough" perceptual luma.
    let luma = dot(rgb, vec3<f32>(0.2126, 0.7152, 0.0722));
    let mono = vec3<f32>(luma);
    return clamp(mix(mono, rgb, sat), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn rounded_distance(point: vec2<f32>, half: vec2<f32>, radius: f32) -> f32 {
    let q = abs(point) - half + vec2<f32>(radius);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
}


@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var atlas_tex: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;

struct VsIn {
    @location(0) cell_px: vec4<f32>,     // x, y, w, h (physical pixels)
    @location(1) uv_min: vec2<f32>,
    @location(2) uv_max: vec2<f32>,
    @location(3) fg: vec4<f32>,
    @location(4) flags: u32,
};

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) fg: vec4<f32>,
    @location(2) @interpolate(flat) flags: u32,
    // 인스턴스 한 색을 화면 색으로 옮긴 값(채도·P3). 쿼드 안 어디서나 같으므로 화소마다가 아니라 꼭짓점에서 한 번
    // 셈한다 — 5K 창에서 판 화소마다 pow 여섯 번이 들었다.
    @location(3) @interpolate(flat) color: vec4<f32>,
    // 쿼드 안 자리(-1..1). uv 가 그림 좌표인 쿼드(젖빛 유리)도 판 모양을 잴 수 있게 따로 넘긴다.
    @location(4) local: vec2<f32>,
};

@vertex
fn vs_main(in: VsIn, @builtin(vertex_index) vi: u32) -> VsOut {
    // Quad expansion via vertex index. CCW triangles, top-left origin
    // matches winit's surface convention so y grows downward in pixel
    // space and we just flip once at the end.
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(0.0, 1.0),
    );
    let c = corners[vi];
    let raw_px = vec2<f32>(in.cell_px.x + c.x * in.cell_px.z,
                           in.cell_px.y + c.y * in.cell_px.w);
    // pixel_perfect_quad — round quad corners to integer physical
    // pixels so glyph edges align with the pixel grid instead of
    // bleeding sub-pixel coverage into the neighbouring column. Box
    // drawings and ASCII rules suddenly read razor-sharp; colour
    // chips stop dithering against the body bg.
    let px = vec2<f32>(round(raw_px.x), round(raw_px.y));
    // px / screen → 0..1, then *2 - 1 → -1..1 clip space. Y flip
    // because clip space is bottom-up.
    let ndc = vec2<f32>(px.x / u.screen_px.x * 2.0 - 1.0,
                        1.0 - px.y / u.screen_px.y * 2.0);
    let uv = mix(in.uv_min, in.uv_max, c);

    var out: VsOut;
    out.pos = vec4<f32>(ndc, 0.0, 1.0);
    out.uv = uv;
    out.fg = in.fg;
    out.flags = in.flags;
    out.local = c * 2.0 - 1.0;
    out.color = vec4<f32>(prepare_output(boost_saturation(in.fg.rgb, u.color_sat)), in.fg.a);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas_tex, atlas_sampler, in.uv);
    // 미분은 균일 흐름에서만 부를 수 있어 갈래 밖에서 미리 잰다(테두리 갈래가 쓴다).
    let duv = fwidth(in.uv);
    let dlocal = fwidth(in.local);
    // 한 색 조각(FLAG_PLAIN): 나눈 둥근 판의 안쪽.
    if (in.flags == 256u) {
        return in.color;
    }
    // Continuous HSV avoids hundreds of CPU-generated swatches and keeps the
    // chosen color independent of terminal saturation and text coverage.
    if ((in.flags & 32u) != 0u) {
        if ((in.flags & 128u) != 0u) {
            let half = 1.0 / max(duv, vec2<f32>(0.00001));
            let radius = min(f32((in.flags >> 8u) & 1023u) * 0.5, min(half.x, half.y));
            let point = in.uv * half;
            let outer = clamp(0.5 - rounded_distance(point, half, radius), 0.0, 1.0);
            let thickness = f32((in.flags >> 18u) & 255u) * 0.25;
            var alpha = outer;
            if (thickness > 0.0 && thickness < min(half.x, half.y)) {
                let inner = clamp(0.5 - rounded_distance(point, half - vec2<f32>(thickness), max(radius - thickness, 0.0)), 0.0, 1.0);
                alpha = max(outer - inner, 0.0);
            }
            return vec4<f32>(in.color.rgb, in.fg.a * alpha);
        }
        let hue_strip = (in.flags & 64u) != 0u;
        let hue = select(in.fg.r, in.uv.x, hue_strip);
        let saturation = select(in.uv.x, 1.0, hue_strip);
        let value = select(1.0 - in.uv.y, 1.0, hue_strip);
        let channels = abs(fract(vec3<f32>(hue) + vec3<f32>(0.0, 2.0 / 3.0, 1.0 / 3.0)) * 6.0 - 3.0);
        let rgb = value * mix(vec3<f32>(1.0), clamp(channels - 1.0, vec3<f32>(0.0), vec3<f32>(1.0)), saturation);
        let half = 0.5 / max(duv, vec2<f32>(0.00001));
        let radius = min(f32((in.flags >> 8u) & 1023u) * 0.5, min(half.x, half.y));
        let point = (in.uv * 2.0 - 1.0) * half;
        let alpha = clamp(0.5 - rounded_distance(point, half, radius), 0.0, 1.0);
        return vec4<f32>(prepare_output(rgb), alpha);
    }
    // 젖빛 유리(FLAG_FROST): 뒤 그림을 둥근 판 모양으로 오려 흐린다. 화소마다 한 쿼드 안에서 여러 번 읽어 판 하나가
    // draw call 하나다 — 겹쳐 찍는 흐림은 그림 쿼드마다 draw call 이 하나씩 들었다. 흐림 반경은 굵기 비트(장치 px)를 쓴다.
    if ((in.flags & 4u) != 0u) {
        let half = 1.0 / max(dlocal, vec2<f32>(0.00001));
        let radius = min(f32((in.flags >> 8u) & 1023u) * 0.5, min(half.x, half.y));
        let mask = clamp(0.5 - rounded_distance(in.local * half, half, radius), 0.0, 1.0);
        let spread = max(f32((in.flags >> 18u) & 255u) * 0.25, 0.5);
        var sum = vec3<f32>(0.0);
        var total = 0.0;
        for (var i = 0u; i < 32u; i = i + 1u) {
            let f = f32(i) + 0.5;
            let r = sqrt(f / 32.0);
            let angle = f * 2.39996323;
            let w = exp(-2.5 * r * r);
            let offset = vec2<f32>(cos(angle), sin(angle)) * r * spread * duv;
            sum += textureSampleLevel(atlas_tex, atlas_sampler, in.uv + offset, 0.0).rgb * w;
            total += w;
        }
        return vec4<f32>(prepare_output(boost_saturation(sum / total, u.color_sat)), mask * in.fg.a);
    }
    // Color glyphs (emoji) are baked as full RGBA — draw them verbatim,
    // letting fg.a act as a global opacity. Coverage masks are baked as
    // white×alpha, so fg.rgb × tex.a reproduces the monochrome path.
    if ((in.flags & 1u) != 0u) {
        let sat_rgb = boost_saturation(texel.rgb, u.color_sat);
        return vec4<f32>(prepare_output(sat_rgb), texel.a * in.fg.a);
    }
    // SVG icon mask: tint through coverage but keep the raster's own linear
    // anti-aliasing — the text gamma/contrast curve below jaggies thin strokes.
    if ((in.flags & 2u) != 0u) {
        return vec4<f32>(in.color.rgb, in.fg.a * clamp(texel.a, 0.0, 1.0));
    }
    let alpha_raw = clamp(texel.a, 0.0, 1.0);
    let alpha_gamma = pow(alpha_raw, 1.0 / max(u.text_gamma, 0.001));
    let alpha = clamp(alpha_gamma * u.text_contrast, 0.0, 1.0);
    // `in.color` went through `prepare_output` (the sRGB→Display P3 hop when
    // KASATERM_P3_ROOT is on). Same pattern sugarloaf uses — the byte we
    // write is gamma-encoded P3, the CAMetalLayer is tagged DisplayP3, and
    // macOS scans out the P3 chromaticity.
    return vec4<f32>(in.color.rgb, in.fg.a * alpha);
}
