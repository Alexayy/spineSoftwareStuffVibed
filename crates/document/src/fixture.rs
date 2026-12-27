//! Original, generated "Beacon" survey robot. Textures are supersampled from
//! geometric primitives. After creation these are ordinary embedded images.
use super::*;
use std::sync::Arc;

pub fn blank(name: &str) -> Project {
    let root = Bone {
        id: BoneId::new(),
        name: "Root".into(),
        parent: None,
        rest: Transform::default(),
        length: 0.,
        inherit: Inherit::Full,
        role: Some("root".into()),
    };
    Project {
        id: ProjectId::new(),
        name: name.into(),
        rigs: vec![Rig {
            name: "Rig 1".into(),
            bones: vec![root],
            ..Default::default()
        }],
        assets: vec![],
    }
}

type Rgb = [u8; 3];
const INK: Rgb = [18, 29, 46];
const METAL: Rgb = [58, 78, 103];
const ENAMEL: Rgb = [238, 232, 209];
const ICE: Rgb = [117, 255, 224];
const SUN: Rgb = [255, 158, 65];
const SEA: Rgb = [44, 197, 183];
#[derive(Clone, Copy)]
enum Part {
    Helmet,
    Chest,
    Joint,
    Boot,
    Gauntlet,
    Pennant,
}
fn pixel(part: Part, mut x: f64, mut y: f64, paint: Rgb) -> [u8; 4] {
    let mut out = [0; 4];
    if matches!(part, Part::Helmet | Part::Chest) {
        (x, y) = (y, -x)
    }
    let mut rect = |cx: f64, cy: f64, w: f64, h: f64, r: f64, color: Rgb| {
        let u = (x - cx).abs() - w + r;
        let v = (y - cy).abs() - h + r;
        if u.max(0.).hypot(v.max(0.)) <= r && u <= r && v <= r {
            out = [color[0], color[1], color[2], 255]
        }
    };
    match part {
        Part::Helmet => {
            rect(-0.38, -0.67, 0.045, 0.22, 0.04, INK);
            rect(-0.38, -0.85, 0.115, 0.12, 0.11, INK);
            rect(-0.38, -0.85, 0.07, 0.075, 0.07, ICE);
            rect(0., 0.1, 0.97, 0.48, 0.16, INK);
            rect(0., 0.1, 0.91, 0.41, 0.12, METAL);
            rect(0., 0.1, 0.85, 0.83, 0.47, INK);
            rect(0., 0.08, 0.79, 0.76, 0.42, paint);
            rect(-0.24, -0.55, 0.24, 0.035, 0.03, ENAMEL);
            rect(0.08, 0.14, 0.68, 0.48, 0.35, INK);
            rect(0.08, 0.08, 0.60, 0.35, 0.29, [36, 57, 74]);
            for xx in [-0.19, 0.38] {
                rect(xx, 0.11, 0.077, 0.18, 0.075, ICE);
                rect(xx, 0.05, 0.045, 0.085, 0.04, [244, 255, 255]);
            }
            rect(0.07, 0.73, 0.23, 0.046, 0.036, INK);
        }
        Part::Chest => {
            rect(0., 0., 0.66, 0.98, 0.26, INK);
            rect(0., 0., 0.54, 0.91, 0.21, METAL);
            rect(0., 0.61, 0.62, 0.066, 0.05, INK);
            rect(0., -0.095, 0.97, 0.70, 0.34, INK);
            rect(0., -0.12, 0.9, 0.62, 0.28, ENAMEL);
            rect(0., -0.29, 0.9, 0.44, 0.28, paint);
            rect(0., -0.08, 0.4, 0.34, 0.34, INK);
            rect(0., -0.08, 0.26, 0.23, 0.23, METAL);
            rect(0., -0.08, 0.16, 0.14, 0.14, ICE);
            rect(0., -0.77, 0.53, 0.095, 0.08, INK);
        }
        Part::Joint | Part::Gauntlet => {
            rect(0., 0., 0.98, 0.78, 0.35, INK);
            rect(0., 0., 0.90, 0.60, 0.3, METAL);
            rect(-0.56, 0., 0.30, 0.66, 0.30, INK);
            rect(-0.56, 0., 0.16, 0.34, 0.16, ENAMEL);
            rect(0.16, 0., 0.46, 0.94, 0.25, INK);
            rect(
                0.16,
                0.,
                0.39,
                0.79,
                0.2,
                if matches!(part, Part::Gauntlet) {
                    paint
                } else {
                    ENAMEL
                },
            );
            rect(
                0.37,
                0.,
                0.05,
                0.79,
                0.,
                if matches!(part, Part::Gauntlet) {
                    ENAMEL
                } else {
                    paint
                },
            );
            if matches!(part, Part::Gauntlet) {
                rect(0.79, 0., 0.19, 0.72, 0.18, INK);
            }
        }
        Part::Boot => {
            rect(0., 0., 0.97, 0.90, 0.45, INK);
            rect(0., -0.08, 0.88, 0.66, 0.41, paint);
            rect(0., 0.45, 0.92, 0.13, 0.07, INK);
        }
        Part::Pennant => {
            if y.abs() < (0.82 - 0.14 * x) && (x < 0.53 + 0.48 * y.abs()) {
                out = if (x * 6.).floor() as i32 % 3 == 1 {
                    [255, 208, 147, 255]
                } else {
                    [233, 76, 70, 255]
                };
            }
        }
    }
    out
}
fn art(name: &str, part: Part, paint: Rgb, w: f64, h: f64) -> Asset {
    let (width, height) = ((w * 2.) as u32, (h * 2.) as u32);
    let img = image::RgbaImage::from_fn(width, height, |i, j| {
        let x = (2. * i as f64 + 1.) / width as f64 - 1.;
        let y = (2. * j as f64 + 1.) / height as f64 - 1.;
        image::Rgba(pixel(part, x, y, paint))
    });
    Asset {
        id: AssetId::new(),
        name: format!("{name}.png"),
        width,
        height,
        pixels: Arc::new(img.into_raw()),
    }
}

