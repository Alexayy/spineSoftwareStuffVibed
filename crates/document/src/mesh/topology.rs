//! Local topology edits preserve unaffected indices and stable vertex IDs.
//! Every independent deformation channel for the owner and its instances is
//! projected through the same interpolation as bind positions and UVs.
use super::*;
use triangulate::turn;

pub(super) fn index(vertices: &[Vertex], id: VertexId) -> Result<u32> {
    vertices
        .iter()
        .position(|v| v.id == id)
        .map(|i| i as u32)
        .ok_or_else(|| format!("Unknown mesh vertex {id}"))
}
fn contains(tri: [u32; 3], a: u32, b: u32) -> Option<[u32; 3]> {
    for i in 0..3 {
        if (tri[i] == a && tri[(i + 1) % 3] == b) || (tri[i] == b && tri[(i + 1) % 3] == a) {
            return Some([tri[i], tri[(i + 1) % 3], tri[(i + 2) % 3]]);
        }
    }
    None
}

pub(super) enum Remap {
    Keep,
    Add(Vec<(usize, f64)>),
    Remove(usize),
    Weld(weld::Migration),
}
impl Remap {
    pub(super) fn migrate(self, r: &mut Rig, id: AttachmentId) -> Result<()> {
        if matches!(self, Self::Keep) {
            return Ok(());
        }
        let mut users = BTreeSet::from([id]);
        for a in &r.attachments {
            if matches!(a.shape,Shape::Linked{source,share_deform:false,..} if source==id) {
                users.insert(a.id);
            }
        }
        for track in r.clips.iter_mut().flat_map(|c| &mut c.tracks) {
            if !matches!(track.target,Target::Deform{attachment} if users.contains(&attachment)) {
                continue;
            }
            for key in &mut track.keys {
                // Sparse curve overrides follow the vertex, including on
                // independent linked meshes. A weld may not merge distinct motion.
                if !key.components.is_empty() || !key.automatic.is_empty() {
                    let remap = match &self {
                        Self::Remove(index) => Some(vec![*index]),
                        Self::Weld(plan) => {
                            let mut removed = vec![];
                            for (index, &source) in plan.sources.iter().enumerate() {
                                if index == source {
                                    continue;
                                }
                                for axis in 0..2 {
                                    let (a, b) = (2 * index + axis, 2 * source + axis);
                                    if key.curve_for(a) != key.curve_for(b)
                                        || key.automatic.contains(&a) != key.automatic.contains(&b)
                                    {
                                        return Err(
                                            "Weld would discard distinct deformation curves".into(),
                                        );
                                    }
                                }
                                removed.push(index);
                            }
                            Some(removed)
                        }
                        Self::Add(factors) => {
                            let count = key.value.component_count();
                            for axis in 0..2 {
                                let mut contributors = factors
                                    .iter()
                                    .filter(|(_, w)| *w != 0.)
                                    .map(|(i, _)| 2 * i + axis);
                                if let Some(a) = contributors.next() {
                                    let curve = key.curve_for(a);
                                    if contributors.any(|b| key.curve_for(b) != curve) {
                                        return Err("Cannot split vertices with different deformation curves without changing motion".into());
                                    }
                                    if curve != key.curve {
                                        key.components.insert(count + axis, curve);
                                    }
                                }
                            }
                            None
                        }
                        Self::Keep => None,
                    };
                    if let Some(removed) = remap {
                        let new_index = |n: usize| {
                            removed
                                .binary_search(&(n / 2))
                                .err()
                                .map(|before| n - 2 * before)
                        };
                        key.automatic = key
                            .automatic
                            .iter()
                            .filter_map(|&index| new_index(index))
                            .collect();
                        key.components = key
                            .components
                            .iter()
                            .filter_map(|(&index, &c)| Some((new_index(index)?, c)))
                            .collect();
                    }
                }
                let Value::Deform(points) = &mut key.value else {
                    return Err("Expected a deformation key".into());
                };
                match &self {
                    Self::Keep => (),
                    Self::Add(factors) => {
                        let mut p = [0., 0.];
                        for &(i, w) in factors {
                            let q = points.get(i).ok_or("Invalid deformation length")?;
                            p[0] += w * q[0];
                            p[1] += w * q[1];
                        }
                        points.push(p);
                    }
                    Self::Weld(plan) => plan.migrate(key.id, points)?,
                    Self::Remove(index) => {
                        if *index >= points.len() {
                            return Err("Invalid deformation length".into());
                        }
                        points.remove(*index);
                    }
                }
            }
        }
        Ok(())
    }
}
fn add(
    vertices: &mut Vec<Vertex>,
    owner: BoneId,
    id: VertexId,
    blend: &[(u32, f64)],
) -> Result<Remap> {
    let mut vertex = Vertex {
        id,
        position: [0., 0.],
        uv: [0., 0.],
        weights: BTreeMap::new(),
    };
    let mut weighted = false;
    let mut factors = vec![];
    for &(i, w) in blend {
        let source = vertices.get(i as usize).ok_or("Invalid mesh index")?;
        for j in 0..2 {
            vertex.position[j] += w * source.position[j];
            vertex.uv[j] += w * source.uv[j];
        }
        if source.weights.is_empty() {
            *vertex.weights.entry(owner).or_default() += w;
        } else {
            weighted = true;
            for (&b, x) in &source.weights {
                *vertex.weights.entry(b).or_default() += w * x;
            }
        }
        factors.push((i as usize, w));
    }
    for x in &mut vertex.uv {
        *x = x.clamp(0., 1.)
    }
    if weighted {
        normalize(&mut vertex.weights)?
    } else {
        vertex.weights.clear()
    }
    vertices.push(vertex);
    Ok(Remap::Add(factors))
}

