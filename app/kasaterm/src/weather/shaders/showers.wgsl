@group(0) @binding(0) var<uniform> g: G;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var frame: texture_2d<f32>;

fn grain(p: vec2f) -> f32 {
  var q = fract(p.xyx * vec3f(0.1031, 0.1030, 0.0973));
  q += vec3f(dot(q, q.yzx + 33.33));
  return fract((q.x + q.y) * q.z);
}

fn haze(p: vec2f) -> f32 {
  let cell = floor(p);
  var u = fract(p);
  u = u * u * (3.0 - 2.0 * u);
  return mix(mix(grain(cell), grain(cell + vec2f(1.0, 0.0)), u.x),
             mix(grain(cell + vec2f(0.0, 1.0)), grain(cell + 1.0), u.x), u.y);
}

fn falling(p: vec2f, time: f32, wind: f32, amount: f32, depth: f32) -> f32 {
  let pitch = mix(11.0, 41.0, depth);
  let speed = mix(180.0, 560.0, depth) * (0.75 + amount * 0.4);
  let spacing = mix(72.0, 181.0, depth);
  let laneX = (p.x - wind * p.y) / pitch;
  let grid = vec2f(laneX, (p.y - time * speed) / spacing + grain(vec2f(floor(laneX), depth * 191.0)));
  let id = floor(grid) + depth * 231.0;
  let r = grain(id);
  if (r > 0.16 + 0.67 * amount) { return 0.0; }
  let delta = (fract(grid) - vec2f(0.12 + 0.76 * grain(id + 12.0), 0.33 + 0.58 * grain(id + 17.0))) * vec2f(pitch, spacing);
  let len = mix(5.0, 33.0, depth) * (0.6 + grain(id + 6.0) * 0.8);
  let body = smoothstep(-len, 0.0, delta.y) * (1.0 - smoothstep(0.0, 1.2, delta.y));
  return body * (1.0 - smoothstep(0.0, 0.65 + depth * 0.8, abs(delta.x))) * (0.17 + depth * 0.32);
}

// The approaching drop and its spray share a landing position and a clock.
fn impact(p: vec2f, t: f32, amount: f32, wind: f32, seed: f32) -> f32 {
  if (p.y < -32.0 || p.y > 2.0) { return 0.0; }
  let pitch = 24.0;
  let lane = floor(p.x / pitch);
  var light = 0.0;
  for (var i = -1; i <= 1; i++) {
    let id = lane + f32(i);
    let phase = grain(vec2f(id, seed));
    let clock = t * (0.45 + 1.8 * amount) * (0.8 + 0.5 * phase) + phase;
    let key = vec2f(id + seed, floor(clock));
    let land = (id + 0.12 + 0.76 * grain(key)) * pitch;
    let age = (fract(clock) - 0.48) / ((0.45 + 1.8 * amount) * (0.8 + 0.5 * phase));
    let dx = p.x - land;
    if (age < 0.0) {
      let head = age * 455.0;
      let tail = p.y - head;
      light += (1.0 - smoothstep(0.05, 1.15, abs(dx - wind * p.y))) *
          smoothstep(-16.0, 0.0, tail) * (1.0 - smoothstep(0.0, 1.0, tail));
    } else if (age < 0.26) {
      light += (1.0 - smoothstep(0.0, 1.0, length(vec2f(dx * 0.28, p.y)))) *
          (1.0 - smoothstep(0.0, 0.09, age));
      for (var j = 0; j < 3; j++) {
        let r = grain(key + f32(j) * 9.7 + 3.3);
        let u = age / (0.13 + r * 0.13);
        if (u >= 1.0) { continue; }
        let vx = (f32(j) - 1.0) * (4.0 + 7.0 * r) + wind * 7.0;
        let center = vec2f(vx * u, -4.0 * u * (1.0 - u) * (2.0 + r * 8.0));
        light += (1.0 - smoothstep(0.15, 0.85 + r * 0.7, length(p - vec2f(land, 0.0) - center))) *
            (1.0 - u * u);
      }
    }
  }
  return min(light, 1.0);
}

// A bright lower rim and a dark interior keep the beads legible over both themes.
fn bead(p: vec2f, amount: f32, seed: f32) -> vec2f {
  let grid = p / vec2f(17.0, 21.0);
  let cell = floor(grid) + seed;
  let r = grain(cell);
  if (r > 0.10 + 0.38 * amount) { return vec2f(0.0); }
  var q = (fract(grid) - vec2f(0.2 + 0.6 * grain(cell + 2.0), 0.2 + 0.6 * grain(cell + 4.0)))
      * vec2f(17.0, 21.0) / (0.9 + 2.0 * grain(cell + 8.0));
  q.y = q.y * 0.76;
  let mask = 1.0 - smoothstep(0.58, 1.10, length(q));
  let rim = smoothstep(0.2, 0.86, q.y - 0.28 * q.x);
  let glint = 1.0 - smoothstep(0.0, 0.40, length(q + vec2f(0.23, 0.36)));
  return mask * vec2f(0.025 + 0.19 * smoothstep(0.0, 0.83, -q.y + 0.22 * q.x), rim * 0.52 + glint * 0.32);
}

