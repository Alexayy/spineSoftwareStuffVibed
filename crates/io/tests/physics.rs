//! Verify the desktop project and both independent runtime bundle readers
//! preserve the exact fixed-step pose at keys, subframes and reset boundaries.
use luma_core::*;
use std::{fs, sync::Arc};

#[test]
fn physics_project_binary_and_json_playback_render_the_same_motion() -> Result<()> {
    let mut p = luma_document::demo();
    let rig = &mut p.rigs[0];
    let clip = rig.clips[0].id;
    let b = rig
        .bones
        .iter()
        .find(|b| b.role.as_deref() == Some("scarf"))
        .unwrap()
        .id;
    let cfg = PhysicsSettings {
        weights: [0.3, 0.5, 1., 0.25, 0.4, 0.2, 0.2],
        forces: [0., 1., 4., 0., 0., 0., 0.],
        reset_tick: Some(18765),
        wind: 30.,
        gravity: 50.,
        hz: 240,
        ..Default::default()
    };
    let initial = rig.sample(Some(clip), FRAME, None)?;
    rig.constraints.push(Constraint {
        id: ConstraintId::new(),
        name: "Cloth sway".into(),
        mix: 0.9,
        solver: Solver::Physics {
            bone: b,
            force_bone: None,
            settings: Box::new(cfg),
        },
    });
    assert_ne!(
        initial.world[&b],
        rig.sample(Some(clip), FRAME, None)?.world[&b]
    );
    let dir = std::env::temp_dir().join(ProjectId::new().to_string());
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let file = dir.join("physics.rigproj");
    let bundle = dir.join("project");
    luma_io::save(&file, &p, 12, false)?;
    let (loaded, revision) = luma_io::load(&file)?;
    assert_eq!(revision, 12);
    assert_eq!(loaded, p);
    luma_io::export(&bundle, &loaded)?;
    let camera = luma_io::Camera::fit(&initial, 128, 128);
    for project in [
        luma_runtime::load(&bundle)?,
        luma_runtime::load_binary(&bundle)?,
    ] {
        let mut player = Player::new(Arc::new(project.rigs[0].clone()));
        player.play(0, clip, true, 0)?;
        for tick in [18900, 0, FRAME, 18764, 18765, 19265, 120000] {
            let expected = p.rigs[0].sample(Some(clip), tick, None)?;
            player.seek(0, tick)?;
            let actual = player.pose()?;
            assert_eq!(expected, actual);
            assert_eq!(
                luma_io::render(&p, &expected, camera)?,
                luma_io::render(&project, &actual, camera)?
            );
        }
    }
    fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(())
}

#[test]
fn media_preroll_matches_evaluator_at_first_frame_and_preserves_profile() -> Result<()> {
    let mut project = luma_document::demo();
    let rig = &mut project.rigs[0];
    let clip = rig.clips[0].id;
    let bone = rig
        .bones
        .iter()
        .find(|b| b.role.as_deref() == Some("scarf"))
        .unwrap()
        .id;
    let id = ConstraintId::new();
    rig.constraints.push(Constraint {
        id,
        name: "Preroll".into(),
        mix: 1.,
        solver: Solver::Physics {
            bone,
            force_bone: None,
            settings: Box::new(PhysicsSettings {
                gravity: 0.,
                inertia: 0.,
                weights: [0., 1., 0., 0., 0., 0., 0.],
                ..Default::default()
            }),
        },
    });
    rig.clips[0].tracks.push(Track {
        id: TrackId::new(),
        target: Target::Parameter {
            constraint: id,
            parameter: Parameter::Gravity,
        },
        keys: vec![Key {
            id: KeyId::new(),
            tick: 0,
            value: Value::Scalar(900.),
            curve: Curve::Linear,
            components: Default::default(),
            automatic: Default::default(),
        }],
    });
    let pose = rig.sample_preroll(clip, 0, None, 2)?;
    let camera = luma_io::Camera::fit(&pose, 128, 128);
    let expected = luma_io::render(&project, &pose, camera)?;
    assert_ne!(
        expected,
        luma_io::render(
            &project,
            &project.rigs[0].sample(Some(clip), 0, None)?,
            camera
        )?
    );
    let mut profile = luma_io::ExportProfile::images(luma_io::Media::Png, 1, 128);
    profile.preroll_cycles = 2;
    let dir = std::env::temp_dir().join(ProjectId::new().to_string());
    luma_io::export_profile(&dir, &project, &profile, &false.into())?;
    assert_eq!(
        luma_io::load_profile(&dir.join("profile.rigexport.json"))?,
        profile
    );
    let png = image::open(dir.join("frame-0000.png"))
        .map_err(|e| e.to_string())?
        .into_rgba8();
    assert_eq!(png, expected);
    fs::remove_dir_all(dir).map_err(|e| e.to_string())?;
    profile.preroll_cycles = 17;
    assert!(profile.validate().is_err());
    profile.media = None;
    profile.preroll_cycles = 1;
    assert!(profile.validate().is_err());
    Ok(())
}
