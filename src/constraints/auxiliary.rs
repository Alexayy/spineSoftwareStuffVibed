use super::*;
use gtk::cairo::Context;

pub fn overlay(c: &Context, s: &State, pose: &Pose) {
    if pose.auxiliary.is_empty() {
        return;
    }
    let _ = c.save();
    c.set_line_width(1.6);
    let Ok(rig) = s.source().rig(s.rig) else {
        return;
    };
    let slots = rig
        .slots
        .iter()
        .map(|v| (v.id, v.bone))
        .collect::<std::collections::BTreeMap<_, _>>();
    for a in &rig.attachments {
        let Some(&owner) = slots.get(&a.slot) else {
            continue;
        };
        if s.view.hidden.contains(&owner) || s.view.no_art {
            continue;
        }
        let Some(points) = pose.auxiliary.get(&a.id) else {
            continue;
        };
        let Some(&first) = points.first() else {
            continue;
        };
        let screen = |p| s.camera.screen(p);
        let [x, y] = screen(first);
        c.new_path();
        c.move_to(x, y);
        match &a.shape {
            Shape::Path { closed, .. } => {
                c.set_source_rgb(0.41, 0.84, 1.);
                for i in (0..points.len().saturating_sub(2)).step_by(3) {
                    let [u, v] = screen(points[i + 1]);
                    let [a, b] = screen(points[i + 2]);
                    let end = points.get(i + 3).or_else(|| closed.then_some(&first));
                    if let Some(&p) = end {
                        let [x, y] = screen(p);
                        c.curve_to(u, v, a, b, x, y);
                    }
                }
                let _ = c.stroke();
                if s.clip.is_none() {
                    c.set_source_rgba(0.4, 0.8, 1., 0.55);
                    for (i, &point) in points.iter().enumerate() {
                        let [x, y] = screen(point);
                        if i % 3 == 1 {
                            let [a, b] = screen(points[i - 1]);
                            c.move_to(a, b);
                            c.line_to(x, y);
                        }
                        if i % 3 == 2 {
                            let [a, b] = screen(*points.get(i + 1).unwrap_or(&first));
                            c.move_to(a, b);
                            c.line_to(x, y);
                        }
                        let _ = c.stroke();
                        c.arc(
                            x,
                            y,
                            if i % 3 == 0 { 4. } else { 2. },
                            0.,
                            std::f64::consts::TAU,
                        );
                        let _ = c.fill();
                    }
                }
            }
            Shape::Hit { .. } | Shape::Clip { .. } => {
                if matches!(a.shape, Shape::Hit { .. }) {
                    c.set_source_rgb(1., 0.67, 0.17);
                } else {
                    c.set_source_rgb(0.86, 0.46, 1.);
                }
                for &v in &points[1..] {
                    let [u, w] = screen(v);
                    c.line_to(u, w);
                }
                c.close_path();
                let _ = c.stroke();
            }
            Shape::Point => {
                c.set_source_rgb(1., 0.43, 0.39);
                c.arc(x, y, 5., 0., std::f64::consts::TAU);
                if let Some(&d) = points.get(1) {
                    let [u, v] = screen(d);
                    let angle = (v - y).atan2(u - x);
                    c.move_to(x, y);
                    c.line_to(x + 18. * angle.cos(), y + 18. * angle.sin());
                }
                let _ = c.stroke();
            }
            _ => continue,
        }
        use crate::session::Tool;
        if matches!(s.tool, Tool::Paint | Tool::Mesh)
            && let Some((_, weights)) = a.shape.control_points()
        {
            for (i, &p) in points.iter().enumerate() {
                let [x, y] = screen(p);
                let influences = weights.get(i);
                let w = influences
                    .and_then(|map| map.get(&s.bone))
                    .copied()
                    .unwrap_or(
                        if owner == s.bone && influences.is_none_or(Influences::is_empty) {
                            1.
                        } else {
                            0.
                        },
                    );
                if s.mesh_settings.selected(a.id, i) {
                    c.set_source_rgb(0.25, 1., 0.96);
                } else if s.tool == Tool::Paint {
                    c.set_source_rgb(0.24 + 0.76 * w, 0.46, 0.96 - 0.74 * w);
                } else {
                    c.set_source_rgb(1., 0.71, 0.33);
                }
                c.arc(x, y, 4., 0., std::f64::consts::TAU);
                let _ = c.fill();
            }
        }
        c.move_to(x + 6., y - 8.);
        let _ = c.show_text(&a.name);
    }
    let _ = c.restore();
}

