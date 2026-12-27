use super::*;
use luma_core::{Channel, Curve, Event, KeyId, Target, Value as KeyValue};

pub(super) struct Timing {
    unit: &'static str,
    per_second: f64,
}
impl Timing {
    pub(super) fn new(a: &Value) -> Result<Self> {
        let fps = a["fps"].as_u64();
        let unit = a["unit"]
            .as_str()
            .unwrap_or(if fps.is_some() { "frames" } else { "seconds" });
        match (unit,fps){
            ("frames",Some(rate))=>Ok(Self{unit:"frames",per_second:rate as f64}),
            ("seconds",None)=>Ok(Self{unit:"seconds",per_second:1.}),
            ("ticks",None)=>Ok(Self{unit:"ticks",per_second:TICKS_PER_SECOND as f64}),
            _=>Err("INVALID_TIME: Supply fps (1 to 240) for frames only. Omit fps for seconds or ticks.".into()),
        }
    }
    fn tick(&self, time: &Value) -> Result<i64> {
        let n = time.as_f64().ok_or("INVALID_TIME: Enter a numeric time")?;
        let tick = n * TICKS_PER_SECOND as f64 / self.per_second;
        if !(0.0..=432_000_000.).contains(&tick) || (self.unit == "ticks" && n.fract() != 0.) {
            return Err("INVALID_TIME: Use a nonnegative time within one hour. Native ticks must be whole numbers.".into());
        }
        Ok(tick.round() as i64)
    }
    pub(super) fn at(&self, time: &Value, duration: i64) -> Result<i64> {
        let tick = self.tick(time)?;
        if tick > duration {
            return Err(format!(
                "INVALID_TIME: {time} {} exceeds the clip end at {} {}.",
                self.unit,
                self.display(duration),
                self.unit
            ));
        }
        Ok(tick)
    }
    fn display(&self, tick: i64) -> f64 {
        tick as f64 * self.per_second / TICKS_PER_SECOND as f64
    }
}

fn ease(key: &Value) -> Result<Option<Curve>> {
    if key.get("bezier").is_some() {
        if key.get("ease").is_some() {
            return Err("Use ease or bezier separately".into());
        }
        let [x1, y1, x2, y2]: [f64; 4] = field(key, "bezier")?;
        return Ok(Some(Curve::Bezier {
            outgoing: [x1, y1],
            incoming: [x2, y2],
        }));
    }
    Ok(match key["ease"].as_str() {
        None => None,
        Some("linear") => Some(Curve::Linear),
        Some("step") => Some(Curve::Step),
        Some("smooth") => Some(Curve::Bezier {
            outgoing: [0.42, 0.],
            incoming: [0.58, 1.],
        }),
        Some("ease_in") => Some(Curve::Bezier {
            outgoing: [0.42, 0.],
            incoming: [1., 1.],
        }),
        Some("ease_out") => Some(Curve::Bezier {
            outgoing: [0., 0.],
            incoming: [0.58, 1.],
        }),
        _ => return Err("Unknown easing".into()),
    })
}

fn targets(r: &Rig, kind: &str, k: &Value) -> Result<Vec<(Target, KeyValue)>> {
    let mut pairs = Vec::new();
    match kind {
        "keys" => {
            let id = bone(&r.bones, k["bone"].as_str().ok_or("Missing bone")?)?.id;
            for (channel, field) in Channel::ALL.into_iter().zip([
                "x", "y", "rotation", "scale_x", "scale_y", "shear_x", "shear_y",
            ]) {
                if let Some(v) = k[field].as_f64() {
                    pairs.push((Target::Bone { bone: id, channel }, KeyValue::Scalar(v)));
                }
            }
        }
        "slot_keys" => {
            let s = slot(r, k["slot"].as_str().ok_or("Missing slot")?)?;
            let slot = s.id;
            for (field_name, target) in [
                ("color", Target::Tint { slot }),
                ("dark", Target::Dark { slot }),
            ] {
                if k.get(field_name).is_some() {
                    pairs.push((target, KeyValue::Color(field(k, field_name)?)));
                }
            }
            if k.get("attachment").is_some() || k.get("visible").is_some() {
                if k.get("attachment").is_some() && k.get("visible").is_some() {
                    return Err("Use attachment or visible separately".into());
                }
                let image = match k["attachment"].as_str() {
                    Some(name) => Some(
                        resolve(
                            "attachment",
                            name,
                            r.attachments
                                .iter()
                                .filter(|v| v.slot == slot)
                                .map(|v| (v, v.id.0, v.name.as_str())),
                        )?
                        .id,
                    ),
                    None if k["visible"] == true => Some(s.attachment.ok_or(
                        "This slot has no setup attachment. Use an explicit attachment name.",
                    )?),
                    None => None,
                };
                pairs.push((Target::Attachment { slot }, KeyValue::Attachment(image)));
            }
        }
        _ => {
            let q = k["constraint"].as_str().ok_or("Missing constraint")?;
            let constraint = resolve(
                "constraint",
                q,
                r.constraints.iter().map(|v| (v, v.id.0, v.name.as_str())),
            )?;
            let id = constraint.id;
            if kind == "parameter_keys" {
                let parameter: luma_core::Parameter = field(k, "parameter")?;
                if constraint.solver.parameter(parameter).is_none() {
                    return Err("UNSUPPORTED_FEATURE: this constraint cannot animate the chosen parameter. Check get_animation_context constraints[].parameters.".into());
                }
                let value = field(k, "value")?;
                let (min, max) = parameter.range();
                if !(min..=max).contains(&value) {
                    return Err(format!(
                        "INVALID_ARGUMENT: parameter value must be between {min} and {max}"
                    ));
                }
                pairs.push((
                    Target::Parameter {
                        constraint: id,
                        parameter,
                    },
                    KeyValue::Scalar(value),
                ));
            } else {
                pairs.push((
                    Target::Mix { constraint: id },
                    KeyValue::Scalar(field(k, "mix")?),
                ));
            }
        }
    }
    if pairs.is_empty() {
        return Err(format!(
            "{kind} entries must specify at least one property to key"
        ));
    }
    Ok(pairs)
}

