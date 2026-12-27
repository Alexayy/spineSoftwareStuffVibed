//! Ordered IK and transform constraints, including animated two-link softness.
use super::*;

#[derive(Clone, Copy)]
struct Ik {
    two: bool,
    id: ConstraintId,
    bend: bool,
    compress: bool,
    stretch: bool,
    softness: f64,
}

#[derive(Default)]
pub(super) struct Constraints {
    ik: BTreeMap<String, Ik>,
    transforms: BTreeMap<String, (ConstraintId, [f64; 4])>,
}

#[derive(Default)]
pub(super) struct Membership {
    pub(super) bones: BTreeSet<BoneId>,
    constraints: BTreeSet<ConstraintId>,
}

impl Membership {
    pub(super) fn add(
        &self,
        entry: &Json,
        skin: &mut Skin,
        bones: &BTreeMap<String, BoneId>,
        setup: &Constraints,
    ) -> Result<()> {
        for v in items(entry, "bones")? {
            let name = v.as_str().ok_or("Expected skin bone name")?;
            let id = *bones
                .get(name)
                .ok_or_else(|| format!("Unknown skin bone '{name}'"))?;
            if !self.bones.contains(&id) || !skin.bones.insert(id) {
                return Err(format!(
                    "Duplicate or shared bone '{name}' in skin '{}'",
                    skin.name
                ));
            }
        }
        for v in items(entry, "ik")? {
            let name = v.as_str().ok_or("Expected skin IK name")?;
            let id = setup
                .ik
                .get(name)
                .ok_or_else(|| format!("Unknown skin IK '{name}'"))?
                .id;
            if !self.constraints.contains(&id) || !skin.constraints.insert(id) {
                return Err(format!(
                    "Duplicate or shared IK '{name}' in skin '{}'",
                    skin.name
                ));
            }
        }
        for v in items(entry, "transform")? {
            let name = v.as_str().ok_or("Expected skin transform name")?;
            let id = setup
                .transforms
                .get(name)
                .ok_or_else(|| format!("Unknown skin transform '{name}'"))?
                .0;
            if !self.constraints.contains(&id) || !skin.constraints.insert(id) {
                return Err(format!(
                    "Duplicate or shared transform '{name}' in skin '{}'",
                    skin.name
                ));
            }
        }
        if skin.name == "default" && (!skin.bones.is_empty() || !skin.constraints.is_empty()) {
            return Err("Conditional bones and constraints require a non-default skin".into());
        }
        Ok(())
    }

    pub(super) fn validate(mut self, skins: &[Skin]) -> Result<()> {
        for skin in skins {
            for id in &skin.bones {
                self.bones.remove(id);
            }
            for id in &skin.constraints {
                self.constraints.remove(id);
            }
        }
        if !self.bones.is_empty() || !self.constraints.is_empty() {
            return Err("A skin-dependent bone or constraint has no assigned skin".into());
        }
        Ok(())
    }
}

// These four animated controls map to one native mix iff their relative
// weights stay fixed. Normalize by the largest component so the mix can
// increase above its setup value without exceeding one.
fn mixes(entry: &Json) -> Result<([f64; 4], f64)> {
    let mut weights = [
        number(entry, "translateMix", 1.)?,
        number(entry, "rotateMix", 1.)?,
        number(entry, "scaleMix", 1.)?,
        number(entry, "shearMix", 1.)?,
    ];
    if !weights.into_iter().all(|n| (0.0..=1.).contains(&n)) {
        return Err("Invalid transform mix".into());
    }
    let mix = weights.into_iter().fold(0., f64::max);
    weights = if mix == 0. {
        [1.; 4]
    } else {
        weights.map(|w| w / mix)
    };
    Ok((weights, mix))
}

