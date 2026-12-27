use crate::session::{State, TimelineDrag, Tool};
use gtk::cairo::{Context, Format, ImageSurface};
use luma_core::*;
use std::f64::consts::TAU;

mod direct;
pub(crate) mod trails;

const MINT: u32 = 0x60e1c4;
const TEXT: u32 = 0xe2e7f1;
const MUTED: u32 = 0x8e9aaa;
const GOLD: u32 = 0xffb464;
const LEFT: f64 = 156.;
const TOP: f64 = 28.;
const ROW: f64 = 24.;

fn color(c: &Context, rgb: u32) {
    c.set_source_rgb(
        ((rgb >> 16) & 255) as f64 / 255.,
        ((rgb >> 8) & 255) as f64 / 255.,
        (rgb & 255) as f64 / 255.,
    );
}
fn line(c: &Context, a: Point, b: Point) {
    c.move_to(a[0], a[1]);
    c.line_to(b[0], b[1]);
    let _ = c.stroke();
}
fn label(c: &Context, x: f64, y: f64, s: &str, rgb: u32) {
    color(c, rgb);
    c.move_to(x, y);
    let _ = c.show_text(&s.replace('\0', ""));
}
fn dot(c: &Context, p: Point, r: f64, rgb: u32) {
    color(c, rgb);
    c.arc(p[0], p[1], r, 0., TAU);
    let _ = c.fill();
}
// Keep the picking camera in logical pixels. Only the offscreen artwork
// raster scales with the GTK monitor. Both renderers support this budget.
pub(crate) fn raster_camera(mut cam: luma_io::Camera, requested: u32) -> (luma_io::Camera, u32) {
    let mut scale = requested.clamp(1, 4);
    while scale > 1
        && (cam.width > 16384 / scale
            || cam.height > 16384 / scale
            || u64::from(cam.width * scale) * u64::from(cam.height * scale) > 16 * 1024 * 1024)
    {
        scale -= 1;
    }
    cam.width *= scale;
    cam.height *= scale;
    cam.zoom *= f64::from(scale);
    (cam, scale)
}

fn paint(c: &Context, s: &State, pose: &Pose, opacity: f64) -> Result<()> {
    paint_with_style(c, s, pose, opacity, None)
}
fn paint_with_style(
    c: &Context,
    s: &State,
    pose: &Pose,
    opacity: f64,
    mask: Option<(trails::Style, [u8; 3])>,
) -> Result<()> {
    let (cam, scale) = raster_camera(s.camera, s.view.direct.monitor_scale);
    let (w, h) = (cam.width, cam.height);
    let project = if mask.is_some() {
        s.doc.project()
    } else {
        s.source()
    };
    let mut data = crate::renderer::rgba(project, pose, cam)?;
    if let Some((style, tint)) = mask {
        style.apply(&mut data, w as usize, tint);
    }
    for px in data.as_chunks_mut::<4>().0 {
        let a = px[3] as u32;
        let component = |x: u8| (x as u32 * a + 127) / 255;
        let p = a << 24 | component(px[0]) << 16 | component(px[1]) << 8 | component(px[2]);
        px.copy_from_slice(&p.to_ne_bytes());
    }
    let surf =
        ImageSurface::create_for_data(data, Format::ARgb32, w as i32, h as i32, w as i32 * 4)
            .map_err(|e| e.to_string())?;
    surf.set_device_scale(f64::from(scale), f64::from(scale));
    c.set_source_surface(surf, 0., 0.)
        .and_then(|_| c.paint_with_alpha(opacity))
        .map_err(|e| e.to_string())
}

