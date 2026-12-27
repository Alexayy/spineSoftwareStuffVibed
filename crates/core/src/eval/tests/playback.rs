use super::*;

fn moving() -> (Rig, ClipId, ClipId) {
    let mut r = rig();
    let arm = r.bones[1].id;
    let leg = r.bones[2].id;
    let mut walk = Clip::new("walk", 100);
    walk.tracks.push(numeric(arm, Channel::Rotation, 30., 30.));
    walk.tracks.push(numeric(leg, Channel::Rotation, 0., 100.));
    let mut wave = Clip::new("wave", 100);
    wave.tracks.push(numeric(arm, Channel::Rotation, 90., 90.));
    for (c, keys) in [
        (&mut walk, [(0, "left"), (25, "right"), (100, "end")]),
        (&mut wave, [(10, "a"), (25, "b"), (65, "c")]),
    ] {
        for (tick, name) in keys {
            c.events.push(Event {
                audio: None,
                id: KeyId::new(),
                tick,
                name: name.into(),
            })
        }
    }
    let ids = (walk.id, wave.id);
    r.clips = vec![walk, wave];
    r.validate(&[]).unwrap();
    (r, ids.0, ids.1)
}

#[test]
fn track_mask_fade_to_lower_hold_resume_and_invalid_mask() {
    let (r, a, b) = moving();
    let (arm, leg) = (r.bones[1].id, r.bones[2].id);
    let mut p = Player::new(Arc::new(r));
    p.play(0, b, false, 0).unwrap();
    p.play(1, a, true, 0).unwrap();
    p.set_mask(1, Some(&[leg]), true).unwrap();
    assert!(p.set_mask(1, Some(&[BoneId::new()]), false).is_err());
    p.advance(30).unwrap();
    close(p.pose().unwrap().locals[&arm].rotation, 90.);
    close(p.pose().unwrap().locals[&leg].rotation, 30.);
    p.stop(1, StopMode::Hold).unwrap();
    p.advance(15).unwrap();
    assert_eq!(p.time(1), Some(30));
    p.resume(1).unwrap();
    p.set_mask(1, None, false).unwrap();
    p.stop(1, StopMode::Fade(20)).unwrap();
    p.advance(10).unwrap();
    close(p.pose().unwrap().locals[&arm].rotation, 60.);
    close(p.pose().unwrap().locals[&leg].rotation, 20.);
    p.advance(10).unwrap();
    assert_eq!(p.current(1), None);
    close(p.pose().unwrap().locals[&arm].rotation, 90.);
    p.stop(0, StopMode::Clear).unwrap();
    close(p.pose().unwrap().locals[&arm].rotation, 0.);
}

#[test]
fn transitions_are_directional_preserve_lower_tracks_and_interrupt_without_jumps() {
    let (r, a, b) = moving();
    let (arm, leg) = (r.bones[1].id, r.bones[2].id);
    let mut p = Player::new(Arc::new(r));
    p.set_default_transition(Transition::linear(20)).unwrap();
    p.set_transition(
        a,
        b,
        Some(Transition {
            hold_previous: true,
            duration: 100,
            ..Default::default()
        }),
    )
    .unwrap();
    p.play_with(0, a, PlayOptions::default()).unwrap();
    p.advance(30).unwrap();
    p.play_with(0, b, PlayOptions::default()).unwrap();
    p.advance(50).unwrap();
    close(p.pose().unwrap().locals[&arm].rotation, 60.);
    close(p.pose().unwrap().locals[&leg].rotation, 80.);
    assert_eq!(
        p.held_targets(0).unwrap(),
        [Target::Bone {
            bone: leg,
            channel: Channel::Rotation
        }]
    );
    let prev = p.pose().unwrap();
    p.play_with(0, a, PlayOptions::default()).unwrap();
    assert_eq!(p.pose().unwrap(), prev);
    p.advance(10).unwrap();
    close(p.pose().unwrap().locals[&arm].rotation, 45.);
    p.play(0, a, false, 0).unwrap();
    close(p.pose().unwrap().locals[&arm].rotation, 30.);
    p.play_with(0, b, PlayOptions::default()).unwrap();
    p.advance(150).unwrap();
    close(p.pose().unwrap().locals[&leg].rotation, 100.);
    p.release_held(0).unwrap();
    close(p.pose().unwrap().locals[&leg].rotation, 0.);
}

