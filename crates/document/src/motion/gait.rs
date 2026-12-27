//! Contact-aware biped trajectories. Generation requires a mapped direct
//! two-segment leg, with ankle position defined by the foot bone's origin.
use super::*;
use std::f64::consts::{PI, TAU};

fn position(m: Affine) -> Point {
    [m.x, m.y]
}
fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn direction(a: Point, b: Point) -> f64 {
    (b[1] - a[1]).atan2(b[0] - a[0])
}
fn shortest(degrees: f64) -> f64 {
    (degrees + 180.).rem_euclid(360.) - 180.
}
fn vector(m: Affine, v: Point) -> Point {
    [m.a * v[0] + m.c * v[1], m.b * v[0] + m.d * v[1]]
}
fn require_similarity(m: Affine) -> Result<()> {
    let a = m.a.hypot(m.b);
    let b = m.c.hypot(m.d);
    if a < 1e-8 || (a - b).abs() > a * 1e-7 || (m.a * m.c + m.b * m.d).abs() > a * b * 1e-7 {
        return Err(
            "Planting requires uniform, perpendicular setup axes on pelvis and thighs".into(),
        );
    }
    Ok(())
}

struct Leg<'a> {
    thigh: &'a Bone,
    shin: &'a Bone,
    foot: &'a Bone,
    hip: Point,
    ankle: Point,
    upper: f64,
    lower: f64,
    foot_axis: Point,
}
impl<'a> Leg<'a> {
    fn new(
        r: &'a Rig,
        world: &BTreeMap<BoneId, Affine>,
        pelvis: BoneId,
        side: &str,
    ) -> Result<Self> {
        let part = |role_name: &str| r.bone(role(r, &format!("{role_name}_{side}"))?);
        let thigh = part("thigh")?;
        let shin = part("shin")?;
        let foot = part("foot")?;
        for (b, parent) in [(thigh, pelvis), (shin, thigh.id), (foot, shin.id)] {
            if b.parent != Some(parent) || b.inherit != Inherit::Full {
                return Err(format!(
                    "Use a direct pelvis, thigh, shin, foot chain with full inheritance on the {side} side"
                ));
            }
        }
        require_similarity(world[&thigh.id])?;
        let hip = position(world[&thigh.id]);
        let knee = position(world[&shin.id]);
        let ankle = position(world[&foot.id]);
        let upper = distance(hip, knee);
        let lower = distance(knee, ankle);
        if upper.min(lower) < 1e-7 || foot.rest.scale_x.abs() < 1e-7 {
            return Err(format!(
                "Set nonzero length for both {side} leg segments and foot axis"
            ));
        }
        let m = world[&foot.id];
        Ok(Self {
            thigh,
            shin,
            foot,
            hip,
            ankle,
            upper,
            lower,
            foot_axis: [m.a, m.b],
        })
    }

    fn reach(&self) -> f64 {
        self.upper + self.lower
    }

    fn angles(&self, pelvis: Affine, goal: Point, mirror: bool) -> Result<[f64; 3]> {
        let mut thigh = self.thigh.rest;
        let mut shin = self.shin.rest;
        let hip = pelvis.point([thigh.x, thigh.y]);
        let d = distance(hip, goal);
        if d < 1e-7 || d > self.reach() + 1e-6 || d < (self.upper - self.lower).abs() - 1e-6 {
            return Err(
                "Unreachable foot target. Reduce stride, lift, or bounce and check leg proportions"
                    .into(),
            );
        }
        let cosine =
            (self.upper * self.upper + d * d - self.lower * self.lower) / (2. * self.upper * d);
        // Knees point toward positive world X unless mirrored.
        let bend = if mirror { -1. } else { 1. };
        let theta = direction(hip, goal) + bend * cosine.clamp(-1., 1.).acos();
        let knee = [
            hip[0] + self.upper * theta.cos(),
            hip[1] + self.upper * theta.sin(),
        ];
        let align =
            |parent: Affine, current: Transform, end: Transform, target: Point| -> Result<f64> {
                let pivot = [current.x, current.y];
                let from = current.matrix().point([end.x, end.y]);
                let to = parent.inverse()?.point(target);
                Ok(shortest(
                    (direction(pivot, to) - direction(pivot, from)).to_degrees(),
                ))
            };
        let a = align(pelvis, thigh, shin, knee)?;
        thigh.rotation += a;
        let m = pelvis * thigh.matrix();
        let b = align(m, shin, self.foot.rest, goal)?;
        shin.rotation += b;
        let axis = vector((m * shin.matrix()).inverse()?, self.foot_axis);
        let rest = self.foot.rest.matrix();
        let c = shortest((axis[1].atan2(axis[0]) - rest.b.atan2(rest.a)).to_degrees());
        Ok([a, b, c])
    }
}

