//! Setup-only constraint tools. Edits are submitted together on Apply, so an
//! invalid target or a bad number cannot partially replace the existing solver.
use crate::{
    Shared,
    panels::{button, choice, clear, column, pack, row, text, title},
    session::State,
};
use gtk::{Box as Panel, prelude::*};
use luma_core::*;
use luma_document::Command;

mod auxiliary;
mod extended;
mod physics;
pub use auxiliary::overlay;
const KINDS: [&str; 11] = [
    "IK",
    "Local copy",
    "Spring",
    "Driver",
    "Follow path",
    "IK chain",
    "Transform",
    "Path chain",
    "Dynamics",
    "Slider",
    "Physics",
];

pub(crate) fn owner(solver: &Solver) -> (BoneId, usize) {
    match *solver {
        Solver::IkChain { bone, .. } => (bone, 5),
        Solver::Transform { bone, .. } => (bone, 6),
        Solver::PathChain { bone, .. } => (bone, 7),
        Solver::Dynamics { bone, .. } => (bone, 8),
        Solver::Physics { bone, .. } => (bone, 10),
        Solver::Slider { source, .. } => (source, 9),
        Solver::Ik { bone, .. } => (bone, 0),
        Solver::Copy { bone, .. } => (bone, 1),
        Solver::Spring { bone, .. } => (bone, 2),
        Solver::Driver { source, .. } => (source, 3),
        Solver::Follow { bone, .. } => (bone, 4),
    }
}

#[derive(Clone, Copy)]
struct Edit {
    rig: RigId,
    revision: u64,
    bone: BoneId,
    id: Option<ConstraintId>,
}
impl Edit {
    fn check(self, s: &State) -> Result<()> {
        if s.clip.is_some()
            || self.rig != s.rig
            || self.revision != s.doc.revision()
            || s.rig().bone(self.bone).is_err()
        {
            return Err("Setup changed. Reopen the constraint to edit.".into());
        }
        Ok(())
    }
    fn save(self, s: &mut State, name: &str, mix: f64, solver: Solver) -> Result<()> {
        self.check(s)?;
        let mut name = name.trim().to_owned();
        if name.is_empty() {
            let prefix = KINDS[owner(&solver).1];
            let mut i = 1;
            loop {
                name = format!("{prefix} {i}");
                if !s.rig().constraints.iter().any(|c| c.name == name) {
                    break;
                }
                i += 1;
            }
        }
        let constraint = Constraint {
            id: self.id.unwrap_or_default(),
            name,
            mix,
            solver,
        };
        s.apply(&[Command::PutConstraint {
            rig: self.rig,
            constraint,
        }])
    }
    fn reorder(self, s: &mut State, step: isize) -> Result<()> {
        self.check(s)?;
        let mut order = s.rig().constraints.iter().map(|c| c.id).collect::<Vec<_>>();
        let i = order
            .iter()
            .position(|id| Some(*id) == self.id)
            .ok_or("Constraint was removed")?;
        let j = i
            .checked_add_signed(step)
            .filter(|j| *j < order.len())
            .ok_or("Constraint is already at that end")?;
        order.swap(i, j);
        s.apply(&[Command::OrderConstraints {
            rig: self.rig,
            order,
        }])
    }
}