fn atmosphere(p: vec2f, t: f32, amount: f32, wind: f32, moving: f32, opacity: f32, ink: vec3f, day: f32, veil: f32) -> vec4f {
  let q = p / vec2f(148.0, 73.0) - vec2f(t * (0.06 + 0.11 * wind), t * 0.012);
  let cloud = 0.58 * haze(q) + 0.29 * haze(q * 2.13 + 11.0) + 0.13 * haze(q * 4.31);
  let canopy = 1.0 - smoothstep(24.0, 330.0, p.y);
  let shade = (0.10 + 0.22 * amount) * (0.23 + 0.77 * canopy) * smoothstep(0.11, 0.83, cloud) * opacity * veil;
  let rain = moving * smoothstep(0.28, 1.0, opacity) * (falling(p, t, wind, amount, 0.05) +
      falling(p, t, wind, amount, 0.48) + falling(p, t, wind, amount, 1.0));
  let gleam = min(rain * (1.0 + 0.9 * day), 0.63 + 0.17 * day);
  let sky = mix(vec3f(0.08, 0.14, 0.21), vec3f(0.48, 0.59, 0.70), cloud);
  return vec4f(sky * shade * (1.0 - gleam) + ink * gleam, shade + gleam * (1.0 - shade));
}

// Premultiplied layers keep the underlying terminal and card text visible.
fn wash(color: vec3f, alpha: f32) -> vec4f {
    return vec4f(color * alpha, alpha);
}

fn overLayer(under: vec4f, top: vec4f) -> vec4f {
    return under * (1.0 - top.a) + top;
}

fn cloudField(p: vec2f) -> f32 {
    let warp = haze(p * 0.63);
    let q = p + vec2f(0.74 * warp, 0.32 * warp);
    return 0.56 * haze(q) + 0.28 * haze(q * 2.03 + 9.1) + 0.16 * haze(q * 4.19 + 3.7);
}

fn cloudBank(uv: vec2f, clock: f32, cover: f32, wind: f32) -> vec4f {
    let q = uv * vec2f(3.0, 3.8) - vec2f(clock * (0.047 + 0.09 * wind), clock * 0.009);
    let field = cloudField(q) - uv.y * 0.16;
    let threshold = mix(0.67, 0.23, cover);
    let mass = smoothstep(threshold - 0.085, threshold + 0.13, field);
    let relief = cloudField(q + vec2f(0.11, 0.18)) - field - uv.y * 0.16;
    let light = clamp(0.58 + 1.7 * relief + 0.28 * (1.0 - uv.y), 0.0, 1.0);
    let color = mix(vec3f(0.24, 0.31, 0.41), vec3f(0.83, 0.87, 0.91), light);
    // 밝은 테마의 바탕은 구름보다 밝아 구름이 얼룩으로 앉는다.
    return wash(color, mass * (0.18 + 0.21 * cover) * (1.0 - 0.6 * g.rain.z));
}

fn skyScene(p: vec2f, size: vec2f, clock: f32, variant: f32, wind: f32) -> vec4f {
    let uv = p / size;
    let night = variant >= 5.0 && variant <= 7.0;
    let horizon = variant >= 8.0;
    var cover = min(1.0, variant * 0.25);
    if (night) { cover = (variant - 5.0) * 0.23; }
    if (horizon) { cover = 0.24; }
    var height = 0.23 + 0.018 * sin(clock * 0.08);
    if (horizon) { height = 0.74 + 0.065 * sin(clock * 0.09); }
    let sun = (p - vec2f(0.76, height) * size) / min(size.x, size.y);
    let distanceToSun = length(sun);
    let glow = exp(-distanceToSun * 3.8);
    let disk = 1.0 - smoothstep(0.069, 0.080, distanceToSun);
    var sky = wash(vec3f(0.32, 0.67, 0.91), 0.17 * (1.0 - uv.y * 0.65));
    if (night) {
        sky = wash(vec3f(0.095, 0.14, 0.36), 0.34 - 0.13 * uv.y);
        let grid = p / 18.0;
        let cell = floor(grid);
        let star = grain(cell + 61.0);
        let offset = fract(grid) - vec2f(0.18 + 0.64 * star, 0.18 + 0.64 * grain(cell + 3.0));
        let spark = (1.0 - smoothstep(0.016, 0.059, length(offset))) * smoothstep(0.72, 0.85, star);
        sky = overLayer(sky, wash(vec3f(0.76, 0.84, 1.0), spark * (0.54 + 0.17 * sin(clock * 0.8 + star * 97.0))));
        let crescent = disk * smoothstep(0.064, 0.073, length(sun - vec2f(0.033, -0.023)));
        sky = overLayer(sky, wash(vec3f(0.88, 0.90, 1.0), crescent * 0.70 + 0.13 * glow));
    } else {
        if (horizon) {
            var band = mix(vec3f(0.51, 0.34, 0.62), vec3f(1.0, 0.50, 0.20), smoothstep(0.0, 0.82, uv.y));
            if (variant == 8.0) { band = mix(vec3f(0.43, 0.59, 0.77), vec3f(1.0, 0.74, 0.47), uv.y); }
            sky = wash(band, 0.36);
        }
        let angle = atan2(sun.y, sun.x + 0.00001);
        let rays = 0.5 + 0.5 * sin(9.0 * angle + clock * 0.12 + sin(4.0 * angle - clock * 0.09));
        let sunlight = (0.49 * disk + glow * (0.25 + 0.10 * rays)) * (1.0 - cover * cover);
        sky = overLayer(sky, wash(vec3f(1.0, 0.86, 0.55), sunlight));
    }
    if (cover > 0.0) { sky = overLayer(sky, cloudBank(uv, clock, cover, wind)); }
    return sky;
}

