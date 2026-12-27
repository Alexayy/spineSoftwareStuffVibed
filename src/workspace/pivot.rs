//! Shared world-space rotation and axis scaling. The snapshot stays fixed
//! across drag updates, including when the active joint has selected ancestors.
use super::*;
use crate::Tool;
use luma_document::setup::local_preserving_turns;

pub(crate) const RADIUS: f64 = 55.;

pub(crate) struct Start {
    pivot: Point,
    tool: Tool,
    selected: Ids,
    locals: BTreeMap<BoneId, Transform>,
    world: BTreeMap<BoneId, Affine>,
}

fn near(a: Affine, b: Affine) -> bool {
    [a.a, a.b, a.c, a.d, a.x, a.y]
        .into_iter()
        .zip([b.a, b.b, b.c, b.d, b.x, b.y])
        .all(|(x, y)| (x - y).abs() <= 1e-7 + 1e-10 * x.abs())
}

impl State {
    pub(crate) fn shared_pivot(&self) -> Option<Point> {
        self.view
            .pivot
            .filter(|_| matches!(self.tool, Tool::Rotate | Tool::Scale))
    }
    pub(crate) fn pivot_ring_hit(&self, p: Point) -> bool {
        self.tool == Tool::Rotate
            && self.shared_pivot().is_some_and(|point| {
                let [x, y] = self.camera.screen(point);
                ((p[0] - x).hypot(p[1] - y) - RADIUS * self.view.direct.size()).abs()
                    <= 7. * self.view.direct.size()
            })
    }
    pub(crate) fn center_pivot(&mut self, active: bool) -> Result<()> {
        let pose = self.pose(self.tick)?;
        let mut sum = [0., 0.];
        let mut count = 0.;
        for (&id, m) in &pose.world {
            if id == self.bone || (!active && self.view.extra.contains(&id)) {
                sum[0] += m.x;
                sum[1] += m.y;
                count += 1.;
            }
        }
        if count == 0. {
            return Err("Select a joint first".into());
        }
        self.view.pivot = Some(sum.map(|v| v / count));
        self.refresh();
        Ok(())
    }
    pub(crate) fn start_pivot(&mut self, pose: Pose, pivot: Point) -> Result<()> {
        let mut selected = self.view.extra.clone();
        selected.insert(self.bone);
        for &id in &selected {
            if self.view.locked.contains(&id) || pose.inactive_bones.contains(&id) {
                return Err("Unlock and activate every selected joint first".into());
            }
            let old = self.local(id);
            if Channel::ALL
                .into_iter()
                .any(|ch| (old.get(ch) - pose.locals[&id].get(ch)).abs() > 1e-7)
            {
                return Err("A constraint drives a selected joint. Move its target instead".into());
            }
            pose.world[&id].inverse()?;
        }
        self.view.pivot_start = Some(Start {
            pivot,
            selected,
            tool: self.tool,
            locals: pose.locals,
            world: pose.world,
        });
        Ok(())
    }
    pub(crate) fn pivot_drag(
        &mut self,
        p: Point,
        q: Point,
        axis: Option<usize>,
        done: bool,
    ) -> Result<()> {
        let result = self.try_pivot(p, q, axis, done);
        if done {
            self.view.pivot_start = None;
        }
        if result.is_err() {
            self.preview = None;
            if !self.staged.is_empty() {
                self.change(&[], true, false)?;
            }
        }
        result
    }
    fn try_pivot(&mut self, p: Point, q: Point, axis: Option<usize>, done: bool) -> Result<()> {
        let start = self
            .view
            .pivot_start
            .as_ref()
            .ok_or("Missing pivot snapshot")?;
        if start.tool != self.tool
            || self.layer.is_some()
            || self.view.pivot != Some(start.pivot)
            || start.selected.len() != self.view.extra.len() + 1
            || start
                .selected
                .iter()
                .any(|id| !self.is_selected(*id) || self.view.locked.contains(id))
        {
            return Err("Selection or controls changed during the shared transform".into());
        }
        let [x, y] = start.pivot;
        let fine = if self.view.fine { 0.1 } else { 1. };
        let mut motion = Transform::default();
        let channel = if self.tool == Tool::Rotate {
            let angle = |p: Point| (p[1] - y).atan2(p[0] - x).to_degrees();
            if (p[1] - y).hypot(p[0] - x) < 1e-9 || (q[1] - y).hypot(q[0] - x) < 1e-9 {
                return Err("Drag the rotation ring away from its center".into());
            }
            motion.rotation = ((angle(q) - angle(p) + 180.).rem_euclid(360.) - 180.) * fine;
            let snap = self.view.angle_snap;
            if snap > 0. {
                motion.rotation = (motion.rotation / snap).round() * snap;
            }
            Channel::Rotation
        } else {
            let Some(axis) = axis else {
                return Ok(());
            };
            let initial = p[axis] - start.pivot[axis];
            let ratio = self
                .view
                .direct
                .snap_ratio(1. + (q[axis] - p[axis]) / initial * fine);
            if !ratio.is_finite() || ratio.abs() < 1e-6 {
                return Err("Scale would collapse a shared axis".into());
            }
            let ch = [Channel::ScaleX, Channel::ScaleY][axis];
            motion.set(ch, ratio);
            ch
        };
        let mut matrix = motion.matrix();
        let [u, v] = matrix.point(start.pivot);
        matrix.x = x - u;
        matrix.y = y - v;
        let mut world = BTreeMap::<BoneId, Affine>::new();
        let mut changes = Vec::new();
        let compensate = self.clip.is_none() && self.compensation.children;
        for bone in self.rig().ordered()? {
            let id = bone.id;
            let parent = bone.parent.map(|p| world[&p]).unwrap_or_default();
            let old = start.locals[&id];
            let inherited = parent.compose(old, bone.inherit);
            if !start.selected.contains(&id) {
                world.insert(
                    id,
                    if compensate {
                        start.world[&id]
                    } else {
                        inherited
                    },
                );
                continue;
            }
            let target = matrix * start.world[&id];
            world.insert(id, target);
            // Full inheritance usually gets a selected child to the desired
            // pose with no extra keys. Compensation needs an explicit override.
            if near(inherited, target) {
                if compensate {
                    changes.push((id, Channel::X, old.x));
                }
                continue;
            }
            let next = local_preserving_turns(parent, target, bone.inherit, old)?;
            for ch in Channel::ALL {
                if (next.get(ch) - old.get(ch)).abs() > 1e-9 {
                    changes.push((id, ch, next.get(ch)));
                }
            }
        }
        if changes.is_empty() || matrix == Affine::default() {
            self.preview = None;
            if !self.staged.is_empty() {
                self.change(&[], true, false)?;
            }
            return Ok(());
        }
        let targets: Vec<_> = start.selected.iter().map(|&id| (id, world[&id])).collect();
        self.change_group(&changes, true, false)?;
        let trial = self.pose(self.tick)?;
        if targets
            .iter()
            .any(|(id, target)| !near(trial.world[id], *target))
        {
            return Err(
                "A constraint prevents the shared transform. Move its target instead".into(),
            );
        }
        self.channel = channel;
        if done {
            self.change_group(&changes, false, false)?;
        }
        Ok(())
    }
}

