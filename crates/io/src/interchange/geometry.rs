//! A source vertex can have a different position and deform vector for each
//! bone. Preserve the serialized order while reading deforms and require
//! agreement in setup world space before committing to Luma's one bind point.
use super::*;

struct Layout {
    owner: BoneId,
    influences: Vec<Vec<BoneId>>,
    count: usize,
    pairs: usize,
}

pub(super) struct Geometry<'a> {
    bones: &'a [Bone],
    world: &'a BTreeMap<BoneId, Affine>,
    layouts: BTreeMap<AttachmentId, Layout>,
    links: BTreeMap<AttachmentId, (AttachmentId, bool)>,
    remaining: usize,
}

fn agree(first: &mut Option<Point>, value: Point, label: &str) -> Result<()> {
    let reference = first.get_or_insert(value);
    let distance = (reference[0] - value[0]).hypot(reference[1] - value[1]);
    if !distance.is_finite() || distance > 1e-5 {
        return Err(format!(
            "Per-influence {label} differ. Cannot convert to a single bind vertex"
        ));
    }
    Ok(())
}

/// Offsets are vectors. Applying the setup translation would move the mesh
/// even at keys with no authored deltas.
fn vector(m: Affine, [x, y]: Point) -> Point {
    [x * m.a + y * m.c, x * m.b + y * m.d]
}

impl Layout {
    fn deform(&self, frame: &Json, world: &BTreeMap<BoneId, Affine>) -> Result<Value> {
        object(
            frame,
            &["time", "offset", "vertices", "curve", "c2", "c3", "c4"],
        )?;
        let offset = match frame.get("offset") {
            None => 0,
            Some(v) => v
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or("Invalid deform offset")?,
        };
        let data = items(frame, "vertices")?;
        let length = 2 * self.pairs;
        if offset > length || data.len() > length - offset {
            return Err("Deform range outside attachment".into());
        }
        let mut values = vec![[0.; 2]; self.pairs];
        for (i, v) in data.iter().enumerate() {
            let index = offset + i;
            values[index / 2][index % 2] = v.as_f64().ok_or("Expected numeric deform offset")?;
        }
        if self.influences.is_empty() {
            return Ok(Value::Deform(values));
        }
        let inverse = world[&self.owner].inverse()?;
        let mut points = Vec::with_capacity(self.count);
        let mut offsets = values.into_iter();
        for influences in &self.influences {
            let mut delta = None;
            for bone in influences {
                let p = offsets.next().ok_or("Missing deform vector")?;
                agree(&mut delta, vector(world[bone], p), "deform offsets")?;
            }
            points.push(vector(inverse, delta.ok_or("Missing deform influence")?));
        }
        Ok(Value::Deform(points))
    }
}

impl<'a> Geometry<'a> {
    pub(super) fn new(bones: &'a [Bone], world: &'a BTreeMap<BoneId, Affine>) -> Self {
        Self {
            bones,
            world,
            layouts: BTreeMap::new(),
            links: BTreeMap::new(),
            remaining: 1 << 20,
        }
    }

    pub(super) fn weighted(&self) -> bool {
        self.layouts
            .values()
            .any(|layout| !layout.influences.is_empty())
    }

    pub(super) fn link(&mut self, id: AttachmentId, source: AttachmentId, share: bool) {
        self.links.insert(id, (source, share));
    }

    fn vertices(
        &mut self,
        id: AttachmentId,
        entry: &Json,
        owner: BoneId,
        count: usize,
    ) -> Result<Vec<(Point, Influences)>> {
        let data = items(entry, "vertices")?;
        if !(3..=1_000_000).contains(&count) || data.len() < count * 2 {
            return Err("Invalid vertex count".into());
        }
        let weighted = data.len() > count * 2;
        let mut raw = data.iter();
        let mut take = || {
            raw.next()
                .and_then(Json::as_f64)
                .ok_or("Missing or nonnumeric vertex value")
        };
        let mut layout = Layout {
            count,
            owner,
            pairs: 0,
            influences: Vec::new(),
        };
        let mut vertices = Vec::with_capacity(count);
        for _ in 0..count {
            let mut weights = Influences::new();
            let position = if weighted {
                let n = take()?;
                if !(1.0..=256.).contains(&n) || n.fract() != 0. {
                    return Err("Invalid vertex influence count".into());
                }
                let mut bind = None;
                let mut ids = Vec::with_capacity(n as usize);
                for _ in 0..n as usize {
                    let index = take()?;
                    if index < 0. || index.fract() != 0. {
                        return Err("Invalid vertex bone index".into());
                    }
                    let bone = self
                        .bones
                        .get(index as usize)
                        .ok_or("Unknown vertex bone")?
                        .id;
                    let position = self.world[&bone].point([take()?, take()?]);
                    agree(&mut bind, position, "bind points")?;
                    if weights.insert(bone, take()?).is_some() {
                        return Err("Duplicate vertex influence".into());
                    }
                    ids.push(bone);
                }
                layout.pairs += ids.len();
                layout.influences.push(ids);
                self.world[&owner]
                    .inverse()?
                    .point(bind.ok_or("Missing bind point")?)
            } else {
                layout.pairs += 1;
                [take()?, take()?]
            };
            vertices.push((position, weights));
        }
        if raw.next().is_some() {
            return Err("Trailing vertex data".into());
        }
        self.layouts.insert(id, layout);
        Ok(vertices)
    }

