//! Editor overlays. Cache only sampled world points, never player or renderer state.
use super::*;
use crate::{
    Shared,
    panels::{choice, field, row, title},
    timing::{Rate, toggle},
};
use gtk::prelude::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};

const BONES: usize = 8;
const VERTICES: usize = 64;
const PER_PAINT: usize = 4;

#[derive(Default, Clone, Copy, PartialEq)]
pub(super) enum Style {
    #[default]
    Image,
    Solid,
    Outline,
}
impl Style {
    // Use rendered coverage so cutouts, deforms and clip masks keep their shape.
    pub(super) fn apply(self, rgba: &mut [u8], w: usize, rgb: [u8; 3]) {
        if self == Self::Image {
            return;
        }
        let alpha = (self == Self::Outline).then(|| {
            rgba.as_chunks::<4>()
                .0
                .iter()
                .map(|p| p[3])
                .collect::<Vec<_>>()
        });
        for (i, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if px[3] == 0 {
                continue;
            }
            px[..3].copy_from_slice(&rgb);
            if let Some(a) = &alpha {
                let inner = if i < w || i + w >= a.len() || i % w == 0 || i % w == w - 1 {
                    0
                } else {
                    a[i - 1].min(a[i + 1]).min(a[i - w]).min(a[i + w])
                };
                px[3] = px[3].saturating_sub(inner);
            }
        }
    }
}

pub struct Settings {
    pub(super) style: Style,
    pub(super) compare: bool,
    paths: bool,
    velocity: bool,
    tips: bool,
    vertices: bool,
    radius: i64,
    step: i64,
    threshold: f64,
    signature: Option<Signature>,
    samples: BTreeMap<i64, Sample>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            style: Style::Image,
            compare: false,
            paths: false,
            velocity: false,
            tips: true,
            vertices: false,
            radius: 8,
            step: 1,
            threshold: 1.,
            signature: None,
            samples: BTreeMap::new(),
        }
    }
}
pub fn controls(panel: &gtk::Box, st: &Shared, s: &State) {
    let t = &s.view.trails;
    title(panel, "GHOST STYLE");
    choice(
        panel,
        st,
        "Ghost style",
        &[
            "Images".into(),
            "Solid silhouettes".into(),
            "Outlines".into(),
        ],
        t.style as usize,
        |s, i| {
            s.view.trails.style = [Style::Image, Style::Solid, Style::Outline][i];
            s.ghosts = true;
            s.refresh();
            Ok(())
        },
    );
    toggle(panel, st, "Compare keyed pose", t.compare, |s| {
        s.view.trails.compare ^= true;
        s.ghosts |= s.view.trails.compare;
    });
    title(panel, "SELECTION MOTION");
    let line = row();
    toggle(&line, st, "Trails", t.paths, |s| {
        s.view.trails.paths ^= true
    });
    toggle(&line, st, "Velocity", t.velocity, |s| {
        s.view.trails.velocity ^= true
    });
    panel.append(&line);
    if !t.paths && !t.velocity {
        return;
    }
    let line = row();
    toggle(&line, st, "Use tips", t.tips, |s| {
        s.view.trails.tips ^= true
    });
    if t.velocity {
        toggle(&line, st, "Vertices", t.vertices, |s| {
            s.view.trails.vertices ^= true
        });
    }
    panel.append(&line);
    if t.paths {
        field(panel, st, "Per side", &t.radius.to_string(), |s, v| {
            s.view.trails.radius = v
                .parse()
                .ok()
                .filter(|x| (1..=24).contains(x))
                .ok_or("Use 1 to 24 samples per side")?;
            s.redraw = true;
            Ok(())
        });
    }
    field(panel, st, "Step (fr)", &t.step.to_string(), |s, v| {
        s.view.trails.step = v
            .parse()
            .ok()
            .filter(|x| (1..=120).contains(x))
            .ok_or("Use 1 to 120 frames")?;
        s.redraw = true;
        Ok(())
    });
    if t.velocity {
        field(panel, st, "Min px/s", &t.threshold.to_string(), |s, v| {
            s.view.trails.threshold = v
                .parse::<f64>()
                .ok()
                .filter(|x| x.is_finite() && *x >= 0.)
                .ok_or("Enter a nonnegative speed")?;
            s.redraw = true;
            Ok(())
        });
    }
}

