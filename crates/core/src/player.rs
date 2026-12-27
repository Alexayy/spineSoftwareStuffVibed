use crate::*;
use std::collections::{BTreeSet, VecDeque};
mod mix;
pub(crate) mod physics;
mod plan;
mod timing;
use mix::Sample;
pub use plan::*;
use timing::Pending;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub clip: ClipId,
    pub tick: i64,
    pub alpha: f64,
    pub additive: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlaybackEvent {
    pub track: u32,
    pub clip: ClipId,
    pub event: Event,
}

/// A single, ordered notification stream. Draining never invokes code inside the player.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Notification {
    pub sequence: u64,
    pub track: u32,
    pub clip: ClipId,
    pub tick: i64,
    pub kind: NotificationKind,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum NotificationKind {
    Started,
    LoopCompleted,
    Finished,
    Interrupted,
    Removed,
    Authored(Event),
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Transition {
    pub duration: i64,
    pub curve: Curve,
    pub hold_previous: bool,
    pub outgoing_events_until: f64,
    pub attachment_threshold: f64,
    pub order_threshold: f64,
}
impl Default for Transition {
    fn default() -> Self {
        Self {
            duration: 0,
            curve: Curve::Linear,
            hold_previous: false,
            outgoing_events_until: 0.,
            attachment_threshold: 0.5,
            order_threshold: 0.5,
        }
    }
}
impl Transition {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub fn linear(duration: i64) -> Self {
        Self {
            duration,
            ..Self::default()
        }
    }
    pub fn validate(self) -> Result<()> {
        let unit = |n: f64| (0. ..=1.).contains(&n);
        if self.duration < 0
            || !unit(self.attachment_threshold)
            || !unit(self.order_threshold)
            || !unit(self.outgoing_events_until)
        {
            return Err("Invalid transition duration or thresholds".into());
        }
        if let Curve::Bezier {
            outgoing: a,
            incoming: b,
        } = self.curve
            && (!a.into_iter().chain(b).all(unit) || a[0] > b[0] || a[1] > b[1])
        {
            return Err("Transition handles must be ordered inside the unit square".into());
        }
        Ok(())
    }
}

/// Direction belongs to an entry, so a reversed gesture can be queued
/// between two forward clips without changing the clock of the entire track.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    #[default]
    Forward,
    /// Suppress authored events, including the activation tick. Lifecycle
    /// notifications remain available.
    Reverse,
    /// Emit authored events on descending crossings, preserving ties.
    ReverseWithEvents,
}

