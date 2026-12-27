use super::*;
mod benchmark;
mod physics;
mod playback;
mod skins;
mod solvers;
mod weighted_points;

fn bone(name: &str, parent: Option<BoneId>, x: f64) -> Bone {
    Bone {
        id: BoneId::new(),
        name: name.into(),
        parent,
        rest: Transform {
            x,
            ..Default::default()
        },
        length: 4.,
        inherit: Inherit::Full,
        role: None,
    }
}
fn rig() -> Rig {
    let root = bone("root", None, 0.);
    let child = bone("joint", Some(root.id), 3.);
    let target = bone("target", Some(root.id), 6.);
    Rig {
        name: "Test".into(),
        bones: vec![root, child, target],
        ..Default::default()
    }
}
fn slot(name: &str, bone: BoneId) -> Slot {
    Slot {
        dark: [0.; 4],
        id: SlotId::new(),
        name: name.into(),
        bone,
        attachment: Some(AttachmentId::new()),
        color: WHITE,
        blend: Blend::Normal,
    }
}
fn attachment(slot: &Slot, shape: Shape) -> Attachment {
    Attachment {
        id: slot.attachment.unwrap(),
        name: slot.name.clone(),
        slot: slot.id,
        transform: Transform::default(),
        shape,
    }
}
fn asset() -> Asset {
    Asset {
        id: AssetId::new(),
        name: "solid".into(),
        width: 1,
        height: 1,
        pixels: Arc::new(vec![255; 4]),
    }
}
fn key(tick: i64, value: Value) -> Key {
    Key {
        automatic: Default::default(),
        components: Default::default(),
        id: KeyId::new(),
        tick,
        value,
        curve: Curve::Linear,
    }
}
fn track(target: Target, keys: Vec<Key>) -> Track {
    Track {
        id: TrackId::new(),
        target,
        keys,
    }
}
fn numeric(bone: BoneId, channel: Channel, x: f64, y: f64) -> Track {
    track(
        Target::Bone { bone, channel },
        vec![key(0, Value::Scalar(x)), key(100, Value::Scalar(y))],
    )
}
fn constraint(name: &str, solver: Solver) -> Constraint {
    Constraint {
        id: ConstraintId::new(),
        name: name.to_owned(),
        mix: 1.,
        solver,
    }
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-8, "{a} != {b}");
}

#[test]
fn unwrapped_rotation_before_after_and_subframe_bezier() {
    let mut r = rig();
    let id = r.bones[0].id;
    let mut c = Clip::new("spin", 200);
    let mut t = numeric(id, Channel::Rotation, 0., 720.);
    t.keys[0].tick = 4;
    assert_eq!(t.sample(3), None);
    assert_eq!(t.sample(52), Some(Value::Scalar(360.)));
    t.keys[0].curve = Curve::Step;
    assert_eq!(t.sample(99), Some(Value::Scalar(0.)));
    assert_eq!(t.sample(100), Some(Value::Scalar(720.)));
    // Bx(s) = s^3. At x = 1/8, s = 1/2 and By(s) = 1/2.
    t.keys[0].curve = Curve::Bezier {
        outgoing: [0., 0.],
        incoming: [0., 1.],
    };
    c.tracks.push(t);
    let cid = c.id;
    close(c.sample(id, Channel::Rotation, 16).unwrap(), 360.);
    r.clips.push(c);
    r.validate(&[]).unwrap();
    let pose = r.sample(Some(cid), 180, None).unwrap();
    assert_eq!(pose.locals[&id].rotation, 720.);
    assert_eq!(r.bones[0].rest.rotation, 0.);
    close(pose.world[&r.bones[1].id].x, 3.);
    assert!(r.sample(Some(cid), -1, None).is_err());
}

