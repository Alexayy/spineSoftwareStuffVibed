//! Weight operations share the same lock, fallback and normalization rules in
//! the painter, native inspector and serialized command interface.
use super::*;
type Map = BTreeMap<BoneId, f64>;
type Locks = BTreeSet<BoneId>;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Brush {
    #[default]
    Add,
    Subtract,
    Replace,
    Smooth,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WeightOp {
    Set {
        bone: BoneId,
        value: f64,
    },
    Prune {
        epsilon: f64,
        max: usize,
    },
    Smooth {
        strength: f64,
    },
    Swap {
        first: BoneId,
        second: BoneId,
    },
    Copy {
        vertex: VertexId,
    },
    Transfer {
        source: AttachmentId,
        distance: f64,
    },
    Weld {
        source: AttachmentId,
        distance: f64,
    },
    Mirror {
        first: BoneId,
        second: BoneId,
        distance: f64,
    },
    Normalize,
    Reset,
}

trait Weighted {
    fn weights(&self) -> &Map;
    fn set_weights(&mut self, weights: Map);
}
impl Weighted for Vertex {
    fn weights(&self) -> &Map {
        &self.weights
    }
    fn set_weights(&mut self, weights: Map) {
        self.weights = weights
    }
}
impl Weighted for Map {
    fn weights(&self) -> &Map {
        self
    }
    fn set_weights(&mut self, weights: Map) {
        *self = weights
    }
}
fn effective(v: &impl Weighted, owner: BoneId) -> Map {
    if v.weights().is_empty() {
        Map::from([(owner, 1.)])
    } else {
        v.weights().clone()
    }
}
fn unit(value: f64) -> Result<()> {
    if !(0.0..=1.).contains(&value) {
        return Err("Expected a finite weight between 0 and 1".into());
    }
    Ok(())
}
fn assign(original: &Map, mut proposal: Map, locks: &Locks, owner: BoneId) -> Result<Map> {
    proposal.retain(|id, val| !locks.contains(id) && *val > 0.);
    let fixed: Map = original
        .iter()
        .filter(|(id, _)| locks.contains(id))
        .map(|(id, w)| (*id, *w))
        .collect();
    let residual = 1. - fixed.values().sum::<f64>();
    if residual <= 1e-12 {
        return Ok(fixed);
    }
    if proposal.is_empty() {
        if locks.contains(&owner) {
            return Err("Unlock a fallback influence before removing the last weight".into());
        }
        proposal.insert(owner, residual);
    } else {
        normalize(&mut proposal)?;
        for x in proposal.values_mut() {
            *x *= residual
        }
    }
    proposal.extend(fixed);
    Ok(proposal)
}
fn exact(original: &Map, locks: &Locks, owner: BoneId, bone: BoneId, value: f64) -> Result<Map> {
    if locks.contains(&bone) {
        return Err("Influence is locked".into());
    }
    unit(value)?;
    let mut given = original.clone();
    let total_locked = given
        .iter()
        .filter(|(id, _)| locks.contains(id))
        .map(|(_, w)| w)
        .sum::<f64>();
    if value + total_locked > 1. + 1e-12 {
        return Err("Requested weight exceeds the unlocked fraction".into());
    }
    if value == 0. {
        given.remove(&bone);
    } else {
        given.insert(bone, value);
    }
    let mut pinned = locks.clone();
    pinned.insert(bone);
    let mut remaining = original.clone();
    remaining.remove(&bone);
    assign(&given, remaining, &pinned, owner)
}

fn neighbors(vertices: &[Vertex], indices: &[u32]) -> Result<Vec<BTreeSet<usize>>> {
    let mut out = vec![BTreeSet::new(); vertices.len()];
    for tri in indices.as_chunks::<3>().0 {
        for &a in tri {
            if a as usize >= out.len() {
                return Err("Mesh neighbor index is invalid".into());
            }
            out[a as usize].extend(tri.iter().filter(|&&b| b != a).map(|&b| b as usize));
        }
    }
    Ok(out)
}
fn smooth(
    vertices: &[impl Weighted],
    owner: BoneId,
    locks: &Locks,
    old: &Map,
    adjacent: &BTreeSet<usize>,
    amount: f64,
) -> Result<Map> {
    unit(amount)?;
    if adjacent.is_empty() || amount == 0. {
        return Ok(old.clone());
    }
    let mut result = old.clone();
    for x in result.values_mut() {
        *x *= 1. - amount
    }
    for &other in adjacent {
        for (bone, weight) in effective(&vertices[other], owner) {
            *result.entry(bone).or_default() += amount * weight / adjacent.len() as f64;
        }
    }
    assign(old, result, locks, owner)
}
pub struct Stroke<'a> {
    pub bone: BoneId,
    pub owner: BoneId,
    pub mode: Brush,
    pub locks: &'a Locks,
    pub strength: f64,
    pub value: f64,
    pub coverage: &'a [f64],
}
/// The supplied coverage is accumulated across an entire gesture. Never
/// smooth or redistribute repeatedly from the last preview sample.
pub fn paint(vertices: &mut [Vertex], indices: &[u32], stroke: Stroke<'_>) -> Result<()> {
    let adjacent = (stroke.mode == Brush::Smooth)
        .then(|| neighbors(vertices, indices))
        .transpose()?;
    paint_columns(vertices, adjacent, stroke)
}

