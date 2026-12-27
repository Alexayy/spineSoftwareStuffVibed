//! Bounded reconstruction from a known rest state. Inputs are animated FK
//! before solvers. Writing an offset never feeds it back into the next sample.
use super::*;
use crate::player::physics::{Checkpoint, Motion, spend};

pub(super) struct Simulation<'a> {
    rig: &'a Rig,
    motion: Motion<'a>,
    tick: i64,
    steps: usize,
    work: usize,
}

struct Frame {
    parent: Affine,
    world: Affine,
    local: Transform,
    inherit: Inherit,
}
impl Frame {
    fn sample(chain: &[&Bone], locals: &[Transform]) -> Result<Self> {
        let mut parent = Affine::default();
        for (bone, &local) in chain.iter().zip(locals).take(chain.len() - 1) {
            parent = parent.compose(local, bone.inherit);
            parent.check()?;
        }
        let last = chain.len() - 1;
        let world = parent.compose(locals[last], chain[last].inherit);
        world.check()?;
        Ok(Self {
            parent,
            world,
            local: locals[last],
            inherit: chain[last].inherit,
        })
    }
    fn anchors(&self, length: f64) -> [Point; 3] {
        [
            [self.world.x, self.world.y],
            self.world.point([length, 0.]),
            self.world.point([0., length]),
        ]
    }
    // A translation is expressed in parent axes. At the two local lever tips
    // project tangential acceleration to degrees and radial acceleration to
    // scale change. Shear uses the corresponding axis's angular response.
    fn project(&self, forces: [Point; 3], length: f64, weights: [f64; 7]) -> Result<[f64; 7]> {
        let mut out = [0.; 7];
        if weights[0] > 0. || weights[1] > 0. {
            let inv = self.parent.inverse()?;
            let [x, y] = forces[0];
            out[0] = inv.a * x + inv.c * y;
            out[1] = inv.b * x + inv.d * y;
        }
        if weights[2..].iter().all(|&w| w == 0.) {
            return Ok(out);
        }
        // Rotational and scale edits are in the inherited, potentially
        // reflected local basis. Translation alone always uses the full parent.
        let inv = self
            .parent
            .compose(Transform::default(), self.inherit)
            .inverse()?;
        let m = self.local.matrix();
        for (axis, [u, v, scale]) in [
            [m.a, m.b, self.local.scale_x],
            [m.c, m.d, self.local.scale_y],
        ]
        .into_iter()
        .enumerate()
        {
            let angular = axis == 0 && weights[2] > 0. || weights[5 + axis] > 0.;
            if weights[3 + axis] == 0. && !angular {
                continue;
            }
            let r2 = u * u + v * v;
            if length <= 0. || r2 <= 1e-18 {
                return Err("Physics needs a nonzero bone length and active axis".into());
            }
            let [fx, fy] = forces[axis + 1];
            let x = inv.a * fx + inv.c * fy;
            let y = inv.b * fx + inv.d * fy;
            out[3 + axis] = scale * (u * x + v * y) / (r2 * length);
            out[5 + axis] = ((u * y - v * x) / (r2 * length)).to_degrees();
        }
        out[2] = out[5];
        Ok(out)
    }
}

impl<'a> Simulation<'a> {
    pub(super) fn new(rig: &'a Rig, motion: Motion<'a>, tick: i64) -> Self {
        Self {
            rig,
            motion,
            tick,
            steps: 1_000_000,
            work: 16_000_000,
        }
    }

