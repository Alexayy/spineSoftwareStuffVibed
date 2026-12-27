use super::*;

#[test]
fn absolute_world_channel_copy_offsets_and_relative_local_mix() -> Result<()> {
    let mut r = rig();
    r.bones[0].rest = Transform {
        rotation: 17.,
        scale_x: -2.,
        scale_y: 3.,
        ..Default::default()
    };
    r.bones[2].rest = Transform {
        x: 30.,
        y: 7.,
        rotation: 46.,
        scale_y: -1.,
        ..Default::default()
    };
    let (a, b) = (r.bones[1].id, r.bones[2].id);
    let setup = r.setup_world()?;
    let offsets = r.capture_offsets(a, b, true)?;
    r.constraints.push(constraint(
        "world",
        Solver::Transform {
            bone: a,
            target: b,
            world: true,
            relative: false,
            offsets,
            weights: [1.; 7],
        },
    ));
    r.validate(&[])?;
    let p = r.sample(None, 0, None)?;
    for point in [[0., 0.], [3., 4.], [0., 1.]] {
        let [x, y] = setup[&a].point(point);
        let [u, v] = p.world[&a].point(point);
        close(x, u);
        close(y, v);
    }
    if let Solver::Transform { offsets, .. } = &mut r.constraints[0].solver {
        *offsets = [0.; 7];
    }
    let p = r.sample(None, 0, None)?;
    for point in [[0., 0.], [3., 4.], [0., 1.]] {
        let [x, y] = setup[&b].point(point);
        let [u, v] = p.world[&a].point(point);
        close(x, u);
        close(y, v);
    }
    if let Solver::Transform {
        world,
        relative,
        weights,
        ..
    } = &mut r.constraints[0].solver
    {
        *world = false;
        *relative = true;
        *weights = [0., 0.5, 1., 0., 0., 0., 0.];
    }
    let t = r.sample(None, 0, None)?.locals[&a];
    close(t.x, 3.);
    close(t.y, 3.5);
    close(t.rotation, 46.);
    Ok(())
}
fn long_chain() -> (Rig, BoneId, BoneId, BoneId) {
    let mut r = rig();
    let first = r.bones[1].id;
    let target = r.bones[2].id;
    let second = bone("elbow", Some(first), 4.);
    let last = bone("hand", Some(second.id), 4.);
    let tip = last.id;
    r.bones.extend([second, last]);
    r.bones[2].rest.x = 10.;
    r.bones[2].rest.y = 5.;
    (r, first, tip, target)
}

