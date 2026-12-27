//! Original semantic motion recipes. Simple v1 generation remains available
//! for saved presets and scripts. Draft a recipe for planted gait and metrics.
use super::*;
mod gait;
mod recipe;
pub use recipe::*;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Motion {
    Idle,
    Walk,
    Run,
    Jump,
    Turn,
    Wave,
    Attack,
    Recoil,
    Crouch,
    Hover,
    Sit,
    Stand,
    Look,
    Blink,
    Reaction,
    Cast,
    Fall,
    Fly,
    Tail,
    Trot,
    Swing,
}
impl Motion {
    pub(crate) const STARTER: [Self; 10] = [
        Self::Idle,
        Self::Walk,
        Self::Run,
        Self::Jump,
        Self::Turn,
        Self::Wave,
        Self::Attack,
        Self::Recoil,
        Self::Crouch,
        Self::Hover,
    ];
    pub const ALL: [Self; 21] = [
        Self::Idle,
        Self::Walk,
        Self::Run,
        Self::Jump,
        Self::Turn,
        Self::Wave,
        Self::Attack,
        Self::Recoil,
        Self::Crouch,
        Self::Hover,
        Self::Sit,
        Self::Stand,
        Self::Look,
        Self::Blink,
        Self::Reaction,
        Self::Cast,
        Self::Fall,
        Self::Fly,
        Self::Tail,
        Self::Trot,
        Self::Swing,
    ];
}
fn role(r: &Rig, role: &str) -> Result<BoneId> {
    let mut found = r.bones.iter().filter(|b| b.role.as_deref() == Some(role));
    let id = found
        .next()
        .ok_or_else(|| format!("Assign the role '{role}' to a bone first"))?
        .id;
    if found.next().is_some() {
        return Err(format!("Multiple bones use role '{role}'"));
    }
    Ok(id)
}