pub(super) fn setup(
    root: &Json,
    bones: &BTreeMap<String, BoneId>,
    rig: &mut Rig,
    membership: &mut Membership,
) -> Result<Constraints> {
    let mut animated_softness = BTreeSet::new();
    for (_, animation) in table(root, "animations")? {
        for (name, frames) in table(animation, "ik")? {
            if frames
                .as_array()
                .is_some_and(|keys| keys.iter().any(|v| v.get("softness").is_some()))
            {
                animated_softness.insert(name.as_str());
            }
        }
    }
    let entries = items(root, "ik")?;
    let transforms = items(root, "transform")?;
    let count = entries.len() + transforms.len();
    if count > 4096 || count.saturating_mul(rig.bones.len()) > 2_000_000 {
        return Err("Too many constraints".into());
    }
    let mut solvers = BTreeMap::new();
    let mut lookup = Constraints::default();
    let ordinal = |entry: &Json| {
        entry
            .get("order")
            .map_or(Some(0), Json::as_u64)
            .filter(|&n| n < count as u64)
            .ok_or("Invalid constraint order")
    };
    let bone_id = |v: &Json| {
        let name = v.as_str().ok_or("Expected constraint bone name")?;
        bones
            .get(name)
            .copied()
            .ok_or_else(|| format!("Unknown constraint bone '{name}'"))
    };
    for entry in entries {
        object(
            entry,
            &[
                "name",
                "bones",
                "target",
                "order",
                "skin",
                "mix",
                "bendPositive",
                "stretch",
                "compress",
                "uniform",
                "softness",
            ],
        )?;
        let name = text(entry, "name", "")?;
        check_name(name)?;
        let order = ordinal(entry)?;
        let (bone, child) = match items(entry, "bones")? {
            [a] => (bone_id(a)?, None),
            [a, b] => {
                let parent = bone_id(a)?;
                let child = bone_id(b)?;
                if rig.bone(child)?.parent != Some(parent) {
                    return Err("Two-bone IK requires a direct child".into());
                }
                (parent, Some(child))
            }
            _ => return Err("IK requires one or two bones".into()),
        };
        let target = bone_id(&entry["target"])?;
        let ik = Ik {
            two: child.is_some(),
            id: ConstraintId::new(),
            bend: boolean(entry, "bendPositive", true)?,
            compress: boolean(entry, "compress", false)?,
            stretch: boolean(entry, "stretch", false)?,
            softness: number(entry, "softness", 0.)?,
        };
        let uniform = boolean(entry, "uniform", false)?;
        if child.is_none() && ik.softness != 0. {
            return Err("IK softness requires two bones".into());
        }
        if boolean(entry, "skin", false)? {
            membership.constraints.insert(ik.id);
        }
        let solver = if ik.stretch
            || ik.compress
            || ik.softness != 0.
            || (ik.two && animated_softness.contains(name))
        {
            Solver::IkChain {
                bone,
                tip: child.unwrap_or(bone),
                target,
                bend_positive: ik.bend,
                compress: ik.compress,
                stretch: ik.stretch,
                uniform,
                softness: ik.softness,
            }
        } else {
            Solver::Ik {
                bone,
                child,
                target,
                bend_positive: ik.bend,
            }
        };
        let constraint = Constraint {
            id: ik.id,
            name: name.into(),
            mix: number(entry, "mix", 1.)?,
            solver,
        };
        if solvers.insert(order, constraint).is_some()
            || lookup.ik.insert(name.to_owned(), ik).is_some()
        {
            return Err("Duplicate IK order or name".into());
        }
    }
    for entry in transforms {
        object(
            entry,
            &[
                "name",
                "order",
                "skin",
                "bone",
                "bones",
                "target",
                "rotation",
                "x",
                "y",
                "scaleX",
                "scaleY",
                "shearY",
                "local",
                "relative",
                "rotateMix",
                "translateMix",
                "scaleMix",
                "shearMix",
            ],
        )?;
        let name = text(entry, "name", "")?;
        check_name(name)?;
        let order = ordinal(entry)?;
        let bone = match (entry.get("bone"), entry.get("bones")) {
            (Some(v), None) => bone_id(v)?,
            (None, Some(_)) => match items(entry, "bones")? {
                [v] => bone_id(v)?,
                _ => return Err("A transform constraint requires one destination bone".into()),
            },
            _ => return Err("Expected exactly one transform bone or bones field".into()),
        };
        let target = bone_id(&entry["target"])?;
        let id = ConstraintId::new();
        if boolean(entry, "skin", false)? {
            membership.constraints.insert(id);
        }
        let world = !boolean(entry, "local", false)?;
        let relative = boolean(entry, "relative", false)?;
        let offsets = [
            number(entry, "x", 0.)?,
            number(entry, "y", 0.)?,
            number(entry, "rotation", 0.)?,
            number(entry, "scaleX", 0.)?,
            number(entry, "scaleY", 0.)?,
            0.,
            number(entry, "shearY", 0.)?,
        ];
        if world && (offsets[0] != 0. || offsets[1] != 0.) {
            return Err("World transform constraints require zero translation offsets".into());
        }
        if relative && (offsets[3] != 0. || offsets[4] != 0.) {
            return Err("Relative transform constraints require zero scale offsets".into());
        }
        let ([t, r, s, h], mix) = mixes(entry)?;
        let solver = Solver::Transform {
            bone,
            target,
            world,
            relative,
            offsets,
            weights: [t, t, r, s, s, 0., h],
        };
        let constraint = Constraint {
            id,
            name: name.into(),
            mix,
            solver,
        };
        if solvers.insert(order, constraint).is_some()
            || lookup
                .transforms
                .insert(name.to_owned(), (id, [t, r, s, h]))
                .is_some()
        {
            return Err("Duplicate transform order or name".into());
        }
    }
    rig.constraints.extend(solvers.into_values());
    Ok(lookup)
}