    pub(super) fn apply(
        &mut self,
        pose: &mut Pose,
        constraint: ConstraintId,
        solver: &Solver,
        mix: f64,
    ) -> Result<()> {
        let single;
        let (bone, drive, config) = match solver {
            Solver::Physics {
                bone,
                force_bone,
                settings,
            } => (*bone, *force_bone, settings.as_ref()),
            Solver::Dynamics {
                bone,
                channel,
                hz,
                stiffness,
                damping,
                mass,
                inertia,
                force,
                limit,
                force_bone,
            } => {
                let i = *channel as usize;
                let mut weights = [0.; 7];
                let mut forces = [0.; 7];
                let mut limits = [1.; 7];
                weights[i] = 1.;
                forces[i] = *force;
                limits[i] = *limit;
                single = PhysicsSettings {
                    hz: *hz,
                    stiffness: *stiffness,
                    damping: *damping,
                    mass: *mass,
                    inertia: *inertia,
                    gravity: 0.,
                    weights,
                    forces,
                    limits,
                    ..Default::default()
                };
                (*bone, *force_bone, &single)
            }
            _ => return Err("Expected a physics solver".into()),
        };
        let length = self.rig.bone(bone)?.length;
        config.validate(length)?;
        if !config.enabled {
            return Ok(());
        }
        let start = self.motion.start(self.tick, config.reset_tick);
        let stride = TICKS_PER_SECOND / i64::from(config.hz);
        let steps =
            usize::try_from((self.tick - start) / stride).map_err(|_| "Invalid physics time")?;
        if steps == 0 {
            return Ok(());
        }
        spend(&mut self.work, self.rig.bones.len())?;
        let bones: BTreeMap<_, _> = self.rig.bones.iter().map(|b| (b.id, b)).collect();
        let mut chain = vec![];
        let mut current = Some(bone);
        while let Some(id) = current {
            if chain.len() >= bones.len() {
                return Err("Cycle in physics parent chain".into());
            }
            let b = *bones.get(&id).ok_or("Missing physics parent")?;
            chain.push(b);
            current = b.parent;
        }
        chain.reverse();
        let mut inputs = chain.clone();
        if let Some(id) = drive
            && !inputs.iter().any(|b| b.id == id)
        {
            inputs.push(*bones.get(&id).ok_or("Missing physics force input")?);
        }
        let rest: Vec<_> = inputs.iter().map(|b| b.rest).collect();
        let mut locals = rest.clone();
        let slots: BTreeMap<_, _> = inputs
            .iter()
            .enumerate()
            .filter(|(_, b)| !pose.inactive_bones.contains(&b.id))
            .map(|(i, b)| (b.id, i))
            .collect();
        let source = drive.and_then(|b| slots.get(&b).copied());
        let history = self
            .motion
            .history(self.rig, &slots, constraint, config, &mut self.work)?;
        let active = history.active_axes(config);
        if active == 0 {
            return Ok(());
        }
        // Budget the full replay even for cache hits. Seeking the same frame
        // must never depend on which poses were previously requested.
        self.steps = self
            .steps
            .checked_sub(steps.saturating_mul(active))
            .ok_or("Physics exceeds 1,000,000 axis steps in one pose")?;
        spend(
            &mut self.work,
            (steps + 1).saturating_mul(history.cost() + inputs.len()),
        )?;
        let dt = 1. / config.hz as f64;
        let cache = self.motion.cache();
        let saved = cache.and_then(|(store, clip)| store.nearest(constraint, clip, start, steps));
        let setup = config;
        let mut config = setup.clone();
        let (first, mut offsets, mut velocities, mut previous, mut speeds) = if let Some(p) = saved
        {
            (p.step, p.offsets, p.velocities, p.previous, p.speeds)
        } else {
            history.sample(&rest, &mut locals, &mut config, self.tick - start)?;
            (
                0,
                [0.; 7],
                [0.; 7],
                Frame::sample(&chain, &locals)?.anchors(length),
                [[0.; 2]; 3],
            )
        };
        for step in first + 1..=steps {
            let at = start + step as i64 * stride;
            config.clone_from(setup);
            history.sample(&rest, &mut locals, &mut config, self.tick - at)?;
            let denominator = config.mass + dt * config.damping + dt * dt * config.stiffness;
            let field = [
                config.wind * config.reference_scale,
                -config.gravity * config.reference_scale,
            ];
            let frame = Frame::sample(&chain, &locals)?;
            let anchors = frame.anchors(length);
            let mut loads = [field; 3];
            for n in 0..3 {
                for j in 0..2 {
                    let v = (anchors[n][j] - previous[n][j]) / dt;
                    // Convert the change in carrier velocity to an impulse.
                    loads[n][j] -= config.mass * config.inertia * (v - speeds[n][j]) / dt;
                    speeds[n][j] = v;
                }
            }
            previous = anchors;
            let external = frame.project(loads, length, config.weights)?;
            for (i, ch) in Channel::ALL.into_iter().enumerate() {
                if config.weights[i] == 0. {
                    offsets[i] = 0.;
                    velocities[i] = 0.;
                    continue;
                }
                let input = source.map_or(0., |n| {
                    let setup = rest[n].get(ch);
                    let v = locals[n].get(ch);
                    if ch.is_scale() && setup != 0. {
                        v / setup - 1.
                    } else {
                        v - setup
                    }
                });
                let total = config.forces[i] + input + external[i];
                // Implicit Euler remains stable at high stiffness and low mass.
                let v = (config.mass * velocities[i]
                    + dt * (total - config.stiffness * offsets[i]))
                    / denominator;
                let x = offsets[i] + dt * v;
                if !x.is_finite() || !v.is_finite() {
                    return Err("Physics step exceeds finite range".into());
                }
                let limit = config.limits[i];
                offsets[i] = x.clamp(-limit, limit);
                velocities[i] = if x.abs() > limit { 0. } else { v };
            }
        }
        if let Some((store, clip)) = cache
            && steps != first
        {
            store.store(Checkpoint {
                constraint,
                clip,
                start,
                step: steps,
                offsets,
                velocities,
                previous,
                speeds,
            });
        }
        // Output weights can change between substeps, independently of integration.
        if first == steps || (self.tick - start) % stride != 0 {
            config.clone_from(setup);
            history.sample(&rest, &mut locals, &mut config, 0)?;
        }
        let t = pose.locals.get_mut(&bone).ok_or("Missing physics joint")?;
        for (i, ch) in Channel::ALL.into_iter().enumerate() {
            if config.weights[i] > 0. {
                t.set(ch, t.get(ch) + mix * config.weights[i] * offsets[i]);
            }
        }
        Ok(())
    }
}
