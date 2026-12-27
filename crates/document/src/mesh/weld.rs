//! Join a seam in one mesh without blending distinct UVs, weights or keys.
//! Each duplicate maps directly to a surviving original vertex. Never chain
//! nearby matches into a move larger than the requested distance.
use super::*;
use topology::Remap;
use triangulate::turn;

fn compact<T>(items: &mut Vec<T>, sources: &[usize]) {
    let mut keep = sources.iter().enumerate().map(|(i, &source)| i == source);
    items.retain(|_| keep.next() == Some(true));
}

fn sources(vertices: &[Vertex], distance: f64) -> Result<Vec<usize>> {
    if !distance.is_finite() || distance < 0. {
        return Err("Enter a finite, nonnegative weld distance".into());
    }
    // Keep only representatives in the spatial index. Bound checks even
    // for adversarial clusters of almost coincident subpixel coordinates.
    let mut cells = BTreeMap::<[i64; 2], Vec<usize>>::new();
    let mut checks = 4_000_000usize;
    let mut sources = Vec::with_capacity(vertices.len());
    let size = distance.max(1e-8);
    for (i, v) in vertices.iter().enumerate() {
        let [x, y] = v.position.map(|n| (n / size).floor() as i64);
        let mut found = None;
        for a in x.saturating_sub(1)..=x.saturating_add(1) {
            for b in y.saturating_sub(1)..=y.saturating_add(1) {
                for &j in cells.get(&[a, b]).into_iter().flatten() {
                    checks = checks
                        .checked_sub(1)
                        .ok_or("Weld comparison budget exceeded")?;
                    let other = &vertices[j];
                    if (v.position[0] - other.position[0]).hypot(v.position[1] - other.position[1])
                        > distance
                    {
                        continue;
                    }
                    if other.uv != v.uv || other.weights != v.weights {
                        return Err(format!(
                            "Vertices {} and {} have distinct UVs or weights. Reduce the weld distance or align them first",
                            j + 1,
                            i + 1
                        ));
                    }
                    if found.replace(j).is_some() {
                        return Err("Ambiguous weld. Reduce the distance".into());
                    }
                }
            }
        }
        if found.is_none() {
            cells.entry([x, y]).or_default().push(i);
        }
        sources.push(found.unwrap_or(i));
    }
    Ok(sources)
}

/// The triangles around a joined vertex must form a single open fan or a
/// single cycle. A branching edge or two disjoint islands touching at a
/// point would leave a nonmanifold join.
#[derive(Default)]
struct Fan {
    next: BTreeMap<usize, usize>,
    ends: BTreeSet<usize>,
    winding: Option<bool>,
}
impl Fan {
    fn add(&mut self, a: usize, b: usize, positive: bool) -> Result<()> {
        if self.next.insert(a, b).is_some()
            || !self.ends.insert(b)
            || self
                .winding
                .replace(positive)
                .is_some_and(|v| v != positive)
        {
            return Err("Weld would create a nonmanifold or inconsistently wound edge".into());
        }
        Ok(())
    }
    fn check(mut self) -> Result<()> {
        let Some(&first) = self.next.keys().next() else {
            return Ok(());
        };
        let mut at = self
            .next
            .keys()
            .copied()
            .find(|v| !self.ends.contains(v))
            .unwrap_or(first);
        while let Some(next) = self.next.remove(&at) {
            at = next;
        }
        if !self.next.is_empty() {
            return Err("Weld would join disconnected triangle fans at a single vertex".into());
        }
        Ok(())
    }
}

pub(super) struct Migration {
    pub(super) sources: Vec<usize>,
    positions: Vec<Point>,
    moved_faces: Vec<[u32; 3]>,
}

impl Migration {
    pub(super) fn migrate(&self, key: KeyId, points: &mut Vec<Point>) -> Result<()> {
        if points.len() != self.sources.len() {
            return Err("Invalid deformation length".into());
        }
        for (i, &source) in self.sources.iter().enumerate() {
            if points[i] != points[source] {
                return Err(format!(
                    "Weld would discard distinct offsets at key {key} on vertices {} and {}",
                    source + 1,
                    i + 1
                ));
            }
        }
        // Positive tolerances can invert a triangle at a key even when
        // winding is unchanged in the bind pose. Check local offsets before
        // skinning. Exact duplicate joins need no per-face comparisons.
        for face in &self.moved_faces {
            let old = face.map(|i| i as usize);
            let area = |tri: [usize; 3]| {
                let [a, b, c] = tri.map(|i| {
                    let [x, y] = self.positions[i];
                    [x + points[i][0], y + points[i][1]]
                });
                turn(a, b, c)
            };
            let after = area(old.map(|i| self.sources[i]));
            if after.abs() <= 1e-10 || area(old).signum() != after.signum() {
                return Err(format!(
                    "Weld would collapse or invert a triangle at deformation key {key}"
                ));
            }
        }
        compact(points, &self.sources);
        Ok(())
    }
}

pub(super) fn merge(
    vertices: &mut Vec<Vertex>,
    indices: &mut [u32],
    distance: f64,
) -> Result<Remap> {
    let sources = sources(vertices, distance)?;
    let mut fans = BTreeMap::<usize, Fan>::new();
    let mut remapped = Vec::with_capacity(vertices.len());
    let mut next = 0u32;
    for (i, &source) in sources.iter().enumerate() {
        if i == source {
            remapped.push(next);
            next += 1;
        } else {
            fans.entry(source).or_default();
            remapped.push(remapped[source]);
        }
    }
    if fans.is_empty() {
        return Err("No duplicate vertices within the weld distance".into());
    }
    let mut moved_faces = Vec::new();
    for tri in indices.as_chunks_mut::<3>().0 {
        let old = tri.map(|i| i as usize);
        let joined = old.map(|i| sources[i]);
        if (0..3).any(|i| vertices[old[i]].position != vertices[joined[i]].position) {
            moved_faces.push(*tri);
        }
        let area = |face: [usize; 3]| {
            let [a, b, c] = face.map(|i| vertices[i].position);
            turn(a, b, c)
        };
        let after = area(joined);
        if after.abs() <= 1e-10 || area(old).signum() != after.signum() {
            return Err("Weld would collapse or invert a triangle".into());
        }
        for k in 0..3 {
            if let Some(fan) = fans.get_mut(&joined[k]) {
                fan.add(joined[(k + 1) % 3], joined[(k + 2) % 3], after > 0.)?;
            }
        }
        *tri = old.map(|i| remapped[i]);
    }
    for fan in fans.into_values() {
        fan.check()?;
    }
    let positions = if moved_faces.is_empty() {
        Vec::new()
    } else {
        vertices.iter().map(|v| v.position).collect()
    };
    compact(vertices, &sources);
    Ok(Remap::Weld(Migration {
        sources,
        positions,
        moved_faces,
    }))
}
