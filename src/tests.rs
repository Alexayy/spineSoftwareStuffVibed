use super::*;
use gtk::cairo::{Context, Format, ImageSurface};
use std::time::Instant;

mod authoring;

fn studio() -> Result<State> {
    let mut s = State::new(demo(), 0, None)?;
    s.camera = luma_io::Camera {
        width: 800,
        height: 500,
        center: [0., 0.],
        zoom: 1.5,
    };
    s.fit = false;
    Ok(s)
}
#[test]
fn drag_is_one_transaction_and_manual_keys_are_transient() -> Result<()> {
    let mut s = studio()?;
    let original = s.doc.project().clone();
    s.seek(FRAME * 4);
    let p = s.camera.screen([0., 28.]);
    s.begin(p, 1)?;
    let id = s.bone;
    assert_eq!(s.bone().role.as_deref(), Some("torso"));
    for i in 1..7 {
        s.drag_to(5. * i as f64, 0., false)?;
        assert_eq!(s.doc.revision(), 0);
        assert!(s.preview.is_some());
    }
    s.drag_to(30., 0., true)?;
    assert_eq!(s.doc.revision(), 1);
    assert_eq!(s.clip().unwrap().sample(id, Channel::X, s.tick), Some(20.));
    assert_eq!(s.clip().unwrap().sample(id, Channel::Y, s.tick), None);
    assert_eq!(s.rig().bones, original.rigs[0].bones);
    s.history(false)?;
    assert_eq!(&original, s.doc.project());
    s.auto_key = false;
    s.change(&[(Channel::Rotation, 126.)], false, false)?;
    assert!(!s.doc.dirty());
    assert_eq!(s.transform().rotation, 126.);
    assert!((s.pose(s.tick)?.locals[&id].rotation - 126.).abs() < 1e-9);
    s.seek(0);
    assert!(s.staged.is_empty() && s.preview.is_none());
    s.change(&[(Channel::Rotation, 126.)], false, false)?;
    s.insert()?;
    assert_eq!(
        s.clip().unwrap().sample(id, Channel::Rotation, 0),
        Some(36.)
    );
    Ok(())
}

