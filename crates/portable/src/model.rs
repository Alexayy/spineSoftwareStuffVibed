//! Window-independent editor operations. No mutations bypass Document history.
use luma_core::*;
use luma_document::{Command, Document, Motion, blank, demo, motion};
use luma_io::Camera;
use std::path::PathBuf;

pub struct Scene {
    pub doc: Document,
    pub source: Option<PathBuf>,
    pub disk_revision: u64,
    pub rig: usize,
    pub bone: usize,
    pub slot: usize,
    pub frames: u32,
    pub preroll: u8,
    pub with_audio: bool,
    pub size: u32,
    pub detached: bool,
    pub clip: Option<ClipId>,
    pub skin: Option<SkinId>,
    pub tick: i64,
    pub curve: Curve,
    pub camera: Option<Camera>,
}
impl Scene {
    pub fn new(path: Option<PathBuf>, empty: bool) -> Result<Self> {
        let (p, rev) = match path.as_deref() {
            Some(f) => luma_io::load(f)?,
            None if empty => (blank("Untitled"), 0),
            None => (demo(), 0),
        };
        Self::from_project(p, rev, path, false)
    }
    pub fn dirty(&self) -> bool {
        self.detached || self.doc.dirty()
    }
    pub fn recover(path: PathBuf) -> Result<Self> {
        let (p, rev) = luma_io::load(&path)?;
        Self::from_project(p, rev, None, true)
    }
    pub fn from_project(
        p: Project,
        rev: u64,
        path: Option<PathBuf>,
        detached: bool,
    ) -> Result<Self> {
        let clip = p.rigs.first().and_then(|r| r.clips.first()).map(|c| c.id);
        let mut scene = Self {
            doc: Document::new(p, rev)?,
            source: path,
            disk_revision: rev,
            rig: 0,
            bone: 0,
            slot: 0,
            frames: 24,
            preroll: 0,
            with_audio: false,
            size: 384,
            detached,
            clip,
            skin: None,
            tick: 0,
            curve: Curve::Linear,
            camera: None,
        };
        scene.sync();
        Ok(scene)
    }
    pub fn save(&mut self, path: PathBuf) -> Result<()> {
        let rev = self.doc.revision();
        if self.source.as_ref() == Some(&path) {
            luma_io::save_checked_snapshot(
                &path,
                self.doc.project(),
                rev,
                self.disk_revision,
                self.doc.saved(),
            )?;
        } else {
            luma_io::save(&path, self.doc.project(), rev, false)?;
        }
        self.source = Some(path);
        self.disk_revision = rev;
        self.doc.mark_saved();
        self.detached = false;
        Ok(())
    }
    pub fn rig(&self) -> &Rig {
        &self.doc.project().rigs[self.rig]
    }
    pub fn bone(&self) -> &Bone {
        &self.rig().bones[self.bone]
    }
    pub fn clip(&self) -> Option<&Clip> {
        self.rig().clips.iter().find(|c| Some(c.id) == self.clip)
    }
    pub fn duration(&self) -> i64 {
        self.clip().map_or(TICKS_PER_SECOND, |c| c.duration)
    }
    pub fn pose(&self) -> Result<Pose> {
        self.rig().sample(self.clip, self.tick, self.skin)
    }
    pub fn sync(&mut self) {
        self.rig = self
            .rig
            .min(self.doc.project().rigs.len().saturating_sub(1));
        self.slot = self.slot.min(self.rig().slots.len().saturating_sub(1));
        self.bone = self.bone.min(self.rig().bones.len().saturating_sub(1));
        if self.clip().is_none() {
            self.clip = None;
        }
        if !self.rig().skins.iter().any(|s| Some(s.id) == self.skin) {
            self.skin = None;
        }
        self.tick = self.tick.clamp(0, self.duration());
    }
    pub fn history(&mut self, redo: bool) -> Result<()> {
        let rev = self.doc.revision();
        if redo {
            self.doc.redo(rev)?
        } else {
            self.doc.undo(rev)?
        }
        self.sync();
        Ok(())
    }
    pub fn apply(&mut self, cmd: &[Command]) -> Result<()> {
        self.doc.apply(self.doc.revision(), cmd, false)?;
        self.sync();
        Ok(())
    }
    pub fn switch_rig(&mut self) {
        self.rig = (self.rig + 1) % self.doc.project().rigs.len();
        self.clip = self.rig().clips.first().map(|c| c.id);
        self.skin = None;
        self.bone = 0;
        self.slot = 0;
        self.tick = 0;
        self.camera = None;
    }
    pub fn switch_skin(&mut self) {
        let skins = &self.rig().skins;
        let next = skins
            .iter()
            .position(|s| Some(s.id) == self.skin)
            .map_or(0, |i| i + 1);
        self.skin = skins.get(next).map(|s| s.id);
    }
    pub fn switch_clip(&mut self, step: i32) {
        let clips = &self.rig().clips;
        let current = clips
            .iter()
            .position(|c| Some(c.id) == self.clip)
            .map_or(0, |i| i as i32 + 1);
        let next = (current + step).rem_euclid(clips.len() as i32 + 1);
        self.clip = clips.get(next.wrapping_sub(1) as usize).map(|c| c.id);
        self.tick = 0;
    }
    pub fn new_clip(&mut self, recipe: Option<Motion>) -> Result<()> {
        let r = self.rig();
        let name = recipe.map_or("Clip".to_string(), |m| format!("{m:?}"));
        let name = unique(&name, |v| r.clips.iter().any(|c| c.name == v));
        let duration = TICKS_PER_SECOND;
        let clip = match recipe {
            None => Clip::new(name, duration),
            Some(m) => {
                motion::draft(r, ClipId::new(), name, m, duration, 1., Default::default())
                    .map_err(|e| {
                        format!(
                            "{e}\nRequired roles for {m:?}: {}. Use Rig > Set motion role.",
                            m.describe().required.join(", ")
                        )
                    })?
                    .clip
            }
        };
        let id = clip.id;
        self.apply(&[Command::AddClip { rig: r.id, clip }])?;
        self.tick = 0;
        self.clip = Some(id);
        Ok(())
    }
    pub fn add_bone(&mut self) -> Result<()> {
        let parent = self.bone();
        let child = Bone {
            id: BoneId::new(),
            parent: Some(parent.id),
            name: unique("Bone", |v| self.rig().bones.iter().any(|b| b.name == v)),
            role: None,
            length: 60.,
            inherit: Inherit::Full,
            rest: Transform {
                x: parent.length,
                ..Default::default()
            },
        };
        let id = child.id;
        self.apply(&[Command::AddBone {
            rig: self.rig().id,
            bone: child,
        }])?;
        self.bone = self
            .rig()
            .bones
            .iter()
            .position(|b| b.id == id)
            .ok_or("Bone creation failed")?;
        self.clip = None;
        self.tick = 0;
        Ok(())
    }
    pub fn track(&self, target: Target) -> Option<&Track> {
        self.clip()?.tracks.iter().find(|t| t.target == target)
    }
    pub fn key_curve(&self, target: Target) -> Curve {
        self.track(target)
            .and_then(|t| {
                t.keys
                    .binary_search_by_key(&self.tick, |k| k.tick)
                    .ok()
                    .map(|i| t.keys[i].curve)
            })
            .unwrap_or(self.curve)
    }
    pub fn value(&self, c: Channel) -> f64 {
        match self.clip() {
            Some(clip) => clip
                .sample(self.bone().id, c, self.tick)
                .unwrap_or_else(|| c.identity()),
            None => self.bone().rest.get(c),
        }
    }
    pub fn change(&mut self, edits: &[(Channel, f64)]) -> Result<()> {
        self.apply(&self.transform_commands(edits))
    }
    fn transform_commands(&self, edits: &[(Channel, f64)]) -> Vec<Command> {
        let rig = self.rig().id;
        let mut bone = self.bone().clone();
        if let Some(clip) = self.clip {
            edits
                .iter()
                .map(|&(channel, value)| Command::SetKey {
                    rig,
                    clip,
                    bone: bone.id,
                    channel,
                    value,
                    tick: self.tick,
                    curve: self.key_curve(Target::Bone {
                        bone: bone.id,
                        channel,
                    }),
                })
                .collect()
        } else {
            for &(c, v) in edits {
                bone.rest.set(c, v);
            }
            vec![Command::UpdateBone { rig, bone }]
        }
    }
    pub fn key(&mut self) -> Result<()> {
        self.clip
            .ok_or("Choose or create a clip to key this bone")?;
        let edits = Channel::ALL.map(|c| (c, self.value(c)));
        self.change(&edits)
    }
    pub fn delete_keys(&mut self) -> Result<()> {
        let clip = self.clip().ok_or("Choose a clip first")?;
        let mut list = vec![];
        for t in &clip.tracks {
            if matches!(t.target,Target::Bone{bone,..} if bone==self.bone().id) {
                for k in t.keys.iter().filter(|k| k.tick == self.tick) {
                    list.push(Command::DeleteKey {
                        rig: self.rig().id,
                        clip: clip.id,
                        key: k.id,
                    });
                }
            }
        }
        if list.is_empty() {
            return Err("No key on this bone at the playhead".into());
        }
        self.apply(&list)
    }
    pub fn fit(&mut self, width: u32, height: u32) -> Result<Camera> {
        let mut camera = match self.camera {
            Some(old) => Camera {
                width,
                height,
                ..old
            },
            None => {
                let pose = self.pose()?;
                let mut fit = Camera::fit(&pose, width, height);
                if pose.draws.is_empty() {
                    let mut lo = [f64::INFINITY; 2];
                    let mut hi = [f64::NEG_INFINITY; 2];
                    for b in &self.rig().bones {
                        let m = pose.world[&b.id];
                        for p in [[m.x, m.y], m.point([b.length, 0.])] {
                            for i in 0..2 {
                                lo[i] = lo[i].min(p[i]);
                                hi[i] = hi[i].max(p[i]);
                            }
                        }
                    }
                    fit.center = std::array::from_fn(|i| (lo[i] + hi[i]) * 0.5);
                    fit.zoom = (width as f64 / (hi[0] - lo[0]).max(180.))
                        .min(height as f64 / (hi[1] - lo[1]).max(180.));
                }
                fit.zoom = fit.zoom.clamp(0.001, 12.) * 0.84;
                fit
            }
        };
        camera.zoom = camera.zoom.clamp(0.0001, 100.);
        self.camera = Some(camera);
        Ok(camera)
    }
}
pub(crate) fn unique(prefix: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut name = prefix.to_owned();
    let mut n = 1;
    while taken(&name) {
        n += 1;
        name = format!("{prefix} {n}");
    }
    name
}

