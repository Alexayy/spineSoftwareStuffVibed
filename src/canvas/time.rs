use super::*;
use crate::timing::{Handle, OverviewDrag};
use gtk::gdk::ModifierType;
use luma_document::{Command, timeline::Edit};
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
struct Axis {
    a: i64,
    b: i64,
    width: f64,
}
impl Axis {
    fn new(s: &State, w: f64, duration: i64) -> Self {
        let (a, b) = s.timing.window(duration);
        Self {
            a,
            b,
            width: (w - LEFT - 18.).max(1.),
        }
    }
    fn x(self, t: i64) -> f64 {
        LEFT + self.width * (t - self.a) as f64 / (self.b - self.a) as f64
    }
    fn t(self, x: f64) -> i64 {
        self.a
            + ((x - LEFT).clamp(0., self.width) / self.width * (self.b - self.a) as f64).round()
                as i64
    }
    fn keys(self, t: &Track) -> &[Key] {
        crate::timing::in_span(&t.keys, self.a, self.b, |k| k.tick)
    }
}

const NAV_HEIGHT: i32 = 20;

// Keep the graph's value axis and the waveform lane independent of the
// navigator. Reuse the same reduced height for paint, hit tests and drags.
fn content_height(s: &State, c: &Clip, w: i32, h: i32) -> i32 {
    if !s.graph && c.duration > 1 && w >= 256 && h >= 110 {
        h - NAV_HEIGHT
    } else {
        h
    }
}
fn overview_axis(w: i32, end: i64) -> Axis {
    Axis {
        a: 0,
        b: end.max(1),
        width: (w as f64 - LEFT - 18.).max(1.),
    }
}
fn draw_overview(c: &Context, s: &State, clip: &Clip, width: i32, top: f64) {
    let axis = overview_axis(width, clip.duration);
    let (a, b) = s.timing.window(clip.duration);
    let (x0, x1) = (axis.x(a), axis.x(b));
    color(c, 0x141a24);
    c.rectangle(0., top, width as f64, NAV_HEIGHT as f64);
    let _ = c.fill();
    label(c, 12., top + 14., "Fit all", MINT);
    label(c, 58., top + 14., "Shift-drag zoom", MUTED);
    color(c, 0x293346);
    c.rectangle(LEFT, top + 3., axis.width, 14.);
    let _ = c.fill();
    color(c, 0x346461);
    c.rectangle(x0, top + 3., (x1 - x0).max(1.), 14.);
    let _ = c.fill();
    if let Some((start, end)) = s.timing.range {
        color(c, 0x68bab1);
        c.rectangle(
            axis.x(start),
            top + 3.,
            (axis.x(end) - axis.x(start)).max(1.),
            2.,
        );
        let _ = c.fill();
    }
    if let Some(t) = clip.tracks.iter().find(|t| t.target == s.active_target()) {
        color(c, 0x9caec0);
        // Skip the rest of a dense pixel column with one binary search.
        let mut keys = t.keys.as_slice();
        while let Some((k, rest)) = keys.split_first() {
            let x = axis.x(k.tick).floor();
            c.rectangle(x, top + 7., 1., 6.);
            let next = axis.t(x + 2.);
            keys = &rest[rest.partition_point(|k| k.tick < next)..];
        }
        let _ = c.fill();
    }
    color(c, MINT);
    for x in [x0, x1] {
        c.rectangle(x - 1.5, top + 3., 3., 14.);
    }
    let _ = c.fill();
    color(c, GOLD);
    c.rectangle(axis.x(s.tick) - 1., top + 1., 2., 18.);
    let _ = c.fill();
}

fn start_overview(s: &mut State, width: i32, end: i64, x: f64, y: f64, mods: ModifierType) {
    let axis = overview_axis(width, end);
    let (a, b) = s.timing.window(end);
    let (left, right) = (axis.x(a), axis.x(b));
    let anchor = axis.t(x);
    s.redraw = true;
    if x < LEFT - 6. {
        if x < 54. {
            s.timing.view = None;
        }
        return;
    }
    let drag = if mods.contains(ModifierType::SHIFT_MASK) {
        OverviewDrag::Zoom {
            anchor,
            original: (a, b),
        }
    } else if right - left >= 16. && (x - left).abs() <= 5. {
        OverviewDrag::Left {
            end: b,
            offset: a - anchor,
        }
    } else if right - left >= 16. && (x - right).abs() <= 5. {
        OverviewDrag::Right {
            start: a,
            offset: b - anchor,
        }
    } else if a == 0 && b == end {
        OverviewDrag::Zoom {
            anchor,
            original: (a, b),
        }
    } else {
        let len = b - a;
        let start = if x < left - 4. || x > right + 4. {
            (anchor - len / 2).clamp(0, end - len)
        } else {
            a
        };
        let original = (start, start + len);
        s.timing.view = Some(original);
        OverviewDrag::Pan { anchor, original }
    };
    s.timing.overview = Some(drag);
    s.input = Some(TimelineDrag {
        start: [x, y],
        key: None,
        range: None,
    });
}
fn move_overview(
    s: &mut State,
    drag: OverviewDrag,
    width: i32,
    end: i64,
    x: f64,
    dx: f64,
    done: bool,
) {
    let tick = overview_axis(width, end).t(x);
    let view = match drag {
        OverviewDrag::Zoom { anchor, original } => {
            if dx.abs() < 3. || tick == anchor {
                original
            } else {
                (tick.min(anchor), tick.max(anchor))
            }
        }
        OverviewDrag::Pan {
            anchor,
            original: (a, b),
        } => {
            let start = (a + tick - anchor).clamp(0, end - (b - a));
            (start, start + (b - a))
        }
        OverviewDrag::Left { end, offset } => ((tick + offset).clamp(0, end - 1), end),
        OverviewDrag::Right { start, offset } => (start, (tick + offset).clamp(start + 1, end)),
    };
    s.timing.view = (view != (0, end)).then_some(view);
    s.redraw = true;
    if done {
        s.input = None;
        s.timing.overview = None;
    }
}

