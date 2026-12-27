use super::*;
use luma_document::timeline::Edit;
#[test]
fn rational_grid_subframe_seek_and_zoom() -> Result<()> {
    let mut s = studio()?;
    s.timing.rate = timing::Rate::parse("24000/1001")?;
    assert!(timing::Rate::parse("30/0").is_err());
    for i in 1..=30 {
        s.frame_step(1);
        assert_eq!(s.tick, 5005 * i);
    }
    s.timing.snap = false;
    s.timing.zoom(FRAME * 60, 0.5, 0.5, 0.);
    assert_eq!(s.timing.window(FRAME * 60), (FRAME * 15, FRAME * 45));
    canvas::scrub(&mut s, 774, 200, 457., 10., true, false)?;
    canvas::scrub(&mut s, 774, 200, 457., 10., false, true)?;
    assert_eq!(s.tick, FRAME * 30 + 200);
    s.timing.range = Some((FRAME * 25, FRAME * 35));
    s.play()?;
    s.advance_ticks(FRAME * 17);
    assert_eq!(s.tick, FRAME * 27 + 200);
    assert!(!s.doc.dirty());
    Ok(())
}

#[test]
fn box_clipboard_collision_and_undo() -> Result<()> {
    let mut s = studio()?;
    canvas::start_scrub(&mut s, 774, 200, 420., 30., gdk::ModifierType::SHIFT_MASK)?;
    canvas::scrub(&mut s, 774, 200, 491., 70., false, true)?;
    assert_eq!(s.selection_keys().len(), 2);
    s.copy_keys(false)?;
    s.seek(FRAME * 30);
    assert!(s.paste_keys().is_err());
    assert_eq!(s.doc.revision(), 0);
    s.seek(FRAME * 25);
    s.paste_keys()?;
    assert_eq!(s.selection_keys().len(), 2);
    assert_eq!(
        s.clip()
            .unwrap()
            .tracks
            .iter()
            .filter(|t| t.keys.iter().any(|k| k.tick == 25 * FRAME))
            .count(),
        2
    );
    s.timing_edit(Edit::Delete, true)?;
    assert_eq!(s.doc.revision(), 1);
    s.history(false)?;
    assert!(!s.doc.dirty());
    assert!(s.timing.selection.is_empty());
    Ok(())
}

#[test]
fn cubic_handle_drag_previews_then_commits_once() -> Result<()> {
    let mut s = studio()?;
    s.graph = true;
    let old = s.key_at(s.channel).unwrap().curve;
    canvas::scrub(&mut s, 774, 200, 264., 185., true, false)?;
    assert!(s.timing.handle.is_some());
    canvas::scrub(&mut s, 774, 200, 216., 115., false, false)?;
    assert!(s.preview.is_some());
    assert_eq!(s.doc.revision(), 0);
    canvas::scrub(&mut s, 774, 200, 216., 115., false, true)?;
    let Curve::Bezier { outgoing, .. } = s.key_at(s.channel).unwrap().curve else {
        panic!()
    };
    assert_eq!(outgoing, [0.2, 0.5]);
    assert_eq!(s.doc.revision(), 1);
    s.history(false)?;
    assert_eq!(s.key_at(s.channel).unwrap().curve, old);
    Ok(())
}