pub fn viewport(c: &Context, s: &mut State, w: i32, h: i32) -> Result<()> {
    if w < 2 || h < 2 {
        return Ok(());
    }
    let mut pose = s.pose(s.tick)?;
    let mut background = s.surrounding_rigs()?;
    let mut cam = s.camera;
    cam.width = w as u32;
    cam.height = h as u32;
    if s.fit {
        let n = pose.draws.len();
        pose.draws.append(&mut background.draws);
        cam = luma_io::Camera::fit(&pose, cam.width, cam.height);
        background.draws = pose.draws.split_off(n);
        cam.zoom = (cam.zoom * 0.84).clamp(0.03, 8.);
        s.fit = false;
    }
    s.camera = cam;
    let (w, h) = (w as f64, h as f64);
    color(c, 0x171c25);
    let _ = c.paint();
    c.set_line_width(1.);
    if s.view.checker {
        color(c, 0x252c36);
        for i in 0..=(w / 18.) as i32 {
            for j in 0..=(h / 18.) as i32 {
                if (i + j) % 2 == 0 {
                    c.rectangle(i as f64 * 18., j as f64 * 18., 18., 18.);
                }
            }
        }
        let _ = c.fill();
    }
    if s.grid || s.view.rulers {
        let [ox, oy] = cam.screen([0., 0.]);
        let spacing = cam.zoom * 2f64.powf((38. / cam.zoom).log2().round());
        if s.view.rulers {
            c.set_font_size(10.);
            let mut x = ox.rem_euclid(spacing * 2.);
            while x < w {
                label(c, x, 11., &format!("{:.0}", (x - ox) / cam.zoom), MUTED);
                x += spacing * 2.;
            }
            let mut y = oy.rem_euclid(spacing * 2.);
            while y < h {
                label(c, 3., y, &format!("{:.0}", (oy - y) / cam.zoom), MUTED);
                y += spacing * 2.;
            }
        }
        if s.grid {
            let mut x = ox.rem_euclid(spacing);
            color(c, 0x212832);
            while x < w {
                let u = x.floor() + 0.5;
                line(c, [u, 0.], [u, h]);
                x += spacing;
            }
            let mut y = oy.rem_euclid(spacing);
            while y < h {
                let u = y.floor() + 0.5;
                line(c, [0., u], [w, u]);
                y += spacing;
            }
            color(c, 0x324251);
            line(c, [ox, 0.], [ox, h]);
            line(c, [0., oy], [w, oy]);
        }
    }
    if let Some(id) = s.view.reference
        && let Some(art) = s.source().assets.iter().find(|a| a.id == id)
    {
        let [x, y] = s.view.reference_origin;
        let (a, b) = (art.width as f64 / 2., art.height as f64 / 2.);
        let reference = Pose {
            draws: vec![Draw {
                dark: [0.; 4],
                slot: SlotId::default(),
                attachment: AttachmentId::default(),
                asset: id,
                vertices: vec![
                    [x - a, y + b],
                    [x + a, y + b],
                    [x + a, y - b],
                    [x - a, y - b],
                ],
                uvs: vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
                indices: vec![0, 1, 2, 0, 2, 3],
                color: [1.; 4],
                blend: Blend::Normal,
                clips: vec![],
            }],
            ..Default::default()
        };
        paint(c, s, &reference, s.view.reference_alpha)?;
    }
    if !background.draws.is_empty() {
        paint(c, s, &background, 1.)?;
    }
    if !s.timing.ghost_front {
        ghosts(c, s)?;
    }
    s.limit_draws(&mut pose, false);
    paint(c, s, &pose, 1.)?;
    if s.timing.ghost_front {
        ghosts(c, s)?;
    }
    trails::draw(c, s, &pose);
    if matches!(s.tool, Tool::Mesh | Tool::Paint) {
        let rig = s.source().rig(s.rig)?;
        for d in &pose.draws {
            let Some(source) = crate::mesh::owner(rig, d.attachment) else {
                continue;
            };
            let Shape::Mesh { vertices, .. } = &source.shape else {
                continue;
            };
            let owner = rig
                .slots
                .iter()
                .find(|slot| slot.id == d.slot)
                .map(|slot| slot.bone);
            color(c, MINT);
            for tri in d.indices.as_chunks::<3>().0 {
                for i in 0..3 {
                    line(
                        c,
                        cam.screen(d.vertices[tri[i] as usize]),
                        cam.screen(d.vertices[tri[(i + 1) % 3] as usize]),
                    )
                }
            }
            for (i, (v, bind)) in d.vertices.iter().zip(vertices).enumerate() {
                let w = bind.weights.get(&s.bone).copied().unwrap_or(
                    if bind.weights.is_empty() && owner == Some(s.bone) {
                        1.
                    } else {
                        0.
                    },
                );
                let tint = if s.mesh_settings.selected(source.id, i) {
                    0x4ef8fc
                } else if s.tool == Tool::Paint {
                    (((60. + 195. * w) as u32) << 16) | 0x7500 | ((245. - 190. * w) as u32)
                } else {
                    GOLD
                };
                dot(c, cam.screen(*v), 4., tint);
            }
        }
        crate::constraints::overlay(c, s, &pose);
        if s.tool == Tool::Paint {
            color(c, TEXT);
            c.arc(s.cursor[0], s.cursor[1], s.radius, 0., TAU);
            let _ = c.stroke();
        }
    } else if s.bones {
        crate::constraints::overlay(c, s, &pose);
        for b in &s.source().rig(s.rig)?.bones {
            if s.view.hidden.contains(&b.id) || pose.inactive_bones.contains(&b.id) {
                continue;
            }
            let m = pose.world[&b.id];
            let p = cam.screen([m.x, m.y]);
            let q = cam.screen(m.point([b.length, 0.]));
            let selected = s.is_selected(b.id);
            let rgb = if s.view.locked.contains(&b.id) {
                MUTED
            } else if selected {
                MINT
            } else {
                TEXT
            };
            c.set_source_rgba(0.04, 0.08, 0.12, 0.67);
            c.set_line_width(if selected { 6. } else { 3.5 });
            line(c, p, q);
            color(c, rgb);
            c.set_line_width(if selected { 3. } else { 1.3 });
            line(c, p, q);
            dot(c, p, if selected { 6.5 } else { 4.5 }, 0x112030);
            dot(c, p, if selected { 4.7 } else { 2.9 }, rgb);
            if selected {
                dot(c, q, 4., MINT);
            }
        }
    }
    direct::overlay(c, s, &pose);
    if let Some(point) = s.shared_pivot() {
        let [x, y] = cam.screen(point);
        if s.tool == Tool::Rotate {
            let radius = crate::workspace::pivot::RADIUS * s.view.direct.size();
            c.set_line_width(2.);
            color(c, MINT);
            c.arc(x, y, radius, 0., TAU);
            let _ = c.stroke();
            dot(c, [x + radius, y], 5., GOLD);
        }
        dot(c, [x, y], 8., 0x111926);
        color(c, GOLD);
        c.set_line_width(2.);
        line(c, [x - 6., y], [x + 6., y]);
        line(c, [x, y - 6.], [x, y + 6.]);
    }
    if let Some(handles) = s.handles(&pose) {
        c.set_font_size(12.);
        c.set_line_width(2.);
        let size = handles.size;
        for (i, [x, y]) in handles.ends.into_iter().enumerate() {
            let rgb = [GOLD, MINT][i];
            color(c, rgb);
            line(c, handles.pivot, [x, y]);
            dot(c, [x, y], 9. * size, 0x111926);
            color(c, rgb);
            if s.tool == Tool::Scale {
                c.rectangle(x - 5. * size, y - 5. * size, 10. * size, 10. * size);
                let _ = c.fill();
            } else {
                dot(c, [x, y], 5. * size, rgb);
            }
            label(c, x + 10. * size, y + 4., ["X", "Y"][i], rgb);
        }
    }
    if let Some((a, b)) = s.view.marquee {
        rectangle(c, a, b)
    }
    c.set_font_size(12.);
    label(
        c,
        16.,
        23.,
        &format!("{}    /    {}", s.rig().name, s.bone().name),
        TEXT,
    );
    label(
        c,
        16.,
        h - 15.,
        &format!(
            "{:.0}%     •     {:.1}, {:.1} px     •     {}",
            cam.zoom * 100.,
            cam.center[0],
            cam.center[1],
            crate::renderer::name()
        ),
        MUTED,
    );
    if s.layer.is_some() {
        label(c, w - 145., 23., "LAYER PREVIEW", GOLD);
    }
    Ok(())
}

