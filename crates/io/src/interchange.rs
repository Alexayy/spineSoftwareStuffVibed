//! Independent reader for the public 3.8 and 4.1/4.2 JSON export subset. Only filename
//! leaves are resolved. No vendor runtime, private project or embedded paths.
mod constraints;
mod geometry;
mod json;
mod modern;
use luma_core::*;
use serde::Serialize;
use serde_json::{Map, Value as Json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

const VERSION: &str = "3.8.x, 4.1.x or 4.2.x";
/// Header recognition is separate from validating the individual features.
pub fn supports_skeleton_version(version: &str) -> bool {
    version.rsplit_once('.').is_some_and(|(series, patch)| {
        matches!(series, "3.8" | "4.1" | "4.2")
            && (1..=5).contains(&patch.len())
            && (patch == "0" || !patch.starts_with('0'))
            && patch.bytes().all(|b| b.is_ascii_digit())
            && patch.parse::<u16>().is_ok()
    })
}
pub const MAX_SKELETON_JSON: usize = 8 << 20;

#[derive(Serialize)]
pub struct ConversionReport {
    pub source_version: String,
    pub warnings: Vec<String>,
    pub bones: usize,
    pub slots: usize,
    pub attachments: usize,
    pub clips: usize,
    pub assets: usize,
}
pub struct Conversion {
    pub project: Project,
    pub report: ConversionReport,
}

fn object<'a>(v: &'a Json, allowed: &[&str]) -> Result<&'a Map<String, Json>> {
    let obj = v.as_object().ok_or("Expected a JSON object")?;
    if let Some(field) = obj.keys().find(|k| !allowed.contains(&k.as_str())) {
        return Err(format!(
            "Unsupported JSON field '{field}' in {VERSION} adapter"
        ));
    }
    Ok(obj)
}
fn table<'a>(v: &'a Json, key: &str) -> Result<impl Iterator<Item = (&'a String, &'a Json)>> {
    Ok(v.get(key)
        .map(|a| {
            a.as_object()
                .ok_or_else(|| format!("Expected object '{key}'"))
        })
        .transpose()?
        .into_iter()
        .flatten())
}
fn items<'a>(v: &'a Json, key: &str) -> Result<&'a [Json]> {
    match v.get(key) {
        None => Ok(&[]),
        Some(v) => v
            .as_array()
            .map(|v| v.as_slice())
            .ok_or_else(|| format!("Expected array '{key}'")),
    }
}
fn number(v: &Json, key: &str, default: f64) -> Result<f64> {
    v.get(key).map_or(Ok(default), |v| {
        v.as_f64().ok_or_else(|| format!("Invalid number '{key}'"))
    })
}
fn text<'a>(v: &'a Json, key: &str, default: &'a str) -> Result<&'a str> {
    v.get(key).map_or(Ok(default), |v| {
        v.as_str().ok_or_else(|| format!("Invalid string '{key}'"))
    })
}
fn boolean(v: &Json, key: &str, default: bool) -> Result<bool> {
    v.get(key).map_or(Ok(default), |v| {
        v.as_bool()
            .ok_or_else(|| format!("Invalid boolean '{key}'"))
    })
}
fn color(v: &Json) -> Result<[f64; 4]> {
    hex_color(text(v, "color", "ffffffff")?)
}
fn hex_color(s: &str) -> Result<[f64; 4]> {
    if !matches!(s.len(), 6 | 8) || !s.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("Expected RGB or RGBA hex color".into());
    }
    let mut rgba = WHITE;
    for i in 0..s.len() / 2 {
        rgba[i] =
            f64::from(u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).map_err(|_| "Invalid color")?)
                / 255.;
    }
    Ok(rgba)
}
fn transform(v: &Json) -> Result<Transform> {
    Ok(Transform {
        x: number(v, "x", 0.)?,
        y: number(v, "y", 0.)?,
        rotation: number(v, "rotation", 0.)?,
        scale_x: number(v, "scaleX", 1.)?,
        scale_y: number(v, "scaleY", 1.)?,
        shear_x: number(v, "shearX", 0.)?,
        shear_y: number(v, "shearY", 0.)?,
    })
}
fn check_name(s: &str) -> Result<()> {
    if s.trim().is_empty() || s.len() > 512 || s.chars().any(char::is_control) {
        Err("Missing, long or invalid name".into())
    } else {
        Ok(())
    }
}
fn image_key<'a>(entry: &'a Json, key: &'a str) -> Result<&'a str> {
    let name = text(entry, "path", text(entry, "name", key)?)?;
    check_name(name)?;
    if name.starts_with('.')
        || name.trim() != name
        || name.contains(['/', '\\', ':'])
        || name.len() > 226
    {
        return Err(format!(
            "Expected one non-hidden texture name, got '{name}'"
        ));
    }
    Ok(name)
}