pub(super) fn propose(r: &Rig, a: &Value) -> Result<Proposal> {
    let unit = Timing::new(a)?;
    let rig = r.id;
    let name: String = field(a, "name")?;
    let existing = if a["edit"] == true {
        Some(clip(r, &name)?)
    } else {
        None
    };
    let source = a["source"].as_str().map(|q| clip(r, q)).transpose()?;
    let recipe = a.get("motion").is_some();
    if usize::from(existing.is_some()) + usize::from(source.is_some()) + usize::from(recipe) > 1 {
        return Err("Choose one starting point: edit, source or motion.".into());
    }
    if !recipe && (a.get("options").is_some() || a.get("amplitude").is_some()) {
        return Err("options and amplitude require a motion recipe".into());
    }
    if source.is_none() && (a.get("reverse").is_some() || a.get("mirror").is_some()) {
        return Err(
            "reverse and mirror require a source clip. For a recipe set options.mirror.".into(),
        );
    }
    if existing.is_none() && r.clips.iter().any(|c| c.name == name) {
        return Err(format!(
            "Clip {name:?} already exists. Choose an unused name or set edit=true to patch its keys."
        ));
    }
    let id = existing.map(|c| c.id).unwrap_or_default();
    let supplied = a.get("duration").map(|v| unit.tick(v)).transpose()?;
    let duration=match existing.or(source){
        Some(c) if supplied.is_some_and(|n|n!=c.duration)=>return Err("An edit or copy keeps the clip duration. Omit duration or retime explicitly with apply_commands.".into()),
        Some(c)=>c.duration,
        None=>supplied.ok_or("INVALID_TIME: Provide duration for a new clip, for example 1 second or 24 frames at fps 24.")?,
    };
    if duration < 1 {
        return Err("INVALID_TIME: Clip duration must be at least one tick".into());
    }
    let mut details = json!({"name":name,"edit":existing.is_some(),"source":source.map(|v|v.id)});
    let initial = if let Some(src) = source {
        Some(Command::DuplicateClip {
            rig,
            clip: src.id,
            id,
            name,
            reverse: a["reverse"] == true,
            mirror: a["mirror"] == true,
        })
    } else if recipe {
        let motion: Motion = field(a, "motion")?;
        let options =
            serde_json::from_value(a.get("options").cloned().unwrap_or(json!({}))).map_err(err)?;
        let draft = luma_document::motion::draft(
            r,
            id,
            name,
            motion,
            duration,
            a["amplitude"].as_f64().unwrap_or(1.),
            options,
        )?;
        details["recipe"] = json!(motion);
        details["recipe_metrics"] = json!(draft.metrics);
        Some(Command::AddClip {
            rig,
            clip: draft.clip,
        })
    } else if existing.is_none() {
        Some(Command::AddClip {
            rig,
            clip: Clip {
                id,
                ..Clip::new(name, duration)
            },
        })
    } else {
        None
    };
    let base = match &initial {
        Some(Command::AddClip { clip, .. }) => Some(clip),
        _ => existing,
    };
    let mut seen = BTreeSet::new();
    let mut edits = Vec::new();
    let mut changed = BTreeSet::<BoneId>::new();
    let mut replaced = 0;
    for group in ["keys", "slot_keys", "mix_keys", "parameter_keys"] {
        for (i, k) in items(a, group).enumerate() {
            let tick = unit
                .at(&k["at"], duration)
                .map_err(|e| format!("{e} Check {group}[{i}]."))?;
            let requested = ease(k)?;
            for (target, value) in
                targets(r, group, k).map_err(|e| format!("{e} Check {group}[{i}]."))?
            {
                if !seen.insert((target, tick)) {
                    return Err(format!(
                        "INVALID_TIME: {group}[{i}] repeats a property at tick {tick}. Combine entries or separate their times."
                    ));
                }
                let prior = base
                    .and_then(|clip| clip.tracks.iter().find(|t| t.target == target))
                    .and_then(|t| {
                        t.keys
                            .binary_search_by_key(&tick, |k| k.tick)
                            .ok()
                            .map(|i| t.keys[i].curve)
                    });
                replaced += usize::from(prior.is_some());
                let curve = if matches!(target, Target::Attachment { .. }) {
                    Curve::Step
                } else {
                    requested.or(prior).unwrap_or_default()
                };
                if let Target::Bone { bone, .. } = target {
                    changed.insert(bone);
                }
                edits.push(Command::Key {
                    rig,
                    clip: id,
                    target,
                    tick,
                    value,
                    curve,
                });
            }
        }
    }
    let count = edits.len();
    for e in items(a, "events") {
        let event = Event {
            id: KeyId::new(),
            name: field(e, "name")?,
            tick: unit.at(&e["at"], duration)?,
            audio: None,
        };
        edits.push(Command::AddEvent {
            rig,
            clip: id,
            event,
        });
    }
    if edits.is_empty() && !recipe && source.is_none() {
        return Err(
            "Supply keys, slot_keys, mix_keys, parameter_keys or events, or start from motion or source.".into(),
        );
    }
    details["bones"] = json!(changed);
    details["explicit_keys"] = json!(count);
    details["updated_existing_keys"] = json!(replaced);
    details["added_events"] = json!(edits.len() - count);
    Ok(Proposal {
        commands: initial.into_iter().chain(edits).collect(),
        clip: Some(id),
        details,
    })
}