pub fn inspector(panel: &Panel, st: &Shared, s: &State) {
    auxiliary::inspector(panel, st, s);
    let rig = s.rig();
    title(
        panel,
        &format!("CONSTRAINTS    /    {}", rig.constraints.len()),
    );
    let form = column();
    let edit = Edit {
        rig: s.rig,
        revision: s.doc.revision(),
        bone: s.bone,
        id: None,
    };
    for (i, c) in rig.constraints.iter().enumerate() {
        let (bone, kind) = owner(&c.solver);
        let id = c.id;
        let item = Edit {
            bone,
            id: Some(id),
            ..edit
        };
        let line = row();
        let editor = form.clone();
        let state = st.clone();
        let open = button(&line, st, "", move |s| {
            item.check(s)?;
            let c = s
                .rig()
                .constraints
                .iter()
                .find(|x| x.id == id)
                .ok_or("Unknown constraint")?;
            clear(&editor);
            fields(&editor, &state, s, item, kind, Some(c));
            Ok(())
        });
        let label = text(&format!("{}. {}  ·  {:.0}%", i + 1, c.name, c.mix * 100.));
        open.set_child(Some(&label));
        open.set_hexpand(true);
        open.add_css_class(if bone == s.bone { "chosen" } else { "tree" });
        let name = rig.bone(bone).map_or("?", |b| &b.name);
        open.set_tooltip_text(Some(&format!(
            "Edit {} on {name} ({})",
            c.name, KINDS[kind]
        )));
        for (label, step, enabled, tip) in [
            ("↑", -1, i > 0, "Evaluate earlier"),
            ("↓", 1, i + 1 < rig.constraints.len(), "Evaluate later"),
        ] {
            let b = button(&line, st, label, move |s| item.reorder(s, step));
            b.set_sensitive(enabled);
            b.set_tooltip_text(Some(tip));
        }
        button(&line, st, "×", move |s| {
            item.check(s)?;
            s.apply(&[Command::DeleteConstraint { rig: item.rig, id }])
        })
        .set_tooltip_text(Some("Remove constraint"));
        panel.append(&line);
    }
    let mut labels = vec!["Add constraint…".to_owned()];
    labels.extend(KINDS.iter().map(|k| k.to_string()));
    let editor = form.clone();
    let state = st.clone();
    choice(
        panel,
        st,
        "Edit or add constraint",
        &labels,
        0,
        move |s, i| {
            edit.check(s)?;
            clear(&editor);
            if i > 0 {
                fields(&editor, &state, s, edit, i - 1, None);
            }
            Ok(())
        },
    );
    panel.append(&form);
}

fn line(parent: &Panel, label: &str) -> Panel {
    let line = row();
    let t = text(label);
    t.set_width_chars(8);
    line.append(&t);
    parent.append(&line);
    line
}

fn entry(parent: &Panel, label: &str, value: &str) -> gtk::Entry {
    let input = gtk::Entry::builder()
        .text(value)
        .width_chars(6)
        .max_width_chars(16)
        .build();
    input.update_property(&[gtk::accessible::Property::Label(label)]);
    pack(&line(parent, label), &input);
    input
}
fn number(input: &gtk::Entry) -> Result<f64> {
    input
        .text()
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .ok_or_else(|| "Enter a finite number".into())
}

fn picker<T: Copy + PartialEq + 'static>(
    parent: &Panel,
    label: &str,
    options: impl IntoIterator<Item = (T, String)>,
    selected: Option<T>,
) -> Box<dyn Fn() -> Result<T>> {
    let (ids, names): (Vec<_>, Vec<_>) = options.into_iter().unzip();
    let widget = gtk::DropDown::from_strings(&names.iter().map(String::as_str).collect::<Vec<_>>());
    // Keep the panel narrow without losing searchable, unambiguous names.
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_bind(|_, object| {
        let Some(item) = object.downcast_ref::<gtk::ListItem>() else {
            return;
        };
        let Some(value) = item
            .item()
            .and_then(|o| o.downcast::<gtk::StringObject>().ok())
        else {
            return;
        };
        let label = text(&value.string());
        label.set_max_width_chars(16);
        label.set_tooltip_text(Some(&value.string()));
        item.set_child(Some(&label));
    });
    widget.update_property(&[gtk::accessible::Property::Label(label)]);
    widget.set_factory(Some(&factory));
    widget.set_selected(ids.iter().position(|id| Some(*id) == selected).unwrap_or(0) as u32);
    widget.set_enable_search(ids.len() > 8);
    pack(&line(parent, label), &widget);
    let error = format!("Choose a {label}");
    Box::new(move || {
        ids.get(widget.selected() as usize)
            .copied()
            .ok_or_else(|| error.clone())
    })
}