const WAVE_HEIGHT: f64 = 31.;
fn plot_height(c: &Clip, height: i32) -> f64 {
    let h = height as f64;
    if h > 85. && c.events.iter().any(|e| e.audio.is_some()) {
        h - WAVE_HEIGHT
    } else {
        h
    }
}
fn value_range(s: &State, t: &Track) -> (f64, f64) {
    let (mut lo, mut hi) = (0f64, 0f64);
    for k in &t.keys {
        if let Some(v) = k.value.component(s.timing.component) {
            lo = lo.min(v);
            hi = hi.max(v);
        }
    }
    let size = (hi - lo).max(0.01);
    let mid = (hi + lo) * 0.5 + size * s.timing.value_offset;
    let r = size * 0.5 / s.timing.value_zoom;
    (mid - r, mid + r)
}
fn height_scale(h: f64, (lo, hi): (f64, f64)) -> f64 {
    (h - TOP - 32.).max(1.) / (hi - lo).max(1e-9)
}
fn y(h: f64, range: (f64, f64), v: f64) -> f64 {
    h - 15. - (v - range.0) * height_scale(h, range)
}
fn bounds(s: &State, t: &Track) -> (f64, f64) {
    s.timing
        .handle
        .map(|g| g.bounds)
        .or_else(|| s.input.and_then(|d| d.range))
        .unwrap_or_else(|| value_range(s, t))
}