struct Art<F> {
    load: F,
    ids: BTreeMap<String, AssetId>,
    assets: Vec<Asset>,
    remaining: u64,
}
impl<F: FnMut(&str) -> Result<Asset>> Art<F> {
    fn texture(&mut self, key: &str) -> Result<AssetId> {
        if let Some(id) = self.ids.get(key) {
            return Ok(*id);
        }
        if self.ids.len() >= 4096 {
            return Err("Too many source textures".into());
        }
        let asset =
            (self.load)(key).map_err(|e| format!("Missing or invalid texture '{key}': {e}"))?;
        asset.validate()?;
        self.remaining = self
            .remaining
            .checked_sub(u64::from(asset.width) * u64::from(asset.height))
            .ok_or("Texture budget exceeded")?;
        self.ids.insert(key.to_owned(), asset.id);
        let id = asset.id;
        self.assets.push(asset);
        Ok(id)
    }
}

type Attachments = BTreeMap<(SlotId, String), AttachmentId>;

fn attachment_id(
    v: &Json,
    field: &str,
    slot: SlotId,
    ids: &Attachments,
) -> Result<Option<AttachmentId>> {
    if v[field].is_null() {
        return Ok(None);
    }
    let name = text(v, field, "")?;
    Ok(Some(
        *ids.get(&(slot, name.into()))
            .ok_or_else(|| format!("Unknown attachment '{name}'"))?,
    ))
}

fn time(v: &Json) -> Result<i64> {
    let seconds = number(v, "time", 0.)?;
    if !(0.0..=86400.).contains(&seconds) {
        return Err("Time outside 0 to 24 hours".into());
    }
    Ok((seconds * TICKS_PER_SECOND as f64).round() as i64)
}

// The native validator also checks ordering after conversion. Checking while
// reading bounds allocations for long runs of missing or colliding key times.
fn next_tick(frame: &Json, previous: &mut i64) -> Result<i64> {
    let tick = time(frame)?;
    if tick <= *previous {
        return Err(format!(
            "Non-increasing key time or rounding collision at tick {tick}"
        ));
    }
    *previous = tick;
    Ok(tick)
}

// Count arrays before normalizing 4.x maps or allocating native keys. Stop at
// the frame array so values inside it (handles, offsets, vertices) do not
// count as timelines. Geometry and draw order have separate expansion caps.
struct AnimationBudget {
    keys: usize,
    tracks: usize,
}

impl AnimationBudget {
    fn reserve(&mut self, section: &str, kind: &str, value: &Json) -> Result<()> {
        if let Some(map) = value.as_object() {
            for (name, child) in map {
                self.reserve(section, name, child)?;
            }
        } else if let Some(frames) = value.as_array() {
            let channels = match (section, kind) {
                ("bones", "translate" | "scale" | "shear")
                | ("slots", "twoColor" | "rgb2" | "rgba2") => 2,
                // Two-link IK can produce a mix and a softness track.
                ("ik", _) => 2,
                _ => 1,
            };
            self.keys = self
                .keys
                .checked_sub(frames.len().saturating_mul(channels))
                .ok_or("Too many expanded animation keys")?;
            if section != "events" {
                self.tracks = self
                    .tracks
                    .checked_sub(channels)
                    .ok_or("Too many expanded animation tracks")?;
            }
        }
        Ok(())
    }
}

