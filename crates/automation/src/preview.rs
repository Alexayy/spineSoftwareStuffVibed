//! Bounded diagnostic raster overlays. The clean image always comes from
//! the project's reference renderer. Camera coordinates describe each cell.
use crate::{
    Selection, Snapshot,
    service::{Output, background},
};
use image::{Rgba, RgbaImage};
use luma_core::{BoneId, Clip, Point, Pose, Result, Rig, Shape, Solver};
use luma_io::{Camera, png, render_supersampled};
use serde_json::{Value, json};
use std::collections::BTreeSet;

struct Overlay<'a> {
    names: BTreeSet<&'a str>,
    checker: bool,
    background: Option<[u8; 4]>,
    bone: Option<BoneId>,
    remaining: usize,
}
impl<'a> Overlay<'a> {
    fn new(a: &'a Value, r: &Rig) -> Result<Self> {
        let mut names = BTreeSet::new();
        for value in a["overlays"].as_array().into_iter().flatten() {
            let name = value.as_str().ok_or("Invalid overlay")?;
            if !LAYERS.contains(&name) || !names.insert(name) {
                return Err("Invalid or repeated overlay".into());
            }
        }
        let checker = a["checker"] == true;
        let background = a["background"].as_str().map(background).transpose()?;
        if checker && background.is_some() {
            return Err("Choose a solid background or checkerboard".into());
        }
        let bone = a["weight_bone"]
            .as_str()
            .map(str::parse::<BoneId>)
            .transpose()
            .map_err(crate::err)?;
        if let Some(id) = bone {
            r.bone(id)?;
            if !names.contains("weights") {
                return Err("weight_bone requires the weights overlay".into());
            }
        }
        Ok(Self {
            names,
            checker,
            background,
            bone,
            remaining: 16_000_000,
        })
    }
    fn line(&mut self, image: &mut RgbaImage, a: Point, b: Point, color: [u8; 4]) -> Result<()> {
        // Clip in screen coordinates before rasterizing off-camera geometry.
        let d = [b[0] - a[0], b[1] - a[1]];
        let (mut lo, mut hi) = (0f64, 1f64);
        for (i, extent) in [image.width(), image.height()].into_iter().enumerate() {
            let max = extent as f64 - 1.;
            if d[i].abs() < 1e-12 {
                if a[i] < 0. || a[i] > max {
                    return Ok(());
                }
            } else {
                let t = -a[i] / d[i];
                let u = (max - a[i]) / d[i];
                lo = lo.max(t.min(u));
                hi = hi.min(t.max(u));
            }
        }
        if hi < lo {
            return Ok(());
        }
        let count = ((hi - lo) * d[0].abs().max(d[1].abs()))
            .ceil()
            .clamp(1., 2048.) as usize;
        self.remaining = self
            .remaining
            .checked_sub(count + 1)
            .ok_or("Overlay work limit. Reduce resolution or layers.")?;
        for n in 0..=count {
            let t = lo + (hi - lo) * n as f64 / count as f64;
            let x = (a[0] + d[0] * t).round() as u32;
            let y = (a[1] + d[1] * t).round() as u32;
            if let Some(p) = image.get_pixel_mut_checked(x, y) {
                *p = Rgba(color);
            }
        }
        Ok(())
    }
    fn dot(image: &mut RgbaImage, p: Point, color: [u8; 4]) {
        for x in -2..=2 {
            for y in -2..=2 {
                let x = (p[0].round() + x as f64) as i32;
                let y = (p[1].round() + y as f64) as i32;
                if let Some(pixel) = image.get_pixel_mut_checked(x as u32, y as u32) {
                    *pixel = Rgba(color);
                }
            }
        }
    }
    fn draw(
        &mut self,
        mut img: RgbaImage,
        r: &Rig,
        pose: &Pose,
        cam: Camera,
        event: bool,
    ) -> Result<RgbaImage> {
        if self.background.is_some() || self.checker {
            let mut bg = RgbaImage::from_fn(img.width(), img.height(), |x, y| {
                let v = if ((x / 12) + (y / 12)) % 2 == 0 {
                    180
                } else {
                    120
                };
                Rgba(self.background.unwrap_or([v, v, v, 255]))
            });
            image::imageops::overlay(&mut bg, &img, 0, 0);
            img = bg;
        }
        for draw in &pose.draws {
            if self.names.contains("mesh") {
                for &[a, b, c] in draw.indices.as_chunks::<3>().0 {
                    for (i, j) in [(a, b), (b, c), (c, a)] {
                        self.line(
                            &mut img,
                            cam.screen(draw.vertices[i as usize]),
                            cam.screen(draw.vertices[j as usize]),
                            [20, 216, 255, 255],
                        )?;
                    }
                }
            }
            if self.names.contains("weights") {
                let Some(mut art) = r.attachments.iter().find(|a| a.id == draw.attachment) else {
                    continue;
                };
                if let Shape::Linked { source, .. } = art.shape {
                    art = r
                        .attachments
                        .iter()
                        .find(|a| a.id == source)
                        .ok_or("Unknown linked owner")?;
                }
                if let Shape::Mesh { vertices, .. } = &art.shape {
                    for (v, point) in vertices.iter().zip(&draw.vertices) {
                        let strength = match self.bone {
                            Some(id) => v.weights.get(&id).copied().unwrap_or(0.),
                            None => v.weights.values().copied().fold(0f64, f64::max),
                        };
                        let v = (255. * strength).round() as u8;
                        Self::dot(&mut img, cam.screen(*point), [v, 80, 255 - v, 255]);
                    }
                }
            }
            if self.names.contains("clips") {
                for clip in &draw.clips {
                    for (a, b) in clip.iter().zip(clip.iter().cycle().skip(1)) {
                        self.line(
                            &mut img,
                            cam.screen(*a),
                            cam.screen(*b),
                            [251, 70, 180, 255],
                        )?;
                    }
                }
            }
        }
        let point = |id: BoneId, x: f64| cam.screen(pose.world[&id].point([x, 0.]));
        if self.names.contains("constraints") {
            for c in &r.constraints {
                if pose.inactive_constraints.contains(&c.id) {
                    continue;
                }
                let pair = match c.solver {
                    Solver::Copy { bone, target, .. }
                    | Solver::Transform { bone, target, .. }
                    | Solver::Ik { bone, target, .. }
                    | Solver::IkChain { bone, target, .. } => Some((bone, target)),
                    Solver::Physics {
                        bone,
                        force_bone: Some(target),
                        ..
                    }
                    | Solver::Dynamics {
                        bone,
                        force_bone: Some(target),
                        ..
                    } => Some((bone, target)),
                    _ => None,
                };
                if let Some((from, to)) = pair {
                    self.line(
                        &mut img,
                        point(from, 0.),
                        point(to, 0.),
                        [251, 140, 23, 255],
                    )?;
                    Self::dot(&mut img, point(to, 0.), [251, 140, 23, 255]);
                }
            }
        }
        if self.names.contains("bones") {
            for bone in &r.bones {
                if pose.inactive_bones.contains(&bone.id) {
                    continue;
                }
                let start = point(bone.id, 0.);
                self.line(
                    &mut img,
                    start,
                    point(bone.id, bone.length),
                    [93, 255, 165, 255],
                )?;
                Self::dot(&mut img, start, [255, 226, 67, 255]);
            }
        }
        if self.names.contains("events") && event {
            self.line(
                &mut img,
                [0., 1.],
                [cam.width as f64 - 1., 1.],
                [252, 186, 21, 255],
            )?;
        }
        Ok(img)
    }
}
pub const LAYERS: [&str; 6] = ["bones", "mesh", "weights", "clips", "constraints", "events"];

