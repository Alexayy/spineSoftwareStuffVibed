use super::*;
mod extended;
mod physics;
use crate::math::shortest;

impl Rig {
    pub(super) fn constrain(
        &self,
        pose: &mut Pose,
        order: &[&Bone],
        channels: &mut Channels,
        skins: &[&Skin],
        tick: i64,
        motion: crate::player::physics::Motion<'_>,
    ) -> Result<()> {
        let mut simulation = physics::Simulation::new(self, motion, tick);
        let mut setup: Option<Locals> = None;
        for c in &self.constraints {
            if pose.inactive_constraints.contains(&c.id) {
                continue;
            }
            let mix = match channels.get(&Target::Mix { constraint: c.id }) {
                Some(Value::Scalar(v)) => v.clamp(0., 1.),
                _ => c.mix,
            };
            if mix == 0. {
                continue;
            }
            let local = |id: BoneId| {
                pose.locals
                    .get(&id)
                    .copied()
                    .ok_or_else(|| format!("Missing local pose for {id}"))
            };
            let parent_inv = |id: BoneId| -> Result<Affine> {
                if let Some(id) = self.bone(id)?.parent {
                    pose.world
                        .get(&id)
                        .ok_or("Missing parent transform")?
                        .inverse()
                } else {
                    Ok(Affine::default())
                }
            };
            // Physics reads its own parameters at each historical substep.
            // The other solvers consume an isolated copy at the current tick.
            let mut animated = None;
            if !matches!(c.solver, Solver::Physics { .. } | Solver::Dynamics { .. }) {
                let first = Target::Parameter {
                    constraint: c.id,
                    parameter: Parameter::Softness,
                };
                for (&target, value) in channels.range(first..) {
                    let Target::Parameter {
                        constraint,
                        parameter,
                    } = target
                    else {
                        break;
                    };
                    if constraint != c.id {
                        break;
                    }
                    let Value::Scalar(v) = value else {
                        return Err("Expected scalar solver parameter".into());
                    };
                    let solver = animated.get_or_insert_with(|| c.solver.clone());
                    *parameter
                        .field(solver)
                        .ok_or("Parameter unavailable for this solver")? = parameter.clamp(*v);
                }
            }
            let solver = animated.as_ref().unwrap_or(&c.solver);
            match *solver {
                Solver::IkChain { .. } => extended::reach(self, pose, solver, mix)?,
                Solver::Transform { .. } => extended::copy(self, pose, solver, mix)?,
                Solver::Slider { .. } => extended::slider(self, pose, channels, &c.solver, mix)?,
                Solver::Dynamics { .. } | Solver::Physics { .. } => {
                    simulation.apply(pose, c.id, solver, mix)?
                }
                Solver::Ik {
                    bone,
                    child,
                    target,
                    bend_positive,
                } => {
                    let goal = pose.world.get(&target).ok_or("Missing IK target")?;
                    let goal = parent_inv(bone)?.point([goal.x, goal.y]);
                    let mut upper = local(bone)?;
                    let rotation = if let Some(child) = child {
                        let mut lower = local(child)?;
                        let (a, b) =
                            ik::solve(upper, lower, self.bone(child)?.length, goal, bend_positive)?;
                        lower.rotation = lerp(lower.rotation, b, mix);
                        pose.locals.insert(child, lower);
                        a
                    } else {
                        ik::aim(upper, goal)
                    };
                    upper.rotation = lerp(upper.rotation, rotation, mix);
                    pose.locals.insert(bone, upper);
                }
                Solver::Copy {
                    bone,
                    target,
                    channel,
                    offset,
                } => {
                    let mut t = local(bone)?;
                    let value = local(target)?.get(channel) + offset;
                    t.set(channel, lerp(t.get(channel), value, mix));
                    pose.locals.insert(bone, t);
                }
                Solver::Follow { path, .. } | Solver::PathChain { path, .. } => {
                    let original = self
                        .attachments
                        .iter()
                        .find(|a| a.id == path)
                        .ok_or("Missing path")?;
                    let slot = self
                        .slots
                        .iter()
                        .find(|s| s.id == original.slot)
                        .ok_or("Missing path slot")?;
                    let active = match channels.get(&Target::Attachment { slot: slot.id }) {
                        Some(Value::Attachment(id)) => *id,
                        _ => slot.attachment,
                    };
                    // Deactivating a path intentionally bypasses its constraint.
                    if active != Some(path) {
                        continue;
                    }
                    let id = resolve(skins, path);
                    let a = self
                        .attachments
                        .iter()
                        .find(|a| a.id == id)
                        .ok_or("Missing path variant")?;
                    let Shape::Path { closed, .. } = &a.shape else {
                        continue;
                    };
                    let points = geometry::Palette::new(self, &pose.world)
                        .auxiliary(slot.bone, a, channels)?;
                    let Solver::Follow {
                        bone,
                        position,
                        rotate,
                        ..
                    } = *solver
                    else {
                        extended::path(self, pose, solver, &points, *closed, mix)?;
                        pose.world = world(order, Some(&pose.locals))?;
                        continue;
                    };
                    let (p, d) = along(&points, *closed, position)?;
                    let inv = parent_inv(bone)?;
                    let [x, y] = inv.point(p);
                    let mut t = local(bone)?;
                    if rotate {
                        let vx = inv.a * d[0] + inv.c * d[1];
                        let vy = inv.b * d[0] + inv.d * d[1];
                        let angle = vy.atan2(vx).to_degrees()
                            - t.shear_x
                            - if t.scale_x < 0. { 180. } else { 0. };
                        t.rotation += shortest(angle - t.rotation) * mix;
                    }
                    t.x = lerp(t.x, x, mix);
                    t.y = lerp(t.y, y, mix);
                    pose.locals.insert(bone, t);
                }
                Solver::Spring {
                    bone,
                    stiffness,
                    damping,
                    force,
                } => {
                    let mut t = local(bone)?;
                    t.rotation +=
                        spring(tick - motion.reset(tick), stiffness, damping, force) * mix;
                    pose.locals.insert(bone, t);
                }
                Solver::Driver {
                    source,
                    channel,
                    min,
                    max,
                    clip,
                } => {
                    let setup =
                        setup.get_or_insert_with(|| order.iter().map(|b| (b.id, b.rest)).collect());
                    let clip = self.clip(clip)?;
                    let phase = ((local(source)?.get(channel) - min) / (max - min)).clamp(0., 1.);
                    let tick = (phase * clip.duration as f64).round() as i64;
                    for track in &clip.tracks {
                        // Sample sparse tracks only. Never recursively apply the
                        // driver's clip as another fully constrained rig.
                        if let (Target::Bone { bone, channel }, Some(Value::Scalar(v))) =
                            (track.target, track.sample(tick))
                        {
                            let setup = setup
                                .get(&bone)
                                .ok_or("Missing driver destination")?
                                .get(channel);
                            let to = if channel.is_scale() {
                                setup * v
                            } else {
                                setup + v
                            };
                            let t = pose
                                .locals
                                .get_mut(&bone)
                                .ok_or("Missing driver destination")?;
                            t.set(channel, lerp(t.get(channel), to, mix));
                        }
                    }
                }
            }
            pose.world = world(order, Some(&pose.locals))?;
        }
        Ok(())
    }
}

