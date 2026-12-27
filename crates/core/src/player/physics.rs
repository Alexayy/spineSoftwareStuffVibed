//! Reconstruct the sparse, pre-constraint scalar inputs needed by fixed-step
//! physics. No recursive pose evaluation, event delivery or geometry allocation.
use super::*;

#[derive(Clone, Copy)]
pub(crate) enum Motion<'a> {
    Layers(&'a [Layer]),
    Preroll(&'a [Layer], i64, u8),
    Player(&'a Player),
}

#[derive(Clone, Copy)]
pub(crate) struct Checkpoint {
    pub constraint: ConstraintId,
    pub clip: ClipId,
    pub start: i64,
    pub step: usize,
    pub offsets: [f64; 7],
    pub velocities: [f64; 7],
    pub previous: [Point; 3],
    pub speeds: [Point; 3],
}
#[derive(Clone, Default)]
pub(crate) struct Checkpoints(Arc<std::sync::Mutex<VecDeque<Checkpoint>>>);
impl Checkpoints {
    pub(crate) fn nearest(
        &self,
        constraint: ConstraintId,
        clip: ClipId,
        start: i64,
        end: usize,
    ) -> Option<Checkpoint> {
        self.0
            .lock()
            .ok()?
            .iter()
            .filter(|p| {
                p.constraint == constraint && p.clip == clip && p.start == start && p.step <= end
            })
            .max_by_key(|p| p.step)
            .copied()
    }
    pub(crate) fn store(&self, value: Checkpoint) {
        if let Ok(mut queue) = self.0.lock() {
            if queue.len() >= 256 {
                queue.pop_front();
            }
            queue.push_back(value);
        }
    }
}

enum Destination {
    Local(usize, Channel),
    Parameter(Parameter, f64),
}
struct Input<'a> {
    destination: Destination,
    incoming: Option<&'a Track>,
    outgoing: Option<&'a Track>,
    held: Option<(f64, f64)>,
}
struct Source<'a> {
    inputs: Vec<Input<'a>>,
    clock: i64,
    alpha: f64,
    additive: bool,
    state: Option<&'a State>,
    rate: f64,
    base: bool,
}
pub(crate) struct History<'a> {
    period: Option<i64>,
    sources: Vec<Source<'a>>,
    controls: Vec<(usize, LocalControl)>,
}

fn cursor_time(c: Cursor, lag: i64) -> i64 {
    if lag == 0 {
        return c.at;
    }
    let t = if c.direction == Direction::Forward {
        c.at.saturating_sub(lag)
    } else {
        c.at.saturating_add(lag)
    };
    if c.looping && c.end > c.start {
        c.start + (t - c.start).rem_euclid(c.end - c.start)
    } else {
        t.clamp(c.start, c.end)
    }
}

