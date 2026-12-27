//! Auxiliary corners and cubic controls share the mesh and paint gestures.
use super::*;

fn change(s: &mut State, id: AttachmentId, f: impl FnOnce(&mut Shape) -> Result<()>) -> Result<()> {
    if s.clip.is_some() {
        return Err("Edit point bindings in Setup".into());
    }
    let mut attachment = s
        .rig()
        .attachments
        .iter()
        .find(|a| a.id == id)
        .ok_or("Missing surface")?
        .clone();
    f(&mut attachment.shape)?;
    s.apply(&[Command::PutAttachment {
        rig: s.rig,
        attachment,
    }])
}

fn reverse<T>(items: &mut [T], closed: bool) {
    if closed && !items.is_empty() {
        items[1..].reverse();
    } else {
        items.reverse();
    }
}
fn reverse_path(s: &mut State, id: AttachmentId) -> Result<()> {
    let mut attachment = s
        .rig()
        .attachments
        .iter()
        .find(|a| a.id == id)
        .ok_or("Missing path")?
        .clone();
    let Shape::Path {
        points,
        weights,
        closed,
    } = &mut attachment.shape
    else {
        return Err("Select a path".into());
    };
    let closed = *closed;
    reverse(points, closed);
    reverse(weights, closed);
    let target = Target::Deform { attachment: id };
    let mut cmds = vec![Command::PutAttachment {
        rig: s.rig,
        attachment,
    }];
    for clip in &s.rig().clips {
        for key in clip
            .tracks
            .iter()
            .filter(|t| t.target == target)
            .flat_map(|t| &t.keys)
        {
            let Value::Deform(mut points) = key.value.clone() else {
                return Err("Invalid path offsets".into());
            };
            reverse(&mut points, closed);
            cmds.push(Command::Key {
                rig: s.rig,
                clip: clip.id,
                target,
                tick: key.tick,
                value: Value::Deform(points),
                curve: key.curve,
            });
        }
    }
    s.apply(&cmds)?;
    s.mesh_settings.pick(id, 0);
    Ok(())
}
fn handles(shape: &mut Shape, index: usize, smooth: bool) -> Result<()> {
    let Shape::Path { points, closed, .. } = shape else {
        return Err("Select a path".into());
    };
    let n = points.len();
    if index >= n || !index.is_multiple_of(3) || (!*closed && (index == 0 || index + 1 == n)) {
        return Err("Choose an interior knot".into());
    }
    let left = (index + n - 3) % n;
    let right = (index + 3) % n;
    for (control, adjacent, sign) in [
        ((index + n - 1) % n, left, -1.),
        ((index + 1) % n, right, 1.),
    ] {
        for axis in 0..2 {
            let delta = if smooth {
                sign * (points[right][axis] - points[left][axis]) / 6.
            } else {
                (points[adjacent][axis] - points[index][axis]) / 3.
            };
            points[control][axis] = points[index][axis] + delta;
        }
    }
    Ok(())
}