fn joint(
    r: &mut Rig,
    parent: BoneId,
    role: &str,
    x: f64,
    y: f64,
    rotation: f64,
    length: f64,
) -> BoneId {
    let id = BoneId::new();
    let name = role.replace('_', " ");
    r.bones.push(Bone {
        id,
        name,
        parent: Some(parent),
        rest: Transform {
            x,
            y,
            rotation,
            ..Default::default()
        },
        length,
        role: Some(role.into()),
        inherit: Inherit::Full,
    });
    id
}
struct Pieces<'a> {
    rig: &'a mut Rig,
    assets: &'a mut Vec<Asset>,
    skin: Skin,
}
impl Pieces<'_> {
    fn attach(
        &mut self,
        bone: BoneId,
        part: Part,
        width: f64,
        height: f64,
        x: f64,
    ) -> AttachmentId {
        let name = self.rig.bone(bone).unwrap().name.clone();
        let slot = SlotId::new();
        let id = AttachmentId::new();
        self.rig.slots.push(Slot {
            dark: [0.; 4],
            id: slot,
            name: name.clone(),
            bone,
            attachment: Some(id),
            color: WHITE,
            blend: Blend::Normal,
        });
        for (label, paint, aid) in [("Amber", SUN, id), ("Lagoon", SEA, AttachmentId::new())] {
            let a = art(&format!("{name} {label}"), part, paint, width, height);
            self.rig.attachments.push(Attachment {
                id: aid,
                slot,
                name: label.into(),
                transform: Transform {
                    x,
                    ..Default::default()
                },
                shape: Shape::Region {
                    asset: a.id,
                    width,
                    height,
                },
            });
            self.assets.push(a);
            if matches!(part, Part::Pennant) {
                break;
            }
            if id != aid {
                self.skin.mappings.insert(id, aid);
            }
        }
        id
    }
}

