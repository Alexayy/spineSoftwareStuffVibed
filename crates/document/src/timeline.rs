//! Stable-ID edits. The caller owns the draft and discards it on any error.
use luma_core::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

const INVALID_SELECTION: &str = "Select distinct, existing keys or events from this clip";

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    Retime {
        pivot: i64,
        scale: f64,
        delta: i64,
        #[serde(default)]
        ripple: bool,
        #[serde(default)]
        extend: bool,
    },
    Adjust {
        multiply: f64,
        add: f64,
    },
    Curve {
        curve: Curve,
    },
    AdjustComponent {
        index: usize,
        multiply: f64,
        add: f64,
    },
    CurveComponent {
        index: usize,
        curve: Curve,
    },
    SmoothComponent {
        index: usize,
    },
    Smooth,
    Delete,
    Clean {
        tolerance: f64,
    },
    Cycle {
        delta: i64,
    },
}

fn scalar(k: &Key) -> Result<f64> {
    if let Value::Scalar(v) = k.value {
        Ok(v)
    } else {
        Err("This operation requires scalar channels".into())
    }
}
pub(super) fn reversed(c: Curve) -> Curve {
    if let Curve::Bezier {
        outgoing: a,
        incoming: b,
    } = c
    {
        Curve::Bezier {
            outgoing: [1. - b[0], 1. - b[1]],
            incoming: [1. - a[0], 1. - a[1]],
        }
    } else {
        c
    }
}

fn retime(
    clip: &mut Clip,
    ids: &HashSet<KeyId>,
    pivot: i64,
    scale: f64,
    delta: i64,
    ripple: bool,
    extend: bool,
) -> Result<()> {
    if !scale.is_finite() || scale == 0. || !(0..=clip.duration).contains(&pivot) {
        return Err("Use a nonzero finite scale and a pivot inside the clip".into());
    }
    let mut first = i64::MAX;
    let mut last = 0;
    let mut found = 0;
    for (_, t) in all(clip).filter(|(k, _)| ids.contains(k)) {
        found += 1;
        first = first.min(t);
        last = last.max(t);
    }
    if found != ids.len() {
        return Err(INVALID_SELECTION.into());
    }
    let mapped = |t: i64| -> Result<i64> {
        let dt = (((t as f64) - (pivot as f64)) * scale).round();
        if dt.abs() > TICKS_PER_SECOND as f64 * 86400. {
            return Err("Retime exceeds one day".into());
        }
        pivot
            .checked_add(dt as i64)
            .and_then(|v| v.checked_add(delta))
            .ok_or("Retime overflow".into())
    };
    let upper = mapped(last)?.max(mapped(first)?);
    let lower = mapped(last)?.min(mapped(first)?);
    if lower < 0 || upper > TICKS_PER_SECOND * 86400 {
        return Err("Retime moves keys outside the allowed time range".into());
    }
    let shift = upper - last;
    let mut end = clip.duration;
    let mut move_key = |id: KeyId, t: &mut i64| -> Result<()> {
        if ids.contains(&id) {
            *t = mapped(*t)?
        } else if ripple && *t > last {
            *t = t.checked_add(shift).ok_or("Time overflow")?;
        }
        if *t < 0 || (*t > clip.duration && !extend) {
            return Err(
                "Key falls outside clip duration. Enable extension or reduce the offset".into(),
            );
        }
        end = end.max(*t);
        Ok(())
    };
    for t in &mut clip.tracks {
        if scale < 0.
            && let Some(start) = t.keys.iter().position(|k| ids.contains(&k.id))
        {
            let stop = t.keys.iter().rposition(|k| ids.contains(&k.id)).unwrap();
            if t.keys[start..=stop].iter().any(|k| !ids.contains(&k.id)) {
                return Err("Reverse requires a continuous selection per channel".into());
            }
            if stop > start {
                let tail = t.keys[stop].curve;
                let components = t.keys[stop].components.clone();
                let automatic = t.keys[stop].automatic.clone();
                for i in (start + 1..=stop).rev() {
                    let k = &t.keys[i - 1];
                    if !matches!(
                        k.value,
                        Value::Scalar(_) | Value::Color(_) | Value::Deform(_)
                    ) || k.curve == Curve::Step
                        || k.components.values().any(|&v| v == Curve::Step)
                    {
                        return Err("Reversing stepped or discrete intervals would change boundary semantics".into());
                    }
                    let components = k
                        .components
                        .iter()
                        .map(|(&index, &c)| (index, reversed(c)))
                        .collect();
                    let automatic = k.automatic.clone();
                    t.keys[i].curve = reversed(k.curve);
                    t.keys[i].components = components;
                    t.keys[i].automatic = automatic;
                }
                t.keys[start].curve = tail;
                t.keys[start].components = components;
                t.keys[start].automatic = automatic;
            }
        }
        for k in &mut t.keys {
            move_key(k.id, &mut k.tick)?
        }
        t.keys.sort_by_key(|k| k.tick);
        if t.keys.windows(2).any(|p| p[0].tick == p[1].tick) {
            return Err("Two keys would occupy the same channel and time".into());
        }
    }
    for e in &mut clip.events {
        move_key(e.id, &mut e.tick)?
    }
    clip.events.sort_by_key(|e| e.tick);
    clip.duration = end;
    Ok(())
}