/// Unit mass, constant forcing torque, semi-implicit Euler. The state pair
/// (offset, velocity) advances by the same affine map every 1/120 second.
/// Integer powering skips directly to any step without accumulating seek state.
fn spring(tick: i64, k: f64, damping: f64, force: f64) -> f64 {
    let h = 1. / 120.;
    let f = (-damping * h).exp();
    let mut step = Affine {
        a: 1. - f * k * h * h,
        b: -f * k * h,
        c: f * h,
        d: f,
        x: f * force * h * h,
        y: f * force * h,
    };
    let mut state = Affine::default();
    let mut n = tick / (TICKS_PER_SECOND / 120);
    while n > 0 {
        if n % 2 == 1 {
            state = step * state;
        }
        n /= 2;
        if n > 0 {
            step = step * step;
        }
    }
    state.x
}

fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn mid(a: Point, b: Point) -> Point {
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
}
fn flatten([a, b, c, d]: [Point; 4], depth: u32, out: &mut Vec<Point>) -> Result<()> {
    if out.len() > 131072 {
        return Err("Path subdivision exceeds limit".into());
    }
    let excess = distance(a, b) + distance(b, c) + distance(c, d) - distance(a, d);
    if depth == 10 || excess < 1e-4 {
        if distance(a, d) > 1e-10 {
            out.push(d);
        }
    } else {
        let (ab, bc, cd) = (mid(a, b), mid(b, c), mid(c, d));
        let (abc, bcd) = (mid(ab, bc), mid(bc, cd));
        let center = mid(abc, bcd);
        flatten([a, ab, abc, center], depth + 1, out)?;
        flatten([center, bcd, cd, d], depth + 1, out)?;
    }
    Ok(())
}
fn along(points: &[Point], closed: bool, position: f64) -> Result<(Point, Point)> {
    let mut line = vec![*points.first().ok_or("Missing path points")?];
    for i in (0..points.len().saturating_sub(2)).step_by(3) {
        let d = points
            .get(i + 3)
            .or_else(|| closed.then_some(&points[0]))
            .ok_or("Incomplete path")?;
        flatten([points[i], points[i + 1], points[i + 2], *d], 0, &mut line)?;
    }
    let total: f64 = line.windows(2).map(|p| distance(p[0], p[1])).sum();
    let mut remaining = total
        * if closed {
            position.rem_euclid(1.)
        } else {
            position
        };
    for (i, seg) in line.windows(2).enumerate() {
        let len = distance(seg[0], seg[1]);
        if remaining <= len || i + 2 == line.len() {
            let dx = (seg[1][0] - seg[0][0]) / len;
            let dy = (seg[1][1] - seg[0][1]) / len;
            return Ok((
                [seg[0][0] + remaining * dx, seg[0][1] + remaining * dy],
                [dx, dy],
            ));
        }
        remaining -= len;
    }
    Err("Path has zero length".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn direct_seek_matches_fixed_integration() {
        let mut y = 0.;
        let mut v = 0.;
        for i in 0..1200 {
            let force = 24.;
            assert!((spring(i * 1000, 8., 4., force) - y).abs() < 1e-10);
            v = (v + (force - 8. * y) / 120.) * (-4_f64 / 120.).exp();
            y += v / 120.;
        }
        assert_eq!(spring(999, 8., 4., 12.), 0.);
        assert!(spring(i64::MAX, 8., 4., 12.).is_finite());
    }
    #[test]
    fn paths_use_length_and_extrapolate() {
        let p = [[0., 0.], [0., 0.], [1., 0.], [10., 0.]];
        for f in [-0.5, 0., 0.5, 1., 1.5] {
            let (v, d) = along(&p, false, f).unwrap();
            assert_eq!(v, [10. * f, 0.]);
            assert_eq!(d, [1., 0.]);
        }
        let closed = [[0., 0.], [0., 5.], [5., 5.]];
        assert_eq!(along(&closed, true, 0.5), along(&closed, true, -0.5));
        assert!(along(&[[0., 0.]; 4], false, 0.5).is_err());
    }
}
