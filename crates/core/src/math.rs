//! Column-vector affine math. Authoring angles are unwrapped degrees.
use crate::{Affine, Inherit, Result, Transform};
use std::ops::Mul;

impl Transform {
    pub fn matrix(self) -> Affine {
        let (sin_x, cos_x) = (self.rotation + self.shear_x).to_radians().sin_cos();
        let (sin_y, cos_y) = (self.rotation + self.shear_y).to_radians().sin_cos();
        Affine {
            a: cos_x * self.scale_x,
            b: sin_x * self.scale_x,
            c: -sin_y * self.scale_y,
            d: cos_y * self.scale_y,
            x: self.x,
            y: self.y,
        }
    }
}

impl Default for Affine {
    fn default() -> Self {
        Self {
            a: 1.,
            b: 0.,
            c: 0.,
            d: 1.,
            x: 0.,
            y: 0.,
        }
    }
}

impl Affine {
    pub fn point(self, [x, y]: [f64; 2]) -> [f64; 2] {
        [
            self.a * x + self.c * y + self.x,
            self.b * x + self.d * y + self.y,
        ]
    }

    pub fn determinant(self) -> f64 {
        self.a * self.d - self.c * self.b
    }

    pub fn inverse(self) -> Result<Self> {
        let det = self.determinant();
        let norm = self
            .a
            .abs()
            .max(self.b.abs())
            .max(self.c.abs())
            .max(self.d.abs());
        if !det.is_finite() || det.abs() <= 1e-12 * norm * norm {
            return Err(
                "SINGULAR_TRANSFORM: cannot invert a collapsed or ill-conditioned axis".into(),
            );
        }
        let inv = Self {
            a: self.d / det,
            b: -self.b / det,
            c: -self.c / det,
            d: self.a / det,
            x: (self.c * self.y - self.d * self.x) / det,
            y: (self.b * self.x - self.a * self.y) / det,
        };
        inv.check()?;
        Ok(inv)
    }

    pub(crate) fn check(self) -> Result<()> {
        if [self.a, self.b, self.c, self.d, self.x, self.y]
            .iter()
            .all(|v| v.is_finite() && v.abs() <= 1e20)
        {
            Ok(())
        } else {
            Err("INVALID_COORDINATE: composed transform exceeds numeric limits".into())
        }
    }

    /// Canonical editing decomposition. Reflection goes on Y, X shear is zero.
    /// A change of basis can lose authored turn counts, so FK never calls this.
    pub fn decompose(self) -> Transform {
        let scale_x = self.a.hypot(self.b);
        let sign = if self.determinant() < 0. { -1. } else { 1. };
        let scale_y = self.c.hypot(self.d) * sign;
        let y_angle = (-self.c * sign).atan2(self.d * sign).to_degrees();
        let rotation = if scale_x == 0. {
            y_angle
        } else {
            self.b.atan2(self.a).to_degrees()
        };
        let shear_y = if scale_y == 0. {
            0.
        } else {
            shortest(y_angle - rotation)
        };
        Transform {
            x: self.x,
            y: self.y,
            rotation,
            scale_x,
            scale_y,
            shear_x: 0.,
            shear_y,
        }
    }
}

pub(crate) fn shortest(deg: f64) -> f64 {
    (deg + 180.).rem_euclid(360.) - 180.
}

impl Mul for Affine {
    type Output = Self;
    fn mul(self, local: Self) -> Self {
        let [x, y] = self.point([local.x, local.y]);
        Self {
            a: self.a * local.a + self.c * local.b,
            b: self.b * local.a + self.d * local.b,
            c: self.a * local.c + self.c * local.d,
            d: self.b * local.c + self.d * local.d,
            x,
            y,
        }
    }
}

impl Affine {
    fn inherited_basis(self, inherit: Inherit) -> Self {
        // Translation always locates the joint along its parent's original axes.
        let mut t = self.decompose();
        match inherit {
            Inherit::Full => return self,
            Inherit::NoRotation => t.rotation = 0.,
            Inherit::NoScale => {
                t.scale_x = 1.;
                t.scale_y = if self.determinant() < 0. { -1. } else { 1. };
                t.shear_y = 0.;
            }
            Inherit::NoReflection => t.scale_y = t.scale_y.abs(),
            Inherit::Translation => return Self::default(),
        }
        t.matrix()
    }

    pub fn compose(self, local: Transform, inherit: Inherit) -> Self {
        if inherit == Inherit::Full {
            return self * local.matrix();
        }
        let mut m = self.inherited_basis(inherit) * local.matrix();
        [m.x, m.y] = self.point([local.x, local.y]);
        m
    }

    pub fn to_local(self, world: Self, inherit: Inherit) -> Result<Transform> {
        let mut t = (self.inherited_basis(inherit).inverse()? * world).decompose();
        [t.x, t.y] = self.inverse()?.point([world.x, world.y]);
        Ok(t)
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reflected_sheared_bases_round_trip() {
        for i in -40..40 {
            let t = i as f64;
            let m = Transform {
                x: t * 3.,
                y: 4. - t,
                rotation: t * 41.,
                scale_x: t * 0.1,
                scale_y: 0.2 * t - 1.,
                shear_x: t,
                shear_y: -0.75 * t,
            }
            .matrix();
            let recomposed = m.decompose().matrix();
            for p in [[0., 0.], [-10., 12.], [3., -7.]] {
                let [x, y] = m.point(p);
                let [u, v] = recomposed.point(p);
                assert!((x - u).hypot(y - v) < 1e-10, "{m:?} != {recomposed:?}");
                if i != 0 && i != 5 {
                    let [u, v] = m.inverse().unwrap().point([x, y]);
                    assert!((u - p[0]).hypot(v - p[1]) < 1e-10);
                } else {
                    assert!(m.inverse().is_err());
                }
            }
        }
    }

    #[test]
    fn composition_applies_local_first() {
        let p = Transform {
            x: 10.,
            y: 1.,
            rotation: 90.,
            scale_x: 2.,
            ..Default::default()
        }
        .matrix();
        let c = Transform {
            x: 2.,
            y: 4.,
            ..Default::default()
        }
        .matrix();
        let [x, y] = (p * c).point([1., 0.]);
        assert!((x - 6.).hypot(y - 7.) < 1e-10);
    }
}
