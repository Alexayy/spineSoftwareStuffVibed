use super::*;

impl Rig {
    /// Eligible endpoints in hierarchy order, bounded like the chain solver.
    pub fn chain_tips(&self, root: BoneId) -> Vec<(BoneId, String)> {
        let mut depths = BTreeMap::new();
        let mut out = vec![];
        let Ok(nodes) = self.ordered() else {
            return out;
        };
        for b in nodes {
            if b.inherit != Inherit::Full {
                continue;
            }
            let depth = if b.id == root {
                1
            } else if let Some(&d) = b.parent.and_then(|p| depths.get(&p)) {
                d + 1
            } else {
                continue;
            };
            if depth <= 64 {
                depths.insert(b.id, depth);
                out.push((b.id, b.name.clone()));
            }
        }
        out
    }

    /// Return a continuous parent-to-child path including both endpoints.
    pub fn chain(&self, root: BoneId, tip: BoneId) -> Result<Vec<&Bone>> {
        let mut nodes = vec![];
        let mut id = tip;
        loop {
            if nodes.len() >= 64 {
                return Err("Solver chain exceeds 64 bones".into());
            }
            let bone = self.bone(id)?;
            if bone.inherit != Inherit::Full {
                return Err("Chain solving requires full inheritance".into());
            }
            nodes.push(bone);
            if id == root {
                break;
            }
            id = bone
                .parent
                .ok_or("Chain end must descend from the first bone")?;
        }
        nodes.reverse();
        Ok(nodes)
    }

    /// Capture additive channel offsets that make an absolute copy preserve
    /// the current source and destination relationship.
    pub fn capture_offsets(&self, bone: BoneId, target: BoneId, world: bool) -> Result<[f64; 7]> {
        let (dst, src) = if world {
            let poses = self.setup_world()?;
            let t = |id| {
                poses
                    .get(&id)
                    .copied()
                    .map(Affine::decompose)
                    .ok_or("Unknown transform bone")
            };
            (t(bone)?, t(target)?)
        } else {
            (self.bone(bone)?.rest, self.bone(target)?.rest)
        };
        Ok(Channel::ALL.map(|ch| dst.get(ch) - src.get(ch)))
    }
}

pub(super) fn copy(rig: &Rig, pose: &mut Pose, solver: &Solver, mix: f64) -> Result<()> {
    let Solver::Transform {
        bone,
        target,
        world,
        relative,
        weights,
        offsets,
    } = *solver
    else {
        return Err("Expected transform constraint".into());
    };
    if weights == [0.; 7] {
        return Ok(());
    }
    let (mut dst, src) = if world {
        (
            pose.world[&bone].decompose(),
            pose.world[&target].decompose(),
        )
    } else {
        (pose.locals[&bone], pose.locals[&target])
    };
    for (i, ch) in Channel::ALL.into_iter().enumerate() {
        let from = dst.get(ch);
        let base = if relative {
            if ch.is_scale() {
                from * src.get(ch)
            } else {
                from + src.get(ch)
            }
        } else {
            src.get(ch)
        };
        let mut delta = base + offsets[i] - from;
        if world && ch == Channel::Rotation && !relative {
            delta = shortest(delta);
        }
        dst.set(ch, from + delta * mix * weights[i]);
    }
    if world {
        let b = rig.bone(bone)?;
        if let Some(parent) = b.parent {
            dst = pose.world[&parent].to_local(dst.matrix(), b.inherit)?;
        }
    }
    pose.locals.insert(bone, dst);
    Ok(())
}

pub(super) fn slider(
    rig: &Rig,
    pose: &mut Pose,
    channels: &mut Channels,
    solver: &Solver,
    mix: f64,
) -> Result<()> {
    let Solver::Slider {
        source,
        channel,
        min,
        max,
        clip,
        world,
        looping,
        additive,
        start,
        end,
        fixed_tick,
    } = *solver
    else {
        return Err("Expected slider".into());
    };
    let input = if world {
        pose.world[&source].decompose()
    } else {
        pose.locals[&source]
    };
    let phase = (input.get(channel) - min) / (max - min);
    let phase = if looping {
        phase.rem_euclid(1.)
    } else {
        phase.clamp(0., 1.)
    };
    let tick = fixed_tick.unwrap_or_else(|| lerp(start as f64, end as f64, phase).round() as i64);
    for track in &rig.clip(clip)?.tracks {
        let Some(v) = rig.sample_track(track, tick)? else {
            continue;
        };
        match (track.target, v) {
            (Target::Bone { bone, channel }, Value::Scalar(v)) => {
                let initial = rig.bone(bone)?.rest.get(channel);
                let absolute = if channel.is_scale() {
                    initial * v
                } else {
                    initial + v
                };
                let t = pose
                    .locals
                    .get_mut(&bone)
                    .ok_or("Missing slider destination")?;
                let from = t.get(channel);
                let to = if additive {
                    from + absolute - initial
                } else {
                    absolute
                };
                t.set(channel, lerp(from, to, mix));
            }
            (Target::Mix { .. } | Target::Parameter { .. }, _) => {
                return Err("Sliders cannot drive solver mixes".into());
            }
            (other, v) => rig.apply_channel(channels, other, v, mix, additive)?,
        }
    }
    Ok(())
}

