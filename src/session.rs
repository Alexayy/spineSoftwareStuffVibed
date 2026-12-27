//! Window-local selection, camera and playback. None is serialized in a rig.
use luma_core::*;
use luma_document::{Command, Document};
use luma_io::Camera;
use std::{collections::BTreeMap, path::PathBuf, time::Instant};

#[derive(Clone, Copy, PartialEq)]
pub enum Tool {
    Move,
    Rotate,
    Scale,
    Shear,
    Mesh,
    Paint,
}
#[derive(Clone, Copy, PartialEq)]
pub enum Request {
    Open,
    New,
    Demo,
    Save,
    SaveAs,
    SaveCopy,
    Preview,
    Publish,
    Import,
    ImportFolder,
    Assets(Option<AssetId>),
    Frame,
    Sheet,
    Export,
    Recover,
    LinkAsset(AssetId),
    RefreshAsset(AssetId),
    ImportAudio(Option<KeyId>),
    LoadMotion,
    SaveSelection,
    SavePose,
    LoadPose,
    SaveClip,
    SavePreset(
        luma_document::Motion,
        i64,
        f64,
        luma_document::motion::RecipeOptions,
    ),
}
#[derive(Clone, Copy)]
pub struct Drag {
    pub(crate) direct: Option<crate::workspace::direct::Gesture>,
    pub start: Point,
    pub center: Point,

    pub revision: u64,
    pub button: u32,
    pub vertex: Option<(AttachmentId, usize)>,
    pub axis: Option<usize>,
}

