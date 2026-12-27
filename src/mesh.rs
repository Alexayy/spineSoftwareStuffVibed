//! Viewport tools. Build each preview from the original bind data, keeping
//! input frequency independent of weight strength and one undo per stroke.
use crate::session::State;
use luma_core::*;
use luma_document::{Command, mesh};
use std::collections::BTreeMap;

pub(crate) fn owner(rig: &Rig, id: AttachmentId) -> Option<&Attachment> {
    let a = rig.attachments.iter().find(|a| a.id == id)?;
    match a.shape {
        Shape::Mesh { .. } => Some(a),
        Shape::Linked { source, .. } => rig
            .attachments
            .iter()
            .find(|a| a.id == source && matches!(a.shape, Shape::Mesh { .. })),
        _ => None,
    }
}

#[derive(Default)]
pub struct Stroke {
    target: Option<AttachmentId>,
    centers: Vec<Point>,
    falloff: Vec<f64>,
    previous: Point,
}
impl State {
    pub fn pick_vertex(
        &self,
        start: Point,
        pose: &Pose,
        radius: f64,
    ) -> Result<(AttachmentId, usize)> {
        let r = self.rig();
        let slots = r
            .slots
            .iter()
            .map(|s| (s.id, s.bone))
            .collect::<BTreeMap<_, _>>();
        let attachments = r
            .attachments
            .iter()
            .map(|a| (a.id, a))
            .collect::<BTreeMap<_, _>>();
        let mut selected = None;
        let mut minimum = radius;
        let mut inspect = |id: AttachmentId, points: &[Point]| {
            let Some(a) = attachments.get(&id) else {
                return;
            };
            let Some(bone) = slots.get(&a.slot) else {
                return;
            };
            if self.view.locked.contains(bone)
                || self.view.hidden.contains(bone)
                || self.view.no_art
            {
                return;
            }
            if !matches!(a.shape, Shape::Mesh { .. } | Shape::Linked { .. })
                && a.shape.control_points().is_none()
            {
                return;
            }
            for (i, &p) in points.iter().enumerate() {
                let d = dist(start, self.camera.screen(p));
                if d < minimum || (d == minimum && self.mesh_settings.is_target(id)) {
                    minimum = d;
                    selected = Some((id, i));
                }
            }
        };
        for d in pose.draws.iter().rev() {
            inspect(d.attachment, &d.vertices);
        }
        for (&id, points) in &pose.auxiliary {
            inspect(id, points);
        }
        selected.ok_or_else(|| "Start near a vertex, polygon corner or path handle".into())
    }
    pub fn start_stroke(&mut self, start: Point, pose: &Pose) -> Result<()> {
        let (id, nearest) = self.pick_vertex(start, pose, self.radius)?;
        let points = pose
            .auxiliary
            .get(&id)
            .or_else(|| {
                pose.draws
                    .iter()
                    .find(|d| d.attachment == id)
                    .map(|d| &d.vertices)
            })
            .ok_or("Missing surface")?;
        let source = owner(self.rig(), id).map_or(id, |a| a.id);
        self.mesh_settings.pick(source, nearest);
        self.refresh();
        self.stroke = Stroke {
            target: Some(source),
            centers: points.iter().map(|p| self.camera.screen(*p)).collect(),
            falloff: vec![0.; points.len()],
            previous: start,
        };
        Ok(())
    }
    pub fn stroke_to(&mut self, end: Point, done: bool) -> Result<()> {
        let id = self.stroke.target.ok_or("Select a mesh")?;
        let r = self.rig();
        let mut a = r
            .attachments
            .iter()
            .find(|a| a.id == id)
            .ok_or("Missing mesh")?
            .clone();
        let owner = r
            .slots
            .iter()
            .find(|s| s.id == a.slot)
            .ok_or("Missing slot")?
            .bone;
        let st = &mut self.stroke;
        let [x, y] = st.previous;
        let (dx, dy) = (end[0] - x, end[1] - y);
        for (&p, falloff) in st.centers.iter().zip(&mut st.falloff) {
            let t =
                (((p[0] - x) * dx + (p[1] - y) * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0., 1.);
            *falloff = falloff.max(1. - dist(p, [x + dx * t, y + dy * t]) / self.radius);
        }
        st.previous = end;
        let stroke = mesh::Stroke {
            bone: self.bone,
            owner,
            mode: self.mesh_settings.mode,
            locks: &self.mesh_settings.locks,
            strength: self.strength,
            value: self.mesh_settings.replace.unwrap_or(1.),
            coverage: &st.falloff,
        };
        match &mut a.shape {
            Shape::Mesh {
                vertices, indices, ..
            } => mesh::paint(vertices, indices, stroke)?,
            other => mesh::paint_points(other, stroke)?,
        }
        if self.rig().attachments.contains(&a) {
            self.preview = None;
            if done {
                self.refresh();
            }
            return Ok(());
        }
        self.mesh_edit(
            Command::PutAttachment {
                rig: self.rig,
                attachment: a,
            },
            done,
        )
    }
    fn mesh_edit(&mut self, cmd: Command, done: bool) -> Result<()> {
        if done {
            self.apply(&[cmd])
        } else {
            self.preview = Some(self.doc.apply(self.doc.revision(), &[cmd], true)?);
            Ok(())
        }
    }
    pub fn move_vertex(
        &mut self,
        id: AttachmentId,
        i: usize,
        p: Point,
        q: Point,
        done: bool,
    ) -> Result<()> {
        let r = self.rig();
        let displayed = r
            .attachments
            .iter()
            .find(|a| a.id == id)
            .ok_or("Missing attachment")?;
        let mut a = owner(r, id).unwrap_or(displayed).clone();
        let deform = if matches!(
            displayed.shape,
            Shape::Linked {
                share_deform: true,
                ..
            }
        ) {
            a.id
        } else {
            id
        };
        let owner = r
            .slots
            .iter()
            .find(|s| s.id == a.slot)
            .ok_or("Unknown slot")?
            .bone;
        let matrix = displayed.transform.matrix();
        let (count, position, weights) = match &mut a.shape {
            Shape::Mesh { vertices, .. } => {
                let n = vertices.len();
                let v = vertices.get_mut(i).ok_or("Missing vertex")?;
                (n, &mut v.position, Some(&v.weights))
            }
            Shape::Hit { points, weights }
            | Shape::Clip {
                points, weights, ..
            }
            | Shape::Path {
                points, weights, ..
            } => (
                points.len(),
                points.get_mut(i).ok_or("Missing point")?,
                weights.get(i),
            ),
            _ => return Err("Select a mesh, path or polygon".into()),
        };
        let pose = self.pose(self.tick)?;
        let m = if let Some(weights) = weights.filter(|v| !v.is_empty()) {
            weighted_basis(&r.setup_world()?, &pose, weights, owner, matrix)?
        } else {
            pose.world[&owner] * matrix
        };
        let inv = m.inverse()?;
        let delta = |axis: usize| inv.point(q)[axis] - inv.point(p)[axis];
        let cmd = if let Some(clip) = self.clip {
            let target = Target::Deform { attachment: deform };
            let track = r.clip(clip)?.tracks.iter().find(|t| t.target == target);
            let mut offsets = match track.and_then(|t| t.sample(self.tick)) {
                Some(Value::Deform(points)) => points,
                _ => vec![[0., 0.]; count],
            };
            offsets[i][0] += delta(0);
            offsets[i][1] += delta(1);
            let curve = track
                .and_then(|t| t.keys.iter().find(|k| k.tick == self.tick))
                .map_or(self.curve, |k| k.curve);
            Command::Key {
                rig: self.rig,
                clip,
                target,
                tick: self.tick,
                value: Value::Deform(offsets),
                curve,
            }
        } else {
            position[0] += delta(0);
            position[1] += delta(1);
            Command::PutAttachment {
                rig: self.rig,
                attachment: a,
            }
        };
        self.mesh_edit(cmd, done)
    }
}
fn dist(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn weighted_basis(
    bind: &BTreeMap<BoneId, Affine>,
    pose: &Pose,
    weights: &BTreeMap<BoneId, f64>,
    owner: BoneId,
    matrix: Affine,
) -> Result<Affine> {
    let mut m = Affine {
        a: 0.,
        b: 0.,
        c: 0.,
        d: 0.,
        x: 0.,
        y: 0.,
    };
    for (bone, w) in weights {
        let x = pose.world[bone] * bind[bone].inverse()?;
        m.a += x.a * w;
        m.b += x.b * w;
        m.c += x.c * w;
        m.d += x.d * w;
        m.x += x.x * w;
        m.y += x.y * w;
    }
    Ok(m * bind[&owner] * matrix)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dragging_links_changes_the_chosen_deformation_track_only() -> Result<()> {
        for share_deform in [true, false] {
            let mut s = State::new(luma_document::demo(), 0, None)?;
            let source = s.rig().attachments[0].id;
            let link = AttachmentId::new();
            let asset = s.doc.project().assets[0].id;
            s.apply(&[Command::EditMesh {
                rig: s.rig,
                attachment: source,
                edit: mesh::Edit::Link {
                    id: link,
                    asset,
                    name: "Variant".into(),
                    share_deform,
                    activate: true,
                },
            }])?;
            let mut instance = s
                .rig()
                .attachments
                .iter()
                .find(|a| a.id == link)
                .unwrap()
                .clone();
            instance.transform.rotation += 34.;
            instance.transform.scale_y = -1.5;
            s.apply(&[Command::PutAttachment {
                rig: s.rig,
                attachment: instance,
            }])?;
            let start = s.pose(s.tick)?.draws[0].vertices[2];
            let end = [start[0] + 2., start[1] - 4.];
            s.move_vertex(link, 2, start, end, true)?;
            let actual = s.pose(s.tick)?.draws[0].vertices[2];
            assert!(dist(end, actual) < 1e-7);
            let expected = if share_deform { source } else { link };
            assert!(s.clip().unwrap().tracks.iter().any(|t| t.target
                == Target::Deform {
                    attachment: expected
                }));
            s.history(false)?;
            assert_eq!(s.pose(s.tick)?.draws[0].vertices[2], start);
        }
        Ok(())
    }
}
