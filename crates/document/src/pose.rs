//! Transfer a full, unconstrained local pose. A snapshot never carries edits,
//! solver state or a file path. Applying it is a single document transaction.
use crate::{Command, library};
use luma_core::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_BYTES: usize = library::MAX_BYTES;
const FORMAT: &str = "luma.rigpose";
const VERSION: u32 = 1;
const MAX_BONES: usize = 4096 / Channel::ALL.len();

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    format: String,
    version: u32,
    ticks_per_second: i64,
    rig: RigId,
    clip: Option<ClipId>,
    tick: i64,
    bones: Vec<Local>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Local {
    /// Keep the ancestor for role and parent validation without keying it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    context_only: bool,
    bone: BoneId,
    parent: Option<BoneId>,
    role: Option<String>,
    inherit: Inherit,
    // The fixed-size array, in Channel::ALL order, requires all seven values.
    local: [f64; 7],
}

fn time(clip: Option<&Clip>, tick: i64) -> Result<()> {
    if (0..=clip.map_or(0, |c| c.duration)).contains(&tick) {
        Ok(())
    } else {
        Err("Pose time must lie within the clip, or be zero in Setup".into())
    }
}

fn count(n: usize) -> Result<()> {
    if !(1..=MAX_BONES).contains(&n) {
        return Err(format!(
            "A pose needs 1 to {MAX_BONES} bones to fit one undoable transaction"
        ));
    }
    Ok(())
}

pub fn export_pose(rig: &Rig, clip: Option<ClipId>, tick: i64) -> Result<Vec<u8>> {
    export_subset(rig, clip, tick, None)
}

pub fn export_subset(
    rig: &Rig,
    clip: Option<ClipId>,
    tick: i64,
    selection: Option<&BTreeSet<BoneId>>,
) -> Result<Vec<u8>> {
    let mut needed = BTreeSet::new();
    if let Some(set) = selection {
        for &id in set {
            let mut cursor = Some(id);
            while let Some(i) = cursor {
                if !needed.insert(i) {
                    break;
                }
                cursor = rig.bone(i)?.parent;
            }
        }
    }
    count(if selection.is_some() {
        needed.len()
    } else {
        rig.bones.len()
    })?;
    let selected = clip.map(|id| rig.clip(id)).transpose()?;
    time(selected, tick)?;
    // Run the same sampler on a structural projection. Baking IK and then
    // solving it again when the keys are applied would move the intended pose.
    let mut plain = Rig {
        id: rig.id,
        name: rig.name.clone(),
        bones: rig.bones.clone(),
        ..Default::default()
    };
    if let Some(c) = selected {
        plain.clips.push(Clip {
            id: c.id,
            name: c.name.clone(),
            duration: c.duration,
            tracks: c
                .tracks
                .iter()
                .filter(|t| matches!(t.target, Target::Bone { .. }))
                .cloned()
                .collect(),
            events: vec![],
        });
    }
    plain.validate(&[])?;
    let pose = plain.sample(clip, tick, None)?;
    let mut bones = Vec::with_capacity(rig.bones.len());
    for b in &rig.bones {
        if selection.is_some() && !needed.contains(&b.id) {
            continue;
        }
        let t = pose.locals[&b.id];
        let local = Channel::ALL.map(|ch| t.get(ch));
        if local.iter().any(|v| !v.is_finite()) {
            return Err("Nonfinite pose sample".into());
        }
        bones.push(Local {
            context_only: selection.is_some_and(|set| !set.contains(&b.id)),
            bone: b.id,
            parent: b.parent,
            role: b.role.clone(),
            inherit: b.inherit,
            local,
        });
    }
    let snapshot = Snapshot {
        format: FORMAT.into(),
        version: VERSION,
        ticks_per_second: TICKS_PER_SECOND,
        rig: rig.id,
        clip,
        tick,
        bones,
    };
    let data = serde_json::to_vec_pretty(&snapshot).map_err(|e| e.to_string())?;
    if data.len() > MAX_BYTES {
        return Err("Pose exceeds 2 MiB".into());
    }
    Ok(data)
}

fn resolve(source: &Snapshot, rig: &Rig) -> Result<BTreeMap<BoneId, BoneId>> {
    let mut roles: BTreeMap<&str, Option<BoneId>> = BTreeMap::new();
    for b in &rig.bones {
        if let Some(role) = b.role.as_deref().filter(|v| !v.trim().is_empty()) {
            roles
                .entry(role)
                .and_modify(|id| *id = None)
                .or_insert(Some(b.id));
        }
    }
    let mut ids = BTreeMap::new();
    let mut used = BTreeSet::new();
    for b in &source.bones {
        let id = if source.rig == rig.id {
            rig.bone(b.bone)?.id
        } else {
            let role = b
                .role
                .as_deref()
                .filter(|v| !v.trim().is_empty())
                .ok_or_else(|| format!("Missing role for pose bone {}", b.bone))?;
            match roles.get(role) {
                Some(Some(id)) => *id,
                Some(None) => return Err(format!("Ambiguous destination role '{role}'")),
                None => return Err(format!("Missing destination role '{role}'")),
            }
        };
        if ids.insert(b.bone, id).is_some() || !used.insert(id) {
            return Err("Duplicate pose ID or role".into());
        }
    }
    Ok(ids)
}