pub(super) fn controls(panel: &Panel, st: &Shared, s: &State) {
    title(panel, "ROTATE AND SCALE");
    let enabled = s.view.pivot.is_some();
    let mode = button(panel, st, "Shared pivot", |s| {
        if s.view.pivot.is_none() {
            s.center_pivot(false)
        } else {
            s.view.pivot = None;
            s.refresh();
            Ok(())
        }
    });
    mode.set_tooltip_text(Some(
        "Rotate and scale selected joints around one world point",
    ));
    if enabled {
        mode.add_css_class("chosen");
    }
    if let Some(pivot) = s.view.pivot {
        let line = row();
        button(&line, st, "Selection center", |s| s.center_pivot(false));
        button(&line, st, "Active joint", |s| s.center_pivot(true));
        panel.append(&line);
        for (i, label) in ["Pivot X", "Pivot Y"].into_iter().enumerate() {
            field(panel, st, label, &pivot[i].to_string(), move |s, v| {
                let point = s.view.pivot.as_mut().ok_or("Enable shared pivot first")?;
                let n = gizmo::numeric(v, point[i])?;
                if n.abs() > 1e9 {
                    return Err("Pivot coordinate exceeds the transform limit of 1 billion".into());
                }
                point[i] = n;
                s.refresh();
                Ok(())
            });
        }
    }
}
