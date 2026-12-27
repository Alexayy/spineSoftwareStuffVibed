use super::*;
use std::{cell::RefCell, rc::Rc};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("Luma-art-{}", ProjectId::new()));
        fs::create_dir_all(path.join("Frames ü")).unwrap();
        let image = include_bytes!("../../../crates/io/tests/fixtures/beacon-v1-frame.png");
        for name in ["Arm2.PNG", "Arm1.png", "Arm10.png", ".hidden.png"] {
            fs::write(path.join("Frames ü").join(name), image).unwrap();
        }
        fs::write(path.join("notes.txt"), b"notes").unwrap();
        Self(path)
    }
    fn load(&self) -> Result<Batch> {
        load(vec![self.0.clone()], &[], &AtomicBool::new(false))
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn numbered_folder_review_reorders_skips_and_roundtrips_one_sequence() -> Result<()> {
    let fixture = Fixture::new();
    let mut batch = fixture.load()?;
    assert_eq!(batch.parts.len(), 3);
    for (p, label) in batch
        .parts
        .iter()
        .zip(["Arm1.png", "Arm2.PNG", "Arm10.png"])
    {
        assert!(p.layer.asset.name.ends_with(&format!("Frames ü/{label}")));
        assert_eq!(p.stamp.digest.len(), 64);
        assert!(p.stamp.modified.is_some());
    }
    assert!(
        batch
            .warnings
            .iter()
            .any(|w| w.contains("identical pixels"))
    );
    assert!(batch.gaps()[0].contains("3 through 9"));
    batch.parts.swap(2, 0);
    batch.parts[1].selected = false;
    let ids = batch
        .selected()
        .map(|p| p.layer.asset.id)
        .collect::<Vec<_>>();
    let mut s = State::new(blank("Sequence"), 0, None)?;
    let old = s.doc.project().clone();
    let ctx = Context::get(&s)?;
    batch.apply(ctx, &mut s, Mode::Sequence, false)?;
    assert_eq!(s.doc.revision(), 1);
    assert_eq!(s.doc.project().assets.len(), 2);
    assert_eq!(s.doc.project().rigs.len(), 1);
    assert_eq!(s.rig().slots.len(), 1);
    assert_eq!(s.rig().attachments.len(), 1);
    let Shape::Sequence { assets, .. } = &s.rig().attachments[0].shape else {
        panic!()
    };
    assert_eq!(assets, &ids);
    assert_eq!(s.pose(0)?.draws[0].asset, ids[0]);
    let saved = fixture.0.join("portable.rigproj");
    luma_io::save(&saved, s.doc.project(), 1, false)?;
    assert_eq!(luma_io::load(&saved)?.0, *s.doc.project());
    s.history(false)?;
    assert_eq!(s.doc.project(), &old);
    assert!(batch.apply(ctx, &mut s, Mode::Sequence, false).is_err());
    Ok(())
}
#[test]
fn hidden_layer_and_offsets_survive_generated_bones_and_unique_names() -> Result<()> {
    let fixture = Fixture::new();
    let mut batch = fixture.load()?;
    for part in &mut batch.parts {
        part.path = None;
        part.layer.asset.name = "Art/Hand".into();
        part.layer.center = [13.5, -21.];
        part.layer.opacity = 0.75;
        part.layer.blend = Blend::Add;
    }
    batch.parts[0].layer.visible = false;
    let mut s = State::new(blank("Compare"), 0, None)?;
    let ctx = Context::get(&s)?;
    assert!(batch.apply(ctx, &mut s, Mode::Sequence, false).is_err());
    assert_eq!(s.doc.revision(), 0);
    batch.apply(ctx, &mut s, Mode::Bones, true)?;
    assert_eq!(s.rig().bones.len(), 4);
    assert!(s.rig().slots[0].attachment.is_none());
    assert_eq!(s.rig().slots[1].color[3], 0.75);
    assert_eq!(s.rig().slots[2].blend, Blend::Add);
    assert_eq!(s.rig().bones[2].name, "Hand (2)");
    assert!(s.sources.is_empty());
    let generated = s.pose(0)?.draws;
    s.history(false)?;
    batch.apply(Context::get(&s)?, &mut s, Mode::Slots, false)?;
    let direct = s.pose(0)?.draws;
    assert_eq!(direct.len(), 2);
    assert_eq!(direct[0].vertices, generated[0].vertices);
    assert_eq!(s.rig().attachments[0].transform.x, 13.5);
    Ok(())
}
#[test]
fn import_rejects_malformed_cancelled_empty_or_stale_batches() -> Result<()> {
    let d = Fixture::new();
    assert!(load(vec![d.0.clone()], &[], &AtomicBool::new(true)).is_err());
    let f = d.0.join("Frames ü/Arm1.png");
    let mut batch = load(vec![f.clone(), f], &[], &AtomicBool::new(false))?;
    assert_eq!(batch.parts.len(), 1);
    let mut s = State::new(blank("Unchanged"), 0, None)?;
    let ctx = Context::get(&s)?;
    batch.parts[0].selected = false;
    assert!(batch.apply(ctx, &mut s, Mode::Slots, false).is_err());
    batch.parts[0].selected = true;
    s.view.locked.insert(s.bone);
    assert!(batch.apply(ctx, &mut s, Mode::Slots, false).is_err());
    assert_eq!(s.doc.revision(), 0);
    fs::write(d.0.join("malformed.png"), b"not a PNG").unwrap();
    assert!(d.load().is_err());
    assert!(!s.doc.dirty());
    Ok(())
}

#[test]
#[ignore = "requires GTK display"]
fn native_art_review() {
    gtk::init().unwrap();
    crate::style();
    let app = gtk::Application::builder()
        .application_id("studio.luma.ArtTest")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    app.register(gio::Cancellable::NONE).unwrap();
    let parent = ApplicationWindow::builder().application(&app).build();
    parent.present();
    let shared = Rc::new(RefCell::new(State::new(blank("Import"), 0, None).unwrap()));
    let ctx = Context::get(&shared.borrow()).unwrap();
    let d = Fixture::new();
    let review = review::open(&parent, &shared, ctx, d.load().unwrap());
    let pump = || {
        let context = glib::MainContext::default();
        for _ in 0..80 {
            context.iteration(false);
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    pump();
    let panel = review.child().unwrap();
    let controls = panel.first_child().unwrap().next_sibling().unwrap();
    controls
        .first_child()
        .unwrap()
        .downcast::<gtk::DropDown>()
        .unwrap()
        .set_selected(2);
    let actions = panel.last_child().unwrap();
    let all = actions.first_child().unwrap();
    let none = all
        .next_sibling()
        .unwrap()
        .downcast::<gtk::Button>()
        .unwrap();
    let accept = actions
        .last_child()
        .unwrap()
        .downcast::<gtk::Button>()
        .unwrap();
    none.emit_clicked();
    accept.emit_clicked();
    assert_eq!(shared.borrow().doc.revision(), 0);
    all.downcast::<gtk::Button>().unwrap().emit_clicked();
    accept.emit_clicked();
    pump();
    assert_eq!(shared.borrow().sources.len(), 3);
    assert_eq!(shared.borrow().doc.revision(), 1);
    assert!(!review.is_visible());
    fn find(w: &gtk::Widget, label: &str) -> Option<gtk::Button> {
        if let Some(b) = w.downcast_ref::<gtk::Button>()
            && b.label().as_deref() == Some(label)
        {
            return Some(b.clone());
        }
        let mut next = w.first_child();
        while let Some(child) = next {
            if let Some(b) = find(&child, label) {
                return Some(b);
            }
            next = child.next_sibling();
        }
        None
    }
    let library = crate::sources::library::open(&parent, &shared, None);
    pump();
    find(library.as_ref(), "Attach").unwrap().emit_clicked();
    pump();
    assert_eq!(shared.borrow().rig().slots.len(), 2);
    assert_eq!(shared.borrow().doc.project().assets.len(), 3);
    let source = shared
        .borrow()
        .sources
        .values()
        .next()
        .unwrap()
        .path
        .clone();
    fs::remove_file(&source).unwrap();
    for _ in 0..8 {
        pump();
        crate::sources::poll(&mut shared.borrow_mut());
        if !shared.borrow().changed_art.is_empty() {
            break;
        }
    }
    assert!(
        shared.borrow().status.contains("Missing source"),
        "{}",
        shared.borrow().status
    );
    assert_eq!(shared.borrow().doc.revision(), 2);
    assert!(shared.borrow().pose(0).is_ok());
    let library = crate::sources::library::open(&parent, &shared, None);
    pump();
    find(library.as_ref(), "Go to attachment")
        .unwrap()
        .emit_clicked();
    assert!(!library.is_visible());
    shared.borrow_mut().history(false).unwrap();
    shared.borrow_mut().history(false).unwrap();
    assert!(shared.borrow().sources.is_empty());
    assert!(shared.borrow().changed_art.is_empty());
    let revision = shared.borrow().doc.revision();
    fs::write(
        source,
        include_bytes!("../../../crates/io/tests/fixtures/beacon-v1-frame.png"),
    )
    .unwrap();
    start(&parent, &shared, vec![d.0.clone()]);
    for _ in 0..8 {
        pump();
        if shared.borrow().job.is_none() {
            break;
        }
    }
    let retry = gtk::Window::list_toplevels()
        .into_iter()
        .filter_map(|w| w.downcast::<gtk::Window>().ok())
        .find(|w| w.title().as_deref() == Some("Review artwork") && w.is_visible())
        .unwrap();
    find(retry.as_ref(), "Cancel").unwrap().emit_clicked();
    pump();
    assert_eq!(shared.borrow().doc.revision(), revision);
    assert!(shared.borrow().status.contains("cancelled"));
    parent.close();
    pump();
}
