//! Portable, data-only clip and motion recipe interchange. Callers own file
//! policy and publication. Imports only propose ordinary undoable commands.
use crate::{
    Command, Motion, generate,
    motion::{RecipeOptions, draft},
};
use luma_core::*;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;

mod audio;

pub const MAX_BYTES: usize = 2 * 1024 * 1024;
const CLIP: &str = "luma.rigclip";
const PRESET: &str = "luma.rigpreset";
const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Bundle {
    format: String,
    version: u32,
    ticks_per_second: i64,
    rig: RigId,
    bones: Vec<Bone>,
    clip: Clip,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Preset {
    format: String,
    version: u32,
    ticks_per_second: i64,
    motion: Motion,
    duration: i64,
    amplitude: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    options: Option<RecipeOptions>,
}

// Stop serialization at the file budget, even for a long authored clip.
struct MotionBytes(Vec<u8>);
impl std::io::Write for MotionBytes {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if buf.len() > MAX_BYTES - self.0.len() {
            return Err(std::io::Error::other("Motion file exceeds 2 MiB"));
        }
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn encode(value: &impl Serialize) -> Result<Vec<u8>> {
    let mut bytes = MotionBytes(Vec::new());
    serde_json::to_writer_pretty(&mut bytes, value).map_err(|e| e.to_string())?;
    Ok(bytes.0)
}
fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    if bytes.len() > MAX_BYTES {
        return Err("Motion file exceeds 2 MiB".into());
    }
    serde_json::from_slice(bytes).map_err(|e| format!("Invalid motion file: {e}"))
}
fn name_available(rig: &Rig, name: &str) -> Result<()> {
    if name.trim().is_empty() || name.len() > 4096 || name.contains('\0') {
        return Err("Use a nonempty clip name of at most 4096 bytes".into());
    }
    if rig.clips.iter().any(|c| c.name == name) {
        return Err(format!("Clip '{name}' already exists"));
    }
    Ok(())
}

// Reuse the exact numeric, curve, ID, time and reference checks from playback
// without requiring the caller to pass unrelated project textures.
fn validate(bones: &[Bone], clip: &Clip) -> Result<()> {
    if clip
        .tracks
        .iter()
        .any(|t| !matches!(t.target, Target::Bone { .. }))
    {
        return Err("UNSUPPORTED_FEATURE: rigclip accepts only bone transforms and events".into());
    }
    Rig {
        name: "Clip bindings".into(),
        bones: bones.to_vec(),
        clips: vec![clip.clone()],
        ..Default::default()
    }
    .validate(&[])
}

/// Export a silent, backwards-compatible v1 clip.
pub fn export_clip(rig: &Rig, id: ClipId) -> Result<Vec<u8>> {
    export_clip_with_audio(rig, id, audio::unavailable)
}

/// Use the I/O layer's canonical from_pcm verifier. Silent clips stay v1.
pub fn export_clip_with_audio(
    rig: &Rig,
    id: ClipId,
    verifier: fn(Vec<u8>) -> Result<AudioCue>,
) -> Result<Vec<u8>> {
    let clip = rig.clip(id)?;
    validate(&rig.bones, clip)?;
    let sounds = clip.events.iter().any(|e| e.audio.is_some());
    let bundle = Bundle {
        format: CLIP.into(),
        version: if sounds { audio::VERSION } else { VERSION },
        ticks_per_second: TICKS_PER_SECOND,
        rig: rig.id,
        bones: rig.bones.clone(),
        clip: clip.clone(),
    };
    if sounds {
        audio::pack(&bundle, verifier)
    } else {
        encode(&bundle)
    }
}

struct Skeleton<'a> {
    bones: BTreeMap<BoneId, &'a Bone>,
    roles: BTreeMap<&'a str, Option<BoneId>>,
    world: BTreeMap<BoneId, Affine>,
}
impl<'a> Skeleton<'a> {
    fn new(rig: &'a Rig) -> Result<Self> {
        let mut roles = BTreeMap::new();
        for b in &rig.bones {
            if let Some(role) = b.role.as_deref().filter(|s| !s.trim().is_empty()) {
                roles
                    .entry(role)
                    .and_modify(|id| *id = None)
                    .or_insert(Some(b.id));
            }
        }
        Ok(Self {
            bones: rig.bones.iter().map(|b| (b.id, b)).collect(),
            roles,
            world: rig.setup_world()?,
        })
    }
    fn resolve(&self, role: &str) -> Result<BoneId> {
        match self.roles.get(role) {
            Some(Some(id)) => Ok(*id),
            Some(None) => Err(format!(
                "Multiple bones use role '{role}'. Assign a unique role before transferring this clip."
            )),
            None => Err(format!("Assign the role '{role}' to a bone first")),
        }
    }
    fn parent(&self, b: &Bone) -> Affine {
        b.parent.map(|id| self.world[&id]).unwrap_or_default()
    }
    fn reference(&self, b: &Bone) -> f64 {
        // Zero-length controls can inherit a length reference from their parent.
        [Some(b.id), b.parent]
            .into_iter()
            .flatten()
            .find_map(|id| {
                let m = self.world[&id];
                let len = self.bones[&id].length * m.a.hypot(m.b);
                (len > 1e-9).then_some(len)
            })
            .unwrap_or(1.)
    }
}