fn scalar(c: &mut Clip, bone: BoneId, channel: Channel, tick: i64, delta: f64) {
    key(
        c,
        Target::Bone { bone, channel },
        tick,
        Value::Scalar(delta),
        Curve::Linear,
    )
}
fn stance(motion: Motion) -> f64 {
    if motion == Motion::Walk { 0.5 } else { 0.375 }
}
fn feet(mirror: bool) -> [&'static str; 2] {
    if mirror {
        ["right", "left"]
    } else {
        ["left", "right"]
    }
}

pub(super) fn bake(
    r: &Rig,
    c: &mut Clip,
    motion: Motion,
    amplitude: f64,
    o: RecipeOptions,
) -> Result<f64> {
    let root = role(r, "root")?;
    let pelvis = role(r, "pelvis")?;
    if r.bone(root)?.parent.is_some()
        || r.bone(pelvis)?.parent != Some(root)
        || r.bone(pelvis)?.inherit != Inherit::Full
    {
        return Err("Planting requires root as the top-level joint and pelvis as its direct full-inheritance child".into());
    }
    let world = r.setup_world()?;
    let bind = world[&pelvis];
    require_similarity(bind)?;
    let inv = world[&root].inverse()?;
    let sides = feet(o.mirror);
    let legs = [
        Leg::new(r, &world, pelvis, sides[0])?,
        Leg::new(r, &world, pelvis, sides[1])?,
    ];
    let scale = legs[0].reach().min(legs[1].reach());
    let run = motion == Motion::Run;
    let stride = o
        .stride
        .unwrap_or(scale * amplitude * if run { 1.55 } else { 1.05 })
        * if o.mirror { -1. } else { 1. };
    let lift = o
        .lift
        .unwrap_or(scale * amplitude.abs() * if run { 0.28 } else { 0.14 });
    let bounce = o
        .bounce
        .unwrap_or(scale * amplitude.abs() * if run { 0.09 } else { 0.045 });
    let duty = stance(motion);
    let span = stride * duty * 0.5;
    if span.abs() >= scale * 0.95 {
        return Err(format!(
            "Stride exceeds leg reach. Use less than {:.2} pixels",
            1.9 * scale / duty
        ));
    }
    let ground = legs[0].ankle[1].min(legs[1].ankle[1]);
    let drop = legs
        .iter()
        .map(|l| ground - l.hip[1] + (l.reach().powi(2) - span.powi(2)).sqrt())
        .fold(f64::INFINITY, f64::min)
        - bounce
        - 0.015 * scale;
    c.tracks.retain(|t| !matches!(t.target,Target::Bone{bone,..} if bone==pelvis || legs.iter().any(|l|[l.thigh.id,l.shin.id].contains(&bone))));
    if o.root_motion {
        scalar(c, root, Channel::X, 0, 0.);
        scalar(c, root, Channel::X, c.duration, stride);
    }
    let frames = i64::from(o.samples);
    let mut previous = [[0.; 3]; 2];
    for frame in 0..=frames {
        let tick = (c.duration * frame + frames / 2) / frames;
        let phase = if frame == frames {
            0.
        } else {
            tick as f64 / c.duration as f64
        };
        let dy = drop + bounce * (TAU * phase).sin().powi(2);
        let local = vector(inv, [0., dy]);
        scalar(c, pelvis, Channel::X, tick, local[0]);
        scalar(c, pelvis, Channel::Y, tick, local[1]);
        let p = Affine {
            y: bind.y + dy,
            ..bind
        };
        for (i, leg) in legs.iter().enumerate() {
            let t = (phase + i as f64 * 0.5).fract();
            let (x, y) = if t <= duty {
                (span - stride * t, 0.)
            } else {
                let swing = (t - duty) / (1. - duty);
                let x = span * (2. * swing * swing * (3. - 2. * swing) - 1.);
                (x, lift * (PI * swing).sin().powi(2))
            };
            let angles = leg.angles(p, [leg.hip[0] + x, ground + y], o.mirror)?;
            for (j, bone) in [leg.thigh, leg.shin, leg.foot].iter().enumerate() {
                let old = previous[i][j];
                let angle = old + shortest(angles[j] - old);
                previous[i][j] = angle;
                scalar(c, bone.id, Channel::Rotation, tick, angle);
            }
        }
    }
    Ok(stride)
}