// A flake stays in one moving cell throughout its fall. The two depths never share a lattice.
fn flakes(p: vec2f, clock: f32, wind: f32, pitch: f32, speed: f32, density: f32, sizePx: f32, ice: bool) -> f32 {
    var q = p - vec2f(wind * speed * clock, speed * clock);
    if (!ice) { q.x += sin(p.y * 0.017 + clock * 1.3 + pitch) * pitch * 0.20; }
    let grid = q / pitch;
    let cell = floor(grid);
    let noise = grain(cell + pitch);
    let d = (fract(grid) - vec2f(0.22 + 0.56 * grain(cell + 3.0), 0.22 + 0.56 * grain(cell + 8.0))) * pitch;
    let radius = sizePx * (0.48 + noise * 0.80);
    var dist = length(d);
    if (ice) { dist = abs(d.x) + abs(d.y) * 0.76; }
    return (1.0 - smoothstep(radius * 0.3, radius + 0.55, dist)) * step(noise, density);
}

fn snowScene(p: vec2f, size: vec2f, clock: f32, variant: f32, wind: f32, amount: f32, ink: vec3f) -> vec4f {
    let uv = p / size;
    let drift = variant == 4.0 || variant == 5.0;
    let ice = variant >= 6.0;
    var sweep = wind;
    var speed = 52.0;
    var density = 0.5;
    if (variant == 0.0) { density = 0.22; }
    if (variant == 2.0 || variant == 5.0) { density = 0.93; }
    if (drift) { sweep += 1.45; speed = 83.0; }
    if (ice) { speed = 196.0; }
    // 구름이 짙으면 눈송이가 묻히고 뒤의 글자도 뿌옇다.
    var sky = cloudBank(uv, clock, 0.60, sweep) * 0.4;
    if (variant == 3.0) { sky = skyScene(p, size, clock, 1.0, wind); }
    let farSnow = flakes(p, clock, sweep, 16.0, speed * 0.56, density, 1.10, ice);
    var nearSnow = flakes(p + 19.0, clock, sweep, 32.0, speed, density, 2.6, ice);
    if (variant == 8.0) { nearSnow = flakes(p, clock, wind, 23.0, 330.0, 0.57, 3.7, true); }
    if (variant == 7.0) { nearSnow = nearSnow * 0.55 + falling(p, clock, wind, amount, 0.7); }
    if (variant == 5.0) {
        let veil = cloudField(p / vec2f(110.0, 17.0) - vec2f(clock * 1.3, 0.0));
        sky = overLayer(sky, wash(vec3f(0.78, 0.87, 0.94), 0.31 * veil));
    }
    return overLayer(sky, wash(ink, min(0.86, 0.29 * farSnow + 0.65 * nearSnow)));
}

fn visibilityScene(p: vec2f, size: vec2f, clock: f32, variant: f32, wind: f32) -> vec4f {
    let uv = p / size;
    let drift = clock * (0.05 + 0.14 * wind);
    let q = vec2f(uv.x * 2.7 - drift, uv.y * 5.0);
    let bank = cloudField(q);
    var color = vec3f(0.76, 0.85, 0.88);
    var alpha = 0.10 + 0.39 * smoothstep(0.27, 0.70, bank + 0.12 * uv.y);
    if (variant == 1.0) { color = vec3f(0.83, 0.71, 0.53); alpha = 0.13 + 0.20 * bank; }
    if (variant == 2.0) {
        let plume = cloudField(vec2f(q.x + 0.44 * sin(q.y * 1.5 - clock * 0.21), q.y + clock * 0.18));
        color = mix(vec3f(0.27, 0.23, 0.25), vec3f(0.77, 0.67, 0.61), plume);
        alpha = 0.10 + 0.37 * smoothstep(0.23, 0.70, plume);
    }
    if (variant == 3.0) {
        let dust = flakes(p.yx, clock, 0.08, 13.0, 147.0, 0.43, 1.0, false);
        color = vec3f(0.88, 0.61, 0.31);
        alpha = 0.14 + 0.21 * cloudField(q - vec2f(clock * 0.45, 0.0)) + dust * 0.45;
    }
    return wash(color, alpha);
}

