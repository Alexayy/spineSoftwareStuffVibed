//! Split a registered PNG using source-space masks. Every visible texel has at
//! most one owner. Only explicit backing regions generate additional texels.
pub(crate) mod cleanup;
mod islands;

use image::{ImageFormat, RgbaImage};
use luma_core::Result;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;

type Polygon = Vec<[f64; 2]>;
type Layer = (String, RgbaImage, u32, u32, u64);

// One byte per source position. A fill never claims the original art for
// another layer and the same extension can appear on several overlapping parts.
const OPAQUE: u8 = 1;
const OWNED: u8 = 2;
const FILLED: u8 = 4;
const ALPHA_THRESHOLD: u8 = 128;

// Space examples across the full scan, so an isolated final fragment is
// represented even when the first outlier spans hundreds of pixels.
fn summarize(positions: impl Iterator<Item = usize> + Clone, width: usize) -> Value {
    let count = positions.clone().count();
    if count == 0 {
        return json!({"count": 0, "rect": null, "samples": []});
    }
    let (mut left, mut top, mut right, mut bottom) = (width, usize::MAX, 0, 0);
    let mut samples = Vec::with_capacity(8);
    let intervals = (count - 1).clamp(1, 7);
    for (rank, position) in positions.enumerate() {
        let (x, y) = (position % width, position / width);
        left = left.min(x);
        top = top.min(y);
        right = right.max(x);
        bottom = bottom.max(y);
        if rank == samples.len() * (count - 1) / intervals {
            samples.push([x, y]);
        }
    }
    json!({"count":count, "rect":[left,top,right-left+1,bottom-top+1], "samples":samples})
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    name: String,
    polygons: Vec<Polygon>,
    #[serde(default)]
    holes: Vec<Polygon>,
    #[serde(default)]
    fills: Vec<Fill>,
    alpha_min: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Fill {
    polygon: Polygon,
    color: Option<String>,
}

#[derive(Clone, Copy)]
struct Bounds {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
}

// Boundaries are half-open and sampled at pixel centers. Abutting polygons
// share the same rounding rule even when their edge winding is reversed.
fn pixel(v: f64, limit: usize) -> usize {
    ((v - 0.5).ceil() as usize).min(limit)
}

fn validate(p: &Part, w: usize, h: usize, vertices: &mut usize) -> Result<Bounds> {
    if p.polygons.is_empty() {
        return Err("Provide at least one source polygon".into());
    }
    let (mut x, mut y, mut right, mut bottom) = (w, h, 0, 0);
    for path in p
        .polygons
        .iter()
        .chain(p.fills.iter().map(|f| &f.polygon))
        .chain(&p.holes)
    {
        *vertices = vertices
            .checked_sub(path.len())
            .ok_or("Cutout limit of 16384 vertices exceeded")?;
        if path.len() < 3
            || path
                .iter()
                .flatten()
                .any(|v| !v.is_finite() || v.abs() > 32768.)
        {
            return Err("Use at least three points per polygon within ±32768 pixels".into());
        }
    }
    for &[u, v] in p
        .polygons
        .iter()
        .chain(p.fills.iter().map(|f| &f.polygon))
        .flatten()
    {
        let (i, j) = (pixel(u, w), pixel(v, h));
        x = x.min(i);
        y = y.min(j);
        right = right.max(i);
        bottom = bottom.max(j);
    }
    if right <= x || bottom <= y {
        return Err("Cutout outside source image or empty".into());
    }
    Ok(Bounds {
        x,
        y,
        w: right - x,
        h: bottom - y,
    })
}

fn raster(
    path: &Polygon,
    b: Bounds,
    work: &mut usize,
    mut span: impl FnMut(std::ops::Range<usize>),
) -> Result<()> {
    let mut xs = Vec::with_capacity(path.len());
    for row in 0..b.h {
        let y = (b.y + row) as f64 + 0.5;
        xs.clear();
        for (a, c) in path.iter().zip(path.iter().cycle().skip(1)) {
            let (lo, hi) = if a[1] < c[1] { (a, c) } else { (c, a) };
            if lo[1] <= y && y < hi[1] {
                let x = lo[0] + (hi[0] - lo[0]) * ((y - lo[1]) / (hi[1] - lo[1]));
                xs.push(pixel(x, b.x + b.w).saturating_sub(b.x));
            }
        }
        // A tiny request can describe many overlapping full-canvas paths.
        let charge = path.len() + xs.len() * xs.len().max(1).ilog2() as usize;
        *work = work
            .checked_sub(charge)
            .ok_or("Cutout raster budget exceeded")?;
        xs.sort_unstable();
        for pair in xs.as_chunks::<2>().0 {
            *work = work
                .checked_sub(pair[1] - pair[0])
                .ok_or("Cutout raster budget exceeded")?;
            span(row * b.w + pair[0]..row * b.w + pair[1]);
        }
    }
    Ok(())
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum Mask {
    Empty,
    Source,
    Missing,
    Queued,
    Repaired,
}
use Mask::*;

fn neighbors(i: usize, b: Bounds) -> impl Iterator<Item = (usize, isize, isize)> {
    let (x, y) = (i % b.w, i / b.w);
    (-1isize..=1).flat_map(move |dy| {
        (-1isize..=1).filter_map(move |dx| {
            let (u, v) = (x.wrapping_add_signed(dx), y.wrapping_add_signed(dy));
            (u < b.w && v < b.h && (dx != 0 || dy != 0)).then(|| (v * b.w + u, dx, dy))
        })
    })
}

// Advance one ring at a time, using only the preceding rings as donors. The
// result is independent of traversal order. Step into surviving art to avoid
// smearing a thin ink contour or a nearly transparent edge across the repair.
fn heal(mask: &mut [Mask], pixels: &mut [[u8; 4]], b: Bounds, depth: usize) -> Result<()> {
    let mut frontier = Vec::new();
    let mut next = Vec::new();
    for i in 0..mask.len() {
        if mask[i] == Missing
            && neighbors(i, b).any(|(n, _, _)| matches!(mask[n], Source | Repaired))
        {
            mask[i] = Queued;
            frontier.push(i as u32);
        }
    }
    while !frontier.is_empty() {
        for &index in &frontier {
            let mut sum = [0u32; 3];
            let mut total = 0;
            for (mut n, dx, dy) in neighbors(index as usize, b) {
                match mask[n] {
                    Missing => {
                        mask[n] = Queued;
                        next.push(n as u32);
                        continue;
                    }
                    Source => {
                        for _ in 0..depth {
                            // At the crop boundary keep following the inward
                            // component instead of sampling the outline again.
                            let x = (n % b.w).saturating_add_signed(dx).min(b.w - 1);
                            let y = (n / b.w).saturating_add_signed(dy).min(b.h - 1);
                            if y * b.w + x == n
                                || mask[y * b.w + x] != Source
                                || pixels[y * b.w + x][3] < 128
                            {
                                break;
                            }
                            n = y * b.w + x;
                        }
                    }
                    Repaired => (),
                    Empty | Queued => continue,
                }
                let weight = u32::from(pixels[n][3]) * if dx == 0 || dy == 0 { 2 } else { 1 };
                for (s, &v) in sum.iter_mut().zip(&pixels[n]) {
                    *s += weight * u32::from(v);
                }
                total += weight;
            }
            if total == 0 {
                return Err("Missing opaque repair donor".into());
            }
            let [r, g, blue] = sum.map(|v| ((v + total / 2) / total) as u8);
            pixels[index as usize] = [r, g, blue, 255];
        }
        for index in frontier.drain(..) {
            mask[index as usize] = Repaired;
        }
        std::mem::swap(&mut frontier, &mut next);
    }
    if mask.contains(&Missing) {
        return Err("Automatic fill must touch this part's visible art or a solid fill".into());
    }
    Ok(())
}

fn color(value: &str) -> Result<[u8; 4]> {
    if value.len() != 6 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Expected RRGGBB fill color".into());
    }
    let [_, r, g, b] = u32::from_str_radix(value, 16)
        .map_err(crate::err)?
        .to_be_bytes();
    Ok([r, g, b, 255])
}

pub(crate) fn split(bytes: &[u8], parts: &Value) -> Result<(Vec<Layer>, Value)> {
    if !parts
        .as_array()
        .is_some_and(|p| (1..=128).contains(&p.len()))
    {
        return Err("Expected 1 to 128 cutout parts".into());
    }
    let parts = Vec::<Part>::deserialize(parts).map_err(crate::err)?;
    let source = luma_runtime::decode(bytes, ImageFormat::Png)?;
    let (w, h) = (source.width() as usize, source.height() as usize);
    let mut flags: Vec<u8> = source
        .pixels()
        .map(|p| if p[3] >= ALPHA_THRESHOLD { OPAQUE } else { 0 })
        .collect();
    let mut layers = Vec::with_capacity(parts.len());
    let mut fragmented = Vec::new();
    let mut names = BTreeSet::new();
    let mut vertices = 16384;
    let mut budget = luma_runtime::MAX_PIXELS;
    let mut work = 256usize << 20;
    // Visit foreground first. Subtracting a hole then leaves the original
    // pixels available for any layer behind it, including a staff in a grip.
    for part in parts.into_iter().rev() {
        if part.name.trim().is_empty()
            || part.name.len() > 4096
            || part.name.chars().any(char::is_control)
            || !names.insert(part.name.clone())
        {
            return Err("Use unique, nonempty cutout names without control characters".into());
        }
        let b = validate(&part, w, h, &mut vertices).map_err(|e| format!("{}: {e}", part.name))?;
        budget = budget
            .checked_sub((b.w * b.h) as u64)
            .ok_or("Cutout mask pixel budget exceeded")?;
        let mut mask = vec![Empty; b.w * b.h];
        for path in &part.polygons {
            raster(path, b, &mut work, |r| mask[r].fill(Source))?;
        }
        for path in &part.holes {
            raster(path, b, &mut work, |r| mask[r].fill(Empty))?;
        }
        let mut image = RgbaImage::new(b.w as u32, b.h as u32);
        let pixels = image.as_mut().as_chunks_mut::<4>().0;
        let threshold = part.alpha_min.unwrap_or(1).max(1);
        for (i, cell) in mask.iter_mut().enumerate() {
            if *cell != Source {
                continue;
            }
            let (x, y) = (b.x + i % b.w, b.y + i / b.w);
            let pixel = source.get_pixel(x as u32, y as u32).0;
            if pixel[3] < threshold || flags[y * w + x] & OWNED != 0 {
                *cell = Empty;
            } else {
                flags[y * w + x] |= OWNED;
                pixels[i] = pixel;
            }
        }
        if let Some(report) = islands::audit(&mut mask, b, &part.name, threshold) {
            fragmented.push(report);
        }
        for fill in &part.fills {
            let rgb = fill.color.as_deref().map(color).transpose()?;
            raster(&fill.polygon, b, &mut work, |r| {
                for i in r {
                    if mask[i] != Source {
                        if let Some(value) = rgb {
                            pixels[i] = value;
                            mask[i] = Repaired;
                        } else {
                            mask[i] = Missing;
                        }
                    }
                }
            })?;
        }
        if mask.contains(&Missing) {
            heal(&mut mask, pixels, b, (w.max(h) / 180).clamp(1, 10))
                .map_err(|e| format!("{}: {e}", part.name))?;
        }
        let (mut x, mut y, mut right, mut bottom) = (b.w, b.h, 0, 0);
        let mut repaired = 0;
        for (i, &cell) in mask.iter().enumerate() {
            if cell == Empty {
                continue;
            }
            if cell == Repaired {
                repaired += 1;
                flags[(b.y + i / b.w) * w + b.x + i % b.w] |= FILLED;
            }
            x = x.min(i % b.w);
            y = y.min(i / b.w);
            right = right.max(i % b.w + 1);
            bottom = bottom.max(i / b.w + 1);
        }
        if x >= right || y >= bottom {
            return Err(format!(
                "{} has no visible pixels. Check masks and draw order.",
                part.name
            ));
        }
        let cropped = if (x, y, right, bottom) == (0, 0, b.w, b.h) {
            image
        } else {
            image::imageops::crop_imm(
                &image,
                x as u32,
                y as u32,
                (right - x) as u32,
                (bottom - y) as u32,
            )
            .to_image()
        };
        layers.push((
            part.name,
            cropped,
            (x + b.x) as u32,
            (y + b.y) as u32,
            repaired,
        ));
    }
    layers.reverse();
    fragmented.reverse();
    let points = flags.iter().copied().enumerate();
    let unclaimed = points
        .clone()
        .filter_map(|(i, f)| (f & (OPAQUE | OWNED) == OPAQUE).then_some(i));
    let outside = points.filter_map(|(i, f)| (f & (OPAQUE | FILLED) == FILLED).then_some(i));
    let faint = source.pixels().enumerate().filter_map(|(i, p)| {
        ((1..ALPHA_THRESHOLD).contains(&p[3]) && flags[i] & OWNED == 0).then_some(i)
    });
    let coverage = json!({
        "fragmented_layers": fragmented,
        "unclaimed_faint": summarize(faint, w),
        "alpha_threshold": ALPHA_THRESHOLD,
        "unclaimed": summarize(unclaimed, w),
        "outside_repairs": summarize(outside, w),
    });
    Ok((layers, coverage))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    use serde_json::json;

    fn rectangle(x: i32, y: i32, r: i32, b: i32) -> Value {
        json!([[x, y], [r, y], [r, b], [x, b]])
    }

    #[test]
    fn overlaps_and_holes_recompose_each_source_texel_once() {
        let src = RgbaImage::from_fn(10, 8, |x, y| {
            Rgba([x as u8, y as u8, 75, if y == 0 { 17 } else { 255 }])
        });
        let bytes = luma_io::png(&src).unwrap();
        let (layers, coverage) = split(
            &bytes,
            &json!([
                {"name":"coat","polygons":[rectangle(-6,-1,15,15)]},
                {"name":"arm","polygons":[rectangle(1,1,8,7)],"holes":[rectangle(2,2,4,4)]},
                {"name":"cord","polygons":[rectangle(5,0,6,6),rectangle(7,4,8,5)]}
            ]),
        )
        .unwrap();
        assert_eq!(
            coverage["unclaimed"],
            json!({"count":0,"rect":null,"samples":[]})
        );
        assert_eq!(layers[0].0, "coat");
        assert_eq!(layers[0].1.get_pixel(2, 2), src.get_pixel(2, 2));
        assert_eq!(layers[0].1.get_pixel(1, 1)[3], 0);
        assert_eq!(layers[1].1.get_pixel(4, 1)[3], 0);
        assert_eq!(layers[2].1.dimensions(), (3, 6));
        assert_eq!((layers[2].2, layers[2].3), (5, 0));
        let mut restored = RgbaImage::new(10, 8);
        for (_, part, x, y, count) in layers {
            assert_eq!(count, 0);
            for (u, v, pixel) in part.enumerate_pixels() {
                if pixel[3] > 0 {
                    let target = restored.get_pixel_mut(x + u, y + v);
                    assert_eq!(target[3], 0);
                    *target = *pixel;
                }
            }
        }
        assert_eq!(src, restored);
    }

    #[test]
    fn fill_under_staff_borrows_the_jacket_interior() {
        let sleeve = Rgba([170, 93, 71, 255]);
        let ink = Rgba([1, 2, 3, 255]);
        let src = RgbaImage::from_fn(10, 4, |x, _| match x {
            2 | 7 => ink,
            3..=6 => Rgba([39, 168, 10, 255]),
            _ => sleeve,
        });
        let staff = rectangle(3, 0, 7, 4);
        let (layers, coverage) = split(
            &luma_io::png(&src).unwrap(),
            &json!([
                {"name":"jacket","polygons":[rectangle(0,0,10,4)],"fills":[{"polygon":staff}]},
                {"name":"staff","polygons":[staff]}
            ]),
        )
        .unwrap();
        assert_eq!(layers[0].4, 16);
        assert_eq!(coverage["outside_repairs"]["count"], 0);
        for (x, y, pixel) in layers[0].1.enumerate_pixels() {
            let expected = if (3..7).contains(&x) {
                &sleeve
            } else {
                src.get_pixel(x, y)
            };
            assert_eq!(pixel, expected);
        }
    }

    #[test]
    fn transparent_padding_and_repair_order() {
        let mut src = RgbaImage::new(9, 5);
        src.put_pixel(0, 0, Rgba([2, 2, 2, 2]));
        src.put_pixel(4, 2, Rgba([81, 27, 0, 253]));
        let data = luma_io::png(&src).unwrap();
        let (cut, coverage) = split(
            &data,
            &json!([{
                "name":"badge","polygons":[rectangle(0,0,9,5)],"alpha_min":3,
                "fills":[{"polygon":rectangle(3,2,12,3),"color":"1eE444"},
                         {"polygon":rectangle(6,2,7,3),"color":"0F0e0d"}]
            }]),
        )
        .unwrap();
        let (_, image, x, y, count) = &cut[0];
        assert_eq!(coverage["outside_repairs"]["count"], 5);
        assert_eq!(coverage["outside_repairs"]["rect"], json!([3, 2, 6, 1]));
        assert_eq!((*x, *y, *count), (3, 2, 5));
        assert_eq!(image.dimensions(), (6, 1));
        assert_eq!(image.get_pixel(1, 0), src.get_pixel(4, 2));
        assert_eq!(image.get_pixel(0, 0).0, [30, 228, 68, 255]);
        assert_eq!(image.get_pixel(3, 0).0, [15, 14, 13, 255]);
    }

    #[test]
    fn coverage_distinguishes_ownership_from_overlapping_repairs() {
        let mut src = RgbaImage::new(6, 2);
        src.put_pixel(0, 0, Rgba([1, 2, 3, 255]));
        src.put_pixel(1, 0, Rgba([1, 2, 3, 128]));
        src.put_pixel(2, 0, Rgba([1, 2, 3, 127]));
        src.put_pixel(4, 0, Rgba([1, 2, 3, 255]));
        src.put_pixel(5, 1, Rgba([1, 2, 3, 255]));
        let (_, coverage) = split(
            &luma_io::png(&src).unwrap(),
            &json!([
                {"name":"a","polygons":[rectangle(0,0,2,1)],"alpha_min":129,
                    "fills":[{"polygon":rectangle(1,0,4,1)}]},
                {"name":"b","polygons":[rectangle(4,0,5,1)],
                    "fills":[{"polygon":rectangle(2,0,4,1),"color":"abcdef"}]}
            ]),
        )
        .unwrap();
        // A repair replacing a rejected original still leaves that source
        // texel unclaimed. Overlapping repairs count once in source space.
        assert_eq!(
            coverage,
            json!({
                "alpha_threshold":128,
                "fragmented_layers":[],
                "unclaimed_faint":{"count":1,"rect":[2,0,1,1],"samples":[[2,0]]},
                "unclaimed":{"count":2,"rect":[1,0,5,2],"samples":[[1,0],[5,1]]},
                "outside_repairs":{"count":2,"rect":[2,0,2,1],"samples":[[2,0],[3,0]]}
            })
        );
    }

    #[test]
    fn complete_coverage_can_still_leave_a_tip_on_the_wrong_layer() {
        let mut src = RgbaImage::new(9, 5);
        for (x, y) in [(2, 1), (3, 2), (4, 2), (5, 2), (6, 2)] {
            src.put_pixel(x, y, Rgba([40, 30, 50, 255]));
        }
        let (layers, coverage) = split(
            &luma_io::png(&src).unwrap(),
            &json!([
                {"name":"back","polygons":[rectangle(2,1,8,4)],
                  "fills":[{"polygon":rectangle(4,2,6,3)}]},
                {"name":"front","polygons":[rectangle(4,2,6,3)]}
            ]),
        )
        .unwrap();
        assert_eq!(coverage["unclaimed"]["count"], 0);
        assert_eq!(coverage["unclaimed_faint"]["count"], 0);
        // The diagonal pair stays together. A fill bridging the gap must
        // neither conceal the fragment nor overwrite its source pixels.
        assert_eq!(
            coverage["fragmented_layers"],
            json!([{
                "name":"back", "alpha_min":1, "components":2, "secondary_pixels":1,
                "largest_secondary":[{"count":1,"rect":[6,2,1,1]}]
            }])
        );
        assert_eq!(layers[0].4, 2);
        assert_eq!(layers[0].1[(4, 1)], src[(6, 2)]);
    }

    #[test]
    fn reject_bad_or_unbounded_masks() {
        let data = luma_io::png(&RgbaImage::from_pixel(8, 6, Rgba([1; 4]))).unwrap();
        let rect = rectangle(0, 0, 2, 2);
        let layer = json!({"name":"a","polygons":[rect]});
        for request in [
            json!([]),
            json!([layer, layer]),
            json!([{"name":"a","polygons":[[[0,0],[1,1]]]}]),
            json!([{"name":"a","polygons":[rectangle(-50000,0,1,1)]}]),
            json!([{"name":"a","polygons":[vec![[1,2];16385]]}]),
            json!([{"name":"a","polygons":[rect],"holes":[rect]}]),
            json!([{"name":"a","polygons":[rect],"fills":[{"polygon":rect,"color":"#ff33dd"}]}]),
            json!([{"name":"a","polygons":[rect],"fills":[{"polygon":rectangle(5,0,8,6)}]}]),
        ] {
            assert!(split(&data, &request).is_err());
        }
        assert!(split(b"no PNG", &json!([layer])).is_err());
    }
}