mod time;
pub use time::{scrub, start_scrub, timeline};
fn rectangle(c: &Context, a: Point, b: Point) {
    c.rectangle(a[0], a[1], b[0] - a[0], b[1] - a[1]);
    c.set_source_rgba(0.3, 0.9, 0.8, 0.14);
    let _ = c.fill_preserve();
    color(c, MINT);
    c.set_line_width(1.);
    let _ = c.stroke();
}
fn ghosts(c: &Context, s: &State) -> Result<()> {
    if !s.ghosts || s.view.no_art {
        return Ok(());
    }
    let Some(clip) = s.clip() else { return Ok(()) };
    let t = &s.timing;
    if s.view.trails.compare && s.preview.is_some() {
        let mut committed = s.pose_from(s.doc.project(), s.tick)?;
        s.limit_draws(&mut committed, true);
        paint_with_style(
            c,
            s,
            &committed,
            t.ghost_alpha,
            Some((s.view.trails.style, [255, 180, 100])),
        )?;
    }
    let (start, end) = t.playback(clip.duration);
    if start == end {
        return Ok(());
    }
    let step = t.ghost_step as i64;
    let times = if t.ghost_keys {
        let mut v: Vec<_> = clip
            .tracks
            .iter()
            .filter(|track| s.visible_track(track))
            .flat_map(|track| track.keys.iter().map(|k| k.tick))
            .filter(|&x| x >= start && x <= end)
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    } else {
        vec![]
    };
    for (direction, n) in [(-1i64, t.ghost_before), (1, t.ghost_after)] {
        for i in (1..=n).rev() {
            let k = i as i64 * direction;
            let mut at = if t.ghost_keys {
                if times.is_empty() {
                    continue;
                }
                let index = if direction > 0 {
                    times.partition_point(|x| *x <= s.tick) as i64 - 1 + k * step
                } else {
                    times.partition_point(|x| *x < s.tick) as i64 + k * step
                };
                let index = if t.ghost_wrap {
                    index.rem_euclid(times.len() as i64)
                } else {
                    index
                };
                let Some(&at) = times.get(index as usize) else {
                    continue;
                };
                at
            } else if t.ghost_anchor {
                let frame = t.rate.frames(s.tick) / step as f64;
                t.rate.ticks(
                    ((if direction > 0 {
                        frame.floor()
                    } else {
                        frame.ceil()
                    }) + k as f64)
                        * step as f64,
                )
            } else {
                s.tick + t.rate.ticks((k * step) as f64)
            };
            if at < start || at > end {
                if !t.ghost_wrap {
                    continue;
                }
                at = start + (at - start).rem_euclid(end - start);
            }
            if at == s.tick {
                continue;
            }
            let mut pose = s.pose_from(s.doc.project(), at)?;
            s.limit_draws(&mut pose, true);
            for d in &mut pose.draws {
                if t.ghost_tint {
                    let rgb = if direction < 0 {
                        [1., 0.46, 0.41]
                    } else {
                        [0.38, 0.92, 1.]
                    };
                    for (v, factor) in d.color.iter_mut().zip(rgb) {
                        *v *= factor;
                    }
                }
                for p in d.vertices.iter_mut().chain(d.clips.iter_mut().flatten()) {
                    p[0] += k as f64 * t.ghost_offset[0];
                    p[1] += k as f64 * t.ghost_offset[1];
                }
            }
            let rgb = if !t.ghost_tint {
                [226, 231, 241]
            } else if direction < 0 {
                [255, 117, 105]
            } else {
                [97, 235, 255]
            };
            paint_with_style(
                c,
                s,
                &pose,
                t.ghost_alpha / i as f64,
                Some((s.view.trails.style, rgb)),
            )?;
        }
    }
    Ok(())
}