#[derive(Clone, Copy)]
pub struct TimelineDrag {
    pub start: Point,
    pub key: Option<KeyId>,
    pub range: Option<(f64, f64)>,
}
pub struct State {
    pub compensation: luma_document::setup::Compensation,
    pub library: crate::poses::Library,
    pub sources: BTreeMap<AssetId, crate::sources::Source>,
    pub changed_art: std::collections::BTreeSet<AssetId>,
    pub audio: crate::audio::Monitor,
    pub mesh_settings: crate::mesh_tools::Settings,
    pub stroke: crate::mesh::Stroke,
    pub radius: f64,
    pub strength: f64,
    pub job: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub doc: Document,
    pub file: Option<PathBuf>,
    pub recovered: bool,
    pub disk_revision: u64,
    pub rig: RigId,
    pub bone: BoneId,
    pub clip: Option<ClipId>,
    pub skin: Option<SkinId>,
    pub skin_stack: Vec<SkinId>,
    pub channel: Channel,
    pub playing: bool,
    pub looping: bool,
    pub speed: f64,
    pub tick: i64,
    pub last: Instant,
    pub auto_key: bool,
    pub graph: bool,
    pub ghosts: bool,
    pub bones: bool,
    pub grid: bool,
    pub camera: Camera,
    pub fit: bool,
    pub tool: Tool,
    pub drag: Option<Drag>,
    pub cursor: Point,
    pub staged: BTreeMap<(BoneId, Channel), f64>,
    pub preview: Option<Project>,
    pub rebuild: bool,
    pub redraw: bool,
    pub status: String,
    pub request: Option<Request>,
    pub search: String,
    pub offset: usize,
    pub layer: Option<ClipId>,
    pub alpha: f64,
    pub curve: Curve,
    pub timing: crate::timing::Timing,
    pub view: crate::workspace::View,
    pub selected_key: Option<KeyId>,
    pub input: Option<TimelineDrag>,
}
impl State {
    pub fn new(project: Project, rev: u64, file: Option<PathBuf>) -> Result<Self> {
        let doc = Document::new(project, rev)?;
        let r = &doc.project().rigs[0];
        let first = r
            .bones
            .iter()
            .find(|b| b.role.as_deref() == Some("torso"))
            .unwrap_or(&r.bones[0]);
        Ok(Self {
            job: None,
            compensation: Default::default(),
            library: Default::default(),
            sources: Default::default(),
            changed_art: Default::default(),
            audio: Default::default(),
            mesh_settings: Default::default(),
            stroke: Default::default(),
            radius: 36.,
            strength: 0.65,
            rig: r.id,
            bone: first.id,
            clip: r.clips.first().map(|c| c.id),
            doc,
            file,
            recovered: false,
            disk_revision: rev,
            skin: None,
            skin_stack: Vec::new(),
            channel: Channel::Rotation,
            playing: false,
            looping: true,
            speed: 1.,
            tick: 0,
            last: Instant::now(),
            auto_key: true,
            graph: false,
            ghosts: false,
            bones: true,
            grid: true,
            camera: Camera {
                width: 1,
                height: 1,
                center: [0., 0.],
                zoom: 1.,
            },
            fit: true,
            tool: Tool::Move,
            drag: None,
            cursor: [0., 0.],
            staged: BTreeMap::new(),
            preview: None,
            rebuild: true,
            redraw: true,
            status: "Drag a joint to pose it. Middle drag pans. Scroll to zoom.".into(),
            request: None,
            search: String::new(),
            offset: 0,
            layer: None,
            alpha: 0.5,
            curve: Curve::Linear,
            timing: Default::default(),
            view: Default::default(),
            selected_key: None,
            input: None,
        })
    }
    pub fn rig(&self) -> &Rig {
        self.doc
            .project()
            .rig(self.rig)
            .expect("selection normalized on edit")
    }
    pub fn clip(&self) -> Option<&Clip> {
        self.clip.and_then(|id| self.rig().clip(id).ok())
    }
    pub fn bone(&self) -> &Bone {
        self.rig().bone(self.bone).expect("selected bone")
    }
    pub fn source(&self) -> &Project {
        self.preview.as_ref().unwrap_or(self.doc.project())
    }
    pub fn active_skins(&self) -> Vec<SkinId> {
        let mut skins = self.skin_stack.clone();
        if let Some(id) = self.skin
            && !skins.contains(&id)
        {
            skins.push(id);
        }
        skins
    }
    pub fn pose(&self, tick: i64) -> Result<Pose> {
        self.pose_from(self.source(), tick)
    }
    pub(crate) fn pose_from(&self, project: &Project, tick: i64) -> Result<Pose> {
        let rig = project.rig(self.rig)?;
        let skins = self.active_skins();
        if let (Some(clip), Some(layer)) = (self.clip, self.layer) {
            let duration = rig.clip(layer)?.duration.max(1);
            rig.sample_skins(
                &[
                    Layer {
                        clip,
                        tick,
                        alpha: 1.,
                        additive: false,
                    },
                    Layer {
                        clip: layer,
                        tick: tick % duration,
                        alpha: self.alpha,
                        additive: false,
                    },
                ],
                &skins,
            )
        } else if self.skin_stack.is_empty() {
            rig.sample(self.clip, tick, self.skin)
        } else {
            let layer = self.clip.map(|clip| Layer {
                clip,
                tick,
                alpha: 1.,
                additive: false,
            });
            rig.sample_skins(layer.as_slice(), &skins)
        }
    }
    pub fn refresh(&mut self) {
        self.rebuild = true;
        self.redraw = true;
    }
    pub fn cancel(&mut self) {
        self.audio.stop();
        self.playing = false;
        self.preview = None;
        self.staged.clear();
        self.drag = None;
        self.view.marquee = None;
        self.view.group.clear();
        self.view.pivot_start = None;
        self.stroke = Default::default();
        self.input = None;
        self.timing.handle = None;
        self.timing.marquee = None;
        self.redraw = true;
    }
    pub fn normalize(&mut self) {
        self.cancel();
        if self.doc.project().rig(self.rig).is_err() {
            self.rig = self.doc.project().rigs[0].id;
        }
        if self.rig().bone(self.bone).is_err() {
            self.bone = self.rig().bones[0].id;
        }
        self.selected_key = None;
        self.normalize_selection();
        if !self.sources.is_empty() {
            let assets = self
                .doc
                .project()
                .assets
                .iter()
                .map(|a| a.id)
                .collect::<std::collections::BTreeSet<_>>();
            self.sources.retain(|id, _| assets.contains(id));
            self.changed_art.retain(|id| assets.contains(id));
        }
        self.clip = self.clip().map(|c| c.id);
        if let Some(target) = self.timing.focus {
            let count = self
                .clip()
                .and_then(|c| c.tracks.iter().find(|t| t.target == target))
                .and_then(|t| t.keys.first())
                .map_or(0, |k| k.value.component_count());
            if count == 0
                && !self
                    .clip()
                    .is_some_and(|c| c.tracks.iter().any(|t| t.target == target))
            {
                self.focus_curve(None);
            }
            if self.timing.component >= count {
                self.timing.component = 0;
            }
        }
        self.layer = self.layer.filter(|id| self.rig().clip(*id).is_ok());
        self.skin = self
            .skin
            .filter(|id| self.rig().skins.iter().any(|s| s.id == *id));
        if !self.skin_stack.is_empty() {
            let rig = self.doc.project().rig(self.rig).unwrap();
            self.skin_stack
                .retain(|id| rig.skins.iter().any(|v| v.id == *id));
        }
        self.tick = self.tick.clamp(0, self.clip().map_or(0, |c| c.duration));
        self.refresh();
    }
    pub fn action(&mut self, f: impl FnOnce(&mut Self) -> Result<()>) {
        self.status.clear();
        if let Err(e) = f(self) {
            self.status = format!("Error   {e}");
            self.redraw = true;
        }
    }
    pub fn apply(&mut self, cmds: &[Command]) -> Result<()> {
        if !self.staged.is_empty() {
            return Err("Insert keys with K or discard the unkeyed pose with Escape first".into());
        }
        self.commit(cmds)
    }
    pub fn commit(&mut self, cmds: &[Command]) -> Result<()> {
        self.doc.apply(self.doc.revision(), cmds, false)?;
        self.normalize();
        Ok(())
    }
    pub fn history(&mut self, redo: bool) -> Result<()> {
        let rev = self.doc.revision();
        if redo {
            self.doc.redo(rev)?
        } else {
            self.doc.undo(rev)?
        }
        self.normalize();
        Ok(())
    }
    pub fn seek(&mut self, tick: i64) {
        if !self.staged.is_empty() {
            self.status = "Discarded unkeyed pose on seek".into()
        }
        self.cancel();
        self.timing.selection.clear();
        self.tick = tick.clamp(0, self.clip().map_or(0, |c| c.duration));
        self.selected_key = None;
        self.refresh();
    }
    pub fn select_clip(&mut self, id: Option<ClipId>) {
        self.timing.reset_clip();
        self.clip = id;
        self.layer = None;
        self.offset = 0;
        self.seek(0);
        if id.is_some() {
            self.tool = Tool::Move;
        }
    }
    pub fn play(&mut self) -> Result<()> {
        let duration = self
            .clip()
            .ok_or("Select or create an animation first")?
            .duration;
        if duration == 0 {
            return Err("The selected animation has no duration".into());
        }
        let playing = !self.playing;
        let (start, end) = self.timing.playback(duration);
        self.seek(if self.tick >= end || self.tick < start {
            start
        } else {
            self.tick
        });
        self.timing.clock = self.tick;
        self.playing = playing;
        if playing && self.tick == start {
            self.trigger_audio(start - 1, start, false, start, end);
        }
        self.last = Instant::now();
        Ok(())
    }
    pub fn advance(&mut self) {
        if !self.playing {
            return;
        }
        let elapsed = self.last.elapsed().as_secs_f64();
        self.last = Instant::now();
        self.advance_ticks((elapsed * self.speed * TICKS_PER_SECOND as f64).round() as i64)
    }
    pub fn advance_ticks(&mut self, dt: i64) {
        let (start, end) = self.timing.playback(self.clip().map_or(0, |c| c.duration));
        let previous = self.timing.clock;
        self.timing.clock = self.timing.clock.saturating_add(dt);
        if dt > 0 {
            self.trigger_audio(
                previous,
                self.timing.clock,
                self.looping && end > start,
                start,
                end,
            );
        }
        if self.timing.clock >= end {
            if self.looping && end > start {
                self.timing.clock = start + (self.timing.clock - start) % (end - start)
            } else {
                // Let the final cue ring out until the next seek or stop.
                self.playing = false;
                self.tick = end;
                self.refresh();
                return;
            }
        }
        let r = self.timing.rate;
        let frame = r.frames(self.timing.clock).round();
        let key = r.ticks(frame);
        let tick = if self.timing.stepped {
            if key > self.timing.clock {
                r.ticks(frame - 1.)
            } else {
                key
            }
        } else {
            self.timing.clock
        };
        self.tick = tick.clamp(start, end);
        self.follow_playhead();
        self.redraw = true;
    }
    pub fn transform(&self) -> Transform {
        self.local(self.bone)
    }
    pub(crate) fn local(&self, id: BoneId) -> Transform {
        let mut t = self.rig().bone(id).expect("existing selected joint").rest;
        if let Some(c) = self.clip() {
            for ch in Channel::ALL {
                // Staged controls are absolute local values. Only track samples
                // need to be converted from setup-relative offsets or ratios.
                if let Some(&value) = self.staged.get(&(id, ch)) {
                    t.set(ch, value);
                    continue;
                }
                let v = c.sample(id, ch, self.tick).unwrap_or(ch.identity());
                t.set(
                    ch,
                    if ch.is_scale() {
                        t.get(ch) * v
                    } else {
                        t.get(ch) + v
                    },
                );
            }
        }
        t
    }
    pub fn key_at(&self, ch: Channel) -> Option<&Key> {
        self.clip()?
            .tracks
            .iter()
            .find(|t| {
                t.target
                    == Target::Bone {
                        bone: self.bone,
                        channel: ch,
                    }
            })?
            .keys
            .iter()
            .find(|k| k.tick == self.tick)
    }
    pub fn key_command(&self, bone: BoneId, channel: Channel, value: f64) -> Result<Command> {
        let clip = self.clip.ok_or("Select an animation")?;
        let v = self.rig().bone(bone)?.rest.get(channel);
        let value = if channel.is_scale() {
            if v == 0. {
                return Err("Cannot animate a zero rest scale".into());
            }
            value / v
        } else {
            value - v
        };
        let curve = self
            .clip()
            .and_then(|c| {
                c.tracks
                    .iter()
                    .find(|t| t.target == Target::Bone { bone, channel })
            })
            .and_then(|t| t.keys.iter().find(|k| k.tick == self.tick))
            .map_or(self.curve, |k| k.curve);
        Ok(Command::SetKey {
            rig: self.rig,
            clip,
            bone,
            channel,
            tick: self.tick,
            value,
            curve,
        })
    }
    pub fn rest_edits(&self, changes: BTreeMap<BoneId, Bone>) -> Result<Vec<Command>> {
        if self.clip.is_some() {
            return Err("Choose Setup before editing the bind pose".into());
        }
        let edits = self.compensation.plan(self.rig(), changes)?;
        if edits.iter().any(
            |cmd| matches!(cmd,Command::UpdateBone{bone,..} if self.view.locked.contains(&bone.id)),
        ) {
            return Err("Unlock affected joints before compensating their transforms".into());
        }
        Ok(edits)
    }
    pub fn change(&mut self, values: &[(Channel, f64)], preview: bool, force: bool) -> Result<()> {
        let changes = values
            .iter()
            .map(|&(ch, v)| (self.bone, ch, v))
            .collect::<Vec<_>>();
        self.change_group(&changes, preview, force)
    }
    pub(crate) fn change_group(
        &mut self,
        values: &[(BoneId, Channel, f64)],
        preview: bool,
        force: bool,
    ) -> Result<()> {
        self.audio.stop();
        self.playing = false;
        let mut edits = vec![];
        if values
            .iter()
            .any(|(id, _, _)| self.view.locked.contains(id))
        {
            return Err("Unlock selected joints before editing".into());
        }
        if self.clip.is_some() {
            let mut staged = self.staged.clone();
            for &(id, ch, v) in values {
                staged.insert((id, ch), v);
            }
            for (&(bone, ch), &v) in &staged {
                edits.push(self.key_command(bone, ch, v)?)
            }
            if edits.is_empty() {
                return Err("No modified channels".into());
            }
            if preview || (!force && !self.auto_key) {
                self.preview = Some(self.doc.apply(self.doc.revision(), &edits, true)?);
                if !preview {
                    self.staged = staged;
                    self.refresh();
                    self.status = "Unkeyed pose. Insert keys before moving the playhead.".into();
                }
                return Ok(());
            }
        } else {
            let mut bones = BTreeMap::new();
            for &(id, ch, v) in values {
                let b = self.rig().bone(id)?;
                bones.entry(id).or_insert_with(|| b.clone()).rest.set(ch, v);
            }
            edits = self.rest_edits(bones)?;
        }
        if preview {
            self.preview = Some(self.doc.apply(self.doc.revision(), &edits, true)?);
            Ok(())
        } else {
            self.commit(&edits)
        }
    }
    pub fn active_key(&self) -> Option<&Key> {
        self.clip()?
            .tracks
            .iter()
            .find(|t| t.target == self.active_target())?
            .keys
            .iter()
            .find(|k| k.tick == self.tick)
    }
    pub fn insert(&mut self) -> Result<()> {
        if self.clip.is_none() {
            return Err("Select an animation to key a pose".into());
        }
        if !self.staged.is_empty() {
            return self.change(&[], false, true);
        }
        if let Some(target) = self.timing.focus {
            let clip = self.clip().ok_or("Select an animation")?;
            let t = clip
                .tracks
                .iter()
                .find(|t| t.target == target)
                .ok_or("Select a channel")?;
            let value = t
                .sample(self.tick)
                .ok_or("Set the first key in the inspector")?;
            if value.component_count() == 0 {
                return Err("Use the inspector for discrete keys".into());
            }
            let curve = self.active_key().map_or(self.curve, |k| k.curve);
            return self.apply(&[Command::Key {
                rig: self.rig,
                clip: clip.id,
                target,
                tick: self.tick,
                value,
                curve,
            }]);
        }
        self.change(
            &[(self.channel, self.transform().get(self.channel))],
            false,
            true,
        )
    }
    pub fn delete_key(&mut self) -> Result<()> {
        if !self.timing.selection.is_empty() {
            return self.timing_edit(luma_document::timeline::Edit::Delete, false);
        }
        let key = self
            .selected_key
            .or_else(|| self.active_key().map(|k| k.id))
            .ok_or("No key here")?;
        self.apply(&[Command::DeleteKey {
            rig: self.rig,
            clip: self.clip.ok_or("Select an animation")?,
            key,
        }])
    }
    pub fn zoom(&mut self, delta: f64) {
        let p = self.camera.world(self.cursor);
        self.camera.zoom = (self.camera.zoom * 1.15_f64.powf(-delta)).clamp(0.02, 128.);
        let q = self.camera.world(self.cursor);
        for i in 0..2 {
            self.camera.center[i] += p[i] - q[i];
        }
        self.redraw = true;
    }
    pub fn select(&mut self, id: BoneId) {
        self.focus_curve(None);
        self.audio.stop();
        self.playing = false;
        self.bone = id;
        self.view.extra.clear();
        self.timing.selection.clear();
        self.selected_key = None;
        self.refresh();
    }
    pub fn begin(&mut self, start: Point, button: u32) -> Result<()> {
        self.audio.stop();
        self.playing = false;
        self.view.pivot_start = None;
        let mut direct = None;
        let mut vertex = None;
        let mut axis = None;
        if button == 1 {
            let mut pose = self.pose(self.tick)?;
            self.limit_draws(&mut pose, false);
            if self.tool == Tool::Paint {
                self.start_stroke(start, &pose)?;
            } else if self.tool == Tool::Mesh {
                if self.clip.is_some() && !self.auto_key {
                    return Err("Turn on Auto key before dragging a deform vertex".into());
                }
                if self.layer.is_some() {
                    return Err("Turn off the preview layer to edit deformation".into());
                }
                let (id, i) = self.pick_vertex(start, &pose, 13.)?;
                let source = crate::mesh::owner(self.rig(), id).map_or(id, |a| a.id);
                self.mesh_settings.pick(source, i);
                self.refresh();
                vertex = Some((id, i));
            } else if !self.view.modify
                && !self.view.subtract
                && let Some(grip) = self.start_direct(&pose, start)?
            {
                direct = Some(grip);
            } else {
                let selecting = self.view.modify || self.view.subtract;
                if !selecting || self.shared_pivot().is_none() {
                    axis = self.handles(&pose).and_then(|h| h.hit(start));
                }
                let id = if axis.is_some() || (!selecting && self.pivot_ring_hit(start)) {
                    Some(self.bone)
                } else {
                    self.candidates(&pose, start).first().copied()
                };
                let Some(id) = id else {
                    self.view.marquee = Some((start, start));
                    self.redraw = true;
                    return Ok(());
                };
                if self.view.modify || self.view.subtract {
                    self.toggle_bone(id, self.view.subtract);
                    return Ok(());
                }
                if !self.is_selected(id) {
                    self.select(id)
                } else if id != self.bone {
                    self.view.extra.remove(&id);
                    self.view.extra.insert(self.bone);
                    self.bone = id;
                    self.refresh();
                }
                if self.layer.is_some() {
                    return Err("Turn off the preview layer before moving joints".into());
                }
                if let Some(pivot) = self.shared_pivot() {
                    self.start_pivot(pose, pivot)?;
                } else {
                    let mut group = vec![];
                    let parents = self
                        .rig()
                        .bones
                        .iter()
                        .map(|b| (b.id, b.parent))
                        .collect::<BTreeMap<_, _>>();
                    for bone in self.rig().bones.iter().filter(|b| self.is_selected(b.id)) {
                        if self.view.locked.contains(&bone.id) {
                            return Err("Selection contains locked transforms".into());
                        }
                        // Moving both a child and an ancestor would apply the offset twice.
                        let mut parent = bone.parent;
                        if self.tool == Tool::Move {
                            while let Some(id) = parent {
                                if self.is_selected(id) {
                                    break;
                                }
                                parent = parents[&id]
                            }
                            if parent.is_some() {
                                continue;
                            }
                        }
                        let parent = bone.parent.map(|id| pose.world[&id]).unwrap_or_default();
                        let inv = if self.tool == Tool::Move {
                            parent.inverse()?
                        } else {
                            let world = pose.world[&bone.id];
                            let mut basis = parent.compose(Transform::default(), bone.inherit);
                            basis.x = world.x;
                            basis.y = world.y;
                            basis.inverse()?
                        };
                        group.push((bone.id, self.local(bone.id), inv));
                    }
                    self.view.group = group;
                }
            }
        }
        self.drag = Some(Drag {
            direct,
            start,
            center: self.camera.center,

            revision: self.doc.revision(),
            button,
            vertex,
            axis,
        });
        Ok(())
    }
    pub fn drag_to(&mut self, dx: f64, dy: f64, done: bool) -> Result<()> {
        if self.view.marquee.is_some() {
            return self.marquee_to(dx, dy, done);
        }
        let Some(d) = self.drag else { return Ok(()) };
        self.redraw = true;
        if done {
            self.drag = None;
        }
        if d.revision != self.doc.revision() {
            self.cancel();
            return Err("Document changed during drag".into());
        }
        if d.button != 1 {
            self.camera.center = [
                d.center[0] - dx / self.camera.zoom,
                d.center[1] + dy / self.camera.zoom,
            ];
            return Ok(());
        }
        if self.tool == Tool::Paint {
            return self.stroke_to([d.start[0] + dx, d.start[1] + dy], done);
        }
        if dx.hypot(dy) < 0.5 {
            if d.direct.is_some() {
                return self.restore_direct();
            }
            if done {
                self.view.pivot_start = None;
                if self.staged.is_empty() {
                    self.preview = None;
                } else {
                    self.change(&[], true, false)?;
                }
                self.refresh();
            }
            return Ok(());
        }
        if let Some(grip) = d.direct {
            return self.direct_drag(grip, dx, dy, done);
        }
        let p = self.camera.world(d.start);
        let q = self.camera.world([d.start[0] + dx, d.start[1] + dy]);
        if self.view.pivot_start.is_some() {
            return self.pivot_drag(p, q, d.axis, done);
        }
        if let Some((id, i)) = d.vertex {
            return self.move_vertex(id, i, p, q, done);
        }
        let snap = |n: f64, step: f64| {
            if step > 0. {
                (n / step).round() * step
            } else {
                n
            }
        };
        let fine = if self.view.fine { 0.1 } else { 1. };
        let mut changes = vec![];
        if matches!(self.tool, Tool::Scale | Tool::Shear) {
            let Some(axis) = d.axis else { return Ok(()) };
            let (channel, amount) = self.handle_changes(axis, p, q)?;
            self.focus_curve(None);
            self.channel = channel;
            for &(id, old, _) in &self.view.group {
                let before = old.get(channel);
                let after = if channel.is_scale() {
                    before * amount
                } else {
                    before + amount
                };
                if (after - before).abs() > 1e-9 {
                    changes.push((id, channel, after))
                }
            }
        } else if self.tool == Tool::Rotate {
            let (_, _, inv) = self
                .view
                .group
                .iter()
                .find(|(id, _, _)| *id == self.bone)
                .ok_or("Select a rotation pivot")?;
            let angle = |v: Point| {
                let v = inv.point(v);
                v[1].atan2(v[0]).to_degrees()
            };
            let delta = snap(
                ((angle(q) - angle(p) + 180.).rem_euclid(360.) - 180.) * fine,
                self.view.angle_snap,
            );
            self.focus_curve(None);
            self.channel = Channel::Rotation;
            for &(id, old, _) in &self.view.group {
                if delta.abs() > 1e-9 {
                    changes.push((id, Channel::Rotation, old.rotation + delta))
                }
            }
        } else {
            let [dx, dy] = [0, 1].map(|i| snap((q[i] - p[i]) * fine, self.view.snap));
            for &(id, old, inv) in &self.view.group {
                let (x, y) = (inv.a * dx + inv.c * dy, inv.b * dx + inv.d * dy);
                if x.abs() > 1e-9 {
                    changes.push((id, Channel::X, old.x + x))
                }
                if y.abs() > 1e-9 {
                    changes.push((id, Channel::Y, old.y + y))
                }
            }
        }
        if changes.is_empty() {
            if self.staged.is_empty() {
                self.preview = None
            } else {
                self.change(&[], true, false)?
            }
            return Ok(());
        }
        self.change_group(&changes, !done, false)
    }
}