pub(super) fn split(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    owner: BoneId,
    edge: [VertexId; 2],
    fraction: f64,
    vertex: VertexId,
) -> Result<Remap> {
    if !(0. < fraction && fraction < 1.) {
        return Err("Split position must be strictly between 0 and 1".into());
    }
    let (a, b) = (index(vertices, edge[0])?, index(vertices, edge[1])?);
    if a == b {
        return Err("Select distinct edge endpoints".into());
    }
    let new = vertices.len() as u32;
    let mut faces = vec![];
    for face in indices.as_chunks_mut::<3>().0 {
        if let Some([i, j, k]) = contains(*face, a, b) {
            *face = [i, new, k];
            faces.extend([new, j, k]);
        }
    }
    if !matches!(faces.len(), 3 | 6) {
        return Err("Choose an existing manifold edge".into());
    }
    indices.extend(faces);
    add(
        vertices,
        owner,
        vertex,
        &[(a, 1. - fraction), (b, fraction)],
    )
}
pub(super) fn insert(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    owner: BoneId,
    face: [VertexId; 3],
    vertex: VertexId,
) -> Result<Remap> {
    let mut desired = [
        index(vertices, face[0])?,
        index(vertices, face[1])?,
        index(vertices, face[2])?,
    ];
    desired.sort_unstable();
    let new = vertices.len() as u32;
    for tri in indices.as_chunks_mut::<3>().0 {
        let mut old = *tri;
        old.sort_unstable();
        if old == desired {
            let [a, b, c] = *tri;
            *tri = [a, b, new];
            indices.extend([b, c, new, c, a, new]);
            return add(
                vertices,
                owner,
                vertex,
                &[(a, 1. / 3.), (b, 1. / 3.), (c, 1. / 3.)],
            );
        }
    }
    Err("Choose one triangle".into())
}

pub(super) fn flip(vertices: &[Vertex], indices: &mut [u32], edge: [VertexId; 2]) -> Result<()> {
    let (a, b) = (index(vertices, edge[0])?, index(vertices, edge[1])?);
    let map = indices.as_chunks_mut::<3>().0;
    let adjacent = map
        .iter()
        .enumerate()
        .filter_map(|(i, t)| contains(*t, a, b).map(|f| (i, f)))
        .collect::<Vec<_>>();
    let &[(i, [u, v, x]), (j, [p, q, y])] = adjacent.as_slice() else {
        return Err("Flip requires two triangles sharing an interior edge".into());
    };
    if p != v || q != u || x == y || map.iter().any(|t| contains(*t, x, y).is_some()) {
        return Err("Inconsistent mesh or duplicate diagonal".into());
    }
    let at = |i: u32| vertices[i as usize].position;
    let area = |i, j, k| turn(at(i), at(j), at(k));
    let sign = area(u, v, x).signum();
    if area(x, y, v) * sign <= 1e-10
        || area(y, x, u) * sign <= 1e-10
        || area(v, u, y) * sign <= 1e-10
    {
        return Err("This edge does not form a convex quadrilateral".into());
    }
    map[i] = [x, y, v];
    map[j] = [y, x, u];
    Ok(())
}