#[test]
fn ik_reaches_long_chain_softens_and_stretches_without_feedback() -> Result<()> {
    let (mut r, bone, tip, target) = long_chain();
    let chain = |tip, stretch, compress, softness| Solver::IkChain {
        bone,
        tip,
        target,
        bend_positive: true,
        stretch,
        compress,
        uniform: true,
        softness,
    };
    r.constraints
        .push(constraint("reach", chain(tip, false, false, 0.)));
    r.validate(&[])?;
    let p = r.sample(None, 0, None)?;
    let [x, y] = p.world[&tip].point([4., 0.]);
    assert!((x - 10.).hypot(y - 5.) < 1e-5, "{x},{y}");
    r.bones[2].rest.x = 20.;
    r.bones[2].rest.y = 0.;
    r.constraints[0].solver = chain(tip, true, false, 0.);
    r.validate(&[])?;
    let p = r.sample(None, 0, None)?;
    close(p.world[&tip].point([4., 0.])[0], 20.);
    r.bones[2].rest.x = 11.;
    let elbow = r.bones[3].id;
    r.constraints[0].solver = chain(elbow, false, false, 2.);
    let p = r.sample(None, 0, None)?;
    close(
        p.world[&elbow].point([4., 0.])[0],
        11. - 2. / std::f64::consts::E,
    );
    r.bones[2].rest.x = 5.;
    r.constraints[0].solver = chain(bone, false, true, 0.);
    let p = r.sample(None, 0, None)?;
    close(p.locals[&bone].scale_x, 0.5);
    close(p.locals[&bone].scale_y, 0.5);
    r.constraints[0].solver = chain(tip, true, true, 0.);
    assert!(r.validate(&[]).is_err());
    r.constraints[0].solver = chain(tip, true, false, 1.);
    assert!(r.validate(&[]).is_err());
    r.constraints[0].solver = chain(tip, false, false, 0.);
    if let Solver::IkChain { target, .. } = &mut r.constraints[0].solver {
        *target = tip;
    }
    assert!(r.validate(&[]).unwrap_err().contains("GRAPH_CYCLE"));
    Ok(())
}
#[test]
fn path_chain_uses_world_spacing_with_parent_scale_and_deformation() -> Result<()> {
    let (mut r, bone, tip, target) = long_chain();
    r.bones[2].rest = Transform::default();
    let slot = slot("curve", target);
    let a = attachment(
        &slot,
        Shape::Path {
            weights: Vec::new(),
            points: vec![[0., 0.], [0., 25.], [0., 70.], [0., 100.]],
            closed: false,
        },
    );
    let path = a.id;
    r.slots.push(slot);
    r.attachments.push(a);
    let mut c = Clip::new("deform", 20);
    c.tracks.push(track(
        Target::Deform { attachment: path },
        vec![key(0, Value::Deform(vec![[6., 0.]; 4]))],
    ));
    r.clips.push(c);
    r.constraints.push(constraint(
        "align",
        Solver::PathChain {
            bone,
            tip,
            path,
            position: 0.1,
            percent: true,
            spacing: 0.2,
            spacing_mode: Spacing::Percent,
            rotation: PathRotation::ChainScale,
            offset: 0.,
            translate_mix: 1.,
            rotate_mix: 1.,
        },
    ));
    r.validate(&[])?;
    let p = r.sample(Some(r.clips[0].id), 0, None)?;
    for (i, id) in [bone, r.bones[3].id, tip].into_iter().enumerate() {
        let w = p.world[&id];
        close(w.x, 6.);
        close(w.y, 10. + i as f64 * 20.);
        let [x, y] = w.point([4., 0.]);
        close(x, 6.);
        close(y, 30. + i as f64 * 20.);
    }
    if let Solver::PathChain {
        spacing_mode,
        spacing,
        ..
    } = &mut r.constraints[0].solver
    {
        *spacing_mode = Spacing::Proportional;
        *spacing = 0.9;
    }
    let p = r.sample(None, 0, None)?;
    close(p.world[&tip].point([4., 0.])[1], 100.);
    r.slots[0].attachment = None;
    assert_eq!(r.sample(None, 0, None)?.world, r.setup_world()?);
    Ok(())
}

#[test]
fn motion_driven_dynamics_are_reproducible_bounded_and_reset_at_start() -> Result<()> {
    let mut r = rig();
    let (root, bone, source) = (r.bones[0].id, r.bones[1].id, r.bones[2].id);
    let mut c = Clip::new("gust", TICKS_PER_SECOND);
    let mut driver = numeric(root, Channel::X, 0., 100.);
    driver.keys[1].tick = TICKS_PER_SECOND;
    c.tracks.push(driver);
    c.tracks.push(numeric(source, Channel::X, 0., 150.));
    let clip = c.id;
    r.clips.push(c);
    r.constraints.push(constraint(
        "lag",
        Solver::Dynamics {
            bone,
            channel: Channel::X,
            hz: 120,
            stiffness: 36.,
            damping: 4.,
            mass: 1.,
            inertia: 1.,
            force: 0.,
            limit: 8.,
            force_bone: Some(source),
        },
    ));
    r.validate(&[])?;
    let p = r.sample(Some(clip), 1000, None)?;
    assert!(p.locals[&bone].x < 3.);
    close(r.sample(Some(clip), 0, None)?.locals[&bone].x, 3.);
    let mut player = Player::new(Arc::new(r.clone()));
    player.play(0, clip, true, 0)?;
    for frame in 1..=59 {
        player.advance(TICKS_PER_SECOND / 60)?;
        let p = player.pose()?;
        assert_eq!(
            p,
            r.sample(Some(clip), frame * TICKS_PER_SECOND / 60, None)?
        );
        assert!((p.locals[&bone].x - 3.).abs() <= 8.);
    }
    player.advance(TICKS_PER_SECOND / 60)?;
    assert_eq!(player.pose()?, r.sample(Some(clip), 0, None)?);
    assert!(r.sample(Some(clip), i64::MAX, None).is_err());
    if let Solver::Dynamics { mass, .. } = &mut r.constraints[0].solver {
        *mass = 0.;
    }
    assert!(r.validate(&[]).is_err());
    Ok(())
}

