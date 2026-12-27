use luma_core::*;
use luma_document::{
    Command, Document, blank,
    timeline::{Edit, all},
};

fn fixture() -> Result<Document> {
    let mut p = blank("Timing");
    let r = &mut p.rigs[0];
    let mut c = Clip::new("Line", 100);
    let mut t = Track {
        id: TrackId::new(),
        target: Target::Bone {
            bone: r.bones[0].id,
            channel: Channel::X,
        },
        keys: vec![],
    };
    for (tick, y) in [(0, 0.), (25, 1.), (50, 2.), (75, 1.), (100, 0.)] {
        t.keys.push(Key {
            automatic: Default::default(),
            components: Default::default(),
            id: KeyId::new(),
            tick,
            value: Value::Scalar(y),
            curve: Curve::Linear,
        });
    }
    c.tracks.push(t);
    c.events.push(Event {
        audio: None,
        id: KeyId::new(),
        name: "down".into(),
        tick: 66,
    });
    r.clips.push(c);
    Document::new(p, 0)
}
fn command(d: &Document, edit: Edit) -> Command {
    let r = &d.project().rigs[0];
    let c = &r.clips[0];
    Command::EditTimeline {
        rig: r.id,
        clip: c.id,
        keys: c.tracks[0].keys.iter().map(|k| k.id).collect(),
        edit,
    }
}
fn curve(d: &Document) -> &Track {
    &d.project().rigs[0].clips[0].tracks[0]
}
#[test]
fn retime_reverse_keeps_curves_and_history() -> Result<()> {
    let mut d = fixture()?;
    d.apply(
        0,
        &[command(
            &d,
            Edit::Curve {
                curve: Curve::Bezier {
                    outgoing: [0.1, 0.7],
                    incoming: [0.3, 1.],
                },
            },
        )],
        false,
    )?;
    let saved = d.project().clone();
    let old = curve(&d).clone();
    d.apply(
        1,
        &[command(
            &d,
            Edit::Retime {
                pivot: 50,
                scale: -1.,
                delta: 0,
                ripple: false,
                extend: false,
            },
        )],
        false,
    )?;
    for i in 0..=100 {
        assert!((sample(curve(&d), i) - sample(&old, 100 - i)).abs() < 1e-10);
    }
    d.undo(2)?;
    assert_eq!(d.project(), &saved);
    Ok(())
}
fn sample(t: &Track, i: i64) -> f64 {
    let Some(Value::Scalar(v)) = t.sample(i) else {
        panic!()
    };
    v
}
#[test]
fn split_cubic_cycle_matches_every_sample() -> Result<()> {
    let mut d = fixture()?;
    d.apply(0, &[command(&d, Edit::Smooth)], false)?;
    let old = curve(&d).clone();
    d.apply(1, &[command(&d, Edit::Cycle { delta: -13 })], false)?;
    for i in 0..=100 {
        let v = sample(curve(&d), i);
        assert!((0.0..=2.0).contains(&v));
        assert!((v - sample(&old, (i + 13) % 100)).abs() < 1e-9);
    }
    Ok(())
}
#[test]
fn cleanup_is_conservative_and_dry_run_preserves_clip() -> Result<()> {
    let mut d = fixture()?;
    let cmd = command(&d, Edit::Clean { tolerance: 1e-12 });
    let copy = d.apply(0, &[cmd], true)?;
    let c = &copy.rigs[0].clips[0];
    assert_eq!(c.tracks[0].keys.len(), 3);
    assert_eq!(c.events[0].tick, 66);
    assert_eq!(d.revision(), 0);
    for i in 0..=100 {
        assert!((sample(curve(&d), i) - sample(&c.tracks[0], i)).abs() <= 1e-12);
    }
    Ok(())
}
#[test]
fn ripple_moves_events_and_rejects_overlap_atomically() -> Result<()> {
    let mut d = fixture()?;
    let cmd = |d: &Document, delta, ripple| {
        let r = &d.project().rigs[0];
        let c = &r.clips[0];
        Command::EditTimeline {
            rig: r.id,
            clip: c.id,
            keys: vec![c.tracks[0].keys[2].id],
            edit: Edit::Retime {
                pivot: 0,
                delta,
                scale: 1.,
                extend: true,
                ripple,
            },
        }
    };
    for delta in [-51, 25, i64::MAX] {
        assert!(d.apply(0, &[cmd(&d, delta, false)], false).is_err());
        assert!(!d.dirty());
    }
    d.apply(0, &[cmd(&d, 25, true)], false)?;
    let c = &d.project().rigs[0].clips[0];
    assert_eq!(c.duration, 125);
    assert_eq!(
        all(c).map(|(_, t)| t).collect::<Vec<_>>(),
        vec![0, 25, 75, 100, 125, 91]
    );
    Ok(())
}

