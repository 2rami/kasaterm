// 위를 보는 테두리 선에 고인 물 한 토막씩. 두께가 토막마다 이어져 선 전체가 한 몸으로 보인다. 볼록한 물이라 뒤가 거꾸로 비친다 —
// 물 안에서 칸 테두리 선이 휘어 보인다.

@group(0) @binding(0) var<uniform> g: G;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var frame: texture_2d<f32>;

struct Piece {
    @location(0) head: vec2f,
    @location(1) foot: vec2f,
    @location(2) swell: vec4f, // 두께(머리, 발), 두께가 변하는 정도(머리, 발)
    @location(3) extra: vec4f, // 짙기
};

struct PV {
    @builtin(position) pos: vec4f,
    @location(0) spot: vec2f,   // 논리 px
    @location(1) up: f32,       // 선에서 위로 떨어진 거리
    @location(2) swell: vec2f,  // 이 자리의 두께와, 그 두께가 변하는 정도
    @location(3) @interpolate(flat) strength: f32,
};

@vertex
fn vs_rim(@builtin(vertex_index) vi: u32, piece: Piece) -> PV {
    let end = f32((vi >> 1u) & 1u);
    let up = select(-0.8, max(piece.swell.x, piece.swell.y) + 0.8, (vi & 1u) == 1u);
    let spot = mix(piece.head, piece.foot, end) - vec2f(0.0, up);
    var o: PV;
    o.pos = vec4f(spot.x * g.t.z * g.res.z * 2.0 - 1.0, 1.0 - spot.y * g.t.z * g.res.w * 2.0, 0.0, 1.0);
    o.spot = spot;
    o.up = up;
    o.swell = mix(piece.swell.xz, piece.swell.yw, end);
    o.strength = piece.extra.x;
    return o;
}

@fragment
fn fs_rim(in: PV) -> @location(0) vec4f {
    let thick = select(0.0, in.swell.x, in.up >= 0.0);
    let cover = clamp((thick - abs(in.up)) * g.t.z + 0.5, 0.0, 1.0) * smoothstep(0.12, 0.45, thick);
    if (cover <= 0.0) { discard; }
    // 물 겉면의 기울기 — 선에서 멀수록 위로, 두께가 줄어드는 쪽으로 눕는다.
    let lean = vec2f(-clamp(in.swell.y * thick, -1.5, 1.5) * 0.66, -0.95 * clamp(in.up / max(thick, 1e-3), 0.0, 1.0));
    let tilt = min(length(lean), 1.0);
    let n = normalize(vec3f(lean, sqrt(max(1.0 - tilt * tilt, 0.0)) + 0.2));
    let body = smoothstep(0.5, 1.7, thick);
    let seen = textureSampleLevel(frame, samp, (in.spot - lean * thick * 2.5) * g.t.z * g.res.zw, 0.0).rgb;
    let pale = mix(vec3f(0.80, 0.90, 0.98), vec3f(0.30, 0.43, 0.56), smoothstep(0.38, 0.85, dot(seen, vec3f(0.21, 0.72, 0.07))));
    let shine = pow(max(dot(n, normalize(vec3f(-0.50, -0.55, 1.0))), 0.0), 22.0);
    let light = 0.13 + 0.12 * (1.0 - body) + (0.4 + 0.85 * body) * shine;
    let shade = 0.42 * body * clamp(-lean.y, 0.0, 1.0) * smoothstep(0.35, 1.0, tilt);
    let a = cover * in.strength;
    return vec4f(mix(seen * (1.0 - shade), pale, min(light, 0.95)) * a, a);
}