/// Landmark values are setup-relative. No solver state is baked into the document.
pub fn generate(
    r: &Rig,
    id: ClipId,
    name: String,
    motion: Motion,
    duration: i64,
    amplitude: f64,
) -> Result<Clip> {
    if !(8..=TICKS_PER_SECOND * 3600).contains(&duration)
        || !amplitude.is_finite()
        || amplitude.abs() > 10.
    {
        return Err("Motion requires 8 ticks to 1 hour and a finite amplitude in [-10,10]".into());
    }
    let mut c = Clip::new(name, duration);
    c.id = id;
    let mut path = |part: &str, channel: Channel, values: &[f64], gain: f64| -> Result<()> {
        let bone = role(r, part)?;
        for (i, &v) in values.iter().enumerate() {
            let tick = duration * i as i64 / (values.len() - 1) as i64;
            let value = channel.identity() + v * gain * amplitude;
            key(
                &mut c,
                Target::Bone { bone, channel },
                tick,
                Value::Scalar(value),
                Curve::Bezier {
                    outgoing: [0.36, 0.],
                    incoming: [0.64, 1.],
                },
            );
        }
        Ok(())
    };
    use Channel::*;
    match motion {
        Motion::Idle => {
            path("pelvis", Y, &[0., 4., 0.], 1.)?;
            path("torso", Rotation, &[-1., 2., -1.], 1.)?;
            path("head", Rotation, &[2., -3., 2.], 1.)?;
        }
        Motion::Walk | Motion::Run => {
            let gain = if motion == Motion::Run { 1.65 } else { 1. };
            path("pelvis", Y, &[0., 6., 0., 6., 0.], gain)?;
            path("torso", Rotation, &[3., -2., 3., -2., 3.], gain)?;
            for (side, sign) in [("left", 1.), ("right", -1.)] {
                let swing = [23., 0., -23., 0., 23.];
                path(&format!("thigh_{side}"), Rotation, &swing, sign * gain)?;
                path(
                    &format!("arm_{side}"),
                    Rotation,
                    &swing,
                    -sign * gain * 0.85,
                )?;
                let flex = if sign > 0. {
                    [-9., -12., -6., -40., -9.]
                } else {
                    [-6., -40., -9., -12., -6.]
                };
                path(&format!("shin_{side}"), Rotation, &flex, gain)?;
            }
            for (tick, name) in [(0, "step_left"), (duration / 2, "step_right")] {
                c.events.push(Event {
                    audio: None,
                    id: KeyId::new(),
                    tick,
                    name: name.into(),
                });
            }
        }
        Motion::Jump => {
            path(
                "pelvis",
                Y,
                &[0., -20., 42., 79., 95., 79., 42., -15., 0.],
                1.,
            )?;
            path(
                "torso",
                Rotation,
                &[0., -15., 6., 3., 0., -3., -5., -12., 0.],
                1.,
            )?;
            for side in ["left", "right"] {
                path(
                    &format!("arm_{side}"),
                    Rotation,
                    &[0., -20., 96., 25., 0.],
                    1.,
                )?;
            }
        }
        Motion::Turn => path("root", ScaleX, &[0., -0.35, -1.05, -1.65, -2.], 1.)?,
        Motion::Wave => {
            path("arm_right", Rotation, &[0., 95., 99., 95., 0.], 1.)?;
            path(
                "forearm_right",
                Rotation,
                &[0., 60., 89., 42., 89., 42., 89., 60., 0.],
                1.,
            )?;
        }
        Motion::Attack => {
            path("torso", Rotation, &[0., 15., -16., -9., 0.], 1.)?;
            path("arm_right", Rotation, &[0., 148., 42., 20., 0.], 1.)?;
        }
        Motion::Recoil => path("torso", Rotation, &[0., 19., -3., 0.], 1.)?,
        Motion::Crouch => {
            path("pelvis", Y, &[0., -30., -30., 0.], 1.)?;
            for side in ["left", "right"] {
                path(&format!("thigh_{side}"), Rotation, &[0., 40., 40., 0.], 1.)?;
                path(&format!("shin_{side}"), Rotation, &[0., -80., -80., 0.], 1.)?;
            }
        }
        Motion::Hover => path("root", Y, &[0., 21., 0.], 1.)?,
        Motion::Sit | Motion::Stand => {
            let values = if motion == Motion::Sit {
                [0., 0.34, 0.92, 1.]
            } else {
                [1., 0.92, 0.34, 0.]
            };
            path("pelvis", Y, &values, -44.)?;
            path(
                "torso",
                Rotation,
                if motion == Motion::Sit {
                    &[0., -11., -7., 0.]
                } else {
                    &[0., -7., -11., 0.]
                },
                1.,
            )?;
            for side in ["left", "right"] {
                path(&format!("thigh_{side}"), Rotation, &values, 82.)?;
                path(&format!("shin_{side}"), Rotation, &values, -82.)?;
            }
        }
        Motion::Look => path("head", Rotation, &[0., 17., 17., -12., 0.], 1.)?,
        Motion::Blink => path("eyes", ScaleY, &[0., -0.16, -0.94, -0.1, 0.], 1.)?,
        Motion::Reaction => {
            path("head", Rotation, &[0., 28., -8., 0.], 1.)?;
            path("torso", Rotation, &[0., 16., 4., 0.], 1.)?;
        }
        Motion::Cast => {
            path("torso", Rotation, &[0., 9., -10., -6., 0.], 1.)?;
            path("arm_right", Rotation, &[0., 31., 125., 120., 0.], 1.)?;
            path("forearm_right", Rotation, &[0., 98., -5., 10., 0.], 1.)?;
        }
        Motion::Fall => {
            path("pelvis", Y, &[0., 3., -7., -52., -78.], 1.)?;
            path("torso", Rotation, &[0., 4., 27., 73., 90.], 1.)?;
            path("head", Rotation, &[0., 12., -5., 8., -6.], 1.)?;
        }
        Motion::Fly => {
            path("root", Y, &[0., 12., 21., 10., 0.], 1.)?;
            path("wing_left", Rotation, &[26., -44., -20., 18., 26.], 1.)?;
            path("wing_right", Rotation, &[26., -44., -20., 18., 26.], -1.)?;
        }
        Motion::Tail => {
            path("tail", Rotation, &[0., 18., 0., -18., 0.], 1.)?;
            path("tail_tip", Rotation, &[-16., 9., 16., -9., -16.], 1.)?;
        }
        Motion::Trot => {
            path("root", Y, &[0., 6., 0., 6., 0.], 1.)?;
            for (part, sign) in [
                ("front_left", 1.),
                ("front_right", -1.),
                ("hind_left", -1.),
                ("hind_right", 1.),
            ] {
                path(part, Rotation, &[24., 0., -24., 0., 24.], sign)?;
            }
        }
        Motion::Swing => path("prop", Rotation, &[-21., 0., 21., 0., -21.], 1.)?,
    }
    let cues: &[(i64, &str)] = match motion {
        Motion::Jump => &[(2, "launch"), (4, "apex"), (7, "land")],
        Motion::Cast => &[(4, "release")],
        Motion::Blink => &[(4, "blink")],
        Motion::Reaction => &[(1, "hit")],
        Motion::Fall => &[(8, "impact")],
        _ => &[],
    };
    for &(eighth, name) in cues {
        c.events.push(Event {
            audio: None,
            id: KeyId::new(),
            name: name.into(),
            tick: duration * eighth / 8,
        });
    }
    Ok(c)
}