impl Pose {
    /// Adaptive world-space length of the active cubic after FFD and skinning.
    pub fn path_length(&self, id: AttachmentId, closed: bool) -> Result<f64> {
        let points = self.auxiliary.get(&id).ok_or("Path is inactive")?;
        let extra = usize::from(!closed);
        if points.len() < 3 + extra || !(points.len() - extra).is_multiple_of(3) {
            return Err("Invalid cubic point count".into());
        }
        Ok(ArcPath::new(points, closed)?.length)
    }
}

/// Shared world-space path cache for every bone of a path constraint.
struct ArcPath {
    points: Vec<Point>,
    lengths: Vec<f64>,
    length: f64,
    closed: bool,
}
impl ArcPath {
    fn new(points: &[Point], closed: bool) -> Result<Self> {
        let mut line = vec![*points.first().ok_or("Empty path")?];
        for i in (0..points.len().saturating_sub(2)).step_by(3) {
            let d = points
                .get(i + 3)
                .or_else(|| closed.then_some(&points[0]))
                .ok_or("Incomplete path")?;
            flatten([points[i], points[i + 1], points[i + 2], *d], 0, &mut line)?;
        }
        let mut lengths = vec![0.];
        let mut length = 0.;
        for w in line.windows(2) {
            length += distance(w[0], w[1]);
            lengths.push(length);
        }
        if length <= 1e-10 || !length.is_finite() {
            return Err("Degenerate path".into());
        }
        Ok(Self {
            points: line,
            lengths,
            length,
            closed,
        })
    }
    fn at(&self, distance: f64) -> (Point, Point) {
        let distance = if self.closed {
            distance.rem_euclid(self.length)
        } else {
            distance
        };
        let i = self
            .lengths
            .partition_point(|x| *x < distance)
            .clamp(1, self.points.len() - 1);
        let len = self.lengths[i] - self.lengths[i - 1];
        let a = self.points[i - 1];
        let b = self.points[i];
        let unit = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
        let d = distance - self.lengths[i - 1];
        ([a[0] + unit[0] * d, a[1] + unit[1] * d], unit)
    }
}

pub(super) fn path(
    rig: &Rig,
    pose: &mut Pose,
    solver: &Solver,
    points: &[Point],
    closed: bool,
    mix: f64,
) -> Result<()> {
    let Solver::PathChain {
        bone,
        tip,
        position,
        percent,
        spacing,
        spacing_mode,
        rotation,
        offset,
        translate_mix,
        rotate_mix,
        ..
    } = *solver
    else {
        return Err("Expected path chain".into());
    };
    let curve = ArcPath::new(points, closed)?;
    let chain = rig.chain(bone, tip)?;
    let lengths: Vec<_> = chain
        .iter()
        .map(|b| {
            let w = pose.world[&b.id];
            w.a.hypot(w.b) * b.length
        })
        .collect();
    let total = lengths.iter().sum::<f64>();
    let mut at = if percent {
        position * curve.length
    } else {
        position
    };
    for (b, len) in chain.into_iter().zip(lengths) {
        let (point, mut direction) = curve.at(at);
        at += match spacing_mode {
            Spacing::Fixed => spacing,
            Spacing::Percent => spacing * curve.length,
            Spacing::Length => len + spacing,
            Spacing::Proportional => spacing * curve.length * len / total.max(1e-10),
        };
        if matches!(rotation, PathRotation::Chain | PathRotation::ChainScale) {
            let (next, _) = curve.at(at);
            direction = [next[0] - point[0], next[1] - point[1]];
        }
        let parent = b.parent.map(|id| pose.world[&id]).unwrap_or_default();
        let inv = parent.inverse()?;
        let [x, y] = inv.point(point);
        let mut t = pose.locals[&b.id];
        t.x = lerp(t.x, x, translate_mix * mix);
        t.y = lerp(t.y, y, translate_mix * mix);
        let dx = inv.a * direction[0] + inv.c * direction[1];
        let dy = inv.b * direction[0] + inv.d * direction[1];
        if rotation != PathRotation::None && dx.hypot(dy) > 1e-10 {
            let angle = dy.atan2(dx).to_degrees() - t.shear_x + offset
                - if t.scale_x < 0. { 180. } else { 0. };
            t.rotation += shortest(angle - t.rotation) * mix * rotate_mix;
            if rotation == PathRotation::ChainScale && b.length > 1e-10 {
                let sx = dx.hypot(dy) / b.length * if t.scale_x < 0. { -1. } else { 1. };
                t.scale_x = lerp(t.scale_x, sx, mix * rotate_mix);
            }
        }
        pose.locals.insert(b.id, t);
        pose.world.insert(b.id, parent * t.matrix());
    }
    Ok(())
}

