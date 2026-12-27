use luma_core::*;
use luma_document::{Command, Document, Motion, demo, library, motion::*};

fn make(r: &Rig, motion: Motion, options: RecipeOptions) -> Result<RecipeDraft> {
    draft(
        r,
        ClipId::new(),
        format!("Test {motion:?}"),
        motion,
        TICKS_PER_SECOND,
        1.,
        options,
    )
}

#[test]
fn planted_walk_and_run_match_contacts_with_and_without_root_motion() -> Result<()> {
    let p = demo();
    let r = &p.rigs[0];
    for m in [Motion::Walk, Motion::Run] {
        for mirror in [false, true] {
            for root_motion in [false, true] {
                let d = make(
                    r,
                    m,
                    RecipeOptions {
                        root_motion,
                        mirror,
                        stride: Some(88.),
                        ..Default::default()
                    },
                )?;
                let dx = if !root_motion {
                    0.
                } else if mirror {
                    -88.
                } else {
                    88.
                };
                assert_eq!(d.metrics.root_delta, [dx, 0.]);
                assert!(d.metrics.seam_error.unwrap() < 1e-7, "{:?}", d.metrics);
                assert!(d.metrics.max_slip.unwrap() < 0.5, "{:?}", d.metrics);
                let role = if mirror { "foot_right" } else { "foot_left" };
                let foot = r
                    .bones
                    .iter()
                    .find(|b| b.role.as_deref() == Some(role))
                    .unwrap()
                    .id;
                let mut test = r.clone();
                let id = d.clip.id;
                test.clips.push(d.clip);
                let at = |t| test.sample(Some(id), t, None).unwrap().world[&foot];
                let a = at(0);
                let b = at(TICKS_PER_SECOND / 4);
                let expected = if root_motion {
                    0.
                } else if mirror {
                    22.
                } else {
                    -22.
                };
                assert!((b.x - a.x - expected).hypot(b.y - a.y) < 1e-7);
            }
        }
    }
    Ok(())
}

#[test]
fn planted_preset_roundtrip_regenerates_editable_curves_as_one_revision() -> Result<()> {
    let p = demo();
    let r = &p.rigs[0];
    let options = RecipeOptions {
        stride: Some(70.),
        lift: Some(16.),
        bounce: Some(4.),
        blink: true,
        root_motion: true,
        samples: 64,
        ..Default::default()
    };
    let motion = Motion::Walk;
    let d = make(r, motion, options)?;
    let bytes = library::export_recipe(motion, TICKS_PER_SECOND, 1., options)?;
    let cmd = library::import_preset(r, &bytes, "Imported".into())?;
    let Command::AddClip { clip, .. } = &cmd else {
        panic!("Expected a complete draft")
    };
    assert_eq!(clip.events.len(), 3);
    assert_eq!(clip.tracks.len(), d.clip.tracks.len());
    for (a, b) in clip.tracks.iter().zip(d.clip.tracks.iter()) {
        assert_ne!(a.id, b.id);
        assert_eq!(a.target, b.target);
        for i in 0..=100 {
            assert_eq!(a.sample(i * 1200), b.sample(i * 1200));
        }
    }
    let mut doc = Document::new(p.clone(), 3)?;
    let after = doc.apply(3, &[cmd], false)?;
    assert_eq!(doc.revision(), 4);
    doc.undo(4)?;
    assert_eq!(doc.project(), &p);
    doc.redo(5)?;
    assert_eq!(doc.project(), &after);
    Ok(())
}

#[test]
fn mapping_and_range_failures_do_not_mutate_the_source() {
    let mut p = demo();
    let r = &mut p.rigs[0];
    let n = r.clips.len();
    let bad = |options| make(r, Motion::Walk, options).unwrap_err();
    assert!(
        bad(RecipeOptions {
            samples: 17,
            ..Default::default()
        })
        .contains("multiple")
    );
    assert!(
        bad(RecipeOptions {
            stride: Some(1200.),
            ..Default::default()
        })
        .contains("reach")
    );
    assert!(
        bad(RecipeOptions {
            lift: Some(-1.),
            ..Default::default()
        })
        .contains("lift")
    );
    r.bones
        .iter_mut()
        .find(|b| b.role.as_deref() == Some("foot_left"))
        .unwrap()
        .role = None;
    assert!(
        make(r, Motion::Walk, RecipeOptions::default())
            .unwrap_err()
            .contains("foot_left")
    );
    make(
        r,
        Motion::Walk,
        RecipeOptions {
            plant: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(r.clips.len(), n);
}

#[test]
fn every_recipe_has_a_valid_role_contract_and_repeatable_seam() -> Result<()> {
    let mut p = demo();
    let r = &mut p.rigs[0];
    for motion in Motion::ALL {
        let info = motion.describe();
        for &part in info.required {
            if !r.bones.iter().any(|b| b.role.as_deref() == Some(part)) {
                r.bones.push(Bone {
                    id: BoneId::new(),
                    name: part.into(),
                    role: Some(part.into()),
                    length: 32.,
                    rest: Transform::default(),
                    inherit: Inherit::Full,
                    parent: Some(r.bones[0].id),
                });
            }
        }
        let d = make(r, motion, RecipeOptions::default())?;
        assert!(!d.clip.tracks.is_empty());
        if info.looping {
            assert!(d.metrics.seam_error.unwrap() < 1e-7);
        }
    }
    Ok(())
}