fn scalar(key: &Key) -> Result<f64> {
    match key.value {
        Value::Scalar(x) => Ok(x),
        _ => Err("Expected a scalar transform key".into()),
    }
}

fn fresh(target: Target, mut keys: Vec<Key>) -> Track {
    for k in &mut keys {
        k.id = KeyId::new();
    }
    Track {
        id: TrackId::new(),
        target,
        keys,
    }
}

fn translations(
    tracks: &mut Vec<Track>,
    bone: BoneId,
    axes: [Option<&Track>; 2],
    m: Affine,
    scale: f64,
) -> Result<()> {
    for (channel, [x, y]) in [(Channel::X, [m.a, m.c]), (Channel::Y, [m.b, m.d])] {
        // Ignore numerical noise from exact quarter turns. A general change of
        // basis mixes X and Y. Do not silently bake dissimilar timing curves.
        let eps = x.abs().max(y.abs()) * 1e-12;
        let a = axes[0].filter(|_| x.abs() > eps);
        let b = axes[1].filter(|_| y.abs() > eps);
        let Some(track) = a.or(b) else {
            continue;
        };
        if let (Some(a), Some(b)) = (a, b)
            && !a
                .keys
                .iter()
                .map(|k| (k.tick, k.curve))
                .eq(b.keys.iter().map(|k| (k.tick, k.curve)))
        {
            return Err(format!(
                "Cannot rotate translation keys for {bone} without resampling. Match X/Y times and curves first."
            ));
        }
        let mut keys = track.keys.clone();
        for (i, k) in keys.iter_mut().enumerate() {
            let dx = if let Some(a) = a {
                scalar(&a.keys[i])?
            } else {
                0.
            };
            let dy = if let Some(b) = b {
                scalar(&b.keys[i])?
            } else {
                0.
            };
            k.value = Value::Scalar((x * dx + y * dy) * scale);
        }
        tracks.push(fresh(Target::Bone { bone, channel }, keys));
    }
    Ok(())
}