fn pairs(value: &str) -> Result<Vec<Point>> {
    value
        .split(';')
        .map(|pair| {
            let (x, y) = pair
                .split_once(',')
                .ok_or("Enter x,y pairs separated by semicolons")?;
            let parse = |v: &str| v.trim().parse::<f64>().map_err(|_| "Expected a coordinate");
            Ok([parse(x)?, parse(y)?])
        })
        .collect()
}
fn coords(points: &[Point]) -> String {
    points
        .iter()
        .map(|[x, y]| format!("{x},{y}"))
        .collect::<Vec<_>>()
        .join("; ")
}

fn insert(s: &mut State, mut a: Attachment, new: bool) -> Result<()> {
    let rig = s.rig;
    let slot = a.slot;
    let mut cmds = vec![];
    if new {
        let mut name = a.name.clone();
        let mut n = 2;
        while s.rig().slots.iter().any(|v| v.name == name) {
            name = format!("{} {n}", a.name);
            n += 1;
        }
        a.name = name.clone();
        cmds.push(Command::PutSlot {
            rig,
            slot: Slot {
                dark: [0.; 4],
                id: slot,
                name,
                bone: s.bone,
                attachment: Some(a.id),
                color: WHITE,
                blend: Blend::Normal,
            },
        });
        // New masks cover a visible interval immediately. Keep existing
        // setup and keyed permutations valid in the same transaction.
        let mask = matches!(a.shape, Shape::Clip { .. });
        if mask {
            cmds.push(Command::DrawOrder {
                rig,
                order: std::iter::once(slot)
                    .chain(s.rig().slots.iter().map(|v| v.id))
                    .collect(),
            });
        }
        for clip in &s.rig().clips {
            for track in clip.tracks.iter().filter(|t| t.target == Target::Order) {
                for k in &track.keys {
                    let Value::Order(mut order) = k.value.clone() else {
                        continue;
                    };
                    if mask {
                        order.insert(0, slot)
                    } else {
                        order.push(slot)
                    }
                    cmds.push(Command::Key {
                        rig,
                        clip: clip.id,
                        target: Target::Order,
                        tick: k.tick,
                        value: Value::Order(order),
                        curve: Curve::Step,
                    });
                }
            }
        }
    }
    cmds.push(Command::PutAttachment { rig, attachment: a });
    s.apply(&cmds)
}

const KINDS: [&str; 5] = [
    "Point",
    "Hit area",
    "Clip mask",
    "Cubic path",
    "Image sequence",
];
fn index(a: &Attachment) -> Option<usize> {
    match a.shape {
        Shape::Point => Some(0),
        Shape::Hit { .. } => Some(1),
        Shape::Clip { .. } => Some(2),
        Shape::Path { .. } => Some(3),
        Shape::Sequence { .. } => Some(4),
        _ => None,
    }
}
pub(super) fn inspector(panel: &Panel, st: &Shared, s: &State) {
    title(panel, "AUXILIARY ART");
    let mut labels = vec!["Add or edit…".to_string()];
    let mut options = vec![];
    for (i, k) in KINDS.iter().enumerate() {
        labels.push(format!("+ {k}"));
        options.push((i, None));
    }
    for a in &s.rig().attachments {
        if s.rig()
            .slots
            .iter()
            .any(|v| v.id == a.slot && v.bone == s.bone)
            && let Some(kind) = index(a)
        {
            labels.push(format!("Edit {}", a.name));
            options.push((kind, Some(a.id)));
        }
    }
    let editor = column();
    let shared = st.clone();
    let e = editor.clone();
    choice(
        panel,
        st,
        "Edit or add attachment",
        &labels,
        0,
        move |s, i| {
            clear(&e);
            if let Some(&(kind, id)) = options.get(i.wrapping_sub(1)) {
                let old = s.rig().attachments.iter().find(|a| Some(a.id) == id);
                fields(&e, &shared, s, kind, old);
            }
            Ok(())
        },
    );
    panel.append(&editor);
}