#[test]
fn camera_and_scrub_are_not_document_edits() -> Result<()> {
    let mut s = studio()?;
    s.cursor = [178., 133.];
    let p = s.camera.world(s.cursor);
    s.zoom(3.);
    let q = s.camera.world(s.cursor);
    assert!((q[0] - p[0]).abs() + (q[1] - p[1]).abs() < 1e-10);
    s.begin([0., 0.], 2)?;
    s.drag_to(11., 27., true)?;
    canvas::scrub(&mut s, 774, 200, 456., 10., true, false)?;
    assert_eq!(s.tick, 30 * FRAME);
    canvas::scrub(&mut s, 774, 200, 456., 10., false, true)?;
    assert_eq!(s.doc.revision(), 0);
    s.graph = true;
    let image = ImageSurface::create(Format::ARgb32, 800, 500).unwrap();
    let c = Context::new(&image).unwrap();
    canvas::viewport(&c, &mut s, 800, 500)?;
    canvas::timeline(&c, &s, 800, 200);
    c.status().unwrap();
    Ok(())
}
#[test]
fn dope_sheet_moves_a_key_and_rejects_collision() -> Result<()> {
    let mut s = studio()?;
    canvas::scrub(&mut s, 774, 200, 456., 38., true, false)?;
    let id = s.selected_key.unwrap();
    canvas::scrub(&mut s, 774, 200, 516., 38., false, true)?;
    assert_eq!(s.doc.revision(), 1);
    assert_eq!(s.tick, 36 * FRAME);
    assert_eq!(s.key_at(s.channel).unwrap().id, id);
    canvas::scrub(&mut s, 774, 200, 516., 38., true, false)?;
    assert!(canvas::scrub(&mut s, 774, 200, 156., 38., false, true).is_err());
    assert_eq!(s.doc.revision(), 1);
    assert_eq!(s.tick, 36 * FRAME);
    Ok(())
}
#[test]
fn weighted_vertex_drag_is_inverted_before_keying() -> Result<()> {
    let mut s = studio()?;
    s.tool = Tool::Mesh;
    s.seek(14 * FRAME);
    let initial = s.pose(s.tick)?;
    let mesh = &initial.draws[0];
    let p = s.camera.screen(mesh.vertices[4]);
    let original = s.rig().attachments.clone();
    s.begin(p, 1)?;
    s.drag_to(5., 9., true)?;
    assert_eq!(original, s.rig().attachments);
    let next = s.pose(s.tick)?;
    let q = s.camera.screen(next.draws[0].vertices[4]);
    assert!((q[0] - p[0] - 5.).abs() + (q[1] - p[1] - 9.).abs() < 1e-7);
    assert_eq!(s.doc.revision(), 1);
    s.history(false)?;
    assert_eq!(initial, s.pose(s.tick)?);
    Ok(())
}
#[test]
fn paint_normalizes_and_cancel_preserves_weights() -> Result<()> {
    let mut s = studio()?;
    s.select_clip(None);
    s.tool = Tool::Paint;
    let v = s.pose(0)?.draws[0].vertices[12];
    let p = s.camera.screen(v);
    s.begin(p, 1)?;
    s.drag_to(12., 5., false)?;
    s.cancel();
    assert!(!s.doc.dirty());
    s.begin(p, 1)?;
    s.drag_to(3., 5., false)?;
    s.drag_to(8., 12., true)?;
    assert_eq!(s.doc.revision(), 1);
    let Shape::Mesh { vertices, .. } = &s.rig().attachments[0].shape else {
        panic!()
    };
    assert!((vertices[12].weights[&s.bone] - s.strength).abs() < 1e-9);
    assert!(
        vertices
            .iter()
            .all(|v| (v.weights.values().sum::<f64>() - 1.).abs() < 1e-9)
    );
    Ok(())
}
#[test]
fn edits_are_isolated_between_documents_and_skeletons() -> Result<()> {
    let mut s = studio()?;
    let untouched = State::new(s.doc.project().clone(), 0, None)?;
    let other = blank("Second").rigs.remove(0);
    let id = other.id;
    s.apply(&[Command::AddRig { definition: other }])?;
    s.rig = id;
    s.normalize();
    s.change(&[(Channel::X, 33.)], false, true)?;
    assert_eq!(s.bone().rest.x, 33.);
    assert_eq!(&s.doc.project().rigs[0], untouched.rig());
    assert!(!untouched.doc.dirty());
    Ok(())
}