fn controls(
    pair: &[Key],
    component: usize,
    axis: Axis,
    h: f64,
    range: (f64, f64),
) -> Option<[Point; 4]> {
    let (a, b) = (&pair[0], &pair[1]);
    let (u, v) = (a.value.component(component)?, b.value.component(component)?);
    let Curve::Bezier { outgoing, incoming } = a.curve_for(component) else {
        return None;
    };
    let (x0, x1) = (axis.x(a.tick), axis.x(b.tick));
    let p = |[dx, dy]: Point| [x0 + dx * (x1 - x0), y(h, range, u + dy * (v - u))];
    Some([p([0., 0.]), p(outgoing), p(incoming), p([1., 1.])])
}
fn draw_graph(c: &Context, s: &State, clip: &Clip, axis: Axis, h: f64) {
    let Some(track) = clip.tracks.iter().find(|t| t.target == s.active_target()) else {
        label(
            c,
            LEFT + 10.,
            TOP + 23.,
            "Insert a key to begin this curve.",
            MUTED,
        );
        return;
    };
    if track
        .keys
        .first()
        .is_some_and(|k| k.value.component_count() == 0)
    {
        label(
            c,
            LEFT + 10.,
            TOP + 23.,
            "Discrete channel. Use the dope sheet to move keys.",
            MUTED,
        );
        return;
    }
    let range = bounds(s, track);
    let component = s.timing.component;
    let name = |index: usize| match track.target {
        Target::Tint { .. } | Target::Dark { .. } => {
            ["Red", "Green", "Blue", "Alpha"][index].into()
        }
        Target::Deform { .. } => format!(
            "{} {}",
            index / 2 + 1,
            if index.is_multiple_of(2) { "X" } else { "Y" }
        ),
        Target::Mix { .. } => "Mix".into(),
        Target::Parameter { parameter, .. } => format!("{parameter:?}").chars().take(11).collect(),
        _ => format!("{:?}", s.channel),
    };
    label(c, 12., TOP + 19., &name(component), MINT);
    label(c, 94., TOP + 19., &format!("{:.2}", range.1), MUTED);
    label(c, 94., h - 12., &format!("{:.2}", range.0), MUTED);
    let stroke = |t: &Track, index: usize, rgb: u32| {
        let _ = c.save();
        c.rectangle(LEFT - 6., TOP, axis.width + 14., h - TOP);
        c.clip();
        let mut last = None;
        let samples = axis.width.clamp(1., 4096.) as i64;
        for i in 0..=samples {
            let tick = axis.a + i * (axis.b - axis.a) / samples;
            if let Some(v) = t.sample_component(tick, index) {
                let p = [axis.x(tick), y(h, range, v)];
                if let Some(a) = last {
                    color(c, rgb);
                    line(c, a, p)
                }
                last = Some(p);
            }
        }
        let _ = c.restore();
    };
    if s.timing.overlay && s.timing.focus.is_some() {
        let group = if matches!(track.target, Target::Deform { .. }) {
            component / 2 * 2..component / 2 * 2 + 2
        } else if matches!(track.target, Target::Tint { .. } | Target::Dark { .. }) {
            0..4
        } else {
            0..0
        };
        for (i, n) in group.filter(|&n| n != component).enumerate() {
            let rgb = [0xff9773, 0x7eb3ff, 0xc6a4f4][i];
            label(c, 12., TOP + 36. + i as f64 * 14., &name(n), rgb);
            stroke(track, n, rgb);
        }
    } else if s.timing.overlay {
        let mut i = 0;
        for t in &clip.tracks {
            if let Target::Bone { bone, channel } = t.target
                && bone == s.bone
                && channel != s.channel
            {
                let rgb = [0xff9773, 0x7eb3ff, 0xc6a4f4, 0xe39cc2, 0x99ca66, 0xedce77][i % 6];
                label(
                    c,
                    12.,
                    TOP + 36. + i as f64 * 14.,
                    &format!("{channel:?}"),
                    rgb,
                );
                stroke(t, 0, rgb);
                i += 1;
            }
        }
    }
    c.set_line_width(1.6);
    stroke(track, component, MINT);
    let _ = c.save();
    c.rectangle(LEFT - 6., TOP, axis.width + 14., h - TOP);
    c.clip();
    c.set_line_width(1.);
    for pair in track.keys.windows(2) {
        if pair[0].tick > axis.b || pair[1].tick < axis.a {
            continue;
        }
        if let Some([a, b, d, e]) = controls(pair, component, axis, h, range) {
            color(c, 0x77869b);
            line(c, a, b);
            line(c, d, e);
            dot(c, b, 3.3, 0xffbe80);
            dot(c, d, 3.3, 0xffbe80);
        }
    }
    for k in axis.keys(track) {
        if let Some(v) = k.value.component(s.timing.component) {
            let selected = k.tick == s.tick || s.timing.selection.contains(&k.id);
            dot(
                c,
                [axis.x(k.tick), y(h, range, v)],
                4.5,
                if selected { GOLD } else { MINT },
            );
        }
    }
    let _ = c.restore();
}
pub fn timeline(c: &Context, s: &State, width: i32, height: i32) {
    let w = width as f64;
    color(c, 0x1c222d);
    let _ = c.paint();
    c.set_font_size(11.);
    let Some(clip) = s
        .clip
        .and_then(|id| s.source().rig(s.rig).ok()?.clip(id).ok())
    else {
        label(
            c,
            18.,
            40.,
            "Setup pose     /     Select an animation or create one to start keying.",
            MUTED,
        );
        return;
    };
    let full_height = height;
    let height = content_height(s, clip, width, full_height);
    let h = height as f64;
    let axis = Axis::new(s, w, clip.duration);
    let rate = s.timing.rate;
    let step = [
        1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1800, 3600, 18000, 90000, 360000, 900000, 3600000,
        9000000, 24000000,
    ]
    .into_iter()
    .find(|&n| axis.x(rate.ticks(n as f64)) - axis.x(0) >= if s.timing.seconds { 60. } else { 40. })
    .unwrap_or(i64::MAX);
    let head = if s.graph {
        "CURVE    /   VALUES".into()
    } else {
        format!("CHANNELS    /    {} FPS", rate.label())
    };
    label(c, 12., 18., &head, MUTED);
    if let Some((a, b)) = s.timing.range {
        color(c, 0x285451);
        let left = axis.x(a).max(LEFT);
        let right = axis.x(b).min(w);
        if right > left {
            c.rectangle(left, 0., right - left, 4.);
            let _ = c.fill();
        }
    }
    let start = rate.frames(axis.a).ceil() as i64;
    let end = rate.frames(axis.b).floor() as i64;
    for i in (start.max(0).div_euclid(step) * step..=end).step_by(step as usize) {
        let tick = rate.ticks(i as f64);
        let x = axis.x(tick);
        if x < LEFT {
            continue;
        }
        color(c, 0x303948);
        line(c, [x, TOP], [x, h]);
        let txt = if s.timing.seconds {
            format!("{:.3}s", tick as f64 / TICKS_PER_SECOND as f64)
        } else {
            i.to_string()
        };
        label(c, x - 3., 18., &txt, MUTED);
    }
    for e in crate::timing::in_span(&clip.events, axis.a, axis.b, |e| e.tick) {
        dot(
            c,
            [axis.x(e.tick), 23.],
            if s.timing.selection.contains(&e.id) {
                5.
            } else {
                3.
            },
            GOLD,
        );
    }
    let plot = plot_height(clip, height);
    let _ = c.save();
    c.rectangle(0., TOP, w, plot - TOP);
    c.clip();
    if s.graph {
        draw_graph(c, s, clip, axis, plot)
    } else {
        for (i, t) in clip
            .tracks
            .iter()
            .filter(|t| s.visible_track(t))
            .skip(s.offset)
            .take(((plot - TOP) / ROW).ceil() as usize)
            .enumerate()
        {
            let a = TOP + i as f64 * ROW;
            let selected = t.target == s.active_target();
            if selected {
                color(c, 0x25413f);
                c.rectangle(0., a, w, ROW);
                let _ = c.fill();
            }
            color(c, 0x2d3541);
            line(c, [0., a], [w, a]);
            label(
                c,
                12.,
                a + 16.,
                &crate::timing::track_name(s.rig(), t)
                    .chars()
                    .take(21)
                    .collect::<String>(),
                if selected { MINT } else { TEXT },
            );
            let mut last = -1.;
            for k in axis.keys(t) {
                let u = axis.x(k.tick);
                let chosen = s.selected_key == Some(k.id) || s.timing.selection.contains(&k.id);
                if u - last < 1. && !chosen {
                    continue;
                }
                last = u;
                let v = a + ROW * 0.5;
                color(
                    c,
                    if chosen {
                        GOLD
                    } else if selected {
                        MINT
                    } else {
                        0x9eabc1
                    },
                );
                c.move_to(u, v - 5.);
                c.line_to(u + 5., v);
                c.line_to(u, v + 5.);
                c.line_to(u - 5., v);
                let _ = c.fill();
            }
        }
    }
    let _ = c.restore();
    let waveforms = clip
        .events
        .iter()
        .filter_map(|e| e.audio.as_ref().map(|a| (e.tick, a)))
        .filter(|(start, a)| *start <= axis.b && *start + a.frames as i64 * 5 / 2 >= axis.a)
        .take(64);
    if plot < h {
        color(c, 0x16212c);
        c.rectangle(0., plot, w, WAVE_HEIGHT);
        let _ = c.fill();
        label(c, 12., h - 11., "EVENT AUDIO", MINT);
        let _ = c.save();
        c.rectangle(LEFT, plot, w - LEFT, WAVE_HEIGHT);
        c.clip();
        c.set_line_width(1.);
        for (tick, a) in waveforms {
            color(c, 0x39756e);
            let end = axis.x(tick + a.frames as i64 * 5 / 2);
            line(c, [axis.x(tick), h - 15.], [end, h - 15.]);
            color(c, MINT);
            for (i, &v) in a.peaks.iter().enumerate() {
                let x = axis.x(tick + i as i64 * (TICKS_PER_SECOND / 100));
                if x > w {
                    break;
                }
                if x < LEFT - 1. {
                    continue;
                }
                let height = (v as f64 * a.gain as f64 / 2520.).min(13.);
                let nx = axis
                    .x(tick + (i + 1) as i64 * (TICKS_PER_SECOND / 100))
                    .min(end);
                c.rectangle(x, h - 15. - height, (nx - x).max(1.), 2. * height);
            }
            let _ = c.fill();
            color(c, GOLD);
            line(c, [axis.x(tick), h - 29.], [axis.x(tick), h - 1.]);
        }
        let _ = c.restore();
    }
    if let Some((a, b)) = s.timing.marquee {
        super::rectangle(c, a, b);
    }
    if (axis.a..=axis.b).contains(&s.tick) {
        let play = axis.x(s.tick);
        c.set_line_width(1.5);
        color(c, GOLD);
        line(c, [play, 0.], [play, h]);
        c.rectangle(play - 4., 0., 8., 6.);
        let _ = c.fill();
    }
    if height < full_height {
        draw_overview(c, s, clip, width, h);
    }
}
pub fn start_scrub(
    s: &mut State,
    width: i32,
    height: i32,
    x: f64,
    y0: f64,
    mods: ModifierType,
) -> Result<()> {
    s.timing.overview = None;
    let Some(c) = s.clip() else { return Ok(()) };
    let full_height = height;
    let height = content_height(s, c, width, full_height);
    if height < full_height && y0 >= height as f64 {
        start_overview(s, width, c.duration, x, y0, mods);
        return Ok(());
    }
    let axis = Axis::new(s, width as f64, c.duration);
    let h = plot_height(c, height);
    let raw = axis.t(x);
    let mut time = if s.timing.snap {
        s.timing.rate.snap(raw).min(c.duration)
    } else {
        raw
    };
    let mut id = None;
    let mut range = None;
    let mut handle = None;
    let mut target = None;
    let mut row_ids = vec![];
    let additive = mods.intersects(ModifierType::CONTROL_MASK | ModifierType::SHIFT_MASK);
    let audio_lane = h < height as f64 && y0 >= h;
    if audio_lane {
        if x < LEFT {
            s.select_keys(
                c.events
                    .iter()
                    .filter(|e| e.audio.is_some())
                    .map(|e| e.id)
                    .collect::<Vec<_>>(),
            );
            return Ok(());
        }
        if let Some(e) = c
            .events
            .iter()
            .filter(|e| {
                e.audio
                    .as_ref()
                    .is_some_and(|a| e.tick <= axis.b && e.tick + a.frames as i64 * 5 / 2 >= axis.a)
            })
            .take(64)
            .filter(|e| {
                e.audio.as_ref().is_some_and(|a| {
                    x >= axis.x(e.tick) - 4.
                        && x <= axis
                            .x(e.tick + a.frames as i64 * 5 / 2)
                            .max(axis.x(e.tick) + 4.)
                })
            })
            .last()
        {
            time = e.tick;
            id = Some(e.id);
        }
    } else if y0 >= TOP {
        let track = if s.graph {
            c.tracks.iter().find(|t| t.target == s.active_target())
        } else {
            c.tracks
                .iter()
                .filter(|t| s.visible_track(t))
                .nth(s.offset + ((y0 - TOP) / ROW) as usize)
        };
        if let Some(t) = track {
            target = Some(t.target);
            if x < LEFT - 6. {
                row_ids = t.keys.iter().map(|k| k.id).collect();
            } else {
                let bounds = s.graph.then(|| bounds(s, t));
                let key = axis.keys(t).iter().find(|k| {
                    if (axis.x(k.tick) - x).abs() >= 6. {
                        return false;
                    }
                    if let (Some(b), Some(v)) = (bounds, k.value.component(s.timing.component)) {
                        return (y(h, b, v) - y0).abs() < 9.;
                    }
                    true
                });
                if let Some(k) = key {
                    id = Some(k.id);
                    time = k.tick;
                    range = bounds;
                } else if let Some(b) = bounds {
                    for (index, pair) in t.keys.windows(2).enumerate() {
                        if let Some([_, out, inc, _]) =
                            controls(pair, s.timing.component, axis, h, b)
                        {
                            let hit = |p: Point| (x - p[0]).hypot(y0 - p[1]) < 7.;
                            if hit(out) || hit(inc) {
                                handle = Some(Handle {
                                    component: s.timing.component,
                                    track: t.id,
                                    index,
                                    incoming: hit(inc),
                                    bounds: b,
                                });
                                id = Some(pair[0].id);
                                time = pair[0].tick;
                                break;
                            }
                        }
                    }
                }
            }
        }
    } else if y0 > 17.
        && let Some(e) = c.events.iter().find(|e| (axis.x(e.tick) - x).abs() < 6.)
    {
        time = e.tick;
        id = Some(e.id);
    }
    let mut selected = if additive || id.is_some_and(|k| s.timing.selection.contains(&k)) {
        s.timing.selection.clone()
    } else {
        BTreeSet::new()
    };
    if target.is_some() {
        s.focus_curve(target);
    }
    if let Some(Target::Bone { bone, channel }) = target {
        if !s.is_selected(bone) {
            s.select(bone)
        } else if bone != s.bone {
            s.view.extra.remove(&bone);
            s.view.extra.insert(s.bone);
            s.bone = bone;
        }
        s.channel = channel;
    }
    if x < LEFT - 6. {
        if additive && row_ids.iter().all(|id| selected.contains(id)) {
            for id in row_ids {
                selected.remove(&id);
            }
        } else {
            selected.extend(row_ids);
        }
        s.select_keys(selected);
        return Ok(());
    }
    if let Some(key) = id
        && !selected.insert(key)
        && additive
    {
        selected.remove(&key);
        s.select_keys(selected);
        return Ok(());
    }
    let marquee = id.is_none() && y0 >= TOP && additive;
    if !marquee {
        s.seek(time)
    } else {
        s.cancel();
        s.timing.marquee = Some(([x, y0], [x, y0]));
    }
    s.input = Some(TimelineDrag {
        start: [x, y0],
        key: id,
        range,
    });
    s.timing.selection = selected;
    s.selected_key = id;
    s.timing.handle = handle;
    s.refresh();
    Ok(())
}
fn drag_handle(t: &Track, g: Handle, axis: Axis, h: f64, p: Point) -> Result<Curve> {
    let pair = t
        .keys
        .get(g.index..=g.index + 1)
        .ok_or("Control point no longer exists")?;
    let [a, _, _, b] =
        controls(pair, g.component, axis, h, g.bounds).ok_or("Not a cubic segment")?;
    let Curve::Bezier {
        mut outgoing,
        mut incoming,
    } = pair[0].curve_for(g.component)
    else {
        return Err("Expected Bezier segment".into());
    };
    let dx = (p[0] - a[0]) / (b[0] - a[0]);
    let dy = if (b[1] - a[1]).abs() < 1e-8 {
        if g.incoming { incoming[1] } else { outgoing[1] }
    } else {
        (p[1] - a[1]) / (b[1] - a[1])
    };
    if g.incoming {
        incoming = [dx.clamp(outgoing[0], 1.), dy]
    } else {
        outgoing = [dx.clamp(0., incoming[0]), dy]
    }
    Ok(Curve::Bezier { outgoing, incoming })
}
// The two adjacent segments store normalized handles in different local
// coordinates. Match derivatives in actual value per tick, preserving the
// opposite handle's time and the far endpoints on both sides.
fn linked_curve(t: &Track, g: Handle, curve: Curve) -> Result<Option<(KeyId, Curve)>> {
    let neighbor = if g.incoming {
        g.index + 1
    } else if let Some(i) = g.index.checked_sub(1) {
        i
    } else {
        return Ok(None);
    };
    let Some(other) = t.keys.get(neighbor..=neighbor + 1) else {
        return Ok(None);
    };
    let Curve::Bezier {
        mut outgoing,
        mut incoming,
    } = other[0].curve_for(g.component)
    else {
        return Ok(None);
    };
    let Curve::Bezier {
        outgoing: left,
        incoming: right,
    } = curve
    else {
        return Ok(None);
    };
    let slope = |pair: &[Key]| -> Result<f64> {
        match (
            pair[0].value.component(g.component),
            pair[1].value.component(g.component),
        ) {
            (Some(a), Some(b)) => Ok((b - a) / (pair[1].tick - pair[0].tick) as f64),
            _ => Err("Linked handles require scalar values".into()),
        }
    };
    let (dx, dy) = if g.incoming {
        (1. - right[0], 1. - right[1])
    } else {
        (left[0], left[1])
    };
    if dx < 1e-9 {
        return Err("Move the handle away from the key to link tangents".into());
    }
    let desired = slope(&t.keys[g.index..])? * dy / dx;
    let scale = slope(other)?;
    if scale == 0. && desired != 0. {
        return Err("Unlink tangents before editing next to a constant segment".into());
    }
    let ratio = if scale == 0. { 0. } else { desired / scale };
    if g.incoming {
        outgoing[1] = ratio * outgoing[0]
    } else {
        incoming[1] = 1. - ratio * (1. - incoming[0])
    }
    Ok(Some((other[0].id, Curve::Bezier { outgoing, incoming })))
}
pub fn scrub(
    s: &mut State,
    width: i32,
    height: i32,
    x: f64,
    yy: f64,
    begin: bool,
    done: bool,
) -> Result<()> {
    if begin {
        return start_scrub(s, width, height, x, yy, ModifierType::empty());
    }
    let result = update_drag(s, width, height, x, yy, done);
    if result.is_err() && s.input.is_some() {
        s.preview = None;
        if let Some(id) = s.input.and_then(|drag| drag.key)
            && let Some(tick) = s.clip().and_then(|c| {
                luma_document::timeline::all(c)
                    .find(|(k, _)| *k == id)
                    .map(|(_, t)| t)
            })
        {
            s.tick = tick;
        }
        if done {
            s.input = None;
            s.timing.handle = None;
            s.timing.marquee = None;
            s.refresh()
        }
        s.redraw = true;
    }
    result
}
fn update_drag(s: &mut State, width: i32, height: i32, x: f64, yy: f64, done: bool) -> Result<()> {
    let Some(c) = s.clip() else { return Ok(()) };
    let Some(drag) = s.input else { return Ok(()) };
    if let Some(nav) = s.timing.overview {
        move_overview(s, nav, width, c.duration, x, x - drag.start[0], done);
        return Ok(());
    }
    let height = content_height(s, c, width, height);
    let axis = Axis::new(s, width as f64, c.duration);
    let h = plot_height(c, height);
    let raw = axis.t(x);
    let to = if s.timing.snap {
        s.timing.rate.snap(raw).min(c.duration)
    } else {
        raw
    };
    if let Some((a, _)) = s.timing.marquee {
        if !done {
            s.timing.marquee = Some((a, [x, yy]));
            s.redraw = true;
            return Ok(());
        }
        let mut selected = s.timing.selection.clone();
        let inside = |u: f64, v: f64| {
            u >= x.min(a[0]) && u <= x.max(a[0]) && v >= yy.min(a[1]) && v <= yy.max(a[1])
        };
        for (i, t) in c
            .tracks
            .iter()
            .filter(|t| {
                if s.graph {
                    t.target == s.active_target()
                } else {
                    s.visible_track(t)
                }
            })
            .skip(if s.graph { 0 } else { s.offset })
            .enumerate()
        {
            if !s.graph && TOP + i as f64 * ROW > h {
                break;
            }
            let range = s.graph.then(|| value_range(s, t));
            for k in axis.keys(t) {
                let v = if let (Some(r), Some(v)) = (range, k.value.component(s.timing.component)) {
                    y(h, r, v)
                } else {
                    TOP + (i as f64 + 0.5) * ROW
                };
                if (TOP..h).contains(&v) && inside(axis.x(k.tick), v) {
                    selected.insert(k.id);
                }
            }
        }
        for e in &c.events {
            if (axis.a..=axis.b).contains(&e.tick)
                && (inside(axis.x(e.tick), 23.)
                    || (h < height as f64 && e.audio.is_some() && inside(axis.x(e.tick), h + 15.)))
            {
                selected.insert(e.id);
            }
        }
        s.timing.marquee = None;
        s.input = None;
        s.select_keys(selected);
        return Ok(());
    }
    let Some(id) = drag.key else {
        s.tick = to;
        s.redraw = true;
        if done {
            s.input = None;
            s.refresh()
        }
        return Ok(());
    };
    let old = luma_document::timeline::all(c)
        .find(|(key, _)| *key == id)
        .ok_or("Key was removed")?
        .1;
    let mut edits = vec![];
    let moved = (x - drag.start[0]).abs() >= 3.;
    let next = if moved && s.timing.handle.is_none() {
        if drag.start[1] >= h && h < height as f64 {
            let translated = old + raw - axis.t(drag.start[0]);
            if s.timing.snap {
                s.timing.rate.snap(translated)
            } else {
                translated
            }
        } else {
            to
        }
    } else {
        old
    };
    let keys = s.selection_keys();
    let edit = |operation| Command::EditTimeline {
        rig: s.rig,
        clip: c.id,
        keys: keys.clone(),
        edit: operation,
    };
    if let Some(g) = s.timing.handle {
        let track = c
            .tracks
            .iter()
            .find(|t| t.id == g.track)
            .ok_or("Missing track")?;
        if moved || (yy - drag.start[1]).abs() >= 2. {
            let curve = drag_handle(track, g, axis, h, [x, yy])?;
            let set_curve = |key, curve| Command::EditTimeline {
                rig: s.rig,
                clip: c.id,
                keys: vec![key],
                edit: s.graph_edit(Edit::Curve { curve }),
            };
            edits.push(set_curve(id, curve));
            if s.timing.linked_handles
                && let Some((key, other)) = linked_curve(track, g, curve)?
            {
                edits.push(set_curve(key, other))
            }
        }
    } else {
        if next != old {
            edits.push(edit(Edit::Retime {
                pivot: old,
                scale: 1.,
                delta: next - old,
                ripple: s.timing.ripple,
                extend: s.timing.extend,
            }))
        }
        if let Some(range) = drag.range
            && (yy - drag.start[1]).abs() >= 2.
        {
            edits.push(edit(s.graph_edit(Edit::Adjust {
                multiply: 1.,
                add: -(yy - drag.start[1]) / height_scale(h, range),
            })))
        }
    }
    if !edits.is_empty()
        && let Err(error) = s.guard_timing_edit(next != old && s.timing.ripple)
    {
        s.preview = None;
        if done {
            s.seek(old);
            s.select_keys(keys);
        }
        return Err(error);
    }
    if done {
        let result = if edits.is_empty() {
            Ok(())
        } else {
            s.apply(&edits)
        };
        s.seek(if result.is_ok() { next } else { old });
        s.select_keys(keys);
        s.selected_key = Some(id);
        result
    } else {
        s.redraw = true;
        s.preview = None;
        s.tick = old;
        if !edits.is_empty() {
            s.preview = Some(s.doc.apply(s.doc.revision(), &edits, true)?);
            s.tick = next;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn actor() -> State {
        State::new(luma_document::demo(), 0, None).unwrap()
    }
    #[test]
    fn tint_graph_drag_component_and_paste_preserve_other_channels() -> Result<()> {
        let mut s = actor();
        let target = Target::Tint {
            slot: s.rig().slots[0].id,
        };
        let clip = s.clip.unwrap();
        let keys = [0, 30 * FRAME].map(|tick| Command::Key {
            rig: s.rig,
            clip,
            target,
            tick,
            value: Value::Color([0.25, 0.75, 0.5, if tick == 0 { 0. } else { 1. }]),
            curve: Curve::Linear,
        });
        s.apply(&keys)?;
        let c = s.clip().unwrap();
        let row = c.tracks.iter().position(|t| t.target == target).unwrap();
        s.offset = row;
        start_scrub(&mut s, 774, 200, 40., TOP + 4., ModifierType::empty())?;
        assert_eq!(s.active_target(), target);
        s.graph = true;
        s.timing.component = 3;
        s.timing_edit(Edit::Curve { curve: Curve::Step }, false)?;
        assert_eq!(
            s.clip().unwrap().tracks[row].keys[0].curve_for(3),
            Curve::Step
        );
        assert_eq!(
            s.clip().unwrap().tracks[row].keys[0].curve_for(2),
            Curve::Linear
        );
        let first = s.clip().unwrap().tracks[row].keys[0].id;
        s.select_keys([first]);
        s.copy_keys(false)?;
        s.seek(10 * FRAME);
        s.paste_keys()?;
        let key = &s.clip().unwrap().tracks[row].keys[1];
        assert_eq!(key.curve_for(3), Curve::Step);
        let axis = Axis::new(&s, 774., s.clip().unwrap().duration);
        let x = axis.x(30 * FRAME);
        let from = y(200., (0., 1.), 1.);
        let to = y(200., (0., 1.), 0.5);
        scrub(&mut s, 774, 200, x, from, true, false)?;
        scrub(&mut s, 774, 200, x, to, false, true)?;
        assert_eq!(
            s.clip().unwrap().tracks[row].keys[2].value,
            Value::Color([0.25, 0.75, 0.5, 0.5])
        );
        s.history(false)?;
        assert_eq!(
            s.clip().unwrap().tracks[row].keys[2].value,
            Value::Color([0.25, 0.75, 0.5, 1.])
        );
        Ok(())
    }
    #[test]
    fn overview_zoom_pan_and_fit_leave_keys_pose_and_loop_untouched() -> Result<()> {
        let mut s = actor();
        s.select_span("Channel")?;
        let keys = s.timing.selection.clone();
        let focus = s.selected_key;
        s.auto_key = false;
        s.change(&[(Channel::Rotation, 122.)], false, false)?;
        let staged = s.staged.clone();
        assert!(!staged.is_empty());
        let looping = Some((FRAME * 5, FRAME * 20));
        s.timing.range = looping;
        let start = |s: &mut State, x| start_scrub(s, 774, 200, x, 190., ModifierType::empty());
        // Drag backwards from frame 40 to 10. Moving outside the strip
        // during the gesture must not turn it into a key drag or seek.
        start(&mut s, 556.)?;
        scrub(&mut s, 774, 200, 256., 40., false, false)?;
        s.follow_playhead();
        assert_eq!(s.timing.view, Some((10 * FRAME, 40 * FRAME)));
        scrub(&mut s, 774, 200, 256., 40., false, true)?;
        start(&mut s, 356.)?;
        scrub(&mut s, 774, 200, 456., 190., false, false)?;
        assert_eq!(s.timing.view, Some((20 * FRAME, 50 * FRAME)));
        scrub(&mut s, 774, 200, 900., 190., false, true)?;
        assert_eq!(s.timing.view, Some((30 * FRAME, 60 * FRAME)));
        start(&mut s, 196.)?;
        scrub(&mut s, 774, 200, 196., 190., false, true)?;
        assert_eq!(s.timing.view, Some((0, 30 * FRAME)));
        start_scrub(&mut s, 774, 200, 256., 190., ModifierType::SHIFT_MASK)?;
        scrub(&mut s, 774, 200, 356., 190., false, true)?;
        assert_eq!(s.timing.view, Some((10 * FRAME, 20 * FRAME)));
        start(&mut s, 25.)?;
        assert_eq!(s.timing.view, None);
        assert!(s.timing.overview.is_none() && s.input.is_none());
        assert_eq!(s.timing.range, looping);
        assert_eq!(s.timing.selection, keys);
        assert_eq!(s.selected_key, focus);
        assert_eq!(s.staged, staged);
        assert_eq!(s.tick, 0);
        assert_eq!(s.doc.revision(), 0);
        Ok(())
    }

    #[test]
    fn overview_edges_preserve_grab_offset_and_clamp_to_one_tick() -> Result<()> {
        let mut s = actor();
        let drag = |s: &mut State, a, b| {
            start_scrub(s, 774, 200, a, 190., ModifierType::empty())?;
            scrub(s, 774, 200, b, 190., false, true)
        };
        drag(&mut s, 159., 159.)?;
        assert!(s.timing.view.is_none());
        drag(&mut s, 159., 259.)?;
        drag(&mut s, 754., 654.)?;
        assert_eq!(s.timing.view, Some((10 * FRAME, 50 * FRAME)));
        drag(&mut s, 256., 1000.)?;
        assert_eq!(s.timing.view, Some((50 * FRAME - 1, 50 * FRAME)));
        drag(&mut s, 656., 156.)?;
        assert_eq!(s.timing.view, Some((0, 1)));
        start_scrub(&mut s, 774, 200, 156., 190., ModifierType::empty())?;
        s.cancel();
        start_scrub(&mut s, 774, 200, 156., 10., ModifierType::empty())?;
        scrub(&mut s, 774, 200, 156., 10., false, true)?;
        assert_eq!(s.timing.view, Some((0, 1)));
        assert!(s.timing.overview.is_none() && s.input.is_none());
        Ok(())
    }
    #[test]
    fn overview_indicator_shows_offscreen_playhead_and_active_window() -> Result<()> {
        let mut s = actor();
        s.tick = 50 * FRAME;
        s.timing.view = Some((10 * FRAME, 30 * FRAME));
        let mut surface = ImageSurface::create(Format::ARgb32, 774, 200).unwrap();
        let ctx = Context::new(&surface).unwrap();
        timeline(&ctx, &s, 774, 200);
        ctx.status().unwrap();
        drop(ctx);
        let stride = surface.stride() as usize;
        let data = surface.data().unwrap();
        let pixel = |x: usize| {
            let i = 190 * stride + x * 4;
            u32::from_ne_bytes(data[i..i + 4].try_into().unwrap()) & 0xff_ffff
        };
        assert_ne!(pixel(200), pixel(295));
        assert_eq!(pixel(256), MINT);
        assert_eq!(pixel(456), MINT);
        assert_eq!(pixel(656), GOLD);
        Ok(())
    }

    #[test]
    fn linked_tangents_match_real_derivatives_and_undo() -> Result<()> {
        let mut s = actor();
        s.graph = true;
        s.timing.linked_handles = true;
        let before = s.doc.project().clone();
        // The first incoming handle at frame 19.2 touches the center key at 30.
        start_scrub(&mut s, 774, 200, 348., 45., ModifierType::empty())?;
        assert!(s.timing.handle.is_some_and(|h| h.incoming));
        scrub(&mut s, 774, 200, 366., 73., false, false)?;
        assert_eq!(s.doc.revision(), 0);
        scrub(&mut s, 774, 200, 366., 73., false, true)?;
        let t = s
            .clip()
            .unwrap()
            .tracks
            .iter()
            .find(|t| t.target == s.active_target())
            .unwrap();
        let Curve::Bezier { incoming, .. } = t.keys[0].curve else {
            panic!()
        };
        let Curve::Bezier { outgoing, .. } = t.keys[1].curve else {
            panic!()
        };
        assert!((incoming[1] - 0.8).abs() < 1e-8);
        assert!(outgoing[1] < 0.);
        assert!(((1. - incoming[1]) / (1. - incoming[0]) + outgoing[1] / outgoing[0]).abs() < 1e-8);
        assert_eq!(s.doc.revision(), 1);
        s.history(false)?;
        assert_eq!(s.doc.project(), &before);
        Ok(())
    }

    #[test]
    fn failed_vertical_linked_drag_restores_the_starting_snapshot() -> Result<()> {
        let mut s = actor();
        s.graph = true;
        s.timing.linked_handles = true;
        start_scrub(&mut s, 774, 200, 348., 45., ModifierType::empty())?;
        scrub(&mut s, 774, 200, 366., 73., false, false)?;
        assert!(s.preview.is_some());
        assert!(scrub(&mut s, 774, 200, 456., 115., false, true).is_err());
        assert!(s.input.is_none() && s.preview.is_none() && s.timing.handle.is_none());
        assert!(!s.doc.dirty());
        Ok(())
    }
    #[test]
    fn waveform_lane_has_separate_hit_testing_and_preserves_grab_offset() -> Result<()> {
        let mut p = luma_document::demo();
        let c = &mut p.rigs[0].clips[0];
        let event = KeyId::new();
        c.events.push(Event {
            id: event,
            name: "sound".into(),
            tick: FRAME * 10,
            audio: Some(luma_io::audio::from_pcm(vec![0; 48000 * 4])?),
        });
        let mut s = State::new(p, 0, None)?;
        s.graph = true;
        start_scrub(&mut s, 774, 200, 156., 154., ModifierType::empty())?;
        assert!(s.input.is_some_and(|d| d.range.is_some()));
        s.cancel();
        start_scrub(&mut s, 774, 200, 356., 180., ModifierType::empty())?;
        assert_eq!(s.selected_key, Some(event));
        scrub(&mut s, 774, 200, 366., 180., false, true)?;
        assert_eq!(s.clip().unwrap().events[0].tick, 11 * FRAME);
        // The dope sheet adds the overview below the waveform lane.
        s.graph = false;
        start_scrub(&mut s, 774, 200, 356., 166., ModifierType::empty())?;
        assert_eq!(s.input.unwrap().key, Some(event));
        scrub(&mut s, 774, 200, 366., 190., false, true)?;
        assert_eq!(s.clip().unwrap().events[0].tick, 12 * FRAME);
        start_scrub(&mut s, 774, 200, 356., 190., ModifierType::empty())?;
        scrub(&mut s, 774, 200, 456., 166., false, true)?;
        assert_eq!(s.timing.view, Some((20 * FRAME, 30 * FRAME)));
        assert_eq!(s.selected_key, Some(event));
        assert_eq!(s.doc.revision(), 2);
        Ok(())
    }
}