fn relative(channel: Channel, local: f64, rest: f64) -> Result<f64> {
    let value = if channel.is_scale() {
        if rest == 0. {
            return Err("Cannot key a pose against a zero setup scale".into());
        }
        local / rest
    } else {
        local - rest
    };
    let check = if channel.is_scale() {
        rest * value
    } else {
        rest + value
    };
    if !value.is_finite()
        || value.abs() > 1e9
        || !check.is_finite()
        || (check - local).abs() > 1e-12 * local.abs().max(1.)
    {
        return Err(format!("Cannot represent pose channel {channel:?} safely"));
    }
    Ok(value)
}

pub fn import_pose(rig: &Rig, clip: ClipId, tick: i64, bytes: &[u8]) -> Result<Vec<Command>> {
    import_blended(rig, clip, tick, bytes, 1.)
}

pub fn import_blended(
    rig: &Rig,
    clip: ClipId,
    tick: i64,
    bytes: &[u8],
    mix: f64,
) -> Result<Vec<Command>> {
    if !(0.0..=1.).contains(&mix) || mix == 0. {
        return Err("Use a pose mix greater than 0 and up to 1".into());
    }
    let c = rig.clip(clip)?;
    time(Some(c), tick)?;
    if bytes.len() > MAX_BYTES {
        return Err("Pose exceeds 2 MiB".into());
    }
    let source: Snapshot =
        serde_json::from_slice(bytes).map_err(|e| format!("Invalid pose: {e}"))?;
    if source.format != FORMAT
        || source.version != VERSION
        || source.ticks_per_second != TICKS_PER_SECOND
    {
        return Err("Unsupported pose format, version or timebase".into());
    }
    if !(0..=86400 * TICKS_PER_SECOND).contains(&source.tick)
        || source.clip.is_none() && source.tick != 0
    {
        return Err("Invalid pose capture time".into());
    }
    count(source.bones.len())?;
    let ids = resolve(&source, rig)?;
    let mut commands = Vec::with_capacity(ids.len() * Channel::ALL.len());
    let mut draft = rig.clone();
    let trial = draft
        .clips
        .iter_mut()
        .find(|c| c.id == clip)
        .ok_or("Missing destination clip")?;
    for b in source.bones {
        let bone = ids[&b.bone];
        let dest = rig.bone(bone)?;
        let parent = b
            .parent
            .map(|id| ids.get(&id).copied().ok_or("Missing pose parent"))
            .transpose()?;
        if parent != dest.parent || b.inherit != dest.inherit {
            return Err(format!(
                "Incompatible parent or inheritance for '{}'",
                dest.name
            ));
        }
        if b.context_only {
            continue;
        }
        for (channel, local) in Channel::ALL.into_iter().zip(b.local) {
            let value = relative(channel, local, dest.rest.get(channel))?;
            let value = if mix == 1. {
                value
            } else {
                let now = c.sample(bone, channel, tick).unwrap_or(channel.identity());
                now + (value - now) * mix
            };
            let target = Target::Bone { bone, channel };
            let curve = c
                .tracks
                .iter()
                .find(|t| t.target == target)
                .and_then(|t| {
                    t.keys
                        .binary_search_by_key(&tick, |k| k.tick)
                        .ok()
                        .map(|i| t.keys[i].curve)
                })
                .unwrap_or(Curve::Linear);
            crate::key(trial, target, tick, Value::Scalar(value), curve);
            commands.push(Command::SetKey {
                rig: rig.id,
                clip,
                bone,
                channel,
                tick,
                value,
                curve,
            });
        }
    }
    if commands.is_empty() {
        return Err("No keyed bones in pose".into());
    }
    // Include destination constraints in the preflight, without mutating it.
    draft.sample(Some(clip), tick, None)?;
    Ok(commands)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Document, blank};

    fn fixture() -> Project {
        let mut p = blank("Pose test");
        let r = &mut p.rigs[0];
        let root = r.bones[0].id;
        let child = BoneId::new();
        r.bones.push(Bone {
            id: child,
            parent: Some(root),
            name: "Hand".into(),
            role: Some("hand".into()),
            length: 20.,
            inherit: Inherit::Full,
            rest: Transform {
                x: 7.,
                rotation: 10.,
                scale_x: -2.,
                ..Default::default()
            },
        });
        r.constraints.push(Constraint {
            id: ConstraintId::new(),
            name: "Follow".into(),
            mix: 1.,
            solver: Solver::Copy {
                bone: child,
                target: root,
                channel: Channel::Rotation,
                offset: 100.,
            },
        });
        let mut clip = Clip::new("From", 8000);
        let mut other = Clip::new("To", 8000);
        let target = Target::Bone {
            bone: child,
            channel: Channel::Rotation,
        };
        crate::key(&mut clip, target, 0, Value::Scalar(0.), Curve::Linear);
        crate::key(&mut clip, target, 8000, Value::Scalar(720.), Curve::Linear);
        crate::key(&mut other, target, 123, Value::Scalar(2.), Curve::Step);
        other.events.push(Event {
            audio: None,
            id: KeyId::new(),
            name: "unchanged".into(),
            tick: 500,
        });
        r.clips = vec![clip, other];
        p.validate().unwrap();
        p
    }

    #[test]
    fn subframe_pose_excludes_solver_and_preserves_existing_curves() {
        let p = fixture();
        let r = &p.rigs[0];
        let child = r.bones[1].id;
        let (from, to) = (r.clips[0].id, r.clips[1].id);
        let bytes = export_pose(r, Some(from), 2001).unwrap();
        let expected = 10. + 720. * (2001. / 8000.);
        let snapshot: Snapshot = serde_json::from_slice(&bytes).unwrap();
        assert!((snapshot.bones[1].local[2] - expected).abs() < 1e-8);
        assert_eq!(
            r.sample(Some(from), 2001, None).unwrap().locals[&child].rotation,
            100.
        );
        let commands = import_pose(r, to, 123, &bytes).unwrap();
        assert_eq!(commands.len(), 14);
        let mut doc = Document::new(p.clone(), 42).unwrap();
        doc.apply(42, &commands, false).unwrap();
        let result = &doc.project().rigs[0].clips[1];
        assert!(
            (result.sample(child, Channel::Rotation, 123).unwrap() - (expected - 10.)).abs() < 1e-8
        );
        assert_eq!(result.tracks[0].keys[0].curve, Curve::Step);
        assert_eq!(result.tracks[0].keys[0].id, r.clips[1].tracks[0].keys[0].id);
        assert_eq!(result.events, r.clips[1].events);
        assert_eq!(doc.revision(), 43);
        doc.undo(43).unwrap();
        assert_eq!(doc.project(), &p);
    }

    #[test]
    fn setup_snapshot_maps_by_role_and_restores_absolute_locals() {
        let p = fixture();
        let bytes = export_pose(&p.rigs[0], None, 0).unwrap();
        let mut q = fixture();
        let r = &mut q.rigs[0];
        r.bones[1].name = "Palm".into();
        r.bones[1].rest.x = 12.;
        r.bones[1].rest.scale_x = 4.;
        let to = r.clips[1].id;
        let commands = import_pose(r, to, 42, &bytes).unwrap();
        let mut doc = Document::new(q, 0).unwrap();
        doc.apply(0, &commands, false).unwrap();
        let r = &doc.project().rigs[0];
        let id = r.bones[1].id;
        assert_eq!(r.clips[1].sample(id, Channel::X, 42), Some(-5.));
        assert_eq!(r.clips[1].sample(id, Channel::ScaleX, 42), Some(-0.5));
        assert_eq!(r.bones[1].rest.x, 12.);
    }

    #[test]
    fn unsafe_mappings_and_invalid_files_fail_before_returning_commands() {
        let p = fixture();
        let a = &p.rigs[0];
        assert!(export_pose(a, None, 1).is_err());
        assert!(export_pose(a, Some(a.clips[0].id), 8001).is_err());
        let bytes = export_pose(a, None, 0).unwrap();
        let mut q = fixture();
        let r = &mut q.rigs[0];
        let to = r.clips[1].id;
        assert!(import_pose(r, to, 8001, &bytes).is_err());
        assert!(import_pose(r, to, 0, &vec![0; MAX_BYTES + 1]).is_err());
        let mut invalid: Snapshot = serde_json::from_slice(&bytes).unwrap();
        invalid.version = 2;
        assert!(import_pose(r, to, 0, &serde_json::to_vec(&invalid).unwrap()).is_err());
        invalid.version = 1;
        invalid.bones[1].parent = None;
        assert!(import_pose(r, to, 0, &serde_json::to_vec(&invalid).unwrap()).is_err());
        r.bones[1].rest.scale_x = 0.;
        assert!(
            import_pose(r, to, 0, &bytes)
                .unwrap_err()
                .contains("zero setup scale")
        );
        r.bones[1].role = None;
        assert!(import_pose(r, to, 0, &bytes).unwrap_err().contains("role"));
        r.bones[1].role = Some("root".into());
        assert!(
            import_pose(r, to, 0, &bytes)
                .unwrap_err()
                .contains("Ambiguous")
        );
    }
}