fn windScene(p: vec2f, clock: f32, variant: f32, wind: f32, ink: vec3f) -> vec4f {
    var direction = 1.0;
    if (wind < 0.0) { direction = -1.0; }
    let travel = direction * p.x - clock * (73.0 + variant * 105.0 + abs(wind) * 60.0);
    let lift = 6.0 * sin(p.x * 0.029 + clock * 0.54) + 3.4 * sin(p.x * 0.043 - clock * 0.22);
    let grid = vec2f(travel / 116.0, (p.y + lift) / 28.0);
    let cell = floor(grid);
    let y = 0.20 + 0.60 * grain(cell);
    let x = fract(grid.x);
    let arc = (1.0 - smoothstep(0.005, 0.047, abs(fract(grid.y) - y))) * sin(x * 3.14159);
    let fade = smoothstep(0.16, 0.59, grain(cell + 4.0) + variant * 0.25);
    return wash(ink, arc * fade * (0.39 + 0.21 * variant));
}

fn stormScene(p: vec2f, size: vec2f, clock: f32, variant: f32, wind: f32, ink: vec3f, motion: f32) -> vec4f {
    let uv = p / size;
    var sky = cloudBank(uv, clock, 0.92, wind + 0.3);
    let cell = cloudField(uv * vec2f(2.4, 1.4) + vec2f(clock * 0.09, 0.0));
    let coverage = smoothstep(0.56 - 0.09 * variant, 0.72 - 0.08 * variant, cell);
    let drops = falling(p, clock, wind + 0.11, 0.7, 0.38) + falling(p, clock, wind + 0.16, 1.0, 0.90);
    sky = overLayer(sky, wash(ink, min(0.70, drops * (0.27 + coverage * 0.9))));
    let cycle = clock / (7.5 - variant * 0.72) + 0.14;
    let pulse = exp(-22.0 * fract(cycle)) * smoothstep(0.0, 0.022, fract(cycle)) * motion;
    let origin = 0.14 + 0.72 * grain(vec2f(floor(cycle), 49.0));
    let bend = 0.095 * (haze(vec2f(uv.y * 23.0, floor(cycle))) - 0.5) + 0.12 * uv.y;
    let bolt = (1.0 - smoothstep(0.001, 0.009, abs(uv.x - origin - bend))) * (1.0 - smoothstep(0.05, 0.68, uv.y));
    let glow = exp(-length((uv - vec2f(origin, 0.16)) * vec2f(2.2, 1.5)) * 5.0);
    return overLayer(sky, wash(vec3f(0.83, 0.85, 1.0), pulse * (0.53 * bolt + 0.19 * glow)));
}

fn cyclone(p: vec2f, size: vec2f, clock: f32, variant: f32, wind: f32, ink: vec3f) -> vec4f {
    let uv = p / size;
    let rel = (uv - vec2f(0.56, 0.41)) * vec2f(size.x / size.y, 1.0);
    let radius = length(rel);
    let a = atan2(rel.y, rel.x + 0.00001);
    let turbulence = cloudField(uv * 8.0 + vec2f(clock * 0.035, -clock * 0.021));
    let bands = 0.5 + 0.5 * sin(2.0 * a + 15.0 * radius + 5.0 * turbulence - clock * (0.28 + 0.13 * variant));
    let textureCloud = cloudField(uv * 4.9 + vec2f(bands * 0.6, clock * 0.045));
    var mass = smoothstep(0.13, 0.89, 0.30 * bands + 0.73 * textureCloud + 0.14 * turbulence);
    if (variant == 1.0) { mass *= smoothstep(0.038, 0.095, radius); }
    if (variant == 2.0) {
        let height = clamp(uv.y, 0.0, 1.0);
        let axis = 0.46 + 0.06 * sin(height * 7.0 + clock * 0.45);
        let width = mix(0.31, 0.026, height);
        let curl = 0.5 + 0.5 * sin(height * 65.0 + (uv.x - axis) * 20.0 - clock * 3.3);
        mass = (1.0 - smoothstep(width * 0.62, width, abs(uv.x - axis))) * (0.28 + 0.22 * curl + 0.58 * turbulence);
    }
    let color = mix(vec3f(0.20, 0.25, 0.37), vec3f(0.73, 0.79, 0.85), mass);
    let sky = wash(color, 0.055 + mass * 0.48);
    let spray = falling(p, clock, wind + 0.72, 0.9, 0.6);
    return overLayer(sky, wash(ink, spray * 0.56));
}