pub(super) fn tracks(clip: &mut Clip, source: &Json, constraints: &Constraints) -> Result<()> {
    for (name, frames) in table(source, "ik")? {
        let setup = constraints
            .ik
            .get(name)
            .ok_or_else(|| format!("Unknown animated IK '{name}'"))?;
        let frames = frames.as_array().ok_or("Expected IK keys")?;
        append_track(
            clip,
            Target::Mix {
                constraint: setup.id,
            },
            frames,
            |v| {
                object(
                    v,
                    &[
                        "time",
                        "mix",
                        "bendPositive",
                        "compress",
                        "stretch",
                        "softness",
                        "curve",
                        "c2",
                        "c3",
                        "c4",
                    ],
                )?;
                // Animated IK has its own defaults, independent of setup.
                let bend = boolean(v, "bendPositive", false)?;
                if (setup.two && bend != setup.bend)
                    || boolean(v, "stretch", false)? != setup.stretch
                    || boolean(v, "compress", false)? != setup.compress
                    || (!setup.two && number(v, "softness", 0.)? != 0.)
                {
                    return Err(format!(
                        "Only the IK mix and two-link softness can be animated for '{name}'"
                    ));
                }
                Ok(Value::Scalar(number(v, "mix", 1.)?))
            },
        )?;
        if setup.two && (setup.softness != 0. || frames.iter().any(|v| v.get("softness").is_some()))
        {
            append_track(
                clip,
                Target::Parameter {
                    constraint: setup.id,
                    parameter: Parameter::Softness,
                },
                frames,
                |v| Ok(Value::Scalar(number(v, "softness", 0.)?)),
            )?;
        }
    }
    for (name, frames) in table(source, "transform")? {
        let &(constraint, base) = constraints
            .transforms
            .get(name)
            .ok_or_else(|| format!("Unknown animated transform '{name}'"))?;
        let frames = frames.as_array().ok_or("Expected transform keys")?;
        append_track(clip, Target::Mix { constraint }, frames, |v| {
            object(
                v,
                &[
                    "time",
                    "rotateMix",
                    "translateMix",
                    "scaleMix",
                    "shearMix",
                    "curve",
                    "c2",
                    "c3",
                    "c4",
                ],
            )?;
            let (weights, mix) = mixes(v)?;
            if mix > 0. && weights.iter().zip(base).any(|(a, b)| (a - b).abs() > 1e-10) {
                return Err(format!(
                    "Independent mix channels cannot be animated for transform '{name}'"
                ));
            }
            Ok(Value::Scalar(mix))
        })?;
    }
    Ok(())
}