fn fields(
    panel: &Panel,
    st: &Shared,
    s: &State,
    edit: Edit,
    kind: usize,
    current: Option<&Constraint>,
) {
    let rig = s.rig();
    let bone = edit.bone;
    let owner_name = rig.bone(bone).map_or("?", |b| &b.name);
    title(
        panel,
        &format!("{}   /   {}", KINDS[kind].to_uppercase(), owner_name),
    );
    let missing = match kind {
        0 | 5 | 6 if rig.bones.len() == 1 => Some("Add a target bone first."),
        1 if rig.bones.len() == 1 => Some("Add a source bone first."),
        3 | 9 if rig.clips.is_empty() => Some("Create a clip to drive first."),
        4 | 7
            if !rig
                .attachments
                .iter()
                .any(|a| matches!(a.shape, Shape::Path { .. })) =>
        {
            Some("A path attachment is required.")
        }
        _ => None,
    };
    if let Some(hint) = missing {
        panel.append(&text(hint));
        return;
    }
    let name = entry(panel, "Name", current.map_or("", |c| &c.name));
    name.set_placeholder_text(Some("Automatic"));
    let mix = entry(panel, "Mix", &current.map_or(1., |c| c.mix).to_string());
    mix.set_tooltip_text(Some(
        "0 bypasses this constraint. 1 applies the full effect.",
    ));
    let old = current.map(|c| &c.solver);
    let target = |id| {
        picker(
            panel,
            "Target",
            rig.bones
                .iter()
                .filter(|b| b.id != bone)
                .map(|b| (b.id, b.name.clone())),
            id,
        )
    };
    let channel = |ch| {
        picker(
            panel,
            "Channel",
            Channel::ALL.map(|c| (c, format!("{c:?}"))),
            Some(ch),
        )
    };
    let submit = |solver: Box<dyn Fn() -> Result<Solver>>| {
        button(
            panel,
            st,
            if current.is_some() {
                "Apply changes"
            } else {
                "Create constraint"
            },
            move |s| edit.save(s, &name.text(), number(&mix)?, solver()?),
        )
        .add_css_class("primary");
    };
    match kind {
        0 => {
            let (to, child, positive) = match old {
                Some(Solver::Ik {
                    target,
                    child,
                    bend_positive,
                    ..
                }) => (Some(*target), *child, *bend_positive),
                _ => (None, None, true),
            };
            let to = target(to);
            let limbs = std::iter::once((None, "One bone".into())).chain(
                rig.bones
                    .iter()
                    .filter(|b| b.parent == Some(bone))
                    .map(|b| (Some(b.id), b.name.clone())),
            );
            let child = picker(panel, "Child", limbs, Some(child));
            let bend = gtk::CheckButton::with_label("Positive bend for two bones");
            bend.set_active(positive);
            panel.append(&bend);
            submit(Box::new(move || {
                Ok(Solver::Ik {
                    bone,
                    child: child()?,
                    target: to()?,
                    bend_positive: bend.is_active(),
                })
            }));
        }
        1 => {
            let (to, ch, offset) = match old {
                Some(Solver::Copy {
                    target,
                    channel,
                    offset,
                    ..
                }) => (Some(*target), *channel, *offset),
                _ => (None, Channel::Rotation, 0.),
            };
            let to = target(to);
            let ch = channel(ch);
            let offset = entry(panel, "Offset", &offset.to_string());
            submit(Box::new(move || {
                Ok(Solver::Copy {
                    bone,
                    target: to()?,
                    channel: ch()?,
                    offset: number(&offset)?,
                })
            }));
        }
        2 => {
            let (k, d, f) = match old {
                Some(Solver::Spring {
                    stiffness,
                    damping,
                    force,
                    ..
                }) => (*stiffness, *damping, *force),
                _ => (32., 6., 240.),
            };
            let k = entry(panel, "Stiffness", &k.to_string());
            let d = entry(panel, "Damping", &d.to_string());
            let f = entry(panel, "Torque", &f.to_string());
            f.set_tooltip_text(Some("Preview the angular spring by playing a clip."));
            submit(Box::new(move || {
                Ok(Solver::Spring {
                    bone,
                    stiffness: number(&k)?,
                    damping: number(&d)?,
                    force: number(&f)?,
                })
            }));
        }
        3 => {
            let (id, ch, min, max) = match old {
                Some(Solver::Driver {
                    clip,
                    channel,
                    min,
                    max,
                    ..
                }) => (Some(*clip), *channel, *min, *max),
                _ => (None, Channel::X, 0., 100.),
            };
            let clip = picker(
                panel,
                "Clip",
                rig.clips.iter().map(|c| (c.id, c.name.clone())),
                id,
            );
            let ch = channel(ch);
            let min = entry(panel, "Start", &min.to_string());
            let max = entry(panel, "End", &max.to_string());
            submit(Box::new(move || {
                Ok(Solver::Driver {
                    source: bone,
                    channel: ch()?,
                    min: number(&min)?,
                    max: number(&max)?,
                    clip: clip()?,
                })
            }));
        }
        5..=9 => submit(extended::fields(panel, st, rig, bone, kind, old)),
        10 => submit(physics::fields(panel, rig, bone, old)),
        _ => {
            let paths = rig
                .attachments
                .iter()
                .filter(|a| matches!(a.shape, Shape::Path { .. }))
                .map(|a| (a.id, a.name.clone()))
                .collect::<Vec<_>>();
            let (path, position, rotate) = match old {
                Some(Solver::Follow {
                    path,
                    position,
                    rotate,
                    ..
                }) => (Some(*path), *position, *rotate),
                _ => (None, 0., true),
            };
            let path = picker(panel, "Path", paths, path);
            let position = entry(panel, "Fraction", &position.to_string());
            let align = gtk::CheckButton::with_label("Rotate along tangent");
            align.set_active(rotate);
            panel.append(&align);
            submit(Box::new(move || {
                Ok(Solver::Follow {
                    bone,
                    path: path()?,
                    position: number(&position)?,
                    rotate: align.is_active(),
                })
            }));
        }
    }
}

