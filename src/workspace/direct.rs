//! Direct setup and constraint controls. Picking and painting share geometry
//! in GTK logical coordinates. Store the initial basis for the whole drag.
use super::*;
use crate::Tool;

#[derive(Default)]
pub(crate) struct Options {
    pub hide_tips: bool,
    pub hide_targets: bool,
    pub large: bool,
    pub monitor_scale: u32,
    pub length_step: f64,
    pub scale_step: f64,
    pub last: Vec<Marker>,
}
impl Options {
    pub fn size(&self) -> f64 {
        if self.large { 1.5 } else { 1. }
    }
    pub fn snap_ratio(&self, ratio: f64) -> f64 {
        1. + snap(ratio - 1., self.scale_step)
    }
}
pub(crate) fn snap(n: f64, step: f64) -> f64 {
    if step > 0. {
        (n / step).round() * step
    } else {
        n
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Length,
    Target,
    Turn,
}
pub(crate) struct Marker {
    pub kind: Kind,
    pub bone: BoneId,
    pub at: Point,
    pub from: Point,
    pub caption: String,
    pub help: String,
}
impl Marker {
    pub fn hit(&self, point: Point, factor: f64) -> bool {
        (point[0] - self.at[0]).hypot(point[1] - self.at[1]) <= 10. * factor
    }
}

#[derive(Clone, Copy)]
struct Binding {
    owner: BoneId,
    target: BoneId,
    tip: Option<BoneId>,
}
fn binding(c: &Constraint) -> Option<Binding> {
    let (owner, target, tip) = match c.solver {
        Solver::Ik {
            bone,
            child,
            target,
            ..
        } => (bone, target, Some(child.unwrap_or(bone))),
        Solver::IkChain {
            bone, tip, target, ..
        } => (bone, target, Some(tip)),
        Solver::Copy { bone, target, .. } | Solver::Transform { bone, target, .. } => {
            (bone, target, None)
        }
        _ => return None,
    };
    Some(Binding { owner, target, tip })
}

#[derive(Clone, Copy)]
pub(crate) struct Gesture {
    bone: BoneId,
    zoom: f64,
    movement: Movement,
}
#[derive(Clone, Copy)]
enum Movement {
    Length {
        axis: Point,
        original: f64,
    },
    Turn {
        original: f64,
        start: Point,
        inv: Affine,
    },
    Target {
        local: Point,
        origin: Point,
        parent_inverse: Affine,
    },
}

impl State {
    pub(crate) fn direct_markers(&self, pose: &Pose) -> Vec<Marker> {
        if self.tool != Tool::Move || !self.bones || self.layer.is_some() {
            return Vec::new();
        }
        let Ok(rig) = self.source().rig(self.rig) else {
            return Vec::new();
        };
        let opt = &self.view.direct;
        let size = opt.size();
        let visible =
            |id: &BoneId| !self.view.hidden.contains(id) && !pose.inactive_bones.contains(id);
        let mut markers = vec![];
        if !opt.hide_targets {
            for c in &rig.constraints {
                let Some(Binding { owner, target, tip }) = binding(c) else {
                    continue;
                };
                if !(self.is_selected(owner)
                    || self.is_selected(target)
                    || tip.is_some_and(|id| self.is_selected(id)))
                    || pose.inactive_constraints.contains(&c.id)
                    || !visible(&owner)
                    || !visible(&target)
                    || !visible(&tip.unwrap_or(owner))
                    || self.view.locked.contains(&target)
                {
                    continue;
                }
                let m = pose.world[&target];
                let at = self.camera.screen([m.x, m.y]);
                let Ok(b) = rig.bone(target) else {
                    continue;
                };
                let turn = match c.solver {
                    Solver::Copy {
                        channel: Channel::Rotation,
                        ..
                    } => true,
                    Solver::Copy {
                        channel: Channel::X | Channel::Y,
                        ..
                    } => false,
                    Solver::Copy { .. } => continue,
                    Solver::Transform { weights, .. } if weights[0] == 0. && weights[1] == 0. => {
                        if weights[2] == 0. {
                            continue;
                        }
                        true
                    }
                    _ => false,
                };
                if turn {
                    let norm = m.a.hypot(m.b);
                    if norm <= 1e-10 {
                        continue;
                    }
                    let radius = 37. * size / norm;
                    markers.push(Marker {
                        kind: Kind::Turn,
                        bone: target,
                        at: [at[0] + radius * m.a, at[1] - radius * m.b],
                        from: at,
                        caption: format!("Turn {:.2}°", pose.locals[&target].rotation),
                        help: format!("{} · Drag around {} to rotate the target.", c.name, b.name),
                    });
                    if markers.len() == 64 {
                        break;
                    }
                    continue;
                }
                let (from, caption) = if let Some(tip) = tip {
                    let Ok(b) = rig.bone(tip) else {
                        continue;
                    };
                    let p = pose.world[&tip].point([b.length, 0.]);
                    let gap = (m.x - p[0]).hypot(m.y - p[1]);
                    (self.camera.screen(p), format!("IK gap {gap:.2}"))
                } else {
                    let driven = pose.world[&owner];
                    (
                        self.camera.screen([driven.x, driven.y]),
                        "Target".to_owned(),
                    )
                };
                let help = format!(
                    "{} · Drag {} to move the target. Alt gives finer control.",
                    c.name, b.name
                );
                markers.push(Marker {
                    kind: Kind::Target,
                    bone: target,
                    at,
                    from,
                    caption,
                    help,
                });
                if markers.len() == 64 {
                    break;
                }
            }
        }
        if self.clip.is_none()
            && !opt.hide_tips
            && visible(&self.bone)
            && !self.view.locked.contains(&self.bone)
            && let Ok(b) = rig.bone(self.bone)
        {
            let m = pose.world[&self.bone];
            let norm = m.a.hypot(m.b);
            if norm > 1e-10 {
                let from = self.camera.screen(m.point([b.length, 0.]));
                // Short and zero-length bones need a separate grip away from
                // the joint origin. Keep target diamonds reachable as well.
                let extra = (22. * size - b.length * norm * self.camera.zoom).max(0.);
                let mut at = [from[0] + extra * m.a / norm, from[1] - extra * m.b / norm];
                if markers.iter().any(|m| m.hit(at, size * 2.)) {
                    at[0] += 24. * size * m.b / norm;
                    at[1] += 24. * size * m.a / norm;
                }
                markers.push(Marker {
                    kind: Kind::Length,
                    bone: b.id,
                    at,
                    from,
                    caption: format!("{:.3}", b.length),
                    help: format!(
                        "Drag along {} to change its setup length. Alt gives finer control.",
                        b.name
                    ),
                });
            }
        }
        markers
    }
    pub(crate) fn start_direct(&mut self, pose: &Pose, start: Point) -> Result<Option<Gesture>> {
        let factor = self.view.direct.size();
        let Some(marker) = self
            .direct_markers(pose)
            .into_iter()
            .find(|m| m.hit(start, factor))
        else {
            return Ok(None);
        };
        let bone = marker.bone;
        let m = pose.world[&bone];
        let movement = match marker.kind {
            Kind::Length => Movement::Length {
                axis: [m.a, m.b],
                original: self.bone().length,
            },
            Kind::Turn => {
                let b = self.rig().bone(bone)?;
                let parent = b.parent.map(|id| pose.world[&id]).unwrap_or_default();
                let mut axes = parent.compose(Transform::default(), b.inherit);
                axes.x = m.x;
                axes.y = m.y;
                let inv = axes.inverse()?;
                let arm = inv.point(self.camera.world(start));
                let original = self.local(bone).rotation;
                self.select(bone);
                Movement::Turn {
                    original,
                    start: arm,
                    inv,
                }
            }
            Kind::Target => {
                let parent = self
                    .rig()
                    .bone(bone)?
                    .parent
                    .map(|id| pose.world[&id])
                    .unwrap_or_default();
                let parent_inverse = parent.inverse()?;
                let t = self.local(bone);
                self.select(bone);
                Movement::Target {
                    local: [t.x, t.y],
                    origin: [m.x, m.y],
                    parent_inverse,
                }
            }
        };
        self.status = marker.help;
        Ok(Some(Gesture {
            bone,
            zoom: self.camera.zoom,
            movement,
        }))
    }
    pub(crate) fn set_length(&mut self, length: f64, preview: bool) -> Result<()> {
        if !(0. ..=1e9).contains(&length) {
            return Err("Use a bone length between 0 and 1 billion".into());
        }
        if self.view.locked.contains(&self.bone) {
            return Err("Unlock this joint before changing length".into());
        }
        let mut bone = self.bone().clone();
        if length == bone.length {
            if self.clip.is_none() {
                self.preview = None;
                self.redraw = true;
            }
            return Ok(());
        }
        bone.length = length;
        let edits = self.rest_edits([(bone.id, bone)].into())?;
        if preview {
            self.preview = Some(self.doc.apply(self.doc.revision(), &edits, true)?);
            self.redraw = true;
            Ok(())
        } else {
            self.apply(&edits)
        }
    }
    pub(crate) fn restore_direct(&mut self) -> Result<()> {
        self.preview = None;
        if !self.staged.is_empty() {
            self.change(&[], true, false)?;
        }
        Ok(())
    }
    pub(crate) fn direct_drag(
        &mut self,
        gesture: Gesture,
        dx: f64,
        dy: f64,
        done: bool,
    ) -> Result<()> {
        if self.bone != gesture.bone
            || self.tool != Tool::Move
            || self.layer.is_some()
            || self.view.locked.contains(&gesture.bone)
            || self.view.hidden.contains(&gesture.bone)
        {
            return Err("Handle or selection changed during drag".into());
        }
        let unit = if self.view.fine { 0.1 } else { 1. } / gesture.zoom;
        let (x, y) = (dx * unit, -dy * unit);
        match gesture.movement {
            Movement::Length {
                axis: [a, b],
                original,
            } => {
                let delta = (a * x + b * y) / (a * a + b * b);
                let length = if delta.abs() < 1e-10 {
                    original
                } else {
                    snap((original + delta).max(0.), self.view.direct.length_step)
                };
                self.set_length(length, !done)?;
                self.status = format!("{}    Length {length:.5}", self.bone().name);
            }
            Movement::Turn {
                original,
                start: [a, b],
                inv,
            } => {
                let (u, v) = (dx / gesture.zoom, -dy / gesture.zoom);
                let (x, y) = (a + inv.a * u + inv.c * v, b + inv.b * u + inv.d * v);
                if x.hypot(y) < 1e-10 {
                    return Err("Drag around the joint, away from its center".into());
                }
                let angle = (y.atan2(x) - b.atan2(a)).to_degrees();
                let delta = snap(
                    ((angle + 180.).rem_euclid(360.) - 180.)
                        * if self.view.fine { 0.1 } else { 1. },
                    self.view.angle_snap,
                );
                if delta.abs() < 1e-10 {
                    return self.restore_direct();
                }
                let rotation = original + delta;
                let changes = [(Channel::Rotation, rotation)];
                self.change(&changes, true, false)?;
                if (self.pose(self.tick)?.locals[&gesture.bone].rotation - rotation).abs() > 1e-6 {
                    self.restore_direct()?;
                    return Err("Another constraint prevents rotating this target".into());
                }
                self.channel = Channel::Rotation;
                self.status = format!("{}    Rotation {rotation:.4}°", self.bone().name);
                if done {
                    self.change(&changes, false, false)?;
                }
            }
            Movement::Target {
                local,
                origin,
                parent_inverse: inv,
            } => {
                let [x, y] = [x, y].map(|v| snap(v, self.view.snap));
                let mut changes = vec![];
                for (ch, v, d) in [
                    (Channel::X, local[0], inv.a * x + inv.c * y),
                    (Channel::Y, local[1], inv.b * x + inv.d * y),
                ] {
                    if d.abs() > 1e-10 {
                        changes.push((ch, v + d));
                    }
                }
                if changes.is_empty() {
                    return self.restore_direct();
                }
                // Validate the evaluated target, as another solver may drive it.
                self.change(&changes, true, false)?;
                let actual = self.pose(self.tick)?.world[&gesture.bone];
                if (actual.x - origin[0] - x).hypot(actual.y - origin[1] - y) > 1e-6 {
                    self.restore_direct()?;
                    return Err("Another constraint prevents moving this target".into());
                }
                self.channel = changes[0].0;
                self.status = format!(
                    "{}    Target ({:.4}, {:.4})",
                    self.bone().name,
                    actual.x,
                    actual.y
                );
                if done {
                    self.change(&changes, false, false)?;
                }
            }
        }
        Ok(())
    }
}

pub(super) fn controls(panel: &Panel, st: &Shared, s: &State) {
    title(panel, "MOVE HANDLES");
    let line = row();
    let d = &s.view.direct;
    toggle(&line, st, "Tips", !d.hide_tips, |s| {
        s.view.direct.hide_tips ^= true
    });
    toggle(&line, st, "Targets", !d.hide_targets, |s| {
        s.view.direct.hide_targets ^= true
    });
    toggle(&line, st, "Large", d.large, |s| s.view.direct.large ^= true);
    panel.append(&line);
    let note = text("Setup square edits length. Diamond moves a target. Circle turns it.");
    note.set_wrap(true);
    note.set_ellipsize(gtk::pango::EllipsizeMode::None);
    note.set_max_width_chars(30);
    panel.append(&note);
    let mut names = vec!["Select constraint target…".into()];
    let mut targets = vec![];
    let bones = s
        .rig()
        .bones
        .iter()
        .map(|b| (b.id, &b.name))
        .collect::<BTreeMap<_, _>>();
    for c in &s.rig().constraints {
        if let Some(b) = binding(c) {
            names.push(format!("{}  ·  {}", c.name, bones[&b.target]));
            targets.push(b.target);
        }
    }
    if !targets.is_empty() {
        choice(panel, st, "Constraint target", &names, 0, move |s, i| {
            if let Some(&id) = targets.get(i.wrapping_sub(1)) {
                s.rig().bone(id)?;
                if s.view.locked.contains(&id)
                    || s.view.hidden.contains(&id)
                    || s.pose(s.tick)?.inactive_bones.contains(&id)
                {
                    return Err("Show, unlock and activate this target first".into());
                }
                s.select(id);
                s.tool = Tool::Move;
                s.bones = true;
                s.view.direct.hide_targets = false;
                s.frame_bones()?;
            }
            Ok(())
        });
    }
}