pub fn demo() -> Project {
    let mut p = blank("Beacon");
    let r = &mut p.rigs[0];
    r.name = "Beacon".into();
    let root = r.bones[0].id;
    let pelvis = joint(r, root, "pelvis", 0., 0., 0., 12.);
    let torso = joint(r, pelvis, "torso", 0., 0., 90., 76.);
    let head = joint(r, torso, "head", 76., 0., 0., 46.);
    let scarf = joint(r, torso, "scarf", 66., 24., 106., 63.);
    let tip = joint(r, scarf, "tail", 63., 0., 12., 46.);
    let mut legs = vec![];
    let mut arms = vec![];
    for (side, s) in [("left", -1.), ("right", 1.)] {
        let thigh = joint(
            r,
            pelvis,
            &format!("thigh_{side}"),
            s * 16.,
            0.,
            -86. + s * 6.,
            47.,
        );
        let shin = joint(r, thigh, &format!("shin_{side}"), 47., 0., -8., 46.);
        let foot = joint(r, shin, &format!("foot_{side}"), 46., 0., 94. - s * 6., 22.);
        let arm = joint(
            r,
            torso,
            &format!("arm_{side}"),
            53.,
            -33. * s,
            -180. + s * 19.,
            44.,
        );
        let hand = joint(r, arm, &format!("forearm_{side}"), 44., 0., -s * 8., 43.);
        legs.push((thigh, shin, foot));
        arms.push((arm, hand));
    }
    let mut parts = Pieces {
        rig: r,
        assets: &mut p.assets,
        skin: Skin {
            bones: Default::default(),
            constraints: Default::default(),
            id: SkinId::new(),
            name: "Lagoon".into(),
            mappings: BTreeMap::new(),
        },
    };
    let cloth = parts.attach(scarf, Part::Pennant, 116., 26., 54.);
    for (thigh, shin, foot) in legs {
        parts.attach(thigh, Part::Joint, 72., 31., 22.);
        parts.attach(shin, Part::Gauntlet, 70., 32., 22.);
        parts.attach(foot, Part::Boot, 46., 29., 8.);
    }
    parts.attach(arms[0].0, Part::Joint, 67., 27., 22.);
    parts.attach(arms[0].1, Part::Gauntlet, 68., 30., 23.);
    parts.attach(torso, Part::Chest, 98., 83., 34.);
    parts.attach(head, Part::Helmet, 98., 99., 29.);
    parts.attach(arms[1].0, Part::Joint, 67., 27., 22.);
    parts.attach(arms[1].1, Part::Gauntlet, 68., 30., 23.);
    parts.rig.skins.push(parts.skin);
    mesh::grid(r, cloth, 8, 2).unwrap();
    mesh::bind(r, cloth, &[scarf, tip]).unwrap();
    r.constraints.push(Constraint {
        id: ConstraintId::new(),
        name: "Scarf follow".into(),
        mix: 0.35,
        solver: Solver::Copy {
            bone: tip,
            target: head,
            channel: Channel::Rotation,
            offset: 12.,
        },
    });
    for m in Motion::STARTER {
        let duration = match m {
            Motion::Idle => 60,
            Motion::Run => 20,
            Motion::Wave => 54,
            _ => 30,
        } * FRAME;
        let mut c = generate(r, ClipId::new(), format!("{m:?}"), m, duration, 1.).unwrap();
        if matches!(m, Motion::Idle | Motion::Walk | Motion::Run) {
            for (tick, value) in [(0, -8.), (duration / 2, 14.), (duration, -8.)] {
                key(
                    &mut c,
                    Target::Bone {
                        bone: tip,
                        channel: Channel::Rotation,
                    },
                    tick,
                    Value::Scalar(value),
                    Curve::Bezier {
                        outgoing: [0.4, 0.],
                        incoming: [0.6, 1.],
                    },
                );
            }
        }
        r.clips.push(c);
    }
    p
}