fn fields(panel: &Panel, st: &Shared, s: &State, kind: usize, old: Option<&Attachment>) {
    let new = old.is_none();
    let base = old.cloned().unwrap_or_else(|| Attachment {
        id: AttachmentId::new(),
        name: KINDS[kind].into(),
        slot: SlotId::new(),
        transform: Transform::default(),
        shape: Shape::Point,
    });
    let name = entry(panel, "Name", &base.name);
    let x = entry(panel, "X", &base.transform.x.to_string());
    let y = entry(panel, "Y", &base.transform.y.to_string());
    let rot = entry(panel, "Angle", &base.transform.rotation.to_string());
    let shape: Box<dyn Fn() -> Result<Shape>> = match kind {
        0 => Box::new(|| Ok(Shape::Point)),
        1..=3 => {
            let points = match &base.shape {
                Shape::Hit { points, .. }
                | Shape::Clip { points, .. }
                | Shape::Path { points, .. } => coords(points),
                _ if kind == 3 => "0,0; 35,55; 90,55; 120,0".into(),
                _ => "-48,-48; 48,-48; 48,48; -48,48".into(),
            };
            let weights = base
                .shape
                .control_points()
                .map(|(_, w)| w.to_vec())
                .unwrap_or_default();
            let input = entry(panel, "Points", &points);
            input.set_tooltip_text(Some("Local x,y pairs separated by semicolons. A cubic segment has two control points between its ends."));
            let closed = gtk::CheckButton::with_label("Closed path");
            let mut end = None;
            if kind == 2 {
                let choice = if let Shape::Clip { end, .. } = base.shape {
                    end
                } else {
                    None
                };
                let slots = std::iter::once((None, "Last slot".into())).chain(
                    s.rig()
                        .slots
                        .iter()
                        .filter(|slot| slot.id != base.slot)
                        .map(|v| (Some(v.id), v.name.clone())),
                );
                end = Some(picker(panel, "Through", slots, Some(choice)));
            } else if kind == 3 {
                closed.set_active(matches!(base.shape, Shape::Path { closed: true, .. }));
                panel.append(&closed);
                if new {
                    let path = input.clone();
                    let looped = closed.clone();
                    button(panel, st, "Reverse points", move |_| {
                        let mut p = pairs(&path.text())?;
                        if looped.is_active() {
                            p[1..].reverse()
                        } else {
                            p.reverse();
                        }
                        path.set_text(&coords(&p));
                        Ok(())
                    });
                } else {
                    let hint = text("Reverse in Mesh to keep keys and weights aligned.");
                    hint.set_wrap(true);
                    hint.set_ellipsize(gtk::pango::EllipsizeMode::None);
                    panel.append(&hint);
                }
            }
            Box::new(move || {
                let points = pairs(&input.text())?;
                Ok(match kind {
                    1 => Shape::Hit {
                        points,
                        weights: weights.clone(),
                    },
                    2 => Shape::Clip {
                        weights: weights.clone(),
                        points,
                        end: end.as_ref().ok_or("Missing end selector")?()?,
                    },
                    _ => Shape::Path {
                        weights: weights.clone(),
                        points,
                        closed: closed.is_active(),
                    },
                })
            })
        }
        _ => {
            let assets = &s.doc.project().assets;
            let Some(first) = assets.first() else {
                panel.append(&text("Import images first."));
                return;
            };
            let (frames, w, h) = match &base.shape {
                Shape::Sequence {
                    assets: ids,
                    width,
                    height,
                } => (
                    ids.iter()
                        .filter_map(|id| assets.iter().position(|a| a.id == *id))
                        .map(|i| (i + 1).to_string())
                        .collect::<Vec<_>>()
                        .join(","),
                    *width,
                    *height,
                ),
                _ => (
                    "1".to_string(),
                    f64::from(first.width),
                    f64::from(first.height),
                ),
            };
            let input = entry(panel, "Frames", &frames);
            input.set_tooltip_text(Some(
                "Comma-separated image numbers. Repeating images is allowed.",
            ));
            let mut names = vec!["Append image…".to_string()];
            names.extend(
                assets
                    .iter()
                    .enumerate()
                    .map(|(i, a)| format!("{}   {}", i + 1, a.name)),
            );
            let frames = input.clone();
            choice(
                panel,
                st,
                "Append image to sequence",
                &names,
                0,
                move |_, i| {
                    if i > 0 {
                        let old = frames.text();
                        frames.set_text(&if old.is_empty() {
                            i.to_string()
                        } else {
                            format!("{old},{i}")
                        });
                    }
                    Ok(())
                },
            );
            let ids = assets.iter().map(|a| a.id).collect::<Vec<_>>();
            let w = entry(panel, "Width", &w.to_string());
            let h = entry(panel, "Height", &h.to_string());
            Box::new(move || {
                let frames = input.text();
                let assets = frames
                    .split(',')
                    .map(|s| {
                        s.trim()
                            .parse::<usize>()
                            .ok()
                            .and_then(|i| ids.get(i.wrapping_sub(1)).copied())
                            .ok_or_else(|| "Unknown frame image".to_string())
                    })
                    .collect::<Result<Vec<_>>>()?;
                Ok(Shape::Sequence {
                    assets,
                    width: number(&w)?,
                    height: number(&h)?,
                })
            })
        }
    };
    button(
        panel,
        st,
        if new {
            "Create attachment"
        } else {
            "Update attachment"
        },
        move |s| {
            let mut a = base.clone();
            a.name = name.text().trim().to_string();
            a.transform.x = number(&x)?;
            a.transform.y = number(&y)?;
            a.transform.rotation = number(&rot)?;
            a.shape = shape()?;
            insert(s, a, new)
        },
    )
    .add_css_class("primary");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clip_creation_preserves_existing_keyed_permutations() -> Result<()> {
        let mut s = State::new(luma_document::demo(), 0, None)?;
        let clip = s.clip.unwrap();
        let order = s.rig().slots.iter().rev().map(|a| a.id).collect();
        s.apply(&[Command::Key {
            rig: s.rig,
            clip,
            target: Target::Order,
            tick: 0,
            value: Value::Order(order),
            curve: Curve::Step,
        }])?;
        s.select_clip(None);
        let slot = SlotId::new();
        let a = Attachment {
            id: AttachmentId::new(),
            name: "Mask".into(),
            slot,
            transform: Default::default(),
            shape: Shape::Clip {
                weights: Vec::new(),
                points: pairs("-20,-20; 10,-20; 20,30")?,
                end: None,
            },
        };
        insert(&mut s, a, true)?;
        assert_eq!(s.rig().slots[0].id, slot);
        let p = s.rig().sample(Some(clip), 0, None)?;
        assert!(p.draws.iter().all(|d| d.clips.len() == 1));
        s.history(false)?;
        assert!(!s.rig().slots.iter().any(|v| v.id == slot));
        Ok(())
    }

    #[test]
    fn timed_sequence_and_dynamics_survive_history_save_render_and_runtime_export() -> Result<()> {
        let mut s = State::new(luma_document::demo(), 0, None)?;
        let rig = s.rig;
        let clip = s.clip.unwrap();
        let bone = s.rig().bones[3].id;
        s.select(bone);
        let attachment = AttachmentId::new();
        let frames = s.doc.project().assets[..3]
            .iter()
            .map(|a| a.id)
            .collect::<Vec<_>>();
        insert(
            &mut s,
            Attachment {
                id: attachment,
                name: "Signal".into(),
                slot: SlotId::new(),
                transform: Default::default(),
                shape: Shape::Sequence {
                    assets: frames.clone(),
                    width: 22.,
                    height: 14.,
                },
            },
            true,
        )?;
        let target = Target::Sequence { attachment };
        let constraint = Constraint {
            id: ConstraintId::new(),
            name: "Head lag".into(),
            mix: 1.,
            solver: Solver::Dynamics {
                bone,
                channel: Channel::Rotation,
                hz: 120,
                stiffness: 15.,
                damping: 2.,
                mass: 1.,
                inertia: 0.4,
                force: 120.,
                limit: 12.,
                force_bone: None,
            },
        };
        s.apply(&[
            Command::PutConstraint { rig, constraint },
            Command::Key {
                rig,
                clip,
                target,
                tick: FRAME,
                value: Value::Sequence(SequencePlayback {
                    mode: SequenceMode::ReversePingPong,
                    start: 2,
                    ticks_per_frame: FRAME,
                }),
                curve: Curve::Step,
            },
        ])?;
        let pose = s.pose(FRAME)?;
        let signal = |p: &Pose| {
            p.draws
                .iter()
                .find(|d| d.attachment == attachment)
                .unwrap()
                .asset
        };
        assert_eq!(signal(&pose), frames[2]);
        assert_eq!(signal(&s.pose(2 * FRAME)?), frames[1]);
        s.history(false)?;
        assert_eq!(signal(&s.pose(FRAME)?), frames[0]);
        s.history(true)?;
        assert_eq!(pose, s.pose(FRAME)?);
        let dir = std::env::temp_dir().join(format!("luma-rig-{}", ProjectId::new()));
        std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
        let path = dir.join("signal.rigproj");
        luma_io::save(&path, s.doc.project(), s.doc.revision(), false)?;
        let (project, rev) = luma_io::load(&path)?;
        assert_eq!(rev, s.doc.revision());
        // Export verifies the staged bundle by loading both JSON and binary.
        luma_io::export(&dir.join("bundle"), &project)?;
        let mut player = Player::new(std::sync::Arc::new(project.rig(rig)?.clone()));
        player.play(0, clip, false, 0)?;
        let camera = luma_io::Camera::fit(&pose, 160, 160);
        for i in 0..=15 {
            let expected = s.pose(i * FRAME)?;
            let actual = player.pose()?;
            assert_eq!(actual, expected);
            assert_eq!(
                luma_io::render(&project, &actual, camera)?,
                luma_io::render(s.doc.project(), &expected, camera)?
            );
            player.advance(FRAME)?;
        }
        std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
        Ok(())
    }
}
