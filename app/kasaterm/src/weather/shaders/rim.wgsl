// 테두리를 덮은 물 한 토막씩. 두께가 토막마다 이어져 선 전체가 한 몸으로 보인다. 볼록한 물이라 뒤가 거꾸로 비친다 — 물 안에서
// 칸 테두리 선이 휘어 보인다.

@group(0) @binding(0) var<uniform> g: G;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var frame: texture_2d<f32>;

struct Piece {
    @location(0) head: vec2f,
    @location(1) foot: vec2f,
    @location(2) swell: vec4f, // 안쪽 두께(머리, 발), 바깥쪽 두께(머리, 발)
    @location(3) extra: vec4f, // 안쪽이 진행 방향의 어느 쪽인가(±1), 짙기, 두께가 변하는 정도(머리, 발)
};

struct PV {
    @builtin(position) pos: vec4f,
    @location(0) spot: vec2f,             // 논리 px
    @location(1) off: f32,                // 선에서 떨어진 거리, 안쪽이 양수
    @location(2) swell: vec2f,            // 이 높이의 두께(안쪽, 바깥쪽)
    @location(3) @interpolate(flat) across: vec2f,  // 안쪽을 가리키는 방향
    @location(4) steep: f32,              // 두께가 선을 따라 변하는 정도
    @location(5) @interpolate(flat) strength: f32,
    @location(6) @interpolate(flat) along: vec2f,   // 선을 따라가는 방향
};

@vertex
fn vs_rim(@builtin(vertex_index) vi: u32, piece: Piece) -> PV {
    let end = f32((vi >> 1u) & 1u);
    let inside = f32(vi & 1u);
    let way = piece.foot - piece.head;
    let run = max(length(way), 1e-3);
    let along = way / run;
    let across = vec2f(along.y, -along.x) * -piece.extra.x;
    let swell = vec2f(mix(piece.swell.x, piece.swell.y, end), mix(piece.swell.z, piece.swell.w, end));
    let widest = max(vec2f(max(piece.swell.x, piece.swell.y), max(piece.swell.z, piece.swell.w)), vec2f(0.0)) + 0.8;
    let off = select(-widest.y, widest.x, inside > 0.5);
    let spot = mix(piece.head, piece.foot, end) + across * off;
    var o: PV;
    o.pos = vec4f(spot.x * g.t.z * g.res.z * 2.0 - 1.0, 1.0 - spot.y * g.t.z * g.res.w * 2.0, 0.0, 1.0);
    o.spot = spot;
    o.off = off;
    o.swell = swell;
    o.across = across;
    o.steep = mix(piece.extra.z, piece.extra.w, end);
    o.strength = piece.extra.y;
    o.along = along;
    return o;
}

@fragment
fn fs_rim(in: PV) -> @location(0) vec4f {
    let inner = in.off >= 0.0;
    let thick = select(in.swell.y, in.swell.x, inner);
    let cover = clamp((thick - abs(in.off)) * g.t.z + 0.5, 0.0, 1.0) * smoothstep(0.12, 0.45, thick);
    if (cover <= 0.0) { discard; }
    let rise = in.steep * thick;
    // 물 겉면의 기울기 — 선에서 멀수록 바깥으로, 두께가 줄어드는 쪽으로 눕는다.
    let u = clamp(in.off / max(thick, 1e-3), -1.0, 1.0);
    let lean = in.across * u * 0.95 - in.along * clamp(rise, -1.5, 1.5) * 0.66;
    let tilt = min(length(lean), 1.0);
    let n = normalize(vec3f(lean, sqrt(max(1.0 - tilt * tilt, 0.0)) + 0.2));
    let body = smoothstep(0.5, 1.7, thick);
    let seen = textureSampleLevel(frame, samp, (in.spot - lean * thick * 2.5) * g.t.z * g.res.zw, 0.0).rgb;
    let pale = mix(vec3f(0.80, 0.90, 0.98), vec3f(0.30, 0.43, 0.56), smoothstep(0.38, 0.85, dot(seen, vec3f(0.21, 0.72, 0.07))));
    let shine = pow(max(dot(n, normalize(vec3f(-0.50, -0.55, 1.0))), 0.0), 22.0);
    // 뒤에서 온 빛은 물을 지나 아래쪽 테에 모인다. 위쪽은 그만큼 어둡다.
    let below = clamp(lean.y * 1.25 + 0.12, 0.0, 1.0);
    let light = 0.13 + 0.12 * (1.0 - body) + body * (0.24 * below + 0.66 * below * smoothstep(0.30, 0.95, tilt)) + (0.4 + 0.85 * body) * shine;
    let shade = 0.42 * body * clamp(-lean.y, 0.0, 1.0) * smoothstep(0.35, 1.0, tilt);
    let a = cover * in.strength;
    return vec4f(mix(seen * (1.0 - shade), pale, min(light, 0.95)) * a, a);
}