fn preflight_animations(root: &Json) -> Result<()> {
    let mut budget = AnimationBudget {
        keys: 2_000_000,
        tracks: 200_000,
    };
    for (index, (name, animation)) in table(root, "animations")?.enumerate() {
        if index >= 16384 {
            return Err("Export exceeds rig object limits".into());
        }
        check_name(name)?;
        for (section, value) in animation.as_object().ok_or("Invalid animation map")? {
            budget
                .reserve(section, section, value)
                .map_err(|e| format!("Clip '{name}': {e}"))?;
        }
    }
    Ok(())
}
fn curve(v: &Json) -> Result<Curve> {
    match v.get("curve") {
        Some(c) if c.is_number() => Ok(Curve::Bezier {
            outgoing: [number(v, "curve", 0.)?, number(v, "c2", 0.)?],
            incoming: [number(v, "c3", 1.)?, number(v, "c4", 1.)?],
        }),
        _ if ["c2", "c3", "c4"].iter().any(|key| v.get(key).is_some()) => {
            Err("Orphan curve handles".into())
        }
        Some(Json::Array(handles)) if handles.len() == 4 => {
            let [a, b, c, d] = handles.as_chunks::<4>().0[0]
                .each_ref()
                .map(|p| p.as_f64().ok_or("Expected numeric Bézier handle"));
            Ok(Curve::Bezier {
                outgoing: [a?, b?],
                incoming: [c?, d?],
            })
        }
        Some(c) if c == "stepped" => Ok(Curve::Step),
        None => Ok(Curve::Linear),
        _ => Err("Unsupported curve encoding. Use linear, stepped or 3.8 numeric handles".into()),
    }
}
fn append_track(
    clip: &mut Clip,
    target: Target,
    frames: &[Json],
    mut value: impl FnMut(&Json) -> Result<Value>,
) -> Result<()> {
    let mut track = Track {
        id: TrackId::new(),
        target,
        keys: vec![],
    };
    let mut previous = -1;
    for frame in frames {
        let tick = next_tick(frame, &mut previous)?;
        let value = value(frame)?;
        let curve = match target {
            Target::Attachment { .. } | Target::Order => Curve::Step,
            _ => curve(frame)?,
        };
        track.keys.push(Key {
            id: KeyId::new(),
            components: Default::default(),
            automatic: Default::default(),
            value,
            curve,
            tick,
        });
        clip.duration = clip.duration.max(tick);
    }
    clip.tracks.push(track);
    Ok(())
}
/// The external timeline stores absolute offsets from setup slots. Fill any
/// gaps with untouched slots in the original painter order.
fn order(frame: &Json, setup: &[Slot], indices: &BTreeMap<&str, usize>) -> Result<Value> {
    object(frame, &["time", "offsets"])?;
    let mut moved = vec![false; setup.len()];
    let mut output = vec![None; setup.len()];
    for entry in items(frame, "offsets")? {
        object(entry, &["slot", "offset"])?;
        let index = *indices
            .get(text(entry, "slot", "")?)
            .ok_or("Unknown draw order slot")?;
        let delta = entry["offset"]
            .as_i64()
            .ok_or("Expected integer slot offset")?;
        let target = (index as i64)
            .checked_add(delta)
            .and_then(|n| usize::try_from(n).ok())
            .filter(|&n| n < setup.len())
            .ok_or("Draw order offset outside slot range")?;
        if moved[index] || output[target].is_some() {
            return Err("Conflicting draw order offsets".into());
        }
        moved[index] = true;
        output[target] = Some(setup[index].id);
    }
    let mut untouched = setup
        .iter()
        .zip(moved)
        .filter_map(|(slot, moved)| (!moved).then_some(slot.id));
    Ok(Value::Order(
        output
            .into_iter()
            .map(|v| {
                v.or_else(|| untouched.next())
                    .ok_or_else(|| "Missing draw order slot".to_string())
            })
            .collect::<Result<_>>()?,
    ))
}