#[test]
fn slider_reverse_wrap_additive_fixed_time_and_discrete_channels() -> Result<()> {
    let mut r = rig();
    let bone = r.bones[1].id;
    let source = r.bones[2].id;
    r.bones[2].rest.x = -2.5;
    let mut c = Clip::new("driven", 100);
    c.tracks.push(numeric(bone, Channel::Rotation, 0., 100.));
    let slot = slot("item", bone);
    let art = asset();
    r.attachments.push(attachment(
        &slot,
        Shape::Region {
            asset: art.id,
            width: 1.,
            height: 1.,
        },
    ));
    c.tracks.push(track(
        Target::Attachment { slot: slot.id },
        vec![key(50, Value::Attachment(None))],
    ));
    r.slots.push(slot);
    let clip = c.id;
    let mut base = Clip::new("base", 100);
    base.tracks.push(numeric(bone, Channel::Rotation, 10., 10.));
    let base_id = base.id;
    r.clips.extend([c, base]);
    r.constraints.push(constraint(
        "slider",
        Solver::Slider {
            source,
            channel: Channel::X,
            min: 0.,
            max: 10.,
            clip,
            world: false,
            looping: true,
            additive: true,
            start: 100,
            end: 0,
            fixed_tick: None,
        },
    ));
    r.validate(std::slice::from_ref(&art))?;
    let p = r.sample(Some(base_id), 0, None)?;
    close(p.locals[&bone].rotation, 35.);
    assert_eq!(p.draws.len(), 1);
    if let Solver::Slider {
        additive,
        fixed_tick,
        ..
    } = &mut r.constraints[0].solver
    {
        *additive = false;
        *fixed_tick = Some(80);
    }
    let p = r.sample(Some(base_id), 0, None)?;
    close(p.locals[&bone].rotation, 80.);
    assert!(p.draws.is_empty());
    if let Solver::Slider { source, .. } = &mut r.constraints[0].solver {
        *source = bone;
    }
    assert!(r.validate(&[art]).unwrap_err().contains("GRAPH_CYCLE"));
    Ok(())
}

#[test]
fn animated_solver_parameters_blend_from_setup_and_reject_incompatible_keys() -> Result<()> {
    let mut r = rig();
    let (a, b) = (r.bones[1].id, r.bones[2].id);
    let c = constraint(
        "Copy",
        Solver::Transform {
            bone: a,
            target: b,
            world: false,
            relative: false,
            offsets: [0.; 7],
            weights: [0.; 7],
        },
    );
    let mut clip = Clip::new("Aim", 100);
    let id = clip.id;
    for (parameter, end) in [
        (Parameter::Weight(Channel::X), 1.),
        (Parameter::TransformOffset(Channel::X), 8.),
    ] {
        clip.tracks.push(track(
            Target::Parameter {
                constraint: c.id,
                parameter,
            },
            vec![key(0, Value::Scalar(0.)), key(100, Value::Scalar(end))],
        ));
    }
    let original = c.clone();
    r.constraints.push(c);
    r.clips.push(clip);
    r.validate(&[])?;
    close(r.sample(Some(id), 50, None)?.locals[&a].x, 6.5);
    for additive in [false, true] {
        let l = Layer {
            clip: id,
            tick: 100,
            alpha: 0.5,
            additive,
        };
        close(r.sample_layers(&[l], None)?.locals[&a].x, 6.5);
    }
    assert_eq!(r.constraints[0], original);
    r.clips[0].tracks[0].keys[1].value = Value::Scalar(1.01);
    assert!(r.validate(&[]).is_err());
    r.clips[0].tracks[0].target = Target::Parameter {
        constraint: original.id,
        parameter: Parameter::Wind,
    };
    assert!(r.validate(&[]).is_err());
    Ok(())
}
