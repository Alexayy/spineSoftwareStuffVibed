use crate::player::physics::Motion;
use crate::*;
use std::collections::BTreeSet;
mod constraints;
mod ik;

impl Curve {
    pub fn factor(self, fraction: f64) -> f64 {
        let x = fraction.clamp(0., 1.);
        if x == 0. || x == 1. {
            return x;
        }
        let Self::Bezier {
            outgoing: p,
            incoming: q,
        } = self
        else {
            return if matches!(self, Self::Step) { 0. } else { x };
        };
        // x is monotonic by validation. Keep a bracket even when both time
        // handles coincide or a derivative vanishes at one end.
        let cubic = |s: f64, axis: usize| {
            let v = 1. - s;
            3. * v * v * s * p[axis] + 3. * v * s * s * q[axis] + s * s * s
        };
        let (mut lo, mut hi) = (0., 1.);
        for _ in 0..48 {
            let s = (lo + hi) * 0.5;
            if cubic(s, 0) < x {
                lo = s;
            } else {
                hi = s;
            }
        }
        cubic((lo + hi) * 0.5, 1)
    }
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
pub(crate) fn mix_value(a: &Value, b: &Value, t: f64) -> Option<Value> {
    match (a, b) {
        (Value::Scalar(x), Value::Scalar(y)) => Some(Value::Scalar(lerp(*x, *y, t))),
        (Value::Color(x), Value::Color(y)) => Some(Value::Color(std::array::from_fn(|i| {
            lerp(x[i], y[i], t).clamp(0., 1.)
        }))),
        (Value::Deform(x), Value::Deform(y)) if x.len() == y.len() => Some(Value::Deform(
            x.iter()
                .zip(y)
                .map(|(a, b)| [lerp(a[0], b[0], t), lerp(a[1], b[1], t)])
                .collect(),
        )),
        _ => None,
    }
}
impl Value {
    pub fn component_count(&self) -> usize {
        match self {
            Self::Scalar(_) => 1,
            Self::Color(_) => 4,
            Self::Deform(points) => points.len() * 2,
            _ => 0,
        }
    }
    pub fn component(&self, index: usize) -> Option<f64> {
        match self {
            Self::Scalar(v) if index == 0 => Some(*v),
            Self::Color(v) => v.get(index).copied(),
            Self::Deform(v) => v.get(index / 2).map(|p| p[index % 2]),
            _ => None,
        }
    }
    pub fn set_component(&mut self, index: usize, value: f64) -> Result<()> {
        let dst = match self {
            Self::Scalar(v) if index == 0 => Some(v),
            Self::Color(v) => v.get_mut(index),
            Self::Deform(v) => v.get_mut(index / 2).map(|p| &mut p[index % 2]),
            _ => None,
        };
        *dst.ok_or("Missing numeric component")? = value;
        Ok(())
    }
}
impl Key {
    pub fn curve_for(&self, index: usize) -> Curve {
        self.components.get(&index).copied().unwrap_or(self.curve)
    }
    fn interpolate(&self, end: &Key, index: usize, fraction: f64) -> Option<f64> {
        let a = self.value.component(index)?;
        let b = end.value.component(index)?;
        let v = lerp(a, b, self.curve_for(index).factor(fraction));
        Some(if matches!(self.value, Value::Color(_)) {
            v.clamp(0., 1.)
        } else {
            v
        })
    }
}
impl Track {
    /// Graph sampling avoids cloning an entire deformation at every pixel.
    pub fn sample_component(&self, tick: i64, index: usize) -> Option<f64> {
        let next = self.keys.partition_point(|k| k.tick <= tick);
        let k = self.keys.get(next.checked_sub(1)?)?;
        if let Some(end) = self.keys.get(next)
            && k.tick != tick
        {
            let fraction = (tick as f64 - k.tick as f64) / (end.tick as f64 - k.tick as f64);
            k.interpolate(end, index, fraction)
        } else {
            k.value.component(index)
        }
    }
    pub fn sample(&self, tick: i64) -> Option<Value> {
        let next = self.keys.partition_point(|k| k.tick <= tick);
        let k = self.keys.get(next.checked_sub(1)?)?;
        if let Some(end) = self.keys.get(next)
            && k.tick != tick
            && (!matches!(k.curve, Curve::Step) || !k.components.is_empty())
            && matches!(
                k.value,
                Value::Scalar(_) | Value::Color(_) | Value::Deform(_)
            )
        {
            let t = (tick as f64 - k.tick as f64) / (end.tick as f64 - k.tick as f64);
            let mut value = mix_value(&k.value, &end.value, k.curve.factor(t))?;
            for &index in k.components.keys() {
                value
                    .set_component(index, k.interpolate(end, index, t)?)
                    .ok()?;
            }
            return Some(value);
        }
        Some(k.value.clone())
    }
}
impl Clip {
    pub fn sample(&self, bone: BoneId, channel: Channel, tick: i64) -> Option<f64> {
        let track = self
            .tracks
            .iter()
            .find(|t| t.target == Target::Bone { bone, channel })?;
        if let Value::Scalar(v) = track.sample(tick)? {
            Some(v)
        } else {
            None
        }
    }
}

type Locals = BTreeMap<BoneId, Transform>;
type World = BTreeMap<BoneId, Affine>;

impl Rig {
    /// Iterative traversal keeps malformed or extremely deep trees off the stack.
    pub fn ordered(&self) -> Result<Vec<&Bone>> {
        let mut ids = BTreeSet::new();
        let mut children = BTreeMap::<BoneId, Vec<&Bone>>::new();
        let mut order = Vec::with_capacity(self.bones.len());
        for b in &self.bones {
            if !ids.insert(b.id) {
                return Err(format!("Duplicate bone {}", b.id));
            }
            if let Some(p) = b.parent {
                children.entry(p).or_default().push(b);
            } else {
                order.push(b);
            }
        }
        if order.len() != 1 {
            return Err("Rig needs exactly one root".into());
        }
        if let Some(id) = children.keys().find(|id| !ids.contains(id)) {
            return Err(format!("Missing parent {id}"));
        }
        let mut n = 0;
        while n < order.len() {
            if let Some(next) = children.remove(&order[n].id) {
                order.extend(next);
            }
            n += 1;
        }
        if order.len() != self.bones.len() {
            return Err("GRAPH_CYCLE: bone hierarchy contains a cycle".into());
        }
        Ok(order)
    }
    pub fn setup_world(&self) -> Result<World> {
        world(&self.ordered()?, None)
    }
}
fn world(order: &[&Bone], locals: Option<&Locals>) -> Result<World> {
    let mut out = World::new();
    for b in order {
        let local = locals.and_then(|m| m.get(&b.id)).copied().unwrap_or(b.rest);
        let m = if let Some(p) = b.parent {
            out[&p].compose(local, b.inherit)
        } else {
            local.matrix()
        };
        m.check()?;
        out.insert(b.id, m);
    }
    Ok(out)
}

type Channels = BTreeMap<Target, Value>;
impl Rig {
    pub(crate) fn validate_setup_solvers(&self) -> Result<()> {
        let order = self.ordered()?;
        let mut pose = Pose {
            locals: order.iter().map(|b| (b.id, b.rest)).collect(),
            world: world(&order, None)?,
            ..Default::default()
        };
        self.constrain(
            &mut pose,
            &order,
            &mut Channels::new(),
            &[],
            0,
            Motion::Layers(&[]),
        )
    }

