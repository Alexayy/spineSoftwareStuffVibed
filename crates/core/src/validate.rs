//! Referential and numeric validation at the authored/runtime data boundary.
use crate::*;
use std::collections::{BTreeSet, HashSet};
fn ensure(ok: bool, msg: impl Into<String>) -> Result<()> {
    if ok { Ok(()) } else { Err(msg.into()) }
}
fn bounded(x: f64) -> bool {
    x.abs() <= 1e9
}
fn valid_transform(t: Transform) -> bool {
    Channel::ALL.iter().all(|&c| bounded(t.get(c)))
}
fn unit(v: f64) -> bool {
    (0. ..=1.).contains(&v)
}
fn color(c: [f64; 4]) -> bool {
    c.into_iter().all(unit)
}
fn unique<'a>(entries: impl Iterator<Item = (uuid::Uuid, &'a str)>, kind: &str) -> Result<()> {
    let mut ids = BTreeSet::new();
    let mut names = BTreeSet::new();
    for (id, name) in entries {
        ensure(
            valid_name(name) && names.insert(name),
            format!("Invalid or duplicate {kind} name"),
        )?;
        ensure(ids.insert(id), format!("Duplicate {kind} ID {id}"))?;
    }
    Ok(())
}

impl Rig {
    pub fn validate(&self, assets: &[Asset]) -> Result<()> {
        ensure(valid_name(&self.name), "Invalid rig name")?;
        ensure(
            self.bones.len() <= 65536
                && self.slots.len() <= 65536
                && self.constraints.len() <= 4096
                && self.attachments.len() <= 131072
                && self.clips.len() <= 16384
                && self.skins.len() <= 4096
                && self.bones.len().saturating_mul(self.constraints.len()) <= 2_000_000,
            "Rig exceeds object limits",
        )?;
        unique(self.bones.iter().map(|b| (b.id.0, b.name.as_str())), "bone")?;
        unique(self.slots.iter().map(|s| (s.id.0, s.name.as_str())), "slot")?;
        unique(self.clips.iter().map(|c| (c.id.0, c.name.as_str())), "clip")?;
        unique(self.skins.iter().map(|s| (s.id.0, s.name.as_str())), "skin")?;
        unique(
            self.constraints.iter().map(|s| (s.id.0, s.name.as_str())),
            "constraint",
        )?;
        let setup = self.setup_world()?;
        for b in &self.bones {
            ensure(
                b.role.as_deref().is_none_or(valid_name),
                "Invalid bone role",
            )?;
            ensure(
                valid_transform(b.rest) && bounded(b.length) && b.length >= 0.,
                format!("Invalid local transform or length for {}", b.id),
            )?;
        }
        let slots: BTreeMap<_, _> = self.slots.iter().map(|s| (s.id, s)).collect();
        let attachments: BTreeMap<_, _> = self.attachments.iter().map(|a| (a.id, a)).collect();
        ensure(
            attachments.len() == self.attachments.len(),
            "Duplicate attachment ID",
        )?;
        for s in &self.slots {
            ensure(
                setup.contains_key(&s.bone) && color(s.color) && color(s.dark),
                format!("Invalid parent or color for slot {}", s.id),
            )?;
            ensure(
                s.attachment
                    .is_none_or(|a| attachments.get(&a).is_some_and(|a| a.slot == s.id)),
                format!("Missing or wrong attachment in slot {}", s.id),
            )?;
        }
        let mut names = BTreeSet::new();
        let mut mask_ends = BTreeSet::new();
        let mut polygon_budget = 16_000_000usize;
        let images: BTreeSet<_> = assets.iter().map(|a| a.id).collect();
        for a in &self.attachments {
            ensure(
                valid_name(&a.name)
                    && names.insert((a.slot, &a.name))
                    && slots.contains_key(&a.slot)
                    && valid_transform(a.transform),
                format!("Duplicate or invalid attachment {}", a.id),
            )?;
            match &a.shape {
                Shape::Region {
                    asset,
                    width,
                    height,
                } => ensure(
                    images.contains(asset) && dimensions(*width, *height),
                    format!("Invalid region size or missing image for {}", a.id),
                )?,
                Shape::Sequence {
                    assets,
                    width,
                    height,
                } => ensure(
                    !assets.is_empty()
                        && assets.iter().all(|id| images.contains(id))
                        && dimensions(*width, *height),
                    format!("Invalid sequence size or missing image for {}", a.id),
                )?,
                Shape::Mesh { asset, .. } | Shape::Linked { asset, .. } => {
                    ensure(images.contains(asset), format!("Missing image {asset}"))?
                }
                Shape::Clip { points, .. } | Shape::Hit { points, .. } => {
                    polygon_budget = polygon_budget
                        .checked_sub(points.len().saturating_mul(points.len()))
                        .ok_or("Polygon validation work limit")?;
                    if let Shape::Clip { end: Some(end), .. } = a.shape {
                        mask_ends.insert((a.slot, end));
                    }
                }
                _ => {}
            }
        }
        let index = Index {
            slots,
            attachments,
            setup,
            mask_ends,
        };
        ensure(
            index.valid_order(self.slots.iter().map(|s| s.id)),
            "Clip end must follow its mask in draw order",
        )?;
        let mut vertices = BTreeSet::new();
        for a in &self.attachments {
            index
                .validate_shape(a, &mut vertices)
                .map_err(|e| format!("Attachment {}: {e}", a.id))?;
        }
        index.clips(self)?;
        if !self.constraints.is_empty() {
            index.constraints(self)?;
            self.validate_setup_solvers()?;
        }
        for skin in &self.skins {
            for (src, dst) in &skin.mappings {
                ensure(
                    index
                        .attachments
                        .get(src)
                        .zip(index.attachments.get(dst))
                        .is_some_and(|(a, b)| a.slot == b.slot),
                    format!("Invalid mapping in skin {}", skin.id),
                )?;
            }
        }
        self.validate_skin_members()
    }
}
fn dimensions(w: f64, h: f64) -> bool {
    bounded(w) && bounded(h) && w > 0. && h > 0.
}