pub(super) fn reach(rig: &Rig, pose: &mut Pose, solver: &Solver, mix: f64) -> Result<()> {
    let Solver::IkChain {
        bone,
        tip,
        target,
        bend_positive,
        stretch,
        compress,
        uniform,
        softness,
    } = *solver
    else {
        return Err("Expected IK chain".into());
    };
    let chain = rig.chain(bone, tip)?;
    let mut locals: Vec<_> = chain.iter().map(|b| pose.locals[&b.id]).collect();
    let target = pose.world[&target];
    let parent = chain[0]
        .parent
        .map(|id| pose.world[&id])
        .unwrap_or_default();
    let mut goal = parent.inverse()?.point([target.x, target.y]);
    let origin = [locals[0].x, locals[0].y];
    let dist = distance(origin, goal);
    let length = chain.last().unwrap().length;
    let mut reach = 0.;
    let mut basis = Affine::default();
    for (i, t) in locals.iter().enumerate() {
        basis = basis * t.matrix();
        let next = locals.get(i + 1).map_or([length, 0.], |u| [u.x, u.y]);
        reach += distance([basis.x, basis.y], basis.point(next));
    }
    if reach > 1e-9 {
        if (stretch && dist > reach) || (compress && dist < reach) {
            let factor = dist / reach;
            locals[0].scale_x *= factor;
            if uniform {
                locals[0].scale_y *= factor;
            }
        } else if softness > 0. && dist > 1e-9 {
            let soft = softness.min(reach);
            let boundary = reach - soft;
            if dist > boundary {
                let projected = reach - soft * (-(dist - boundary) / soft).exp();
                for i in 0..2 {
                    goal[i] = lerp(origin[i], goal[i], projected / dist);
                }
            }
        }
    }
    let first = locals[0];
    if locals.len() == 1 {
        locals[0].rotation = ik::aim(first, goal);
    } else if locals.len() == 2
        && (first.scale_x.abs() - first.scale_y.abs()).abs() < 1e-9
        && (first.shear_y - first.shear_x).to_radians().sin().abs() < 1e-9
    {
        let (a, b) = ik::solve(first, locals[1], length, goal, bend_positive)?;
        locals[0].rotation = a;
        locals[1].rotation = b;
    } else {
        // Each CCD step aligns the entire distal vector in the joint's own
        // parent basis. Seed straight limbs so a collinear fold can converge.
        let tip = [length, 0.];
        let mut matrices = vec![Affine::default(); locals.len() + 1];
        let mut best = locals.clone();
        let effector = |locals: &[Transform]| {
            locals
                .iter()
                .fold(Affine::default(), |a, t| a * t.matrix())
                .point(tip)
        };
        let mut error = distance(effector(&locals), goal);
        if error > 1e-8 && dist < reach - 1e-8 {
            let seed = if bend_positive { 12. } else { -12. };
            locals[0].rotation -= seed;
            for t in &mut locals[1..] {
                t.rotation += seed;
            }
        }
        for _ in 0..64 {
            for (i, t) in locals.iter().enumerate() {
                matrices[i + 1] = matrices[i] * t.matrix();
            }
            let mut distal = tip;
            for i in (0..locals.len()).rev() {
                let p = matrices[i].inverse()?.point(goal);
                let t = &mut locals[i];
                let current = t.matrix().point(distal);
                let a = (current[1] - t.y).atan2(current[0] - t.x);
                let b = (p[1] - t.y).atan2(p[0] - t.x);
                if distance(current, [t.x, t.y]) > 1e-10 && distance(p, [t.x, t.y]) > 1e-10 {
                    t.rotation += shortest((b - a).to_degrees());
                }
                distal = t.matrix().point(distal);
            }
            let next = distance(distal, goal);
            if next < error {
                best.clone_from(&locals);
                error = next;
            }
            if error < 1e-8 {
                break;
            }
        }
        locals = best;
    }
    for (b, solved) in chain.into_iter().zip(locals) {
        let t = pose.locals.get_mut(&b.id).ok_or("Missing IK joint")?;
        t.rotation += shortest(solved.rotation - t.rotation) * mix;
        t.scale_x = lerp(t.scale_x, solved.scale_x, mix);
        t.scale_y = lerp(t.scale_y, solved.scale_y, mix);
    }
    Ok(())
}
