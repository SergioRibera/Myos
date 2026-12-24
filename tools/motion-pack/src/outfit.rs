//! The training clothes: shorts and socks, and a cropped top on the female
//! body, cut into the surface at rest.

use myos_motion::math::Vec3;
use myos_motion::{BodyShape, Vertex};

/// 0 below `from`, 1 above `to`, smooth between.
fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// Roughly how far inside the clothes the point at rest `[x, y, z]` is,
/// metres; negative on bare skin.
pub(crate) fn cover(shape: BodyShape, [x, y, z]: Vec3) -> f32 {
    let x = x.abs();
    let female = if shape == BodyShape::Female { 1. } else { 0. };
    let waist = 1.013 + 0.014 * female - 0.012 * smoothstep(0., 0.12, z);
    let hem = 0.732 + 0.035 * female + 0.036 * smoothstep(0.1, 0.21, x);
    let shorts = (waist - y).min(y - hem).min(0.24 - x);
    let socks = 0.09 - y - 0.03 * smoothstep(0.03, 0.18, z);
    let clothes = shorts.max(socks);
    if shape == BodyShape::Male {
        return clothes;
    }
    let strap = 0.107 + 0.07 * (1. - smoothstep(1.25, 1.405, y)) - x;
    let neckline = 1.384 + 0.139 * smoothstep(0., 0.086, x);
    clothes.max((y - 1.218).min(neckline - y).min(strap))
}

/// Where the edge of the clothes crosses the side from `a` to `b`.
pub(crate) fn crossing(shape: BodyShape, a: &Vertex, b: &Vertex) -> f32 {
    let (mut low, mut high) = (0., 1.);
    let inside = cover(shape, a.position) > 0.;
    for _ in 0..12 {
        let middle = f32::midpoint(low, high);
        let at = myos_motion::math::lerp(a.position, b.position, middle);
        if (cover(shape, at) > 0.) == inside {
            low = middle;
        } else {
            high = middle;
        }
    }
    f32::midpoint(low, high)
}
