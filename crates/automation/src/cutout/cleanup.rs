//! Local, registered RGBA repair. The selection uses the cutout scan converter.
//! Always sample the original. A pass cannot grow its own results outward.
use super::{Bounds, Part, Polygon, color, raster, summarize, validate};
use image::{Rgba, RgbaImage};
use luma_core::Result;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Options {
    polygons: Option<Vec<Polygon>>,
    #[serde(default)]
    holes: Vec<Polygon>,
    matte: Option<String>,
    strength: Option<u8>,
    #[serde(default)]
    remove_isolated: Vec<[u32; 2]>,
}

fn selection(opts: &mut Options, w: usize, h: usize) -> Result<Vec<u8>> {
    let mut mask = vec![0; w * h];
    let polygons = opts.polygons.take().unwrap_or_else(|| {
        vec![vec![
            [0., 0.],
            [w as f64, 0.],
            [w as f64, h as f64],
            [0., h as f64],
        ]]
    });
    let part = Part {
        name: String::new(),
        polygons,
        holes: std::mem::take(&mut opts.holes),
        fills: vec![],
        alpha_min: None,
    };
    let mut vertices = 16384;
    validate(&part, w, h, &mut vertices)?;
    let b = Bounds { x: 0, y: 0, w, h };
    let mut work = 256usize << 20;
    for (paths, value) in [(&part.polygons, 1), (&part.holes, 0)] {
        for path in paths {
            raster(path, b, &mut work, |r| mask[r].fill(value))?;
        }
    }
    if !mask.contains(&1) {
        return Err("Empty texture selection".into());
    }
    Ok(mask)
}

// Undo C = foreground * alpha + matte * (1 - alpha) in byte color space.
// A known matte is required. Genuine dark ink must survive an ordinary pass.
fn straight(mut p: [u8; 4], matte: Option<[u8; 4]>) -> [u8; 4] {
    if let Some(bg) = matte
        && (1..255).contains(&p[3])
    {
        let a = i32::from(p[3]);
        for c in 0..3 {
            let n = 255 * i32::from(p[c]) - (255 - a) * i32::from(bg[c]);
            p[c] = ((n + a / 2) / a).clamp(0, 255) as u8;
        }
    }
    p
}

// Only change corners with one continuous ink side and a clear opposite
// side. Flat edges, narrow gaps, isolated details, lines and soft gradients
// are not staircase candidates. Stay on the same side of half coverage.
fn smooth(src: &RgbaImage, x: u32, y: u32, strength: u8, p: &mut [u8; 4]) {
    let a = p[3];
    if strength == 0
        || (a != 0 && a != 255)
        || x == 0
        || y == 0
        || x + 1 >= src.width()
        || y + 1 >= src.height()
    {
        return;
    }
    let sides = [
        src[(x, y - 1)].0,
        src[(x + 1, y)].0,
        src[(x, y + 1)].0,
        src[(x - 1, y)].0,
    ];
    let mut bits = 0;
    for (i, c) in sides.iter().enumerate() {
        match c[3] {
            255 => bits |= 1 << i,
            0 => (),
            _ => return,
        }
    }
    let (i, dx, dy) = match bits {
        3 => (0, 1, -1),
        6 => (1, 1, 1),
        12 => (2, -1, 1),
        9 => (3, -1, -1),
        _ => return,
    };
    let ink = src[(x.wrapping_add_signed(dx), y.wrapping_add_signed(dy))];
    let air = src[(x.wrapping_add_signed(-dx), y.wrapping_add_signed(-dy))];
    if ink[3] != 255 || air[3] != 0 {
        return;
    }
    let delta = ((96 * u32::from(strength) + 50) / 100) as u8;
    if a == 0 {
        // RGB under zero alpha is often black or the old background color.
        // Extrapolate the two contiguous ink samples, never the matte.
        for (k, channel) in p[..3].iter_mut().enumerate() {
            *channel = sides[i][k].midpoint(sides[(i + 1) % 4][k]);
        }
        p[3] = delta;
    } else {
        p[3] = 255 - delta;
    }
}

