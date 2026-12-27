use super::*;

const STEP: i64 = TICKS_PER_SECOND / 120;
fn free() -> PhysicsSettings {
    PhysicsSettings {
        stiffness: 0.,
        damping: 0.,
        inertia: 1.,
        gravity: 0.,
        limits: [1000.; 7],
        ..Default::default()
    }
}
fn solver(bone: BoneId, settings: PhysicsSettings) -> Constraint {
    constraint(
        "Tassel",
        Solver::Physics {
            bone,
            force_bone: None,
            settings: Box::new(settings),
        },
    )
}
fn ramp(bone: BoneId, channel: Channel, to: f64) -> Track {
    let mut t = numeric(bone, channel, 0., to);
    t.keys[1].tick = TICKS_PER_SECOND;
    t
}

#[test]
fn seven_axes_obey_individual_gain_force_limit_reset_and_keyed_mix() -> Result<()> {
    let mut r = rig();
    let b = r.bones[1].id;
    let setup = r.bones[1].rest;
    let settings = PhysicsSettings {
        mass: 2.,
        forces: [28800., -28800., 57600., 28800., 28800., -14400., 7200.],
        weights: [1., 0.25, 0.5, 0.5, 0.1, 0.5, 1.],
        limits: [0.5, 1., 3., 0.2, 2., 2., 2.],
        reset_tick: Some(2500),
        ..free()
    };
    let c = solver(b, settings);
    let mut clip = Clip::new("reset", 10 * STEP);
    clip.tracks.push(track(
        Target::Mix { constraint: c.id },
        vec![key(0, Value::Scalar(0.5)), key(4 * STEP, Value::Scalar(0.))],
    ));
    clip.tracks[0].keys[0].curve = Curve::Step;
    let id = Some(clip.id);
    r.clips.push(clip);
    r.constraints.push(c);
    r.validate(&[])?;
    let at = |tick| r.sample(id, tick, None).map(|p| p.locals[&b]);
    assert_eq!(at(STEP - 1)?, setup);
    let once = at(STEP)?;
    for (ch, delta) in Channel::ALL
        .into_iter()
        .zip([0.25, -0.125, 0.5, 0.05, 0.05, -0.125, 0.125])
    {
        close(once.get(ch) - setup.get(ch), delta);
    }
    assert_eq!(at(4 * STEP)?, setup);
    assert_eq!(at(2500)?, setup);
    assert_eq!(at(3499)?, setup);
    assert_eq!(at(3500)?, once);
    assert_eq!(at(1000)?, once);
    Ok(())
}

#[test]
fn world_wind_and_gravity_resolve_in_local_coordinates() -> Result<()> {
    let mut r = rig();
    r.bones[0].rest.rotation = 90.;
    let b = r.bones[1].id;
    let config = PhysicsSettings {
        reference_scale: 2.,
        wind: 7200.,
        gravity: 14400.,
        weights: [1.; 7],
        ..free()
    };
    r.constraints.push(solver(b, config));
    r.validate(&[])?;
    let t = r.sample(None, STEP, None)?.locals[&b];
    // Parent rotates local X up. At one step the load is (-2,-1) locally.
    close(t.x, 1.);
    close(t.y, -1.);
    close(t.rotation, (-0.25f64).to_degrees());
    close(t.scale_x, 0.5);
    close(t.scale_y, 0.75);
    close(t.shear_x, t.rotation);
    close(t.shear_y, 0.5f64.to_degrees());
    Ok(())
}

#[test]
fn moving_grandparent_blends_layers_masks_speeds_and_instance_controls() -> Result<()> {
    let mut r = rig();
    let root = r.bones[0].id;
    let parent = r.bones[1].id;
    let b = r.bones[2].id;
    r.bones[2].parent = Some(parent);
    let base = Clip::new("base", TICKS_PER_SECOND);
    let mut overlay = Clip::new("move", TICKS_PER_SECOND);
    overlay.tracks.push(ramp(root, Channel::X, 120.));
    let (a, z) = (base.id, overlay.id);
    r.clips.extend([base, overlay]);
    r.constraints.push(solver(b, free()));
    r.validate(&[])?;
    let layers = [
        Layer {
            clip: a,
            tick: STEP,
            alpha: 1.,
            additive: false,
        },
        Layer {
            clip: z,
            tick: STEP,
            alpha: 0.25,
            additive: true,
        },
    ];
    let direct = r.sample_layers(&layers, None)?;
    close(direct.locals[&b].x, 5.75);
    close(direct.world[&b].x, 9.);
    let mut player = Player::new(Arc::new(r));
    player.play(0, a, false, 0)?;
    player.play(1, z, false, 0)?;
    player.configure(1, 0.25, true)?;
    player.advance(STEP)?;
    assert_eq!(player.pose()?, direct);
    player.set_mask(1, Some(&[b]), false)?;
    close(player.pose()?.locals[&b].x, 6.);
    player.set_mask(1, None, false)?;
    player.set_speed(1, 2.)?;
    player.seek(1, 2 * STEP)?;
    close(player.pose()?.locals[&b].x, 5.5);
    player.set_control(
        root,
        Transform {
            x: 50.,
            ..Default::default()
        },
    )?;
    close(player.pose()?.locals[&b].x, 6.);
    player.clear_control(root);
    close(player.pose()?.locals[&b].x, 5.5);
    Ok(())
}