pub(super) fn duplicate(
    r: &Rig,
    source: ClipId,
    id: ClipId,
    name: String,
    reverse: bool,
    mirror: bool,
) -> Result<Clip> {
    let mut c = r.clip(source)?.clone();
    c.name = name;
    c.id = id;
    if mirror {
        mirror_tracks(r, &mut c)?;
    }
    for t in &mut c.tracks {
        t.id = TrackId::new();
        if reverse {
            if t.keys.iter().any(|k| {
                matches!(k.curve, Curve::Step) || k.components.values().any(|&v| v == Curve::Step)
            }) || !matches!(
                t.target,
                Target::Bone { .. }
                    | Target::Tint { .. }
                    | Target::Dark { .. }
                    | Target::Deform { .. }
                    | Target::Mix { .. }
                    | Target::Parameter { .. }
            ) {
                return Err("Cannot losslessly reverse held or discrete tracks".into());
            }
            if t.keys.first().is_some_and(|k| k.tick != 0)
                || t.keys.last().is_some_and(|k| k.tick != c.duration)
            {
                return Err("Reverse requires keys at both clip boundaries".into());
            }
            t.keys.reverse();
            for i in 0..t.keys.len() {
                t.keys[i].tick = c
                    .duration
                    .checked_sub(t.keys[i].tick)
                    .ok_or("Invalid reverse time")?;
                let (curve, components, automatic) = t
                    .keys
                    .get(i + 1)
                    .map(|k| {
                        (
                            crate::timeline::reversed(k.curve),
                            k.components
                                .iter()
                                .map(|(&i, &c)| (i, crate::timeline::reversed(c)))
                                .collect(),
                            k.automatic.clone(),
                        )
                    })
                    .unwrap_or_default();
                t.keys[i].curve = curve;
                t.keys[i].components = components;
                t.keys[i].automatic = automatic;
            }
        }
        for k in &mut t.keys {
            k.id = KeyId::new()
        }
    }
    for e in &mut c.events {
        e.id = KeyId::new();
        if reverse {
            e.tick = c.duration.checked_sub(e.tick).ok_or("Invalid event time")?
        }
    }
    c.events.sort_by_key(|e| e.tick);
    Ok(c)
}

fn mirror_tracks(r: &Rig, c: &mut Clip) -> Result<()> {
    for t in &mut c.tracks {
        let Target::Bone { bone, channel } = &mut t.target else {
            return Err("Mirror supports bone tracks only".into());
        };
        if let Some(s) = &r.bone(*bone)?.role {
            for (suffix, other) in [("_left", "_right"), ("_right", "_left")] {
                if let Some(prefix) = s.strip_suffix(suffix) {
                    *bone = role(r, &format!("{prefix}{other}"))?;
                }
            }
        }
        if matches!(
            channel,
            Channel::X | Channel::Rotation | Channel::ShearX | Channel::ShearY
        ) {
            for k in &mut t.keys {
                if let Value::Scalar(v) = &mut k.value {
                    *v = -*v;
                }
            }
        }
    }
    for e in &mut c.events {
        match e.name.as_str() {
            "step_left" => e.name = "step_right".into(),
            "step_right" => e.name = "step_left".into(),
            _ => {}
        }
    }
    Ok(())
}