#[derive(PartialEq)]
struct Signature {
    revision: u64,
    rig: RigId,
    clip: ClipId,
    layer: Option<ClipId>,
    alpha: f64,
    skins: Vec<SkinId>,
    bones: Vec<(BoneId, f64)>,
    vertices: bool,
}
#[derive(PartialEq, Eq, PartialOrd, Ord, Clone, Copy)]
enum TrackPoint {
    Bone(BoneId),
    Vertex(SlotId, AttachmentId, usize, usize),
}
type Sample = BTreeMap<TrackPoint, Point>;
impl Signature {
    fn points(&self, pose: &Pose, slots: &BTreeSet<SlotId>) -> Sample {
        let mut result = Sample::new();
        for &(id, len) in &self.bones {
            if let Some(m) = pose.world.get(&id)
                && !pose.inactive_bones.contains(&id)
            {
                result.insert(TrackPoint::Bone(id), m.point([len, 0.]));
            }
        }
        if self.vertices {
            let mut left = VERTICES;
            for d in pose.draws.iter().filter(|d| slots.contains(&d.slot)) {
                let n = d.vertices.len();
                for (i, &p) in d.vertices.iter().enumerate().take(left) {
                    result.insert(TrackPoint::Vertex(d.slot, d.attachment, n, i), p);
                    left -= 1;
                }
                if left == 0 {
                    break;
                }
            }
        }
        result
    }
}

// Anchor to the absolute grid so panning, scrubbing, and nearby frames share samples.
fn grid(rate: Rate, tick: i64, range: (i64, i64), step: i64, radius: i64) -> Vec<i64> {
    let base = (rate.frames(tick) / step as f64).round();
    let center = rate.ticks(base * step as f64);
    // Between grid ticks, count the rounded center against its own side.
    let lo = -radius + i64::from(center < tick);
    let hi = radius - i64::from(center > tick);
    let mut times = (lo..=hi)
        .map(|i| {
            rate.ticks((base + i as f64) * step as f64)
                .clamp(range.0, range.1)
        })
        .collect::<Vec<_>>();
    times.dedup();
    times
}

