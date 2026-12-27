use super::*;
type Masks = Vec<(Option<SlotId>, Vec<Point>)>;
// Per-pose inverse bind products are shared by mesh vertices, polygon
// corners and curve handles. A solver changing world matrices ends the
// lifetime of its palette, so subsequent solvers see the updated pose.
pub(super) struct Palette<'a> {
    rig: &'a Rig,
    world: &'a World,
    bind: Option<World>,
    matrices: World,
}
impl<'a> Palette<'a> {
    pub(super) fn new(rig: &'a Rig, world: &'a World) -> Self {
        Self {
            rig,
            world,
            bind: None,
            matrices: World::new(),
        }
    }
    pub(super) fn auxiliary(
        &mut self,
        owner: BoneId,
        a: &Attachment,
        channels: &Channels,
    ) -> Result<Vec<Point>> {
        let (points, weights) = a.shape.control_points().ok_or("Missing control points")?;
        if !weights.is_empty() && weights.len() != points.len() {
            return Err("Point and influence counts differ".into());
        }
        self.transform(
            owner,
            a.transform.matrix(),
            channels.get(&Target::Deform { attachment: a.id }),
            points.iter().enumerate().map(|(i, &p)| (p, weights.get(i))),
        )
    }
    fn transform<'b>(
        &mut self,
        owner: BoneId,
        local: Affine,
        channel: Option<&Value>,
        vertices: impl Iterator<Item = (Point, Option<&'b Influences>)>,
    ) -> Result<Vec<Point>> {
        use std::collections::btree_map::Entry;
        let rigid = *self.world.get(&owner).ok_or("Missing slot bone")? * local;
        let mut rest_matrix = None;
        let mut out = Vec::with_capacity(vertices.size_hint().0);
        for (i, ([x, y], weights)) in vertices.enumerate() {
            let [u, v] = match channel {
                Some(Value::Deform(d)) => *d.get(i).ok_or("Deform length mismatch")?,
                _ => [0., 0.],
            };
            let p = [x + u, y + v];
            let Some(weights) = weights.filter(|v| !v.is_empty()) else {
                out.push(rigid.point(p));
                continue;
            };
            if self.bind.is_none() {
                self.bind = Some(self.rig.setup_world()?);
            }
            let bind = self.bind.as_ref().ok_or("Missing bind matrices")?;
            if rest_matrix.is_none() {
                rest_matrix = Some(*bind.get(&owner).ok_or("Missing rest owner")? * local);
            }
            let rest = rest_matrix.ok_or("Missing rest transform")?.point(p);
            let mut point = [0., 0.];
            for (id, weight) in weights {
                let transform = match self.matrices.entry(*id) {
                    Entry::Occupied(entry) => entry.into_mut(),
                    Entry::Vacant(entry) => {
                        let inv = bind.get(id).ok_or("Missing influence")?.inverse()?;
                        entry.insert(*self.world.get(id).ok_or("Missing world influence")? * inv)
                    }
                };
                let [x, y] = transform.point(rest);
                point[0] += x * weight;
                point[1] += y * weight;
            }
            out.push(point);
        }
        Ok(out)
    }
}

