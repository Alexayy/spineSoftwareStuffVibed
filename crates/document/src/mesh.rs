use super::*;

pub fn normalize(weights: &mut BTreeMap<BoneId, f64>) -> Result<()> {
    let sum: f64 = weights.values().sum();
    if !sum.is_finite() || sum <= 0. || weights.values().any(|x| *x < 0.) {
        return Err("Weights must be finite, nonnegative, and sum to more than zero".into());
    }
    weights.retain(|_, v| *v > 0.);
    for w in weights.values_mut() {
        *w /= sum;
    }
    Ok(())
}

pub(super) fn check_topology(r: &Rig, new: &Attachment) -> Result<()> {
    let Some(old) = r.attachments.iter().find(|a| a.id == new.id) else {
        return Ok(());
    };
    if let Shape::Mesh { vertices, .. } = &old.shape {
        let same = matches!(&new.shape,Shape::Mesh{vertices:next,..} if next.iter().map(|v|v.id).eq(vertices.iter().map(|v|v.id)));
        // A rest-position edit should never silently turn triangles inside
        // out. Reordering indices explicitly is a different operation.
        if same
            && let (
                Shape::Mesh { indices, .. },
                Shape::Mesh {
                    vertices: next,
                    indices: updated,
                    ..
                },
            ) = (&old.shape, &new.shape)
            && indices == updated
            && vertices
                .iter()
                .zip(next)
                .any(|(a, b)| a.position != b.position)
        {
            for (face, triangle) in indices.as_chunks::<3>().0.iter().enumerate() {
                let winding = |points: &[Vertex]| -> Result<f64> {
                    let [a, b, c] = triangle.map(|i| {
                        points
                            .get(i as usize)
                            .map(|v| v.position)
                            .ok_or("Invalid triangle index")
                    });
                    Ok(triangulate::turn(a?, b?, c?))
                };
                if winding(vertices)?.signum() != winding(next)?.signum() {
                    return Err(format!(
                        "Bind edit would reverse triangle {}. Rebuild the face or move the vertex closer",
                        face + 1
                    ));
                }
            }
        }
        if !same
            && (vertices.iter().any(|v| !v.weights.is_empty())
                || r.clips
                    .iter()
                    .flat_map(|c| &c.tracks)
                    .any(|t| t.target == Target::Deform { attachment: new.id })
                || r.attachments
                    .iter()
                    .any(|a| matches!(a.shape,Shape::Linked{source,..} if source==new.id)))
        {
            return Err(
                "Topology change would invalidate weights, linked geometry or deformation keys"
                    .into(),
            );
        }
    }
    Ok(())
}
pub(super) fn vertices(r: &mut Rig, id: AttachmentId) -> Result<&mut Vec<Vertex>> {
    match r
        .attachments
        .iter_mut()
        .find(|a| a.id == id)
        .map(|a| &mut a.shape)
    {
        Some(Shape::Mesh { vertices, .. }) => Ok(vertices),
        _ => Err("Select an independent mesh".into()),
    }
}
pub(super) fn grid(r: &mut Rig, id: AttachmentId, cols: u32, rows: u32) -> Result<()> {
    if !(1..=256).contains(&cols) || !(1..=256).contains(&rows) {
        return Err("Choose 1 to 256 subdivisions on each axis".into());
    }
    let a = r
        .attachments
        .iter_mut()
        .find(|a| a.id == id)
        .ok_or("Unknown attachment")?;
    let Shape::Region {
        asset,
        width,
        height,
    } = a.shape
    else {
        return Err("Grid conversion needs a region".into());
    };
    let (mut vertices, mut indices) = (Vec::new(), Vec::new());
    for j in 0..=rows {
        for i in 0..=cols {
            let u = i as f64 / cols as f64;
            let v = j as f64 / rows as f64;
            vertices.push(Vertex {
                id: VertexId::new(),
                position: [width * (u - 0.5), height * (0.5 - v)],
                uv: [u, v],
                weights: BTreeMap::new(),
            });
            if i < cols && j < rows {
                let k = j * (cols + 1) + i;
                let l = k + cols + 1;
                indices.extend([k, k + 1, l + 1, k, l + 1, l])
            }
        }
    }
    a.shape = Shape::Mesh {
        asset,
        vertices,
        indices,
    };
    Ok(())
}
pub(super) fn bind_count(r: &Rig, id: AttachmentId) -> Result<usize> {
    let shape = &attachment(r, id)?.shape;
    match shape {
        Shape::Mesh { vertices, .. } => Ok(vertices.len()),
        _ => shape
            .control_points()
            .map(|(p, _)| p.len())
            .ok_or_else(|| "Select a mesh, path or polygon".to_string()),
    }
}
pub(super) fn bind(r: &mut Rig, id: AttachmentId, bones: &[BoneId]) -> Result<()> {
    if bones.is_empty() || bones.len() > 128 {
        return Err("Choose 1 to 128 influences".into());
    }
    let world = r.setup_world()?;
    let a = r
        .attachments
        .iter()
        .find(|a| a.id == id)
        .ok_or("Unknown attachment")?;
    let slot = r
        .slots
        .iter()
        .find(|s| s.id == a.slot)
        .ok_or("Missing slot")?;
    let bind = *world.get(&slot.bone).ok_or("Missing owner")? * a.transform.matrix();
    let mut segments = vec![];
    for &b in bones {
        let m = *world.get(&b).ok_or("Missing influence")?;
        m.inverse()?;
        let [x, y] = m.point([r.bone(b)?.length, 0.]);
        segments.push((b, m.x, m.y, x - m.x, y - m.y))
    }
    let influence = |position: Point| -> Result<Influences> {
        let [x, y] = bind.point(position);
        let mut weights = Influences::new();
        for &(id, a, b, dx, dy) in &segments {
            let t = (((x - a) * dx + (y - b) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0., 1.);
            let d2 = (x - a - dx * t).powi(2) + (y - b - dy * t).powi(2);
            weights.insert(id, 1. / (1. + d2));
        }
        normalize(&mut weights)?;
        Ok(weights)
    };
    let shape = &mut r
        .attachments
        .iter_mut()
        .find(|a| a.id == id)
        .ok_or("Missing surface")?
        .shape;
    if let Shape::Mesh { vertices, .. } = shape {
        for v in vertices {
            v.weights = influence(v.position)?;
        }
    } else {
        let (points, _) = shape
            .control_points()
            .ok_or("Select a mesh, path or polygon")?;
        let weights = points
            .iter()
            .copied()
            .map(influence)
            .collect::<Result<Vec<_>>>()?;
        *shape.point_weights_mut().ok_or("Missing controls")? = weights;
    }
    Ok(())
}

mod topology;
mod trace;
mod triangulate;
mod weights;
mod weld;
pub use triangulate::triangulate;
pub use weights::{Brush, Stroke, WeightOp, paint, paint_points, set_point_weight};

/// Commands serialized through the existing revision-checked edit protocol.
/// Selection uses stable vertex IDs. Only the interactive inspector numbers
/// vertices from one for convenience.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    Trace {
        threshold: u8,
        padding: u8,
        tolerance: f64,
        limit: u16,
    },
    Rebuild {
        hull: Vec<VertexId>,
        #[serde(default)]
        constraints: Vec<[VertexId; 2]>,
    },
    Split {
        edge: [VertexId; 2],
        fraction: f64,
        vertex: VertexId,
    },
    Insert {
        face: [VertexId; 3],
        vertex: VertexId,
    },
    Flip {
        edge: [VertexId; 2],
    },
    Weld {
        distance: f64,
    },
    Delete {
        vertex: VertexId,
        #[serde(default)]
        discard_data: bool,
    },
    Link {
        id: AttachmentId,
        asset: AssetId,
        name: String,
        share_deform: bool,
        #[serde(default)]
        activate: bool,
    },
    Detach,
    Pivot {
        position: Point,
    },
    Weights {
        #[serde(default)]
        vertices: BTreeSet<VertexId>,
        #[serde(default)]
        locked: BTreeSet<BoneId>,
        operation: WeightOp,
    },
}

