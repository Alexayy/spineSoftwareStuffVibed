use super::*;

fn skin(name: &str) -> Skin {
    Skin {
        id: SkinId::new(),
        name: name.into(),
        mappings: BTreeMap::new(),
        bones: BTreeSet::new(),
        constraints: BTreeSet::new(),
    }
}
#[test]
fn control_and_solver_memberships_follow_union_without_resetting_player() -> Result<()> {
    let mut r = rig();
    let control = r.bones[1].id;
    let driven = r.bones[2].id;
    let s = slot("Flag", control);
    let point = s.attachment.unwrap();
    r.attachments.push(attachment(&s, Shape::Point));
    r.slots.push(s);
    let solver = constraint(
        "Follow control",
        Solver::Copy {
            bone: driven,
            target: control,
            channel: Channel::X,
            offset: 10.,
        },
    );
    let mut winter = skin("Winter");
    winter.bones.insert(control);
    winter.constraints.insert(solver.id);
    let mut summer = skin("Summer");
    summer.bones.insert(control);
    let (winter_id, summer_id, id) = (winter.id, summer.id, solver.id);
    r.constraints.push(solver);
    r.skins = vec![winter, summer];
    let mut c = Clip::new("Move", 100);
    c.tracks.push(numeric(control, Channel::X, 0., 10.));
    let clip = c.id;
    r.clips.push(c);
    r.validate(&[])?;
    let mut p = Player::new(Arc::new(r));
    p.play(0, clip, true, 0)?;
    p.advance(30)?;
    let off = p.pose()?;
    assert!(off.inactive_bones.contains(&control));
    assert!(off.inactive_constraints.contains(&id));
    assert!(!off.auxiliary.contains_key(&point));
    close(off.world[&control].x, 3.);
    close(off.world[&driven].x, 6.);
    p.set_skin(Some(summer_id))?;
    let summer = p.pose()?;
    close(summer.auxiliary[&point][0][0], 6.);
    close(summer.world[&driven].x, 6.);
    p.set_skins(&[winter_id, summer_id])?;
    let active = p.pose()?;
    assert!(active.inactive_bones.is_empty());
    assert!(active.inactive_constraints.is_empty());
    close(active.world[&driven].x, 16.);
    p.set_skins(&[summer_id, winter_id])?;
    assert_eq!(active, p.pose()?);
    p.set_skin(None)?;
    assert_eq!(off, p.pose()?);
    assert_eq!(p.time(0), Some(30));
    Ok(())
}

#[test]
fn dependencies_require_matching_ancestors_targets_and_visible_weights() -> Result<()> {
    let mut r = rig();
    let root = r.bones[0].id;
    let control = r.bones[1].id;
    let child = bone("tip", Some(control), 3.);
    let tip = child.id;
    r.bones.push(child);
    let mut skin = skin("Layer");
    skin.bones.insert(control);
    r.skins.push(skin);
    assert!(r.validate(&[]).unwrap_err().contains("requires joint"));
    r.skins[0].bones = r.skin_branch(control)?;
    assert!(r.skins[0].bones.contains(&tip));
    let c = constraint(
        "Aim",
        Solver::Copy {
            bone: r.bones[2].id,
            target: tip,
            channel: Channel::X,
            offset: 0.,
        },
    );
    let solver = c.id;
    r.constraints.push(c);
    assert!(r.validate(&[]).unwrap_err().contains("requires tip"));
    r.skins[0].constraints.insert(solver);
    r.validate(&[])?;
    let s = slot("Marker", root);
    let logical = s.attachment.unwrap();
    r.attachments.push(attachment(&s, Shape::Point));
    let variant = AttachmentId::new();
    r.attachments.push(Attachment {
        id: variant,
        name: "Badge".into(),
        slot: s.id,
        transform: Transform::default(),
        shape: Shape::Hit {
            points: vec![[0., 0.], [1., 0.], [1., 1.]],
            weights: vec![Influences::from([(control, 1.)]); 3],
        },
    });
    r.slots.push(s);
    r.skins[0].mappings.insert(logical, variant);
    r.validate(&[])?;
    assert!(
        r.sample(None, 0, Some(r.skins[0].id))?
            .auxiliary
            .contains_key(&variant)
    );
    let mut c = Clip::new("Expose", 1);
    c.tracks.push(track(
        Target::Attachment {
            slot: r.slots[0].id,
        },
        vec![key(0, Value::Attachment(Some(variant)))],
    ));
    r.clips.push(c);
    assert!(r.validate(&[]).unwrap_err().contains("requires joint"));
    r.clips.clear();
    r.skins[0].constraints.insert(ConstraintId::new());
    assert!(r.validate(&[]).unwrap_err().contains("missing constraint"));
    r.skins[0].bones.insert(BoneId::new());
    assert!(r.validate(&[]).unwrap_err().contains("missing bone"));
    Ok(())
}
