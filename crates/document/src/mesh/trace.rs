//! Alpha tracing uses pixel edges, so exact mode places each silhouette edge
//! on the original texel boundary. Screen rows run down, bind-space Y runs up.
use super::*;
use std::collections::BTreeSet;
use triangulate::{MAX_HULL, turn};

const MAX_EDGES: usize = 131_072;
type Pixel = (usize, usize);
type Edge = (Pixel, Pixel);

/// Square dilation by a separable max filter with linear work per image axis.
fn spread(data: &mut [u8], width: usize, height: usize, radius: usize) {
    if radius == 0 {
        return;
    }
    let mut scratch = vec![0; width.max(height) + 1];
    for (lines, count, stride, step) in [(height, width, width, 1), (width, height, 1, width)] {
        for j in 0..lines {
            let base = j * stride;
            for i in 0..count {
                scratch[i + 1] = scratch[i] + usize::from(data[base + i * step]);
            }
            for i in 0..count {
                data[base + i * step] = u8::from(
                    scratch[(i + radius + 1).min(count)] > scratch[i.saturating_sub(radius)],
                );
            }
        }
    }
}
// Transparent holes are represented by the texture. Flood from outside before
// tracing so that islands surrounded by a hole are not drawn twice.
fn fill_holes(data: &mut [u8], w: usize, h: usize) {
    let mut pending = Vec::<u32>::new();
    let visit = |index: usize, data: &mut [u8], pending: &mut Vec<u32>| {
        if data[index] == 0 {
            data[index] = 2;
            pending.push(index as u32)
        }
    };
    for x in 0..w {
        visit(x, data, &mut pending);
        visit((h - 1) * w + x, data, &mut pending);
    }
    for y in 0..h {
        visit(y * w, data, &mut pending);
        visit((y + 1) * w - 1, data, &mut pending);
    }
    while let Some(index) = pending.pop() {
        let i = index as usize;
        if i >= w {
            visit(i - w, data, &mut pending)
        }
        if i + w < data.len() {
            visit(i + w, data, &mut pending)
        }
        if !i.is_multiple_of(w) {
            visit(i - 1, data, &mut pending)
        }
        if !(i + 1).is_multiple_of(w) {
            visit(i + 1, data, &mut pending)
        }
    }
    for x in data {
        *x = u8::from(*x != 2)
    }
}
fn contours(asset: &Asset, threshold: u8, padding: u8) -> Result<Vec<Vec<Point>>> {
    let (w, h) = (asset.width as usize, asset.height as usize);
    let mut data = asset
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| u8::from(p[3] >= threshold))
        .collect::<Vec<_>>();
    spread(&mut data, w, h, padding as usize);
    fill_holes(&mut data, w, h);
    let mut edges = BTreeSet::<Edge>::new();
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if data[i] == 0 {
                continue;
            }
            let tl = (x, y);
            let tr = (x + 1, y);
            let br = (x + 1, y + 1);
            let bl = (x, y + 1);
            if y == 0 || data[i - w] == 0 {
                edges.insert((tl, tr));
            }
            if x + 1 == w || data[i + 1] == 0 {
                edges.insert((tr, br));
            }
            if y + 1 == h || data[i + w] == 0 {
                edges.insert((br, bl));
            }
            if x == 0 || data[i - 1] == 0 {
                edges.insert((bl, tl));
            }
            if edges.len() > MAX_EDGES {
                return Err("Too many alpha boundaries. Adjust threshold or padding".into());
            }
        }
    }
    let mut result = vec![];
    let point = |(x, y): Pixel| [x as f64, y as f64];
    while let Some((start, first)) = edges.pop_first() {
        let mut ring = vec![point(start)];
        let (mut prev, mut current) = (start, first);
        while current != start {
            // At a diagonal touch take a right turn, keeping the opaque pixel
            // on the right and tracing the other component separately.
            let next = edges
                .range((current, (0, 0))..=(current, (w, h)))
                .max_by_key(|(_, q)| turn(point(prev), point(current), point(*q)) as i32)
                .map(|(_, q)| *q)
                .ok_or("Incomplete contour")?;
            edges.remove(&(current, next));
            if turn(point(prev), point(current), point(next)) != 0. {
                ring.push(point(current));
            }
            prev = current;
            current = next;
        }
        let area = ring
            .iter()
            .zip(ring.iter().cycle().skip(1))
            .map(|(a, b)| turn([0., 0.], *a, *b))
            .sum::<f64>();
        if area > 0. {
            result.push(ring);
        }
    }
    if result.is_empty() {
        return Err("No opaque pixels at the chosen threshold".into());
    }
    Ok(result)
}