#[test]
fn parent_and_child_group_translation_is_applied_once_and_recalled() -> Result<()> {
    let mut s = studio()?;
    let owner = s.rig;
    let parent = s.bone;
    let child = s
        .rig()
        .bones
        .iter()
        .find(|b| b.role.as_deref() == Some("head"))
        .unwrap()
        .id;
    let before = s.pose(0)?;
    s.toggle_bone(child, false);
    s.view.snap = 4.;
    let p = s.camera.screen([0., 28.]);
    s.begin(p, 1)?;
    s.drag_to(31., 15., true)?;
    let pose = s.pose(0)?;
    for b in [parent, child] {
        assert!((pose.world[&b].x - before.world[&b].x - 20.).abs() < 1e-9);
        assert!((pose.world[&b].y - before.world[&b].y + 12.).abs() < 1e-9);
    }
    assert_eq!(s.doc.revision(), 1);
    assert_eq!(pose.locals[&child], before.locals[&child]);
    s.history(false)?;
    s.view.locked.insert(child);
    assert!(s.begin(p, 1).is_err());
    s.view.locked.clear();
    let other = blank("Other").rigs.remove(0);
    let id = other.id;
    s.apply(&[Command::AddRig { definition: other }])?;
    s.seek(FRAME * 7);
    s.switch_rig(id)?;
    assert!(s.view.extra.is_empty() && s.clip.is_none());
    s.switch_rig(owner)?;
    assert!(s.is_selected(parent) && s.is_selected(child));
    assert!(s.clip.is_some());
    assert_eq!(s.tick, FRAME * 7);
    Ok(())
}
#[test]
fn selection_and_guides_do_not_change_the_exported_pose() -> Result<()> {
    let mut s = studio()?;
    let before = s.pose(0)?;
    let one = s.rig().bones[0].id;
    let two = s.rig().bones[1].id;
    s.view.locked.insert(one);
    s.view.hidden.insert(two);
    s.view.marquee = Some(([0., 0.], [0., 0.]));
    s.marquee_to(800., 500., true)?;
    assert!(!s.is_selected(one) && !s.is_selected(two));
    assert!(s.view.extra.len() > 2);
    s.frame_bones()?;
    s.view.checker = true;
    s.view.rulers = true;
    s.ghosts = true;
    s.view.reference = Some(s.doc.project().assets[0].id);
    s.view.reference_alpha = 0.5;
    let image = ImageSurface::create(Format::ARgb32, 800, 500).unwrap();
    let c = Context::new(&image).unwrap();
    canvas::viewport(&c, &mut s, 800, 500)?;
    assert_eq!(before, s.pose(0)?);
    assert!(!s.doc.dirty());
    Ok(())
}

#[test]
fn gizmo_uses_the_inherited_axes_and_stages_a_single_edit() -> Result<()> {
    let mut s = studio()?;
    let id = s.bone;
    let before = s.pose(0)?;
    for (tool, axis, channel) in [
        (Tool::Scale, 0, Channel::ScaleX),
        (Tool::Scale, 1, Channel::ScaleY),
        (Tool::Shear, 0, Channel::ShearX),
        (Tool::Shear, 1, Channel::ShearY),
    ] {
        s.tool = tool;
        let handles = s.handles(&before).unwrap();
        let [x, y] = handles.ends[axis];
        let dx = x - handles.pivot[0];
        let dy = y - handles.pivot[1];
        let delta = if tool == Tool::Scale {
            [dx * 0.25, dy * 0.25]
        } else {
            [dy * 0.5, -dx * 0.5]
        };
        s.begin([x, y], 1)?;
        assert_eq!(s.drag.unwrap().axis, Some(axis));
        s.drag_to(delta[0], delta[1], false)?;
        assert!(!s.doc.dirty());
        s.drag_to(delta[0], delta[1], true)?;
        let x = s.pose(0)?.locals[&id].get(channel);
        let expected = if tool == Tool::Scale {
            1.25
        } else {
            0.5_f64.atan().to_degrees()
        };
        assert!((x - expected).abs() < 1e-6);
        s.history(false)?;
    }
    s.select(
        s.rig()
            .bones
            .iter()
            .find(|b| b.role.as_deref() == Some("head"))
            .unwrap()
            .id,
    );
    let m = before.world[&s.bone];
    s.world_position(0, "+=17.5")?;
    let moved = s.pose(0)?.world[&s.bone];
    assert!((moved.x - m.x - 17.5).abs() < 1e-8 && (moved.y - m.y).abs() < 1e-8);
    assert!(s.world_position(1, "/=0").is_err());
    s.history(false)?;
    assert_eq!(s.pose(0)?, before);
    Ok(())
}