#[test]
fn inheritance_is_invertible_for_reparenting() {
    let p = Transform {
        x: 1.,
        y: -2.,
        rotation: 80.,
        scale_x: -1.2,
        scale_y: 0.7,
        shear_y: 27.,
        ..Default::default()
    }
    .matrix();
    let t = Transform {
        x: 3.,
        y: -4.,
        rotation: -18.,
        scale_x: -2.,
        ..Default::default()
    };
    for mode in [
        Inherit::Full,
        Inherit::Translation,
        Inherit::NoRotation,
        Inherit::NoScale,
        Inherit::NoReflection,
    ] {
        let world = p.compose(t, mode);
        let back = p.to_local(world, mode).unwrap().matrix();
        assert_eq!(p.point([3., -4.]), [world.x, world.y]);
        for pt in [[1., 0.], [0., 1.], [0., 0.]] {
            let [x, y] = t.matrix().point(pt);
            let [u, v] = back.point(pt);
            close(x, u);
            close(y, v);
        }
        if mode == Inherit::NoReflection || mode == Inherit::Translation {
            assert!(world.determinant() < 0.);
        }
        if mode == Inherit::NoScale {
            close(world.determinant(), 2.);
        }
        if mode == Inherit::NoRotation {
            let w = p.compose(Transform::default(), mode);
            close(w.b, 0.);
        }
    }
}

#[test]
fn attachment_order_null_key_clipping_and_sequence_frames() {
    let mut r = rig();
    let bone = r.bones[0].id;
    let assets = [asset(), asset()];
    let a = assets[0].id;
    let b = assets[1].id;
    let mask = slot("mask", bone);
    let sleeve = slot("sleeve", bone);
    let face = slot("face", bone);
    let eye = slot("eye", bone);
    let points = vec![[0., 0.], [4., 0.], [2., 2.], [4., 4.], [0., 4.]];
    let rect = || Shape::Region {
        asset: a,
        width: 2.,
        height: 2.,
    };
    r.attachments = vec![
        attachment(
            &mask,
            Shape::Clip {
                weights: Vec::new(),
                points: points.clone(),
                end: Some(face.id),
            },
        ),
        attachment(&sleeve, rect()),
        attachment(&face, rect()),
        attachment(
            &eye,
            Shape::Sequence {
                assets: vec![a, b],
                width: 2.,
                height: 2.,
            },
        ),
    ];
    let mut clip = Clip::new("blink", 10);
    let id = clip.id;
    clip.tracks.push(track(
        Target::Attachment { slot: face.id },
        vec![key(5, Value::Attachment(None))],
    ));
    clip.tracks.push(track(
        Target::Sequence {
            attachment: eye.attachment.unwrap(),
        },
        vec![key(5, Value::Index(1))],
    ));
    clip.tracks.push(track(
        Target::Order,
        vec![key(
            8,
            Value::Order(vec![eye.id, mask.id, sleeve.id, face.id]),
        )],
    ));
    r.clips.push(clip);
    r.slots = vec![mask, sleeve, face, eye];
    r.validate(&assets).unwrap();
    let before = r.sample(Some(id), 4, None).unwrap();
    assert_eq!(before.draws.len(), 3);
    assert_eq!(before.draws[1].clips, vec![points]);
    let after = r.sample(Some(id), 5, None).unwrap();
    assert_eq!(after.draws.len(), 2);
    assert_eq!(after.draws[1].asset, b);
    assert!(after.draws[1].clips.is_empty());
    let last = r.sample(Some(id), 8, None).unwrap();
    assert_eq!(last.draws[0].asset, b);
    assert_eq!(last.draws[1].asset, a);
    assert_eq!(
        last.draws[1].vertices,
        vec![[-1., 1.], [1., 1.], [1., -1.], [-1., -1.]]
    );
}