/// Use one value editor across the selected joint's solvers. The selector
/// lists only supported parameters, including each independent physics axis.
fn parameter_keys(panel: &Panel, st: &Shared, s: &State, c: &Clip) {
    let mut options = vec![];
    let mut labels = vec![];
    for solver in &s.rig().constraints {
        if owner(&solver.solver).0 != s.bone {
            continue;
        }
        for (parameter, value) in solver.solver.parameters() {
            if let Parameter::Weight(ch) = parameter
                && matches!(solver.solver, Solver::Physics { .. })
                && !matches!(ch, Channel::X | Channel::Y)
                && s.rig().bone(s.bone).is_ok_and(|b| b.length == 0.)
            {
                continue;
            }
            options.push((solver.id, parameter, value));
            labels.push(format!("{} · {parameter:?}", solver.name));
        }
    }
    if options.is_empty() {
        return;
    }
    let selected = options
        .iter()
        .position(|&(id, p, _)| s.timing.parameter == Some((id, p)))
        .unwrap_or(0);
    let (constraint, parameter, setup) = options[selected];
    let target = Target::Parameter {
        constraint,
        parameter,
    };
    let clip = c.id;
    let track = c.tracks.iter().find(|t| t.target == target);
    let key = track.and_then(|t| t.keys.iter().find(|k| k.tick == s.tick));
    let curve = key.map_or(s.curve, |k| k.curve);
    let current = track
        .and_then(|t| t.sample_component(s.tick, 0))
        .unwrap_or(setup);
    title(panel, "SOLVER   /   SELECTED BONE");
    choice(
        panel,
        st,
        "Animated solver parameter",
        &labels,
        selected,
        move |s, i| {
            let &(id, p, _) = options.get(i).ok_or("Invalid parameter")?;
            s.timing.parameter = Some((id, p));
            s.refresh();
            Ok(())
        },
    );
    let (lo, hi) = parameter.range();
    let line = line(panel, "Value");
    let input = gtk::Entry::builder()
        .width_chars(6)
        .max_width_chars(14)
        .text(current.clamp(lo, hi).to_string())
        .build();
    input.set_tooltip_text(Some(&format!(
        "Setup value {setup}. Set a key with the diamond."
    )));
    input.update_property(&[gtk::accessible::Property::Label(&format!(
        "{parameter:?} key value"
    ))]);
    pack(&line, &input);
    button(
        &line,
        st,
        if key.is_some() { "◆" } else { "◇" },
        move |s| {
            let value = number(&input)?;
            if !(lo..=hi).contains(&value) {
                return Err(format!("Value outside {parameter:?} range"));
            }
            s.apply(&[Command::Key {
                rig: s.rig,
                clip,
                target,
                tick: s.tick,
                value: Value::Scalar(value),
                curve,
            }])?;
            s.focus_curve(Some(target));
            let key = s
                .clip()
                .and_then(|c| c.tracks.iter().find(|t| t.target == target))
                .and_then(|t| t.keys.iter().find(|k| k.tick == s.tick))
                .map(|k| k.id);
            s.select_keys(key);
            Ok(())
        },
    )
    .set_tooltip_text(Some("Set this parameter at the playhead"));
    if let Some(k) = key {
        let key = k.id;
        button(&line, st, "×", move |s| {
            s.apply(&[Command::DeleteKey {
                rig: s.rig,
                clip,
                key,
            }])
        })
        .set_tooltip_text(Some("Remove this parameter key"));
    }
    button(panel, st, "Show parameter graph", move |s| {
        s.focus_curve(Some(target));
        s.graph = true;
        s.select_span("Channel")
    })
    .set_sensitive(track.is_some());
}