#[test]
fn overlap_picker_respects_hidden_locked_and_transparent_draws() -> Result<()> {
    let mut s = studio()?;
    s.bones = false;
    let mut pose = s.pose(0)?;
    let primary = &s.rig().slots[0];
    let secondary = s
        .rig()
        .slots
        .iter()
        .find(|v| v.bone != primary.bone)
        .unwrap();
    let (back, front) = (primary.bone, secondary.bone);
    let mut draw = pose.draws[0].clone();
    let asset = &s
        .source()
        .assets
        .iter()
        .find(|a| a.id == draw.asset)
        .unwrap();
    let i = asset
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .position(|p| p[3] > 0)
        .unwrap() as u32;
    let uv = [
        ((i % asset.width) as f64 + 0.5) / asset.width as f64,
        ((i / asset.width) as f64 + 0.5) / asset.height as f64,
    ];
    draw.slot = primary.id;
    draw.vertices = vec![[-4., -4.], [4., -4.], [0., 4.]];
    draw.indices = vec![0, 1, 2];
    draw.uvs = vec![uv; 3];
    let mut top = draw.clone();
    top.slot = secondary.id;
    pose.draws = vec![draw, top];
    let point = s.camera.screen([0., 0.]);
    assert_eq!(s.candidates(&pose, point), vec![front, back]);
    s.view.locked.insert(front);
    assert_eq!(s.candidates(&pose, point), vec![back]);
    s.view.locked.clear();
    pose.draws[1].color[3] = 0.;
    s.view.hidden.insert(back);
    assert!(s.candidates(&pose, point).is_empty());
    Ok(())
}

#[test]
fn rest_compensation_previews_edits_preserves_children_and_art_and_undoes() -> Result<()> {
    let mut s = studio()?;
    s.select_clip(None);
    s.compensation.children = true;
    s.compensation.artwork = true;
    let before = s.rig().clone();
    let original = before.setup_world()?;
    let changes = [
        (Channel::X, 17.),
        (Channel::Rotation, 140.),
        (Channel::ScaleY, -1.2),
        (Channel::ShearX, 20.),
    ];
    let child = before
        .bones
        .iter()
        .find(|b| b.parent == Some(s.bone))
        .unwrap()
        .id;
    s.view.locked.insert(child);
    assert!(s.change(&changes, false, false).is_err());
    assert!(!s.doc.dirty());
    s.view.locked.clear();
    s.change(&changes, true, false)?;
    let draft = s.source().rig(s.rig)?.clone();
    assert_eq!(s.rig(), &before);
    s.change(&changes, false, false)?;
    assert_eq!(s.rig(), &draft);
    assert_eq!(s.rig().clips, before.clips);
    let world = s.rig().setup_world()?;
    let near = |a: Affine, b: Affine| {
        for p in [[0., 0.], [1., 0.], [0., 1.]] {
            let [x, y] = a.point(p);
            let [u, v] = b.point(p);
            assert!((x - u).hypot(y - v) < 1e-8, "{a:?} vs {b:?}");
        }
    };
    assert_ne!(original[&s.bone], world[&s.bone]);
    for b in &before.bones {
        if b.id != s.bone {
            near(original[&b.id], world[&b.id]);
        }
    }
    for (a, b) in before.attachments.iter().zip(&s.rig().attachments) {
        let owner = before.slots.iter().find(|s| s.id == a.slot).unwrap().bone;
        near(
            original[&owner] * a.transform.matrix(),
            world[&owner] * b.transform.matrix(),
        );
        assert_eq!(a.shape, b.shape);
    }
    assert_eq!(s.doc.revision(), 1);
    s.history(false)?;
    assert_eq!(s.rig(), &before);
    s.compensation.children = false;
    s.change(&[(Channel::X, 25.)], false, false)?;
    assert_ne!(s.rig().setup_world()?[&child], original[&child]);
    assert!(s.change(&[(Channel::ScaleX, 0.)], false, false).is_err());
    assert_eq!(s.doc.revision(), 3);
    Ok(())
}

#[test]
fn shared_rotation_previews_once_per_branch_and_commits_one_history_entry() -> Result<()> {
    let mut s = studio()?;
    assert!(s.view.pivot.is_none());
    let parent = s.bone;
    let child = s
        .rig()
        .bones
        .iter()
        .find(|b| b.role.as_deref() == Some("head"))
        .unwrap()
        .id;
    let other = s
        .rig()
        .bones
        .iter()
        .find(|b| b.role.as_deref() == Some("thigh_left"))
        .unwrap()
        .id;
    let before = s.pose(0)?;
    s.toggle_bone(other, false);
    s.toggle_bone(child, false);
    s.tool = Tool::Rotate;
    s.center_pivot(true)?;
    assert_eq!(
        s.view.pivot,
        Some([before.world[&child].x, before.world[&child].y])
    );
    s.center_pivot(false)?;
    let [x, y] = s.view.pivot.unwrap();
    let [cx, cy] = s.camera.screen([x, y]);
    s.begin([cx + 55., cy], 1)?;
    s.drag_to(-10., -20., false)?;
    s.drag_to(-55., -55., false)?;
    let preview = s.pose(0)?;
    for id in [parent, child, other] {
        for v in [[0., 0.], [10., 3.]] {
            let [u, w] = before.world[&id].point(v);
            let [i, j] = preview.world[&id].point(v);
            assert!((x - (w - y) - i).hypot(y + (u - x) - j) < 1e-7);
        }
    }
    assert_eq!(preview.locals[&child], before.locals[&child]);
    assert_eq!(s.doc.revision(), 0);
    s.drag_to(-55., -55., true)?;
    assert_eq!(s.pose(0)?, preview);
    assert_eq!(s.doc.revision(), 1);
    assert!(s.preview.is_none());
    s.history(false)?;
    assert_eq!(s.pose(0)?, before);
    s.history(true)?;
    assert_eq!(s.pose(0)?, preview);
    Ok(())
}