#[test]
fn weighted_linked_deform_uses_bind_inverse_and_skin_texture() {
    let mut r = rig();
    let root = r.bones[0].id;
    let joint = r.bones[1].id;
    r.bones[1].rest.scale_x = -2.;
    r.bones[1].rest.shear_x = 20.;
    let assets = [asset(), asset()];
    let cloth = slot("cloth", root);
    let src = cloth.attachment.unwrap();
    let vertices = [[0., 0.], [1., 0.], [0., 1.]]
        .into_iter()
        .map(|p| Vertex {
            id: VertexId::new(),
            position: p,
            uv: p,
            weights: BTreeMap::from([(root, 0.5), (joint, 0.5)]),
        })
        .collect();
    let mesh = attachment(
        &cloth,
        Shape::Mesh {
            asset: assets[0].id,
            vertices,
            indices: vec![0, 1, 2],
        },
    );
    let dst = AttachmentId::new();
    let alt = Attachment {
        id: dst,
        name: "alt".into(),
        slot: cloth.id,
        transform: Transform::default(),
        shape: Shape::Linked {
            asset: assets[1].id,
            source: src,
            share_deform: true,
        },
    };
    let skin = SkinId::new();
    r.skins.push(Skin {
        bones: Default::default(),
        constraints: Default::default(),
        id: skin,
        name: "winter".into(),
        mappings: BTreeMap::from([(src, dst)]),
    });
    r.slots.push(cloth);
    r.attachments = vec![mesh, alt];
    let mut c = Clip::new("bend", 100);
    c.tracks.push(numeric(joint, Channel::X, 0., 8.));
    c.tracks.push(track(
        Target::Deform { attachment: src },
        vec![
            key(0, Value::Deform(vec![[0., 0.]; 3])),
            key(100, Value::Deform(vec![[2., 4.]; 3])),
        ],
    ));
    let cid = c.id;
    r.clips.push(c);
    r.validate(&assets).unwrap();
    let at_bind = r.sample(None, 0, None).unwrap();
    close(at_bind.draws[0].vertices[1][0], 1.);
    let pose = r.sample(Some(cid), 50, Some(skin)).unwrap();
    assert_eq!(pose.draws[0].asset, assets[1].id);
    close(pose.draws[0].vertices[1][0], 4.);
    close(pose.draws[0].vertices[1][1], 2.);
    let Shape::Mesh {
        indices, vertices, ..
    } = &mut r.attachments[0].shape
    else {
        unreachable!()
    };
    indices[2] = 3;
    vertices[0].weights.insert(root, 0.3);
    assert!(r.validate(&assets).is_err());
    let Shape::Mesh { vertices, .. } = &mut r.attachments[0].shape else {
        unreachable!()
    };
    vertices[0].weights.insert(root, 0.5);
    assert!(r.validate(&assets).is_err());
}

#[test]
fn reject_invalid_graph_curve_target_and_infinite_input() {
    let mut r = rig();
    let b = r.bones[1].id;
    r.bones[1].parent = Some(r.bones[2].id);
    r.bones[2].parent = Some(b);
    assert!(r.validate(&[]).unwrap_err().contains("GRAPH_CYCLE"));
    r.bones[1].parent = Some(r.bones[0].id);
    r.bones[2].rest.shear_x = f64::INFINITY;
    assert!(r.validate(&[]).is_err());
    r.bones[2].rest.shear_x = 0.;
    let mut clip = Clip::new("anim", 100);
    clip.tracks.push(numeric(b, Channel::ScaleX, 1., 2.));
    r.clips.push(clip);
    let change = |r: &mut Rig, tick, curve, value| {
        let k = &mut r.clips[0].tracks[0].keys[1];
        k.tick = tick;
        k.curve = curve;
        k.value = value;
    };
    change(&mut r, 0, Curve::Linear, Value::Scalar(1.));
    assert!(r.validate(&[]).is_err());
    change(
        &mut r,
        100,
        Curve::Bezier {
            outgoing: [0.7, 0.],
            incoming: [0.5, 1.],
        },
        Value::Scalar(1.),
    );
    assert!(r.validate(&[]).is_err());
    change(&mut r, 100, Curve::Step, Value::Color(WHITE));
    assert!(r.validate(&[]).is_err());
}