struct Index<'a> {
    slots: BTreeMap<SlotId, &'a Slot>,
    attachments: BTreeMap<AttachmentId, &'a Attachment>,
    setup: BTreeMap<BoneId, Affine>,
    mask_ends: BTreeSet<(SlotId, SlotId)>,
}

fn point(p: Point) -> bool {
    p.into_iter().all(bounded)
}
fn cross(a: Point, b: Point, c: Point) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])
}

fn polygon(points: &[Point]) -> Result<()> {
    let n = points.len();
    ensure(
        (3..=2048).contains(&n) && points.iter().copied().all(point),
        "Invalid polygon coordinates or vertex count",
    )?;
    let mut area = 0.;
    for i in 0..n {
        let a = points[i];
        let b = points[(i + 1) % n];
        ensure(a != b, "Zero length polygon edge")?;
        area += cross(points[0], a, b);
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let c = points[j];
            let d = points[(j + 1) % n];
            if (0..2).any(|k| a[k].max(b[k]) < c[k].min(d[k]) || c[k].max(d[k]) < a[k].min(b[k])) {
                continue;
            }
            ensure(
                cross(a, b, c) * cross(a, b, d) > 0. || cross(c, d, a) * cross(c, d, b) > 0.,
                "Self-intersecting polygon",
            )?;
        }
    }
    ensure(area.abs() > 1e-10, "Degenerate polygon")
}