#[test]
fn clipped_range_queue_speed_and_lifecycle_are_delta_invariant() {
    use NotificationKind::*;
    let (r, a, b) = moving();
    let mut p = Player::new(Arc::new(r));
    p.play_with(
        7,
        a,
        PlayOptions {
            start: 25,
            end: Some(60),
            looping: true,
            ..Default::default()
        },
    )
    .unwrap();
    p.set_speed(7, 0.375).unwrap();
    p.enqueue(7, b, false, 5, 50).unwrap();
    p.enqueue(7, a, true, 10, 0).unwrap();
    let mut q = p.clone();
    p.advance(800).unwrap();
    for _ in 0..800 {
        q.advance(1).unwrap();
    }
    let events = p.drain_notifications();
    assert_eq!(events, q.drain_notifications());
    assert_eq!(p.pose().unwrap(), q.pose().unwrap());
    assert!(
        events
            .windows(2)
            .all(|w| w[1].sequence == w[0].sequence + 1)
    );
    assert_eq!(events[0].kind, Started);
    assert!(matches!(events[1].kind, Authored(_)));
    assert_eq!(events[1].tick, 25);
    assert_eq!(events[2].kind, Finished);
    assert_eq!(events[2].tick, 60);
    assert_eq!(events.iter().filter(|e| e.kind == LoopCompleted).count(), 1);
    assert_eq!(events.iter().filter(|e| e.kind == Removed).count(), 2);
    assert_eq!(p.time(7), Some(50));
    p.seek(7, 0).unwrap();
    assert!(p.seek(7, -1).is_err());
    assert!(p.drain_notifications().is_empty());
}

#[test]
fn fade_outgoing_threshold_and_interruption_order() {
    use NotificationKind::*;
    let (r, a, b) = moving();
    let mut p = Player::new(Arc::new(r));
    p.play(1, b, true, 0).unwrap();
    p.play_with(
        1,
        a,
        PlayOptions {
            transition: Some(Transition {
                duration: 100,
                outgoing_events_until: 0.25,
                ..Default::default()
            }),
            ..Default::default()
        },
    )
    .unwrap();
    p.advance(100).unwrap();
    let events = p.drain_notifications();
    assert_eq!(events[1].kind, Interrupted);
    assert_eq!(events[2].kind, Started);
    assert_eq!(
        events
            .iter()
            .filter(|n| n.clip == b && matches!(n.kind, Authored(_)))
            .map(|n| n.tick)
            .collect::<Vec<_>>(),
        [10, 25]
    );
    assert_eq!(
        events
            .iter()
            .filter(|n| n.clip == b && n.kind == Removed)
            .count(),
        1
    );
    p.advance(1).unwrap();
    assert!(p.drain_notifications().is_empty());
}

#[test]
fn timed_sequence_resets_per_key_and_discrete_transition_uses_threshold() {
    let mut r = rig();
    let s = slot("slides", r.bones[0].id);
    let assets = [asset(), asset(), asset()];
    let attachment_id = s.attachment.unwrap();
    r.attachments.push(attachment(
        &s,
        Shape::Sequence {
            assets: assets.iter().map(|a| a.id).collect(),
            width: 8.,
            height: 4.,
        },
    ));
    r.slots.push(s);
    let target = Target::Sequence {
        attachment: attachment_id,
    };
    let mut c = Clip::new("animated", 100);
    let mut d = Clip::new("still", 100);
    let timed = Value::Sequence(SequencePlayback {
        ticks_per_frame: 10,
        start: 0,
        mode: SequenceMode::Loop,
    });
    c.tracks
        .push(track(target, vec![key(5, timed.clone()), key(50, timed)]));
    d.tracks.push(track(target, vec![key(0, Value::Index(2))]));
    let (a, b) = (c.id, d.id);
    r.clips = vec![c, d];
    r.validate(&assets).unwrap();
    for (t, i) in [(0, 0), (15, 1), (25, 2), (50, 0), (70, 2)] {
        assert_eq!(
            r.sample(Some(a), t, None).unwrap().draws[0].asset,
            assets[i].id
        );
    }
    let mut p = Player::new(Arc::new(r));
    p.play(0, a, false, 0).unwrap();
    p.play_with(
        0,
        b,
        PlayOptions {
            transition: Some(Transition {
                duration: 100,
                attachment_threshold: 0.8,
                ..Default::default()
            }),
            ..Default::default()
        },
    )
    .unwrap();
    p.advance(51).unwrap();
    assert_eq!(p.pose().unwrap().draws[0].asset, assets[0].id);
    p.advance(29).unwrap();
    assert_eq!(p.pose().unwrap().draws[0].asset, assets[2].id);
}

