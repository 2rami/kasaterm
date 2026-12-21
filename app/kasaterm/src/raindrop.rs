//! 물이 차오르는 물방울 — 업데이트 받는 중·사용량의 몫. 카사가 우산이라 차오르는 양을 비로 말한다. 그림은 24 칸
//! SVG 한 벌로 짓고 크기마다 한 번만 래스터된다.

/// 물방울 몸 — 아래 둥근 부분의 중심·반지름. 뾰족한 끝은 중심에서 반지름의 `TIP` 배 위다.
const CX: f32 = 12.0;
const CY: f32 = 14.6;
const R: f32 = 6.6;
const TIP: f32 = 1.7;

/// 물방울 윤곽 경로. 끝에서 내려오는 두 직선이 원에 접하고, 아래는 원호다.
fn outline() -> String {
    let d = R * TIP;
    let (s, c) = (R / d).acos().sin_cos();
    let (lx, rx, ty) = (CX - R * s, CX + R * s, CY - R * c);
    format!("M{CX} {:.2} L{rx:.2} {ty:.2} A{R} {R} 0 1 1 {lx:.2} {ty:.2} Z", CY - d)
}

/// 몫 `p`(0..=1)만큼 물이 찬 물방울. 윤곽은 `track` 진하기로 늘 보이고, 수면은 `phase` 로 물결 자리가 밀린다 —
/// 받는 양이 늘 때마다 장이 바뀌어 수면이 일렁인다.
pub(crate) fn fill_svg(p: f32, phase: f32, track: f32) -> String {
    let path = outline();
    let (top, bottom) = (CY - R * TIP, CY + R);
    let p = p.clamp(0.0, 1.0);
    let water = if p <= 0.0 {
        String::new()
    } else if p >= 1.0 {
        format!(r##"<path d="{path}" fill="#fff"/>"##)
    } else {
        let level = bottom - p * (bottom - top);
        let mut d = String::new();
        for i in 0..=20 {
            let x = 2.0 + i as f32;
            let y = level + 0.7 * (x / 20.0 * std::f32::consts::TAU + phase).sin();
            d.push_str(&format!("{}{x:.2} {y:.2} ", if i == 0 { "M" } else { "L" }));
        }
        format!(r##"<path d="{d}L22 24 L2 24 Z" fill="#fff" clip-path="url(#drop)"/>"##)
    };
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><defs><clipPath id="drop"><path d="{path}"/></clipPath></defs>{water}<path d="{path}" fill="none" stroke="#fff" stroke-opacity="{track}" stroke-width="1.6" stroke-linejoin="round"/></svg>"##
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opaque(svg: &str) -> usize {
        let px = crate::gpu::GpuRenderer::rasterize_icon(svg, 48).expect("raster");
        px.chunks_exact(4).filter(|p| p[3] > 200).count()
    }

    #[test]
    fn a_drop_holds_more_water_the_fuller_it_is() {
        let (empty, half, full) = (opaque(&fill_svg(0.0, 0.0, 0.45)), opaque(&fill_svg(0.5, 0.0, 0.45)), opaque(&fill_svg(1.0, 0.0, 0.45)));
        assert!(empty < half && half < full, "{empty} < {half} < {full}");
    }
}
