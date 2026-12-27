use super::*;

fn flag(panel: &Panel, label: &str, value: bool) -> gtk::CheckButton {
    let check = gtk::CheckButton::with_label(label);
    check.set_active(value);
    panel.append(&check);
    check
}

pub(super) fn fields(
    panel: &Panel,
    st: &Shared,
    rig: &Rig,
    bone: BoneId,
    kind: usize,
    old: Option<&Solver>,
) -> Box<dyn Fn() -> Result<Solver>> {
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
    let tip = |id| picker(panel, "Last joint", rig.chain_tips(bone), Some(id));
    let channel = |id| {
        picker(
            panel,
            "Channel",
            Channel::ALL.map(|c| (c, format!("{c:?}"))),
            Some(id),
        )
    };
    let field = |name, n: f64| entry(panel, name, &n.to_string());
    match kind {
        5 => {
            let (to, last, bend, stretch, compress, uniform, softness) = match old {
                Some(Solver::IkChain {
                    tip,
                    target,
                    bend_positive,
                    stretch,
                    compress,
                    uniform,
                    softness,
                    ..
                }) => (
                    Some(*target),
                    *tip,
                    *bend_positive,
                    *stretch,
                    *compress,
                    *uniform,
                    *softness,
                ),
                _ => (None, bone, true, false, false, true, 0.),
            };
            let target = target(to);
            let tip = tip(last);
            let bend = flag(panel, "Positive bend", bend);
            let stretch = flag(panel, "Stretch to reach", stretch);
            let compress = flag(panel, "Compress single joint", compress);
            let uniform = flag(panel, "Uniform scale", uniform);
            let softness = field("Softness", softness);
            softness.set_tooltip_text(Some("Soft zone in parent units. Set to 0 when stretching."));
            Box::new(move || {
                Ok(Solver::IkChain {
                    bone,
                    target: target()?,
                    tip: tip()?,
                    bend_positive: bend.is_active(),
                    stretch: stretch.is_active(),
                    compress: compress.is_active(),
                    uniform: uniform.is_active(),
                    softness: number(&softness)?,
                })
            })
        }
        6 => {
            let (to, world, relative, offsets, weights) = match old {
                Some(Solver::Transform {
                    target,
                    world,
                    relative,
                    offsets,
                    weights,
                    ..
                }) => (Some(*target), *world, *relative, *offsets, *weights),
                _ => (None, false, false, [0.; 7], [1.; 7]),
            };
            let target: std::rc::Rc<dyn Fn() -> Result<BoneId>> = std::rc::Rc::from(target(to));
            let world = flag(panel, "World space", world);
            let relative = flag(panel, "Relative to destination", relative);
            title(panel, "CHANNEL   /   MIX   /   OFFSET");
            let mut controls = vec![];
            for (i, ch) in Channel::ALL.into_iter().enumerate() {
                let row = line(panel, &format!("{ch:?}"));
                let input = |n: f64| {
                    let field = gtk::Entry::builder()
                        .text(n.to_string())
                        .width_chars(6)
                        .max_width_chars(9)
                        .build();
                    pack(&row, &field);
                    field
                };
                controls.push((input(weights[i]), input(offsets[i])));
            }
            let capture = target.clone();
            let world_capture = world.clone();
            let relative_capture = relative.clone();
            let rows = controls.clone();
            button(panel, st, "Match setup offsets", move |s| {
                let offsets =
                    s.rig()
                        .capture_offsets(bone, capture()?, world_capture.is_active())?;
                for ((_, entry), offset) in rows.iter().zip(offsets) {
                    entry.set_text(&offset.to_string());
                }
                relative_capture.set_active(false);
                Ok(())
            })
            .set_tooltip_text(Some(
                "Fill absolute offsets to preserve the original rest transforms",
            ));
            Box::new(move || {
                let mut offsets = [0.; 7];
                let mut weights = [0.; 7];
                for (i, (gain, offset)) in controls.iter().enumerate() {
                    weights[i] = number(gain)?;
                    offsets[i] = number(offset)?;
                }
                Ok(Solver::Transform {
                    bone,
                    target: target()?,
                    world: world.is_active(),
                    relative: relative.is_active(),
                    offsets,
                    weights,
                })
            })
        }
        7 => {
            let (
                last,
                path,
                position,
                percent,
                spacing,
                spacing_mode,
                rotation,
                offset,
                translate_mix,
                rotate_mix,
            ) = match old {
                Some(Solver::PathChain {
                    tip,
                    path,
                    position,
                    percent,
                    spacing,
                    spacing_mode,
                    rotation,
                    offset,
                    translate_mix,
                    rotate_mix,
                    ..
                }) => (
                    *tip,
                    Some(*path),
                    *position,
                    *percent,
                    *spacing,
                    *spacing_mode,
                    *rotation,
                    *offset,
                    *translate_mix,
                    *rotate_mix,
                ),
                _ => (
                    bone,
                    None,
                    0.,
                    true,
                    0.,
                    Spacing::Length,
                    PathRotation::Tangent,
                    0.,
                    1.,
                    1.,
                ),
            };
            let path = picker(
                panel,
                "Path",
                rig.attachments
                    .iter()
                    .filter(|a| matches!(a.shape, Shape::Path { .. }))
                    .map(|a| (a.id, a.name.clone())),
                path,
            );
            let tip = tip(last);
            let position = field("Position", position);
            let percent = flag(panel, "Position as fraction", percent);
            let spacing = field("Spacing", spacing);
            let spacing_mode = picker(
                panel,
                "Units",
                [
                    Spacing::Fixed,
                    Spacing::Percent,
                    Spacing::Length,
                    Spacing::Proportional,
                ]
                .map(|m| (m, format!("{m:?}"))),
                Some(spacing_mode),
            );
            let rotation = picker(
                panel,
                "Rotate",
                [
                    PathRotation::None,
                    PathRotation::Tangent,
                    PathRotation::Chain,
                    PathRotation::ChainScale,
                ]
                .map(|r| (r, format!("{r:?}"))),
                Some(rotation),
            );
            let offset = field("Angle", offset);
            let translate_mix = field("Move mix", translate_mix);
            let rotate_mix = field("Turn mix", rotate_mix);
            Box::new(move || {
                Ok(Solver::PathChain {
                    bone,
                    tip: tip()?,
                    path: path()?,
                    position: number(&position)?,
                    percent: percent.is_active(),
                    spacing: number(&spacing)?,
                    spacing_mode: spacing_mode()?,
                    rotation: rotation()?,
                    offset: number(&offset)?,
                    translate_mix: number(&translate_mix)?,
                    rotate_mix: number(&rotate_mix)?,
                })
            })
        }
        8 => {
            let (ch, hz, k, d, m, i, f, l, drive) = match old {
                Some(Solver::Dynamics {
                    channel,
                    hz,
                    stiffness,
                    damping,
                    mass,
                    inertia,
                    force,
                    limit,
                    force_bone,
                    ..
                }) => (
                    *channel,
                    *hz,
                    *stiffness,
                    *damping,
                    *mass,
                    *inertia,
                    *force,
                    *limit,
                    *force_bone,
                ),
                _ => (Channel::Rotation, 120, 36., 4., 1., 0.6, 90., 25., None),
            };
            let ch = channel(ch);
            let hz = picker(
                panel,
                "Hz",
                [60, 120, 240].map(|hz| (hz, hz.to_string())),
                Some(hz),
            );
            let k = field("Stiffness", k);
            let d = field("Damping", d);
            let m = field("Mass", m);
            let i = field("Inertia", i);
            let f = field("Force", f);
            let l = field("Limit", l);
            let drive = picker(
                panel,
                "Force key",
                std::iter::once((None, "None".into())).chain(
                    rig.bones
                        .iter()
                        .filter(|b| b.id != bone)
                        .map(|b| (Some(b.id), b.name.clone())),
                ),
                Some(drive),
            );
            Box::new(move || {
                Ok(Solver::Dynamics {
                    bone,
                    channel: ch()?,
                    hz: hz()?,
                    stiffness: number(&k)?,
                    damping: number(&d)?,
                    mass: number(&m)?,
                    inertia: number(&i)?,
                    force: number(&f)?,
                    limit: number(&l)?,
                    force_bone: drive()?,
                })
            })
        }
        _ => {
            let (clip, ch, min, max, world, looping, additive, start, end, fixed_tick) = match old {
                Some(Solver::Slider {
                    clip,
                    channel,
                    min,
                    max,
                    world,
                    looping,
                    additive,
                    start,
                    end,
                    fixed_tick,
                    ..
                }) => (
                    Some(*clip),
                    *channel,
                    *min,
                    *max,
                    *world,
                    *looping,
                    *additive,
                    *start,
                    Some(*end),
                    *fixed_tick,
                ),
                _ => (
                    None,
                    Channel::X,
                    0.,
                    100.,
                    false,
                    false,
                    false,
                    0,
                    None,
                    None,
                ),
            };
            let clip = picker(
                panel,
                "Clip",
                rig.clips
                    .iter()
                    .map(|c| ((c.id, c.duration), c.name.clone())),
                clip.and_then(|id| rig.clip(id).ok().map(|c| (id, c.duration))),
            );
            let ch = channel(ch);
            let min = field("Minimum", min);
            let max = field("Maximum", max);
            let start = entry(panel, "Start tick", &start.to_string());
            let end = entry(
                panel,
                "End tick",
                &end.map(|t| t.to_string()).unwrap_or_default(),
            );
            end.set_placeholder_text(Some("Duration"));
            let fixed = entry(
                panel,
                "Fixed tick",
                &fixed_tick.map(|t| t.to_string()).unwrap_or_default(),
            );
            fixed.set_placeholder_text(Some("Driven"));
            let world = flag(panel, "World space input", world);
            let looping = flag(panel, "Wrap control range", looping);
            let additive = flag(panel, "Apply additively", additive);
            Box::new(move || {
                let (id, duration) = clip()?;
                let ticks = |e: &gtk::Entry| {
                    if e.text().trim().is_empty() {
                        Ok(None)
                    } else {
                        e.text()
                            .trim()
                            .parse::<i64>()
                            .map(Some)
                            .map_err(|_| "Expected integer ticks")
                    }
                };
                Ok(Solver::Slider {
                    source: bone,
                    channel: ch()?,
                    min: number(&min)?,
                    max: number(&max)?,
                    clip: id,
                    world: world.is_active(),
                    looping: looping.is_active(),
                    additive: additive.is_active(),
                    start: ticks(&start)?.unwrap_or(0),
                    end: ticks(&end)?.unwrap_or(duration),
                    fixed_tick: ticks(&fixed)?,
                })
            })
        }
    }
}