/// Key constraint mixes, numeric settings and timed image sequences.
pub fn animation(panel: &Panel, st: &Shared, s: &State) {
    let Some(c) = s.clip() else { return };
    let rig = s.rig();
    let clip = c.id;
    let tick = s.tick;
    if !rig.constraints.is_empty() {
        parameter_keys(panel, st, s, c);
        title(panel, "CONSTRAINT MIX");
        for constraint in &rig.constraints {
            let target = Target::Mix {
                constraint: constraint.id,
            };
            let track = c.tracks.iter().find(|t| t.target == target);
            let v = match track.and_then(|t| t.sample(tick)) {
                Some(Value::Scalar(v)) => v,
                _ => constraint.mix,
            };
            let key = track.and_then(|t| t.keys.iter().find(|k| k.tick == tick));
            let row = row();
            let name = text(&constraint.name);
            name.set_tooltip_text(Some(&constraint.name));
            name.set_max_width_chars(14);
            pack(&row, &name);
            let mix = gtk::SpinButton::with_range(0., 1., 0.01);
            mix.update_property(&[gtk::accessible::Property::Label(&format!(
                "{} mix",
                constraint.name
            ))]);
            mix.set_value(v);
            mix.set_width_chars(4);
            row.append(&mix);
            let curve = key.map_or(s.curve, |k| k.curve);
            button(
                &row,
                st,
                if key.is_some() { "◆" } else { "◇" },
                move |s| {
                    s.apply(&[Command::Key {
                        rig: s.rig,
                        clip,
                        target,
                        tick: s.tick,
                        value: Value::Scalar(mix.value()),
                        curve,
                    }])
                },
            )
            .set_tooltip_text(Some("Set the mix key on the current frame"));
            if let Some(k) = key {
                let key = k.id;
                button(&row, st, "×", move |s| {
                    s.apply(&[Command::DeleteKey {
                        rig: s.rig,
                        clip,
                        key,
                    }])
                })
                .set_tooltip_text(Some("Remove this key"));
            }
            panel.append(&row);
        }
    }
    for a in &rig.attachments {
        let Shape::Sequence { assets, .. } = &a.shape else {
            continue;
        };
        if !rig
            .slots
            .iter()
            .any(|slot| slot.id == a.slot && slot.bone == s.bone)
        {
            continue;
        }
        let target = Target::Sequence { attachment: a.id };
        title(panel, &format!("SEQUENCE   /   {}", a.name));
        let track = c.tracks.iter().find(|t| t.target == target);
        let current = track.and_then(|t| t.keys.iter().rev().find(|k| k.tick <= tick));
        let config = match current.map(|k| &k.value) {
            Some(Value::Sequence(seq)) => *seq,
            other => SequencePlayback {
                mode: SequenceMode::Hold,
                start: if let Some(Value::Index(i)) = other {
                    *i
                } else {
                    0
                },
                ticks_per_frame: FRAME,
            },
        };
        use SequenceMode::*;
        let options = [
            Hold,
            Once,
            Loop,
            PingPong,
            ReverseOnce,
            ReverseLoop,
            ReversePingPong,
        ];
        let mode = picker(
            panel,
            "Mode",
            options.map(|m| (m, format!("{m:?}"))),
            Some(config.mode),
        );
        let start = picker(
            panel,
            "Start",
            assets.iter().enumerate().map(|(i, id)| {
                let name = s
                    .doc
                    .project()
                    .assets
                    .iter()
                    .find(|a| a.id == *id)
                    .map_or("?", |a| &a.name);
                (i as u32, format!("{}   {}", i + 1, name))
            }),
            Some(config.start),
        );
        let interval = entry(panel, "Ticks", &config.ticks_per_frame.to_string());
        interval.set_tooltip_text(Some("Ticks per image. 120000 ticks equal 1 second."));
        let actions = row();
        button(&actions, st, "Key sequence", move |s| {
            let ticks_per_frame = interval
                .text()
                .parse()
                .map_err(|_| "Enter an integer ticks-per-image value")?;
            let value = Value::Sequence(SequencePlayback {
                start: start()?,
                ticks_per_frame,
                mode: mode()?,
            });
            s.apply(&[Command::Key {
                rig: s.rig,
                clip,
                target,
                tick: s.tick,
                value,
                curve: Curve::Step,
            }])
        })
        .set_hexpand(true);
        if let Some(k) = current.filter(|k| k.tick == tick) {
            let key = k.id;
            button(&actions, st, "Remove", move |s| {
                s.apply(&[Command::DeleteKey {
                    rig: s.rig,
                    clip,
                    key,
                }])
            });
        }
        panel.append(&actions);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use luma_document::blank;

    fn setup() -> State {
        let mut project = blank("Arm");
        let r = &mut project.rigs[0];
        for (name, parent, x, y) in [
            ("upper", 0, 0., 0.),
            ("lower", 1, 4., 0.),
            ("goal", 0, 4., 4.),
        ] {
            r.bones.push(Bone {
                id: BoneId::new(),
                name: name.into(),
                parent: Some(r.bones[parent].id),
                rest: Transform {
                    x,
                    y,
                    ..Default::default()
                },
                length: 4.,
                inherit: Inherit::Full,
                role: None,
            });
        }
        let mut s = State::new(project, 0, None).unwrap();
        s.select(s.rig().bones[1].id);
        s
    }
    fn edit(s: &State, id: Option<ConstraintId>) -> Edit {
        Edit {
            rig: s.rig,
            bone: s.bone,
            id,
            revision: s.doc.revision(),
        }
    }
    #[test]
    fn setup_form_validates_target_and_rejects_stale_changes() {
        let mut s = setup();
        let child = s.rig().bones[2].id;
        let target = s.rig().bones[3].id;
        let form = edit(&s, None);
        let ik = |target| Solver::Ik {
            bone: form.bone,
            child: Some(child),
            target,
            bend_positive: true,
        };
        assert!(form.save(&mut s, "", 1., ik(child)).is_err());
        assert!(form.save(&mut s, "", 1.1, ik(target)).is_err());
        assert_eq!(s.doc.revision(), 0);
        form.save(&mut s, "", 1., ik(target)).unwrap();
        let tip = s.pose(0).unwrap().world[&child].point([4., 0.]);
        assert!((tip[0] - 4.).hypot(tip[1] - 4.) < 1e-8);
        assert!(form.save(&mut s, "", 0., ik(target)).is_err());
        let id = s.rig().constraints[0].id;
        edit(&s, Some(id))
            .save(&mut s, "arm", 0., ik(target))
            .unwrap();
        assert_eq!(s.rig().constraints.len(), 1);
        assert_eq!(s.pose(0).unwrap().world[&child].point([4., 0.]), [8., 0.]);
        s.history(false).unwrap();
        assert_eq!(s.rig().constraints[0].mix, 1.);
    }

    #[test]
    fn reorder_changes_evaluation_as_one_undoable_command() {
        let mut s = setup();
        let target = s.rig().bones[3].id;
        let bone = s.bone;
        for offset in [1., 2.] {
            edit(&s, None)
                .save(
                    &mut s,
                    "",
                    1.,
                    Solver::Copy {
                        bone,
                        target,
                        channel: Channel::Y,
                        offset,
                    },
                )
                .unwrap();
        }
        let id = s.rig().constraints[0].id;
        let form = edit(&s, Some(id));
        assert!(form.reorder(&mut s, -1).is_err());
        assert_eq!(s.pose(0).unwrap().locals[&bone].y, 6.);
        form.reorder(&mut s, 1).unwrap();
        assert_eq!(s.pose(0).unwrap().locals[&bone].y, 5.);
        s.history(false).unwrap();
        assert_eq!(s.rig().constraints[0].id, id);
        assert_eq!(s.pose(0).unwrap().locals[&bone].y, 6.);
    }
}