#[test]
fn shared_axis_scale_uses_world_axes_stages_and_handles_nonuniform_parents() -> Result<()> {
    let mut p = demo();
    let bone = p.rigs[0]
        .bones
        .iter_mut()
        .find(|b| b.role.as_deref() == Some("pelvis"))
        .unwrap();
    bone.rest.scale_x = -1.4;
    bone.rest.rotation = 25.;
    let mut s = State::new(p, 0, None)?;
    s.camera.zoom = 1.5;
    let id = s.bone;
    let before = s.pose(0)?;
    s.view.pivot = Some([11., -22.]);
    s.tool = Tool::Scale;
    s.auto_key = false;
    let h = s.handles(&before).unwrap();
    s.begin(h.ends[0], 1)?;
    s.drag_to(27.5, 0., false)?;
    let preview = s.pose(0)?;
    s.drag_to(27.5, 0., true)?;
    assert_eq!(s.doc.revision(), 0);
    assert!(!s.staged.is_empty());
    for v in [[0., 0.], [16., 22.], [-11., 33.]] {
        let [x, y] = before.world[&id].point(v);
        let [u, w] = preview.world[&id].point(v);
        assert!((11. + (x - 11.) * 1.5 - u).hypot(y - w) < 1e-7);
    }
    assert_eq!(s.pose(0)?, preview);
    s.insert()?;
    assert_eq!(s.doc.revision(), 1);
    assert_eq!(s.pose(0)?, preview);
    s.history(false)?;
    assert_eq!(s.pose(0)?, before);
    Ok(())
}

#[test]
fn shared_pivot_rejects_locked_driven_and_collapsed_transforms() -> Result<()> {
    let mut s = studio()?;
    let original = s.doc.project().clone();
    let Solver::Copy { bone: driven, .. } = s.rig().constraints[0].solver else {
        panic!()
    };
    s.view.pivot = Some([0., 0.]);
    s.tool = Tool::Rotate;
    let p = [455., 250.];
    s.view.extra.insert(driven);
    assert!(s.begin(p, 1).unwrap_err().contains("constraint"));
    s.view.extra.clear();
    s.view.locked.insert(s.bone);
    assert!(s.begin(p, 1).is_err());
    s.view.locked.clear();
    s.tool = Tool::Scale;
    s.begin(p, 1)?;
    s.drag_to(20., 0., false)?;
    assert!(s.preview.is_some());
    assert!(s.drag_to(-55., 0., true).is_err());
    assert!(s.preview.is_none() && s.drag.is_none());
    assert_eq!(s.doc.project(), &original);
    assert!(!s.doc.dirty());
    Ok(())
}

#[test]
fn shared_setup_pivot_respects_child_compensation_and_remembers_each_rig() -> Result<()> {
    let mut s = studio()?;
    s.select_clip(None);
    let before = s.pose(0)?;
    let owner = s.rig;
    let child = s
        .rig()
        .bones
        .iter()
        .find(|b| b.role.as_deref() == Some("head"))
        .unwrap()
        .id;
    let unselected = s
        .rig()
        .bones
        .iter()
        .find(|b| b.role.as_deref() == Some("scarf"))
        .unwrap()
        .id;
    s.toggle_bone(child, false);
    s.tool = Tool::Scale;
    s.view.pivot = Some([0., 0.]);
    s.compensation.children = true;
    let h = s.handles(&before).unwrap();
    s.begin(h.ends[1], 1)?;
    s.drag_to(0., -55., true)?;
    let after = s.pose(0)?;
    assert!((after.world[&child].y - 2. * before.world[&child].y).abs() < 1e-8);
    assert!((after.world[&unselected].y - before.world[&unselected].y).abs() < 1e-8);
    s.history(false)?;
    assert_eq!(s.pose(0)?, before);
    let other = blank("Other").rigs.remove(0);
    let id = other.id;
    s.apply(&[Command::AddRig { definition: other }])?;
    s.switch_rig(id)?;
    assert_eq!(s.view.pivot, None);
    s.switch_rig(owner)?;
    assert_eq!(s.view.pivot, Some([0., 0.]));
    Ok(())
}