pub(super) fn inspector(panel: &Panel, st: &Shared, s: &State, a: &Attachment, owner: BoneId) {
    let Some((points, weights)) = a.shape.control_points() else {
        return;
    };
    let id = a.id;
    let n = points.len();
    let i = if s.mesh_settings.is_target(id) {
        s.mesh_settings.index.min(n - 1)
    } else {
        0
    };
    field(panel, st, "Point", &(i + 1).to_string(), move |s, v| {
        let point = v.parse::<usize>().map_err(|_| "Enter a point number")?;
        if !(1..=n).contains(&point) {
            return Err(format!("Select point 1 to {n}"));
        }
        s.mesh_settings.pick(id, point - 1);
        s.refresh();
        Ok(())
    });
    let w = weights.get(i);
    let count = weights.iter().filter(|v| !v.is_empty()).count();
    panel.append(&text(&format!("{count} of {n} points weighted")));
    if s.tool == Tool::Paint {
        let weight = w.and_then(|v| v.get(&s.bone)).copied().unwrap_or(
            if w.is_none_or(Influences::is_empty) && owner == s.bone {
                1.
            } else {
                0.
            },
        );
        field(panel, st, "Weight", &weight.to_string(), move |s, v| {
            let value = v.parse().map_err(|_| "Enter a weight from 0 to 1")?;
            let locks = locks(s);
            let bone = s.bone;
            change(s, id, |shape| {
                mesh::set_point_weight(shape, i, owner, bone, value, &locks)
            })?;
            s.mesh_settings.pick(id, i);
            Ok(())
        });
        for (&bone, &value) in w.into_iter().flatten() {
            if let Ok(v) = s.rig().bone(bone) {
                button(
                    panel,
                    st,
                    &format!("{}    {:.2}%", v.name, 100. * value),
                    move |s| {
                        s.mesh_settings.pick(id, i);
                        s.select(bone);
                        Ok(())
                    },
                );
            }
        }
        let bones = s
            .rig()
            .bones
            .iter()
            .filter(|v| s.is_selected(v.id))
            .map(|v| v.id)
            .collect::<Vec<_>>();
        jobs::button(
            panel,
            st,
            &format!("Auto bind to {} selected bones", bones.len()),
            move |s| {
                if has_locks(s) {
                    return Err("Unlock all influences before replacing this binding".into());
                }
                Ok(Command::Bind {
                    rig: s.rig,
                    attachment: id,
                    bones: bones.clone(),
                })
            },
        );
        button(panel, st, "Reset points to slot bone", move |s| {
            if has_locks(s) {
                return Err("Unlock all influences before resetting".into());
            }
            change(s, id, |shape| {
                shape.point_weights_mut().ok_or("Missing points")?.clear();
                Ok(())
            })
        })
        .set_sensitive(count > 0);
        return;
    }
    let [x, y] = points[i];
    field(
        panel,
        st,
        "Bind x, y",
        &format!("{x}, {y}"),
        move |s, input| {
            let (x, y) = input.split_once(',').ok_or("Enter x, y coordinates")?;
            let p = [
                x.trim().parse().map_err(|_| "Invalid x")?,
                y.trim().parse().map_err(|_| "Invalid y")?,
            ];
            change(s, id, |shape| {
                let (Shape::Path { points, .. }
                | Shape::Hit { points, .. }
                | Shape::Clip { points, .. }) = shape
                else {
                    return Err("Select a curve or polygon".into());
                };
                *points.get_mut(i).ok_or("Missing point")? = p;
                Ok(())
            })?;
            s.mesh_settings.pick(id, i);
            Ok(())
        },
    );
    if let Shape::Path { closed, .. } = a.shape {
        if let Ok(length) = s.pose(s.tick).and_then(|p| p.path_length(id, closed)) {
            panel.append(&text(&format!("World length   {length:.2} px")));
        }
        if i.is_multiple_of(3) && (closed || (i > 0 && i + 1 < n)) {
            let line = row();
            for (label, smooth) in [("Smooth knot", true), ("Corner", false)] {
                button(&line, st, label, move |s| {
                    change(s, id, |shape| handles(shape, i, smooth))
                })
                .set_hexpand(true);
            }
            panel.append(&line);
        }
        button(panel, st, "Reverse path and keys", move |s| {
            reverse_path(s, id)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn weighted_handles_paint_drag_reverse_and_roundtrip() -> Result<()> {
        let mut p = luma_document::demo();
        let r = &mut p.rigs[0];
        let root = r.bones[0].id;
        let joint = r.bones[2].id;
        let slot = SlotId::new();
        let id = AttachmentId::new();
        let points = vec![[210., 0.], [232., 8.], [248., 16.], [263., 35.]];
        let shape = Shape::Path {
            points: points.clone(),
            weights: Vec::new(),
            closed: false,
        };
        let legacy = serde_json::to_value(&shape).unwrap();
        assert!(legacy.get("weights").is_none());
        assert_eq!(serde_json::from_value::<Shape>(legacy).unwrap(), shape);
        r.slots.push(Slot {
            dark: [0.; 4],
            id: slot,
            name: "Cable".into(),
            bone: root,
            attachment: Some(id),
            color: WHITE,
            blend: Blend::Normal,
        });
        r.attachments.push(Attachment {
            id,
            slot,
            name: "Guide".into(),
            transform: Transform::default(),
            shape,
        });
        let mut s = State::new(p, 0, None)?;
        let clip = s.clip;
        s.select_clip(None);
        s.select(joint);
        s.tool = Tool::Paint;
        s.radius = 3.;
        s.strength = 0.25;
        let pose = s.pose(0)?;
        let start = s.camera.screen(pose.auxiliary[&id][1]);
        assert_eq!(s.pick_vertex(start, &pose, 5.)?, (id, 1));
        s.start_stroke(start, &pose)?;
        s.stroke_to(start, true)?;
        let weights = s
            .rig()
            .attachments
            .last()
            .unwrap()
            .shape
            .control_points()
            .unwrap()
            .1;
        assert_eq!(weights[1][&joint], 0.25);
        assert_eq!(weights[1][&root], 0.75);
        assert!(weights[0].is_empty());
        s.history(false)?;
        s.apply(&[Command::Bind {
            rig: s.rig,
            attachment: id,
            bones: vec![root, joint],
        }])?;
        for (a, b) in s.pose(0)?.auxiliary[&id].iter().zip(points) {
            assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 1e-8);
        }
        s.select_clip(clip);
        s.tool = Tool::Mesh;
        s.tick = FRAME * 4;
        let before = s.pose(s.tick)?.auxiliary[&id][1];
        let end = [before[0] - 3., before[1] + 4.];
        s.move_vertex(id, 1, before, end, true)?;
        let original = s.pose(s.tick)?.auxiliary[&id].clone();
        assert!((original[1][0] - end[0]).hypot(original[1][1] - end[1]) < 1e-8);
        let tick = s.tick;
        s.select_clip(None);
        let revision = s.doc.revision();
        reverse_path(&mut s, id)?;
        assert_eq!(s.doc.revision(), revision + 1);
        let reversed = s.rig().sample(clip, tick, None)?.auxiliary[&id].clone();
        assert_eq!(
            reversed,
            original.clone().into_iter().rev().collect::<Vec<_>>()
        );
        let dir = std::env::temp_dir().join(format!("luma-cable-{}", ProjectId::new()));
        std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
        let path = dir.join("guide.rigproj");
        luma_io::save(&path, s.doc.project(), s.doc.revision(), false)?;
        let (restored, _) = luma_io::load(&path)?;
        assert_eq!(
            restored.rig(s.rig)?.sample(clip, tick, None)?.auxiliary[&id],
            reversed
        );
        // Export rejects either runtime representation if the reload differs.
        luma_io::export(&dir.join("bundle"), &restored)?;
        std::fs::remove_dir_all(dir).map_err(|e| e.to_string())?;
        s.history(false)?;
        assert_eq!(s.rig().sample(clip, tick, None)?.auxiliary[&id], original);
        Ok(())
    }
}