impl Direction {
    fn is_forward(&self) -> bool {
        *self == Self::Forward
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PlayOptions {
    #[serde(skip_serializing_if = "Direction::is_forward")]
    pub direction: Direction,
    pub looping: bool,
    pub start: i64,
    pub end: Option<i64>,
    /// None uses a directional clip pair, falling back to the player default.
    pub transition: Option<Transition>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopMode {
    Hold,
    Clear,
    Fade(i64),
}

#[derive(Clone, Copy, Debug)]
struct Cursor {
    id: ClipId,
    direction: Direction,
    at: i64,
    start: i64,
    end: i64,
    looping: bool,
    finished: bool,
}
#[derive(Clone, Copy)]
struct Queued {
    cursor: Cursor,
    delay: i64,
    transition: Transition,
}
#[derive(Clone)]
struct Fade {
    from: Cursor,
    frozen: Option<Arc<Sample>>,
    elapsed: i64,
    rule: Transition,
}
#[derive(Clone)]
struct State {
    current: Cursor,
    physics_start: Option<i64>,
    queue: VecDeque<Queued>,
    fade: Option<Fade>,
    held: Arc<Sample>,
    alpha: f64,
    additive: bool,
    paused: bool,
    mask: Option<Arc<BTreeSet<Target>>>,
    // Millispeed and remainder avoid rounding drift across split updates.
    rate: u32,
    remainder: i64,
    release: Option<(i64, i64)>,
}

/// Applied after layer mixing and before constraints. A positional goal must
/// leave the animated basis intact, including during physics history replay.
#[derive(Clone, Copy)]
pub(crate) enum LocalControl {
    Full(Transform),
    Position(Point),
}

impl LocalControl {
    pub(crate) fn apply(self, local: &mut Transform) {
        match self {
            Self::Full(transform) => *local = transform,
            Self::Position(point) => [local.x, local.y] = point,
        }
    }
}

#[derive(Clone)]
pub struct Player {
    // Keyed only by immutable rig data and clock. Cloned players may reuse
    // snapshots without sharing their controls, cursors or simulation state.
    checkpoints: physics::Checkpoints,
    rig: Arc<Rig>,
    tracks: BTreeMap<u32, State>,
    default_transition: Transition,
    transitions: BTreeMap<(ClipId, ClipId), Transition>,
    skins: Vec<SkinId>,
    controls: BTreeMap<BoneId, LocalControl>,
    notifications: Vec<Notification>,
    sequence: u64,
}
const MAX_EVENTS: usize = 65536;

impl Player {
    pub fn new(rig: Arc<Rig>) -> Self {
        Self {
            rig,
            checkpoints: Default::default(),
            tracks: BTreeMap::new(),
            default_transition: Transition::default(),
            transitions: BTreeMap::new(),
            skins: vec![],
            controls: BTreeMap::new(),
            notifications: vec![],
            sequence: 0,
        }
    }
    pub fn rig(&self) -> &Rig {
        &self.rig
    }
    pub fn set_default_transition(&mut self, rule: Transition) -> Result<()> {
        rule.validate()?;
        self.default_transition = rule;
        Ok(())
    }
    pub fn set_transition(
        &mut self,
        from: ClipId,
        to: ClipId,
        rule: Option<Transition>,
    ) -> Result<()> {
        self.rig.clip(from)?;
        self.rig.clip(to)?;
        if let Some(rule) = rule {
            rule.validate()?;
            if self.transitions.len() >= MAX_TRANSITIONS
                && !self.transitions.contains_key(&(from, to))
            {
                return Err("Too many clip transitions".into());
            }
            self.transitions.insert((from, to), rule);
        } else {
            self.transitions.remove(&(from, to));
        }
        Ok(())
    }
    fn entry(
        &self,
        from: Option<ClipId>,
        clip: ClipId,
        options: PlayOptions,
        delay: i64,
    ) -> Result<Queued> {
        let duration = self.rig.clip(clip)?.duration;
        let end = options.end.unwrap_or(duration);
        if delay < 0 || options.start < 0 || options.start > end || end > duration {
            return Err("Expected a nonnegative delay and a range within the clip".into());
        }
        let transition = options
            .transition
            .or_else(|| from.and_then(|id| self.transitions.get(&(id, clip)).copied()))
            .unwrap_or(self.default_transition);
        transition.validate()?;
        Ok(Queued {
            cursor: Cursor {
                id: clip,
                direction: options.direction,
                at: if options.direction == Direction::Forward {
                    options.start
                } else {
                    end
                },
                start: options.start,
                end,
                looping: options.looping,
                finished: false,
            },
            delay,
            transition,
        })
    }
    pub fn play(&mut self, track: u32, clip: ClipId, looping: bool, fade: i64) -> Result<()> {
        self.play_with(
            track,
            clip,
            PlayOptions {
                looping,
                transition: Some(Transition::linear(fade)),
                ..Default::default()
            },
        )
    }
    pub fn play_with(&mut self, track: u32, clip: ClipId, options: PlayOptions) -> Result<()> {
        if self.tracks.len() >= 256 && !self.tracks.contains_key(&track) {
            return Err("Too many tracks".into());
        }
        let old = self.tracks.get(&track);
        let next = self.entry(old.map(|s| s.current.id), clip, options, 0)?;
        let mut pending = Pending::new(track);
        let mut state = if let Some(old) = old {
            let mut state = old.clone();
            state.queue.clear();
            state.paused = false;
            state.remainder = 0;
            state.replace(&self.rig, next, 0, &mut pending, true)?;
            state
        } else {
            State {
                current: next.cursor,
                physics_start: None,
                queue: VecDeque::new(),
                fade: None,
                held: Default::default(),
                alpha: 1.,
                additive: false,
                paused: false,
                mask: None,
                rate: 1000,
                remainder: 0,
                release: None,
            }
        };
        state.start(&self.rig, 0, &mut pending)?;
        self.commit(pending)?;
        self.tracks.insert(track, state);
        Ok(())
    }
    pub fn enqueue(
        &mut self,
        track: u32,
        clip: ClipId,
        looping: bool,
        delay: i64,
        fade: i64,
    ) -> Result<()> {
        self.enqueue_with(
            track,
            clip,
            delay,
            PlayOptions {
                looping,
                transition: Some(Transition::linear(fade)),
                ..Default::default()
            },
        )
    }
    pub fn enqueue_with(
        &mut self,
        track: u32,
        clip: ClipId,
        delay: i64,
        options: PlayOptions,
    ) -> Result<()> {
        let state = self.tracks.get(&track).ok_or("No active track")?;
        if state.queue.len() >= 4096 || state.release.is_some() {
            return Err("Track queue full or fading out".into());
        }
        let from = state.queue.back().map_or(state.current.id, |q| q.cursor.id);
        let queued = self.entry(Some(from), clip, options, delay)?;
        self.track_mut(track)?.queue.push_back(queued);
        Ok(())
    }
    pub fn configure(&mut self, track: u32, alpha: f64, additive: bool) -> Result<()> {
        if !(0. ..=1.).contains(&alpha) {
            return Err("Track alpha outside [0,1]".into());
        }
        let s = self.track_mut(track)?;
        s.alpha = alpha;
        s.additive = additive;
        Ok(())
    }
    /// Speed multiplier, quantized to 1/1000. Pause uses StopMode::Hold.
    pub fn set_speed(&mut self, track: u32, speed: f64) -> Result<()> {
        if !(0.001..=16.).contains(&speed) {
            return Err("Track speed outside [0.001,16]".into());
        }
        self.track_mut(track)?.rate = (speed * 1000.).round() as u32;
        Ok(())
    }
    fn track_mut(&mut self, track: u32) -> Result<&mut State> {
        self.tracks
            .get_mut(&track)
            .ok_or_else(|| format!("Track {track} is not playing"))
    }
    pub fn current(&self, track: u32) -> Option<ClipId> {
        self.tracks.get(&track).map(|s| s.current.id)
    }
    pub fn direction(&self, track: u32) -> Option<Direction> {
        self.tracks.get(&track).map(|s| s.current.direction)
    }
    pub fn time(&self, track: u32) -> Option<i64> {
        self.tracks.get(&track).map(|s| s.current.at)
    }
    pub fn active_tracks(&self) -> impl Iterator<Item = u32> + '_ {
        self.tracks.keys().copied()
    }
    pub fn queue_len(&self, track: u32) -> usize {
        self.tracks.get(&track).map_or(0, |s| s.queue.len())
    }
    pub fn resume(&mut self, track: u32) -> Result<()> {
        self.track_mut(track)?.paused = false;
        Ok(())
    }
    pub fn stop(&mut self, track: u32, mode: StopMode) -> Result<()> {
        let s = self.track_mut(track)?;
        match mode {
            StopMode::Hold => s.paused = true,
            StopMode::Fade(t) if t < 0 => return Err("Negative fade".into()),
            StopMode::Fade(t) if t > 0 => {
                s.queue.clear();
                s.paused = false;
                s.release = Some((0, t));
            }
            _ => {
                let mut pending = Pending::new(track);
                s.remove(0, &mut pending)?;
                self.commit(pending)?;
                self.tracks.remove(&track);
            }
        }
        Ok(())
    }
    /// Legacy immediate clear. Use stop(Clear) for notification backpressure.
    pub fn clear(&mut self, track: u32) {
        if self.stop(track, StopMode::Clear).is_err() {
            self.tracks.remove(&track);
        }
    }
    /// Reset simulated offsets at the current lowest track's clip tick. The
    /// marker belongs to this instance and entry, and clears on seek or loop.
    pub fn reset_physics(&mut self) -> Result<()> {
        let state = self
            .tracks
            .values_mut()
            .next()
            .ok_or("Play a clip before resetting physics")?;
        state.physics_start = Some(state.current.at);
        Ok(())
    }
    pub fn seek(&mut self, track: u32, tick: i64) -> Result<()> {
        let s = self.track_mut(track)?;
        if !(s.current.start..=s.current.end).contains(&tick) {
            return Err("Seek outside playback range".into());
        }
        s.physics_start = None;
        s.current.at = tick;
        s.current.finished = s.current.remaining() == 0;
        s.fade = None;
        s.release = None;
        s.held = Default::default();
        s.remainder = 0;
        Ok(())
    }
    /// Silent displacement in clip coordinates. Negative offsets move toward
    /// lower clip ticks in either direction. Always clamp to the active range.
    pub fn seek_relative(&mut self, track: u32, offset: i64) -> Result<()> {
        let c = self.track_mut(track)?.current;
        self.seek(track, c.at.saturating_add(offset).clamp(c.start, c.end))
    }
    pub fn set_skin(&mut self, skin: Option<SkinId>) -> Result<()> {
        self.set_skins(skin.as_slice())
    }
    pub fn set_skins(&mut self, skins: &[SkinId]) -> Result<()> {
        if skins.len() > 64
            || skins
                .iter()
                .any(|id| !self.rig.skins.iter().any(|s| s.id == *id))
        {
            return Err("Expected at most 64 valid skin IDs".into());
        }
        self.skins = skins.to_vec();
        Ok(())
    }
    pub fn set_control(&mut self, bone: BoneId, transform: Transform) -> Result<()> {
        self.rig.bone(bone)?;
        transform.matrix().check()?;
        self.controls.insert(bone, LocalControl::Full(transform));
        Ok(())
    }
    /// Replace the bone's previous override and pin its parent-local origin.
    /// Rotation, scale and shear continue to follow their animation tracks.
    pub fn set_position_control(&mut self, bone: BoneId, [x, y]: Point) -> Result<()> {
        self.rig.bone(bone)?;
        Transform {
            x,
            y,
            ..Default::default()
        }
        .matrix()
        .check()?;
        self.controls.insert(bone, LocalControl::Position([x, y]));
        Ok(())
    }
    pub fn clear_control(&mut self, bone: BoneId) {
        self.controls.remove(&bone);
    }

    fn commit(&mut self, mut pending: Pending) -> Result<()> {
        if self.notifications.len() + pending.items.len() > MAX_EVENTS {
            return Err("Drain notifications before playing or advancing".into());
        }
        self.sequence
            .checked_add(pending.items.len() as u64)
            .ok_or("Playback sequence exhausted")?;
        pending.items.sort_by_key(|(time, n)| (*time, n.track));
        self.notifications
            .extend(pending.items.into_iter().map(|(_, mut n)| {
                self.sequence += 1;
                n.sequence = self.sequence;
                n
            }));
        Ok(())
    }
    /// Reject oversized updates atomically, across every track.
    pub fn advance(&mut self, delta: i64) -> Result<()> {
        if delta < 0 {
            return Err("Negative advance, use seek".into());
        }
        let mut tracks = self.tracks.clone();
        let mut pending = Pending::new(0);
        let mut remove = Vec::new();
        for (&track, s) in &mut tracks {
            if s.paused {
                continue;
            }
            let n = i128::from(delta) * i128::from(s.rate) + i128::from(s.remainder);
            let dt = i64::try_from(n / 1000).map_err(|_| "Scaled time exceeds tick range")?;
            pending.track = track;
            pending.rate = i128::from(s.rate);
            pending.carry = i128::from(s.remainder);
            s.remainder = (n % 1000) as i64;
            if s.advance(&self.rig, dt, &mut pending)? {
                remove.push(track)
            }
        }
        self.commit(pending)?;
        for i in remove {
            tracks.remove(&i);
        }
        self.tracks = tracks;
        Ok(())
    }
    pub fn drain_notifications(&mut self) -> Vec<Notification> {
        std::mem::take(&mut self.notifications)
    }
    /// Compatibility helper. Drains the same queue, returning only authored keys.
    pub fn drain_events(&mut self) -> Vec<PlaybackEvent> {
        self.drain_notifications()
            .into_iter()
            .filter_map(|n| {
                if let NotificationKind::Authored(event) = n.kind {
                    Some(PlaybackEvent {
                        track: n.track,
                        clip: n.clip,
                        event,
                    })
                } else {
                    None
                }
            })
            .collect()
    }
}