#[test]
fn solver_that_blocks_a_shared_drag_restores_the_pending_pose() -> Result<()> {
    let mut p = demo();
    let rig = &mut p.rigs[0];
    let torso = rig
        .bones
        .iter()
        .find(|b| b.role.as_deref() == Some("torso"))
        .unwrap()
        .id;
    rig.constraints[0].mix = 1.;
    rig.constraints[0].solver = Solver::Copy {
        bone: torso,
        target: rig.bones[0].id,
        channel: Channel::X,
        offset: 0.,
    };
    let mut s = State::new(p, 0, None)?;
    s.auto_key = false;
    s.change(&[(Channel::Rotation, 101.)], false, false)?;
    let before = s.pose(0)?;
    let staged = s.staged.clone();
    s.view.pivot = Some([20., 10.]);
    s.tool = Tool::Rotate;
    let [x, y] = s.camera.screen([20., 10.]);
    s.begin([x + 55., y], 1)?;
    assert!(
        crate::end_drag(&mut s, -55., -55.)
            .unwrap_err()
            .contains("constraint")
    );
    assert_eq!(s.doc.revision(), 0);
    assert_eq!(s.staged, staged);
    assert_eq!(s.pose(0)?, before);
    assert!(s.view.pivot_start.is_none());
    Ok(())
}

#[test]
fn shared_scale_reconstructs_inheritance_exceptions_and_signed_scales() -> Result<()> {
    let mut p = demo();
    let child = p.rigs[0]
        .bones
        .iter_mut()
        .find(|b| b.role.as_deref() == Some("head"))
        .unwrap();
    child.inherit = Inherit::NoScale;
    let child = child.id;
    let mut s = State::new(p, 0, None)?;
    let parent = s.bone;
    s.toggle_bone(child, false);
    s.tool = Tool::Scale;
    s.view.pivot = Some([5., -6.]);
    let before = s.pose(0)?;
    let h = s.handles(&before).unwrap();
    s.begin(h.ends[0], 1)?;
    s.drag_to(-137.5, 0., true)?;
    let after = s.pose(0)?;
    for id in [parent, child] {
        for p in [[0., 0.], [1., 0.], [0., 1.]] {
            let [x, y] = before.world[&id].point(p);
            let [u, v] = after.world[&id].point(p);
            assert!((5. - 1.5 * (x - 5.) - u).hypot(y - v) < 1e-7);
        }
    }
    s.history(false)?;
    assert_eq!(s.pose(0)?, before);
    Ok(())
}

#[test]
fn shared_ring_honors_snap_precision_and_selection_modifiers() -> Result<()> {
    let mut s = studio()?;
    let original = s.bone;
    let child = s
        .rig()
        .bones
        .iter()
        .find(|b| b.role.as_deref() == Some("head"))
        .unwrap()
        .id;
    let before = s.pose(0)?;
    let head = before.world[&child];
    s.view.pivot = Some([head.x - 55. / s.camera.zoom, head.y]);
    s.tool = Tool::Rotate;
    let p = s.camera.screen([head.x, head.y]);
    s.view.modify = true;
    s.begin(p, 1)?;
    assert!(s.is_selected(child) && s.is_selected(original));
    assert!(s.drag.is_none());
    s.view.modify = false;
    s.view.fine = true;
    s.view.angle_snap = 5.;
    s.begin(p, 1)?;
    s.drag_to(-55., -55., true)?;
    let after = s.pose(0)?;
    let angle = after.locals[&original].rotation - before.locals[&original].rotation;
    assert!((angle - 10.).abs() < 1e-7);
    Ok(())
}

