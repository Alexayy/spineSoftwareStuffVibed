//! Non-persistent view state and command adapters for the time and curve editors.
use crate::{Shared, panels::*, session::State};
use gtk::{Box as Panel, prelude::*};
use luma_core::*;
use luma_document::{
    Command,
    timeline::{Edit, all},
};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rate(pub u32, pub u32);
impl Rate {
    pub fn parse(s: &str) -> Result<Self> {
        let (a, b) = s.split_once('/').unwrap_or((s, "1"));
        let n = a
            .trim()
            .parse::<u32>()
            .map_err(|_| "Use FPS or numerator/denominator")?;
        let d = b.trim().parse::<u32>().map_err(|_| "Invalid denominator")?;
        if d == 0 || n < d || n as u64 > 240 * d as u64 {
            return Err("Use a frame rate from 1 to 240".into());
        }
        Ok(Self(n, d))
    }
    pub fn frames(self, t: i64) -> f64 {
        t as f64 * self.0 as f64 / (TICKS_PER_SECOND as f64 * self.1 as f64)
    }
    pub fn ticks(self, f: f64) -> i64 {
        (f * TICKS_PER_SECOND as f64 * self.1 as f64 / self.0 as f64).round() as i64
    }
    pub fn label(self) -> String {
        if self.1 == 1 {
            self.0.to_string()
        } else {
            format!("{}/{}", self.0, self.1)
        }
    }
    pub fn snap(self, t: i64) -> i64 {
        self.ticks(self.frames(t).round())
    }
}
#[derive(Clone, Copy)]
pub struct Handle {
    pub component: usize,
    pub track: TrackId,
    pub index: usize,
    pub incoming: bool,
    pub bounds: (f64, f64),
}
#[derive(Clone, Debug)]
enum Item {
    Key(Target, Key),
    Event(Event),
}
impl Item {
    fn tick(&self) -> i64 {
        match self {
            Self::Key(_, k) => k.tick,
            Self::Event(e) => e.tick,
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
enum Topology {
    Mesh(Vec<VertexId>),
    Auxiliary(Vec<Point>),
}
#[derive(Clone, Debug)]
struct Clipboard {
    rig: RigId,
    source: BoneId,
    items: Vec<Item>,
    topology: Vec<(AttachmentId, Topology)>,
}
#[derive(Clone, Copy)]
pub enum OverviewDrag {
    Zoom { anchor: i64, original: (i64, i64) },
    Pan { anchor: i64, original: (i64, i64) },
    Left { end: i64, offset: i64 },
    Right { start: i64, offset: i64 },
}
pub struct Timing {
    pub focus: Option<Target>,
    pub component: usize,
    copied_curve: Option<Curve>,
    pub parameter: Option<(ConstraintId, Parameter)>,
    pub overview: Option<OverviewDrag>,
    pub rate: Rate,
    pub selection: BTreeSet<KeyId>,
    pub view: Option<(i64, i64)>,
    pub range: Option<(i64, i64)>,
    pub snap: bool,
    pub stepped: bool,
    pub follow: bool,
    pub seconds: bool,
    pub overlay: bool,
    pub linked_handles: bool,
    drafts: [Option<String>; 5],
    pub filtered: bool,
    isolated: BTreeSet<TrackId>,
    row_type: usize,
    search: String,
    pub extend: bool,
    pub ripple: bool,
    pub pointer: Point,
    pub handle: Option<Handle>,
    pub marquee: Option<(Point, Point)>,
    pub value_zoom: f64,
    pub value_offset: f64,
    pub clock: i64,
    pub span_start: i64,
    pub span_end: Option<i64>,
    pub ghost_before: u32,
    pub ghost_after: u32,
    pub ghost_step: u32,
    pub ghost_alpha: f64,
    pub ghost_wrap: bool,
    pub ghost_keys: bool,
    pub ghost_tint: bool,
    pub ghost_front: bool,
    pub ghost_selected: bool,
    pub ghost_anchor: bool,
    pub ghost_offset: Point,
    clipboard: Option<Clipboard>,
}
impl Default for Timing {
    fn default() -> Self {
        Self {
            rate: Rate(30, 1),
            focus: None,
            component: 0,
            copied_curve: None,
            parameter: None,
            selection: Default::default(),
            overview: None,
            view: None,
            range: None,
            snap: true,
            stepped: false,
            follow: true,
            seconds: false,
            overlay: false,
            linked_handles: false,
            drafts: Default::default(),
            filtered: false,
            isolated: BTreeSet::new(),
            row_type: 0,
            search: String::new(),
            extend: false,
            ripple: false,
            pointer: [0.; 2],
            handle: None,
            marquee: None,
            value_zoom: 1.,
            value_offset: 0.,
            clock: 0,
            span_start: 0,
            span_end: None,
            ghost_before: 1,
            ghost_after: 1,
            ghost_step: 4,
            ghost_alpha: 0.18,
            ghost_wrap: false,
            ghost_keys: false,
            ghost_tint: true,
            ghost_front: false,
            ghost_selected: false,
            ghost_anchor: false,
            ghost_offset: [0.; 2],
            clipboard: None,
        }
    }
}
impl Timing {
    pub fn reset_clip(&mut self) {
        self.focus = None;
        self.component = 0;
        self.parameter = None;
        self.selection.clear();
        self.isolated.clear();
        self.drafts = Default::default();
        self.overview = None;
        self.view = None;
        self.range = None;
        self.span_start = 0;
        self.span_end = None;
        self.handle = None;
        self.marquee = None;
    }
    pub fn window(&self, end: i64) -> (i64, i64) {
        self.view
            .filter(|&(a, b)| a >= 0 && b > a && b <= end)
            .unwrap_or((0, end.max(1)))
    }
    pub fn playback(&self, end: i64) -> (i64, i64) {
        self.range
            .filter(|&(a, b)| a >= 0 && b > a && b <= end)
            .unwrap_or((0, end))
    }
    pub fn zoom(&mut self, end: i64, anchor: f64, scale: f64, pan: f64) {
        if end <= 1 {
            return;
        }
        let (a, b) = self.window(end);
        let len = (b - a) as f64;
        let new = (len * scale).round().clamp(1., end as f64) as i64;
        let start =
            (a + (anchor * (len - new as f64) + pan * len).round() as i64).clamp(0, end - new);
        self.view = (new < end).then_some((start, start + new));
    }
}
// Validated clips keep tracks and events sorted. Include all coincident
// events at either boundary and skip the whole current tick when stepping.
pub(crate) fn in_span<T>(items: &[T], a: i64, b: i64, tick: impl Fn(&T) -> i64) -> &[T] {
    let lo = items.partition_point(|item| tick(item) < a);
    let count = items[lo..].partition_point(|item| tick(item) <= b);
    &items[lo..lo + count]
}

fn adjacent_tick<T>(items: &[T], at: i64, next: bool, tick: impl Fn(&T) -> i64) -> Option<i64> {
    let index = if next {
        items.partition_point(|item| tick(item) <= at)
    } else {
        items
            .partition_point(|item| tick(item) < at)
            .checked_sub(1)?
    };
    items.get(index).map(tick)
}

impl State {
    pub fn active_target(&self) -> Target {
        self.timing.focus.unwrap_or(Target::Bone {
            bone: self.bone,
            channel: self.channel,
        })
    }
    pub fn focus_curve(&mut self, target: Option<Target>) {
        let target = target.filter(|t| !matches!(t, Target::Bone { .. }));
        if self.timing.focus != target {
            self.timing.component = 0;
            self.timing.focus = target;
        }
    }
    pub fn graph_edit(&self, edit: Edit) -> Edit {
        if !self.graph
            || !matches!(
                self.timing.focus,
                Some(Target::Tint { .. } | Target::Dark { .. } | Target::Deform { .. })
            )
        {
            return edit;
        }
        let index = self.timing.component;
        match edit {
            Edit::Adjust { multiply, add } => Edit::AdjustComponent {
                index,
                multiply,
                add,
            },
            Edit::Curve { curve } => Edit::CurveComponent { index, curve },
            Edit::Smooth => Edit::SmoothComponent { index },
            _ => edit,
        }
    }
    pub fn visible_track(&self, t: &Track) -> bool {
        if !self.timing.isolated.is_empty() {
            return self.timing.isolated.contains(&t.id);
        }
        let family = match t.target {
            Target::Bone { .. } => 1,
            Target::Tint { .. }
            | Target::Dark { .. }
            | Target::Order
            | Target::Attachment { .. } => 2,
            Target::Deform { .. } => 3,
            Target::Mix { .. } | Target::Parameter { .. } => 4,
            Target::Sequence { .. } => 5,
        };
        (self.timing.search.is_empty()
            || track_name(self.rig(), t)
                .to_lowercase()
                .contains(&self.timing.search))
            && (self.timing.row_type == 0 || self.timing.row_type == family)
            && (!self.timing.filtered
                || matches!(t.target,Target::Bone{bone,..} if self.is_selected(bone)))
    }
    fn include_events_in_selection(&self) -> bool {
        !self.timing.filtered
            && self.timing.isolated.is_empty()
            && self.timing.row_type == 0
            && self.timing.search.is_empty()
    }
    fn isolate_tracks(&mut self) -> Result<()> {
        if self.timing.isolated.is_empty() {
            let c = self.clip().ok_or("Select an animation")?;
            let ids: BTreeSet<_> = c
                .tracks
                .iter()
                .filter(|t| t.keys.iter().any(|k| self.timing.selection.contains(&k.id)))
                .map(|t| t.id)
                .collect();
            if ids.is_empty() {
                return Err("Select at least one channel or key".into());
            }
            self.timing.isolated = ids;
        } else {
            self.timing.isolated.clear();
        }
        self.offset = 0;
        self.select_keys([]);
        Ok(())
    }
    fn set_key_tick(&mut self, id: KeyId, at: i64) -> Result<()> {
        if !(0..=86400 * TICKS_PER_SECOND).contains(&at) || self.selection_keys() != [id] {
            return Err("Select a single key and enter a valid tick".into());
        }
        let old = all(self.clip().ok_or("Choose an animation")?)
            .find(|(k, _)| *k == id)
            .ok_or("Key changed")?
            .1;
        if old != at {
            self.timing_edit(
                Edit::Retime {
                    pivot: old,
                    delta: at - old,
                    scale: 1.,
                    ripple: self.timing.ripple,
                    extend: self.timing.extend,
                },
                false,
            )?;
        }
        self.seek(at);
        self.select_keys([id]);
        self.follow_playhead();
        Ok(())
    }
    pub fn frame_step(&mut self, direction: i64) {
        let r = self.timing.rate;
        let near = r.frames(self.tick).round();
        let here = r.ticks(near);
        let n = if (here - self.tick) * direction > 0 {
            near
        } else {
            near + direction as f64
        };
        self.seek(r.ticks(n));
        self.follow_playhead();
    }
    pub fn jump_key(&mut self, next: bool) -> Result<()> {
        let c = self.clip().ok_or("Select a clip")?;
        let event = if self.include_events_in_selection() {
            adjacent_tick(&c.events, self.tick, next, |e| e.tick)
        } else {
            None
        };
        let keys = c
            .tracks
            .iter()
            .filter(|t| self.visible_track(t))
            .filter_map(|t| adjacent_tick(&t.keys, self.tick, next, |k| k.tick))
            .chain(event);
        let at = if next { keys.min() } else { keys.max() }.ok_or("No further key")?;
        self.seek(at);
        self.follow_playhead();
        Ok(())
    }
    fn jump_event(&mut self, next: bool) -> Result<()> {
        let events = &self.clip().ok_or("Select a clip")?.events;
        let current = self
            .selected_key
            .and_then(|id| events.iter().position(|e| e.id == id));
        let index = if next {
            current.map_or_else(|| events.partition_point(|e| e.tick < self.tick), |i| i + 1)
        } else {
            current
                .unwrap_or_else(|| events.partition_point(|e| e.tick <= self.tick))
                .checked_sub(1)
                .ok_or("No previous event")?
        };
        let e = events.get(index).ok_or("No next event")?;
        let (tick, id) = (e.tick, e.id);
        self.seek(tick);
        self.select_keys([id]);
        self.follow_playhead();
        Ok(())
    }
    fn fit_keys(&mut self) -> Result<()> {
        let clip = self.clip().ok_or("Select a clip")?;
        let mut times = all(clip)
            .filter(|(id, _)| self.timing.selection.contains(id))
            .map(|(_, t)| t);
        let first = times.next().ok_or("Select keys to frame")?;
        let (lo, hi) = times.fold((first, first), |(a, b), t| (a.min(t), b.max(t)));
        let padding = ((hi - lo) / 12).max(self.timing.rate.ticks(1.));
        self.timing.view = Some(((lo - padding).max(0), (hi + padding).min(clip.duration)));
        self.timing.value_zoom = 1.;
        self.timing.value_offset = 0.;
        self.refresh();
        Ok(())
    }
    pub fn follow_playhead(&mut self) {
        if !self.timing.follow || (self.input.is_some() && self.timing.overview.is_some()) {
            return;
        }
        let end = self.clip().map_or(0, |c| c.duration);
        let (a, b) = self.timing.window(end);
        if self.tick < a || self.tick > b {
            let width = b - a;
            let start = (self.tick - width / 5).clamp(0, (end - width).max(0));
            self.timing.view = Some((start, start + width))
        }
    }
    pub fn selection_keys(&self) -> Vec<KeyId> {
        if !self.timing.selection.is_empty() {
            self.timing.selection.iter().copied().collect()
        } else {
            self.selected_key.into_iter().collect()
        }
    }
    pub fn select_keys(&mut self, ids: impl IntoIterator<Item = KeyId>) {
        self.timing.selection = ids.into_iter().collect();
        self.selected_key = self.timing.selection.first().copied();
        self.refresh()
    }
    pub fn select_span(&mut self, mode: &str) -> Result<()> {
        let c = self.clip().ok_or("Select a clip")?;
        let (start, end) = if mode == "Range" {
            (
                self.timing.span_start,
                self.timing.span_end.unwrap_or(c.duration),
            )
        } else {
            (0, c.duration)
        };
        if start > end {
            return Err("Range starts after its end".into());
        }
        let mut ids = Vec::new();
        for t in &c.tracks {
            if (mode == "Channel" && t.target != self.active_target())
                || (mode != "Channel" && !self.visible_track(t))
            {
                continue;
            }
            ids.extend(
                in_span(&t.keys, start, end, |k| k.tick)
                    .iter()
                    .map(|k| k.id),
            );
        }
        if mode != "Channel" && self.include_events_in_selection() {
            ids.extend(
                in_span(&c.events, start, end, |e| e.tick)
                    .iter()
                    .map(|e| e.id),
            );
        }
        self.select_keys(ids);
        if self.timing.selection.is_empty() {
            return Err("No keys in this selection".into());
        }
        Ok(())
    }
    pub fn guard_timing_edit(&self, ripple: bool) -> Result<()> {
        if self.view.locked.is_empty() {
            return Ok(());
        }
        let c = self.clip().ok_or("Choose an animation")?;
        let keys: BTreeSet<_> = self.selection_keys().into_iter().collect();
        let last = if ripple {
            all(c)
                .filter(|(id, _)| keys.contains(id))
                .map(|(_, tick)| tick)
                .max()
        } else {
            None
        };
        if c.tracks.iter().any(|t| {
            matches!(t.target,Target::Bone{bone,..} if self.view.locked.contains(&bone))
                && t.keys
                    .iter()
                    .any(|k| keys.contains(&k.id) || last.is_some_and(|v| k.tick > v))
        }) {
            return Err("The edit affects a locked bone".into());
        }
        Ok(())
    }
    pub fn timing_edit(&mut self, edit: Edit, preview: bool) -> Result<()> {
        self.guard_timing_edit(matches!(edit, Edit::Retime { ripple: true, .. }))?;
        let clip = self.clip.ok_or("Select a clip")?;
        let keys = self.selection_keys();
        if keys.is_empty() {
            return Err("Select one or more keys first".into());
        }
        let cmd = Command::EditTimeline {
            rig: self.rig,
            clip,
            keys,
            edit: self.graph_edit(edit),
        };
        let before = self.clip().map(|c| all(c).count()).unwrap_or_default();
        if preview {
            let p = self.doc.apply(self.doc.revision(), &[cmd], true)?;
            let n = all(p.rig(self.rig)?.clip(clip)?).count();
            self.status =
                format!("Dry run   {before} keys and events → {n}. No changes committed.");
        } else {
            self.apply(&[cmd])?;
            let after = all(self.rig().clip(clip)?).count();
            self.status = format!("Edited clip   {before} keys and events → {after}");
        }
        Ok(())
    }
    pub fn copy_keys(&mut self, cut: bool) -> Result<()> {
        if cut {
            self.guard_timing_edit(false)?;
        }
        let c = self.clip().ok_or("Select a clip")?;
        let keys: BTreeSet<_> = self.selection_keys().into_iter().collect();
        let mut items = vec![];
        let mut topology = vec![];
        for t in &c.tracks {
            let n = items.len();
            items.extend(
                t.keys
                    .iter()
                    .filter(|k| keys.contains(&k.id))
                    .map(|k| Item::Key(t.target, k.clone())),
            );
            if items.len() > n
                && let Target::Deform { attachment } = t.target
            {
                topology.push((attachment, self.topology(attachment)?));
            }
        }
        items.extend(
            c.events
                .iter()
                .filter(|e| keys.contains(&e.id))
                .cloned()
                .map(Item::Event),
        );
        if items.is_empty() {
            return Err("Select keys to copy".into());
        }
        let n = items.len();
        let source = if let Item::Key(Target::Bone { bone, .. }, _) = items[0] {
            bone
        } else {
            self.bone
        };
        self.timing.clipboard = Some(Clipboard {
            rig: self.rig,
            source,
            items,
            topology,
        });
        if cut {
            self.timing_edit(Edit::Delete, false)?;
        }
        self.refresh();
        self.status = format!("{} {n} keys", if cut { "Cut" } else { "Copied" });
        Ok(())
    }
    fn topology(&self, id: AttachmentId) -> Result<Topology> {
        let shape = |id| {
            self.rig()
                .attachments
                .iter()
                .find(|a| a.id == id)
                .map(|a| &a.shape)
        };
        let s = match shape(id) {
            Some(Shape::Linked { source, .. }) => shape(*source),
            other => other,
        };
        match s {
            Some(Shape::Mesh { vertices, .. }) => {
                Ok(Topology::Mesh(vertices.iter().map(|v| v.id).collect()))
            }
            Some(a) if a.control_points().is_some() => {
                Ok(Topology::Auxiliary(a.control_points().unwrap().0.to_vec()))
            }
            _ => Err("Mesh no longer exists".into()),
        }
    }
    pub fn paste_keys(&mut self) -> Result<()> {
        let clip = self.clip().ok_or("Select a clip")?;
        let cb = self.timing.clipboard.as_ref().ok_or("Copy keys first")?;
        let start = cb
            .items
            .iter()
            .map(Item::tick)
            .min()
            .ok_or("Copy keys first")?;
        for (id, vertices) in &cb.topology {
            if &self.topology(*id)? != vertices {
                return Err("Mesh topology changed since copy".into());
            }
        }
        let single = cb
            .items
            .iter()
            .all(|k| matches!(k,Item::Key(Target::Bone{bone,..},_) if *bone==cb.source));
        if !single && cb.rig != self.rig {
            return Err("Use clip transfer for another rig or copy just one bone".into());
        }
        let mut edits = Vec::new();
        let mut end = clip.duration;
        let mut targets = vec![];
        let mut events = vec![];
        for i in &cb.items {
            let tick = self.tick + i.tick() - start;
            end = end.max(tick);
            match i {
                Item::Key(target, k) => {
                    let mut target = *target;
                    if single && let Target::Bone { bone, .. } = &mut target {
                        *bone = self.bone;
                    }
                    if matches!(target,Target::Bone{bone,..} if self.view.locked.contains(&bone)) {
                        return Err("Unlock the target bone before pasting".into());
                    }
                    if clip
                        .tracks
                        .iter()
                        .any(|t| t.target == target && t.keys.iter().any(|k| k.tick == tick))
                    {
                        return Err(
                            "Paste conflicts with an existing key. Choose another time".into()
                        );
                    }
                    edits.push(Command::InsertKey {
                        rig: self.rig,
                        clip: clip.id,
                        target,
                        key: Key {
                            id: KeyId::new(),
                            tick,
                            ..k.clone()
                        },
                    });
                    targets.push((target, tick));
                }
                Item::Event(e) => {
                    let id = KeyId::new();
                    events.push(id);
                    edits.push(Command::AddEvent {
                        rig: self.rig,
                        clip: clip.id,
                        event: Event {
                            audio: e.audio.clone(),
                            id,
                            tick,
                            name: e.name.clone(),
                        },
                    });
                }
            }
        }
        if end > clip.duration {
            if !self.timing.extend {
                return Err("Paste exceeds clip duration. Enable extension in Keys".into());
            }
            edits.push(Command::Duration {
                rig: self.rig,
                clip: clip.id,
                duration: end,
            });
        }
        self.apply(&edits)?;
        for (target, tick) in targets {
            let Some(t) = self
                .clip()
                .and_then(|c| c.tracks.iter().find(|t| t.target == target))
            else {
                continue;
            };
            if let Some(k) = t.keys.iter().find(|k| k.tick == tick) {
                events.push(k.id)
            }
        }
        self.select_keys(events);
        Ok(())
    }
    pub fn key_pose(&mut self, whole: bool, rest: bool) -> Result<()> {
        let mut edit = Vec::new();
        let id = self.clip.ok_or("Select a clip")?;
        let r = self.source().rig(self.rig)?;
        let c = r.clip(id)?;
        for b in r.bones.iter().filter(|b| whole || self.is_selected(b.id)) {
            if self.view.locked.contains(&b.id) {
                return Err("Unlock the selected bones before keying the pose".into());
            }
            for channel in Channel::ALL {
                let value = if rest {
                    channel.identity()
                } else {
                    c.sample(b.id, channel, self.tick)
                        .unwrap_or(channel.identity())
                };
                let curve = c
                    .tracks
                    .iter()
                    .find(|t| {
                        t.target
                            == Target::Bone {
                                bone: b.id,
                                channel,
                            }
                    })
                    .and_then(|t| t.keys.iter().find(|k| k.tick == self.tick))
                    .map_or(self.curve, |k| k.curve);
                edit.push(Command::SetKey {
                    rig: r.id,
                    clip: id,
                    bone: b.id,
                    channel,
                    tick: self.tick,
                    value,
                    curve,
                });
            }
        }
        if !whole && self.staged.keys().any(|(b, _)| !self.is_selected(*b)) {
            return Err("Commit pending edits on other bones first".into());
        }
        self.commit(&edit)
    }
}

pub(crate) fn track_name(r: &Rig, t: &Track) -> String {
    let slot = |id| {
        r.slots
            .iter()
            .find(|x| x.id == id)
            .map_or("?", |x| x.name.as_str())
    };
    let art = |id| {
        r.attachments
            .iter()
            .find(|x| x.id == id)
            .map_or("?", |x| x.name.as_str())
    };
    match t.target {
        Target::Bone { bone, channel } => format!(
            "{}   {channel:?}",
            r.bone(bone).map_or("?", |b| b.name.as_str())
        ),
        Target::Order => "Draw order".into(),
        Target::Tint { slot: id } => format!("Tint   {}", slot(id)),
        Target::Dark { slot: id } => format!("Dark tint   {}", slot(id)),
        Target::Attachment { slot: id } => format!("Art   {}", slot(id)),
        Target::Parameter {
            constraint,
            parameter,
        } => format!(
            "{parameter:?}   {}",
            r.constraints
                .iter()
                .find(|v| v.id == constraint)
                .map_or("?", |v| v.name.as_str())
        ),
        Target::Mix { constraint } => format!(
            "Mix   {}",
            r.constraints
                .iter()
                .find(|v| v.id == constraint)
                .map_or("?", |v| v.name.as_str())
        ),
        Target::Sequence { attachment } => format!("Sequence   {}", art(attachment)),
        Target::Deform { attachment } => format!("Deform   {}", art(attachment)),
    }
}
fn numeric(s: &str) -> Result<f64> {
    s.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or("Enter a finite number".into())
}
pub fn toggle(
    panel: &Panel,
    st: &Shared,
    label: &str,
    on: bool,
    update: impl Fn(&mut State) + 'static,
) {
    let b = button(panel, st, label, move |s| {
        update(s);
        s.refresh();
        Ok(())
    });
    b.set_hexpand(true);
    if on {
        b.add_css_class("chosen")
    }
}
fn input(panel: &Panel, placeholder: &str, value: &str) -> gtk::Entry {
    let e = gtk::Entry::builder()
        .width_chars(4)
        .max_width_chars(10)
        .placeholder_text(placeholder)
        .text(value)
        .hexpand(true)
        .build();
    e.update_property(&[gtk::accessible::Property::Label(placeholder)]);
    e.set_tooltip_text(Some(placeholder));
    panel.append(&e);
    e
}
// GTK reconstructs the inspector after a user toggles a setting. Keep the
// uncommitted text, including partially typed values, separate from the model.
fn draft(
    panel: &Panel,
    st: &Shared,
    time: &Timing,
    index: usize,
    name: &str,
    default: &str,
) -> gtk::Entry {
    let e = input(
        panel,
        name,
        time.drafts[index].as_deref().unwrap_or(default),
    );
    let state = st.clone();
    e.connect_changed(move |e| {
        if let Ok(mut s) = state.try_borrow_mut() {
            s.timing.drafts[index] = Some(e.text().to_string())
        }
    });
    e
}

struct Eligibility {
    key: bool,
    scalar: bool,
    continuous: bool,
    bone: bool,
    cycle: bool,
}
fn eligibility(c: &Clip, ids: &BTreeSet<KeyId>) -> Eligibility {
    let key = !ids.is_empty() && !c.events.iter().any(|e| ids.contains(&e.id));
    let mut scalar = key;
    let mut continuous = key;
    let mut bone = false;
    let mut cycle = key;
    if key {
        for t in &c.tracks {
            let n = t.keys.iter().filter(|k| ids.contains(&k.id)).count();
            if n == 0 {
                continue;
            }
            let is_bone = matches!(t.target, Target::Bone { .. });
            bone |= is_bone;
            scalar &= is_bone || matches!(t.target, Target::Mix { .. } | Target::Parameter { .. });
            continuous &= matches!(
                t.target,
                Target::Mix { .. }
                    | Target::Parameter { .. }
                    | Target::Bone { .. }
                    | Target::Tint { .. }
                    | Target::Dark { .. }
                    | Target::Deform { .. }
            );
            cycle &= continuous
                && n == t.keys.len()
                && n > 1
                && t.keys[0].tick == 0
                && t.keys[n - 1].tick == c.duration
                && t.keys[0].value == t.keys[n - 1].value;
        }
    }
    Eligibility {
        key,
        scalar,
        continuous,
        bone,
        cycle,
    }
}
pub fn inspector(panel: &Panel, st: &Shared, s: &State) {
    clear(panel);
    let time = &s.timing;
    let rate = time.rate;
    title(panel, "TIME   /   AUTHORING GRID");
    field(panel, st, "FPS", &rate.label(), |s, v| {
        s.timing.rate = Rate::parse(v)?;
        s.timing.drafts = Default::default();
        s.refresh();
        Ok(())
    });
    let Some(c) = s.clip() else {
        panel.append(&text("Select an animation to edit keys."));
        return;
    };
    let any = !time.selection.is_empty();
    let mut eligible = eligibility(c, &time.selection);
    if let Some(t) = c.tracks.iter().find(|t| t.target == s.active_target()) {
        let count = t.keys.first().map_or(0, |k| k.value.component_count());
        if count > 1 {
            title(panel, "GRAPH   /   COMPONENT");
            let label = text(&track_name(s.rig(), t));
            label.set_max_width_chars(24);
            label.set_tooltip_text(Some(&track_name(s.rig(), t)));
            panel.append(&label);
            let color = matches!(t.target, Target::Tint { .. } | Target::Dark { .. });
            if !color {
                field(
                    panel,
                    st,
                    "Point",
                    &(1 + time.component / 2).to_string(),
                    move |s, v| {
                        let number = v
                            .parse::<usize>()
                            .map_err(|_| "Enter a whole point number")?;
                        if !(1..=count / 2).contains(&number) {
                            return Err(format!("Choose point 1 to {}", count / 2));
                        }
                        s.timing.component = 2 * (number - 1) + s.timing.component % 2;
                        s.graph = true;
                        s.refresh();
                        Ok(())
                    },
                );
            }
            let labels: &[&str] = if color {
                &["Red", "Green", "Blue", "Alpha"]
            } else {
                &["X", "Y"]
            };
            let line = row();
            for (i, &name) in labels.iter().enumerate() {
                let index = if color { i } else { time.component / 2 * 2 + i };
                let b = button(&line, st, name, move |s| {
                    s.timing.component = index;
                    s.graph = true;
                    s.refresh();
                    Ok(())
                });
                b.set_hexpand(true);
                if time.component == index && s.graph {
                    b.add_css_class("chosen");
                }
            }
            panel.append(&line);
            if s.graph {
                eligible.scalar = eligible.continuous
                    && t.keys
                        .iter()
                        .filter(|k| time.selection.contains(&k.id))
                        .count()
                        == time.selection.len();
                eligible.continuous = eligible.scalar;
                eligible.key = eligible.scalar;
            } else {
                panel.append(&text("Dope sheet edits all components."));
            }
        }
    }
    field(panel, st, "Tick", &s.tick.to_string(), |s, v| {
        s.seek(v.parse().map_err(|_| "Enter a tick")?);
        s.follow_playhead();
        Ok(())
    });
    let line = row();
    toggle(&line, st, "Snap", time.snap, |s| s.timing.snap ^= true);
    toggle(&line, st, "Seconds", time.seconds, |s| {
        s.timing.seconds ^= true
    });
    toggle(&line, st, "Follow", time.follow, |s| {
        s.timing.follow ^= true
    });
    panel.append(&line);
    let line = row();
    button(&line, st, "‹ Key", |s| s.jump_key(false)).set_hexpand(true);
    button(&line, st, "Key ›", |s| s.jump_key(true)).set_hexpand(true);
    button(&line, st, "Fit keys", State::fit_keys).set_sensitive(any);
    button(&line, st, "Fit time", |s| {
        s.timing.view = None;
        s.timing.value_zoom = 1.;
        s.timing.value_offset = 0.;
        s.refresh();
        Ok(())
    })
    .set_hexpand(true);
    panel.append(&line);
    title(panel, "POSE   /   INSERT TRANSFORM KEYS");
    let line = row();
    button(&line, st, "Selected", |s| s.key_pose(false, false)).set_hexpand(true);
    button(&line, st, "Whole rig", |s| s.key_pose(true, false)).set_hexpand(true);
    button(&line, st, "Rest", |s| s.key_pose(false, true))
        .set_tooltip_text(Some("Key setup values for selected bones"));
    panel.append(&line);
    title(
        panel,
        &format!("{} KEYS    /    RANGE IN FRAMES", s.timing.selection.len()),
    );
    let line = row();
    let start = draft(
        &line,
        st,
        time,
        0,
        "Start frame",
        &format!("{:.8}", rate.frames(time.span_start)),
    );
    let end = draft(
        &line,
        st,
        time,
        1,
        "End frame",
        &format!("{:.8}", rate.frames(time.span_end.unwrap_or(c.duration))),
    );
    let markers = row();
    for (name, entry) in [("Mark in", start.clone()), ("Mark out", end.clone())] {
        let state = st.clone();
        let button = gtk::Button::with_label(name);
        button.connect_clicked(move |_| {
            let frame = {
                let s = state.borrow();
                s.timing.rate.frames(s.tick)
            };
            entry.set_text(&format!("{frame:.8}"));
        });
        button.set_hexpand(true);
        markers.append(&button);
    }
    button(&markers, st, "Full span", |s| {
        s.timing.range = None;
        s.timing.drafts[0] = None;
        s.timing.drafts[1] = None;
        s.timing.span_start = 0;
        s.timing.span_end = None;
        s.refresh();
        Ok(())
    })
    .set_hexpand(true);
    let bounds = move |s: &State| -> Result<(i64, i64)> {
        let a = s.timing.rate.ticks(numeric(&start.text())?);
        let b = s.timing.rate.ticks(numeric(&end.text())?);
        if a < 0 || a > b || b > s.clip().ok_or("Select a clip")?.duration {
            return Err("Choose a range inside the clip".into());
        }
        Ok((a, b))
    };
    let range = bounds.clone();
    button(&line, st, "Select", move |s| {
        let (a, b) = range(s)?;
        s.timing.span_start = a;
        s.timing.span_end = Some(b);
        s.select_span("Range")
    });
    panel.append(&line);
    panel.append(&markers);
    let line = row();
    let b = button(
        &line,
        st,
        if time.range.is_some() {
            "Clear loop"
        } else {
            "Loop range"
        },
        move |s| {
            s.timing.range = if s.timing.range.is_some() {
                None
            } else {
                let (a, b) = bounds(s)?;
                if a == b {
                    return Err("Empty loop range".into());
                }
                s.timing.span_start = a;
                s.timing.span_end = Some(b);
                if s.playing {
                    s.seek(a)
                }
                Some((a, b))
            };
            s.refresh();
            Ok(())
        },
    );
    if time.range.is_some() {
        b.add_css_class("chosen")
    }
    for name in ["Channel", "All"] {
        let b = button(&line, st, name, move |s| s.select_span(name));
        b.set_hexpand(true);
        b.set_sensitive(
            name != "Channel" || c.tracks.iter().any(|t| t.target == s.active_target()),
        );
    }
    panel.append(&line);
    let line = row();
    toggle(&line, st, "Selected bones", time.filtered, |s| {
        s.timing.filtered ^= true;
        s.timing.row_type = 0;
        s.timing.isolated.clear();
        s.offset = 0;
        s.select_keys([])
    });
    toggle(&line, st, "Overlay curves", time.overlay, |s| {
        s.timing.overlay ^= true;
        s.graph = true
    });
    panel.append(&line);
    let line = row();
    field(panel, st, "Find rows", &time.search, |s, v| {
        s.timing.search = v.to_lowercase();
        s.timing.isolated.clear();
        s.offset = 0;
        s.select_keys([]);
        Ok(())
    });
    let list = gtk::DropDown::from_strings(&[
        "All rows",
        "Bones",
        "Slots",
        "Deforms",
        "Solvers",
        "Sequences",
    ]);
    list.update_property(&[gtk::accessible::Property::Label("Timeline row filter")]);
    list.set_selected(time.row_type as u32);
    list.set_sensitive(time.isolated.is_empty());
    let state = st.clone();
    list.connect_selected_notify(move |list| {
        let mut s = state.borrow_mut();
        s.timing.row_type = list.selected() as usize;
        s.timing.filtered = false;
        s.offset = 0;
        s.select_keys([]);
    });
    pack(&line, &list);
    let isolated = !time.isolated.is_empty();
    let b = button(
        &line,
        st,
        if isolated {
            "Release rows"
        } else {
            "Isolate rows"
        },
        State::isolate_tracks,
    );
    if isolated {
        b.add_css_class("chosen")
    }
    b.set_sensitive(
        isolated
            || c.tracks
                .iter()
                .any(|t| t.keys.iter().any(|k| time.selection.contains(&k.id))),
    );
    panel.append(&line);
    if let [id] = s.selection_keys().as_slice()
        && let Some((id, tick)) = all(c).find(|(k, _)| k == id)
    {
        field(panel, st, "Key tick", &tick.to_string(), move |s, v| {
            s.set_key_tick(id, v.parse().map_err(|_| "Enter a whole tick number")?)
        });
        if let Some(k) = c.tracks.iter().flat_map(|t| &t.keys).find(|k| k.id == id)
            && eligible.scalar
            && let Some(v) = k.value.component(time.component)
        {
            let index = time.component;
            let curve = k.curve_for(index);
            if k.automatic.contains(&index) {
                panel.append(&text("Automatic tangents"));
            }
            if let Curve::Bezier { outgoing, incoming } = curve {
                for (i, label) in ["Out x, y", "In x, y"].into_iter().enumerate() {
                    let [x, y] = [outgoing, incoming][i];
                    field(panel, st, label, &format!("{x}, {y}"), move |s, v| {
                        if s.selection_keys() != [id] || s.timing.component != index {
                            return Err("Selection changed".into());
                        }
                        let (x, y) = v.split_once(',').ok_or("Enter x, y")?;
                        let mut points = [outgoing, incoming];
                        points[i] = [numeric(x.trim())?, numeric(y.trim())?];
                        s.timing_edit(
                            Edit::Curve {
                                curve: Curve::Bezier {
                                    outgoing: points[0],
                                    incoming: points[1],
                                },
                            },
                            false,
                        )
                    });
                }
            }
            button(panel, st, "Copy curve", move |s| {
                s.timing.copied_curve = Some(curve);
                s.refresh();
                Ok(())
            });
            field(panel, st, "Raw value", &v.to_string(), move |s, v| {
                if s.selection_keys() != [id] {
                    return Err("Key selection changed".into());
                }
                s.timing_edit(
                    Edit::Adjust {
                        multiply: 0.,
                        add: numeric(v)?,
                    },
                    false,
                )
            });
        }
    }
    let line = row();
    for name in ["Cut", "Copy", "Paste", "Delete"] {
        let b = button(&line, st, name, move |s| match name {
            "Cut" => s.copy_keys(true),
            "Copy" => s.copy_keys(false),
            "Paste" => s.paste_keys(),
            _ => s.timing_edit(Edit::Delete, false),
        });
        b.set_hexpand(true);
        b.set_sensitive(if name == "Paste" {
            time.clipboard.is_some()
        } else {
            any
        });
    }
    panel.append(&line);
    title(panel, "RETIME   /   OFFSET, SCALE, PIVOT");
    let line = row();
    let shift = draft(&line, st, time, 2, "Offset in frames", "0");
    let scale = draft(&line, st, time, 3, "Time multiplier", "1");
    let pivot = draft(
        &line,
        st,
        time,
        4,
        "Pivot frame",
        &format!("{:.8}", rate.frames(s.tick)),
    );
    panel.append(&line);
    let line = row();
    button(&line, st, "Use playhead", |s| {
        s.timing.drafts[4] = None;
        s.refresh();
        Ok(())
    })
    .set_tooltip_text(Some("Follow the playhead for the retime pivot"));
    toggle(&line, st, "Ripple", time.ripple, |s| {
        s.timing.ripple ^= true
    });
    toggle(&line, st, "Extend", time.extend, |s| {
        s.timing.extend ^= true
    });
    panel.append(&line);
    let line = row();
    for name in ["Check", "Apply", "Cycle", "Clone"] {
        let (shift, scale, pivot) = (shift.clone(), scale.clone(), pivot.clone());
        let b = button(&line, st, name, move |s| {
            let delta = s.timing.rate.ticks(numeric(&shift.text())?);
            if name == "Clone" {
                s.guard_timing_edit(false)?;
                let clip = s.clip.ok_or("Select a clip")?;
                return s.apply(&[Command::MoveKeys {
                    rig: s.rig,
                    clip,
                    keys: s.selection_keys(),
                    delta,
                    copy: true,
                }]);
            }
            let edit = if name == "Cycle" {
                Edit::Cycle { delta }
            } else {
                Edit::Retime {
                    delta,
                    pivot: s.timing.rate.ticks(numeric(&pivot.text())?),
                    scale: numeric(&scale.text())?,
                    ripple: s.timing.ripple,
                    extend: s.timing.extend,
                }
            };
            s.timing_edit(edit, name == "Check")
        });
        b.set_hexpand(true);
        b.set_sensitive(any && (name != "Cycle" || eligible.cycle));
        if name == "Cycle" {
            b.set_tooltip_text(Some(
                "Requires complete numeric tracks with matching values at frame zero and clip end",
            ))
        }
    }
    panel.append(&line);
    title(panel, "VALUES   /   MULTIPLY, THEN ADD");
    if let Some(curve) = time.copied_curve {
        button(panel, st, "Paste curve", move |s| {
            s.timing_edit(Edit::Curve { curve }, false)
        })
        .set_sensitive(eligible.continuous);
    }
    let line = row();
    let factor = input(&line, "Multiplier", "1");
    let add = input(&line, "Offset", "0");
    button(&line, st, "Adjust", move |s| {
        s.timing_edit(
            Edit::Adjust {
                multiply: numeric(&factor.text())?,
                add: numeric(&add.text())?,
            },
            false,
        )
    })
    .set_sensitive(eligible.scalar);
    panel.append(&line);
    let line = row();
    for (label, edit) in [
        ("Smooth", Edit::Smooth),
        (
            "Flat",
            Edit::Curve {
                curve: Curve::Bezier {
                    outgoing: [0.333, 0.],
                    incoming: [0.667, 1.],
                },
            },
        ),
        (
            "Linear",
            Edit::Curve {
                curve: Curve::Linear,
            },
        ),
        ("Hold", Edit::Curve { curve: Curve::Step }),
    ] {
        let b = button(&line, st, label, move |s| s.timing_edit(edit, false));
        b.set_hexpand(true);
        b.set_sensitive(match label {
            "Smooth" => eligible.scalar,
            "Hold" => eligible.key,
            _ => eligible.continuous,
        });
    }
    panel.append(&line);
    let line = row();
    for (name, outgoing, incoming) in [
        ("Ease in", [0.48, 0.], [0.8, 0.8]),
        ("Ease out", [0.2, 0.2], [0.52, 1.]),
        ("Overshoot", [0.32, 0.], [0.58, 1.22]),
    ] {
        let b = button(&line, st, name, move |s| {
            s.timing_edit(
                Edit::Curve {
                    curve: Curve::Bezier { outgoing, incoming },
                },
                false,
            )
        });
        b.set_sensitive(eligible.continuous);
        b.set_hexpand(true);
    }
    panel.append(&line);
    toggle(panel, st, "Link graph tangents", time.linked_handles, |s| {
        s.timing.linked_handles ^= true
    });
    title(panel, "CLEAN   /   LINEAR TOLERANCE");
    let line = row();
    let tolerance = input(&line, "Tolerance", "0.00001");
    for name in ["Check", "Clean"] {
        let tolerance = tolerance.clone();
        let b = button(&line, st, name, move |s| {
            s.timing_edit(
                Edit::Clean {
                    tolerance: numeric(&tolerance.text())?,
                },
                name == "Check",
            )
        });
        b.set_hexpand(true);
        b.set_sensitive(eligible.bone);
    }
    panel.append(&line);
    if !c.events.is_empty() {
        let line = row();
        let prev = button(&line, st, "‹ Event", |s| s.jump_event(false));
        prev.set_hexpand(true);
        line.append(&text(&format!("{} events", c.events.len())));
        button(&line, st, "Event ›", |s| s.jump_event(true)).set_hexpand(true);
        panel.append(&line)
    }
}
pub fn playback(panel: &Panel, st: &Shared, s: &State) {
    let t = &s.timing;
    title(panel, "PROJECT   /   RECOVERY");
    field(
        panel,
        st,
        "Seconds",
        &s.view.recovery_interval.to_string(),
        |s, v| {
            let n = v
                .parse::<u64>()
                .map_err(|_| "Enter a whole number of seconds")?;
            if !(15..=3600).contains(&n) {
                return Err("Use 15 to 3600 seconds".into());
            }
            s.view.recovery_interval = n;
            Ok(())
        },
    );
    title(panel, "PLAYBACK");
    let line = row();
    toggle(&line, st, "Stepped", t.stepped, |s| {
        s.timing.stepped ^= true
    });
    toggle(&line, st, "Ghosts", s.ghosts, |s| s.ghosts ^= true);
    panel.append(&line);
    field(panel, st, "Speed", &s.speed.to_string(), |s, v| {
        let x = numeric(v)?;
        if !(0.01..=8.).contains(&x) {
            return Err("Use speed 0.01 to 8".into());
        }
        s.speed = x;
        s.refresh();
        Ok(())
    });
    title(panel, "ONION SKIN   /   BEFORE, AFTER, STEP");
    let line = row();
    let a = input(&line, "Before", &t.ghost_before.to_string());
    let b = input(&line, "After", &t.ghost_after.to_string());
    let step = input(&line, "Frame or key spacing", &t.ghost_step.to_string());
    button(&line, st, "Set", move |s| {
        let count = |e: &gtk::Entry| {
            e.text()
                .parse::<u32>()
                .map_err(|_| "Use nonnegative integers")
        };
        let (a, b, d) = (count(&a)?, count(&b)?, count(&step)?);
        if a > 6 || b > 6 || !(1..=1000).contains(&d) {
            return Err("Use up to 6 samples per side and spacing 1 to 1000".into());
        }
        s.timing.ghost_before = a;
        s.timing.ghost_after = b;
        s.timing.ghost_step = d;
        s.ghosts = true;
        s.refresh();
        Ok(())
    });
    panel.append(&line);
    field(panel, st, "Opacity", &t.ghost_alpha.to_string(), |s, v| {
        let n = numeric(v)?;
        if !(0. ..=1.).contains(&n) {
            return Err("Use opacity 0 to 1".into());
        }
        s.timing.ghost_alpha = n;
        s.redraw = true;
        Ok(())
    });
    field(
        panel,
        st,
        "Offset",
        &format!("{}, {}", t.ghost_offset[0], t.ghost_offset[1]),
        |s, v| {
            let (x, y) = v.split_once(',').ok_or("Use X, Y in art pixels")?;
            let p = [numeric(x.trim())?, numeric(y.trim())?];
            if p.iter().any(|v| v.abs() > 1e5) {
                return Err("Offset too large".into());
            }
            s.timing.ghost_offset = p;
            s.redraw = true;
            Ok(())
        },
    );
    let line = row();
    toggle(&line, st, "Wrap", t.ghost_wrap, |s| {
        s.timing.ghost_wrap ^= true
    });
    toggle(&line, st, "Key only", t.ghost_keys, |s| {
        s.timing.ghost_keys ^= true
    });
    toggle(&line, st, "Tint", t.ghost_tint, |s| {
        s.timing.ghost_tint ^= true
    });
    panel.append(&line);
    let line = row();
    toggle(&line, st, "In front", t.ghost_front, |s| {
        s.timing.ghost_front ^= true
    });
    toggle(&line, st, "Selection", t.ghost_selected, |s| {
        s.timing.ghost_selected ^= true
    });
    toggle(&line, st, "Fixed grid", t.ghost_anchor, |s| {
        s.timing.ghost_anchor ^= true
    });
    panel.append(&line);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn range_and_step_include_endpoints_and_skip_equal_times() -> Result<()> {
        let mut p = luma_document::demo();
        let c = &mut p.rigs[0].clips[0];
        let ids = [KeyId::new(), KeyId::new()];
        c.events.extend(ids.map(|id| Event {
            id,
            tick: 5 * FRAME,
            name: "beat".into(),
            audio: None,
        }));
        let mut s = State::new(p, 0, None)?;
        s.timing.span_start = 5 * FRAME;
        s.timing.span_end = Some(5 * FRAME);
        s.select_span("Range")?;
        assert_eq!(s.timing.selection, BTreeSet::from(ids));
        assert!(s.jump_key(false).is_err());
        s.jump_key(true)?;
        assert_eq!(s.tick, 5 * FRAME);
        s.jump_key(true)?;
        assert!(s.tick > 5 * FRAME);
        s.jump_key(false)?;
        assert_eq!(s.tick, 5 * FRAME);
        s.jump_key(false)?;
        assert_eq!(s.tick, 0);
        s.seek(s.clip().unwrap().duration);
        assert!(s.jump_key(true).is_err());
        Ok(())
    }
    #[test]
    fn filtered_navigation_and_coincident_events_are_individually_accessible() -> Result<()> {
        let mut p = luma_document::demo();
        let c = &mut p.rigs[0].clips[0];
        let [a, b] = [KeyId::new(), KeyId::new()];
        c.events.extend([a, b].map(|id| Event {
            id,
            name: "beat".into(),
            tick: 5 * FRAME,
            audio: None,
        }));
        let mut s = State::new(p, 0, None)?;
        s.timing.filtered = true;
        s.jump_key(true)?;
        assert_eq!(s.tick, 30 * FRAME);
        s.seek(0);
        s.jump_event(true)?;
        assert_eq!(s.selected_key, Some(a));
        s.jump_event(true)?;
        assert_eq!(s.selected_key, Some(b));
        s.jump_event(false)?;
        assert_eq!(s.selected_key, Some(a));
        assert_eq!(s.tick, 5 * FRAME);
        s.fit_keys()?;
        assert_eq!(s.timing.window(60 * FRAME), (4 * FRAME, 6 * FRAME));
        let allowed = eligibility(s.clip().unwrap(), &s.timing.selection);
        assert!(!allowed.key && !allowed.scalar && !allowed.continuous && !allowed.cycle);
        assert_eq!(s.doc.revision(), 0);
        Ok(())
    }
    #[test]
    fn isolated_tracks_follow_ids_and_numeric_retime_preserves_subframes() -> Result<()> {
        let mut s = State::new(luma_document::demo(), 0, None)?;
        s.timing.search = "torso".into();
        s.select_span("All")?;
        assert_eq!(s.selection_keys().len(), 3);
        s.isolate_tracks()?;
        s.timing.search = "head".into();
        let c = s.clip().unwrap();
        let mut tracks = c.tracks.iter().filter(|t| s.visible_track(t));
        let t = tracks.next().unwrap();
        assert_eq!(t.target, s.active_target());
        let key = t.keys[1].id;
        assert!(tracks.next().is_none());
        s.select_keys([key]);
        s.set_key_tick(key, 10 * FRAME + 27)?;
        assert_eq!(s.key_at(s.channel).unwrap().id, key);
        assert_eq!(s.tick, 10 * FRAME + 27);
        assert!(s.set_key_tick(key, 0).is_err());
        assert_eq!(s.doc.revision(), 1);
        s.isolate_tracks()?;
        s.select_span("All")?;
        assert!(!s.timing.selection.contains(&key));
        s.timing.drafts[2] = Some("-2.5".into());
        s.select_clip(None);
        assert!(s.timing.drafts.iter().all(Option::is_none));
        Ok(())
    }

    #[test]
    fn locked_bones_guard_direct_ripple_and_bulk_keying() -> Result<()> {
        let mut s = State::new(luma_document::demo(), 0, None)?;
        s.view.locked.insert(s.bone);
        s.select_span("Channel")?;
        assert!(s.timing_edit(Edit::Delete, false).is_err());
        assert!(s.key_pose(true, false).is_err());
        let unrelated = s.clip().unwrap().tracks[0].keys[0].id;
        s.select_keys([unrelated]);
        s.guard_timing_edit(false)?;
        assert!(s.guard_timing_edit(true).is_err());
        assert!(!s.doc.dirty());
        Ok(())
    }
}

#[cfg(all(test, not(debug_assertions)))]
mod perf {
    use super::*;
    use crate::canvas::timeline;
    use gtk::cairo::{Context, Format, ImageSurface};
    use std::{hint::black_box, time::Instant};

    fn measure(name: &str, count: usize, mut op: impl FnMut(i64) -> Result<()>) -> Result<()> {
        let mut samples = Vec::with_capacity(count);
        for i in 0..count + 5 {
            let start = Instant::now();
            op(i as i64)?;
            let elapsed = start.elapsed();
            if i >= 5 {
                samples.push(elapsed);
            }
        }
        samples.sort_unstable();
        println!(
            "{name:22} n={count:3} p50={:10.2} us p95={:10.2} us",
            samples[count / 2 - 1].as_secs_f64() * 1e6,
            samples[count * 95 / 100 - 1].as_secs_f64() * 1e6
        );
        Ok(())
    }

    fn fixture(rows: usize, frames: i64) -> Result<State> {
        let mut project = luma_document::blank("Timeline stress");
        let rig = &mut project.rigs[0];
        let mut clip = Clip::new("Performance", frames * FRAME);
        for i in 0..rows {
            let mut b = rig.bones[0].clone();
            b.id = BoneId::new();
            b.parent = Some(rig.bones[0].id);
            b.role = None;
            b.name = format!("{} {i}", if i % 4 == 0 { "Arm" } else { "Leg" });
            clip.tracks.push(Track {
                id: TrackId::new(),
                target: Target::Bone {
                    bone: b.id,
                    channel: Channel::Rotation,
                },
                keys: (0..frames)
                    .map(|frame| Key {
                        automatic: Default::default(),
                        components: Default::default(),
                        id: KeyId::new(),
                        tick: frame * FRAME,
                        value: Value::Scalar((frame as f64 * 0.1).sin()),
                        curve: Curve::Linear,
                    })
                    .collect(),
            });
            rig.bones.push(b);
        }
        rig.clips.push(clip);
        State::new(project, 0, None)
    }

    #[test]
    #[ignore = "manual release timeline benchmark"]
    fn benchmark_timeline() -> Result<()> {
        let surface = ImageSurface::create(Format::ARgb32, 1280, 336).unwrap();
        let ctx = Context::new(&surface).unwrap();
        for (rows, frames) in [(64, 1024), (128, 2048)] {
            println!("{rows} rows x {frames} keys");
            let mut s = fixture(rows, frames)?;
            measure("Draw overview", 100, |i| {
                s.offset = i as usize % (rows - 11);
                timeline(&ctx, &s, 1280, 336);
                ctx.status().map_err(|e| e.to_string())
            })?;
            s.timing.search = "arm".into();
            measure("Draw filtered window", 100, |i| {
                s.offset = i as usize % (rows / 4 - 11);
                let f = i * 17 % (frames - 60);
                s.timing.view = Some((f * FRAME, (f + 60) * FRAME));
                timeline(&ctx, &s, 1280, 336);
                ctx.status().map_err(|e| e.to_string())
            })?;
            measure("Filtered range", 100, |i| {
                let f = i * 17 % (frames - 8);
                s.timing.span_start = f * FRAME;
                s.timing.span_end = Some((f + 7) * FRAME);
                s.select_span("Range")?;
                assert_eq!(black_box(&s.timing.selection).len(), rows * 2);
                Ok(())
            })?;
            s.timing.search.clear();
            measure("Next key", 100, |i| {
                s.tick = (i * 17 % (frames - 1)) * FRAME;
                let expected = s.tick + FRAME;
                s.jump_key(true)?;
                assert_eq!(black_box(s.tick), expected);
                Ok(())
            })?;
            s.timing.search = "arm".into();
            s.select_span("Range")?;
            measure("Retime preview", 20, |i| {
                s.timing_edit(
                    Edit::Retime {
                        pivot: s.timing.span_start,
                        scale: 1.,
                        delta: FRAME / 2 + i,
                        ripple: false,
                        extend: false,
                    },
                    true,
                )?;
                black_box(&s.status);
                Ok(())
            })?;
            assert_eq!(s.doc.revision(), 0);
            assert!(!s.doc.dirty());
        }
        Ok(())
    }
}
