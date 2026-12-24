//! The few vector operations posing needs.

/// A point or direction.
pub type Vec3 = [f32; 3];

/// A rotation, `x y z w`.
pub type Quat = [f32; 4];

/// A rotation and a translation, as three rows of four.
pub type Affine = [[f32; 4]; 3];

/// The affine transform that moves nothing.
pub const IDENTITY: Affine = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]];

/// `a · b`.
#[inline]
#[must_use]
pub fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `a × b`.
#[must_use]
pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// `a - b`.
#[must_use]
pub fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

/// `a` moved towards `b` by `t`.
#[must_use]
pub fn lerp(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

/// `v` at length one; zero stays zero.
#[inline]
#[must_use]
pub fn normalize(v: Vec3) -> Vec3 {
    let length = dot(v, v).sqrt();
    if length > 0. {
        v.map(|c| c / length)
    } else {
        v
    }
}

/// The rotation between `a` and `b` at `t`, along the shorter way. Close
/// keys (a clip has thirty a second) need no spherical interpolation.
#[must_use]
pub fn nlerp(a: Quat, b: Quat, t: f32) -> Quat {
    let cosine: f32 = a.iter().zip(b).map(|(a, b)| a * b).sum();
    let sign = if cosine < 0. { -1. } else { 1. };
    let mixed: Quat = std::array::from_fn(|i| a[i] + (b[i] * sign - a[i]) * t);
    let length = mixed.iter().map(|c| c * c).sum::<f32>().sqrt();
    if length > 0. {
        mixed.map(|c| c / length)
    } else {
        a
    }
}

/// The transform that rotates by `q` and then moves by `t`.
#[must_use]
pub fn affine([x, y, z, w]: Quat, t: Vec3) -> Affine {
    [
        [
            1. - 2. * (y * y + z * z),
            2. * (x * y - z * w),
            2. * (x * z + y * w),
            t[0],
        ],
        [
            2. * (x * y + z * w),
            1. - 2. * (x * x + z * z),
            2. * (y * z - x * w),
            t[1],
        ],
        [
            2. * (x * z - y * w),
            2. * (y * z + x * w),
            1. - 2. * (x * x + y * y),
            t[2],
        ],
    ]
}

/// `a` after `b`.
#[must_use]
pub fn compose(a: &Affine, b: &Affine) -> Affine {
    std::array::from_fn(|row| {
        std::array::from_fn(|column| {
            let moved = if column == 3 { a[row][3] } else { 0. };
            a[row][0] * b[0][column] + a[row][1] * b[1][column] + a[row][2] * b[2][column] + moved
        })
    })
}

/// Where `m` takes the point `p`.
#[inline]
#[must_use]
pub fn point(m: &Affine, p: Vec3) -> Vec3 {
    std::array::from_fn(|i| dot([m[i][0], m[i][1], m[i][2]], p) + m[i][3])
}

/// Where `m` turns the direction `d`.
#[inline]
#[must_use]
pub fn direction(m: &Affine, d: Vec3) -> Vec3 {
    std::array::from_fn(|i| dot([m[i][0], m[i][1], m[i][2]], d))
}

/// The camera rotation: the scene turned by `yaw` about the vertical, seen
/// from `pitch` above the horizon (radians). Afterwards `x` points right,
/// `y` up and `z` to the viewer.
#[must_use]
pub fn camera(yaw: f32, pitch: f32) -> Affine {
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    [
        [cy, 0., -sy, 0.],
        [-sp * sy, cp, -sp * cy, 0.],
        [cp * sy, sp, cp * cy, 0.],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Vec3, b: Vec3) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5)
    }

    #[test]
    fn the_camera_turns_the_front_to_the_left_and_looks_down() {
        let front = [0., 0., 1.];
        assert!(close(direction(&camera(0., 0.), front), front));
        assert!(direction(&camera(0.5, 0.), front)[0] < 0.);
        // Seen from above, what is nearer is lower on screen.
        assert!(direction(&camera(0., 0.3), front)[1] < 0.);
        assert!(direction(&camera(0., 0.3), [0., 1., 0.])[2] > 0.);
    }

    #[test]
    fn composing_moves_like_one_after_the_other() {
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let a = affine([0., half, 0., half], [1., 2., 3.]);
        let b = affine([half, 0., 0., half], [-1., 0., 0.5]);
        let p = [0.3, -0.2, 0.9];
        assert!(close(point(&compose(&a, &b), p), point(&a, point(&b, p))));
    }

    #[test]
    fn rotations_mix_along_the_shorter_way() {
        let a = [0., 0., 0., 1.];
        assert!(close(
            direction(
                &affine(nlerp(a, [0., 0., 0., -1.], 0.5), [0.; 3]),
                [1., 0., 0.]
            ),
            [1., 0., 0.]
        ));
    }
}
