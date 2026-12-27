//! Simple polygon triangulation with user diagonals. All generated diagonals
//! are local to a partition, so an ear can never cut across a forced edge.
use super::*;

pub(super) const MAX_HULL: usize = 1024;
const EPS: f64 = 1e-10;

pub(super) fn turn(a: Point, b: Point, c: Point) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])
}

fn on_line(a: Point, b: Point, c: Point) -> bool {
    turn(a, b, c).abs() <= EPS
        && (0..2).all(|i| c[i] >= a[i].min(b[i]) - EPS && c[i] <= a[i].max(b[i]) + EPS)
}
fn crosses(a: Point, b: Point, c: Point, d: Point) -> bool {
    on_line(a, b, c)
        || on_line(a, b, d)
        || on_line(c, d, a)
        || on_line(c, d, b)
        || ((turn(a, b, c) > 0.) != (turn(a, b, d) > 0.)
            && (turn(c, d, a) > 0.) != (turn(c, d, b) > 0.))
}
fn edges(ring: &[u32]) -> impl Iterator<Item = (u32, u32)> + '_ {
    ring.iter()
        .copied()
        .zip(ring.iter().copied().cycle().skip(1))
}
fn diagonal(points: &[Point], ring: &[u32], a: u32, b: u32) -> Result<()> {
    let p = points[a as usize];
    let q = points[b as usize];
    let [x, y] = [(p[0] + q[0]) * 0.5, (p[1] + q[1]) * 0.5];
    let mut inside = false;
    for (i, j) in edges(ring) {
        let c = points[i as usize];
        let d = points[j as usize];
        let shared = [a, b].contains(&i) || [a, b].contains(&j);
        if (!shared && crosses(p, q, c, d)) || on_line(c, d, [x, y]) {
            return Err("Constraint crosses or overlaps the hull".into());
        }
        if (c[1] > y) != (d[1] > y) && x < c[0] + (y - c[1]) * (d[0] - c[0]) / (d[1] - c[1]) {
            inside = !inside;
        }
    }
    if !inside {
        return Err("Constraint leaves the hull".into());
    }
    Ok(())
}
fn fill(
    points: &[Point],
    mut ring: Vec<u32>,
    out: &mut Vec<u32>,
    budget: &mut usize,
) -> Result<()> {
    let at = |i: u32| points[i as usize];
    let winding = edges(&ring)
        .map(|(a, b)| turn(at(ring[0]), at(a), at(b)))
        .sum::<f64>();
    if winding.abs() <= EPS {
        return Err("Hull has zero area".into());
    }
    let sign = winding.signum();
    let mut cursor = 0;
    while ring.len() > 3 {
        let n = ring.len();
        let mut found = false;
        for step in 0..n {
            let i = (cursor + step) % n;
            let (a, b, c) = (ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]);
            let (p, q, r) = (at(a), at(b), at(c));
            if sign * turn(p, q, r) <= EPS {
                continue;
            }
            *budget = budget
                .checked_sub(n)
                .ok_or("Complex hull. Increase simplification or split the image")?;
            if ring.iter().any(|&j| {
                j != a
                    && j != b
                    && j != c
                    && sign * turn(p, q, at(j)) >= -EPS
                    && sign * turn(q, r, at(j)) >= -EPS
                    && sign * turn(r, p, at(j)) >= -EPS
            }) {
                continue;
            }
            out.extend([a, b, c]);
            ring.remove(i);
            cursor = i;
            found = true;
            break;
        }
        if !found {
            return Err("No safe ear in this polygon".into());
        }
    }
    if sign * turn(at(ring[0]), at(ring[1]), at(ring[2])) <= EPS {
        return Err("Degenerate last triangle".into());
    }
    out.extend(ring);
    Ok(())
}

/// Triangles index the input vertices, whose order and winding are preserved.
pub fn triangulate(points: &[Point], constraints: &[[u32; 2]]) -> Result<Vec<u32>> {
    let n = points.len();
    if !(3..=MAX_HULL).contains(&n) || constraints.len() > n - 3 {
        return Err(format!(
            "Expected a simple hull of 3 to {MAX_HULL} vertices with at most n−3 diagonals"
        ));
    }
    let ring = (0..n as u32).collect::<Vec<_>>();
    for (i, &a) in points.iter().enumerate() {
        let b = points[(i + 1) % n];
        let c = points[(i + 2) % n];
        if !a.into_iter().all(|x| x.abs() <= 1e9) || on_line(a, b, c) || on_line(b, c, a) {
            return Err("Invalid coordinates, repeated vertex or folded hull edge".into());
        }
        for j in (i + 2)..n {
            if (j + 1) % n != i && crosses(a, b, points[j], points[(j + 1) % n]) {
                return Err("Mesh hull is not simple".into());
            }
        }
    }
    let mut pieces = vec![ring];
    for &[a, b] in constraints {
        if a == b {
            return Err("A diagonal needs two distinct vertices".into());
        }
        let idx = pieces
            .iter()
            .position(|r| r.contains(&a) && r.contains(&b))
            .ok_or("Unknown endpoints or crossing constraints")?;
        let ring = pieces.swap_remove(idx);
        let mut i = ring.iter().position(|v| *v == a).unwrap();
        let mut j = ring.iter().position(|v| *v == b).unwrap();
        if i > j {
            std::mem::swap(&mut i, &mut j)
        }
        if j - i == 1 || j - i == ring.len() - 1 {
            return Err("Duplicated diagonal or boundary edge".into());
        }
        diagonal(points, &ring, a, b)?;
        pieces.push(ring[i..=j].to_vec());
        pieces.push(ring[j..].iter().chain(&ring[..=i]).copied().collect());
    }
    let mut indices = Vec::with_capacity((n - 2) * 3);
    let mut budget = 8_000_000;
    for piece in pieces {
        fill(points, piece, &mut indices, &mut budget)?
    }
    Ok(indices)
}