#[test]
fn retime_checks_mixed_selection_before_changing_tangents() -> Result<()> {
    let mut d = fixture()?;
    d.apply(0, &[command(&d, Edit::Smooth)], false)?;
    let rig = &d.project().rigs[0];
    let clip = &rig.clips[0];
    let key = clip.tracks[0].keys[1].id;
    let event = clip.events[0].id;
    let cmd = {
        let (rig, clip) = (rig.id, clip.id);
        move |keys| Command::EditTimeline {
            rig,
            clip,
            keys,
            edit: Edit::Retime {
                pivot: 0,
                delta: 5,
                scale: 1.,
                ripple: false,
                extend: false,
            },
        }
    };
    for keys in [vec![], vec![key, key], vec![event, KeyId::new()]] {
        assert!(d.apply(1, &[cmd(keys)], false).is_err());
    }
    let cmds = [cmd(vec![event, key])];
    let preview = d.apply(1, &cmds, true)?;
    assert_eq!(d.revision(), 1);
    let clip = &preview.rigs[0].clips[0];
    assert_eq!(clip.events[0].tick, 71);
    let keys = &clip.tracks[0].keys;
    assert_eq!(keys[1].tick, 30);
    assert_ne!(curve(&d).keys[0].curve, keys[0].curve);
    assert_eq!(curve(&d).keys[3], keys[3]);
    assert_eq!(preview, d.apply(1, &cmds, false)?);
    Ok(())
}

fn tint() -> Result<Document> {
    let mut p = fixture()?.project().clone();
    let r = &mut p.rigs[0];
    let slot = SlotId::new();
    r.slots.push(Slot {
        id: slot,
        bone: r.bones[0].id,
        name: "Color".into(),
        attachment: None,
        dark: [0.; 4],
        color: WHITE,
        blend: Blend::Normal,
    });
    let t = &mut r.clips[0].tracks[0];
    t.target = Target::Tint { slot };
    for k in &mut t.keys {
        let v = k.value.component(0).unwrap() / 2.;
        k.value = Value::Color([v, v, v, 1.]);
    }
    Document::new(p, 0)
}

#[test]
fn component_and_event_validation_checks_all_indices_and_ids() -> Result<()> {
    let mut project = tint()?.project().clone();
    let key = &mut project.rigs[0].clips[0].tracks[0].keys[0];
    key.automatic.extend([0, 2, 4]);
    assert!(
        project
            .validate()
            .unwrap_err()
            .contains("automatic tangent")
    );
    let key = &mut project.rigs[0].clips[0].tracks[0].keys[0];
    key.automatic.remove(&4);
    key.components
        .extend([(1, Curve::Linear), (5, Curve::Step)]);
    assert!(project.validate().unwrap_err().contains("curve component"));
    let key = &mut project.rigs[0].clips[0].tracks[0].keys[0];
    key.components.remove(&5);
    key.components.insert(
        0,
        Curve::Bezier {
            outgoing: [0.6, 1.],
            incoming: [0.4, 1.],
        },
    );
    assert!(project.validate().unwrap_err().contains("Bézier handles"));
    let clip = &mut project.rigs[0].clips[0];
    clip.tracks[0].keys[0].components.remove(&0);
    project.validate()?;
    let clip = &mut project.rigs[0].clips[0];
    clip.events[0].id = clip.tracks[0].keys[0].id;
    assert!(project.validate().unwrap_err().contains("event"));
    Ok(())
}

