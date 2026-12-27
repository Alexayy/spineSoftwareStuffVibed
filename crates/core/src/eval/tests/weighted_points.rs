use super::*;

#[test]
fn weighted_path_drives_both_solvers_and_rejects_skin_feedback() -> Result<()> {
    let mut r = rig();
    let [base, follower, driver] = [r.bones[0].id, r.bones[1].id, r.bones[2].id];
    let guide = slot("Guide", base);
    let path = guide.attachment.unwrap();
    let weights = vec![Influences::from([(base, 0.5), (driver, 0.5)]); 4];
    r.attachments.push(attachment(
        &guide,
        Shape::Path {
            points: vec![[0., 0.], [0., 2.], [0., 6.], [0., 8.]],
            closed: false,
            weights,
        },
    ));
    r.slots.push(guide);
    let mut c = Clip::new("Wave", 100);
    c.tracks.push(numeric(driver, Channel::X, 0., 10.));
    c.tracks.push(track(
        Target::Deform { attachment: path },
        vec![key(0, Value::Deform(vec![[2., 1.]; 4]))],
    ));
    let clip = c.id;
    r.clips.push(c);
    r.constraints.push(constraint(
        "Follow",
        Solver::Follow {
            bone: follower,
            path,
            position: 0.5,
            rotate: true,
        },
    ));
    for i in 0..2 {
        if i == 1 {
            r.constraints[0].solver = Solver::PathChain {
                bone: follower,
                tip: follower,
                path,
                position: 0.5,
                percent: true,
                spacing: 1.,
                spacing_mode: Spacing::Fixed,
                rotation: PathRotation::Tangent,
                offset: 0.,
                translate_mix: 1.,
                rotate_mix: 1.,
            };
        }
        r.validate(&[])?;
        let p = r.sample(Some(clip), 50, None)?;
        close(p.world[&follower].x, 4.5);
        close(p.world[&follower].y, 5.);
        close(p.auxiliary[&path][0][0], 4.5);
        close(p.path_length(path, false)?, 8.);
        let mut bad = r.clone();
        let mut other = bad.attachments[0].clone();
        other.name = "Feedback".into();
        other.id = AttachmentId::new();
        other.shape.point_weights_mut().unwrap()[0] = Influences::from([(follower, 1.)]);
        bad.skins.push(Skin {
            bones: Default::default(),
            constraints: Default::default(),
            id: SkinId::new(),
            name: "Variant".into(),
            mappings: BTreeMap::from([(path, other.id)]),
        });
        bad.attachments.push(other);
        assert!(bad.validate(&[]).unwrap_err().contains("GRAPH_CYCLE"));
    }
    Ok(())
}

#[test]
fn corners_mix_rigid_and_weighted_positions_before_masking_and_picking() -> Result<()> {
    let mut r = rig();
    let [root, driver] = [r.bones[0].id, r.bones[2].id];
    r.bones[2].rest.scale_x = -1.5;
    r.bones[2].rest.shear_x = 15.;
    let image = asset();
    let mask = slot("Mask", root);
    let hit = slot("Hit", root);
    let mask_id = mask.attachment.unwrap();
    let hit_id = hit.attachment.unwrap();
    let art = slot("Art", root);
    let points = vec![[0., 0.], [2., 0.], [2., 2.], [0., 2.]];
    let right = Influences::from([(root, 0.25), (driver, 0.75)]);
    let weights = vec![Influences::new(), right.clone(), right, Influences::new()];
    r.attachments = vec![
        attachment(
            &mask,
            Shape::Clip {
                points: points.clone(),
                weights: weights.clone(),
                end: None,
            },
        ),
        attachment(
            &hit,
            Shape::Hit {
                points: points.clone(),
                weights,
            },
        ),
        attachment(
            &art,
            Shape::Region {
                asset: image.id,
                width: 32.,
                height: 32.,
            },
        ),
    ];
    r.slots = vec![mask, hit, art];
    let mut c = Clip::new("Stretch", 100);
    c.tracks.push(numeric(driver, Channel::X, 0., 8.));
    for id in [mask_id, hit_id] {
        c.tracks.push(track(
            Target::Deform { attachment: id },
            vec![key(0, Value::Deform(vec![[1., -1.]; 4]))],
        ));
    }
    let clip = c.id;
    r.clips.push(c);
    let images = [image];
    r.validate(&images)?;
    let setup = r.sample(None, 0, None)?;
    for (actual, expected) in setup.auxiliary[&mask_id].iter().zip(points) {
        close(actual[0], expected[0]);
        close(actual[1], expected[1]);
    }
    let pose = r.sample(Some(clip), 100, None)?;
    assert_eq!(pose.draws[0].clips[0], pose.auxiliary[&mask_id]);
    assert_eq!(pose.auxiliary[&hit_id], pose.auxiliary[&mask_id]);
    close(pose.auxiliary[&hit_id][1][0], 9.);
    close(pose.auxiliary[&hit_id][0][0], 1.);
    assert_eq!(r.hits(&pose, [8.8, 0.]), vec![hit_id]);
    assert!(pose.pick([8.8, 0.], &images).is_some());
    assert!(pose.pick([9.1, 0.], &images).is_none());
    assert!(r.hits(&pose, [9.1, 0.]).is_empty());
    for bad in [
        vec![Influences::new()],
        vec![Influences::from([(driver, 0.1)]); 4],
        vec![Influences::from([(BoneId::new(), 1.)]); 4],
        vec![Influences::from([(driver, f64::NAN)]); 4],
    ] {
        *r.attachments[0].shape.point_weights_mut().unwrap() = bad;
        assert!(r.validate(&images).is_err());
    }
    Ok(())
}