impl Index<'_> {
    // Draw order and attachment tracks can be layered independently, so all
    // potential masks must end after their own slot, even when initially hidden.
    fn valid_order(&self, order: impl ExactSizeIterator<Item = SlotId>) -> bool {
        if order.len() != self.slots.len() {
            return false;
        }
        let positions = order
            .enumerate()
            .map(|(n, id)| (id, n))
            .collect::<BTreeMap<_, _>>();
        positions.keys().eq(self.slots.keys())
            && self.mask_ends.iter().all(|(a, b)| {
                positions
                    .get(a)
                    .zip(positions.get(b))
                    .is_some_and(|(a, b)| a < b)
            })
    }

    fn validate_influences(&self, weights: &Influences) -> Result<()> {
        if weights.is_empty() {
            return Ok(());
        }
        let mut sum = 0.;
        for (id, w) in weights {
            ensure(unit(*w), "Negative or nonfinite weight")?;
            self.setup
                .get(id)
                .ok_or("Unknown weight influence")?
                .inverse()?;
            sum += w;
        }
        ensure((sum - 1.).abs() <= 1e-6, "Weights must sum to one")
    }

    fn validate_shape(&self, a: &Attachment, ids: &mut BTreeSet<VertexId>) -> Result<()> {
        if let Some((points, weights)) = a.shape.control_points() {
            ensure(
                weights.is_empty() || weights.len() == points.len(),
                "Expected one weight map per point or an empty table",
            )?;
            for map in weights {
                self.validate_influences(map)?;
            }
        }
        match &a.shape {
            Shape::Mesh {
                vertices, indices, ..
            } => {
                ensure(
                    vertices.len() >= 3
                        && ids.len().saturating_add(vertices.len()) <= 1_000_000
                        && !indices.is_empty()
                        && indices.len() <= 6_000_000
                        && indices.len().is_multiple_of(3),
                    "Invalid mesh counts",
                )?;
                for v in vertices {
                    ensure(
                        ids.insert(v.id) && point(v.position) && v.uv.into_iter().all(unit),
                        "Duplicate vertex ID, invalid position or UV outside [0,1]",
                    )?;
                    self.validate_influences(&v.weights)?;
                }
                let mut faces = BTreeSet::new();
                for tri in indices.as_chunks::<3>().0 {
                    let mut face = [tri[0], tri[1], tri[2]];
                    face.sort_unstable();
                    ensure(faces.insert(face), "Duplicate triangle")?;
                    let [Some(a), Some(b), Some(c)] =
                        face.map(|i| vertices.get(i as usize).map(|v| v.position))
                    else {
                        return Err("Triangle index out of range".into());
                    };
                    ensure(cross(a, b, c).abs() > 1e-10, "Degenerate triangle")?;
                }
            }
            Shape::Linked { source, .. } => {
                ensure(
                    self.attachments.get(source).is_some_and(|src| {
                        src.slot == a.slot && matches!(src.shape, Shape::Mesh { .. })
                    }),
                    "Linked mesh must reference a mesh in the same slot",
                )?;
            }
            Shape::Clip { points, end, .. } => {
                ensure(
                    end.is_none_or(|id| self.slots.contains_key(&id) && id != a.slot),
                    "Invalid clip end slot",
                )?;
                polygon(points)?;
            }
            Shape::Hit { points, .. } => polygon(points)?,
            Shape::Path { points, closed, .. } => {
                let extra = usize::from(!*closed);
                ensure(
                    points.len() >= 3 + extra
                        && points.len() <= 12289
                        && (points.len() - extra).is_multiple_of(3)
                        && points.iter().copied().all(point),
                    "Open cubic paths require 3n+1 points, closed paths require 3n",
                )?;
            }
            _ => {}
        }
        Ok(())
    }

    fn deform_count(&self, id: AttachmentId) -> Option<usize> {
        match &self.attachments.get(&id)?.shape {
            Shape::Hit { points, .. } | Shape::Clip { points, .. } | Shape::Path { points, .. } => {
                Some(points.len())
            }
            Shape::Mesh { vertices, .. } => Some(vertices.len()),
            Shape::Linked {
                source,
                share_deform: false,
                ..
            } => match &self.attachments.get(source)?.shape {
                Shape::Mesh { vertices, .. } => Some(vertices.len()),
                _ => None,
            },
            _ => None,
        }
    }

    fn clips(&self, rig: &Rig) -> Result<()> {
        let mut track_ids = BTreeSet::new();
        // Reserve once for the per-rig uniqueness check. Always report errors
        // in document order, independent of the hash table's iteration order.
        let mut key_count = 0usize;
        let mut track_count = 0usize;
        for clip in &rig.clips {
            track_count = track_count.saturating_add(clip.tracks.len());
            key_count = key_count.saturating_add(clip.events.len());
            for track in &clip.tracks {
                key_count = key_count.saturating_add(track.keys.len());
            }
        }
        ensure(
            key_count <= 2_000_000 && track_count <= 200_000,
            "Too many animation keys or tracks",
        )?;
        let mut key_ids = HashSet::with_capacity(key_count);
        let constraints: BTreeMap<_, _> =
            rig.constraints.iter().map(|c| (c.id, &c.solver)).collect();
        for clip in &rig.clips {
            ensure(
                (0..=86400 * TICKS_PER_SECOND).contains(&clip.duration),
                "Clip duration outside 0..24 hours",
            )?;
            let mut targets = BTreeSet::new();
            for track in &clip.tracks {
                let valid = match track.target {
                    Target::Bone { bone, .. } => self.setup.contains_key(&bone),
                    Target::Dark { slot } | Target::Tint { slot } | Target::Attachment { slot } => {
                        self.slots.contains_key(&slot)
                    }
                    Target::Mix { constraint } => constraints.contains_key(&constraint),
                    Target::Parameter {
                        constraint,
                        parameter,
                    } => constraints
                        .get(&constraint)
                        .is_some_and(|solver| solver.parameter(parameter).is_some()),
                    Target::Sequence { attachment } => self
                        .attachments
                        .get(&attachment)
                        .is_some_and(|a| matches!(&a.shape, Shape::Sequence { .. })),
                    Target::Deform { attachment } => self.deform_count(attachment).is_some(),
                    Target::Order => true,
                };
                ensure(
                    valid && targets.insert(track.target) && track_ids.insert(track.id),
                    format!(
                        "Unknown or duplicate track target {:?} in clip {}",
                        track.target, clip.id
                    ),
                )?;
                let mut last = -1;
                for k in &track.keys {
                    if !key_ids.insert(k.id) || k.tick <= last || k.tick > clip.duration {
                        return Err(format!(
                            "Duplicate key, time collision or time outside clip at key {}",
                            k.id
                        ));
                    }
                    last = k.tick;
                    // Both collections are ordered, so checking the maximum
                    // is sufficient to validate all component indices.
                    if k.automatic
                        .last()
                        .is_some_and(|&i| i >= k.value.component_count())
                    {
                        return Err(format!("Invalid automatic tangent at key {}", k.id));
                    }
                    if k.components.last_key_value().is_some_and(|(&index, _)| {
                        k.value.component_count() <= 1 || index >= k.value.component_count()
                    }) {
                        return Err(format!("Invalid curve component at key {}", k.id));
                    }
                    for &curve in std::iter::once(&k.curve).chain(k.components.values()) {
                        if let Curve::Bezier {
                            outgoing: p,
                            incoming: q,
                        } = curve
                            && !(unit(p[0])
                                && unit(q[0])
                                && p[0] <= q[0]
                                && bounded(p[1])
                                && bounded(q[1]))
                        {
                            return Err(format!("Invalid Bézier handles at key {}", k.id));
                        }
                    }
                    let valid = match (track.target, &k.value) {
                        (
                            Target::Parameter {
                                constraint,
                                parameter,
                            },
                            Value::Scalar(v),
                        ) => {
                            let (lo, hi) = parameter.range();
                            let supported =
                                if let (Solver::Physics { bone, .. }, Parameter::Weight(ch)) =
                                    (constraints[&constraint], parameter)
                                {
                                    *v == 0.
                                        || matches!(ch, Channel::X | Channel::Y)
                                        || rig.bone(*bone)?.length > 0.
                                } else {
                                    true
                                };
                            supported && (lo..=hi).contains(v)
                        }
                        (Target::Bone { .. }, Value::Scalar(v)) => bounded(*v),
                        (Target::Mix { .. }, Value::Scalar(v)) => unit(*v),
                        (Target::Dark { .. } | Target::Tint { .. }, Value::Color(c)) => color(*c),
                        (Target::Attachment { slot }, Value::Attachment(a)) => a.is_none_or(|a| {
                            self.attachments.get(&a).is_some_and(|a| a.slot == slot)
                        }),
                        (Target::Order, Value::Order(order)) => {
                            self.valid_order(order.iter().copied())
                        }
                        (Target::Deform { attachment }, Value::Deform(d)) => {
                            Some(d.len()) == self.deform_count(attachment)
                                && d.iter().copied().all(point)
                        }
                        (Target::Sequence { attachment }, Value::Sequence(config)) => {
                            matches!(&self.attachments[&attachment].shape, Shape::Sequence { assets, .. } if config.frame(0, assets.len()).is_ok())
                        }
                        (Target::Sequence { attachment }, Value::Index(i)) => {
                            matches!(&self.attachments[&attachment].shape,Shape::Sequence{assets,..}if (*i as usize)<assets.len())
                        }
                        _ => false,
                    };
                    if !valid {
                        return Err(format!(
                            "Invalid value or reference at key {} for {:?}",
                            k.id, track.target
                        ));
                    }
                }
            }
            let mut last = 0;
            for e in &clip.events {
                if let Some(a) = &e.audio {
                    ensure(
                        a.sha256.len() == 64
                            && a.sha256.bytes().all(|b| b.is_ascii_hexdigit())
                            && (1..=48_000 * 60).contains(&a.frames)
                            && (0.0..=4.0).contains(&a.gain)
                            && (-1.0..=1.0).contains(&a.balance)
                            && (a.pcm.is_empty() || a.pcm.len() == a.frames as usize * 4),
                        format!("Invalid audio cue on event {}", e.id),
                    )?;
                }
                ensure(
                    e.tick >= last
                        && e.tick <= clip.duration
                        && key_ids.insert(e.id)
                        && e.name.len() <= 1024
                        && valid_name(&e.name),
                    format!("Invalid or unsorted event {}", e.id),
                )?;
                last = e.tick;
            }
        }
        Ok(())
    }

    // Include every reachable skin variant when checking feedback. A path
    // can be animated by controls outside its slot's bone hierarchy.
    fn path_inputs(
        &self,
        rig: &Rig,
        path: AttachmentId,
        budget: &mut usize,
    ) -> Result<BTreeSet<BoneId>> {
        let mut inputs = BTreeSet::new();
        let mut variants = BTreeSet::from([path]);
        variants.extend(
            rig.skins
                .iter()
                .filter_map(|skin| skin.mappings.get(&path).copied()),
        );
        for variant in variants {
            let a = self
                .attachments
                .get(&variant)
                .ok_or("Missing path variant")?;
            let Shape::Path { weights, .. } = &a.shape else {
                continue;
            };
            if weights.is_empty() || weights.iter().any(Influences::is_empty) {
                inputs.insert(self.slots[&a.slot].bone);
            }
            for map in weights {
                *budget = budget
                    .checked_sub(map.len().max(1))
                    .ok_or("Path influence work limit")?;
                inputs.extend(
                    map.iter()
                        .filter_map(|(&id, &weight)| (weight > 0.).then_some(id)),
                );
            }
        }
        Ok(inputs)
    }

    fn constraints(&self, rig: &Rig) -> Result<()> {
        let mut deps: BTreeMap<_, BTreeSet<_>> = rig
            .bones
            .iter()
            .map(|b| (b.id, b.parent.iter().copied().collect()))
            .collect();
        let mut edge = |bone: BoneId, source: BoneId| -> Result<()> {
            ensure(
                self.setup.contains_key(&source),
                "Unknown constraint source",
            )?;
            deps.get_mut(&bone)
                .ok_or("Unknown constrained bone")?
                .insert(source);
            Ok(())
        };
        let mut driver_budget = 200_000usize;
        let mut path_budget = 2_000_000usize;
        for c in &rig.constraints {
            ensure(
                unit(c.mix),
                format!("Constraint mix outside [0,1] for {}", c.id),
            )?;
            match c.solver {
                Solver::IkChain {
                    bone,
                    tip,
                    target,
                    stretch,
                    compress,
                    uniform,
                    softness,
                    ..
                } => {
                    let chain = rig.chain(bone, tip)?;
                    ensure(bounded(softness) && softness >= 0., "Invalid IK softness")?;
                    ensure(
                        !compress || bone == tip,
                        "IK compression requires a single joint",
                    )?;
                    ensure(!(stretch && softness > 0.), "Choose stretch or soft IK")?;
                    ensure(
                        !stretch || bone == tip || uniform,
                        "Stretching multiple joints requires uniform scaling",
                    )?;
                    for b in chain {
                        edge(b.id, target)?;
                    }
                }
                Solver::Transform {
                    bone,
                    target,
                    offsets,
                    weights,
                    ..
                } => {
                    edge(bone, target)?;
                    ensure(
                        offsets.into_iter().all(bounded) && weights.into_iter().all(unit),
                        "Invalid transform offsets or channel weights",
                    )?;
                }
                Solver::PathChain {
                    bone,
                    tip,
                    path,
                    position,
                    spacing,
                    offset,
                    translate_mix,
                    rotate_mix,
                    ..
                } => {
                    let a = self.attachments.get(&path).ok_or("Missing path")?;
                    ensure(
                        matches!(a.shape, Shape::Path { .. })
                            && [position, spacing, offset].into_iter().all(bounded)
                            && unit(translate_mix)
                            && unit(rotate_mix),
                        "Invalid path chain control or curve",
                    )?;
                    let inputs = self.path_inputs(rig, path, &mut path_budget)?;
                    for b in rig.chain(bone, tip)? {
                        path_budget = path_budget
                            .checked_sub(inputs.len())
                            .ok_or("Path dependency work limit")?;
                        for &source in &inputs {
                            edge(b.id, source)?;
                        }
                    }
                }
                Solver::Physics {
                    bone,
                    force_bone,
                    ref settings,
                } => {
                    settings.validate(rig.bone(bone)?.length)?;
                    if let Some(id) = force_bone {
                        edge(bone, id)?;
                    }
                }
                Solver::Dynamics {
                    bone,
                    channel,
                    hz,
                    stiffness,
                    damping,
                    mass,
                    inertia,
                    force,
                    limit,
                    force_bone,
                } => {
                    let target = rig.bone(bone)?;
                    ensure(
                        matches!(hz, 60 | 120 | 240)
                            && (0.01..=10000.).contains(&mass)
                            && (0. ..=1e6).contains(&stiffness)
                            && (0. ..=1e5).contains(&damping)
                            && (0. ..=1.).contains(&inertia)
                            && bounded(force)
                            && limit > 0.
                            && bounded(limit),
                        "Invalid dynamics settings",
                    )?;
                    ensure(
                        target.length > 0. || matches!(channel, Channel::X | Channel::Y),
                        "Angular or scale dynamics need a nonzero bone length",
                    )?;
                    if let Some(id) = force_bone {
                        edge(bone, id)?;
                    }
                }
                Solver::Slider {
                    source,
                    min,
                    max,
                    clip,
                    start,
                    end,
                    fixed_tick,
                    ..
                } => {
                    let c = rig.clip(clip)?;
                    ensure(
                        self.setup.contains_key(&source)
                            && bounded(min)
                            && bounded(max)
                            && (max - min).abs() > 1e-10
                            && (0..=c.duration).contains(&start)
                            && (0..=c.duration).contains(&end)
                            && fixed_tick.is_none_or(|t| (0..=c.duration).contains(&t)),
                        "Invalid slider range or source",
                    )?;
                    driver_budget = driver_budget
                        .checked_sub(c.tracks.len())
                        .ok_or("Slider track work limit")?;
                    for t in &c.tracks {
                        match t.target {
                            Target::Bone { bone, .. } => edge(bone, source)?,
                            Target::Mix { .. } | Target::Parameter { .. } => {
                                return Err(
                                    "Sliders cannot drive solver mixes or parameters".into()
                                );
                            }
                            _ => (),
                        }
                    }
                }

                Solver::Ik {
                    bone,
                    child,
                    target,
                    ..
                } => {
                    edge(bone, target)?;
                    let first = rig.bone(bone)?;
                    ensure(
                        first.inherit == Inherit::Full,
                        "IK requires full inheritance",
                    )?;
                    if let Some(id) = child {
                        let second = rig.bone(id)?;
                        ensure(
                            second.parent == Some(bone) && second.inherit == Inherit::Full,
                            "Second IK bone must be a direct child with full inheritance",
                        )?;
                        let t = first.rest;
                        ensure(
                            (t.scale_x.abs() - t.scale_y.abs()).abs() <= 1e-9
                                && (t.shear_x - t.shear_y).to_radians().sin().abs() <= 1e-9,
                            "Two-bone IK requires uniform upper scale and perpendicular axes",
                        )?;
                    }
                }
                Solver::Copy {
                    bone,
                    target,
                    offset,
                    ..
                } => {
                    edge(bone, target)?;
                    ensure(bounded(offset), "Invalid copy offset")?;
                }
                Solver::Follow {
                    bone,
                    path,
                    position,
                    ..
                } => {
                    let a = self.attachments.get(&path).ok_or("Missing path")?;
                    for source in self.path_inputs(rig, path, &mut path_budget)? {
                        edge(bone, source)?;
                    }
                    ensure(
                        bounded(position)
                            && matches!(a.shape, Shape::Path { .. })
                            && rig.bone(bone)?.inherit == Inherit::Full,
                        "Follow needs a cubic path, finite position and full inheritance",
                    )?;
                }
                Solver::Spring {
                    bone,
                    stiffness,
                    damping,
                    force,
                } => {
                    ensure(
                        self.setup.contains_key(&bone)
                            && (0. ..=10000.).contains(&stiffness)
                            && (0. ..=120.).contains(&damping)
                            && bounded(force),
                        "Invalid spring bone, stiffness, damping or force",
                    )?;
                }
                Solver::Driver {
                    source,
                    min,
                    max,
                    clip,
                    ..
                } => {
                    ensure(
                        self.setup.contains_key(&source)
                            && bounded(min)
                            && bounded(max)
                            && (max - min).abs() > 1e-10,
                        "Invalid driver source or range",
                    )?;
                    let tracks = &rig.clip(clip)?.tracks;
                    driver_budget = driver_budget
                        .checked_sub(tracks.len())
                        .ok_or("Driver track work limit")?;
                    for t in tracks {
                        let Target::Bone { bone, .. } = t.target else {
                            return Err("Driver clips support bone channels only".into());
                        };
                        edge(bone, source)?;
                    }
                }
            }
        }
        // Parent and solver edges are both dependencies. Kahn's algorithm
        // rejects feedback, including a target below its own IK chain.
        let mut outgoing = BTreeMap::<BoneId, Vec<BoneId>>::new();
        let mut ready = vec![];
        for (&dst, srcs) in &deps {
            if srcs.is_empty() {
                ready.push(dst);
            }
            for &src in srcs {
                outgoing.entry(src).or_default().push(dst);
            }
        }
        while let Some(src) = ready.pop() {
            deps.remove(&src);
            if let Some(next) = outgoing.remove(&src) {
                for dst in next {
                    if let Some(d) = deps.get_mut(&dst) {
                        d.remove(&src);
                        if d.is_empty() {
                            ready.push(dst);
                        }
                    }
                }
            }
        }
        ensure(
            deps.is_empty(),
            "GRAPH_CYCLE: constraint target depends on its output",
        )
    }
}