#[test]
fn independent_component_edit_auto_handles_and_undo() -> Result<()> {
    let mut d = tint()?;
    d.apply(
        0,
        &[
            command(&d, Edit::SmoothComponent { index: 0 }),
            command(
                &d,
                Edit::CurveComponent {
                    index: 1,
                    curve: Curve::Step,
                },
            ),
        ],
        false,
    )?;
    let k = &curve(&d).keys[0];
    let old = k.curve_for(0);
    assert!(k.automatic.contains(&0));
    assert!(matches!(old, Curve::Bezier { .. }));
    assert_eq!(curve(&d).sample_component(12, 1), Some(0.));
    assert_eq!(curve(&d).sample_component(12, 2), Some(0.24));
    for tick in 0..=100 {
        let value = curve(&d).sample(tick).unwrap();
        for index in 0..4 {
            assert_eq!(
                value.component(index),
                curve(&d).sample_component(tick, index)
            );
        }
    }
    let saved = d.project().clone();
    let mut cmd = command(
        &d,
        Edit::AdjustComponent {
            index: 0,
            multiply: 0.,
            add: 0.6,
        },
    );
    if let Command::EditTimeline { keys, .. } = &mut cmd {
        *keys = vec![curve(&d).keys[2].id];
    }
    d.apply(1, &[cmd], false)?;
    assert_ne!(curve(&d).keys[0].curve_for(0), old);
    assert_eq!(curve(&d).keys[0].curve_for(1), Curve::Step);
    d.apply(
        2,
        &[command(
            &d,
            Edit::CurveComponent {
                index: 0,
                curve: Curve::Linear,
            },
        )],
        false,
    )?;
    assert!(curve(&d).keys[0].automatic.is_empty());
    d.undo(3)?;
    d.undo(4)?;
    assert_eq!(d.project(), &saved);
    assert!(
        d.apply(5, &[command(&d, Edit::SmoothComponent { index: 4 })], false)
            .is_err()
    );
    assert_eq!(d.project(), &saved);
    Ok(())
}

#[test]
fn component_curves_survive_seam_reverse_and_project_roundtrip() -> Result<()> {
    let mut d = tint()?;
    d.apply(0, &[command(&d, Edit::SmoothComponent { index: 2 })], false)?;
    let old = curve(&d).clone();
    let path = std::env::temp_dir().join(format!("{}.rigproj", ProjectId::new()));
    luma_io::save(&path, d.project(), 1, false)?;
    let (loaded, revision) = luma_io::load(&path)?;
    std::fs::remove_file(path).map_err(|e| e.to_string())?;
    assert_eq!(revision, 1);
    assert_eq!(&loaded, d.project());
    d.apply(1, &[command(&d, Edit::Cycle { delta: -13 })], false)?;
    d.apply(
        2,
        &[command(
            &d,
            Edit::Retime {
                pivot: 50,
                scale: -1.,
                delta: 0,
                ripple: false,
                extend: false,
            },
        )],
        false,
    )?;
    for t in 0..=100 {
        for i in 0..4 {
            let expected = old.sample_component((113 - t) % 100, i).unwrap();
            assert!((curve(&d).sample_component(t, i).unwrap() - expected).abs() < 1e-9);
        }
    }
    Ok(())
}

#[test]
fn component_map_roundtrips_inside_tagged_command() -> Result<()> {
    let mut d = tint()?;
    d.apply(0, &[command(&d, Edit::SmoothComponent { index: 2 })], false)?;
    let r = &d.project().rigs[0];
    let cmd = Command::AddClip {
        rig: r.id,
        clip: r.clips[0].clone(),
    };
    let wrapped = serde_json::to_vec(&cmd).map_err(|e| e.to_string())?;
    let parsed: Command = serde_json::from_slice(&wrapped).map_err(|e| e.to_string())?;
    assert_eq!(
        wrapped,
        serde_json::to_vec(&parsed).map_err(|e| e.to_string())?
    );
    Ok(())
}