fn retarget(source: &Rig, destination: &Rig, clip: &Clip) -> Result<Vec<Track>> {
    let from = Skeleton::new(source)?;
    let to = Skeleton::new(destination)?;
    let mut tracks = Vec::new();
    let mut offsets = BTreeMap::<BoneId, [Option<&Track>; 2]>::new();
    for t in &clip.tracks {
        let Target::Bone { bone, channel } = t.target else {
            return Err("Unsupported clip track".into());
        };
        let src = *from.bones.get(&bone).ok_or("Unknown source bone")?;
        if source.id == destination.id {
            if !to.bones.contains_key(&bone) {
                return Err(format!("Original bone {} is missing", src.name));
            }
            tracks.push(fresh(t.target, t.keys.clone()));
            continue;
        }
        let role = src
            .role
            .as_deref()
            .filter(|name| !name.trim().is_empty())
            .ok_or_else(|| {
                format!(
                    "Bone '{}' needs an explicit source role for transfer",
                    src.name
                )
            })?;
        from.resolve(role)?;
        let id = to.resolve(role)?;
        let dst = to.bones[&id];
        if matches!(channel, Channel::X | Channel::Y) {
            offsets.entry(bone).or_default()[usize::from(channel == Channel::Y)] = Some(t);
            continue;
        }
        let mut keys = t.keys.clone();
        if !channel.is_scale() {
            let basis = |parent: Affine, b: &Bone| {
                parent
                    .compose(Transform::default(), b.inherit)
                    .determinant()
            };
            let (a, b) = (basis(from.parent(src), src), basis(to.parent(dst), dst));
            if a == 0. || b == 0. {
                return Err(format!("Singular rotation basis for '{role}'"));
            }
            if a.is_sign_negative() != b.is_sign_negative() {
                for k in &mut keys {
                    k.value = Value::Scalar(-scalar(k)?);
                }
            }
        }
        tracks.push(fresh(Target::Bone { bone: id, channel }, keys));
    }
    for (id, axes) in offsets {
        let src = from.bones[&id];
        let dest = to.resolve(src.role.as_deref().ok_or("Missing role")?)?;
        let dst = to.bones[&dest];
        let a = from.parent(src);
        let b = to.parent(dst);
        a.inverse()?;
        let matrix = if a == b {
            Affine::default()
        } else {
            b.inverse()? * a
        };
        translations(
            &mut tracks,
            dest,
            axes,
            matrix,
            to.reference(dst) / from.reference(src),
        )?;
    }
    Ok(tracks)
}

/// Import a v1 clip without embedded sound.
pub fn import_clip(rig: &Rig, bytes: &[u8], name: String) -> Result<Command> {
    import_clip_with_audio(rig, bytes, name, audio::unavailable)
}

/// Accept v1 and v2 clips and resolve all sound before proposing an edit.
pub fn import_clip_with_audio(
    rig: &Rig,
    bytes: &[u8],
    name: String,
    verifier: fn(Vec<u8>) -> Result<AudioCue>,
) -> Result<Command> {
    name_available(rig, &name)?;
    let b = audio::unpack(bytes, verifier)?;
    let source = Rig {
        id: b.rig,
        bones: b.bones,
        ..Default::default()
    };
    let mut clip = Clip::new(name, b.clip.duration);
    clip.tracks = retarget(&source, rig, &b.clip)?;
    clip.events = b.clip.events;
    for e in &mut clip.events {
        e.id = KeyId::new();
    }
    validate(&rig.bones, &clip)?;
    Ok(Command::AddClip { rig: rig.id, clip })
}

pub fn export_preset(motion: Motion, duration: i64, amplitude: f64) -> Result<Vec<u8>> {
    if !(8..=TICKS_PER_SECOND * 3600).contains(&duration)
        || !amplitude.is_finite()
        || amplitude.abs() > 10.
    {
        return Err("Motion requires 8 ticks to 1 hour and a finite amplitude in [-10,10]".into());
    }
    encode(&Preset {
        format: PRESET.into(),
        version: VERSION,
        ticks_per_second: TICKS_PER_SECOND,
        motion,
        duration,
        amplitude,
        options: None,
    })
}

pub fn export_recipe(
    motion: Motion,
    duration: i64,
    amplitude: f64,
    options: RecipeOptions,
) -> Result<Vec<u8>> {
    options.validate(motion, duration, amplitude)?;
    encode(&Preset {
        format: PRESET.into(),
        version: VERSION,
        ticks_per_second: TICKS_PER_SECOND,
        motion,
        duration,
        amplitude,
        options: Some(options),
    })
}