/// Polygons form a closed ring. Cubic paths include their handles and do not
/// smooth across the two ends of an open path.
pub fn paint_points(shape: &mut Shape, stroke: Stroke<'_>) -> Result<()> {
    let (points, weights) = shape.control_points().ok_or("Expected a path or polygon")?;
    let n = points.len();
    if n < 3 || (!weights.is_empty() && weights.len() != n) {
        return Err("Invalid control point count".into());
    }
    let closed = !matches!(shape, Shape::Path { closed: false, .. });
    let adjacent = (stroke.mode == Brush::Smooth).then(|| {
        (0..n)
            .map(|i| {
                let mut set = BTreeSet::new();
                if i > 0 || closed {
                    set.insert((i + n - 1) % n);
                }
                if i + 1 < n || closed {
                    set.insert((i + 1) % n);
                }
                set
            })
            .collect()
    });
    let mut columns = weights.to_vec();
    columns.resize_with(n, Map::new);
    paint_columns(&mut columns, adjacent, stroke)?;
    if columns.iter().all(Map::is_empty) {
        columns.clear();
    }
    *shape.point_weights_mut().ok_or("Missing points")? = columns;
    Ok(())
}

pub fn set_point_weight(
    shape: &mut Shape,
    i: usize,
    owner: BoneId,
    bone: BoneId,
    value: f64,
    locks: &Locks,
) -> Result<()> {
    let (points, weights) = shape.control_points().ok_or("Expected a path or polygon")?;
    let n = points.len();
    if i >= n || (!weights.is_empty() && weights.len() != n) {
        return Err("Invalid control point".into());
    }
    let old = weights
        .get(i)
        .map(|map| effective(map, owner))
        .unwrap_or_else(|| Map::from([(owner, 1.)]));
    let map = exact(&old, locks, owner, bone, value)?;
    let weights = shape.point_weights_mut().ok_or("Missing points")?;
    weights.resize_with(n, Map::new);
    weights[i] = map;
    Ok(())
}

