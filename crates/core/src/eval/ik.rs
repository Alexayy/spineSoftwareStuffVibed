//! IK in the parent frame. Solves a two-link chain analytically for similarity
//! transforms. A nonuniform first bone needs a different reach computation.
use crate::{Result, Transform, math::shortest};

pub(super) fn aim(local: Transform, [x, y]: [f64; 2]) -> f64 {
    let (dx, dy) = (x - local.x, y - local.y);
    if dx.hypot(dy) < 1e-10 || local.scale_x == 0. {
        return local.rotation;
    }
    let target =
        dy.atan2(dx).to_degrees() - local.shear_x - if local.scale_x < 0. { 180. } else { 0. };
    local.rotation + shortest(target - local.rotation)
}

pub(super) fn solve(
    first: Transform,
    second: Transform,
    length: f64,
    target: [f64; 2],
    positive: bool,
) -> Result<(f64, f64)> {
    let m = first.matrix();
    let dx = target[0] - first.x;
    let dy = target[1] - first.y;
    let [u, v] = m.point([second.x, second.y]);
    let x = u - first.x;
    let y = v - first.y;
    let upper = x.hypot(y);
    let lower = (first.scale_x * second.scale_x * length).abs();
    let dist = dx.hypot(dy);
    let mut aligned = first;
    if upper > 1e-9 && dist > 1e-9 {
        let direction = dy.atan2(dx);
        let cosine =
            ((dist * dist + upper * upper - lower * lower) / (2. * upper * dist)).clamp(-1., 1.);
        let bend = if positive ^ (m.determinant() < 0.) {
            1.
        } else {
            -1.
        };
        let angle = direction - bend * cosine.acos() - y.atan2(x);
        aligned.rotation += shortest(angle.to_degrees());
    }
    if length == 0. || second.scale_x == 0. {
        return Ok((aligned.rotation, second.rotation));
    }
    if (first.scale_x.abs() - first.scale_y.abs()).abs() > 1e-9
        || (first.shear_y - first.shear_x).to_radians().sin().abs() > 1e-9
    {
        return Err(
            "UNSUPPORTED_FEATURE: two-bone IK needs uniform upper scale and perpendicular axes"
                .into(),
        );
    }
    let goal = aligned.matrix().inverse()?.point(target);
    Ok((aligned.rotation, aim(second, goal)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_bends_reach_under_reflection() {
        for sx in [-1., 1.] {
            for bend in [true, false] {
                let mut p = Transform {
                    scale_x: sx,
                    ..Default::default()
                };
                let mut c = Transform {
                    x: 3.,
                    ..Default::default()
                };
                (p.rotation, c.rotation) = solve(p, c, 4., [3., 4.], bend).unwrap();
                let [x, y] = (p.matrix() * c.matrix()).point([4., 0.]);
                assert!((x - 3.).hypot(y - 4.) < 1e-8);
                let [u, v] = p.matrix().point([3., 0.]);
                assert_eq!(sx * (4. * u - 3. * v) > 0., bend);
            }
        }
    }
    #[test]
    fn clamp_unreachable_and_handle_zero_lengths() {
        let mut p = Transform::default();
        let mut c = Transform {
            x: 3.,
            ..Default::default()
        };
        (p.rotation, c.rotation) = solve(p, c, 4., [0., 100.], true).unwrap();
        let [x, y] = (p.matrix() * c.matrix()).point([4., 0.]);
        assert!(x.hypot(y - 7.) < 1e-8);
        let (a, b) = solve(p, p, 0., [0., 0.], false).unwrap();
        assert!(a.is_finite() && b.is_finite());
    }
}