impl<'a> Motion<'a> {
    pub(crate) fn reset(self, tick: i64) -> i64 {
        match self {
            Self::Layers(_) => 0,
            Self::Preroll(_, period, cycles) => -period * i64::from(cycles),
            Self::Player(player) => player
                .tracks
                .values()
                .next()
                .and_then(|s| s.physics_start)
                .filter(|&at| at <= tick)
                .unwrap_or(0),
        }
    }
    pub(crate) fn start(self, tick: i64, authored: Option<i64>) -> i64 {
        let reset = self.reset(tick);
        match (self, authored) {
            (_, Some(at)) if at <= tick => reset.max(at),
            (Self::Preroll(_, period, _), Some(at)) if at <= period => reset.max(at - period),
            _ => reset,
        }
    }
    /// A simple track reconstructs exactly the same history for a given
    /// clip and reset. Dynamic layers or instance inputs bypass the cache.
    pub(crate) fn cache(self) -> Option<(&'a Checkpoints, ClipId)> {
        let Self::Player(p) = self else { return None };
        let s = p.tracks.values().next()?;
        (p.tracks.len() == 1
            && p.skins.is_empty()
            && p.controls.is_empty()
            && s.fade.is_none()
            && s.held.is_empty()
            && s.mask.is_none()
            && s.release.is_none()
            && s.alpha == 1.
            && !s.additive)
            .then_some((&p.checkpoints, s.current.id))
    }
    pub(crate) fn history(
        self,
        rig: &'a Rig,
        slots: &BTreeMap<BoneId, usize>,
        constraint: ConstraintId,
        config: &PhysicsSettings,
        budget: &mut usize,
    ) -> Result<History<'a>> {
        let mut setup = config.clone();
        let mut sources = vec![];
        let mut controls = vec![];
        let mut add = |clip: ClipId,
                       clock: i64,
                       alpha: f64,
                       additive: bool,
                       state: Option<&'a State>,
                       rate: f64,
                       base: bool|
         -> Result<()> {
            if alpha == 0. {
                return Ok(());
            }
            let mut inputs = BTreeMap::new();
            let mut input =
                |target, track: Option<&'a Track>, old: bool, held: Option<(f64, f64)>| {
                    let destination = match target {
                        Target::Bone { bone, channel } => {
                            let Some(&slot) = slots.get(&bone) else {
                                return;
                            };
                            Destination::Local(slot, channel)
                        }
                        Target::Parameter {
                            constraint: id,
                            parameter,
                        } if id == constraint => {
                            let Some(value) = parameter.physics(&mut setup) else {
                                return;
                            };
                            Destination::Parameter(parameter, *value)
                        }
                        _ => return,
                    };
                    if state.is_some_and(|s| s.mask.as_ref().is_some_and(|m| !m.contains(&target)))
                    {
                        return;
                    }
                    let item = inputs.entry(target).or_insert(Input {
                        destination,
                        incoming: None,
                        outgoing: None,
                        held: None,
                    });
                    if let Some(value) = held {
                        item.held = Some(value);
                    } else if old {
                        item.outgoing = track;
                    } else {
                        item.incoming = track;
                    }
                };
            let mut scan = |id, old| -> Result<()> {
                let clip = rig.clip(id)?;
                spend(budget, clip.tracks.len() + 1)?;
                for t in &clip.tracks {
                    input(t.target, Some(t), old, None);
                }
                Ok(())
            };
            scan(clip, false)?;
            if let Some(s) = state {
                let mut fixed = &s.held;
                if let Some(f) = &s.fade {
                    if let Some(frozen) = &f.frozen {
                        fixed = frozen;
                    } else {
                        scan(f.from.id, true)?;
                    }
                }
                spend(budget, fixed.len())?;
                for (&target, (value, coverage)) in fixed.iter() {
                    if let Value::Scalar(v) = value {
                        input(target, None, false, Some((*v, *coverage)));
                    }
                }
            }
            if !inputs.is_empty() {
                sources.push(Source {
                    inputs: inputs.into_values().collect(),
                    clock,
                    alpha,
                    additive,
                    state,
                    rate,
                    base,
                });
            }
            Ok(())
        };
        match self {
            Self::Layers(layers) | Self::Preroll(layers, _, _) => {
                for layer in layers {
                    add(
                        layer.clip,
                        layer.tick,
                        layer.alpha,
                        layer.additive,
                        None,
                        1.,
                        false,
                    )?;
                }
            }
            Self::Player(player) => {
                if let Some(first) = player.tracks.values().next() {
                    let direction = if first.current.direction == Direction::Forward {
                        1.
                    } else {
                        -1.
                    };
                    for (i, s) in player.tracks.values().enumerate() {
                        let rate = if i != 0 && s.paused {
                            0.
                        } else {
                            direction * s.rate as f64 / first.rate as f64
                        };
                        add(
                            s.current.id,
                            s.current.at,
                            s.alpha,
                            s.additive,
                            Some(s),
                            rate,
                            i == 0,
                        )?;
                    }
                }
                for (id, &index) in slots {
                    if let Some(&t) = player.controls.get(id) {
                        controls.push((index, t));
                    }
                }
            }
        }
        let period = match self {
            Self::Preroll(_, period, _) => Some(period),
            _ => None,
        };
        Ok(History {
            sources,
            controls,
            period,
        })
    }
}

pub(crate) fn spend(budget: &mut usize, amount: usize) -> Result<()> {
    *budget = budget
        .checked_sub(amount)
        .ok_or("Physics input sampling exceeds the per-pose work budget")?;
    Ok(())
}