impl Scene {
    pub fn pick(&self, camera: Camera, pos: Point) -> Result<Option<(usize, bool)>> {
        let pose = self.pose()?;
        let mut best = (15.0, true, true);
        let mut hit = None;
        for (i, b) in self.rig().bones.iter().enumerate() {
            let m = pose.world[&b.id];
            for (tip, world) in [(false, [m.x, m.y]), (true, m.point([b.length, 0.]))] {
                if tip && b.length == 0. {
                    continue;
                }
                let [x, y] = camera.screen(world);
                // A child's origin often coincides exactly with a parent tip.
                // Prefer the selected bone, then a joint over another tip.
                let rank = ((x - pos[0]).hypot(y - pos[1]), i != self.bone, tip);
                if rank < best {
                    best = rank;
                    hit = Some((i, tip));
                }
            }
        }
        Ok(hit)
    }

    pub fn preview_drag(&mut self, from: Point, to: Point, tip: bool) -> Result<Pose> {
        let commands = self.drag_commands(from, to, tip)?;
        let draft = self.doc.apply(self.doc.revision(), &commands, true)?;
        draft.rigs[self.rig].sample(self.clip, self.tick, self.skin)
    }

    /// Project the mouse movement into the parent basis. Both coordinates of
    /// a translation are a single history entry, even when keying a clip.
    pub fn drag(&mut self, from: Point, to: Point, tip: bool) -> Result<()> {
        self.apply(&self.drag_commands(from, to, tip)?)
    }
    fn drag_commands(&self, from: Point, to: Point, tip: bool) -> Result<Vec<Command>> {
        let pose = self.pose()?;
        let bone = self.bone();
        let world = pose.world[&bone.id];
        let parent = bone.parent.map(|id| pose.world[&id]).unwrap_or_default();
        let origin = [world.x, world.y];
        let inverse = parent.inverse()?;
        let local = |p| inverse.point(p);
        if tip {
            let basis = parent
                .compose(Transform::default(), bone.inherit)
                .inverse()?;
            let [x, y] = basis.point(origin);
            let angle = |p| {
                let [u, v] = basis.point(p);
                (v - y).atan2(u - x).to_degrees()
            };
            let change = (angle(to) - angle(from) + 180.).rem_euclid(360.) - 180.;
            Ok(self
                .transform_commands(&[(Channel::Rotation, self.value(Channel::Rotation) + change)]))
        } else {
            let a = local(from);
            let b = local(to);
            Ok(self.transform_commands(&[
                (Channel::X, self.value(Channel::X) + b[0] - a[0]),
                (Channel::Y, self.value(Channel::Y) + b[1] - a[1]),
            ]))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parent_space_drag_and_timeline_are_undoable() {
        let mut s = Scene::new(None, true).unwrap();
        s.change(&[(Channel::Rotation, 90.), (Channel::ScaleX, 2.)])
            .unwrap();
        s.add_bone().unwrap();
        s.drag([0., 0.], [0., 40.], false).unwrap();
        assert!((s.bone().rest.x - 20.).abs() < 1e-8);
        s.new_clip(None).unwrap();
        s.key().unwrap();
        s.tick = s.duration() / 2;
        s.drag([0., 40.], [0., 100.], false).unwrap();
        assert!((s.value(Channel::X) - 30.).abs() < 1e-8);
        let now = s.doc.project().clone();
        s.history(false).unwrap();
        assert!(s.value(Channel::X).abs() < 1e-8);
        s.history(true).unwrap();
        assert_eq!(s.doc.project(), &now);
        s.drag([0., 220.], [-60., 100.], true).unwrap();
        assert!((s.value(Channel::Rotation) - 90.).abs() < 1e-8);
        s.delete_keys().unwrap();
        s.switch_clip(-1);
        assert_eq!(s.clip, None);
        s.switch_clip(1);
        s.switch_skin();
        s.switch_rig();
        assert!(s.clip.is_some());
    }
    #[test]
    fn fit_tracks_the_current_frame_without_artwork() {
        let mut s = Scene::new(None, true).unwrap();
        s.add_bone().unwrap();
        s.new_clip(None).unwrap();
        s.key().unwrap();
        s.tick = s.duration();
        s.change(&[(Channel::X, 1300.)]).unwrap();
        let cam = s.fit(800, 600).unwrap();
        assert!((cam.center[0] - 680.).abs() < 1e-6);
        assert!(cam.screen([1360., 0.])[0] < 800.);
    }
    #[test]
    fn selected_joint_wins_over_parent_tip_and_preview_does_not_commit() {
        let mut s = Scene::new(None, true).unwrap();
        s.add_bone().unwrap();
        let cam = s.fit(800, 600).unwrap();
        assert_eq!(s.pick(cam, cam.screen([0., 0.])).unwrap(), Some((1, false)));
        s.add_bone().unwrap();
        assert_eq!(
            s.pick(cam, cam.screen([60., 0.])).unwrap(),
            Some((2, false))
        );
        s.bone = 1;
        assert_eq!(s.pick(cam, cam.screen([60., 0.])).unwrap(), Some((1, true)));
        let rev = s.doc.revision();
        let preview = s.preview_drag([60., 0.], [0., 60.], true).unwrap();
        assert_eq!(s.doc.revision(), rev);
        assert_ne!(s.pose().unwrap(), preview);
        s.drag([60., 0.], [0., 60.], true).unwrap();
        assert_eq!(s.pose().unwrap(), preview);
    }
    #[test]
    fn portable_workflow_roundtrip_checks_newer_revisions() {
        let dir = std::env::temp_dir().join(format!("luma-{}", ProjectId::new()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("test.rigproj");
        let mut s = Scene::new(None, false).unwrap();
        s.new_clip(Some(Motion::Walk)).unwrap();
        let camera = s.fit(160, 160).unwrap();
        let image = luma_io::render(s.doc.project(), &s.pose().unwrap(), camera).unwrap();
        let art = dir.join("pose.png");
        luma_io::save_png(&art, &image).unwrap();
        let batch = s.prepare_art(&[art]).unwrap();
        s.apply(&batch.commands).unwrap();
        s.save(path.clone()).unwrap();
        let mut other = Scene::new(Some(path.clone()), false).unwrap();
        assert_eq!(other.doc.project(), s.doc.project());
        other.new_clip(None).unwrap();
        other.save(path.clone()).unwrap();
        s.key().unwrap();
        assert!(s.save(path).unwrap_err().contains("REVISION_CONFLICT"));
        crate::publish::Publish::start(&s, dir.join("runtime"), s.profile(None).unwrap())
            .unwrap()
            .finish()
            .unwrap();
        std::fs::remove_dir_all(dir).unwrap();
    }
}