fn ticks(a: &Value, clip: &Clip) -> Result<Vec<i64>> {
    if ["frames", "ticks", "keyframes"]
        .iter()
        .filter(|key| a.get(**key).is_some())
        .count()
        > 1
    {
        return Err("Specify frames, ticks or keyframes separately".into());
    }
    if let Some(values) = a["ticks"].as_array() {
        return values
            .iter()
            .map(|v| {
                v.as_i64()
                    .filter(|t| (0..=clip.duration).contains(t))
                    .ok_or_else(|| "Tick outside clip".into())
            })
            .collect();
    }
    if a["keyframes"] == true {
        let mut ticks = BTreeSet::new();
        for t in clip
            .tracks
            .iter()
            .flat_map(|t| &t.keys)
            .map(|k| k.tick)
            .chain(clip.events.iter().map(|e| e.tick))
        {
            ticks.insert(t);
            if ticks.len() > 16 {
                return Err("More than 16 unique keyframes. Supply a list of ticks".into());
            }
        }
        if ticks.is_empty() {
            return Err("No keys or events".into());
        }
        return Ok(ticks.into_iter().collect());
    }
    let n = a["frames"].as_i64().unwrap_or(8);
    Ok((0..n)
        .map(|i| (i as i128 * clip.duration as i128 / n as i128) as i64)
        .collect())
}