pub(super) fn draw(c: &Context, s: &mut State, pose: &Pose) {
    let t = &s.view.trails;
    if !(t.paths || t.velocity) || s.preview.is_some() || !s.staged.is_empty() {
        return;
    }
    let Some(clip) = s.clip() else {
        return;
    };
    let range = s.timing.playback(clip.duration);
    if range.0 >= range.1 || !(range.0..=range.1).contains(&s.tick) {
        return;
    }
    let bones = std::iter::once(s.bone)
        .chain(s.view.extra.iter().copied())
        .filter(|id| !s.view.hidden.contains(id) && !pose.inactive_bones.contains(id))
        .take(BONES)
        .filter_map(|id| s.rig().bone(id).ok())
        .map(|b| (b.id, if t.tips { b.length } else { 0. }))
        .collect::<Vec<_>>();
    if bones.is_empty() {
        return;
    }
    let key = Signature {
        revision: s.doc.revision(),
        rig: s.rig,
        clip: clip.id,
        layer: s.layer,
        alpha: s.alpha,
        skins: s.active_skins(),
        bones,
        vertices: t.velocity && t.vertices && !s.view.no_art,
    };
    let mut slots = BTreeSet::new();
    if key.vertices {
        slots.extend(
            s.rig()
                .slots
                .iter()
                .filter(|slot| key.bones.iter().any(|b| b.0 == slot.bone))
                .map(|slot| slot.id),
        );
    }
    let times = grid(
        s.timing.rate,
        s.tick,
        range,
        t.step,
        if t.paths { t.radius } else { 1 },
    );
    let current = key.points(pose, &slots);
    let mut cache = std::mem::take(&mut s.view.trails.samples);
    if s.view.trails.signature.as_ref() != Some(&key) {
        cache.clear();
    }
    cache.retain(|t, _| times.binary_search(t).is_ok());
    if times.binary_search(&s.tick).is_ok() {
        cache.insert(s.tick, current.clone());
    }
    let mut pending = times
        .iter()
        .copied()
        .filter(|at| !cache.contains_key(at))
        .collect::<Vec<_>>();
    pending.sort_by_key(|at| s.tick.abs_diff(*at));
    let start = Instant::now();
    for (i, at) in pending.into_iter().enumerate() {
        if i >= PER_PAINT || i > 0 && start.elapsed() >= Duration::from_millis(4) {
            s.redraw = true;
            break;
        }
        let points = s
            .pose(at)
            .map(|p| key.points(&p, &slots))
            .unwrap_or_default();
        cache.insert(at, points);
    }
    let _ = c.save();
    c.set_line_width(1.5);
    let t = &s.view.trails;
    let screen = |p| s.camera.screen(p);
    let previous = times
        .iter()
        .rev()
        .find(|&&at| at < s.tick)
        .copied()
        .unwrap_or(s.tick);
    let next = times
        .iter()
        .find(|&&at| at > s.tick)
        .copied()
        .unwrap_or(s.tick);
    for (&id, &p) in &current {
        let get = |at: i64| {
            if at == s.tick {
                Some(p)
            } else {
                cache.get(&at)?.get(&id).copied()
            }
        };
        if t.paths && matches!(id, TrackPoint::Bone(_)) {
            for (future, rgb) in [(false, 0xff7569), (true, 0x61ebff)] {
                let mut last = screen(p);
                for i in 0..times.len() {
                    let at = if future {
                        times[i]
                    } else {
                        times[times.len() - 1 - i]
                    };
                    if at == s.tick || (at > s.tick) != future {
                        continue;
                    }
                    let Some(pt) = get(at) else {
                        break;
                    };
                    let target = screen(pt);
                    color(c, rgb);
                    line(c, last, target);
                    dot(c, target, 2.3, rgb);
                    last = target;
                }
            }
        }
        if t.velocity
            && let (Some(a), Some(b)) = (get(previous), get(next))
            && let Some(v) = velocity(a, b, next - previous, t.threshold)
        {
            arrow(
                c,
                screen(p),
                screen([p[0] + v[0] * 0.1, p[1] + v[1] * 0.1]),
                if matches!(id, TrackPoint::Bone(_)) {
                    GOLD
                } else {
                    0xc6a0ff
                },
            );
        }
    }
    let _ = c.restore();
    s.view.trails.signature = Some(key);
    s.view.trails.samples = cache;
}