pub(super) fn delete(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    vertex: VertexId,
) -> Result<Remap> {
    let k = index(vertices, vertex)?;
    if vertices.len() <= 3 {
        return Err("A mesh needs at least three vertices".into());
    }
    let mut successors = BTreeMap::new();
    let mut ends = BTreeSet::new();
    let mut keep = Vec::new();
    for tri in indices.as_chunks::<3>().0 {
        if let Some(i) = tri.iter().position(|&j| j == k) {
            let (a, b) = (tri[(i + 1) % 3], tri[(i + 2) % 3]);
            if successors.insert(a, b).is_some() || !ends.insert(b) {
                return Err("Nonmanifold vertex fan".into());
            }
        } else {
            keep.extend(tri);
        }
    }
    if successors.is_empty() {
        return Err("Vertex is not part of a triangle".into());
    }
    let first = successors
        .keys()
        .find(|a| !ends.contains(*a))
        .copied()
        .unwrap_or_else(|| *successors.keys().next().unwrap());
    let mut ring = vec![first];
    let mut current = first;
    while let Some(next) = successors.remove(&current) {
        current = next;
        if current == first {
            break;
        }
        ring.push(current);
    }
    if !successors.is_empty() {
        return Err("Disconnected vertex fan".into());
    }
    let points = ring
        .iter()
        .map(|i| vertices[*i as usize].position)
        .collect::<Vec<_>>();
    if current != first {
        // Removing a collinear split point leaves the boundary intact. A
        // corner would change that boundary and may overlap another face.
        let p = vertices[k as usize].position;
        let a = points[0];
        let b = points[points.len() - 1];
        if turn(a, b, p).abs() > 1e-9
            || (p[0] - a[0]) * (p[0] - b[0]) + (p[1] - a[1]) * (p[1] - b[1]) > 0.
        {
            return Err(
                "Only interior vertices and straight boundary splits can be removed".into(),
            );
        }
    }
    let triangles = triangulate(&points, &[])?;
    keep.extend(triangles.into_iter().map(|i| ring[i as usize]));
    for i in &mut keep {
        if *i > k {
            *i -= 1;
        }
    }
    vertices.remove(k as usize);
    *indices = keep;
    Ok(Remap::Remove(k as usize))
}
pub(super) fn rebuild(
    vertices: &[Vertex],
    indices: &mut Vec<u32>,
    hull: Vec<VertexId>,
    constraints: Vec<[VertexId; 2]>,
) -> Result<()> {
    let n = hull.len();
    if !(3..=triangulate::MAX_HULL).contains(&n) || n != vertices.len() || constraints.len() > n - 3
    {
        return Err(
            "Supply an ordered hull containing each vertex exactly once and at most n−3 diagonals"
                .into(),
        );
    }
    let mut order = BTreeMap::new();
    let mut points = vec![];
    let mut flat = vec![];
    for id in hull {
        let i = index(vertices, id)?;
        if order.insert(id, points.len() as u32).is_some() {
            return Err("Repeated hull vertex".into());
        }
        points.push(vertices[i as usize].position);
        flat.push(i);
    }
    let mut edges = vec![];
    for [a, b] in constraints {
        edges.push([
            *order.get(&a).ok_or("Unknown vertex")?,
            *order.get(&b).ok_or("Unknown vertex")?,
        ]);
    }
    *indices = triangulate(&points, &edges)?
        .into_iter()
        .map(|j| flat[j as usize])
        .collect();
    Ok(())
}