fn attachment(r: &Rig, id: AttachmentId) -> Result<&Attachment> {
    r.attachments
        .iter()
        .find(|a| a.id == id)
        .ok_or_else(|| format!("Unknown attachment {id}"))
}
pub(super) fn cost(
    project: &Project,
    rig: RigId,
    id: AttachmentId,
    operation: &Edit,
) -> Result<usize> {
    let r = project.rig(rig)?;
    let surface = attachment(r, id)?;
    let source = if let Shape::Linked { source, .. } = surface.shape {
        source
    } else {
        id
    };
    let n = match &attachment(r, source)?.shape {
        Shape::Mesh { vertices, .. } => vertices.len(),
        Shape::Region { .. } => 0,
        _ => return Err("Choose a region, mesh or linked mesh".into()),
    };
    let mut cost = n.max(512);
    match operation {
        Edit::Trace { limit, .. } => cost += 65536 + *limit as usize,
        Edit::Rebuild { hull, constraints } => cost += hull.len() + constraints.len() + 65536,
        Edit::Weld { .. }
        | Edit::Weights {
            operation: WeightOp::Mirror { .. } | WeightOp::Transfer { .. } | WeightOp::Weld { .. },
            ..
        } => cost += 65536,
        Edit::Detach => {
            for t in r.clips.iter().flat_map(|c| &c.tracks) {
                if t.target == (Target::Deform { attachment: source }) {
                    cost = cost.saturating_add(t.keys.len().saturating_mul(n))
                }
            }
        }
        _ => (),
    }
    Ok(cost)
}

