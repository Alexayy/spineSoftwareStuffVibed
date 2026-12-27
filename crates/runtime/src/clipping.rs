//! Bake sampled world masks into triangles without changing the original atlas.
//! Triangulate concave rings first so clipped pieces have disjoint interiors.
//! Carry texture coordinates along every intersection on the triangle edges.
use luma_core::*;

type Triangle = [Point; 3];
fn cross(a: Point, b: Point, p: Point) -> f64 {
    (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
}
fn spend(budget: &mut usize, cost: usize) -> Result<()> {
    *budget = budget
        .checked_sub(cost)
        .ok_or("Sampled mask work limit exceeded")?;
    Ok(())
}
fn ring(points: &[Point], budget: &mut usize) -> Result<Vec<Triangle>> {
    let n = points.len();
    if !(3..=2048).contains(&n) {
        return Err("Invalid clipping polygon length".into());
    }
    spend(budget, n * n)?;
    let mut area = 0.;
    for i in 0..n {
        let (a, b) = (points[i], points[(i + 1) % n]);
        if a == b {
            return Err("Collapsed clipping edge".into());
        }
        area += cross(points[0], a, b);
        for j in i + 2..n {
            if i == 0 && j + 1 == n {
                continue;
            }
            let (c, d) = (points[j], points[(j + 1) % n]);
            if (0..2).any(|k| a[k].max(b[k]) < c[k].min(d[k]) || c[k].max(d[k]) < a[k].min(b[k])) {
                continue;
            }
            if cross(a, b, c) * cross(a, b, d) <= 0. && cross(c, d, a) * cross(c, d, b) <= 0. {
                return Err("Self-intersection in sampled clipping polygon".into());
            }
        }
    }
    if !area.is_finite() || area.abs() < 1e-12 {
        return Err("Degenerate sampled clipping polygon".into());
    }
    let mut polygon = points.to_vec();
    if area < 0. {
        polygon.reverse();
    }
    let mut triangles = vec![];
    while polygon.len() > 2 {
        let n = polygon.len();
        let mut found = false;
        for i in 0..n {
            spend(budget, n)?;
            let ia = (i + n - 1) % n;
            let ic = (i + 1) % n;
            let (a, b, c) = (polygon[ia], polygon[i], polygon[ic]);
            let turn = cross(a, b, c);
            if turn < 0. {
                continue;
            }
            if turn > 0. {
                let occupied = polygon.iter().enumerate().any(|(j, &p)| {
                    j != ia
                        && j != i
                        && j != ic
                        && cross(a, b, p) >= 0.
                        && cross(b, c, p) >= 0.
                        && cross(c, a, p) >= 0.
                });
                if occupied {
                    continue;
                }
                triangles.push([a, b, c]);
            }
            polygon.remove(i);
            found = true;
            break;
        }
        if !found {
            return Err("Could not triangulate sampled clipping polygon".into());
        }
    }
    Ok(triangles)
}

#[derive(Clone, Copy)]
struct Vertex {
    p: Point,
    uv: Point,
}
impl Vertex {
    fn intersection(self, other: Self, t: f64) -> Self {
        let lerp = |a: Point, b: Point| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
        Self {
            p: lerp(self.p, other.p),
            uv: lerp(self.uv, other.uv),
        }
    }
}
fn intersect(input: &[Vertex], clip: Triangle, budget: &mut usize) -> Result<Vec<Vertex>> {
    let mut poly = input.to_vec();
    let mut next = Vec::with_capacity(poly.len() + 3);
    for i in 0..3 {
        if poly.len() < 3 {
            return Ok(vec![]);
        }
        spend(budget, poly.len())?;
        let (a, b) = (clip[i], clip[(i + 1) % 3]);
        let mut v = poly[poly.len() - 1];
        let mut d = cross(a, b, v.p);
        next.clear();
        for &w in &poly {
            let e = cross(a, b, w.p);
            // On-edge vertices are emitted by the inclusive endpoint rule.
            if (d > 0. && e < 0.) || (d < 0. && e > 0.) {
                next.push(v.intersection(w, d / (d - e)));
            }
            if e >= 0. {
                next.push(w);
            }
            v = w;
            d = e;
        }
        std::mem::swap(&mut poly, &mut next);
    }
    Ok(poly)
}

pub fn bake(draw: &mut Draw, budget: &mut usize) -> Result<()> {
    if draw.clips.is_empty() {
        return Ok(());
    }
    let masks = draw
        .clips
        .iter()
        .map(|p| ring(p, budget))
        .collect::<Result<Vec<_>>>()?;
    let mut vertices = vec![];
    let mut uvs = vec![];
    let mut indices = vec![];
    for face in draw.indices.as_chunks::<3>().0 {
        let verts = face.map(|i| Vertex {
            p: draw.vertices[i as usize],
            uv: draw.uvs[i as usize],
        });
        let mut pieces = vec![verts.to_vec()];
        for mask in &masks {
            if pieces.is_empty() {
                break;
            }
            let mut out = vec![];
            for piece in pieces {
                for &region in mask {
                    let clipped = intersect(&piece, region, budget)?;
                    if clipped.len() >= 3 {
                        out.push(clipped);
                        if out.len() > 65536 {
                            return Err("Too many intersecting mask fragments".into());
                        }
                    }
                }
            }
            pieces = out;
        }
        for poly in pieces {
            let start = vertices.len() as u32;
            let before = indices.len();
            for i in 1..poly.len() - 1 {
                if cross(poly[0].p, poly[i].p, poly[i + 1].p).abs() > 1e-12 {
                    indices.extend([start, start + i as u32, start + i as u32 + 1]);
                }
            }
            if before != indices.len() {
                vertices.extend(poly.iter().map(|v| v.p));
                uvs.extend(poly.iter().map(|v| v.uv));
            }
            if indices.len() + vertices.len() > 2_000_000 {
                return Err("Clipped geometry exceeds stream budget".into());
            }
        }
    }
    draw.vertices = vertices;
    draw.uvs = uvs;
    draw.indices = indices;
    draw.clips.clear();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn draw() -> Draw {
        let vertices = vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
        Draw {
            dark: [0.; 4],
            slot: SlotId::new(),
            attachment: AttachmentId::new(),
            asset: AssetId::new(),
            uvs: vertices.clone(),
            vertices,
            indices: vec![0, 1, 2, 0, 2, 3],
            color: WHITE,
            blend: Blend::Screen,
            clips: vec![vec![
                [0., 0.],
                [1., 0.],
                [1., 0.5],
                [0.5, 0.5],
                [0.5, 1.],
                [0., 1.],
            ]],
        }
    }
    fn area(d: &Draw) -> f64 {
        d.indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| d.vertices[i as usize]);
                cross(a, b, c).abs() * 0.5
            })
            .sum()
    }
    #[test]
    fn concave_nested_masks_keep_uv_and_disjoint_coverage() {
        for reverse in [true, false] {
            let mut a = draw();
            if reverse {
                a.clips[0].reverse();
            }
            let mut b = a.clone();
            b.clips
                .push(vec![[0.25, 0.], [0.75, 0.], [0.75, 1.], [0.25, 1.]]);
            for (d, expected) in [(&mut a, 0.75), (&mut b, 0.375)] {
                bake(d, &mut 100_000).unwrap();
                assert!((area(d) - expected).abs() < 1e-10);
                assert_eq!(d.uvs, d.vertices);
                assert!(d.clips.is_empty());
                assert_eq!(d.blend, Blend::Screen);
            }
        }
    }
    #[test]
    fn reject_self_intersection_and_excess_work_and_allow_hidden_draw() {
        let mut d = draw();
        assert!(bake(&mut d, &mut 1).is_err());
        d.clips[0] = vec![[0., 0.], [1., 1.], [1., 0.], [0., 1.]];
        assert!(bake(&mut d, &mut 100).is_err());
        d.clips[0] = vec![[2., 2.], [3., 2.], [2., 3.]];
        bake(&mut d, &mut 1000).unwrap();
        assert!(d.indices.is_empty() && d.vertices.is_empty());
    }
}