#[test]
fn setup_tip_projects_on_signed_axis_and_commits_only_the_length() -> Result<()> {
    let mut p = demo();
    let torso = p.rigs[0]
        .bones
        .iter_mut()
        .find(|b| b.role.as_deref() == Some("torso"))
        .unwrap();
    torso.rest.rotation = 37.;
    torso.rest.scale_x = -1.75;
    torso.rest.shear_x = 11.;
    let old = torso.length;
    let mut s = State::new(p.clone(), 0, None)?;
    s.camera = studio()?.camera;
    s.select_clip(None);
    let m = s.pose(0)?.world[&s.bone];
    let tip = s.camera.screen(m.point([old, 0.]));
    let dx = (m.a * 13. - m.b * 9.) * s.camera.zoom;
    let dy = -(m.b * 13. + m.a * 9.) * s.camera.zoom;
    s.begin(tip, 1)?;
    assert!(s.drag.unwrap().direct.is_some());
    s.drag_to(dx, dy, false)?;
    assert!((s.source().rig(s.rig)?.bone(s.bone)?.length - old - 13.).abs() < 1e-8);
    assert_eq!(p, *s.doc.project());
    s.drag_to(0., 0., false)?;
    assert!(s.preview.is_none());
    s.drag_to(dx, dy, true)?;
    assert_eq!(s.doc.revision(), 1);
    assert!((s.bone().length - old - 13.).abs() < 1e-8);
    assert_eq!(s.rig().clips, p.rigs[0].clips);
    assert_eq!(s.rig().setup_world()?, p.rigs[0].setup_world()?);
    s.history(false)?;
    assert_eq!(p, *s.doc.project());
    s.view.direct.length_step = 5.;
    s.view.fine = true;
    s.begin(tip, 1)?;
    s.drag_to(dx, dy, true)?;
    assert_eq!(s.bone().length, ((old + 1.3) / 5.).round() * 5.);
    s.history(false)?;
    s.begin(tip, 1)?;
    s.drag_to(dx, dy, false)?;
    s.cancel();
    assert!(s.drag.is_none() && s.preview.is_none());
    assert_eq!(p, *s.doc.project());
    s.view.locked.insert(s.bone);
    assert!(s.direct_markers(&s.pose(0)?).is_empty());
    assert!(s.set_length(72., false).is_err());
    s.view.locked.clear();
    s.select_clip(Some(s.rig().clips[0].id));
    assert!(s.direct_markers(&s.pose(0)?).is_empty());
    assert!(s.set_length(72., false).is_err());
    Ok(())
}

#[test]
fn short_tip_handle_is_reachable_without_swallowing_origin() -> Result<()> {
    let mut s = State::new(blank("Tiny"), 0, None)?;
    s.camera = studio()?.camera;
    s.view.direct.large = true;
    let origin = s.camera.screen([0., 0.]);
    let grip = s.direct_markers(&s.pose(0)?).pop().unwrap();
    assert!(!grip.hit(origin, s.view.direct.size()));
    s.begin(grip.at, 1)?;
    s.drag_to(37.5, 99., true)?;
    assert_eq!(s.bone().length, 25.);
    s.history(false)?;
    assert_eq!(s.bone().length, 0.);
    s.view.modify = true;
    s.begin(grip.at, 1)?;
    assert!(s.drag.is_none());
    s.cancel();
    s.view.modify = false;
    s.view.direct.hide_tips = true;
    assert!(s.direct_markers(&s.pose(0)?).is_empty());
    Ok(())
}

