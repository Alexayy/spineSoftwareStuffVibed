//! The overlay stays a fixed number of screen pixels. Dragging is evaluated
//! in the inherited basis at pointer-down, independently of preview updates.
use super::*;
use crate::Tool;
pub(crate) struct Handles {
    pub pivot: Point,
    pub size: f64,
    pub ends: [Point; 2],
}
impl Handles {
    pub fn hit(&self, p: Point) -> Option<usize> {
        self.ends
            .iter()
            .position(|q| (p[0] - q[0]).hypot(p[1] - q[1]) <= 10. * self.size)
    }
}
impl State {
    pub fn handles(&self, pose: &Pose) -> Option<Handles> {
        if !matches!(self.tool, Tool::Scale | Tool::Shear)
            || self.view.locked.contains(&self.bone)
            || self.view.hidden.contains(&self.bone)
            || pose.inactive_bones.contains(&self.bone)
        {
            return None;
        }
        let size = self.view.direct.size();
        if let Some(point) = self.shared_pivot() {
            let pivot = self.camera.screen(point);
            let [x, y] = pivot;
            let r = super::pivot::RADIUS * size;
            return Some(Handles {
                size,
                pivot,
                ends: [[x + r, y], [x, y - r]],
            });
        }
        let m = *pose.world.get(&self.bone)?;
        let pivot = self.camera.screen([m.x, m.y]);
        let ends = [[m.a, -m.b], [m.c, -m.d]].map(|[x, y]| {
            let k = 55. * size / x.hypot(y).max(1e-9);
            [pivot[0] + x * k, pivot[1] + y * k]
        });
        Some(Handles { pivot, ends, size })
    }
    pub(crate) fn handle_changes(&self, axis: usize, p: Point, q: Point) -> Result<(Channel, f64)> {
        let (_, _, inv) = self
            .view
            .group
            .iter()
            .find(|v| v.0 == self.bone)
            .ok_or("No active handle")?;
        let [px, py] = inv.point(p);
        let [qx, qy] = inv.point(q);
        let fine = if self.view.fine { 0.1 } else { 1. };
        if self.tool == Tool::Scale {
            let factor = (px * qx + py * qy) / (px * px + py * py).max(1e-12);
            let ratio = self.view.direct.snap_ratio(1. + (factor - 1.) * fine);
            if ratio.abs() < 1e-6 {
                return Err("Scale would collapse the selected axis".into());
            }
            Ok(([Channel::ScaleX, Channel::ScaleY][axis], ratio))
        } else {
            let angle = (qy.atan2(qx) - py.atan2(px)).to_degrees();
            let mut delta = ((angle + 180.).rem_euclid(360.) - 180.) * fine;
            if self.view.angle_snap > 0. {
                delta = (delta / self.view.angle_snap).round() * self.view.angle_snap;
            }
            Ok(([Channel::ShearX, Channel::ShearY][axis], delta))
        }
    }
    pub(crate) fn world_position(&mut self, axis: usize, value: &str) -> Result<()> {
        if self.layer.is_some() {
            return Err("Disable layered preview before editing".into());
        }
        let pose = self.pose(self.tick)?;
        let m = pose.world[&self.bone];
        let mut target = [m.x, m.y];
        target[axis] = numeric(value, target[axis])?;
        let parent = self
            .bone()
            .parent
            .map(|id| pose.world[&id])
            .unwrap_or_default();
        let [x, y] = parent.inverse()?.point(target);
        // A solver may own the joint. Verify against the evaluated result before
        // committing to avoid silently keying a position it cannot reach.
        let saved = self.preview.take();
        let trial = self
            .change(&[(Channel::X, x), (Channel::Y, y)], true, false)
            .and_then(|_| self.pose(self.tick));
        self.preview = saved;
        let actual = trial?.world[&self.bone];
        if (actual.x - target[0]).hypot(actual.y - target[1]) > 1e-6 {
            return Err("A constraint changes this position. Move its target instead".into());
        }
        self.change(&[(Channel::X, x), (Channel::Y, y)], false, false)
    }
}
pub(crate) fn numeric(input: &str, current: f64) -> Result<f64> {
    let input = input.trim();
    let parse = |s: &str| {
        s.trim()
            .parse::<f64>()
            .map_err(|_| "Enter a numeric transform")
    };
    let value = if let Some(v) = input.strip_prefix("+=") {
        current + parse(v)?
    } else if let Some(v) = input.strip_prefix("-=") {
        current - parse(v)?
    } else if let Some(v) = input.strip_prefix("*=") {
        current * parse(v)?
    } else if let Some(v) = input.strip_prefix("/=") {
        current / parse(v)?
    } else {
        parse(input)?
    };
    if !value.is_finite() {
        return Err("Use a finite value and a nonzero divisor".into());
    }
    Ok(value)
}