fn conditionLayer(p: vec2f, size: vec2f, clock: f32, material: f32, variant: f32, wind: f32, amount: f32, opacity: f32, ink: vec3f, motion: f32) -> vec4f {
    var layer = vec4f(0.0);
    if (material == 1.0) {
        layer = skyScene(p, size, clock, variant, wind);
    } else if (material == 2.0) {
        layer = visibilityScene(p, size, clock, variant, wind);
    } else if (material == 3.0) {
        layer = windScene(p, clock, variant, wind, ink);
    } else if (material == 4.0) {
        layer = snowScene(p, size, clock, variant, wind, amount, ink);
    } else if (material == 5.0) {
        layer = stormScene(p, size, clock, variant, wind, ink, motion);
    } else if (material == 6.0) {
        if (variant == 0.0) {
            layer = skyScene(p, size, clock, 0.0, wind);
            let shimmer = cloudField(p / vec2f(72.0, 13.0) + vec2f(0.0, clock * 0.37));
            layer = overLayer(layer, wash(vec3f(1.0, 0.56, 0.20), shimmer * 0.31 * (p.y / size.y)));
        } else {
            let frost = flakes(p, clock, wind, 31.0, 12.0, 0.60, 2.3, true);
            let edge = min(p, size - p);
            let rim = exp(-max(0.0, min(edge.x, edge.y)) * 0.07);
            layer = wash(vec3f(0.63, 0.84, 0.96), 0.065 + 0.28 * rim * cloudField(p / 15.0) + 0.52 * frost);
        }
    } else {
        layer = cyclone(p, size, clock, variant, wind, ink);
    }
    return layer * (opacity * (0.58 + 0.42 * amount));
}

fn rainRate(amount: f32, variant: f32) -> f32 {
    if (variant == 1.0 || variant == 4.0 || variant == 6.0) { return amount * 0.38; }
    if (variant == 2.0) { return 0.48 + 0.80 * amount; }
    return amount;
}

fn rainSky(p: vec2f, size: vec2f, clock: f32, variant: f32, wind: f32, opacity: f32) -> vec4f {
    if (variant == 3.0) { return skyScene(p, size, clock, 0.0, wind) * opacity; }
    if (variant == 6.0) { return skyScene(p, size, clock, 6.0, wind) * opacity; }
    if (variant == 4.0 || variant == 5.0) {
        let edge = min(p, size - p);
        let rim = exp(-max(0.0, min(edge.x, edge.y)) * 0.085);
        let ice = cloudField(p / 9.0);
        return wash(vec3f(0.63, 0.85, 1.0), rim * ice * opacity * 0.54);
    }
    return vec4f(0.0);
}

fn edge_light(p: vec2f, size: vec2f, mask: f32, time: f32, moving: f32) -> f32 {
    var light = 0.0;
    var lap = fract(time * 0.5);
    var perimeter = 2.0 * (size.x + size.y);
    for (var side = 0; side < 4; side++) {
        var bit = exp2(f32(side));
        if (fract(floor(mask / bit) * 0.5) < 0.25) { continue; }
        var distance = p.y;
        var along = p.x;
        var lengthPx = size.x;
        var offset = 0.0;
        if (side == 1) { distance = size.x - p.x; along = p.y; lengthPx = size.y; offset = size.x; }
        if (side == 2) { distance = size.y - p.y; along = size.x - p.x; offset = size.x + size.y; }
        if (side == 3) { distance = p.x; along = size.y - p.y; lengthPx = size.y; offset = 2.0 * size.x + size.y; }
        if (distance > 3.0) { continue; }
        var position = along / max(1.0, lengthPx);
        if (mask == 15.0) { position = (offset + along) / perimeter; }
        var tail = 1.0 - smoothstep(0.0, 0.24, fract(lap - position + 1.0));
        if (moving < 0.5) { tail = 0.68; }
        light = max(light, tail * (1.0 - smoothstep(0.6 + tail, 1.4 + tail, distance)));
    }
    return light;
}

// 둥근 사각형 안쪽에서 가장 가까운 변까지의 거리(px). 밖은 음수다.
fn rimDistance(p: vec2f, size: vec2f, radius: f32) -> f32 {
    let r = min(radius, 0.5 * min(size.x, size.y));
    let q = abs(p - 0.5 * size) - (0.5 * size - vec2f(r));
    return -(length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - r);
}

// 프로세스바의 색. 테두리도 강조색일 수 있어, 밝은 앞머리는 잉크 쪽으로 밝혀야 선 위에서 보인다.
fn barOver(under: vec3f, ink: vec3f, light: f32) -> vec3f {
    return mix(under, mix(rg.n.yzw, ink, 0.55 * light), light);
}