fn component(k: &Key, index: usize) -> Result<f64> {
    if k.value.component_count() < 2 {
        return Err("Select a color or deformation key".into());
    }
    k.value
        .component(index)
        .ok_or("Component out of range".into())
}

fn set_curve(k: &mut Key, index: usize, curve: Curve) {
    if k.value.component_count() == 1 {
        k.curve = curve;
    } else if k.curve == curve {
        k.components.remove(&index);
    } else {
        k.components.insert(index, curve);
    }
}

// Compute the harmonic mean only where both slopes agree in sign. Zero
// tangents at extrema prevent overshoot. Each segment uses at most four keys.
fn automatic(keys: &[Key], i: usize, index: usize) -> Result<Curve> {
    let value = |k: &Key| {
        k.value
            .component(index)
            .ok_or("Missing automatic component")
    };
    let slope = |n: usize| -> Result<f64> {
        let a = &keys[n];
        let b = &keys[n + 1];
        if b.tick <= a.tick {
            return Err("Automatic curve requires ordered keys".into());
        }
        Ok((value(b)? - value(a)?) / (b.tick as f64 - a.tick as f64))
    };
    let tangent = |n: usize| -> Result<f64> {
        if n == 0 || n + 1 >= keys.len() {
            return Ok(0.);
        }
        let (a, b) = (slope(n - 1)?, slope(n)?);
        Ok(if a * b <= 0. {
            0.
        } else {
            2. * a * b / (a + b)
        })
    };
    let m = slope(i)?;
    let scale = if m == 0. { 0. } else { 1. / (3. * m) };
    Ok(Curve::Bezier {
        outgoing: [1. / 3., tangent(i)? * scale],
        incoming: [2. / 3., 1. - tangent(i + 1)? * scale],
    })
}

pub(super) fn refresh_automatic(project: &mut Project, old: &Project) -> Result<()> {
    for rig in &mut project.rigs {
        let tracks: std::collections::BTreeMap<_, _> = old
            .rigs
            .iter()
            .find(|r| r.id == rig.id)
            .into_iter()
            .flat_map(|r| &r.clips)
            .flat_map(|c| &c.tracks)
            .map(|t| (t.id, t))
            .collect();
        for t in rig.clips.iter_mut().flat_map(|c| &mut c.tracks) {
            let prior = tracks.get(&t.id);
            for i in 0..t.keys.len().saturating_sub(1) {
                if t.keys[i].automatic.is_empty() {
                    continue;
                }
                let start = i.saturating_sub(1);
                let end = (i + 3).min(t.keys.len());
                if prior.is_some_and(|p| {
                    p.keys.len() == t.keys.len() && p.keys[start..end] == t.keys[start..end]
                }) {
                    continue;
                }
                for index in t.keys[i].automatic.clone() {
                    let curve = automatic(&t.keys, i, index)?;
                    set_curve(&mut t.keys[i], index, curve);
                }
            }
        }
    }
    Ok(())
}