/// Produces a proposal suitable for a worker thread. Publish it with
/// PutAttachment only if the revision used to generate it is still current.
pub fn trace_region(
    project: &Project,
    rig: RigId,
    id: AttachmentId,
    threshold: u8,
    padding: u8,
    tolerance: f64,
    limit: u16,
) -> Result<Attachment> {
    let mut a = attachment(project.rig(rig)?, id)?.clone();
    let Shape::Region {
        asset,
        width,
        height,
    } = a.shape
    else {
        return Err("Trace requires an image region".into());
    };
    let art = project
        .assets
        .iter()
        .find(|a| a.id == asset)
        .ok_or("Missing source image")?;
    a.shape = trace::trace(art, [width, height], threshold, padding, tolerance, limit)?;
    Ok(a)
}

fn detach(r: &mut Rig, id: AttachmentId) -> Result<()> {
    let Shape::Linked {
        source,
        share_deform,
        asset,
    } = attachment(r, id)?.shape
    else {
        return Err("Detach requires a linked mesh".into());
    };
    let Shape::Mesh {
        mut vertices,
        indices,
        ..
    } = attachment(r, source)?.shape.clone()
    else {
        return Err("Missing mesh owner".into());
    };
    for v in &mut vertices {
        v.id = VertexId::new()
    }
    if share_deform {
        for c in &mut r.clips {
            if let Some(track) = c
                .tracks
                .iter()
                .find(|t| t.target == Target::Deform { attachment: source })
            {
                let mut copy = track.clone();
                copy.id = TrackId::new();
                copy.target = Target::Deform { attachment: id };
                for key in &mut copy.keys {
                    key.id = KeyId::new();
                }
                c.tracks.push(copy);
            }
        }
    }
    r.attachments
        .iter_mut()
        .find(|a| a.id == id)
        .ok_or("Missing linked mesh")?
        .shape = Shape::Mesh {
        asset,
        vertices,
        indices,
    };
    Ok(())
}
pub(super) fn execute(
    project: &mut Project,
    rig: RigId,
    id: AttachmentId,
    operation: Edit,
) -> Result<()> {
    use topology::Remap;
    // Earlier commands in a batch can supply arbitrary indices and IDs.
    // Validate the input to geometric algorithms before indexing the surface.
    project.rig(rig)?.validate(&project.assets)?;
    if let Edit::Trace {
        threshold,
        padding,
        tolerance,
        limit,
    } = operation
    {
        let next = trace_region(project, rig, id, threshold, padding, tolerance, limit)?;
        let r = edit(project, rig)?;
        *r.attachments
            .iter_mut()
            .find(|a| a.id == id)
            .ok_or("Missing attachment")? = next;
        return Ok(());
    }
    let r = edit(project, rig)?;
    match operation {
        Edit::Weights {
            vertices,
            locked,
            operation,
        } => return weights::edit(r, id, &vertices, &locked, operation),
        Edit::Link {
            id: new_id,
            asset,
            name,
            share_deform,
            activate,
        } => {
            let src = attachment(r, id)?;
            if !matches!(src.shape, Shape::Mesh { .. }) {
                return Err("Link requires an independent mesh".into());
            }
            let slot = src.slot;
            r.attachments.push(Attachment {
                id: new_id,
                slot,
                name,
                transform: src.transform,
                shape: Shape::Linked {
                    asset,
                    source: id,
                    share_deform,
                },
            });
            if activate {
                r.slots
                    .iter_mut()
                    .find(|s| s.id == slot)
                    .ok_or("Missing slot")?
                    .attachment = Some(new_id);
            }
            return Ok(());
        }
        Edit::Detach => return detach(r, id),
        Edit::Pivot { position } => {
            for a in &mut r.attachments {
                let primary = a.id == id;
                if primary || matches!(a.shape,Shape::Linked{source,..} if source==id) {
                    let [x, y] = a.transform.matrix().point(position);
                    a.transform.x = x;
                    a.transform.y = y;
                }
                if primary {
                    let Shape::Mesh { vertices, .. } = &mut a.shape else {
                        return Err("Choose the mesh owner to adjust the pivot".into());
                    };
                    for v in vertices {
                        v.position[0] -= position[0];
                        v.position[1] -= position[1];
                    }
                }
            }
            return Ok(());
        }
        _ => (),
    }
    let slot = attachment(r, id)?.slot;
    let owner = r
        .slots
        .iter()
        .find(|s| s.id == slot)
        .ok_or("Unknown slot")?
        .bone;
    if let Edit::Delete {
        vertex,
        discard_data: false,
    } = operation
    {
        let Shape::Mesh { vertices, .. } = &attachment(r, id)?.shape else {
            return Err("Choose an independent mesh".into());
        };
        let weighted = !vertices[topology::index(vertices, vertex)? as usize]
            .weights
            .is_empty();
        let mut users = BTreeSet::from([id]);
        for a in &r.attachments {
            if matches!(a.shape,Shape::Linked{source,..} if source==id) {
                users.insert(a.id);
            }
        }
        let keys: usize = r
            .clips
            .iter()
            .flat_map(|c| &c.tracks)
            .filter(
                |t| matches!(t.target,Target::Deform{attachment} if users.contains(&attachment)),
            )
            .map(|t| t.keys.len())
            .sum();
        if weighted || keys > 0 || users.len() > 1 {
            return Err(format!(
                "Deletion affects {} links, {keys} deformation keys and {} weighted vertices. Confirm discard_data or cancel.",
                users.len() - 1,
                usize::from(weighted)
            ));
        }
    }
    let a = r
        .attachments
        .iter_mut()
        .find(|a| a.id == id)
        .ok_or("Missing mesh")?;
    let Shape::Mesh {
        vertices, indices, ..
    } = &mut a.shape
    else {
        return Err("Choose an independent mesh".into());
    };
    let remap = match operation {
        Edit::Split {
            edge,
            fraction,
            vertex,
        } => topology::split(vertices, indices, owner, edge, fraction, vertex)?,
        Edit::Insert { face, vertex } => topology::insert(vertices, indices, owner, face, vertex)?,
        Edit::Weld { distance } => weld::merge(vertices, indices, distance)?,
        Edit::Delete { vertex, .. } => topology::delete(vertices, indices, vertex)?,
        Edit::Flip { edge } => {
            topology::flip(vertices, indices, edge)?;
            Remap::Keep
        }
        Edit::Rebuild { hull, constraints } => {
            topology::rebuild(vertices, indices, hull, constraints)?;
            Remap::Keep
        }
        _ => return Err("Expected a topology command".into()),
    };
    remap.migrate(r, id)
}