#[test]
fn positioning_the_root_preserves_rotational_physics_history() -> Result<()> {
    let mut r = rig();
    let root = r.bones[0].id;
    let b = r.bones[1].id;
    let mut clip = Clip::new("spin", TICKS_PER_SECOND);
    clip.tracks.push(ramp(root, Channel::Rotation, 60.));
    let id = clip.id;
    r.clips.push(clip);
    r.constraints.push(solver(b, free()));
    r.validate(&[])?;
    let mut player = Player::new(Arc::new(r));
    player.play(0, id, false, 0)?;
    player.advance(40 * STEP)?;
    let original = player.pose()?;
    player.set_position_control(root, [0., 0.])?;
    assert_eq!(player.pose()?, original);
    player.set_control(root, Transform::default())?;
    assert_ne!(player.pose()?.locals[&b], original.locals[&b]);
    player.set_position_control(root, [0., 0.])?;
    assert_eq!(player.pose()?, original);
    Ok(())
}

#[test]
fn active_crossfade_and_animation_force_bone_drive_the_integrator() -> Result<()> {
    let mut r = rig();
    let (b, source) = (r.bones[1].id, r.bones[2].id);
    let still = Clip::new("still", 10 * STEP);
    let mut wind = Clip::new("wind", 10 * STEP);
    wind.tracks
        .push(numeric(source, Channel::Y, 14400., 14400.));
    let (a, z) = (still.id, wind.id);
    r.clips.extend([still, wind]);
    r.constraints.push(constraint(
        "drive",
        Solver::Physics {
            bone: b,
            force_bone: Some(source),
            settings: Box::new(free()),
        },
    ));
    r.validate(&[])?;
    let mut p = Player::new(Arc::new(r));
    p.play(0, a, false, 0)?;
    p.play(0, z, false, 4 * STEP)?;
    p.advance(2 * STEP)?;
    // Linear fade produces forces of one quarter, then one half.
    // With no damping the second increment includes first-step velocity.
    close(p.pose()?.locals[&b].y, 1.);
    p.seek(0, 2 * STEP)?;
    close(p.pose()?.locals[&b].y, 3.);
    Ok(())
}

#[test]
fn replay_is_frame_rate_independent_and_does_not_share_player_state() -> Result<()> {
    let mut r = rig();
    let b = r.bones[1].id;
    let mut clip = Clip::new("swing", 2 * TICKS_PER_SECOND);
    clip.tracks
        .push(ramp(r.bones[0].id, Channel::Rotation, 90.));
    let id = clip.id;
    r.clips.push(clip);
    let settings = PhysicsSettings {
        hz: 240,
        weights: [1.; 7],
        ..Default::default()
    };
    r.constraints.push(solver(b, settings));
    r.validate(&[])?;
    let expected = r.sample(Some(id), TICKS_PER_SECOND, None)?;
    let rig = Arc::new(r);
    let mut untouched = Player::new(rig.clone());
    untouched.play(0, id, true, 0)?;
    for fps in [30, 60, 120] {
        let mut player = untouched.clone();
        for _ in 0..fps {
            player.advance(TICKS_PER_SECOND / fps)?;
            let _ = player.pose()?;
        }
        assert_eq!(player.pose()?, expected);
        player.advance(TICKS_PER_SECOND)?;
        assert_eq!(player.pose()?, untouched.pose()?);
        player.seek(0, TICKS_PER_SECOND)?;
        assert_eq!(player.pose()?, expected);
        player.seek(0, 0)?;
        assert_eq!(player.pose()?, untouched.pose()?);
    }
    assert_ne!(expected.locals[&b], untouched.pose()?.locals[&b]);
    Ok(())
}