pub(super) fn measure(
    r: &Rig,
    c: &Clip,
    motion: Motion,
    stride: Option<f64>,
    options: RecipeOptions,
    metrics: &mut RecipeMetrics,
) -> Result<()> {
    // Isolate the generated skeletal curves from unrelated existing timelines,
    // simulation, art, and any constraints that may override the baked gait.
    let fk = Rig {
        name: "Draft".into(),
        bones: r.bones.clone(),
        clips: vec![c.clone()],
        ..Default::default()
    };
    fk.validate(&[])?;
    if !motion.describe().looping {
        return Ok(());
    }
    if !r.constraints.is_empty() {
        metrics.warnings.push(
            "Measurements precede rig constraints. Check the rendered draft for overrides.".into(),
        );
    }
    let sample = |tick| fk.sample(Some(c.id), tick, None);
    let start = sample(0)?;
    let end = sample(c.duration)?;
    let root = r
        .bones
        .iter()
        .find(|b| b.parent.is_none())
        .ok_or("Missing root")?
        .id;
    let delta = [
        end.world[&root].x - start.world[&root].x,
        end.world[&root].y - start.world[&root].y,
    ];
    metrics.root_delta = delta;
    let mut seam: f64 = 0.;
    for bone in &r.bones {
        for x in [0., bone.length] {
            let a = start.world[&bone.id].point([x, 0.]);
            let b = end.world[&bone.id].point([x, 0.]);
            seam = seam.max(distance([a[0] + delta[0], a[1] + delta[1]], b));
        }
    }
    metrics.seam_error = Some(seam);
    let Some(stride) = stride else {
        return Ok(());
    };
    if r.bones.len() * options.samples as usize > 1_000_000 {
        return Err("Reduce the number of gait samples for this rig".into());
    }
    let mut slip: f64 = 0.;
    for (i, side) in feet(options.mirror).iter().enumerate() {
        let foot = role(r, &format!("foot_{side}"))?;
        let first = c.duration * i as i64 / 2;
        let last = first + (c.duration as f64 * stance(motion)).floor() as i64;
        let planted = position(sample(first)?.world[&foot]);
        let count = i64::from(options.samples);
        for j in 1..=count {
            let tick = first + (last - first) * j / count;
            let mut pos = position(sample(tick)?.world[&foot]);
            if !options.root_motion {
                pos[0] += stride * (tick - first) as f64 / c.duration as f64;
            }
            slip = slip.max(distance(pos, planted));
        }
    }
    metrics.max_slip = Some(slip);
    if slip > 0.5 {
        metrics.warnings.push(
            "Foot drift exceeds half a pixel. Increase gait samples or reduce stride.".into(),
        );
    }
    Ok(())
}