pub fn preview(s: &Snapshot, a: &Value, mut sel: Selection, sheet: bool) -> Result<Output> {
    let r = sel.rig(&s.project)?;
    let clip = sel.clip(r)?.map(|id| r.clip(id)).transpose()?;
    let size = a["size"].as_u64().unwrap_or(if sheet { 192 } else { 384 }) as u32;
    let supersample = a["supersample"].as_u64().unwrap_or(1) as u8;
    let ticks = if sheet {
        ticks(a, clip.ok_or("Choose a clip for contact sheets")?)?
    } else {
        vec![sel.tick]
    };
    crate::review::budget(r, ticks.len())?;
    let mut overlays = Overlay::new(a, r)?;
    if clip.is_none() && overlays.names.contains("events") {
        return Err("Event markers require an individual clip".into());
    }
    let mut data = json!({"document_id":s.project.id,"revision":s.revision,"rig":r.id,"clip":clip.map(|c|c.id),"skin":sel.skin,"overlays":overlays.names});
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    let mut include = |p: Point| {
        for i in 0..2 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    };
    for &tick in &ticks {
        sel.tick = tick;
        let pose = sel.pose(r)?;
        for p in pose.draws.iter().flat_map(|d| &d.vertices) {
            include(*p);
        }
        if overlays.names.contains("bones") || overlays.names.contains("constraints") {
            for b in &r.bones {
                if pose.inactive_bones.contains(&b.id) {
                    continue;
                }
                for x in [0., b.length] {
                    include(pose.world[&b.id].point([x, 0.]));
                }
            }
        }
    }
    let (center, zoom) = if ["center_x", "center_y", "zoom"]
        .iter()
        .any(|k| a.get(*k).is_some())
    {
        let num = |k: &str| {
            a[k].as_f64()
                .ok_or("Explicit camera needs center_x, center_y and zoom")
        };
        ([num("center_x")?, num("center_y")?], num("zoom")?)
    } else if min[0].is_finite() {
        (
            std::array::from_fn(|i| (max[i] + min[i]) * 0.5),
            size as f64 / (max[0] - min[0]).max(max[1] - min[1]).max(1.) * 0.9,
        )
    } else {
        ([0., 0.], 1.)
    };
    let camera = Camera {
        width: size,
        height: size,
        center,
        zoom,
    };
    data["camera"] = json!(camera);
    let columns = (ticks.len() as f64).sqrt().ceil() as u32;
    let mut canvas = RgbaImage::new(
        columns * size,
        (ticks.len() as u32).div_ceil(columns) * size,
    );
    let mut events = Vec::new();
    for (i, &tick) in ticks.iter().enumerate() {
        sel.tick = tick;
        let pose = sel.pose(r)?;
        let exact = clip
            .map(|clip| {
                let first = clip.events.partition_point(|e| e.tick < tick);
                let last = clip.events.partition_point(|e| e.tick <= tick);
                &clip.events[first..last]
            })
            .unwrap_or_default();
        let matching = &exact[..exact.len().min(64)];
        let img = overlays.draw(
            render_supersampled(&s.project, &pose, camera, supersample)?,
            r,
            &pose,
            camera,
            !matching.is_empty(),
        )?;
        image::imageops::replace(
            &mut canvas,
            &img,
            ((i as u32 % columns) * size) as i64,
            ((i as u32 / columns) * size) as i64,
        );
        if !matching.is_empty() {
            events.push(json!({"index":i,"tick":tick,"events":matching,"total":exact.len()}));
        }
    }
    data["sample_events"] = json!(events);
    if sheet {
        data["ticks"] = json!(ticks);
        data["columns"] = json!(columns);
        data["cell_size"] = json!(size);
    } else if sel.layers.is_empty() {
        data["tick"] = json!(sel.tick);
    } else {
        data["layers"] = json!(sel.layers);
    }
    Ok(Output {
        data,
        image: Some(png(&canvas)?),
    })
}

pub fn thumbnail(s: &Snapshot, id: luma_core::AssetId, size: u32) -> Result<Output> {
    let asset = s
        .project
        .assets
        .iter()
        .find(|a| a.id == id)
        .ok_or("Unknown asset")?;
    let side = asset.width.max(asset.height);
    let scale = |n: u32| ((n * size.min(side) + side / 2) / side).max(1);
    let (w, h) = (scale(asset.width), scale(asset.height));
    // Nearest texel centers avoid filtering hidden RGB into visible pixels.
    let image = RgbaImage::from_fn(w, h, |x, y| {
        let u = (x * 2 + 1) * asset.width / (w * 2);
        let v = (y * 2 + 1) * asset.height / (h * 2);
        let offset = ((v * asset.width + u) * 4) as usize;
        Rgba(std::array::from_fn(|k| asset.pixels[offset + k]))
    });
    let mut associations = vec![];
    let mut total = 0;
    for r in &s.project.rigs {
        for a in &r.attachments {
            let used = match &a.shape {
                Shape::Region { asset, .. }
                | Shape::Mesh { asset, .. }
                | Shape::Linked { asset, .. } => *asset == id,
                Shape::Sequence { assets, .. } => assets.contains(&id),
                _ => false,
            };
            if used {
                total += 1;
                if associations.len() < 128 {
                    associations.push(json!({"rig":r.id,"slot":a.slot,"attachment":a.id}));
                }
            }
        }
    }
    Ok(Output {
        data: json!({"document_id":s.project.id,"revision":s.revision,"asset":id,"source_width":asset.width,"source_height":asset.height,
        "width":w,"height":h,"attachments":associations,"attachment_count":total}),
        image: Some(png(&image)?),
    })
}