fn clean(t: &mut Track, ids: &HashSet<KeyId>, eps: f64) -> Result<()> {
    if !(0.0..=1.0).contains(&eps) {
        return Err("Choose a cleanup tolerance from 0 to 1".into());
    }
    if !matches!(t.target, Target::Bone { .. }) {
        return Ok(());
    }
    // Examine disjoint triples. A removed key never becomes the endpoint
    // of a later candidate. Piecewise linear error peaks at a boundary.
    let mut drop = HashSet::new();
    for p in t.keys.windows(3) {
        let (a, b, c) = (&p[0], &p[1], &p[2]);
        if !ids.contains(&b.id)
            || drop.contains(&a.id)
            || a.curve != Curve::Linear
            || b.curve != Curve::Linear
        {
            continue;
        }
        let reduced = Track {
            id: t.id,
            target: t.target,
            keys: vec![a.clone(), c.clone()],
        };
        let equal = |tick| match (t.sample(tick), reduced.sample(tick)) {
            (Some(Value::Scalar(u)), Some(Value::Scalar(v))) => (u - v).abs() <= eps,
            _ => false,
        };
        if [
            a.tick,
            (a.tick + b.tick) / 2,
            b.tick,
            (b.tick + c.tick) / 2,
            c.tick,
        ]
        .into_iter()
        .all(equal)
        {
            drop.insert(b.id);
        }
    }
    t.keys.retain(|k| !drop.contains(&k.id));
    Ok(())
}

// Split the outgoing cubic at a time coordinate. Renormalizing both pieces
// preserves the common curve representation used by all downstream samplers.
fn split(curve: Curve, x: f64) -> Result<(Curve, Curve)> {
    let Curve::Bezier {
        outgoing: p,
        incoming: q,
    } = curve
    else {
        return Ok((curve, curve));
    };
    let mut lo = 0.;
    let mut hi = 1.;
    let mix = |a: Point, b: Point, t: f64| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    let eval = |t| {
        let a = mix([0., 0.], p, t);
        let b = mix(p, q, t);
        let c = mix(q, [1., 1.], t);
        let d = mix(a, b, t);
        let e = mix(b, c, t);
        (a, d, mix(d, e, t), e, c)
    };
    for _ in 0..52 {
        let m = (lo + hi) * 0.5;
        if eval(m).2[0] < x { lo = m } else { hi = m }
    }
    let (a, d, v, e, c) = eval((lo + hi) * 0.5);
    if v.iter().any(|z| z.abs() < 1e-12 || (1. - z).abs() < 1e-12) {
        return Err("A flat or vertical seam cannot represent this cubic exactly".into());
    }
    let left = |u: Point| [u[0] / v[0], u[1] / v[1]];
    let right = |u: Point| [(u[0] - v[0]) / (1. - v[0]), (u[1] - v[1]) / (1. - v[1])];
    Ok((
        Curve::Bezier {
            outgoing: left(a),
            incoming: left(d),
        },
        Curve::Bezier {
            outgoing: right(e),
            incoming: right(c),
        },
    ))
}

fn cycle(t: &mut Track, duration: i64, delta: i64, ids: &HashSet<KeyId>) -> Result<()> {
    if duration <= 0
        || t.keys.len() < 2
        || t.keys.iter().any(|k| !ids.contains(&k.id))
        || t.keys[0].tick != 0
        || t.keys.last().unwrap().tick != duration
        || t.keys[0].value != t.keys.last().unwrap().value
    {
        return Err(
            "Cycle needs entire channels with identical first and last poses at 0 and duration"
                .into(),
        );
    }
    if t.keys[0].value.component_count() == 0 {
        return Err("Cycle requires numeric keys".into());
    }
    let delta = delta.rem_euclid(duration);
    if delta == 0 {
        return Ok(());
    }
    // Freeze the handles before splitting so smoothing cannot shift the seam.
    for k in &mut t.keys {
        k.automatic.clear();
    }
    let cut = duration - delta;
    let value = t.sample(cut).ok_or("Missing seam sample")?;
    if let Err(i) = t.keys.binary_search_by_key(&cut, |k| k.tick) {
        let (a, b) = (&t.keys[i - 1], &t.keys[i]);
        let u = (cut - a.tick) as f64 / (b.tick - a.tick) as f64;
        if matches!(a.value, Value::Color(_)) {
            for index in 0..4 {
                let from = a.value.component(index).ok_or("Missing color")?;
                let to = b.value.component(index).ok_or("Missing color")?;
                if !(0.0..=1.).contains(&(from + (to - from) * a.curve_for(index).factor(u))) {
                    return Err("Cannot split a clamped color overshoot at the loop seam".into());
                }
            }
        }
        let (left, right) = split(a.curve, u)?;
        let mut components = std::collections::BTreeMap::new();
        for (&index, curve) in &mut t.keys[i - 1].components {
            let (a, b) = split(*curve, u)?;
            *curve = a;
            components.insert(index, b);
        }
        t.keys[i - 1].curve = left;
        t.keys.insert(
            i,
            Key {
                automatic: Default::default(),
                components,
                id: KeyId::new(),
                tick: cut,
                value,
                curve: right,
            },
        );
    }
    let mut end = t.keys.pop().unwrap();
    for k in &mut t.keys {
        k.tick = (k.tick + delta) % duration;
    }
    t.keys.sort_by_key(|k| k.tick);
    end.value = t.keys[0].value.clone();
    t.keys.push(end);
    Ok(())
}