fn paint_columns(
    vertices: &mut [impl Weighted],
    adjacent: Option<Vec<BTreeSet<usize>>>,
    stroke: Stroke<'_>,
) -> Result<()> {
    let Stroke {
        bone,
        owner,
        mode,
        locks,
        strength,
        value,
        coverage,
    } = stroke;
    unit(strength)?;
    unit(value)?;
    if mode != Brush::Smooth && locks.contains(&bone) {
        return Err("Cannot paint a locked influence".into());
    }
    if coverage.len() != vertices.len() {
        return Err("Brush coverage does not match the selected mesh".into());
    }
    let mut proposal = Vec::new();
    for (i, (v, &cover)) in vertices.iter().zip(coverage).enumerate() {
        unit(cover)?;
        let k = strength * cover;
        if k == 0. {
            continue;
        }
        let old = effective(v, owner);
        let weight = *old.get(&bone).unwrap_or(&0.);
        let available = 1.
            - old
                .iter()
                .filter(|(id, _)| locks.contains(id))
                .map(|(_, w)| w)
                .sum::<f64>();
        let next = if let Some(neighbors) = &adjacent {
            smooth(vertices, owner, locks, &old, &neighbors[i], k)?
        } else {
            let target = match mode {
                Brush::Add => available,
                Brush::Subtract => 0.,
                Brush::Replace => value.min(available),
                Brush::Smooth => unreachable!(),
            };
            let value = (weight + (target - weight) * k).clamp(0., 1.);
            if (weight - value).abs() < 1e-12 {
                continue;
            }
            // A rigid vertex cannot fall below 100% on its only owner.
            if bone == owner && old.keys().all(|b| *b == bone || locks.contains(b)) {
                continue;
            }
            exact(&old, locks, owner, bone, value)?
        };
        if old != next {
            proposal.push((i, next))
        }
    }
    for (i, weights) in proposal {
        vertices[i].set_weights(weights);
    }
    Ok(())
}
fn swap(map: &mut Map, a: BoneId, b: BoneId) {
    let x = map.remove(&a);
    let y = map.remove(&b);
    if let Some(x) = x {
        map.insert(b, x);
    }
    if let Some(y) = y {
        map.insert(a, y);
    }
}
fn prune(old: &Map, locks: &Locks, owner: BoneId, epsilon: f64, max: usize) -> Result<Map> {
    unit(epsilon)?;
    let reserved = old.keys().filter(|id| locks.contains(id)).count();
    if max == 0 || reserved > max {
        return Err("Influence limit must accommodate every locked influence".into());
    }
    let mut ranked = old
        .iter()
        .filter(|(b, _)| !locks.contains(b))
        .collect::<Vec<_>>();
    ranked.sort_by(|a, b| b.1.total_cmp(a.1).then_with(|| a.0.cmp(b.0)));
    let keep: Map = ranked
        .iter()
        .enumerate()
        .take(max - reserved)
        .filter(|(i, (_, w))| *i == 0 || **w >= epsilon)
        .map(|(_, &(&bone, &weight))| (bone, weight))
        .collect();
    if keep.is_empty() && !ranked.is_empty() {
        return Err("No room for the remaining unlocked weight".into());
    }
    assign(old, keep, locks, owner)
}
fn owner(rig: &Rig, a: &Attachment) -> Result<BoneId> {
    rig.slots
        .iter()
        .find(|s| s.id == a.slot)
        .map(|s| s.bone)
        .ok_or("Missing attachment owner".into())
}
fn matrix(setup: &BTreeMap<BoneId, Affine>, a: &Attachment, owner: BoneId) -> Result<Affine> {
    Ok(*setup.get(&owner).ok_or("Missing owner transform")? * a.transform.matrix())
}
fn ensure_distance(distance: f64) -> Result<()> {
    if (0.0..=1e9).contains(&distance) {
        Ok(())
    } else {
        Err("Set a finite nonnegative distance".into())
    }
}