#[test]
fn physics_validation_rejects_cycles_zero_length_and_unbounded_work() -> Result<()> {
    let mut r = rig();
    let b = r.bones[1].id;
    for bad in [
        PhysicsSettings { mass: 0., ..free() },
        PhysicsSettings {
            reference_scale: 0.,
            ..free()
        },
        PhysicsSettings {
            weights: [1.1; 7],
            ..free()
        },
        PhysicsSettings {
            wind: f64::NAN,
            ..free()
        },
        PhysicsSettings {
            gravity: f64::INFINITY,
            ..free()
        },
        PhysicsSettings {
            forces: [f64::NAN; 7],
            ..free()
        },
        PhysicsSettings {
            limits: [-1.; 7],
            ..free()
        },
        PhysicsSettings { hz: 0, ..free() },
        PhysicsSettings {
            reset_tick: Some(-1),
            ..free()
        },
    ] {
        r.constraints = vec![solver(b, bad)];
        assert!(r.validate(&[]).is_err());
    }
    r.bones[1].length = 0.;
    r.constraints = vec![solver(
        b,
        PhysicsSettings {
            weights: [1.; 7],
            ..free()
        },
    )];
    assert!(r.validate(&[]).is_err());
    r.constraints = vec![solver(b, free())];
    r.validate(&[])?;
    assert!(r.sample(None, i64::MAX, None).is_err());
    r.constraints[0].mix = 0.;
    assert_eq!(r.sample(None, i64::MAX, None)?.world, r.setup_world()?);
    r.constraints = vec![solver(
        b,
        PhysicsSettings {
            enabled: false,
            ..free()
        },
    )];
    assert_eq!(r.sample(None, i64::MAX, None)?.world, r.setup_world()?);
    if let Solver::Physics { force_bone, .. } = &mut r.constraints[0].solver {
        *force_bone = Some(b);
    }
    assert!(r.validate(&[]).is_err());
    Ok(())
}

#[test]
fn strong_damping_reduces_excursion_and_stiff_springs_settle() -> Result<()> {
    let mut r = rig();
    let b = r.bones[1].id;
    let sample = |r: &Rig, t| r.sample(None, t, None).map(|p| p.locals[&b].y);
    let cfg = PhysicsSettings {
        gravity: 20.,
        stiffness: 80.,
        damping: 1.,
        ..free()
    };
    r.constraints = vec![solver(b, cfg.clone())];
    let light = sample(&r, TICKS_PER_SECOND / 8)?;
    r.constraints = vec![solver(
        b,
        PhysicsSettings {
            damping: 50.,
            ..cfg
        },
    )];
    assert!(sample(&r, TICKS_PER_SECOND / 8)?.abs() < light.abs());
    r.constraints = vec![solver(
        b,
        PhysicsSettings {
            mass: 0.01,
            gravity: 1000.,
            stiffness: 1e6,
            damping: 1.,
            ..free()
        },
    )];
    close(sample(&r, TICKS_PER_SECOND * 120)?, -0.001);
    Ok(())
}

#[test]
fn reflected_nonuniform_parents_keep_the_wind_in_world_space() -> Result<()> {
    let mut r = rig();
    r.bones[0].rest.scale_x = -2.;
    r.bones[0].rest.scale_y = 0.5;
    r.bones[1].rest.scale_x = -1.5;
    let b = r.bones[1].id;
    let cfg = PhysicsSettings {
        wind: 14400.,
        gravity: 7200.,
        weights: [1.; 7],
        ..free()
    };
    r.constraints.push(solver(b, cfg));
    r.validate(&[])?;
    let p = r.sample(None, STEP, None)?;
    // The joint moves by one world pixel to the right and half a pixel down.
    close(p.world[&b].x, -5.);
    close(p.world[&b].y, -0.5);
    close(p.locals[&b].scale_x, -1.625);
    close(p.locals[&b].rotation, (1. / 6f64).to_degrees());
    r.bones[1].inherit = Inherit::Translation;
    let partial = r.sample(None, STEP, None)?;
    close(partial.world[&b].x, -5.);
    close(partial.locals[&b].scale_x, -1.25);
    close(partial.locals[&b].rotation, (1. / 12f64).to_degrees());
    Ok(())
}