/// Exercise actual GTK signal handlers and frame scheduling on a native display.
/// Run separately so GTK owns the only test thread.
#[test]
#[ignore = "requires a GTK display, run with --ignored --test-threads=1"]
fn native_workspace_actions() {
    gtk::init().unwrap();
    style();
    let app = Application::builder()
        .application_id("studio.luma.Test")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.register(gio::Cancellable::NONE).unwrap();
    window(&app, demo(), 0, None, None).unwrap();
    let win = app
        .active_window()
        .unwrap()
        .downcast::<ApplicationWindow>()
        .unwrap();
    fn pump() {
        let context = glib::MainContext::default();
        let deadline = Instant::now() + Duration::from_millis(110);
        while Instant::now() < deadline {
            context.iteration(false);
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    fn find(w: &gtk::Widget, label: &str) -> Option<gtk::Button> {
        if let Some(b) = w.downcast_ref::<gtk::Button>()
            && b.label().as_deref() == Some(label)
        {
            return Some(b.clone());
        }
        let mut child = w.first_child();
        while let Some(c) = child {
            if let Some(b) = find(&c, label) {
                return Some(b);
            }
            child = c.next_sibling()
        }
        None
    }
    let click = |label: &str| {
        let b = find(win.as_ref(), label).unwrap_or_else(|| panic!("Missing {label}"));
        assert!(b.is_sensitive(), "Disabled {label}");
        b.emit_clicked();
        pump();
    };
    pump();
    // Use the actual window and timeline controllers. A test display may
    // have no keyboard seat, so emit the key-pressed signal explicitly.
    let press = |widget: &gtk::Widget, name: &str, key: gdk::Key, mods: gdk::ModifierType| {
        let controllers = widget.observe_controllers();
        let keys = (0..controllers.n_items())
            .find_map(|i| {
                let c = controllers
                    .item(i)?
                    .downcast::<gtk::EventControllerKey>()
                    .ok()?;
                (c.name().as_deref() == Some(name)).then_some(c)
            })
            .unwrap_or_else(|| panic!("Missing {name} controller"));
        assert!(keys.emit_by_name::<bool>("key-pressed", &[&key, &0_u32, &mods]));
        pump();
    };
    // New receives initial focus on GTK. A bubble-phase handler loses
    // Space to the button, even if emitting the signal directly works.
    let controllers = win.observe_controllers();
    let shortcuts = (0..controllers.n_items())
        .filter_map(|i| {
            controllers
                .item(i)?
                .downcast::<gtk::EventControllerKey>()
                .ok()
        })
        .find(|c| c.name().as_deref() == Some("luma-shortcuts"))
        .unwrap();
    assert_eq!(
        shortcuts.propagation_phase(),
        gtk::PropagationPhase::Capture
    );
    let new = find(win.as_ref(), "New").unwrap();
    let empty = gdk::ModifierType::empty();
    let space = gdk::Key::space;
    let down = |key: gdk::Key, code: u32, mods: gdk::ModifierType| {
        shortcuts.emit_by_name::<bool>("key-pressed", &[&key, &code, &mods])
    };
    let up = |key: gdk::Key, code: u32| {
        shortcuts.emit_by_name::<()>("key-released", &[&key, &code, &empty]);
    };
    let windows = app.windows().len();
    // Playback rebuilds the toolbar on the next timer tick. A HiDPI draw
    // can consume an entire pump interval before that tick runs.
    let wait_for_transport = |label: &str| {
        let deadline = Instant::now() + Duration::from_secs(3);
        while find(win.as_ref(), label).is_none() {
            assert!(
                Instant::now() < deadline,
                "Missing transport button {label}"
            );
            pump();
        }
    };
    assert!(new.grab_focus());
    assert!(down(space, 65, empty));
    assert!(down(space, 65, empty));
    wait_for_transport("Pause");
    up(space, 65);
    assert!(down(space, 65, empty));
    up(space, 65);
    wait_for_transport("▶ Play");
    assert_eq!(app.windows().len(), windows);
    assert!(!down(gdk::Key::Return, 36, empty));
    let field = gtk::Entry::new();
    let root = win.child().unwrap().downcast::<Panel>().unwrap();
    root.append(&field);
    assert!(field.grab_focus());
    for (key, code, mods) in [
        (space, 65, empty),
        (gdk::Key::Right, 114, empty),
        (gdk::Key::c, 54, gdk::ModifierType::CONTROL_MASK),
        (gdk::Key::Delete, 119, empty),
    ] {
        assert!(!down(key, code, mods));
        up(key, code);
    }
    root.remove(&field);
    assert!(find(win.as_ref(), "▶ Play").unwrap().grab_focus());
    press(
        win.as_ref(),
        "luma-regions",
        gdk::Key::F6,
        gdk::ModifierType::empty(),
    );
    let timeline = gtk::prelude::RootExt::focus(&win).unwrap();
    assert!(timeline.is::<gtk::DrawingArea>() && timeline.is_focusable());
    press(
        &timeline,
        "luma-timeline",
        gdk::Key::Right,
        gdk::ModifierType::CONTROL_MASK,
    );
    assert_eq!(gtk::prelude::RootExt::focus(&win).as_ref(), Some(&timeline));
    let footer = win.child().unwrap().last_child().unwrap();
    let mut child = footer.first_child();
    let mut selected = false;
    while let Some(item) = child {
        if let Some(label) = item.downcast_ref::<gtk::Label>() {
            selected |= label.accessible_role() == gtk::AccessibleRole::Status
                && label.text().contains("1 selected");
        }
        child = item.next_sibling();
    }
    assert!(
        selected,
        "The status must include the current key selection"
    );
    press(
        &timeline,
        "luma-timeline",
        gdk::Key::Home,
        gdk::ModifierType::empty(),
    );
    press(
        win.as_ref(),
        "luma-regions",
        gdk::Key::F6,
        gdk::ModifierType::SHIFT_MASK,
    );
    assert_ne!(gtk::prelude::RootExt::focus(&win).as_ref(), Some(&timeline));
    shortcuts::check();
    dock::test_docking(&win, pump);
    click("Scale");
    click("Shear");
    click("Move");
    click("Channel");
    click("Smooth");
    click("↶ Undo");
    click("▶ Play");
    click("Pause");
    click("Graph");
    click("Dope sheet");
    click("Setup");
    click("+ Child");
    assert!(win.title().unwrap().contains('●'));
    click("↶ Undo");
    assert!(!win.title().unwrap().contains('●'));
    click("↷ Redo");
    click("+ Clip");
    click("◆ Key");
    click("Delete key");
    click("Setup");
    click("Weights");
    click("Mesh");
    crate::mesh_tools::native_actions(find, pump);

    // Use the real background dispatch and GLib completion path with an isolated model.
    let state = Rc::new(RefCell::new(studio().unwrap()));
    let dir = std::env::temp_dir().join(format!("luma-window-{}", ProjectId::new()));
    std::fs::create_dir(&dir).unwrap();
    workspace::picker::test_popup(&win, &state, find, pump);
    crate::publishing::native_actions(&win, &state, &dir, pump);
    let project = dir.join("actor.rigproj");
    let pose = dir.join("pose.rigpose");
    let finish = || {
        let deadline = Instant::now() + Duration::from_secs(10);
        while state.borrow().job.is_some() {
            assert!(Instant::now() < deadline, "File worker timed out");
            pump();
        }
        let s = state.borrow();
        assert!(!s.status.starts_with("Error"), "{}", s.status);
    };
    {
        let mut s = state.borrow_mut();
        s.auto_key = false;
        s.change(&[(Channel::Rotation, 115.)], false, false)
            .unwrap();
    }
    files::dispatch(&win, &state, Request::SaveAs, project.clone());
    assert!(state.borrow().job.is_none() && !project.exists());
    files::dispatch(&win, &state, Request::SavePose, pose.clone());
    finish();
    assert!(pose.is_file());
    state.borrow_mut().seek(FRAME * 8);
    files::dispatch(&win, &state, Request::LoadPose, pose);
    finish();
    {
        let s = state.borrow();
        assert_eq!(s.doc.revision(), 1);
        assert!((s.transform().rotation - 115.).abs() < 1e-7);
    }
    files::dispatch(&win, &state, Request::SaveAs, project.clone());
    // Undo before the worker result is delivered on the main context.
    state.borrow_mut().history(false).unwrap();
    finish();
    assert!(state.borrow().doc.dirty());
    state.borrow_mut().history(true).unwrap();
    assert!(!state.borrow().doc.dirty());
    let (disk, revision) = luma_io::load(&project).unwrap();
    assert_eq!(revision, 1);
    assert_eq!(&disk, state.borrow().doc.project());
    files::dispatch(&win, &state, Request::Save, project.clone());
    finish();
    assert_eq!(luma_io::load(&project).unwrap().1, 3);
    assert_eq!(luma_io::load(&dir.join("actor.rigproj.bak")).unwrap().1, 1);
    // Artwork changes remain outside the document until explicitly accepted.
    state.borrow_mut().select_clip(None);
    let original = state.borrow().doc.project().assets[0].clone();
    let image = dir.join("replacement.png");
    let write = |side| {
        let s = state.borrow();
        let pose = s.pose(0).unwrap();
        let rendered = luma_io::render(
            s.doc.project(),
            &pose,
            luma_io::Camera::fit(&pose, side, side),
        )
        .unwrap();
        luma_io::save_png(&image, &rendered).unwrap();
    };
    write(64);
    files::dispatch(&win, &state, Request::LinkAsset(original.id), image.clone());
    finish();
    assert_eq!(state.borrow().doc.project().assets[0].width, 64);
    std::fs::remove_file(&image).unwrap();
    write(80);
    for _ in 0..12 {
        pump();
        crate::sources::poll(&mut state.borrow_mut());
        if state.borrow().changed_art.contains(&original.id) {
            break;
        }
    }
    assert!(state.borrow().changed_art.contains(&original.id));
    assert_eq!(state.borrow().doc.project().assets[0].width, 64);
    files::request(&win, &state, Request::RefreshAsset(original.id));
    finish();
    assert_eq!(state.borrow().doc.project().assets[0].width, 80);
    state.borrow_mut().history(false).unwrap();
    assert_eq!(state.borrow().doc.project().assets[0].width, 64);
    state.borrow_mut().history(false).unwrap();
    assert_eq!(state.borrow().doc.project().assets[0], original);
    std::fs::remove_dir_all(dir).unwrap();
    win.destroy();
    pump();
}

#[test]
fn rebind_preserves_slot_and_alternate_art() -> Result<()> {
    let mut s = studio()?;
    s.select_clip(None);
    let slot = s.rig().slots[1].id;
    let skin = s.rig().skins[0].id;
    for active in [None, Some(skin)] {
        s.skin = active;
        let before = s.pose(0)?;
        let root = s.rig().bones[0].id;
        appearance::rebind(&mut s, slot, root)?;
        let after = s.pose(0)?;
        for (a, b) in before.draws[1]
            .vertices
            .iter()
            .zip(&after.draws[1].vertices)
        {
            assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 1e-8)
        }
        s.history(false)?;
    }
    Ok(())
}

#[test]
fn graph_drag_retimes_and_changes_value_together() -> Result<()> {
    let mut s = studio()?;
    s.graph = true;
    canvas::scrub(&mut s, 774, 200, 456., 45., true, false)?;
    let key = s.selected_key.unwrap();
    canvas::scrub(&mut s, 774, 200, 476., 115., false, false)?;
    assert_eq!(s.doc.revision(), 0);
    canvas::scrub(&mut s, 774, 200, 476., 115., false, true)?;
    assert_eq!(s.doc.revision(), 1);
    assert_eq!(s.tick, 32 * FRAME);
    assert_eq!(s.key_at(Channel::Rotation).unwrap().id, key);
    assert!((s.transform().rotation - 90.5).abs() < 1e-7);
    s.history(false)?;
    assert_eq!(
        s.clip()
            .unwrap()
            .sample(s.bone, Channel::Rotation, 30 * FRAME),
        Some(2.)
    );
    Ok(())
}

#[test]
fn repeated_manual_edits_use_local_values_and_commit_as_one_pose() -> Result<()> {
    let mut s = studio()?;
    s.auto_key = false;
    let before = s.doc.project().clone();
    let bone = s.bone;
    s.change(
        &[(Channel::Rotation, 123.), (Channel::Y, 31.)],
        false,
        false,
    )?;
    s.change(
        &[(Channel::Rotation, s.transform().rotation + 7.)],
        false,
        false,
    )?;
    assert_eq!(s.transform().rotation, 130.);
    assert_eq!(s.transform().y, 31.);
    assert_eq!(s.transform(), s.pose(s.tick)?.locals[&bone]);
    assert!(s.delete_key().is_err());
    assert_eq!(s.staged.len(), 2);
    assert_eq!(s.doc.revision(), 0);
    s.insert()?;
    assert_eq!(s.doc.revision(), 1);
    assert_eq!(s.transform().rotation, 130.);
    assert_eq!(s.transform().y, 31.);
    s.history(false)?;
    assert_eq!(s.doc.project(), &before);
    Ok(())
}

#[test]
fn rejected_handle_drags_restore_pending_manual_pose() -> Result<()> {
    for shared in [false, true] {
        let mut s = studio()?;
        s.auto_key = false;
        s.change(&[(Channel::Rotation, 74.)], false, false)?;
        let staged = s.staged.clone();
        let pose = s.pose(s.tick)?;
        s.view.pivot = shared.then_some([0., 0.]);
        s.tool = Tool::Scale;
        let handles = s.handles(&pose).unwrap();
        let [x, y] = handles.ends[0];
        s.begin([x, y], 1)?;
        s.drag_to(12., 12., false)?;
        assert!(end_drag(&mut s, handles.pivot[0] - x, handles.pivot[1] - y).is_err());
        assert_eq!(s.staged, staged);
        assert_eq!(s.pose(s.tick)?, pose);
        assert!(!s.doc.dirty());
        s.insert()?;
        assert_eq!(s.doc.revision(), 1);
    }
    Ok(())
}