pub fn all(clip: &Clip) -> impl Iterator<Item = (KeyId, i64)> + '_ {
    clip.tracks
        .iter()
        .flat_map(|t| t.keys.iter().map(|k| (k.id, k.tick)))
        .chain(clip.events.iter().map(|e| (e.id, e.tick)))
}
pub(crate) fn apply(c: &mut Clip, keys: Vec<KeyId>, edit: Edit) -> Result<()> {
    if !(0..=86400 * TICKS_PER_SECOND).contains(&c.duration)
        || c.events.iter().any(|e| !(0..=c.duration).contains(&e.tick))
        || c.tracks.iter().any(|t| {
            t.keys.first().is_some_and(|k| k.tick < 0)
                || t.keys.last().is_some_and(|k| k.tick > c.duration)
                || t.keys.windows(2).any(|w| w[1].tick <= w[0].tick)
        })
    {
        return Err("Resolve invalid clip or key times before editing".into());
    }
    let count = keys.len();
    let ids: HashSet<_> = keys.into_iter().collect();
    if count == 0 || ids.len() != count {
        return Err(INVALID_SELECTION.into());
    }
    if let Edit::Retime {
        pivot,
        scale,
        delta,
        ripple,
        extend,
    } = edit
    {
        return retime(c, &ids, pivot, scale, delta, ripple, extend);
    }
    if all(c).filter(|(id, _)| ids.contains(id)).count() != count {
        return Err(INVALID_SELECTION.into());
    }
    if matches!(edit, Edit::Delete) {
        c.events.retain(|e| !ids.contains(&e.id))
    } else if !matches!(edit, Edit::Clean { .. }) && c.events.iter().any(|e| ids.contains(&e.id)) {
        return Err("An event cannot take a curve or numeric value".into());
    }
    for t in &mut c.tracks {
        if !t.keys.iter().any(|k| ids.contains(&k.id)) {
            continue;
        }
        match edit {
            Edit::Delete => t.keys.retain(|k| !ids.contains(&k.id)),
            Edit::Smooth | Edit::SmoothComponent { .. } => {
                for k in t.keys.iter_mut().filter(|k| ids.contains(&k.id)) {
                    let index = if let Edit::SmoothComponent { index } = edit {
                        component(k, index)?;
                        index
                    } else {
                        scalar(k)?;
                        0
                    };
                    k.automatic.insert(index);
                }
            }
            Edit::AdjustComponent {
                index,
                multiply,
                add,
            } => {
                for k in t.keys.iter_mut().filter(|k| ids.contains(&k.id)) {
                    let v = component(k, index)? * multiply + add;
                    k.value.set_component(index, v)?;
                }
            }
            Edit::CurveComponent { index, curve } => {
                for k in t.keys.iter_mut().filter(|k| ids.contains(&k.id)) {
                    component(k, index)?;
                    k.automatic.remove(&index);
                    set_curve(k, index, curve);
                }
            }
            Edit::Clean { tolerance } => clean(t, &ids, tolerance)?,
            Edit::Cycle { delta } => cycle(t, c.duration, delta, &ids)?,
            Edit::Adjust { multiply, add } => {
                for k in t.keys.iter_mut().filter(|k| ids.contains(&k.id)) {
                    k.value = Value::Scalar(scalar(k)? * multiply + add);
                }
            }
            Edit::Curve { curve } => {
                for k in t.keys.iter_mut().filter(|k| ids.contains(&k.id)) {
                    if curve != Curve::Step
                        && !matches!(
                            k.value,
                            Value::Scalar(_) | Value::Color(_) | Value::Deform(_)
                        )
                    {
                        return Err("Discrete keys require step interpolation".into());
                    }
                    k.automatic.clear();
                    k.components.clear();
                    k.curve = curve;
                }
            }
            Edit::Retime { .. } => unreachable!(),
        }
    }
    c.tracks.retain(|t| !t.keys.is_empty());
    Ok(())
}
