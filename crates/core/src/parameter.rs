//! Numeric solver inputs. Parameter keys are absolute values in setup units.
//! Blends use the setup amount as their reference, just like constraint mixes.
use crate::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Parameter {
    Softness,
    Position,
    Spacing,
    Offset,
    TranslateMix,
    RotateMix,
    Stiffness,
    Damping,
    Mass,
    Inertia,
    Wind,
    Gravity,
    ReferenceScale,
    Weight(Channel),
    Force(Channel),
    Limit(Channel),
    TransformOffset(Channel),
}

impl Parameter {
    pub fn range(self) -> (f64, f64) {
        use Parameter::*;
        match self {
            Weight(_) | RotateMix | TranslateMix | Inertia => (0., 1.),
            Softness => (0., 1e9),
            Stiffness => (0., 1e6),
            Damping => (0., 1e5),
            Mass => (0.01, 10000.),
            ReferenceScale => (1e-6, 1e6),
            Limit(_) => (f64::MIN_POSITIVE, 1e9),
            _ => (-1e9, 1e9),
        }
    }
    pub(crate) fn clamp(self, value: f64) -> f64 {
        let (lo, hi) = self.range();
        value.clamp(lo, hi)
    }

    pub(crate) fn physics(self, s: &mut PhysicsSettings) -> Option<&mut f64> {
        use Parameter::*;
        Some(match self {
            Stiffness => &mut s.stiffness,
            Damping => &mut s.damping,
            Mass => &mut s.mass,
            Inertia => &mut s.inertia,
            Wind => &mut s.wind,
            Gravity => &mut s.gravity,
            ReferenceScale => &mut s.reference_scale,
            Weight(ch) => &mut s.weights[ch as usize],
            Force(ch) => &mut s.forces[ch as usize],
            Limit(ch) => &mut s.limits[ch as usize],
            _ => return None,
        })
    }

    pub(crate) fn field(self, solver: &mut Solver) -> Option<&mut f64> {
        use Parameter::*;
        use Solver::*;
        Some(match (self, solver) {
            (
                Softness,
                IkChain {
                    softness,
                    stretch: false,
                    ..
                },
            ) => softness,
            (Position, Follow { position, .. } | PathChain { position, .. }) => position,
            (Spacing, PathChain { spacing, .. }) => spacing,
            (Offset, Copy { offset, .. } | PathChain { offset, .. }) => offset,
            (TranslateMix, PathChain { translate_mix, .. }) => translate_mix,
            (RotateMix, PathChain { rotate_mix, .. }) => rotate_mix,
            (Weight(ch), Transform { weights, .. }) => &mut weights[ch as usize],
            (TransformOffset(ch), Transform { offsets, .. }) => &mut offsets[ch as usize],
            (Stiffness, Dynamics { stiffness, .. }) => stiffness,
            (Damping, Dynamics { damping, .. }) => damping,
            (Mass, Dynamics { mass, .. }) => mass,
            (Inertia, Dynamics { inertia, .. }) => inertia,
            (Force(ch), Dynamics { channel, force, .. }) => {
                return (ch == *channel).then_some(force);
            }
            (Limit(ch), Dynamics { channel, limit, .. }) => {
                return (ch == *channel).then_some(limit);
            }
            (_, Physics { settings, .. }) => return self.physics(settings),
            _ => return None,
        })
    }
}

impl Solver {
    pub fn parameter(&self, parameter: Parameter) -> Option<f64> {
        parameter.field(&mut self.clone()).copied()
    }
    /// Only expose keys that make sense for the active solver and mode.
    pub fn parameters(&self) -> Vec<(Parameter, f64)> {
        use Parameter::*;
        let mut copy = self.clone();
        [
            Softness,
            Position,
            Spacing,
            Offset,
            TranslateMix,
            RotateMix,
            Stiffness,
            Damping,
            Mass,
            Inertia,
            Wind,
            Gravity,
            ReferenceScale,
        ]
        .into_iter()
        .chain(
            Channel::ALL
                .into_iter()
                .flat_map(|c| [Weight(c), TransformOffset(c), Force(c), Limit(c)]),
        )
        .filter_map(|p| p.field(&mut copy).map(|v| (p, *v)))
        .collect()
    }
}