    pub fn sample(&self, clip: Option<ClipId>, tick: i64, skin: Option<SkinId>) -> Result<Pose> {
        if tick < 0 {
            return Err("Negative sample time".into());
        }
        let layer = clip.map(|clip| Layer {
            clip,
            tick,
            alpha: 1.,
            additive: false,
        });
        self.evaluate(layer.as_slice(), skin.as_slice(), tick)
    }
    /// Simulate complete previous cycles before tick zero. Only the solver
    /// history wraps. Events, pose tracks and image sequences keep their time.
    pub fn sample_preroll(
        &self,
        clip: ClipId,
        tick: i64,
        skin: Option<SkinId>,
        cycles: u8,
    ) -> Result<Pose> {
        if cycles == 0 {
            return self.sample(Some(clip), tick, skin);
        }
        let period = self.clip(clip)?.duration;
        if !(1..=86400 * TICKS_PER_SECOND).contains(&period)
            || cycles > 16
            || !(0..=period).contains(&tick)
        {
            return Err(
                "Preroll requires 1 to 16 cycles of a nonempty clip and a tick inside that clip"
                    .into(),
            );
        }
        let layers = [Layer {
            clip,
            tick,
            alpha: 1.,
            additive: false,
        }];
        self.evaluate_motion(
            &layers,
            skin.as_slice(),
            tick,
            Motion::Preroll(&layers, period, cycles),
        )
    }
    pub fn sample_layers(&self, layers: &[Layer], skin: Option<SkinId>) -> Result<Pose> {
        self.sample_skins(layers, skin.as_slice())
    }
    /// The last matching skin wins. Missing mappings use the logical attachment.
    pub fn sample_skins(&self, layers: &[Layer], skins: &[SkinId]) -> Result<Pose> {
        self.evaluate(layers, skins, layers.first().map_or(0, |l| l.tick))
    }
    fn evaluate(&self, layers: &[Layer], skins: &[SkinId], tick: i64) -> Result<Pose> {
        self.evaluate_motion(layers, skins, tick, Motion::Layers(layers))
    }
    fn evaluate_motion(
        &self,
        layers: &[Layer],
        skins: &[SkinId],
        tick: i64,
        motion: Motion<'_>,
    ) -> Result<Pose> {
        let mut channels = Channels::new();
        for l in layers {
            if !(0. ..=1.).contains(&l.alpha) || l.tick < 0 {
                return Err("Invalid layer alpha or time".into());
            }
            for t in &self.clip(l.clip)?.tracks {
                if l.alpha > 0.
                    && let Some(value) = self.sample_track(t, l.tick)?
                {
                    self.apply_channel(&mut channels, t.target, value, l.alpha, l.additive)?;
                }
            }
        }
        self.evaluate_channels(channels, skins, tick, &BTreeMap::new(), motion)
    }
    pub(crate) fn evaluate_channels(
        &self,
        mut channels: Channels,
        skins: &[SkinId],
        tick: i64,
        controls: &BTreeMap<BoneId, LocalControl>,
        motion: Motion<'_>,
    ) -> Result<Pose> {
        let order = self.ordered()?;
        if skins.len() > 64 {
            return Err("Too many active skins".into());
        }
        let skins = skins
            .iter()
            .map(|&id| {
                self.skins
                    .iter()
                    .find(|s| s.id == id)
                    .ok_or_else(|| format!("Unknown skin {id}"))
            })
            .collect::<Result<Vec<_>>>()?;
        let (inactive_bones, inactive_constraints) = self.inactive_members(&skins);
        let mut locals: Locals = order.iter().map(|b| (b.id, b.rest)).collect();
        for (target, value) in &channels {
            if let (Target::Bone { bone, channel }, Value::Scalar(v)) = (target, value) {
                if inactive_bones.contains(bone) {
                    continue;
                }
                let t = locals
                    .get_mut(bone)
                    .ok_or_else(|| format!("Missing bone {bone}"))?;
                let rest = t.get(*channel);
                t.set(
                    *channel,
                    if channel.is_scale() {
                        rest * v
                    } else {
                        rest + v
                    },
                );
            }
        }
        for (id, control) in controls {
            if !inactive_bones.contains(id) {
                control.apply(locals.get_mut(id).ok_or("Unknown controlled bone")?);
            }
        }
        let world = world(&order, Some(&locals))?;
        let mut pose = Pose {
            inactive_bones,
            inactive_constraints,
            locals,
            world,
            ..Default::default()
        };
        self.constrain(&mut pose, &order, &mut channels, &skins, tick, motion)?;
        self.geometry(&mut pose, &channels, &skins)?;
        Ok(pose)
    }
    pub(crate) fn apply_channel(
        &self,
        channels: &mut Channels,
        target: Target,
        mut value: Value,
        alpha: f64,
        additive: bool,
    ) -> Result<()> {
        if alpha == 0. {
            return Ok(());
        }
        if alpha < 1. || additive {
            let rest = match (target, &value) {
                (Target::Bone { channel, .. }, _) => Value::Scalar(channel.identity()),
                (
                    Target::Parameter {
                        constraint,
                        parameter,
                    },
                    _,
                ) => Value::Scalar(
                    self.constraints
                        .iter()
                        .find(|c| c.id == constraint)
                        .and_then(|c| c.solver.parameter(parameter))
                        .ok_or("Missing solver parameter")?,
                ),
                (Target::Mix { constraint }, _) => Value::Scalar(
                    self.constraints
                        .iter()
                        .find(|c| c.id == constraint)
                        .ok_or("Missing constraint")?
                        .mix,
                ),
                (Target::Dark { slot }, _) => Value::Color(
                    self.slots
                        .iter()
                        .find(|s| s.id == slot)
                        .ok_or("Missing slot")?
                        .dark,
                ),
                (Target::Tint { slot }, _) => Value::Color(
                    self.slots
                        .iter()
                        .find(|s| s.id == slot)
                        .ok_or("Missing slot")?
                        .color,
                ),
                (Target::Deform { .. }, Value::Deform(p)) => Value::Deform(vec![[0., 0.]; p.len()]),
                _ if alpha < 0.5 || additive => return Ok(()),
                _ => value.clone(),
            };
            let prev = channels.get(&target).unwrap_or(&rest);
            if additive {
                value = add_delta(prev, &value, &rest)?;
            }
            value = mix_value(prev, &value, alpha).unwrap_or(value);
        }
        channels.insert(target, value);
        Ok(())
    }
}

fn resolve(skins: &[&Skin], logical: AttachmentId) -> AttachmentId {
    skins
        .iter()
        .rev()
        .find_map(|skin| skin.mappings.get(&logical).copied())
        .unwrap_or(logical)
}

fn add_delta(prev: &Value, incoming: &Value, rest: &Value) -> Result<Value> {
    match (prev, incoming, rest) {
        (Value::Scalar(p), Value::Scalar(v), Value::Scalar(r)) => Ok(Value::Scalar(p + v - r)),
        (Value::Color(p), Value::Color(v), Value::Color(r)) => {
            Ok(Value::Color(std::array::from_fn(|i| p[i] + v[i] - r[i])))
        }
        (Value::Deform(p), Value::Deform(v), _) if p.len() == v.len() => Ok(Value::Deform(
            p.iter()
                .zip(v)
                .map(|(a, b)| [a[0] + b[0], a[1] + b[1]])
                .collect(),
        )),
        _ => Err("Invalid additive channel".into()),
    }
}
mod geometry;
#[cfg(test)]
mod tests;