pub(super) fn review(s: &Snapshot, r: &Rig, c: &Clip, a: &Value) -> Result<Output> {
    let unit = Timing::new(a)?;
    let probe = if let Some(q) = a["probe"].as_str() {
        bone(&r.bones, q)?
    } else {
        r.bones
            .iter()
            .find(|v| v.parent.is_none())
            .ok_or("Missing root")?
    };
    let skin = if let Some(q) = a["skin"].as_str() {
        Some(
            resolve(
                "skin",
                q,
                r.skins.iter().map(|v| (v, v.id.0, v.name.as_str())),
            )?
            .id,
        )
    } else {
        None
    };
    let mut ticks = items(a, "times")
        .map(|v| unit.at(v, c.duration))
        .collect::<Result<Vec<_>>>()?;
    if ticks.is_empty() {
        let mut anchors = BTreeSet::from([0, c.duration]);
        for t in c
            .tracks
            .iter()
            .flat_map(|v| &v.keys)
            .map(|v| v.tick)
            .chain(c.events.iter().map(|e| e.tick))
        {
            anchors.insert(t);
            if anchors.len() > 16 {
                break;
            }
        }
        if anchors.len() > 16 {
            anchors.clear();
        }
        for step in 0..=8 {
            if anchors.len() >= 16 {
                break;
            }
            anchors.insert(c.duration * step / 8);
        }
        ticks.extend(anchors);
    }
    crate::review::budget(r, ticks.len())?;
    let mut metrics_args =
        json!({"rig":r.id,"clip":c.id,"bone":probe.id,"samples":17,"looping":a["looping"]==true});
    if let Some(id) = skin {
        metrics_args["skin"] = json!(id);
    }
    let mut metrics = crate::review::metrics(s, &metrics_args)?;
    if let Some(map) = metrics.as_object_mut() {
        map.remove("samples");
    }
    let mut samples = Vec::new();
    for &tick in &ticks {
        let pose = r.sample(Some(c.id), tick, skin)?;
        let world = pose.world[&probe.id];
        samples.push(json!({"tick":tick,"at":unit.display(tick),"local":pose.locals[&probe.id],"origin":world.point([0.,0.]),"tip":world.point([probe.length,0.])}));
    }
    let mut out = if a["preview"] != false {
        let mut opts = a.clone();
        opts["ticks"] = json!(ticks);
        if r.attachments.is_empty() && opts.get("overlays").is_none() {
            opts["overlays"] = json!(["bones"]);
        }
        crate::preview::preview(
            s,
            &opts,
            Selection {
                rig: Some(r.id),
                clip: Some(c.id),
                skin,
                ..Default::default()
            },
            true,
        )?
    } else {
        json!({"document_id":s.project.id,"revision":s.revision,"rig":r.id,"clip":c.id,"skin":skin,"ticks":ticks}).into()
    };
    let data = &mut out.data;
    data["name"] = json!(c.name);
    data["duration_ticks"] = json!(c.duration);
    data["duration"] = json!(unit.display(c.duration));
    data["unit"] = json!(unit.unit);
    if unit.unit == "frames" {
        data["fps"] = a["fps"].clone();
    }
    data["times"] = json!(ticks.iter().map(|t| unit.display(*t)).collect::<Vec<_>>());
    data["probe"] = json!({"id":probe.id,"name":probe.name,"role":probe.role});
    data["samples"] = json!(samples);
    data["key_count"] = json!(key_count(c));
    data["event_count"] = json!(c.events.len());
    data["metrics"] = metrics;
    Ok(out)
}