#[test]
fn reverse_crossings_are_opt_in_stable_and_loop_aware() -> Result<()> {
    use NotificationKind::*;
    let (mut r, a, _) = moving();
    let mut tied = r.clips[0].events[1].clone();
    tied.id = KeyId::new();
    tied.name = "tied".into();
    r.clips[0].events.insert(2, tied);
    r.validate(&[])?;
    let mut p = Player::new(Arc::new(r));
    let mut options = PlayOptions {
        looping: true,
        direction: Direction::Reverse,
        ..Default::default()
    };
    p.play_with(1, a, options)?;
    assert_eq!(p.direction(1), Some(Direction::Reverse));
    assert_eq!(p.time(1), Some(100));
    p.advance(250)?;
    assert_eq!(p.time(1), Some(50));
    assert_eq!(
        p.drain_notifications()
            .into_iter()
            .map(|n| n.kind)
            .collect::<Vec<_>>(),
        [Started, LoopCompleted, LoopCompleted]
    );
    options.direction = Direction::ReverseWithEvents;
    p.play_with(1, a, options)?;
    let mut split = p.clone();
    p.advance(200)?;
    for _ in 0..200 {
        split.advance(1)?
    }
    let events = p.drain_notifications();
    assert_eq!(events, split.drain_notifications());
    assert_eq!(p.time(1), Some(100));
    let names = events
        .iter()
        .filter_map(|n| match &n.kind {
            Authored(e) => Some(e.name.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            "end", "right", "tied", "left", "end", "right", "tied", "left", "end"
        ]
    );
    p.advance(0)?;
    p.seek_relative(1, i64::MIN)?;
    assert_eq!(p.time(1), Some(0));
    p.seek_relative(1, i64::MAX)?;
    assert_eq!(p.time(1), Some(100));
    assert!(p.drain_notifications().is_empty());
    Ok(())
}

#[test]
fn reverse_ranges_advance_through_delays_fades_and_zero_duration() -> Result<()> {
    use NotificationKind::*;
    let (r, a, b) = moving();
    let mut p = Player::new(Arc::new(r));
    let range = PlayOptions {
        looping: true,
        direction: Direction::ReverseWithEvents,
        start: 25,
        end: Some(75),
        transition: None,
    };
    p.play_with(5, a, range)?;
    p.enqueue_with(
        5,
        b,
        8,
        PlayOptions {
            start: 65,
            end: Some(65),
            ..range
        },
    )?;
    p.enqueue_with(
        5,
        b,
        7,
        PlayOptions {
            looping: false,
            transition: Some(Transition::linear(30)),
            ..range
        },
    )?;
    p.set_speed(5, 1.125)?;
    let mut split = p.clone();
    p.advance(120)?;
    for _ in 0..120 {
        split.advance(1)?
    }
    let events = p.drain_notifications();
    assert_eq!(events, split.drain_notifications());
    assert_eq!(
        events
            .iter()
            .filter(|n| n.kind == Finished)
            .map(|n| n.tick)
            .collect::<Vec<_>>(),
        [25, 65, 25]
    );
    assert_eq!(
        events
            .iter()
            .filter(|n| matches!(n.kind, Authored(_)))
            .map(|n| n.tick)
            .collect::<Vec<_>>(),
        [25, 65, 65, 25]
    );
    assert_eq!(p.time(5), Some(25));
    assert!(p.seek(5, 24).is_err());
    p.advance(1000)?;
    assert!(p.drain_notifications().is_empty());
    assert_eq!(p.pose()?, p.rig().sample(Some(b), 25, None)?);
    Ok(())
}

#[test]
fn reverse_outgoing_crossings_obey_the_elapsed_threshold() -> Result<()> {
    let (r, a, b) = moving();
    let mut p = Player::new(Arc::new(r));
    p.play_with(
        0,
        b,
        PlayOptions {
            direction: Direction::ReverseWithEvents,
            ..Default::default()
        },
    )?;
    p.play_with(
        0,
        a,
        PlayOptions {
            transition: Some(Transition {
                duration: 100,
                outgoing_events_until: 0.35,
                ..Default::default()
            }),
            ..Default::default()
        },
    )?;
    p.advance(100)?;
    assert_eq!(
        p.drain_events()
            .into_iter()
            .filter(|e| e.clip == b)
            .map(|e| e.event.tick)
            .collect::<Vec<_>>(),
        [65]
    );
    Ok(())
}

#[test]
fn plans_validate_and_resolve_pair_rules_and_entry_overrides() -> Result<()> {
    let (r, a, b) = moving();
    let arm = r.bones[1].id;
    let rig = Arc::new(r);
    let mut plan = PlaybackPlan::new(rig.id);
    plan.default_transition = Transition::linear(100);
    let pair = ClipTransition {
        from: a,
        to: b,
        rule: Transition::linear(50),
    };
    plan.transitions.push(pair);
    plan.tracks.insert(
        0,
        TrackPlan {
            speed: 1.,
            alpha: 1.,
            additive: false,
            mask: None,
            entries: [a, b, a]
                .map(|clip| PlayEntry {
                    clip,
                    options: PlayOptions::default(),
                    delay: 0,
                })
                .into(),
        },
    );
    let mut player = plan.instantiate(rig.clone())?;
    player.advance(125)?;
    close(player.pose()?.locals[&arm].rotation, 60.);
    player.advance(100)?;
    close(player.pose()?.locals[&arm].rotation, 75.);
    plan.tracks.get_mut(&0).unwrap().entries[1]
        .options
        .transition = Some(Transition::linear(25));
    let mut player = plan.instantiate(rig.clone())?;
    player.advance(125)?;
    close(player.pose()?.locals[&arm].rotation, 90.);
    plan.transitions.push(pair);
    assert!(plan.instantiate(rig.clone()).is_err());
    plan.transitions[1].to = ClipId::new();
    assert!(plan.instantiate(rig).is_err());
    Ok(())
}