// 칸 윤곽을 도는 빛 — 지금 탭이 머리처럼 솟은 한 윤곽을 2초에 한 바퀴 돈다. `head` 는 (탭 왼쪽 x, 탭 폭, 머리줄 밑선 높이)이고
// 칸 왼쪽 위에서 잰다.
fn outlineLight(p: vec2f, size: vec2f, head: vec3f, radius: f32, time: f32, moving: f32) -> f32 {
    let left = head.x;
    let right = head.x + head.y;
    let neck = head.z;
    // 탭은 몸 속까지 내려와 있고, 몸은 위 모서리가 각지다.
    let tab = rimDistance(p - vec2f(left, 0.0), vec2f(head.y, neck + 2.0 * radius), radius);
    let slab = rimDistance(p - vec2f(0.0, neck - 2.0 * radius), size - vec2f(0.0, neck - 2.0 * radius), radius);
    let depth = max(tab, min(slab, p.y - neck + 1.5));
    if (depth < -1.0 || depth > 6.0) { return 0.0; }
    let trunk = size.y - neck;
    let corner = vec3f(head.y, head.y + neck, head.y + neck + size.x - right);
    let bottom = corner.z + trunk;
    let total = bottom + size.x + trunk + left + neck;
    var along = 0.0;
    // 목 바로 아래의 탭 안쪽은 아직 탭 옆선에 가깝다.
    if (p.y < neck - 1.5 || (p.y < neck + 6.0 && p.x > left && p.x < right)) {
        let west = p.x - left;
        let east = right - p.x;
        if (p.y <= min(west, east)) { along = west; }
        else if (east < west) { along = corner.x + p.y; }
        else { along = total - p.y; }
    } else {
        let west = p.x;
        let east = size.x - p.x;
        let south = size.y - p.y;
        let lintel = select(p.y - neck, 1e4, p.x > left - 1.0 && p.x < right + 1.0);
        let nearest = min(min(west, east), min(south, lintel));
        if (nearest == lintel) { along = select(total - neck - (left - p.x), corner.y + p.x - right, p.x > left); }
        else if (nearest == east) { along = corner.z + p.y - neck; }
        else if (nearest == south) { along = bottom + size.x - p.x; }
        else { along = bottom + size.x + size.y - p.y; }
    }
    var tail = 1.0 - smoothstep(0.0, 0.24, fract(time * 0.5 - along / total + 1.0));
    if (moving < 0.5) { tail = 0.68; }
    let line = 1.0 - smoothstep(0.6 + 1.2 * tail, 1.4 + 1.2 * tail, abs(depth - 0.4));
    let glow = 0.22 * tail * (1.0 - smoothstep(0.0, 6.0, max(depth, 0.0)));
    return max(tail * line, glow);
}

// 칸 윤곽에 튀는 빗방울 — 방울 하나가 떨어져 닿은 바로 그 자리에서 튄다. `p.y` 0 이 바닥이고 위가 음수, `sky` 는
// 떨어지는 거리다. 돌려주는 값은 (떨어지는 방울, 튄 물).
fn splash(p: vec2f, width: f32, sky: f32, t: f32, amount: f32, wind: f32, seed: f32) -> vec2f {
    if (p.y < -sky || p.y > 2.0 || p.x < 0.0 || p.x > width) { return vec2f(0.0); }
    let pitch = 13.0;
    let speed = 210.0;
    let chance = 0.68 + 0.32 * amount;
    let lift = min(1.0, sky / 14.0);
    let home = floor(p.x / pitch);
    var drop = 0.0;
    var light = 0.0;
    for (var k = -2; k <= 2; k++) {
        let id = home + f32(k);
        let beat = mix(0.95, 1.75, grain(vec2f(id, seed + 5.0))) / (0.75 + 0.5 * amount);
        let clock = t / beat + grain(vec2f(id, seed));
        // 다음에 닿을 방울. 닿는 순간이 튀는 물의 시작과 맞물린다.
        let next = vec2f(id + 0.37 * (floor(clock) + 1.0), seed + 1.0);
        if (grain(next) <= chance) {
            let along = -(1.0 - fract(clock)) * beat * speed - p.y;
            let len = mix(8.0, 13.0, grain(next + 6.0));
            let x = (id + 0.15 + 0.7 * grain(next + 2.0)) * pitch + wind * 0.35 * p.y;
            drop += smoothstep(-0.8, 0.0, along) * (1.0 - smoothstep(0.0, len, along))
                * (1.0 - smoothstep(0.35, 1.15, abs(p.x - x))) * smoothstep(-sky, -sky * 0.72, p.y);
        }
        let key = vec2f(id + 0.37 * floor(clock), seed + 1.0);
        if (grain(key) > chance) { continue; }
        let land = (id + 0.15 + 0.7 * grain(key + 2.0)) * pitch;
        let age = fract(clock) * beat;
        let power = 0.55 + 0.45 * grain(key + 4.0);
        let ring = age / 0.30;
        if (ring < 1.0) {
            let d = length(vec2f((p.x - land) / (1.5 + 6.5 * ring * power), p.y / 1.15));
            light += (1.0 - smoothstep(0.55, 1.0, d)) * (1.0 - ring) * 0.75;
        }
        for (var j = 0; j < 4; j++) {
            let n = grain(key + f32(j) * 9.7 + 3.3);
            let u = age / (0.26 + 0.20 * n);
            if (u >= 1.0) { continue; }
            let lean = (f32(j) - 1.5) / 1.5;
            let center = vec2f(land + (lean * (3.5 + 4.5 * n) * power + wind * 5.0) * u,
                -4.0 * u * (1.0 - u) * (5.5 + 8.0 * n) * power * lift * (1.15 - 0.45 * abs(lean)));
            light += (1.0 - smoothstep(0.55, 1.25 + 0.55 * n * power, length(p - center))) * (1.0 - u * u);
        }
    }
    return min(vec2f(drop, light), vec2f(1.0));
}