pub fn import_preset(rig: &Rig, bytes: &[u8], name: String) -> Result<Command> {
    name_available(rig, &name)?;
    let p: Preset = decode(bytes)?;
    if p.format != PRESET || p.version != VERSION || p.ticks_per_second != TICKS_PER_SECOND {
        return Err("Unsupported rigpreset format, version or timebase".into());
    }
    let id = ClipId::new();
    if let Some(options) = p.options {
        let recipe = draft(rig, id, name, p.motion, p.duration, p.amplitude, options)?;
        return Ok(Command::AddClip {
            rig: rig.id,
            clip: recipe.clip,
        });
    }
    let generated = generate(rig, id, name.clone(), p.motion, p.duration, p.amplitude)?;
    validate(&rig.bones, &generated)?;
    Ok(Command::Generate {
        rig: rig.id,
        id,
        name,
        motion: p.motion,
        duration: p.duration,
        amplitude: p.amplitude,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Document, blank, demo};

    fn arm(length: f64, parent_angle: f64) -> Project {
        let mut p = blank("Arm");
        let r = &mut p.rigs[0];
        r.bones[0].rest.rotation = parent_angle;
        let id = BoneId::new();
        r.bones.push(Bone {
            id,
            name: "Elbow".into(),
            role: Some("elbow".into()),
            length,
            parent: Some(r.bones[0].id),
            rest: Transform::default(),
            inherit: Inherit::Full,
        });
        let mut c = Clip::new("stretch", 100);
        for (channel, value) in [
            (Channel::X, 3.),
            (Channel::Rotation, 720.),
            (Channel::ScaleY, 1.5),
        ] {
            c.tracks.push(Track {
                id: TrackId::new(),
                target: Target::Bone { bone: id, channel },
                keys: [(0, channel.identity()), (100, value)]
                    .into_iter()
                    .map(|(tick, value)| Key {
                        automatic: Default::default(),
                        components: Default::default(),
                        id: KeyId::new(),
                        tick,
                        value: Value::Scalar(value),
                        curve: Curve::Bezier {
                            outgoing: [0.25, 0.],
                            incoming: [0.75, 1.],
                        },
                    })
                    .collect(),
            });
        }
        c.events.push(Event {
            audio: None,
            id: KeyId::new(),
            tick: 50,
            name: "apex".into(),
        });
        r.clips.push(c);
        p.validate().unwrap();
        p
    }

    #[test]
    fn stable_ids_in_original_rig_create_an_independent_undoable_clip() {
        let mut p = arm(4., 0.);
        let r = &mut p.rigs[0];
        r.bones[1].role = None;
        let old = &r.clips[0];
        let bytes = export_clip(r, old.id).unwrap();
        assert_eq!(export_clip(r, old.id).unwrap(), bytes);
        r.bones[1].name = "Renamed".into();
        let cmd = import_clip(r, &bytes, "copy".into()).unwrap();
        let Command::AddClip { clip, .. } = &cmd else {
            unreachable!()
        };
        assert_ne!(clip.id, old.id);
        assert_ne!(clip.events[0].id, old.events[0].id);
        assert_eq!(clip.events[0].tick, 50);
        assert_ne!(clip.tracks[0].id, old.tracks[0].id);
        assert_ne!(clip.tracks[0].keys[0].id, old.tracks[0].keys[0].id);
        assert_eq!(clip.tracks[0].keys[0].curve, old.tracks[0].keys[0].curve);
        let mut doc = Document::new(p.clone(), 6).unwrap();
        let proposed = doc.apply(6, std::slice::from_ref(&cmd), true).unwrap();
        assert_eq!(doc.project(), &p);
        doc.apply(6, &[cmd], false).unwrap();
        assert_eq!(doc.project(), &proposed);
        let r = &doc.project().rigs[0];
        for t in [0, 23, 50, 100] {
            assert_eq!(
                r.sample(Some(r.clips[0].id), t, None),
                r.sample(Some(r.clips[1].id), t, None)
            );
        }
        doc.undo(7).unwrap();
        assert_eq!(doc.project(), &p);
    }

    #[test]
    fn transferred_motion_follows_roles_and_scales_world_offsets() {
        let p = arm(4., 0.);
        let a = &p.rigs[0];
        let bytes = export_clip(a, a.clips[0].id).unwrap();
        let mut p = arm(8., 90.);
        let b = &mut p.rigs[0];
        b.bones[1].name = "Different display name".into();
        let Command::AddClip { clip, .. } = import_clip(b, &bytes, "retarget".into()).unwrap()
        else {
            unreachable!()
        };
        let bone = b.bones[1].id;
        assert_eq!(clip.sample(bone, Channel::Y, 100), Some(-6.));
        assert_eq!(clip.sample(bone, Channel::X, 100), None);
        assert_eq!(clip.sample(bone, Channel::Rotation, 100), Some(720.));
        assert_eq!(clip.sample(bone, Channel::ScaleY, 100), Some(1.5));
        b.bones[0].rest.scale_y = -1.;
        let Command::AddClip { clip, .. } = import_clip(b, &bytes, "reflected".into()).unwrap()
        else {
            unreachable!()
        };
        assert_eq!(clip.sample(bone, Channel::Rotation, 100), Some(-720.));
        assert_eq!(clip.sample(bone, Channel::Y, 100), Some(6.));
        b.bones[1].role = None;
        assert!(
            import_clip(b, &bytes, "missing".into())
                .unwrap_err()
                .contains("elbow")
        );
        for bone in &mut b.bones {
            bone.role = Some("elbow".into());
        }
        assert!(
            import_clip(b, &bytes, "duplicate".into())
                .unwrap_err()
                .contains("Multiple")
        );
    }

    #[test]
    fn reject_incompatible_timing_unsupported_data_and_malformed_headers() {
        let mut p = arm(4., 0.);
        let a = &mut p.rigs[0];
        let mut y = a.clips[0].tracks[0].clone();
        y.id = TrackId::new();
        y.target = Target::Bone {
            bone: a.bones[1].id,
            channel: Channel::Y,
        };
        y.keys[0].tick = 50;
        for k in &mut y.keys {
            k.id = KeyId::new();
        }
        a.clips[0].tracks.push(y);
        let id = a.clips[0].id;
        let bytes = export_clip(a, id).unwrap();
        let dest = arm(10., 45.);
        assert!(
            import_clip(&dest.rigs[0], &bytes, "turn".into())
                .unwrap_err()
                .contains("resampling")
        );
        assert!(import_clip(a, &bytes, "stretch".into()).is_err());
        assert!(import_clip(a, &vec![0; MAX_BYTES + 1], "oversize".into()).is_err());
        let mut bundle: Bundle = decode(&bytes).unwrap();
        bundle.version = 999;
        assert!(import_clip(a, &encode(&bundle).unwrap(), "newer".into()).is_err());
        bundle.version = VERSION;
        bundle.clip.tracks[0].keys[1].tick = 0;
        assert!(import_clip(a, &encode(&bundle).unwrap(), "collision".into()).is_err());
        a.clips[0].tracks[0].target = Target::Order;
        assert!(
            export_clip(a, id)
                .unwrap_err()
                .contains("UNSUPPORTED_FEATURE")
        );
    }

    #[test]
    fn preset_revalidates_role_eligibility_and_generated_keys() {
        let bytes = export_preset(Motion::Walk, TICKS_PER_SECOND, 1.5).unwrap();
        let r = blank("No limbs");
        assert!(
            import_preset(&r.rigs[0], &bytes, "walk".into())
                .unwrap_err()
                .contains("pelvis")
        );
        assert!(export_preset(Motion::Jump, 0, 1.).is_err());
        assert!(export_preset(Motion::Idle, FRAME, f64::NAN).is_err());
        let project = demo();
        let r = &project.rigs[0];
        let cmd = import_preset(r, &bytes, "Long stride".into()).unwrap();
        let Command::Generate { id, .. } = cmd else {
            unreachable!()
        };
        let pelvis = r
            .bones
            .iter()
            .find(|b| b.role.as_deref() == Some("pelvis"))
            .unwrap()
            .id;
        let mut doc = Document::new(project, 0).unwrap();
        doc.apply(0, &[cmd], false).unwrap();
        let c = doc.project().rigs[0].clip(id).unwrap();
        assert_eq!(c.events.len(), 2);
        assert_eq!(c.sample(pelvis, Channel::Y, TICKS_PER_SECOND / 4), Some(9.));
        assert_eq!(
            c.sample(pelvis, Channel::Y, 0),
            c.sample(pelvis, Channel::Y, c.duration)
        );
    }
}