fn animation(
    name: &str,
    source: &Json,
    bones: &BTreeMap<String, BoneId>,
    slots: &BTreeMap<String, SlotId>,
    ids: &Attachments,
    events: &BTreeSet<String>,
    setup: &[Slot],
) -> Result<Clip> {
    object(
        source,
        &[
            "bones",
            "slots",
            "events",
            "draworder",
            "deform",
            "ik",
            "transform",
        ],
    )?;
    let mut clip = Clip::new(name, 0);
    for (name, timelines) in table(source, "bones")? {
        let bone = *bones
            .get(name)
            .ok_or_else(|| format!("Unknown animated bone '{name}'"))?;
        for kind in object(timelines, &["rotate", "translate", "scale", "shear"])?.keys() {
            let frames = items(timelines, kind)?;
            let channels: &[(Channel, &str)] = match kind.as_str() {
                "rotate" => &[(Channel::Rotation, "angle")],
                "scale" => &[(Channel::ScaleX, "x"), (Channel::ScaleY, "y")],
                "shear" => &[(Channel::ShearX, "x"), (Channel::ShearY, "y")],
                _ => &[(Channel::X, "x"), (Channel::Y, "y")],
            };
            for &(channel, field) in channels {
                let mut previous: Option<f64> = None;
                append_track(&mut clip, Target::Bone { bone, channel }, frames, |v| {
                    if kind == "rotate" {
                        object(v, &["time", "angle", "curve", "c2", "c3", "c4"])?;
                    } else {
                        object(v, &["time", "x", "y", "curve", "c2", "c3", "c4"])?;
                    }
                    let x = number(v, field, channel.identity())?;
                    if channel == Channel::Rotation
                        && previous.is_some_and(|a| (x - a).abs() >= 180.)
                    {
                        return Err("Ambiguous rotation turn of 180 degrees or more. Insert intermediate keys".into());
                    }
                    previous = Some(x);
                    Ok(Value::Scalar(x))
                })?;
            }
        }
    }
    for (name, timelines) in table(source, "slots")? {
        let slot = *slots
            .get(name)
            .ok_or_else(|| format!("Unknown animated slot '{name}'"))?;
        if timelines.get("color").is_some() && timelines.get("twoColor").is_some() {
            return Err(format!(
                "Overlapping color and twoColor tracks in slot '{name}'"
            ));
        }
        for kind in object(timelines, &["attachment", "color", "twoColor"])?.keys() {
            let frames = items(timelines, kind)?;
            if kind == "attachment" {
                append_track(&mut clip, Target::Attachment { slot }, frames, |v| {
                    object(v, &["time", "name"])?;
                    Ok(Value::Attachment(attachment_id(v, "name", slot, ids)?))
                })?;
            } else if kind == "twoColor" {
                for (target, field) in [
                    (Target::Tint { slot }, "light"),
                    (Target::Dark { slot }, "dark"),
                ] {
                    append_track(&mut clip, target, frames, |v| {
                        object(v, &["time", "light", "dark", "curve", "c2", "c3", "c4"])?;
                        Ok(Value::Color(hex_color(text(v, field, "")?)?))
                    })?;
                }
            } else {
                append_track(&mut clip, Target::Tint { slot }, frames, |v| {
                    object(v, &["time", "color", "curve", "c2", "c3", "c4"])?;
                    Ok(Value::Color(color(v)?))
                })?;
            }
        }
    }
    if source.get("draworder").is_some() {
        let indices = setup
            .iter()
            .enumerate()
            .map(|(i, s)| (s.name.as_str(), i))
            .collect();
        append_track(
            &mut clip,
            Target::Order,
            items(source, "draworder")?,
            |frame| order(frame, setup, &indices),
        )?;
    }
    for frame in items(source, "events")? {
        object(frame, &["name", "time"])?;
        let name = text(frame, "name", "")?;
        if !events.contains(name) {
            return Err(format!("Unknown event '{name}'"));
        }
        let tick = time(frame)?;
        clip.duration = clip.duration.max(tick);
        clip.events.push(Event {
            audio: None,
            id: KeyId::new(),
            name: name.into(),
            tick,
        });
    }
    Ok(clip)
}

pub fn import_skeleton(path: &Path, images: &Path) -> Result<Conversion> {
    if path.extension().is_none_or(|v| v != "json") {
        return Err("Select a JSON export".into());
    }
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or("Invalid JSON filename")?;
    let bytes = luma_runtime::read_limited(path, MAX_SKELETON_JSON)?;
    import_skeleton_bytes(&bytes, name, |key| {
        let file = if key.ends_with(".png") {
            key.to_owned()
        } else {
            format!("{key}.png")
        };
        super::import_image(&images.join(file))
    })
}