    pub(super) fn mesh(
        &mut self,
        id: AttachmentId,
        entry: &Json,
        asset: AssetId,
        owner: BoneId,
    ) -> Result<Shape> {
        let (uv, rem) = items(entry, "uvs")?.as_chunks::<2>();
        if !rem.is_empty() {
            return Err("Malformed mesh UV coordinates".into());
        }
        let points = self.vertices(id, entry, owner, uv.len())?;
        let mut vertices = Vec::with_capacity(uv.len());
        for ([u, v], (position, weights)) in uv.iter().zip(points) {
            vertices.push(Vertex {
                id: VertexId::new(),
                position,
                weights,
                uv: [
                    u.as_f64().ok_or("Expected numeric U")?,
                    v.as_f64().ok_or("Expected numeric V")?,
                ],
            });
        }
        let indices = items(entry, "triangles")?
            .iter()
            .map(|n| {
                n.as_u64()
                    .and_then(|v| v.try_into().ok())
                    .ok_or_else(|| "Invalid triangle index".into())
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Shape::Mesh {
            asset,
            vertices,
            indices,
        })
    }

    pub(super) fn polygon(
        &mut self,
        id: AttachmentId,
        entry: &Json,
        owner: BoneId,
    ) -> Result<(Vec<Point>, Vec<Influences>)> {
        let count = entry["vertexCount"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n <= 2048)
            .ok_or("Invalid polygon count")?;
        let points = self.vertices(id, entry, owner, count)?;
        let (points, mut weights): (Vec<_>, Vec<_>) = points.into_iter().unzip();
        if weights.iter().all(Influences::is_empty) {
            weights.clear();
        }
        Ok((points, weights))
    }

    pub(super) fn tracks(
        &mut self,
        clip: &mut Clip,
        source: &Json,
        slots: &BTreeMap<String, SlotId>,
        skins: &BTreeMap<&str, Attachments>,
    ) -> Result<()> {
        for (skin, members) in table(source, "deform")? {
            let ids = skins
                .get(skin.as_str())
                .ok_or_else(|| format!("Unknown deform skin '{skin}'"))?;
            for (slot, targets) in members.as_object().ok_or("Expected deform slot map")? {
                let slot_id = *slots
                    .get(slot)
                    .ok_or_else(|| format!("Unknown deform slot '{slot}'"))?;
                for (name, frames) in targets
                    .as_object()
                    .ok_or("Expected deform attachment map")?
                {
                    let attachment = *ids.get(&(slot_id, name.clone())).ok_or_else(|| {
                        format!("Unknown deform attachment '{skin}/{slot}/{name}'")
                    })?;
                    let geometry = match self.links.get(&attachment) {
                        Some((_, true)) => {
                            return Err("Key the parent mesh for shared deforms".into());
                        }
                        Some((parent, false)) => *parent,
                        None => attachment,
                    };
                    let layout = self
                        .layouts
                        .get(&geometry)
                        .ok_or("Deforms require a mesh or polygon")?;
                    let frames = frames.as_array().ok_or("Expected deform keys")?;
                    self.remaining = self
                        .remaining
                        .checked_sub(frames.len().saturating_mul(layout.pairs))
                        .ok_or("Too many expanded deform entries")?;
                    append_track(clip, Target::Deform { attachment }, frames, |frame| {
                        layout.deform(frame, self.world)
                    })
                    .map_err(|e| format!("Deform '{skin}/{slot}/{name}': {e}"))?;
                }
            }
        }
        Ok(())
    }
}