// 물빛. 밝은 테마는 바탕이 물빛보다 밝아, 같은 짙기로는 선이 안 보인다. 더 짙은 물빛을 더 진하게 긋는다.
fn waterInk(luminance: f32, day: f32) -> vec3f {
    return mix(vec3f(0.77, 0.87, 0.96), mix(vec3f(0.35, 0.48, 0.60), vec3f(0.17, 0.38, 0.66), day), smoothstep(0.38, 0.85, luminance));
}

// 글자 위를 지나는 물은 옅게 — 어두운 테마의 글자는 밝고, 밝은 테마의 글자는 어둡다.
fn glyphAt(luminance: f32, day: f32) -> f32 {
    return mix(smoothstep(0.42, 0.75, luminance), 1.0 - smoothstep(0.34, 0.66, luminance), day);
}

@fragment
fn fs_showers(in: VOut) -> @location(0) vec4f {
    let px = in.uv * g.res.xy;
    let under = textureSampleLevel(frame, samp, in.uv, 0.0);
    let base = under.rgb;
    let luminance = dot(base, vec3f(0.21, 0.72, 0.07));
    let day = g.rain.z;
    let ink = waterInk(luminance, day);
    let glyph = glyphAt(luminance, day);
    var solid = under.a;
    let owner = region_any(px);
    var col = base;
    if (owner >= 0) {
        if (guarded(px, owner)) { return under; }
        let amount = rg.b[owner].z;
        let opacity = rg.b[owner].w;
        let local = (px - rg.rect[owner].xy) / g.t.z;
        let size = max(rg.rect[owner].zw / g.t.z, vec2f(1.0));
        let material = rg.a[owner].x;
        let variant = rg.a[owner].y;
        let pill = rg.b[owner].y;
        if (pill > 0.0) {
            let cover = clamp(rimDistance(local, size, pill) * g.t.z + 0.5, 0.0, 1.0) * opacity;
            // 탭 글자 위에서는 옅게 — 날씨가 제목을 지우지 않게.
            let keep = 1.0 - 0.75 * glyph;
            if (cover > 0.0) {
                let sky = conditionLayer(local, size, g.t.x, material, variant, g.rain.y, amount, 1.0, ink, g.rain.w);
                col = col * (1.0 - sky.a * cover * keep) + sky.rgb * cover * keep;
            }
        } else if (opacity > 0.0 && pill == 0.0) {
            if (material == 0.0) {
                let rate = rainRate(amount, variant);
                var water = vec2f(0.0);
                if (g.rain.x > 0.5) { water = bead(local, rate, rg.a[owner].w) * opacity; }
                let backdrop = rainSky(local, size, g.t.x, variant, g.rain.y, opacity);
                // 비치는 바탕의 색은 덜 찬 만큼 어둡게 담겨 있다. 그대로 재면 밝은 사이드바에 옅은 물빛이 골라진다.
                let seen = dot(base / max(under.a, 0.001), vec3f(0.21, 0.72, 0.07));
                let tint = waterInk(seen, day);
                // 빗줄기만 둥근 모서리 안에 내린다. 물안개를 깔면 판이 없는 칸에 옅은 네모가 드러난다.
                let shape = clamp(rimDistance(local, size, 6.0) * g.t.z + 0.5, 0.0, 1.0);
                let sky = overLayer(backdrop, atmosphere(px / g.t.z, g.t.x, rate, g.rain.y, g.rain.w, opacity, tint, day, 0.0)) * shape * (1.0 - 0.55 * glyphAt(seen, day) * day);
                col = base * (1.0 - sky.a) + sky.rgb;
                solid = solid * (1.0 - sky.a) + sky.a;
                col = col * (1.0 - water.x - water.y) + vec3f(0.81, 0.90, 0.96) * water.y;
            } else {
                let sky = conditionLayer(local, size, g.t.x, material, variant, g.rain.y, amount, opacity, ink, g.rain.w);
                col = base * (1.0 - sky.a) + sky.rgb;
            }
        }
        if (rg.a[owner].z > 0.0 && pill == 0.0) {
            col = barOver(col, ink, edge_light(local, size, rg.a[owner].z, g.t.x, g.rain.w));
        }
    }
    var covered = false;
    for (var i = 0; i < i32(rg.n.x); i++) {
        if (rg.b[i].y == -5.0 && inside(px, rg.rect[i])) { covered = true; break; }
    }
    // 터미널 글자 뒤 — 칸 바탕색에 가까운 점에만 그린다. 글자와 그림, 칠해진 줄은 제 색 그대로다.
    for (var i = 0; i < i32(rg.n.x); i++) {
        if (covered || rg.b[i].y != -4.0 || !inside(px, rg.rect[i])) { continue; }
        let bare = 1.0 - smoothstep(0.03, 0.13, length(base / max(under.a, 0.001) - rg.c[i].xyz));
        if (bare <= 0.0) { break; }
        let local = (px - rg.rect[i].xy) / g.t.z;
        let size = max(rg.rect[i].zw / g.t.z, vec2f(1.0));
        let shape = clamp(rimDistance(local + vec2f(0.0, 40.0), size + vec2f(0.0, 40.0), g.t.w) * g.t.z + 0.5, 0.0, 1.0);
        let amount = rg.b[i].z;
        var sky = vec4f(0.0);
        if (rg.a[i].x == 0.0) {
            sky = overLayer(rainSky(local, size, g.t.x, rg.a[i].y, g.rain.y, rg.b[i].w),
                atmosphere(px / g.t.z, g.t.x, rainRate(amount, rg.a[i].y), g.rain.y, g.rain.w, rg.b[i].w, ink, day, 0.3 * (1.0 - day)));
        } else {
            sky = conditionLayer(local, size, g.t.x, rg.a[i].x, rg.a[i].y, g.rain.y, amount, rg.b[i].w, ink, g.rain.w);
        }
        sky *= bare * shape * 0.7;
        col = col * (1.0 - sky.a) + sky.rgb;
        break;
    }
    for (var i = 0; i < i32(rg.n.x); i++) {
        if (rg.b[i].y != -3.0 || !inside(px, rg.rect[i])) { continue; }
        let local = (px - rg.rect[i].xy) / g.t.z;
        let size = rg.rect[i].zw / g.t.z;
        let mask = rg.a[i].z;
        var lit = 0.0;
        if (mask == 15.0) {
            let head = vec3f(rg.c[i].x - rg.rect[i].x, -rg.c[i].z, rg.c[i].y - rg.rect[i].y) / g.t.z;
            lit = outlineLight(local, size, head, g.t.w, g.t.x, g.rain.w);
        } else {
            lit = edge_light(local, size, mask, g.t.x, g.rain.w);
        }
        col = barOver(col, ink, lit);
    }
    // 칸 양옆 틈과 맨 윗줄 칸 위로 보이는 바탕의 비. 물안개는 깔지 않는다 — 틈이 몇 px 라 얼룩으로 읽힌다.
    if (g.rain.w > 0.0) {
        var open = 0.0;
        var rate = 0.0;
        for (var i = 0; i < i32(rg.n.x); i++) {
            if (rg.b[i].y != -2.0 || !inside(px, rg.rect[i])) { continue; }
            open = max(open, smoothstep(0.28, 1.0, rg.b[i].w));
            rate = max(rate, rainRate(rg.b[i].z, rg.a[i].y));
        }
        if (open > 0.0) {
            let p = px / g.t.z;
            let rain = falling(p, g.t.x, g.rain.y, rate, 0.05) + falling(p + 5.0, g.t.x, g.rain.y, rate, 0.22)
                + falling(p, g.t.x, g.rain.y, rate, 0.48) + falling(p + 9.0, g.t.x, g.rain.y, rate, 0.75);
            col = mix(col, ink, min(rain * (1.7 + 0.7 * day), 0.8) * open);
        }
        for (var i = 0; i < i32(rg.n.x); i++) {
            let dropAlpha = smoothstep(0.28, 1.0, rg.b[i].w);
            let r = rg.rect[i];
            let local = (px - r.xy) / g.t.z;
            if (rg.b[i].y < -1.5) { continue; }
            if (rg.b[i].y < 0.0) {
                let size = r.zw / g.t.z;
                let hit = splash(local - vec2f(0.0, size.y), size.x, size.y, g.t.x, rainRate(rg.b[i].z, rg.a[i].y),
                    g.rain.y, rg.a[i].w);
                // 뒤쪽 탭 이름과 단추 위를 지나는 방울은 옅게.
                let keep = 1.0 - 0.8 * glyph;
                col = mix(col, ink, max(hit.x * 0.80, hit.y * (0.95 - 0.25 * day)) * keep * dropAlpha);
                continue;
            }
            if (rg.a[i].x != 0.0 || rg.b[i].y > 0.0 || dropAlpha <= 0.0 || local.y < -32.0 || local.y > 2.0 ||
                local.x < 8.0 || local.x > r.z / g.t.z - 8.0) { continue; }
            let hit = impact(local, g.t.x, rainRate(rg.b[i].z, rg.a[i].y), g.rain.y, rg.a[i].w);
            col = mix(col, ink, hit * 0.85 * dropAlpha);
        }
    }
    return over_frame(vec4f(base, solid), col);
}