pub(crate) fn recover(source: &RgbaImage, args: &Value) -> Result<(RgbaImage, Value)> {
    let mut opts = Options::deserialize(args).map_err(crate::err)?;
    let matte = opts.matte.as_deref().map(color).transpose()?;
    let strength = opts.strength.unwrap_or(65);
    if strength > 100 {
        return Err("Strength must be in 0..100".into());
    }
    let (w, h) = source.dimensions();
    let mut mask = selection(&mut opts, w as usize, h as usize)?;
    let bounds = Bounds {
        x: 0,
        y: 0,
        w: w as usize,
        h: h as usize,
    };
    // Inspect the complete original neighborhood, including pixels outside
    // the selection. A clipped selection must not turn a tip into a speck.
    let pixels = source.as_raw().as_chunks::<4>().0;
    const ISOLATED: u8 = 2;
    const REMOVE: u8 = 3;
    for (i, flag) in mask.iter_mut().enumerate() {
        if *flag != 0
            && pixels[i][3] == 255
            && super::neighbors(i, bounds).all(|(j, _, _)| pixels[j][3] == 0)
        {
            *flag = ISOLATED;
        }
    }
    for &[x, y] in &opts.remove_isolated {
        if x >= w || y >= h || mask[(y * w + x) as usize] != ISOLATED {
            return Err(format!(
                "Expected a distinct, selected, isolated opaque pixel at [{x},{y}]"
            ));
        }
        mask[(y * w + x) as usize] = REMOVE;
    }
    let isolated = summarize(
        mask.iter()
            .enumerate()
            .filter_map(|(i, &f)| (f >= ISOLATED).then_some(i)),
        w as usize,
    );
    let mut out = source.clone();
    let (mut alpha_changed, mut rgb_changed) = (0usize, 0usize);
    for (i, (x, y, p)) in out.enumerate_pixels_mut().enumerate() {
        if mask[i] == 0 {
            continue;
        }
        let mut next = straight(p.0, matte);
        if mask[i] == REMOVE {
            next[3] = 0;
        } else {
            smooth(source, x, y, strength, &mut next);
        }
        alpha_changed += usize::from(p[3] != next[3]);
        rgb_changed += usize::from(p.0[..3] != next[..3]);
        *p = Rgba(next);
    }
    let diff = source
        .pixels()
        .zip(out.pixels())
        .enumerate()
        .filter_map(|(i, (a, b))| (a != b).then_some(i));
    let changed = summarize(diff, w as usize);
    Ok((
        out,
        json!({"width":w,"height":h,"strength":strength,"changed":changed,
        "isolated":isolated,"removed":opts.remove_isolated.len(),
        "alpha_changed":alpha_changed,"rgb_changed":rgb_changed}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removing_a_named_speck_cannot_erase_a_connected_tip_or_soft_effect() {
        let mut src = RgbaImage::new(8, 5);
        for (x, y, a) in [(1, 1, 255), (4, 1, 255), (5, 2, 1), (4, 4, 98), (7, 4, 255)] {
            src[(x, y)] = Rgba([7, 6, 5, a]);
        }
        let (same, report) = recover(&src, &json!({})).unwrap();
        assert_eq!(src, same);
        assert_eq!(report["isolated"]["samples"], json!([[1, 1], [7, 4]]));
        let (out, report) = recover(&src, &json!({"remove_isolated":[[1,1]]})).unwrap();
        src[(1, 1)][3] = 0;
        assert_eq!(out, src);
        assert_eq!(report["removed"], 1);
        for pts in [
            json!([[4, 1]]),
            json!([[4, 4]]),
            json!([[8, 4]]),
            json!([[7, 4], [7, 4]]),
        ] {
            assert!(recover(&src, &json!({"remove_isolated":pts})).is_err());
        }
        let patch = json!([[[4, 1], [5, 1], [5, 2], [4, 2]]]);
        for pts in [json!([[4, 1]]), json!([[7, 4]])] {
            assert!(recover(&src, &json!({"polygons":patch,"remove_isolated":pts})).is_err());
        }
    }

    #[test]
    fn known_matte_is_opt_in_and_protected_pixels_are_exact() {
        let mut src = RgbaImage::from_pixel(5, 1, Rgba([50, 25, 10, 128]));
        src[(0, 0)] = Rgba([10, 15, 16, 0]);
        src[(1, 0)] = Rgba([0, 0, 0, 255]);
        assert_eq!(recover(&src, &json!({})).unwrap().0, src);
        let (out, report) = recover(
            &src,
            &json!({
                "matte":"000000", "strength":0,
                "polygons":[[[0,0],[4,0],[4,1],[0,1]]],
                "holes":[[[2,0],[3,0],[3,1],[2,1]]]
            }),
        )
        .unwrap();
        src[(3, 0)] = Rgba([100, 50, 20, 128]);
        assert_eq!(out, src);
        assert_eq!(report["changed"]["count"], 1);
        assert_eq!(report["alpha_changed"], 0);
    }

    #[test]
    fn smooth_only_hard_steps_and_ignore_transparent_rgb() {
        let ink = Rgba([18, 17, 21, 255]);
        let clear = Rgba([255, 0, 255, 0]);
        let src = RgbaImage::from_fn(9, 9, |x, y| if x > y { ink } else { clear });
        let (out, report) = recover(&src, &json!({"strength":100})).unwrap();
        assert_eq!(out[(3, 3)], Rgba([18, 17, 21, 96]));
        assert_eq!(out[(4, 3)], Rgba([18, 17, 21, 159]));
        assert_eq!(out[(2, 3)], clear);
        assert!(report["alpha_changed"].as_u64().unwrap() > 0);
        for (a, b) in src.pixels().zip(out.pixels()) {
            assert_eq!(a[3] >= 128, b[3] >= 128);
        }
        assert_eq!(recover(&out, &json!({})).unwrap().0, out);
        assert_eq!(recover(&src, &json!({"strength":0})).unwrap().0, src);
    }

    #[test]
    fn preserve_thin_lines_pinholes_and_glows() {
        let src = RgbaImage::from_fn(14, 7, |x, y| {
            let a = match (x, y) {
                (3, 3) => 0,
                (0..=5, _) | (8, _) => 255,
                (10.., _) => (x - 9) as u8 * 30,
                _ => 0,
            };
            Rgba([10, 20, 30, a])
        });
        assert_eq!(recover(&src, &json!({})).unwrap().0, src);
        for args in [
            json!({"strength":101}),
            json!({"matte":"#ABCDEF"}),
            json!({"polygons":[]}),
        ] {
            assert!(recover(&src, &args).is_err());
        }
    }
}