impl Rig {
    pub(super) fn geometry(
        &self,
        pose: &mut Pose,
        channels: &Channels,
        skins: &[&Skin],
    ) -> Result<()> {
        let attachments: BTreeMap<_, _> = self.attachments.iter().map(|a| (a.id, a)).collect();
        let slots: BTreeMap<_, _> = self.slots.iter().map(|s| (s.id, s)).collect();
        let order = match channels.get(&Target::Order) {
            Some(Value::Order(ids)) => ids
                .iter()
                .map(|id| {
                    slots
                        .get(id)
                        .copied()
                        .ok_or_else(|| format!("Unknown slot {id}"))
                })
                .collect::<Result<Vec<_>>>()?,
            _ => self.slots.iter().collect(),
        };
        let mut masks = Masks::new();
        let mut palette = Palette::new(self, &pose.world);
        let mut copied_points = 0usize;
        let mut seen = BTreeSet::new();
        for s in order {
            let slot = s.id;
            if !seen.insert(slot) {
                return Err("Repeated slot in draw order".into());
            }
            let id = match channels.get(&Target::Attachment { slot }) {
                Some(Value::Attachment(a)) => *a,
                _ => s.attachment,
            };
            if let Some(id) = id
                && !pose.inactive_bones.contains(&s.bone)
            {
                let attachment = resolve(skins, id);
                let a = attachments
                    .get(&attachment)
                    .ok_or_else(|| format!("Unknown attachment {attachment}"))?;
                let color = match channels.get(&Target::Tint { slot }) {
                    Some(Value::Color(c)) => *c,
                    _ => s.color,
                };
                let m =
                    *pose.world.get(&s.bone).ok_or("Unknown slot parent")? * a.transform.matrix();
                m.check()?;
                let mut deform_id = attachment;
                let (shape, image) = match a.shape {
                    Shape::Linked {
                        asset,
                        source,
                        share_deform,
                    } => {
                        if share_deform {
                            deform_id = source;
                        }
                        (
                            &attachments
                                .get(&source)
                                .ok_or("Missing linked mesh source")?
                                .shape,
                            Some(asset),
                        )
                    }
                    _ => (&a.shape, None),
                };
                let frame = match channels.get(&Target::Sequence { attachment }) {
                    Some(Value::Index(i)) => *i as usize,
                    _ => 0,
                };
                let render = match shape {
                    Shape::Region {
                        asset,
                        width,
                        height,
                    } => Some(quad(m, *asset, *width, *height)),
                    Shape::Sequence {
                        assets,
                        width,
                        height,
                    } => Some(quad(
                        m,
                        *assets.get(frame).ok_or("Sequence index out of range")?,
                        *width,
                        *height,
                    )),
                    Shape::Mesh {
                        asset,
                        vertices,
                        indices,
                    } => {
                        let points = palette.transform(
                            s.bone,
                            a.transform.matrix(),
                            channels.get(&Target::Deform {
                                attachment: deform_id,
                            }),
                            vertices.iter().map(|v| (v.position, Some(&v.weights))),
                        )?;
                        Some((
                            image.unwrap_or(*asset),
                            points,
                            vertices.iter().map(|v| v.uv).collect(),
                            indices.clone(),
                        ))
                    }
                    Shape::Hit { .. } | Shape::Clip { .. } | Shape::Path { .. } => {
                        let p = palette.auxiliary(s.bone, a, channels)?;
                        if let Shape::Clip { end, .. } = shape {
                            if masks.len() >= 32 {
                                return Err("More than 32 nested clipping masks".into());
                            }
                            if end.is_some_and(|id| seen.contains(&id)) {
                                return Err("Clipping end must follow mask in draw order".into());
                            }
                            masks.push((*end, p.clone()));
                        }
                        pose.auxiliary.insert(attachment, p);
                        None
                    }
                    Shape::Point => {
                        pose.auxiliary
                            .insert(attachment, vec![m.point([0., 0.]), m.point([1., 0.])]);
                        None
                    }
                    Shape::Linked { .. } => {
                        return Err("Linked mesh must directly reference a mesh".into());
                    }
                };
                if let Some((asset, vertices, uvs, indices)) = render {
                    copied_points +=
                        vertices.len() + masks.iter().map(|(_, p)| p.len()).sum::<usize>();
                    if copied_points > 4_000_000 {
                        return Err("Pose geometry exceeds four million vertices".into());
                    }
                    pose.draws.push(Draw {
                        dark: match channels.get(&Target::Dark { slot }) {
                            Some(Value::Color(c)) => *c,
                            _ => s.dark,
                        },
                        slot,
                        attachment,
                        asset,
                        vertices,
                        uvs,
                        indices,
                        color,
                        blend: s.blend,
                        clips: masks.iter().map(|(_, p)| p.clone()).collect(),
                    });
                }
            }
            masks.retain(|(end, _)| *end != Some(slot));
        }
        Ok(())
    }
}
fn quad(
    m: Affine,
    asset: AssetId,
    width: f64,
    height: f64,
) -> (AssetId, Vec<Point>, Vec<Point>, Vec<u32>) {
    let x = width * 0.5;
    let y = height * 0.5;
    (
        asset,
        [[-x, y], [x, y], [x, -y], [-x, -y]]
            .map(|p| m.point(p))
            .to_vec(),
        vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
        vec![0, 1, 2, 2, 3, 0],
    )
}

