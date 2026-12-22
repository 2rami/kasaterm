// 테두리에 맺힌 물방울. 볼록한 물이라 뒤가 거꾸로 비친다 — 방울 안에서 칸 테두리 선이 반대쪽으로 휘어 보인다.

@group(0) @binding(0) var<uniform> g: G;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var frame: texture_2d<f32>;

struct Bead {
    @location(0) at: vec2f,
    @location(1) reach: vec2f,
    @location(2) extra: vec4f, // 뾰족한 정도, 짙기
    @location(3) unused: vec4f,
};

struct BV {
    @builtin(position) pos: vec4f,
    @location(0) q: vec2f,
    @location(1) mid: vec2f,
    @location(2) reach: vec2f,
    @location(3) extra: vec2f,
};

const PAD: f32 = 1.3;

@vertex
fn vs_rim(@builtin(vertex_index) vi: u32, bead: Bead) -> BV {
    let c = vec2f(f32(vi & 1u), f32((vi >> 1u) & 1u)) * 2.0 - 1.0;
    let px = (bead.at + c * bead.reach * PAD) * g.t.z;
    var o: BV;
    o.pos = vec4f(px.x * g.res.z * 2.0 - 1.0, 1.0 - px.y * g.res.w * 2.0, 0.0, 1.0);
    o.q = c * PAD;
    o.mid = bead.at;
    o.reach = bead.reach;
    o.extra = bead.extra.xy;
    return o;
}

@fragment
fn fs_rim(in: BV) -> @location(0) vec4f {
    // 달리는 물은 위가 가늘다.
    let q = vec2f(in.q.x * (1.0 + 1.1 * in.extra.x * clamp(-in.q.y, 0.0, 1.0)), in.q.y);
    let d = length(q);
    let edge = max(fwidth(d), 0.02);
    let cover = 1.0 - smoothstep(1.0 - edge, 1.0 + 0.3 * edge, d);
    if (cover <= 0.0) { discard; }
    let seen = textureSampleLevel(frame, samp, (in.mid - q * in.reach * 1.7) * g.t.z * g.res.zw, 0.0).rgb;
    let pale = mix(vec3f(0.80, 0.90, 0.98), vec3f(0.30, 0.43, 0.56), smoothstep(0.38, 0.85, dot(seen, vec3f(0.21, 0.72, 0.07))));
    let n = normalize(vec3f(q, sqrt(max(1.0 - d * d, 0.0)) + 0.15));
    let shine = pow(max(dot(n, normalize(vec3f(-0.45, -0.60, 1.0))), 0.0), 26.0);
    // 뒤에서 온 빛은 물을 지나 아래쪽 테에 모인다. 위쪽은 그만큼 어둡다.
    let below = clamp(q.y, 0.0, 1.0);
    let light = 0.14 + 0.26 * below + 0.70 * below * smoothstep(0.35, 0.95, d) + 1.1 * shine;
    let shade = 0.45 * clamp(-q.y, 0.0, 1.0) * smoothstep(0.35, 1.0, d);
    let a = cover * in.extra.y;
    return vec4f(mix(seen * (1.0 - shade), pale, min(light, 0.95)) * a, a);
}
