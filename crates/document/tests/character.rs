use luma_core::*;
use luma_document::*;
use luma_io::Camera;

#[test]
fn save_completion_after_undo_compares_with_the_written_snapshot() -> Result<()> {
    let p = blank("Save");
    let mut d = Document::new(p.clone(), 0)?;
    let mut bone = p.rigs[0].bones[0].clone();
    bone.name = "Edited".into();
    let snapshot = d.apply(
        0,
        &[Command::UpdateBone {
            rig: p.rigs[0].id,
            bone,
        }],
        false,
    )?;
    d.undo(1)?;
    assert!(!d.dirty());
    d.mark_saved_snapshot(snapshot)?;
    assert!(d.dirty());
    d.redo(2)?;
    assert!(!d.dirty());
    assert!(d.mark_saved_snapshot(blank("Unrelated")).is_err());
    assert!(!d.dirty());
    Ok(())
}

#[test]
fn names_are_safe_for_native_text_fields() -> Result<()> {
    let p = blank("Test");
    let mut d = Document::new(p.clone(), 0)?;
    let mut bone = p.rigs[0].bones[0].clone();
    bone.name = "Hand\0Left".into();
    assert!(
        d.apply(
            0,
            &[Command::UpdateBone {
                rig: p.rigs[0].id,
                bone
            }],
            false
        )
        .is_err()
    );
    assert_eq!(d.project(), &p);
    assert_eq!(d.revision(), 0);
    Ok(())
}

#[test]
fn editable_fixture() -> Result<()> {
    let p = demo();
    p.validate()?;
    let r = &p.rigs[0];
    for c in &r.clips {
        for tick in [0, 1, c.duration / 2, c.duration] {
            let pose = r.sample(Some(c.id), tick, None)?;
            assert_eq!(pose.draws.len(), r.slots.len());
            assert!(pose.draws.iter().any(|d| d.vertices.len() > 4));
        }
    }
    let c = &r.clips[1];
    let a = r.sample(Some(c.id), 0, None)?;
    let b = r.sample(Some(c.id), c.duration, None)?;
    assert_eq!(a, b);
    let camera = Camera::fit(&a, 360, 360);
    let base = luma_io::render(&p, &a, camera)?;
    let skin = luma_io::render(&p, &r.sample(Some(c.id), 0, Some(r.skins[0].id))?, camera)?;
    assert_ne!(base, skin);
    assert!(base.pixels().filter(|p| p.0[3] != 0).count() > 8000);
    if let Ok(path) = std::env::var("LUMA_PREVIEW") {
        base.save(path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[test]
fn transaction_rejection_history_and_conflicts() -> Result<()> {
    let p = demo();
    let mut d = Document::new(p.clone(), 8)?;
    let r = &p.rigs[0];
    let rig = r.id;
    let bone = r.bones[1].id;
    let clip = r.clips[0].id;
    let cmd = Command::SetKey {
        rig,
        clip,
        bone,
        channel: Channel::X,
        tick: 10,
        value: 13.,
        curve: Curve::Linear,
    };
    let cycle = Command::Reparent {
        rig,
        bone,
        parent: r.bones[2].id,
        preserve_world: false,
    };
    assert!(d.apply(8, &[cmd.clone(), cycle], false).is_err());
    assert_eq!(d.project(), &p);
    let proposed = d.apply(8, std::slice::from_ref(&cmd), true)?;
    assert_eq!(d.revision(), 8);
    assert_ne!(proposed, p);
    let after = d.apply(8, std::slice::from_ref(&cmd), false)?;
    assert!(d.dirty());
    assert!(d.apply(8, &[cmd], false).is_err());
    assert_eq!(after.rigs[0].bones, r.bones);
    assert_eq!(
        after.rigs[0].clips[0].sample(bone, Channel::X, 10),
        Some(13.)
    );
    d.undo(9)?;
    assert!(!d.dirty());
    d.redo(10)?;
    assert_eq!(&after, d.project());
    Ok(())
}