fn velocity(a: Point, b: Point, dt: i64, min: f64) -> Option<Point> {
    if dt <= 0 {
        return None;
    }
    let scale = TICKS_PER_SECOND as f64 / dt as f64;
    let v = [(b[0] - a[0]) * scale, (b[1] - a[1]) * scale];
    let speed = v[0].hypot(v[1]);
    (speed.is_finite() && speed > 0. && speed >= min).then_some(v)
}
fn arrow(c: &Context, p: Point, q: Point, rgb: u32) {
    let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
    let d = dx.hypot(dy);
    if d < 0.01 || !d.is_finite() {
        return;
    }
    let (x, y) = (dx / d, dy / d);
    let len = d.clamp(6., 120.);
    let end = [p[0] + x * len, p[1] + y * len];
    color(c, rgb);
    line(c, p, end);
    for sign in [-1., 1.] {
        line(
            c,
            end,
            [
                end[0] - 5. * x + sign * 3. * y,
                end[1] - 5. * y - sign * 3. * x,
            ],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grid_and_threshold_use_actual_tick_spacing() {
        let rate = Rate(24_000, 1001);
        let t = rate.ticks(5.);
        assert_eq!(
            grid(rate, t + 1, (0, rate.ticks(15.)), 1, 1),
            vec![t, rate.ticks(6.)]
        );
        assert_eq!(grid(rate, t, (t - 2, t + 9), 1, 24), vec![t - 2, t, t + 9]);
        assert_eq!(grid(rate, t, (t, t), 3, 24), vec![t]);
        assert_eq!(
            grid(rate, rate.ticks(76.), (0, rate.ticks(150.)), 2, 24).len(),
            49
        );
        assert_eq!(
            velocity([0., 2.], [3., 6.], TICKS_PER_SECOND / 2, 10.),
            Some([6., 8.])
        );
        assert_eq!(
            velocity([0., 2.], [3., 6.], TICKS_PER_SECOND / 2, 10.1),
            None
        );
        assert_eq!(velocity([0.; 2], [1.; 2], 0, 0.), None);
    }
    #[test]
    fn outlines_use_coverage_and_keep_cutouts() {
        let mut data = [255u8; 5 * 5 * 4];
        data[(2 * 5 + 2) * 4 + 3] = 0;
        Style::Solid.apply(&mut data, 5, [2, 9, 8]);
        assert_eq!(data[0..4], [2, 9, 8, 255]);
        Style::Outline.apply(&mut data, 5, [1, 2, 3]);
        assert_eq!(data[0..4], [1, 2, 3, 255]);
        assert_eq!(data[(5 + 1) * 4 + 3], 0);
        assert_eq!(data[(5 + 2) * 4 + 3], 255);
        assert_eq!(data[(2 * 5 + 2) * 4 + 3], 0);
    }
    #[test]
    fn bounded_cache_tracks_revision_without_advancing_or_mutating_pose() -> Result<()> {
        let mut s = State::new(luma_document::demo(), 0, None)?;
        s.view.trails = Settings {
            paths: true,
            velocity: true,
            vertices: true,
            radius: 24,
            ..Default::default()
        };
        s.view.extra = s
            .rig()
            .bones
            .iter()
            .filter(|b| b.id != s.bone)
            .map(|b| b.id)
            .collect();
        let tick = s.clip().unwrap().duration / 2;
        s.tick = tick;
        s.playing = true;
        let pose = s.pose(tick)?;
        s.camera = luma_io::Camera::fit(&pose, 480, 360);
        let mut surface = ImageSurface::create(Format::ARgb32, 480, 360).unwrap();
        let c = Context::new(&surface).unwrap();
        let mut passes = 0;
        let start = Instant::now();
        loop {
            s.redraw = false;
            let before = s.view.trails.samples.len();
            draw(&c, &mut s, &pose);
            let after = s.view.trails.samples.len();
            assert!(after <= 49 && after <= before + PER_PAINT + usize::from(passes == 0));
            passes += 1;
            assert!(passes <= 49);
            if !s.redraw {
                break;
            }
        }
        eprintln!(
            "{} samples, {passes} paints to fill, {:?} total",
            s.view.trails.samples.len(),
            start.elapsed()
        );
        assert!(s.view.trails.samples.len() > PER_PAINT);
        assert!(
            s.view
                .trails
                .samples
                .values()
                .all(|sample| sample.len() <= BONES + VERTICES)
        );
        assert!(
            s.view
                .trails
                .samples
                .values()
                .any(|sample| sample.keys().any(|k| matches!(k, TrackPoint::Vertex(..))))
        );
        s.camera.zoom *= 1.5;
        draw(&c, &mut s, &pose);
        assert!(!s.redraw && !s.doc.dirty() && s.playing);
        assert_eq!(s.tick, tick);
        assert_eq!(s.pose(tick)?, pose);
        s.change(&[(Channel::Rotation, 47.)], true, true)?;
        let preview = s.preview.clone();
        let posed = s.pose(tick)?;
        draw(&c, &mut s, &posed);
        assert_eq!(s.preview, preview);
        assert!(preview.is_some());
        s.ghosts = true;
        s.timing.ghost_before = 0;
        s.timing.ghost_after = 0;
        s.view.trails.compare = true;
        s.view.trails.style = Style::Outline;
        ghosts(&c, &s)?;
        assert_eq!(s.preview, preview);
        assert_eq!(s.pose_from(s.doc.project(), tick)?, pose);
        s.cancel();
        s.change(&[(Channel::Rotation, 47.)], false, true)?;
        let edited = s.pose(tick)?;
        draw(&c, &mut s, &edited);
        assert_eq!(
            s.view.trails.signature.as_ref().unwrap().revision,
            s.doc.revision()
        );
        assert!(s.view.trails.samples.len() <= PER_PAINT + 1);
        drop(c);
        assert!(surface.data().unwrap().iter().any(|&v| v != 0));
        Ok(())
    }
}