impl History<'_> {
    pub(crate) fn cost(&self) -> usize {
        self.sources
            .iter()
            .map(|s| 1 + s.inputs.len())
            .sum::<usize>()
            + self.controls.len()
    }
    pub(crate) fn active_axes(&self, config: &PhysicsSettings) -> usize {
        let mut active = config.weights.map(|v| v > 0.);
        for i in self.sources.iter().flat_map(|s| &s.inputs) {
            if let Destination::Parameter(Parameter::Weight(ch), _) = i.destination {
                active[ch as usize] = true;
            }
        }
        active.into_iter().filter(|on| *on).count()
    }
    pub(crate) fn sample(
        &self,
        rest: &[Transform],
        out: &mut [Transform],
        settings: &mut PhysicsSettings,
        lag: i64,
    ) -> Result<()> {
        out.copy_from_slice(rest);
        for source in &self.sources {
            let delta = (lag as f64 * source.rate).round() as i64;
            let mut tick = source.clock.saturating_sub(lag);
            if tick < 0 {
                tick = self.period.map_or(0, |period| tick.rem_euclid(period));
            }
            let mut old_tick = 0;
            let mut fade = None;
            let mut alpha = source.alpha;
            if let Some(s) = source.state {
                if !source.base {
                    tick = cursor_time(s.current, delta);
                }
                if let Some((at, end)) = s.release {
                    alpha *= 1. - at.saturating_sub(delta).clamp(0, end) as f64 / end as f64;
                }
                if let Some(f) = &s.fade {
                    let t = f.elapsed.saturating_sub(delta).clamp(0, f.rule.duration);
                    old_tick = cursor_time(f.from, delta);
                    fade = Some((
                        f.rule.curve.factor(t as f64 / f.rule.duration as f64),
                        f.rule.hold_previous,
                    ));
                }
            }
            for i in &source.inputs {
                let scalar = |t: Option<&Track>, at| match t?.sample(at)? {
                    Value::Scalar(v) => Some(v),
                    _ => None,
                };
                let incoming = scalar(i.incoming, tick);
                let prior = scalar(i.outgoing, old_tick).map(|v| (v, 1.)).or(i.held);
                // Match the continuous coverage rules in State::sample. Held
                // and interrupted contributions already contain their coverage.
                let result = if let Some((w, hold)) = fade {
                    match (prior, incoming) {
                        (Some((v, a)), Some(next)) => {
                            let coverage = (1. - w) * a + w;
                            if coverage == 0. {
                                continue;
                            }
                            Some((v + (next - v) * (w / coverage), coverage))
                        }
                        (Some((v, a)), None) => Some((v, if hold { a } else { a * (1. - w) })),
                        (None, Some(v)) => Some((v, w)),
                        (None, None) => None,
                    }
                } else {
                    incoming.map(|v| (v, 1.)).or(prior)
                };
                let Some((value, coverage)) = result else {
                    continue;
                };
                let (slot, ch) = match i.destination {
                    Destination::Parameter(param, setup) => {
                        let dst = param.physics(settings).ok_or("Invalid physics parameter")?;
                        let to = if source.additive {
                            *dst + value - setup
                        } else {
                            value
                        };
                        *dst += (to - *dst) * (alpha * coverage);
                        if !dst.is_finite() {
                            return Err("Nonfinite physics parameter".into());
                        }
                        continue;
                    }
                    Destination::Local(slot, ch) => (slot, ch),
                };
                let setup = rest[slot].get(ch);
                let local = &mut out[slot];
                let v = local.get(ch);
                let unit = if ch.is_scale() { setup } else { 1. };
                let to = if source.additive {
                    v + (value - ch.identity()) * unit
                } else if ch.is_scale() {
                    setup * value
                } else {
                    setup + value
                };
                let blended = v + (to - v) * (alpha * coverage);
                if !blended.is_finite() {
                    return Err("Nonfinite physics animation input".into());
                }
                local.set(ch, blended);
            }
        }
        // Clamp once after blending so additive layer order matches pose evaluation.
        for i in self.sources.iter().flat_map(|s| &s.inputs) {
            if let Destination::Parameter(param, _) = i.destination {
                let v = param.physics(settings).ok_or("Invalid physics parameter")?;
                *v = param.clamp(*v);
            }
        }
        for &(index, control) in &self.controls {
            control.apply(&mut out[index]);
        }
        Ok(())
    }
}