/// Even-odd polygon fill in Y-up world space, with half-open ray crossings.
fn contains(p: Point, polygon: &[Point]) -> bool {
    let Some(mut a) = polygon.last().copied() else {
        return false;
    };
    let mut inside = false;
    for &b in polygon {
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (a[0] - b[0]) * (p[1] - b[1]) / (a[1] - b[1]) + b[0]
        {
            inside = !inside;
        }
        a = b;
    }
    inside
}

impl Rig {
    /// Active hit polygons containing the world point. Hidden and skin-replaced
    /// attachments are absent from the evaluated auxiliary map.
    pub fn hits(&self, pose: &Pose, world: Point) -> Vec<AttachmentId> {
        self.attachments
            .iter()
            .filter_map(|a| {
                if matches!(a.shape, Shape::Hit { .. })
                    && contains(world, pose.auxiliary.get(&a.id)?)
                {
                    Some(a.id)
                } else {
                    None
                }
            })
            .collect()
    }
}

impl Pose {
    /// Conservative unmasked draw bounds, as minimum and maximum world XY.
    pub fn bounds(&self) -> Option<[Point; 2]> {
        let mut points = self.draws.iter().flat_map(|d| &d.vertices);
        let mut low = *points.next()?;
        let mut high = low;
        for p in points {
            for i in 0..2 {
                low[i] = low[i].min(p[i]);
                high[i] = high[i].max(p[i]);
            }
        }
        Some([low, high])
    }

    /// Frontmost visible texel at a world point. Uses the same nearest UV
    /// sampling as export, without rounding vertices to the screen pixel grid.
    pub fn pick(&self, world: Point, assets: &[Asset]) -> Option<&Draw> {
        self.picks(world, assets).next()
    }

    /// All visible texel hits at a world point, front to back.
    pub fn picks(&self, world: Point, assets: &[Asset]) -> impl Iterator<Item = &Draw> {
        self.draws.iter().rev().filter(move |d| {
            if d.color[3] <= 0. || d.clips.iter().any(|p| !contains(world, p)) {
                return false;
            }
            let Some(art) = assets.iter().find(|a| a.id == d.asset) else {
                return false;
            };
            if art.validate().is_err() {
                return false;
            }
            d.indices.as_chunks::<3>().0.iter().any(|tri| {
                let [i, j, k] = tri.map(|n| n as usize);
                if i.max(j).max(k) >= d.vertices.len().min(d.uvs.len()) {
                    return false;
                }
                let [a, b, c] = [d.vertices[i], d.vertices[j], d.vertices[k]];
                let cross = |a: Point, b: Point, c: Point| {
                    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
                };
                let area = cross(a, b, c);
                if area == 0. {
                    return false;
                }
                let u = cross(world, b, c) / area;
                let v = cross(world, c, a) / area;
                let w = cross(world, a, b) / area;
                if [u, v, w].iter().any(|&a| !(0. ..=1.).contains(&a)) {
                    return false;
                }
                let sample = |axis: usize, n: u32| {
                    let uv = u * d.uvs[i][axis] + v * d.uvs[j][axis] + w * d.uvs[k][axis];
                    ((uv * n as f64) as u32).min(n - 1)
                };
                let index = sample(1, art.height) * art.width + sample(0, art.width);
                art.pixels[4 * index as usize + 3] != 0
            })
        })
    }
}