#[test]
fn player_reset_is_local_silent_and_cleared_by_seek_replacement_and_loop() -> Result<()> {
    let mut r = rig();
    let b = r.bones[1].id;
    let clip = Clip::new("test", 5 * STEP);
    let id = clip.id;
    r.clips.push(clip);
    r.constraints.push(solver(b, PhysicsSettings::default()));
    r.validate(&[])?;
    let mut p = Player::new(Arc::new(r));
    assert!(p.reset_physics().is_err());
    p.play(0, id, true, 0)?;
    p.advance(2 * STEP)?;
    p.drain_notifications();
    let steady = p.clone();
    let before = p.pose()?;
    p.reset_physics()?;
    assert!(p.drain_notifications().is_empty());
    assert_eq!(p.time(0), Some(2 * STEP));
    close(p.pose()?.locals[&b].y, 0.);
    assert_eq!(steady.pose()?, before);
    p.advance(STEP)?;
    assert_eq!(p.pose()?, p.rig().sample(Some(id), STEP, None)?);
    p.seek(0, 2 * STEP)?;
    assert_eq!(p.pose()?, before);
    p.reset_physics()?;
    p.advance(5 * STEP)?;
    assert_eq!(p.pose()?, before);
    p.reset_physics()?;
    p.play(0, id, true, 0)?;
    p.advance(2 * STEP)?;
    assert_eq!(p.pose()?, before);
    Ok(())
}

#[test]
fn animated_force_uses_each_fixed_tick_and_replays_from_matching_checkpoints() -> Result<()> {
    let mut r = rig();
    let b = r.bones[1].id;
    let setup = r.bones[1].rest.x;
    let c = solver(
        b,
        PhysicsSettings {
            weights: [0.; 7],
            ..free()
        },
    );
    let mut clip = Clip::new("Pulse", STEP * 20);
    let id = clip.id;
    let param = |parameter| Target::Parameter {
        constraint: c.id,
        parameter,
    };
    let mut pulse = track(
        param(Parameter::Force(Channel::X)),
        vec![
            key(0, Value::Scalar(14400.)),
            key(STEP * 2, Value::Scalar(0.)),
        ],
    );
    pulse.keys[0].curve = Curve::Step;
    clip.tracks.push(pulse);
    clip.tracks.push(track(
        param(Parameter::Weight(Channel::X)),
        vec![key(0, Value::Scalar(1.)), key(STEP * 4, Value::Scalar(0.5))],
    ));
    r.constraints.push(c);
    r.clips.push(clip);
    r.validate(&[])?;
    // One impulse changes velocity by 120 px/s. All later steps coast.
    let r = Arc::new(r);
    let mut player = Player::new(r.clone());
    player.play(0, id, false, 0)?;
    for t in [STEP, STEP * 3, STEP * 4, STEP * 2 + 500, STEP * 4, STEP * 9] {
        let expected = r.sample(Some(id), t, None)?;
        let weight = (1. - t as f64 / (STEP * 8) as f64).max(0.5);
        close(expected.locals[&b].x, setup + (t / STEP) as f64 * weight);
        player.seek(0, t)?;
        assert_eq!(player.pose()?, expected);
        assert_eq!(player.pose()?, expected);
    }
    let mut branch = player.clone();
    branch.reset_physics()?;
    assert_eq!(branch.pose()?.locals[&b].x, setup);
    branch.advance(STEP)?;
    assert_eq!(branch.pose()?.locals[&b].x, setup);
    close(player.pose()?.locals[&b].x, setup + 4.5);
    let blended = r.sample_layers(
        &[Layer {
            clip: id,
            tick: STEP * 4,
            alpha: 0.5,
            additive: false,
        }],
        None,
    )?;
    close(blended.locals[&b].x, setup + 0.5);
    Ok(())
}

#[test]
fn preroll_wraps_inputs_and_respects_the_previous_authored_reset() -> Result<()> {
    let mut r = rig();
    let b = r.bones[1].id;
    let setup = r.bones[1].rest.x;
    let c = solver(b, free());
    let mut clip = Clip::new("Loop", 4 * STEP);
    let id = clip.id;
    let mut pulse = track(
        Target::Parameter {
            constraint: c.id,
            parameter: Parameter::Wind,
        },
        vec![
            key(0, Value::Scalar(0.)),
            key(STEP * 3, Value::Scalar(14400.)),
        ],
    );
    pulse.keys[0].curve = Curve::Step;
    clip.tracks.push(pulse);
    r.constraints.push(c);
    r.clips.push(clip);
    r.validate(&[])?;
    // A single impulse occurs one step before each cycle boundary.
    for (cycles, tick, delta) in [(0, 0, 0.), (1, 0, 2.), (2, 0, 8.), (2, STEP, 10.)] {
        let pose = r.sample_preroll(id, tick, None, cycles)?;
        close(pose.locals[&b].x, setup + delta);
    }
    assert!(r.sample_preroll(id, 0, None, 17).is_err());
    let Solver::Physics { settings, .. } = &mut r.constraints[0].solver else {
        unreachable!()
    };
    settings.reset_tick = Some(STEP * 2);
    close(r.sample_preroll(id, 0, None, 2)?.locals[&b].x, setup + 2.);
    close(r.sample_preroll(id, STEP * 2, None, 2)?.locals[&b].x, setup);
    Ok(())
}