fn surface(r: &Rig, id: AttachmentId) -> Result<(&Attachment, &[Vertex], &[u32])> {
    let a = r
        .attachments
        .iter()
        .find(|a| a.id == id)
        .ok_or("Unknown surface")?;
    let Shape::Mesh {
        vertices, indices, ..
    } = &a.shape
    else {
        return Err("Choose an independent mesh".into());
    };
    Ok((a, vertices, indices))
}
fn nearest(pool: &[(Point, &Vertex)], p: Point, threshold: f64) -> Option<usize> {
    let mut closest = None;
    let mut best = threshold * threshold;
    for (i, (q, _)) in pool.iter().enumerate() {
        let d = (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2);
        if d < best || (d == best && closest.is_none()) {
            closest = Some(i);
            best = d
        }
    }
    closest
}
pub(super) fn edit(
    r: &mut Rig,
    id: AttachmentId,
    selection: &BTreeSet<VertexId>,
    locks: &Locks,
    op: WeightOp,
) -> Result<()> {
    let (a, src, indices) = surface(r, id)?;
    let own = owner(r, a)?;
    for &id in locks {
        r.bone(id)?;
    }
    let chosen = src
        .iter()
        .enumerate()
        .filter_map(|(i, v)| (selection.is_empty() || selection.contains(&v.id)).then_some(i))
        .collect::<Vec<_>>();
    if chosen.is_empty() || (!selection.is_empty() && selection.len() != chosen.len()) {
        return Err("Missing or stale vertices".into());
    }
    let adjacent = matches!(op, WeightOp::Smooth { .. })
        .then(|| neighbors(src, indices))
        .transpose()?;
    let mut mirror = false;
    let mut matrix_target = Affine::default();
    let mut src_owner = own;
    let mut pool = vec![];
    let mut copy = None;
    match op {
        WeightOp::Set { bone, .. } => {
            r.bone(bone)?;
        }
        WeightOp::Swap { first, second } | WeightOp::Mirror { first, second, .. } => {
            r.bone(first)?;
            r.bone(second)?;
            if first == second || locks.contains(&first) || locks.contains(&second) {
                return Err("Select two different unlocked bones".into());
            }
            if let WeightOp::Mirror { distance, .. } = op {
                ensure_distance(distance)?;
                mirror = true;
                pool = src.iter().map(|v| (v.position, v)).collect();
            }
        }
        WeightOp::Transfer { source, distance } | WeightOp::Weld { source, distance } => {
            ensure_distance(distance)?;
            if source == id {
                return Err("Choose another mesh".into());
            }
            let (other, vs, _) = surface(r, source)?;
            src_owner = owner(r, other)?;
            let world = r.setup_world()?;
            let m = matrix(&world, other, src_owner)?;
            matrix_target = matrix(&world, a, own)?;
            pool = vs.iter().map(|v| (m.point(v.position), v)).collect();
        }
        WeightOp::Copy { vertex } => {
            let v = src
                .iter()
                .find(|v| v.id == vertex)
                .ok_or("Missing source vertex")?;
            copy = Some(effective(v, own));
        }
        _ => (),
    }
    if chosen.len().saturating_mul(pool.len()) > 8_000_000 {
        return Err("Select fewer vertices for spatial transfer".into());
    }
    let mut proposal = vec![];
    let mut welds = BTreeMap::new();
    for i in chosen {
        let v = &src[i];
        let old = effective(v, own);
        let map = match op {
            WeightOp::Set { bone, value } => exact(&old, locks, own, bone, value)?,
            WeightOp::Prune { epsilon, max } => prune(&old, locks, own, epsilon, max)?,
            WeightOp::Smooth { strength } => smooth(
                src,
                own,
                locks,
                &old,
                &adjacent.as_ref().unwrap()[i],
                strength,
            )?,
            WeightOp::Swap { first, second } => {
                let mut out = old.clone();
                swap(&mut out, first, second);
                out
            }
            WeightOp::Copy { .. } => assign(&old, copy.clone().unwrap(), locks, own)?,
            WeightOp::Transfer { distance, .. }
            | WeightOp::Weld { distance, .. }
            | WeightOp::Mirror { distance, .. } => {
                let mut p = matrix_target.point(v.position);
                if mirror {
                    p[0] = -p[0];
                }
                let Some(j) = nearest(&pool, p, distance) else {
                    // A seam is a subset of two surfaces. When no selection
                    // is specified, weld only the close pairs in the overlap.
                    if selection.is_empty() && matches!(op, WeightOp::Weld { .. }) {
                        continue;
                    }
                    return Err(format!(
                        "No match for vertex {} within distance {distance}",
                        i + 1
                    ));
                };
                let mut incoming = effective(pool[j].1, src_owner);
                if let WeightOp::Mirror { first, second, .. } = op {
                    swap(&mut incoming, first, second);
                }
                if matches!(op, WeightOp::Weld { .. }) {
                    if locks.iter().any(|id| old.get(id) != incoming.get(id)) {
                        return Err("Seam has conflicting locked weights".into());
                    }
                    let mut mean = incoming.clone();
                    for (&b, w) in &old {
                        *mean.entry(b).or_default() += w;
                    }
                    for w in mean.values_mut() {
                        *w *= 0.5;
                    }
                    incoming = assign(&old, mean, locks, own)?;
                    if welds.insert(j, incoming.clone()).is_some() {
                        return Err("Ambiguous weld. Select one vertex per seam pair".into());
                    }
                }
                assign(&old, incoming, locks, own)?
            }
            WeightOp::Normalize => assign(&old, old.clone(), locks, own)?,
            WeightOp::Reset => assign(&old, Map::new(), locks, own)?,
        };
        proposal.push((i, map));
    }
    if proposal.is_empty() {
        return Err("No coincident vertices within the requested weld distance".into());
    }
    let dest = vertices(r, id)?;
    for (i, map) in proposal {
        dest[i].weights = map
    }
    if let WeightOp::Weld { source, .. } = op {
        let source = vertices(r, source)?;
        for (i, map) in welds {
            source[i].weights = map
        }
    }
    Ok(())
}