fn simplify(mut points: Vec<Point>, tolerance: f64, budget: &mut usize) -> Result<Vec<Point>> {
    if tolerance == 0. {
        return Ok(points);
    }
    let n = points.len();
    let dist = |a: Point, b: Point| (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2);
    let farthest = (1..n)
        .max_by(|&i, &j| dist(points[0], points[i]).total_cmp(&dist(points[0], points[j])))
        .ok_or("Empty contour")?;
    let mut keep = vec![false; n];
    keep[0] = true;
    keep[farthest] = true;
    let mut todo = vec![(0, farthest), (farthest, n)];
    points.push(points[0]);
    while let Some((a, b)) = todo.pop() {
        *budget = budget
            .checked_sub(b - a)
            .ok_or("Contour simplification budget exceeded")?;
        let (p, q) = (points[a], points[b]);
        let d = [q[0] - p[0], q[1] - p[1]];
        let mut max = tolerance * tolerance;
        let mut pivot = None;
        for (k, &r) in points.iter().enumerate().take(b).skip(a + 1) {
            let t =
                (((r[0] - p[0]) * d[0] + (r[1] - p[1]) * d[1]) / dist(p, q).max(1.)).clamp(0., 1.);
            let d2 = dist(r, [p[0] + d[0] * t, p[1] + d[1] * t]);
            if d2 > max {
                max = d2;
                pivot = Some(k);
            }
        }
        if let Some(i) = pivot {
            keep[i] = true;
            todo.extend([(a, i), (i, b)]);
        }
    }
    points.pop();
    if keep.iter().filter(|&&v| v).count() < 3 {
        return Ok(points);
    }
    Ok(points
        .into_iter()
        .zip(keep)
        .filter_map(|(p, keep)| keep.then_some(p))
        .collect())
}

pub(super) fn trace(
    asset: &Asset,
    size: Point,
    threshold: u8,
    padding: u8,
    tolerance: f64,
    limit: u16,
) -> Result<Shape> {
    asset.validate()?;
    let limit = limit as usize;
    if threshold == 0
        || padding > 32
        || !(0.0..=32.).contains(&tolerance)
        || !(3..=MAX_HULL).contains(&limit)
    {
        return Err("Use alpha 1..255, padding and tolerance 0..32, vertex limit 3..1024".into());
    }
    let mut vertices = Vec::new();
    let mut indices = vec![];
    let mut budget = 8_000_000;
    let contours = contours(asset, threshold, padding)?;
    for ring in contours {
        let hull = simplify(ring, tolerance, &mut budget)?;
        if vertices.len() + hull.len() > limit {
            return Err("Vertex budget exceeded. Raise the limit or simplify the outline".into());
        }
        let base = vertices.len() as u32;
        indices.extend(triangulate(&hull, &[])?.into_iter().map(|i| i + base));
        for [x, y] in hull {
            let u = x / asset.width as f64;
            let v = y / asset.height as f64;
            vertices.push(Vertex {
                id: VertexId::new(),
                position: [(u - 0.5) * size[0], (0.5 - v) * size[1]],
                uv: [u, v],
                weights: BTreeMap::new(),
            });
        }
    }
    Ok(Shape::Mesh {
        asset: asset.id,
        vertices,
        indices,
    })
}