pub fn import_skeleton_bytes(
    bytes: &[u8],
    name: &str,
    load: impl FnMut(&str) -> Result<Asset>,
) -> Result<Conversion> {
    if bytes.len() > MAX_SKELETON_JSON {
        return Err("Exported JSON exceeds 8 MiB".into());
    }
    let json::Unique(mut root) = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let meta = &root["skeleton"];
    let version = text(meta, "spine", "missing")?.to_owned();
    if !supports_skeleton_version(&version) {
        return Err(format!(
            "Unsupported exported skeleton version '{version}'. Expected {VERSION}"
        ));
    }
    preflight_animations(&root)?;
    let modern = if version.starts_with("4.") {
        modern::prepare(&mut root)?
    } else {
        BTreeMap::new()
    };
    let meta = &root["skeleton"];
    check_name(name)?;
    object(
        &root,
        &[
            "skeleton",
            "ik",
            "transform",
            "bones",
            "slots",
            "skins",
            "animations",
            "events",
        ],
    )?;
    let fields = object(
        meta,
        &[
            "spine",
            "hash",
            "images",
            "audio",
            "x",
            "y",
            "width",
            "height",
            "fps",
            "referenceScale",
        ],
    )?;
    // Enforce native object limits before expanding skins, keys and assets.
    if items(&root, "bones")?.len() > 65536
        || items(&root, "slots")?.len() > 65536
        || items(&root, "skins")?.len() > 4097
    {
        return Err("Export exceeds rig object limits".into());
    }
    let mut warnings = vec![
        "Generated fresh IDs. Source authoring history, folders and non-runtime settings cannot be recovered.".to_owned(),
        "Animation times are rounded to 120,000 ticks per second. Duration follows the final key or event.".into(),
    ];
    if !matches!(
        version.as_str(),
        "3.8.24" | "4.1.9" | "4.1.15" | "4.2.1" | "4.2.13"
    ) {
        warnings.push(format!(
            "Patch {version} has no dedicated compatibility fixture. Check the converted poses and timing against the source export."
        ));
    }
    if modern.values().any(modern::has_partial_tint) {
        warnings.push("An RGB-only or alpha-only timeline fills the other channels from the setup tint. When layered, it can replace tint changes on a lower track.".into());
    }
    let skipped = fields
        .keys()
        .filter(|k| k.as_str() != "spine")
        .cloned()
        .collect::<Vec<_>>();
    if !skipped.is_empty() {
        warnings.push(format!(
            "Ignored skeleton metadata and source directory hints: {}",
            skipped.join(", ")
        ));
    }
    let mut art = Art {
        load,
        ids: BTreeMap::new(),
        assets: vec![],
        remaining: luma_runtime::MAX_PIXELS,
    };
    let mut rig = Rig {
        name: name.into(),
        ..Rig::default()
    };
    let mut bones = BTreeMap::new();
    let mut slots = BTreeMap::new();
    let mut events = BTreeSet::new();
    let mut bone_color = false;
    let mut membership = constraints::Membership::default();
    for b in items(&root, "bones")? {
        object(
            b,
            &[
                "name",
                "parent",
                "length",
                "x",
                "y",
                "rotation",
                "scaleX",
                "scaleY",
                "shearX",
                "shearY",
                "transform",
                "skin",
                "color",
            ],
        )?;
        let n = text(b, "name", "")?;
        check_name(n)?;
        bone_color |= b.get("color").is_some();
        let parent = if b.get("parent").is_some() {
            let key = text(b, "parent", "")?;
            Some(
                *bones
                    .get(key)
                    .ok_or_else(|| format!("Missing or unordered parent '{key}'"))?,
            )
        } else {
            None
        };
        let inherit = match text(b, "transform", "normal")? {
            "normal" => Inherit::Full,
            "onlyTranslation" => Inherit::Translation,
            mode => return Err(format!("Unsupported inheritance '{mode}'")),
        };
        let id = BoneId::new();
        if bones.insert(n.to_owned(), id).is_some() {
            return Err("Duplicate bone name".into());
        }
        if boolean(b, "skin", false)? {
            membership.bones.insert(id);
        }
        rig.bones.push(Bone {
            id,
            name: n.into(),
            parent,
            length: number(b, "length", 0.)?,
            rest: transform(b)?,
            role: None,
            inherit,
        });
    }
    if bone_color {
        warnings.push("Ignored source bone display colors".into());
    }
    let constraints = constraints::setup(&root, &bones, &mut rig, &mut membership)?;
    if !rig.constraints.is_empty() {
        warnings.push("Constraints use Luma's solvers. Check world-space transforms, scaled or reflected parents and positions near IK reach limits.".into());
    }
    let world = rig.setup_world()?;
    let mut geometry = geometry::Geometry::new(&rig.bones, &world);
    let source_slots = items(&root, "slots")?;
    for s in source_slots {
        object(s, &["name", "bone", "color", "dark", "attachment", "blend"])?;
        let n = text(s, "name", "")?;
        check_name(n)?;
        let id = SlotId::new();
        if slots.insert(n.to_owned(), id).is_some() {
            return Err("Duplicate slot name".into());
        }
        let blend = match text(s, "blend", "normal")? {
            "normal" => Blend::Normal,
            "additive" => Blend::Add,
            "multiply" => Blend::Multiply,
            "screen" => Blend::Screen,
            mode => return Err(format!("Unsupported blend '{mode}'")),
        };
        rig.slots.push(Slot {
            dark: if s.get("dark").is_some() {
                hex_color(text(s, "dark", "")?)?
            } else {
                [0.; 4]
            },
            id,
            name: n.into(),
            bone: *bones
                .get(text(s, "bone", "")?)
                .ok_or("Missing slot parent")?,
            color: color(s)?,
            blend,
            attachment: None,
        });
    }
    let slot_lookup = rig
        .slots
        .iter()
        .map(|s| (s.id, s))
        .collect::<BTreeMap<_, _>>();
    let mut skins = items(&root, "skins")?.iter().collect::<Vec<_>>();
    skins.sort_by_key(|s| s["name"] != "default");
    // Allocate all IDs before resolving linked parents, including forward references.
    let mut by_skin = BTreeMap::new();
    let mut meshes_by_id = BTreeSet::new();
    let mut attachment_budget = 131072usize;
    for &s in &skins {
        object(s, &["name", "attachments", "bones", "ik", "transform"])?;
        let n = text(s, "name", "")?;
        check_name(n)?;
        let mut entries = Attachments::new();
        for (slot_name, list) in table(s, "attachments")? {
            let slot = *slots.get(slot_name).ok_or("Missing attachment slot")?;
            for (key, entry) in list.as_object().ok_or("Invalid attachment map")? {
                check_name(key)?;
                attachment_budget = attachment_budget
                    .checked_sub(1)
                    .ok_or("Too many source attachments")?;
                let id = AttachmentId::new();
                if entry["type"] == "mesh" {
                    meshes_by_id.insert(id);
                }
                entries.insert((slot, key.clone()), id);
            }
        }
        if by_skin.insert(n, entries).is_some() {
            return Err("Duplicate skin name".into());
        }
    }
    // A skin-only key has no drawable in the base pose. Map it to a
    // non-rendering auxiliary point so setup and attachment keys can still
    // resolve before the user chooses a replacement skin. Do not add these
    // placeholders to by_skin, which also resolves mesh and deform references.
    let mut logical = by_skin.get("default").cloned().unwrap_or_default();
    let mut generated = 0;
    for entries in by_skin.values() {
        for (slot, key) in entries.keys() {
            if let std::collections::btree_map::Entry::Vacant(entry) =
                logical.entry((*slot, key.clone()))
            {
                attachment_budget = attachment_budget
                    .checked_sub(1)
                    .ok_or("Too many attachments after adding skin placeholders")?;
                let id = AttachmentId::new();
                entry.insert(id);
                rig.attachments.push(Attachment {
                    id,
                    slot: *slot,
                    name: key.clone(),
                    shape: Shape::Point,
                    transform: Transform::default(),
                });
                generated += 1;
            }
        }
    }
    if generated > 0 {
        warnings.push(format!("Generated {generated} non-rendering point placeholders for skin-only attachment keys. They appear as auxiliary points at their slot origins when no skin supplies artwork."));
    }
    let ids = &logical;
    let mut meshes = false;
    let mut metadata_colors = false;
    let mut aliases = false;
    let mut read_shape = |id: AttachmentId,
                          slot: SlotId,
                          slot_name: &str,
                          key: &str,
                          entry: &Json|
     -> Result<(Shape, Transform)> {
        let mut transform_value = Transform::default();
        let alias = text(entry, "name", key)?;
        check_name(alias)?;
        aliases |= alias != key;
        let kind = text(entry, "type", "region")?;
        let tint = color(entry)?;
        if matches!(kind, "boundingbox" | "clipping" | "point") {
            metadata_colors |= entry.get("color").is_some();
        } else if tint != WHITE {
            return Err("Attachment-level color is unsupported".into());
        }
        let shape = match kind {
            "region" => {
                object(
                    entry,
                    &[
                        "name", "path", "type", "color", "width", "height", "x", "y", "rotation",
                        "scaleX", "scaleY",
                    ],
                )?;
                transform_value = transform(entry)?;
                Shape::Region {
                    asset: art.texture(image_key(entry, key)?)?,
                    width: number(entry, "width", 0.)?,
                    height: number(entry, "height", 0.)?,
                }
            }
            "mesh" => {
                object(
                    entry,
                    &[
                        "name",
                        "path",
                        "type",
                        "color",
                        "uvs",
                        "vertices",
                        "triangles",
                        "hull",
                        "edges",
                        "width",
                        "height",
                    ],
                )?;
                meshes = true;
                geometry.mesh(
                    id,
                    entry,
                    art.texture(image_key(entry, key)?)?,
                    slot_lookup[&slot].bone,
                )?
            }
            "linkedmesh" => {
                object(
                    entry,
                    &[
                        "name", "path", "type", "color", "skin", "parent", "deform", "width",
                        "height",
                    ],
                )?;
                let parent = text(entry, "parent", "")?;
                let source_skin = text(entry, "skin", "default")?;
                let parent_key = (slot, parent.to_owned());
                let source = *by_skin
                    .get(source_skin)
                    .and_then(|entries| entries.get(&parent_key))
                    .ok_or_else(|| {
                        format!("Unknown parent '{source_skin}/{slot_name}/{parent}'")
                    })?;
                if !meshes_by_id.contains(&source) {
                    return Err("A linked mesh must reference a mesh directly".into());
                }
                let share_deform = boolean(entry, "deform", true)?;
                geometry.link(id, source, share_deform);
                Shape::Linked {
                    asset: art.texture(image_key(entry, key)?)?,
                    source,
                    share_deform,
                }
            }
            "boundingbox" => {
                object(entry, &["name", "type", "vertices", "vertexCount", "color"])?;
                let (points, weights) = geometry.polygon(id, entry, slot_lookup[&slot].bone)?;
                Shape::Hit { points, weights }
            }
            "clipping" => {
                object(
                    entry,
                    &["name", "type", "vertices", "vertexCount", "color", "end"],
                )?;
                let end = if entry["end"].is_null() {
                    None
                } else {
                    Some(
                        *slots
                            .get(text(entry, "end", "")?)
                            .ok_or("Unknown clipping end slot")?,
                    )
                };
                let (points, weights) = geometry.polygon(id, entry, slot_lookup[&slot].bone)?;
                Shape::Clip {
                    points,
                    weights,
                    end,
                }
            }
            "point" => {
                object(entry, &["name", "type", "x", "y", "rotation", "color"])?;
                transform_value = transform(entry)?;
                Shape::Point
            }
            kind => return Err(format!("Unsupported attachment type '{kind}'")),
        };
        Ok((shape, transform_value))
    };
    for s in skins {
        let n = text(s, "name", "")?;
        let mut skin = Skin {
            bones: Default::default(),
            constraints: Default::default(),
            id: SkinId::new(),
            name: n.into(),
            mappings: BTreeMap::new(),
        };
        membership.add(s, &mut skin, &bones, &constraints)?;
        for (slot_name, list) in table(s, "attachments")? {
            let slot = *slots.get(slot_name).ok_or("Missing attachment slot")?;
            for (key, entry) in list.as_object().ok_or("Invalid attachment map")? {
                let ident = (slot, key.clone());
                let id = by_skin[n][&ident];
                if n != "default" {
                    let original = ids
                        .get(&ident)
                        .ok_or_else(|| format!("No attachment for '{slot_name}/{key}'"))?;
                    skin.mappings.insert(*original, id);
                }
                let (shape, transform_value) = read_shape(id, slot, slot_name, key, entry)
                    .map_err(|err| format!("Attachment '{n}/{slot_name}/{key}': {err}"))?;
                rig.attachments.push(Attachment {
                    id,
                    slot,
                    name: if n == "default" {
                        key.clone()
                    } else {
                        format!("{n} / {key}")
                    },
                    shape,
                    transform: transform_value,
                });
            }
        }
        if n != "default" {
            rig.skins.push(skin);
        }
    }
    membership.validate(&rig.skins)?;
    if aliases {
        warnings.push("Attachment display names use the skin keys. Alternate source names are used for texture lookup unless an explicit path overrides them.".into());
    }
    if metadata_colors {
        warnings.push("Ignored display colors for hit polygons, clips and points".into());
    }
    if meshes {
        warnings.push(
            "Mesh UVs and triangles imported. Editor hull and edge annotations are omitted.".into(),
        );
    }
    if geometry.weighted() {
        warnings.push("Weighted geometry uses a single bind point and deform offset per vertex. Agreement tolerance is 0.00001 art pixels.".into());
    }
    for (slot, source) in rig.slots.iter_mut().zip(source_slots) {
        slot.attachment = attachment_id(source, "attachment", slot.id, ids)
            .map_err(|e| format!("Slot '{}': {e}", slot.name))?;
    }
    for (event, def) in table(&root, "events")? {
        check_name(event)?;
        object(def, &[])?;
        events.insert(event.clone());
    }
    if !events.is_empty() {
        warnings.push(
            "Only fired event names and times are retained. Unused event definitions are omitted."
                .into(),
        );
    }
    let mut order_budget = 1usize << 20;
    for (name, source) in table(&root, "animations")? {
        order_budget = order_budget
            .checked_sub(
                items(source, "draworder")?
                    .len()
                    .saturating_mul(slots.len()),
            )
            .ok_or("Too many expanded draw order entries")?;
        let clip = animation(name, source, &bones, &slots, ids, &events, &rig.slots)
            .and_then(|mut clip| {
                if let Some(tracks) = modern.get(name) {
                    modern::timelines(&mut clip, tracks, &bones, &slots, ids, &rig.slots)?;
                }
                constraints::tracks(&mut clip, source, &constraints)?;
                geometry.tracks(&mut clip, source, &slots, &by_skin)?;
                Ok(clip)
            })
            .map_err(|e| format!("Clip '{name}': {e}"))?;
        rig.clips.push(clip);
    }
    if rig
        .clips
        .iter()
        .flat_map(|c| &c.tracks)
        .any(|track| matches!(track.target, Target::Deform { .. }))
    {
        warnings.push("Sparse deform offsets are interpreted as indices in the flat coordinate array. Check the first moving point of each imported track.".into());
    }
    if rig.slots.iter().any(|s| s.dark != [0.; 4])
        || rig
            .clips
            .iter()
            .flat_map(|c| &c.tracks)
            .any(|t| matches!(t.target, Target::Dark { .. }))
    {
        warnings.push(
            "The dark tint uses its alpha as strength. RGB values default to full strength.".into(),
        );
    }
    let report = ConversionReport {
        source_version: version,
        warnings,
        bones: rig.bones.len(),
        slots: rig.slots.len(),
        attachments: rig.attachments.len(),
        clips: rig.clips.len(),
        assets: art.assets.len(),
    };
    let project = Project {
        id: ProjectId::new(),
        name: name.into(),
        rigs: vec![rig],
        assets: art.assets,
    };
    project.validate()?;
    Ok(Conversion { project, report })
}

#[cfg(test)]
mod budget_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn share_limits_across_maps_without_counting_nested_payloads() -> Result<()> {
        let mut budget = AnimationBudget { keys: 7, tracks: 4 };
        budget.reserve(
            "bones",
            "bones",
            &json!({
                "root":{"translate":[{"curve":[0,0,1,1]}, {"time":1}]}
            }),
        )?;
        budget.reserve("slots", "slots", &json!({"art":{"rgb2":[{}]}}))?;
        budget.reserve("events", "events", &json!([{"name":"cue"}]))?;
        assert_eq!((budget.keys, budget.tracks), (0, 0));
        assert!(budget.reserve("events", "events", &json!([{}])).is_err());
        assert!(budget.reserve("ik", "reach", &json!([])).is_err());
        Ok(())
    }
}
