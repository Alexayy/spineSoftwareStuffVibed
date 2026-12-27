//! Framework-independent rig definitions and deterministic pose evaluation.
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

mod parameter;
pub use parameter::Parameter;

pub type Result<T> = std::result::Result<T, String>;
pub type Point = [f64; 2];
pub const TICKS_PER_SECOND: i64 = 120_000;
pub const FRAME: i64 = TICKS_PER_SECOND / 30;
pub const WHITE: [f64; 4] = [1.; 4];

macro_rules! ids {
    ($($id:ident),*) => {$(
        #[derive(Clone,Copy,Debug,PartialEq,Eq,Hash,PartialOrd,Ord,Serialize,Deserialize)]
        #[serde(transparent)]
        pub struct $id(pub uuid::Uuid);
        impl $id {
            pub fn new()->Self { Self(uuid::Uuid::new_v4()) }
        }
        impl Default for $id { fn default()->Self{ Self::new() } }
        impl std::fmt::Display for $id {
            fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result { self.0.fmt(f) }
        }
        impl std::str::FromStr for $id {
            type Err=uuid::Error;
            fn from_str(s:&str)->std::result::Result<Self,Self::Err>{s.parse().map(Self)}
        }
    )*};
}
ids!(
    ProjectId,
    RigId,
    AssetId,
    BoneId,
    SlotId,
    AttachmentId,
    SkinId,
    VertexId,
    ClipId,
    TrackId,
    KeyId,
    ConstraintId
);

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Transform {
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    pub shear_x: f64,
    pub shear_y: f64,
}
impl Default for Transform {
    fn default() -> Self {
        Self {
            x: 0.,
            y: 0.,
            rotation: 0.,
            scale_x: 1.,
            scale_y: 1.,
            shear_x: 0.,
            shear_y: 0.,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Affine {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Blend {
    #[default]
    Normal,
    Add,
    Multiply,
    Screen,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Inherit {
    #[default]
    Full,
    Translation,
    NoRotation,
    NoScale,
    NoReflection,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, PartialOrd, Ord, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    X,
    Y,
    Rotation,
    ScaleX,
    ScaleY,
    ShearX,
    ShearY,
}
impl Channel {
    pub const ALL: [Self; 7] = [
        Self::X,
        Self::Y,
        Self::Rotation,
        Self::ScaleX,
        Self::ScaleY,
        Self::ShearX,
        Self::ShearY,
    ];
    pub fn is_scale(self) -> bool {
        matches!(self, Self::ScaleX | Self::ScaleY)
    }
    pub fn identity(self) -> f64 {
        if self.is_scale() { 1. } else { 0. }
    }
}
impl Transform {
    pub fn get(self, c: Channel) -> f64 {
        match c {
            Channel::X => self.x,
            Channel::Y => self.y,
            Channel::Rotation => self.rotation,
            Channel::ScaleX => self.scale_x,
            Channel::ScaleY => self.scale_y,
            Channel::ShearX => self.shear_x,
            Channel::ShearY => self.shear_y,
        }
    }
    pub fn set(&mut self, c: Channel, v: f64) {
        *match c {
            Channel::X => &mut self.x,
            Channel::Y => &mut self.y,
            Channel::Rotation => &mut self.rotation,
            Channel::ScaleX => &mut self.scale_x,
            Channel::ScaleY => &mut self.scale_y,
            Channel::ShearX => &mut self.shear_x,
            Channel::ShearY => &mut self.shear_y,
        } = v;
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub id: ProjectId,
    pub name: String,
    pub rigs: Vec<Rig>,
    pub assets: Vec<Asset>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asset {
    pub id: AssetId,
    pub name: String,
    pub width: u32,
    pub height: u32,
    #[serde(skip)]
    pub pixels: Arc<Vec<u8>>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[derive(Default)]
pub struct Rig {
    pub id: RigId,
    pub name: String,
    pub bones: Vec<Bone>,
    #[serde(default)]
    pub slots: Vec<Slot>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub skins: Vec<Skin>,
    #[serde(default)]
    pub constraints: Vec<Constraint>,
    #[serde(default)]
    pub clips: Vec<Clip>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bone {
    pub id: BoneId,
    pub name: String,
    pub parent: Option<BoneId>,
    #[serde(default)]
    pub rest: Transform,
    pub length: f64,
    #[serde(default)]
    pub inherit: Inherit,
    #[serde(default)]
    pub role: Option<String>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Slot {
    /// RGB at the black endpoint with a strength independent of coverage.
    #[serde(default, skip_serializing_if = "zero_tint")]
    pub dark: [f64; 4],
    pub id: SlotId,
    pub name: String,
    pub bone: BoneId,
    pub attachment: Option<AttachmentId>,
    #[serde(default = "white")]
    pub color: [f64; 4],
    #[serde(default)]
    pub blend: Blend,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Attachment {
    pub id: AttachmentId,
    pub name: String,
    pub slot: SlotId,
    #[serde(default)]
    pub transform: Transform,
    pub shape: Shape,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Shape {
    Region {
        asset: AssetId,
        width: f64,
        height: f64,
    },
    Mesh {
        asset: AssetId,
        vertices: Vec<Vertex>,
        indices: Vec<u32>,
    },
    Linked {
        asset: AssetId,
        source: AttachmentId,
        share_deform: bool,
    },
    Hit {
        points: Vec<Point>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        weights: Vec<Influences>,
    },
    Clip {
        points: Vec<Point>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        weights: Vec<Influences>,
        end: Option<SlotId>,
    },
    Point,
    Path {
        points: Vec<Point>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        weights: Vec<Influences>,
        closed: bool,
    },
    Sequence {
        assets: Vec<AssetId>,
        width: f64,
        height: f64,
    },
}
/// An empty map denotes a rigid point following the slot bone.
pub type Influences = BTreeMap<BoneId, f64>;

impl Shape {
    /// Hit and clip polygons use one point per corner. Cubic paths include
    /// control handles as independent points. A missing table is all rigid.
    pub fn control_points(&self) -> Option<(&[Point], &[Influences])> {
        match self {
            Shape::Hit { points, weights }
            | Shape::Clip {
                points, weights, ..
            }
            | Shape::Path {
                points, weights, ..
            } => Some((points, weights)),
            _ => None,
        }
    }
    pub fn point_weights_mut(&mut self) -> Option<&mut Vec<Influences>> {
        match self {
            Shape::Hit { weights, .. }
            | Shape::Clip { weights, .. }
            | Shape::Path { weights, .. } => Some(weights),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vertex {
    pub id: VertexId,
    pub position: Point,
    pub uv: Point,
    #[serde(default)]
    pub weights: BTreeMap<BoneId, f64>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Skin {
    pub id: SkinId,
    pub name: String,
    pub mappings: BTreeMap<AttachmentId, AttachmentId>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub bones: BTreeSet<BoneId>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub constraints: BTreeSet<ConstraintId>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Constraint {
    pub id: ConstraintId,
    pub name: String,
    pub mix: f64,
    pub solver: Solver,
}
/// Multi-axis physics values in Channel::ALL order. Positive wind acts along
/// world X and positive gravity acts down, opposite world Y.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhysicsSettings {
    pub enabled: bool,
    pub hz: u32,
    pub stiffness: f64,
    pub damping: f64,
    pub mass: f64,
    pub inertia: f64,
    pub wind: f64,
    pub gravity: f64,
    pub reference_scale: f64,
    pub weights: [f64; 7],
    pub forces: [f64; 7],
    pub limits: [f64; 7],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reset_tick: Option<i64>,
}

impl Default for PhysicsSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            hz: 120,
            stiffness: 36.,
            damping: 6.,
            mass: 1.,
            inertia: 0.6,
            wind: 0.,
            gravity: 60.,
            reference_scale: 1.,
            weights: [1., 1., 0., 0., 0., 0., 0.],
            forces: [0.; 7],
            limits: [30., 30., 30., 0.4, 0.4, 20., 20.],
            reset_tick: None,
        }
    }
}
impl PhysicsSettings {
    pub fn validate(&self, length: f64) -> Result<()> {
        if !matches!(self.hz, 60 | 120 | 240)
            || !(0.01..=10000.).contains(&self.mass)
            || !(0. ..=1e6).contains(&self.stiffness)
            || !(0. ..=1e5).contains(&self.damping)
            || !(0. ..=1.).contains(&self.inertia)
            || !(1e-6..=1e6).contains(&self.reference_scale)
            || !self.weights.iter().all(|v| (0. ..=1.).contains(v))
            || !self
                .forces
                .iter()
                .chain([&self.wind, &self.gravity])
                .all(|v| v.abs() <= 1e9)
            || !self.limits.iter().all(|&v| v > 0. && v <= 1e9)
            || self
                .reset_tick
                .is_some_and(|t| !(0..=86400 * TICKS_PER_SECOND).contains(&t))
        {
            return Err("Invalid physics settings. Check frequency, positive mass, reference scale, weights and limits".into());
        }
        if length <= 0. && self.weights[2..].iter().any(|&w| w > 0.) {
            return Err("Angular, scale and shear physics require a nonzero bone length".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Solver {
    IkChain {
        bone: BoneId,
        tip: BoneId,
        target: BoneId,
        bend_positive: bool,
        stretch: bool,
        compress: bool,
        uniform: bool,
        softness: f64,
    },
    Transform {
        bone: BoneId,
        target: BoneId,
        world: bool,
        relative: bool,
        offsets: [f64; 7],
        weights: [f64; 7],
    },
    PathChain {
        bone: BoneId,
        tip: BoneId,
        path: AttachmentId,
        position: f64,
        percent: bool,
        spacing: f64,
        spacing_mode: Spacing,
        rotation: PathRotation,
        offset: f64,
        translate_mix: f64,
        rotate_mix: f64,
    },
    Physics {
        bone: BoneId,
        force_bone: Option<BoneId>,
        settings: Box<PhysicsSettings>,
    },
    Dynamics {
        bone: BoneId,
        channel: Channel,
        hz: u32,
        stiffness: f64,
        damping: f64,
        mass: f64,
        inertia: f64,
        force: f64,
        limit: f64,
        force_bone: Option<BoneId>,
    },
    Slider {
        source: BoneId,
        channel: Channel,
        min: f64,
        max: f64,
        clip: ClipId,
        world: bool,
        looping: bool,
        additive: bool,
        start: i64,
        end: i64,
        fixed_tick: Option<i64>,
    },

    Ik {
        bone: BoneId,
        child: Option<BoneId>,
        target: BoneId,
        bend_positive: bool,
    },
    Copy {
        bone: BoneId,
        target: BoneId,
        channel: Channel,
        offset: f64,
    },
    Follow {
        bone: BoneId,
        path: AttachmentId,
        position: f64,
        rotate: bool,
    },
    Spring {
        bone: BoneId,
        stiffness: f64,
        damping: f64,
        force: f64,
    },
    Driver {
        source: BoneId,
        channel: Channel,
        min: f64,
        max: f64,
        clip: ClipId,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clip {
    pub id: ClipId,
    pub name: String,
    pub duration: i64,
    #[serde(default)]
    pub tracks: Vec<Track>,
    #[serde(default)]
    pub events: Vec<Event>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<AudioCue>,
    pub id: KeyId,
    pub tick: i64,
    pub name: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioCue {
    /// Content identifier for stereo 48 kHz signed little-endian PCM.
    pub sha256: String,
    pub frames: u32,
    pub gain: f32,
    pub balance: f32,
    /// Available in authoring projects. Runtime hosts resolve the content ID.
    #[serde(skip)]
    pub pcm: Arc<Vec<u8>>,
    #[serde(skip)]
    pub peaks: Arc<Vec<u16>>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Track {
    pub id: TrackId,
    pub target: Target,
    pub keys: Vec<Key>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[derive(Copy, Eq, Ord, PartialOrd)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Target {
    Bone {
        bone: BoneId,
        channel: Channel,
    },
    Tint {
        slot: SlotId,
    },
    Dark {
        slot: SlotId,
    },
    Attachment {
        slot: SlotId,
    },
    Order,
    Deform {
        attachment: AttachmentId,
    },
    Mix {
        constraint: ConstraintId,
    },
    Parameter {
        constraint: ConstraintId,
        parameter: Parameter,
    },
    Sequence {
        attachment: AttachmentId,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Key {
    /// Numeric component indices whose cubic handles follow adjacent keys.
    /// Handles are baked on edit for consistent sampling across runtimes.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub automatic: BTreeSet<usize>,
    /// Sparse overrides on the outgoing segment. Color uses RGBA order,
    /// deformation uses x0, y0, x1, y1, ... . Older files share one curve.
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "decode_components"
    )]
    pub components: BTreeMap<usize, Curve>,
    pub id: KeyId,
    pub tick: i64,
    pub value: Value,
    #[serde(default)]
    pub curve: Curve,
}
// JSON object keys are strings. Internally tagged document commands first
// buffer the object through serde, which loses serde_json's integer-key coercion.
fn decode_components<'de, D: serde::Deserializer<'de>>(
    input: D,
) -> std::result::Result<BTreeMap<usize, Curve>, D::Error> {
    let map = BTreeMap::<String, Curve>::deserialize(input)?;
    map.into_iter()
        .map(|(text, curve)| {
            let index = text.parse::<usize>().map_err(serde::de::Error::custom)?;
            if index.to_string() != text {
                return Err(serde::de::Error::custom(
                    "Expected a decimal component index",
                ));
            }
            Ok((index, curve))
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum Value {
    Scalar(f64),
    Color([f64; 4]),
    Attachment(Option<AttachmentId>),
    Order(Vec<SlotId>),
    Deform(Vec<Point>),
    Index(u32),
    Sequence(SequencePlayback),
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[derive(Copy, Default)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Curve {
    #[default]
    Linear,
    Step,
    Bezier {
        outgoing: Point,
        incoming: Point,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[derive(Default)]
pub struct Pose {
    /// Inactive controls retain rest matrices for stable editor lookups.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub inactive_bones: BTreeSet<BoneId>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub inactive_constraints: BTreeSet<ConstraintId>,
    pub locals: BTreeMap<BoneId, Transform>,
    pub world: BTreeMap<BoneId, Affine>,
    pub draws: Vec<Draw>,
    pub auxiliary: BTreeMap<AttachmentId, Vec<Point>>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draw {
    #[serde(default, skip_serializing_if = "zero_tint")]
    pub dark: [f64; 4],
    pub slot: SlotId,
    pub attachment: AttachmentId,
    pub asset: AssetId,
    pub vertices: Vec<Point>,
    pub uvs: Vec<Point>,
    pub indices: Vec<u32>,
    pub color: [f64; 4],
    pub blend: Blend,
    #[serde(default)]
    pub clips: Vec<Vec<Point>>,
}
fn zero_tint(v: &[f64; 4]) -> bool {
    *v == [0.; 4]
}
fn white() -> [f64; 4] {
    WHITE
}
impl Clip {
    pub fn new(name: impl Into<String>, duration: i64) -> Self {
        Self {
            id: ClipId::new(),
            name: name.into(),
            duration,
            tracks: vec![],
            events: vec![],
        }
    }
}
impl Rig {
    pub fn bone(&self, id: BoneId) -> Result<&Bone> {
        self.bones
            .iter()
            .find(|b| b.id == id)
            .ok_or_else(|| format!("Unknown bone {id}"))
    }
    pub fn clip(&self, id: ClipId) -> Result<&Clip> {
        self.clips
            .iter()
            .find(|c| c.id == id)
            .ok_or_else(|| format!("Unknown clip {id}"))
    }
}
fn valid_name(value: &str) -> bool {
    value.len() <= 4096 && !value.trim().is_empty() && !value.contains('\0')
}
impl Project {
    pub fn rig(&self, id: RigId) -> Result<&Rig> {
        self.rigs
            .iter()
            .find(|r| r.id == id)
            .ok_or_else(|| format!("Unknown rig {id}"))
    }
    pub fn validate(&self) -> Result<()> {
        if !valid_name(&self.name)
            || self.rigs.is_empty()
            || self.rigs.len() > 256
            || self.assets.len() > 4096
        {
            return Err("Project needs a name, 1 to 256 rigs and at most 4096 assets".into());
        }
        let mut ids = std::collections::BTreeSet::new();
        let mut bytes = 0u64;
        for a in &self.assets {
            a.validate()?;
            bytes += a.pixels.len() as u64;
            if !ids.insert(a.id.0) || bytes > 256 * 1024 * 1024 {
                return Err("Duplicate asset ID or more than 256 MiB decoded artwork".into());
            }
        }
        for r in &self.rigs {
            if !ids.insert(r.id.0) {
                return Err("Duplicate rig ID".into());
            }
            r.validate(&self.assets)?;
        }
        Ok(())
    }
}
impl Asset {
    pub fn validate(&self) -> Result<()> {
        if !valid_name(&self.name)
            || self.width == 0
            || self.height == 0
            || self.width > 4096
            || self.height > 4096
            || self.pixels.len() != self.width as usize * self.height as usize * 4
        {
            return Err(format!("Invalid RGBA asset {}", self.id));
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Spacing {
    Fixed,
    Percent,
    Length,
    Proportional,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PathRotation {
    None,
    Tangent,
    Chain,
    ChainScale,
}
mod sequence;
mod skin;
pub use sequence::*;
mod eval;
mod math;
mod player;
mod validate;
pub use player::*;