fn arm() -> Result<(State, BoneId, BoneId)> {
    let mut project = blank("IK");
    let r = &mut project.rigs[0];
    let root = r.bones[0].id;
    r.bones[0].rest = Transform {
        rotation: 23.,
        scale_x: -1.1,
        scale_y: 1.4,
        ..Default::default()
    };
    let mut add = |name: &str, parent: BoneId, x, y, length| {
        let id = BoneId::new();
        r.bones.push(Bone {
            id,
            name: name.into(),
            parent: Some(parent),
            rest: Transform {
                x,
                y,
                ..Default::default()
            },
            length,
            inherit: Inherit::Full,
            role: None,
        });
        id
    };
    let upper = add("Arm", root, 0., 0., 50.);
    let tip = add("Forearm", upper, 50., 0., 50.);
    let target = add("Goal", root, 50., 40., 0.);
    r.constraints.push(Constraint {
        id: ConstraintId::new(),
        name: "Reach".into(),
        mix: 1.,
        solver: Solver::Ik {
            bone: upper,
            child: Some(tip),
            target,
            bend_positive: true,
        },
    });
    r.clips.push(Clip::new("Reach", 30 * FRAME));
    let mut s = State::new(project, 0, None)?;
    s.camera = studio()?.camera;
    s.select(upper);
    Ok((s, target, tip))
}
#[test]
fn ik_handle_stages_target_keys_and_shows_measured_gap() -> Result<()> {
    let (mut s, target, tip) = arm()?;
    let before = s.pose(0)?;
    let at = s.direct_markers(&before).remove(0);
    assert_eq!(at.caption, "IK gap 0.00");
    assert_eq!(at.bone, target);
    s.auto_key = false;
    s.begin(at.at, 1)?;
    assert_eq!(s.bone, target);
    s.drag_to(12., 6., false)?;
    let q = s.pose(0)?;
    let goal = q.world[&target];
    assert!((goal.x - before.world[&target].x - 8.).abs() < 1e-7);
    assert!((goal.y - before.world[&target].y + 4.).abs() < 1e-7);
    assert_ne!(before.world[&tip], q.world[&tip]);
    s.drag_to(12., 6., true)?;
    assert_eq!(s.doc.revision(), 0);
    assert_eq!(s.staged.len(), 2);
    assert!(s.staged.keys().all(|k| k.0 == target));
    s.insert()?;
    assert_eq!(s.doc.revision(), 1);
    assert_eq!(q, s.pose(0)?);
    s.history(false)?;
    assert_eq!(s.pose(0)?, before);
    s.auto_key = true;
    s.view.snap = 10.;
    s.begin(at.at, 1)?;
    s.drag_to(-294., 0., true)?;
    let after = s.pose(0)?;
    assert!((after.world[&target].x - before.world[&target].x + 200.).abs() < 1e-6);
    assert_ne!(s.direct_markers(&after)[0].caption, at.caption);
    s.view.locked.insert(target);
    assert!(s.direct_markers(&after).is_empty());
    s.view.locked.clear();
    s.layer = s.clip;
    assert!(s.direct_markers(&after).is_empty());
    Ok(())
}

#[test]
fn rotation_target_turns_source_and_updates_constraint() -> Result<()> {
    let mut s = studio()?;
    let Solver::Copy { bone, target, .. } = s.rig().constraints[0].solver else {
        panic!()
    };
    s.select(bone);
    let before = s.pose(0)?;
    let mark = s.direct_markers(&before).remove(0);
    assert!(matches!(mark.kind, workspace::direct::Kind::Turn));
    let [dx, dy] = [mark.at[0] - mark.from[0], mark.at[1] - mark.from[1]];
    s.view.angle_snap = 15.;
    s.begin(mark.at, 1)?;
    s.drag_to(dy - dx, -dx - dy, true)?;
    assert_eq!(s.bone, target);
    let after = s.pose(0)?;
    assert!((after.locals[&target].rotation - before.locals[&target].rotation - 90.).abs() < 1e-7);
    assert_ne!(after.locals[&bone].rotation, before.locals[&bone].rotation);
    s.history(false)?;
    assert_eq!(s.pose(0)?, before);
    Ok(())
}

#[test]
fn dpi_scales_artwork_without_changing_logical_picking_or_zoom() -> Result<()> {
    let mut s = studio()?;
    let original = s.camera;
    let p = [-53.25, 21.98];
    let pt = original.screen(p);
    let (screen, scale) = canvas::raster_camera(original, 2);
    assert_eq!(scale, 2);
    assert_eq!(screen.screen(p), pt.map(|x| x * 2.));
    let mut large = original;
    large.width = 3840;
    large.height = 2160;
    assert_eq!(canvas::raster_camera(large, 2).1, 1);
    s.view.direct.monitor_scale = 2;
    let image = ImageSurface::create(Format::ARgb32, 1600, 1000).unwrap();
    image.set_device_scale(2., 2.);
    let c = Context::new(&image).unwrap();
    canvas::viewport(&c, &mut s, 800, 500)?;
    c.status().unwrap();
    assert_eq!(s.camera.screen(p), pt);
    assert_eq!(s.camera.zoom, original.zoom);
    assert_eq!(s.doc.revision(), 0);
    Ok(())
}