#[test]
fn copy_driver_order_and_control_override() {
    let mut r = rig();
    let source = r.bones[1].id;
    let dest = r.bones[2].id;
    let mut clip = Clip::new("driver", 100);
    clip.tracks.push(numeric(dest, Channel::Y, 0., 10.));
    let id = clip.id;
    r.clips.push(clip);
    let copy = constraint(
        "copy",
        Solver::Copy {
            bone: dest,
            target: source,
            channel: Channel::Y,
            offset: 2.,
        },
    );
    let driver = constraint(
        "pose",
        Solver::Driver {
            source,
            channel: Channel::X,
            min: 6.,
            max: 0.,
            clip: id,
        },
    );
    r.constraints = vec![copy, driver];
    r.validate(&[]).unwrap();
    assert_eq!(r.sample(None, 0, None).unwrap().locals[&dest].y, 5.);
    let mut player = Player::new(Arc::new(r.clone()));
    player
        .set_control(
            source,
            Transform {
                x: 12.,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(player.pose().unwrap().world[&dest].y, 0.);
    r.constraints.swap(0, 1);
    assert_eq!(r.sample(None, 0, None).unwrap().locals[&dest].y, 2.);
    r.clips[0].tracks.push(numeric(source, Channel::X, 0., 1.));
    assert!(r.validate(&[]).unwrap_err().contains("GRAPH_CYCLE"));
}

#[test]
fn aim_recomputes_grandchildren_and_supports_animated_mix() {
    let mut r = rig();
    let bone = r.bones[1].id;
    let target = r.bones[2].id;
    r.bones[2].rest.x = 3.;
    r.bones[2].rest.y = 4.;
    let tip = super::tests::bone("tip", Some(bone), 4.);
    let id = tip.id;
    r.bones.push(tip);
    let ik = constraint(
        "aim",
        Solver::Ik {
            bone,
            target,
            child: None,
            bend_positive: false,
        },
    );
    let mut c = Clip::new("enable", 100);
    let clip = c.id;
    c.tracks.push(track(
        Target::Mix { constraint: ik.id },
        vec![key(0, Value::Scalar(0.)), key(100, Value::Scalar(1.))],
    ));
    r.clips.push(c);
    r.constraints.push(ik);
    r.validate(&[]).unwrap();
    close(r.sample(Some(clip), 0, None).unwrap().world[&id].x, 7.);
    close(
        r.sample(Some(clip), 50, None).unwrap().locals[&bone].rotation,
        45.,
    );
    close(r.sample(Some(clip), 100, None).unwrap().world[&id].y, 4.);
    r.bones[2].parent = Some(id);
    assert!(r.validate(&[]).unwrap_err().contains("GRAPH_CYCLE"));
}

#[test]
fn follow_resolves_deform_and_passes_through_when_hidden() {
    let mut r = rig();
    let root = r.bones[0].id;
    let bone = r.bones[1].id;
    let s = slot("guide", root);
    let path = s.attachment.unwrap();
    let points = vec![[0., 0.], [0., 1.], [0., 2.], [0., 8.]];
    r.attachments.push(attachment(
        &s,
        Shape::Path {
            weights: Vec::new(),
            points,
            closed: false,
        },
    ));
    let mut c = Clip::new("enable", 100);
    let clip = c.id;
    c.tracks.push(track(
        Target::Attachment { slot: s.id },
        vec![key(100, Value::Attachment(None))],
    ));
    c.tracks.push(track(
        Target::Deform { attachment: path },
        vec![key(0, Value::Deform(vec![[2., 1.]; 4]))],
    ));
    r.slots.push(s);
    r.clips.push(c);
    r.constraints.push(constraint(
        "guide",
        Solver::Follow {
            bone,
            path,
            position: 0.5,
            rotate: true,
        },
    ));
    r.validate(&[]).unwrap();
    let pose = r.sample(Some(clip), 0, None).unwrap();
    close(pose.locals[&bone].rotation, 90.);
    close(pose.world[&bone].x, 2.);
    close(pose.world[&bone].y, 5.);
    close(r.sample(Some(clip), 100, None).unwrap().world[&bone].x, 3.);
}

#[test]
fn looping_event_boundaries_are_stable_and_atomic() {
    let mut r = rig();
    let mut c = Clip::new("events", 100);
    let clip = c.id;
    for (tick, name) in [(0, "start"), (50, "a"), (50, "b"), (100, "end")] {
        c.events.push(Event {
            audio: None,
            id: KeyId::new(),
            tick,
            name: name.into(),
        });
    }
    r.clips.push(c);
    r.validate(&[]).unwrap();
    let mut player = Player::new(Arc::new(r));
    player.play(0, clip, true, 0).unwrap();
    player.advance(250).unwrap();
    let events = player.drain_events();
    let names = events
        .iter()
        .map(|e| e.event.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            "start", "a", "b", "end", "start", "a", "b", "end", "start", "a", "b"
        ]
    );
    assert_eq!(player.time(0), Some(50));
    player.advance(0).unwrap();
    player.seek(0, 0).unwrap();
    player.pose().unwrap();
    assert!(player.drain_events().is_empty());
    assert!(player.advance(i64::MAX).is_err());
    assert_eq!(player.time(0), Some(0));
    assert!(player.drain_events().is_empty());
}

#[test]
fn independent_instances_queue_crossfade_sparse_additive_layers() {
    let mut r = rig();
    let a = r.bones[1].id;
    let b = r.bones[2].id;
    let mut base = Clip::new("base", 100);
    base.tracks.push(numeric(a, Channel::X, 0., 10.));
    base.tracks.push(numeric(b, Channel::Y, 10., 10.));
    let mut wave = Clip::new("wave", 100);
    wave.tracks.push(numeric(a, Channel::X, 20., 20.));
    let (first, second) = (base.id, wave.id);
    r.clips = vec![base, wave];
    r.validate(&[]).unwrap();
    let r = Arc::new(r);
    let mut p = Player::new(r.clone());
    let mut q = Player::new(r.clone());
    p.play(0, first, true, 0).unwrap();
    p.enqueue(0, second, false, 10, 40).unwrap();
    p.advance(130).unwrap();
    let pose = p.pose().unwrap();
    close(pose.locals[&a].x, 18.);
    close(pose.locals[&b].y, 5.);
    assert_eq!(p.time(0), Some(20));
    q.play(0, first, true, 0).unwrap();
    q.play(1, second, true, 0).unwrap();
    q.configure(1, 0.25, true).unwrap();
    q.advance(50).unwrap();
    close(q.pose().unwrap().locals[&a].x, 13.);
    close(q.pose().unwrap().locals[&b].y, 10.);
    assert_eq!(pose, p.pose().unwrap());
    q.configure(1, 0.25, false).unwrap();
    close(q.pose().unwrap().locals[&a].x, 11.75);
    p.advance(40).unwrap();
    close(p.pose().unwrap().locals[&b].y, 0.);
}

#[test]
fn static_zero_duration_and_simulation_reset() {
    let mut r = rig();
    let bone = r.bones[1].id;
    r.constraints.push(constraint(
        "pendulum",
        Solver::Spring {
            bone,
            stiffness: 30.,
            damping: 6.,
            force: 100.,
        },
    ));
    let still = Clip::new("hold", 0);
    let clip = Clip::new("wind", 240_000);
    let (id1, id2) = (still.id, clip.id);
    r.clips = vec![still, clip];
    r.validate(&[]).unwrap();
    let shared = Arc::new(r);
    let mut a = Player::new(shared.clone());
    let mut b = Player::new(shared);
    a.play(0, id1, true, 0).unwrap();
    a.advance(i64::MAX).unwrap();
    assert_eq!(a.time(0), Some(0));
    a.enqueue(0, id2, true, 0, 0).unwrap();
    b.play(0, id2, true, 0).unwrap();
    for _ in 0..30 {
        a.advance(FRAME).unwrap();
    }
    for _ in 0..60 {
        b.advance(FRAME / 2).unwrap();
    }
    assert_eq!(a.pose().unwrap(), b.pose().unwrap());
    assert_ne!(a.pose().unwrap().locals[&bone].rotation, 0.);
    a.seek(0, 0).unwrap();
    close(a.pose().unwrap().locals[&bone].rotation, 0.);
}

#[test]
fn picking_respects_draw_order_alpha_masks_and_hits() {
    let mut r = rig();
    let bone = r.bones[0].id;
    let mut assets = [asset(), asset()];
    assets[1].width = 2;
    assets[1].pixels = Arc::new(vec![0, 0, 0, 0, 255, 255, 255, 255]);
    let back = slot("back", bone);
    let front = slot("front", bone);
    let mask = slot("mask", bone);
    let hit = slot("hit", bone);
    let shape = |i: usize| Shape::Region {
        asset: assets[i].id,
        width: 2.,
        height: 2.,
    };
    let points = vec![[-1., -1.], [1., -1.], [1., 0.], [-1., 0.]];
    r.attachments = vec![
        attachment(&back, shape(0)),
        attachment(
            &mask,
            Shape::Clip {
                weights: Vec::new(),
                points: points.clone(),
                end: None,
            },
        ),
        attachment(&front, shape(1)),
        attachment(
            &hit,
            Shape::Hit {
                points,
                weights: Vec::new(),
            },
        ),
    ];
    let hit_id = hit.attachment.unwrap();
    r.slots = vec![back, mask, front, hit];
    r.validate(&assets).unwrap();
    let pose = r.sample(None, 0, None).unwrap();
    assert_eq!(pose.bounds(), Some([[-1., -1.], [1., 1.]]));
    assert_eq!(
        pose.pick([-0.25, -0.5], &assets).unwrap().asset,
        assets[0].id
    );
    assert_eq!(
        pose.pick([0.25, -0.5], &assets).unwrap().asset,
        assets[1].id
    );
    assert_eq!(pose.pick([0.25, 0.5], &assets).unwrap().asset, assets[0].id);
    assert!(pose.pick([1.1, 0.], &assets).is_none());
    assert_eq!(r.hits(&pose, [0., -0.5]), vec![hit_id]);
    assert!(r.hits(&pose, [0., 0.5]).is_empty());
}

#[test]
fn mask_end_cannot_precede_its_slot_in_setup_or_keyed_order() {
    let mut r = rig();
    let root = r.bones[0].id;
    let mask = slot("mask", root);
    let mut end = slot("end", root);
    end.attachment = None;
    r.attachments.push(attachment(
        &mask,
        Shape::Clip {
            weights: Vec::new(),
            points: vec![[0., 0.], [1., 0.], [1., 1.]],
            end: Some(end.id),
        },
    ));
    let order = vec![end.id, mask.id];
    r.slots = vec![end, mask];
    assert!(r.validate(&[]).is_err());
    r.slots.reverse();
    r.validate(&[]).unwrap();
    let mut c = Clip::new("order", 10);
    c.tracks
        .push(track(Target::Order, vec![key(5, Value::Order(order))]));
    r.clips.push(c);
    assert!(r.validate(&[]).is_err());
}

#[test]
fn singular_inverse_is_rejected_when_ik_is_active() {
    let mut r = rig();
    r.bones[0].rest.scale_x = 0.;
    let solver = Solver::Ik {
        bone: r.bones[1].id,
        child: None,
        target: r.bones[2].id,
        bend_positive: false,
    };
    r.constraints.push(constraint("aim", solver));
    assert!(r.validate(&[]).unwrap_err().contains("SINGULAR_TRANSFORM"));
    r.constraints[0].mix = 0.;
    r.validate(&[]).unwrap();
}

#[test]
fn skin_precedence_preserves_playhead() {
    let mut r = rig();
    let s = slot("costume", r.bones[0].id);
    let base = s.attachment.unwrap();
    let assets = [asset(), asset(), asset()];
    let region = |asset| Shape::Region {
        asset,
        width: 1.,
        height: 1.,
    };
    r.attachments.push(attachment(&s, region(assets[0].id)));
    for (i, a) in assets.iter().enumerate().skip(1) {
        let target = AttachmentId::new();
        r.attachments.push(Attachment {
            id: target,
            name: format!("cloth {i}"),
            slot: s.id,
            shape: region(a.id),
            transform: Transform::default(),
        });
        r.skins.push(Skin {
            bones: Default::default(),
            constraints: Default::default(),
            id: SkinId::new(),
            name: format!("outfit {i}"),
            mappings: BTreeMap::from([(base, target)]),
        });
    }
    let (a, b) = (r.skins[0].id, r.skins[1].id);
    let c = Clip::new("hold", 100);
    let clip = c.id;
    r.clips.push(c);
    r.slots.push(s);
    r.validate(&assets).unwrap();
    let mut p = Player::new(Arc::new(r));
    p.play(0, clip, true, 0).unwrap();
    p.advance(8).unwrap();
    p.set_skins(&[a, b]).unwrap();
    assert_eq!(p.pose().unwrap().draws[0].asset, assets[2].id);
    p.set_skins(&[b, a]).unwrap();
    assert_eq!(p.pose().unwrap().draws[0].asset, assets[1].id);
    assert!(p.set_skin(Some(SkinId::new())).is_err());
    assert_eq!(p.time(0), Some(8));
    p.set_skin(None).unwrap();
    assert_eq!(p.pose().unwrap().draws[0].asset, assets[0].id);
}

#[test]
fn every_target_type_rejects_unknown_references_before_sampling() {
    let mut r = rig();
    for target in [
        Target::Bone {
            bone: BoneId::new(),
            channel: Channel::Rotation,
        },
        Target::Tint {
            slot: SlotId::new(),
        },
        Target::Attachment {
            slot: SlotId::new(),
        },
        Target::Deform {
            attachment: AttachmentId::new(),
        },
        Target::Mix {
            constraint: ConstraintId::new(),
        },
        Target::Sequence {
            attachment: AttachmentId::new(),
        },
    ] {
        let mut c = Clip::new("bad", 10);
        c.tracks.push(track(target, vec![key(0, Value::Index(1))]));
        r.clips = vec![c];
        assert!(r.validate(&[]).is_err());
    }
}
