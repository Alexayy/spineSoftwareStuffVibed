//! Setup form for the multi-axis solver. Keep every field in the draft until
//! Apply validates the complete constraint and records a single edit.
use super::*;

pub(super) fn fields(
    panel: &Panel,
    rig: &Rig,
    bone: BoneId,
    old: Option<&Solver>,
) -> Box<dyn Fn() -> Result<Solver>> {
    let fallback = PhysicsSettings::default();
    let (settings, source) = match old {
        Some(Solver::Physics {
            settings,
            force_bone,
            ..
        }) => (settings.as_ref(), *force_bone),
        _ => (&fallback, None),
    };
    let enabled = gtk::CheckButton::with_label("Enable physics");
    enabled.set_active(settings.enabled);
    panel.append(&enabled);
    let hz = picker(
        panel,
        "Hz",
        [60, 120, 240].map(|n| (n, n.to_string())),
        Some(settings.hz),
    );
    let field = |label, value: f64| entry(panel, label, &value.to_string());
    let mass = field("Mass", settings.mass);
    let stiffness = field("Stiffness", settings.stiffness);
    let damping = field("Damping", settings.damping);
    let inertia = field("Inertia", settings.inertia);
    inertia.set_tooltip_text(Some(
        "Response to motion of this joint and its parents, from 0 to 1",
    ));
    let wind = field("Wind", settings.wind);
    wind.set_tooltip_text(Some("World force along X. Positive blows right."));
    let gravity = field("Gravity", settings.gravity);
    gravity.set_tooltip_text(Some("World force along negative Y. Positive pulls down."));
    let reference = field("Ref scale", settings.reference_scale);
    reference.set_tooltip_text(Some(
        "Positive multiplier for wind and gravity in rig pixels",
    ));
    let reset = entry(
        panel,
        "Reset tick",
        &settings
            .reset_tick
            .map_or_else(String::new, |t| t.to_string()),
    );
    reset.set_placeholder_text(Some("Optional"));
    reset.set_tooltip_text(Some(
        "Clear offsets and velocities at this tick in each clip. Blank resets only at 0.",
    ));
    let source = picker(
        panel,
        "Force key",
        std::iter::once((None, "None".to_owned())).chain(
            rig.bones
                .iter()
                .filter(|b| b.id != bone)
                .map(|b| (Some(b.id), b.name.clone())),
        ),
        Some(source),
    );
    title(panel, "WEIGHT   /   FORCE   /   LIMIT");
    let mut axes = vec![];
    for (i, ch) in Channel::ALL.into_iter().enumerate() {
        let row = line(panel, &format!("{ch:?}"));
        let add = |v: f64, hint: &str| {
            let input = gtk::Entry::builder()
                .text(v.to_string())
                .width_chars(4)
                .max_width_chars(6)
                .hexpand(true)
                .build();
            input.update_property(&[gtk::accessible::Property::Label(&format!("{ch:?} {hint}"))]);
            input.set_tooltip_text(Some(hint));
            row.append(&input);
            input
        };
        axes.push([
            add(
                settings.weights[i],
                "Channel influence from 0 to 1. Set to 0 to disable this channel.",
            ),
            add(settings.forces[i], "Constant force in local channel units"),
            add(
                settings.limits[i],
                "Positive maximum offset in pixels, degrees or scale units",
            ),
        ]);
    }
    Box::new(move || {
        let reset = reset.text();
        let mut settings = PhysicsSettings {
            enabled: enabled.is_active(),
            hz: hz()?,
            mass: number(&mass)?,
            stiffness: number(&stiffness)?,
            damping: number(&damping)?,
            inertia: number(&inertia)?,
            wind: number(&wind)?,
            gravity: number(&gravity)?,
            reference_scale: number(&reference)?,
            reset_tick: if reset.trim().is_empty() {
                None
            } else {
                Some(
                    reset
                        .trim()
                        .parse()
                        .map_err(|_| "Enter an integer reset tick or leave it blank")?,
                )
            },
            ..Default::default()
        };
        for (i, [weight, force, limit]) in axes.iter().enumerate() {
            settings.weights[i] = number(weight)?;
            settings.forces[i] = number(force)?;
            settings.limits[i] = number(limit)?;
        }
        Ok(Solver::Physics {
            bone,
            force_bone: source()?,
            settings: Box::new(settings),
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a GTK display"]
    fn native_physics_form_round_trips_every_axis() -> Result<()> {
        gtk::init().map_err(|e| e.to_string())?;
        let p = luma_document::demo();
        let r = &p.rigs[0];
        let bone = r.bones[2].id;
        let settings = PhysicsSettings {
            enabled: false,
            hz: 240,
            stiffness: 91.,
            damping: 13.,
            mass: 3.,
            inertia: 0.3,
            reference_scale: 2.5,
            wind: -100.,
            gravity: 35.,
            reset_tick: Some(13579),
            weights: [0., 0.1, 0.2, 0.3, 0.4, 0.5, 0.6],
            forces: [-3., -2., -1., 0., 1., 2., 3.],
            limits: [7., 6., 5., 4., 3., 2., 1.],
        };
        let solver = Solver::Physics {
            bone,
            force_bone: Some(r.bones[0].id),
            settings: Box::new(settings),
        };
        let panel = column();
        let read = fields(&panel, r, bone, Some(&solver));
        assert_eq!(read()?, solver);
        let mut s = State::new(p, 0, None)?;
        s.select_clip(None);
        let form = Edit {
            rig: s.rig,
            revision: 0,
            bone,
            id: None,
        };
        form.save(&mut s, "Tail", 0.9, read()?)?;
        assert_eq!(s.rig().constraints.last().unwrap().solver, solver);
        s.history(false)?;
        assert!(s.rig().constraints.iter().all(|c| c.solver != solver));
        Ok(())
    }
}
