//! Snapshot-only diagnostics. Samples always come from the normal rig evaluator.
use crate::{Snapshot, service::selection};
use luma_core::{BoneId, Point, Result, Rig, Shape, TICKS_PER_SECOND};
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub fn validate(s: &Snapshot) -> Value {
    let mut notes = vec![];
    let mut total = 0;
    let mut meshes = 0;
    let mut vertices = 0;
    let mut weighted = 0;
    let mut influence_max = 0;
    let mut used = BTreeSet::new();
    let mut issue = |severity: &str, code: &str, entity: Value, message: &str, remedy: &str| {
        total += 1;
        if notes.len() < 128 {
            notes.push(json!({"severity":severity,"code":code,"entity":entity,"message":message,"remedy":remedy}));
        }
    };
    let valid = match s.project.validate() {
        Ok(()) => true,
        Err(e) => {
            issue(
                "error",
                "PROJECT_INVARIANT",
                json!(s.project.id),
                &e,
                "Correct the referenced structure before export.",
            );
            false
        }
    };
    for r in &s.project.rigs {
        if r.clips.is_empty() {
            issue(
                "info",
                "NO_CLIP",
                json!(r.id),
                "This rig has no animation.",
                "Add a clip before sampling a frame range.",
            );
        }
        let mut roles = BTreeSet::new();
        for b in &r.bones {
            if let Some(role) = &b.role
                && !roles.insert(role)
            {
                issue(
                    "warning",
                    "AMBIGUOUS_ROLE",
                    json!(b.id),
                    "Multiple bones share this role.",
                    "Assign a unique role before retargeting.",
                );
            }
        }
        for a in &r.attachments {
            match &a.shape {
                Shape::Mesh {
                    asset, vertices: v, ..
                } => {
                    used.insert(*asset);
                    meshes += 1;
                    vertices += v.len();
                    let n = v.iter().filter(|v| !v.weights.is_empty()).count();
                    weighted += n;
                    influence_max =
                        influence_max.max(v.iter().map(|v| v.weights.len()).max().unwrap_or(0));
                    if n > 0 && n < v.len() {
                        issue(
                            "warning",
                            "PARTIALLY_BOUND",
                            json!(a.id),
                            "Some mesh vertices follow only the slot bone.",
                            "Inspect unbound vertices with the weights overlay.",
                        );
                    }
                }
                Shape::Region { asset, .. } | Shape::Linked { asset, .. } => {
                    used.insert(*asset);
                }
                Shape::Sequence { assets, .. } => used.extend(assets.iter().copied()),
                _ => (),
            }
        }
        for clip in &r.clips {
            if clip.tracks.is_empty() && clip.events.is_empty() {
                issue(
                    "info",
                    "EMPTY_CLIP",
                    json!(clip.id),
                    "No keys or events are authored.",
                    "Add keys or remove the unused clip.",
                );
            }
        }
    }
    for a in &s.project.assets {
        if !used.contains(&a.id) {
            issue(
                "info",
                "UNUSED_TEXTURE",
                json!(a.id),
                "No attachment references this image.",
                "Check the asset before packing all rigs.",
            );
        }
    }
    json!({"valid":valid,"document_id":s.project.id,"revision":s.revision,"diagnostics":notes,
        "diagnostic_count":total,"truncated":total>128,
        "weights":{"meshes":meshes,"vertices":vertices,"weighted_vertices":weighted,"max_influences":influence_max}})
}

fn distance(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
pub(crate) fn budget(r: &Rig, samples: usize) -> Result<()> {
    let work: usize = r
        .attachments
        .iter()
        .map(|a| match &a.shape {
            Shape::Mesh {
                vertices, indices, ..
            } => vertices.len() + indices.len(),
            _ => 4,
        })
        .sum::<usize>()
        + r.bones.len()
        + r.constraints.len();
    if work.saturating_mul(samples) > 8_000_000 {
        return Err("Reduce sample count for this rig".into());
    }
    Ok(())
}
pub fn metrics(s: &Snapshot, args: &Value) -> Result<Value> {
    let sel = selection(args)?;
    let r = sel.rig(&s.project)?;
    let c = r.clip(sel.animation(r)?)?;
    let root = r
        .bones
        .iter()
        .find(|b| b.parent.is_none())
        .ok_or("Missing root")?
        .id;
    let probe: BoneId = match args.get("bone") {
        Some(v) => serde_json::from_value(v.clone()).map_err(crate::err)?,
        None => root,
    };
    r.bone(probe)?;
    let start = args["start_tick"].as_i64().unwrap_or(0);
    let end = args["end_tick"].as_i64().unwrap_or(c.duration);
    if end < start || end > c.duration {
        return Err("Expected an ordered range within the clip".into());
    }
    let steps = args["samples"].as_u64().unwrap_or(25) as usize - 1;
    budget(r, steps + 1)?;
    let first = r.sample(Some(c.id), start, sel.skin)?;
    let origin = |pose: &luma_core::Pose, id| pose.world[&id].point([0., 0.]);
    let initial = origin(&first, probe);
    let mut prev = initial;
    let mut max_drift = 0f64;
    let mut path = 0f64;
    let mut max_speed = 0f64;
    let mut largest_step = 0f64;
    let mut largest_step_tick = start;
    let mut last_tick = start;
    let mut collapsed = 0;
    let mut trail = vec![];
    let mut root_delta = [0.; 2];
    let mut max_error = 0f64;
    let mut max_rotation = 0f64;
    let mut seam_bone = None;
    let mut switches = false;
    for i in 0..=steps {
        let tick = start + ((end - start) as i128 * i as i128 / steps as i128) as i64;
        let next;
        let pose = if i == 0 {
            &first
        } else {
            next = r.sample(Some(c.id), tick, sel.skin)?;
            &next
        };
        let p = origin(pose, probe);
        let shift = distance(p, prev);
        if shift > largest_step {
            largest_step = shift;
            largest_step_tick = tick;
        }
        if last_tick < tick {
            max_speed = max_speed.max(shift * TICKS_PER_SECOND as f64 / (tick - last_tick) as f64);
        }
        path += shift;
        max_drift = max_drift.max(distance(p, initial));
        prev = p;
        last_tick = tick;
        let mut degenerate = 0usize;
        for draw in &pose.draws {
            for &[i, j, k] in draw.indices.as_chunks::<3>().0 {
                let [a, b, c] = [i, j, k].map(|n| draw.vertices[n as usize]);
                let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
                degenerate += usize::from(area.abs() <= 1e-9);
            }
        }
        collapsed += degenerate;
        trail.push(json!({"tick":tick,"world":p,"draws":pose.draws.len(),"collapsed_triangles":degenerate}));
        if i == steps {
            let a = origin(&first, root);
            let b = origin(pose, root);
            root_delta = [b[0] - a[0], b[1] - a[1]];
            switches = !first
                .draws
                .iter()
                .map(|d| (d.slot, d.attachment, d.asset))
                .eq(pose.draws.iter().map(|d| (d.slot, d.attachment, d.asset)));
            for bone in &r.bones {
                let id = bone.id;
                for x in [0., bone.length] {
                    let a = first.world[&id].point([x, 0.]);
                    let b = pose.world[&id].point([x, 0.]);
                    let gap = distance(a, [b[0] - root_delta[0], b[1] - root_delta[1]]);
                    if gap > max_error {
                        max_error = gap;
                        seam_bone = Some(id);
                    }
                }
                let angle = pose.locals[&id].rotation - first.locals[&id].rotation;
                max_rotation = max_rotation.max(((angle + 180.).rem_euclid(360.) - 180.).abs());
            }
        }
    }
    let mut diagnostics = vec![];
    if collapsed > 0 {
        diagnostics.push(json!({"severity":"warning","code":"COLLAPSED_TRIANGLE","entity":c.id,"remedy":"Check mesh deformation and scale at flagged samples."}));
    }
    if args["looping"] == true && (switches || max_error > 1e-4 || max_rotation > 1e-4) {
        diagnostics.push(json!({"severity":"warning","code":"LOOP_DISCONTINUITY","entity":c.id,"remedy":"Compare endpoint poses, slot order and attachments after accounting for root travel."}));
    }
    Ok(
        json!({"document_id":s.project.id,"revision":s.revision,"rig":r.id,"clip":c.id,"skin":sel.skin,"bone":probe,
        "start_tick":start,"end_tick":end,"ticks_per_second":TICKS_PER_SECOND,"samples":trail,
        "root_delta":root_delta,"path_pixels":path,"max_drift_pixels":max_drift,"max_pixels_per_second":max_speed,
        "largest_step_pixels":largest_step,"largest_step_tick":largest_step_tick,
        "seam":{"root_relative_pixels":max_error,"worst_bone":seam_bone,"local_degrees":max_rotation,"draw_list_changed":switches},
        "collapsed_triangles":collapsed,"diagnostics":diagnostics}),
    )
}

use luma_document::{Command, Motion, motion::RecipeOptions};
pub fn recipe_args(a: &Value) -> Result<(Motion, i64, f64, RecipeOptions)> {
    let options = serde_json::from_value(a.get("options").cloned().unwrap_or(json!({})))
        .map_err(crate::err)?;
    Ok((
        serde_json::from_value(a["motion"].clone()).map_err(crate::err)?,
        a["duration"].as_i64().unwrap_or(TICKS_PER_SECOND),
        a["amplitude"].as_f64().unwrap_or(1.),
        options,
    ))
}

pub fn recipes(snapshot: Option<&Snapshot>, a: &Value) -> Result<Value> {
    let mut data = json!({"recipes":Motion::ALL.map(Motion::describe)});
    if let Some(s) = snapshot {
        let r = selection(a)?.rig(&s.project)?;
        data["document_id"] = json!(s.project.id);
        data["revision"] = json!(s.revision);
        data["rig"] = json!(r.id);
        for (i, motion) in Motion::ALL.into_iter().enumerate() {
            let mut missing = vec![];
            let mut ambiguous = vec![];
            let description = motion.describe();
            // The default planted gait also needs a mapped root and two feet.
            let gait = matches!(motion, Motion::Walk | Motion::Run);
            for &role in description
                .required
                .iter()
                .chain(description.optional.iter().filter(|_| gait))
            {
                match r
                    .bones
                    .iter()
                    .filter(|b| b.role.as_deref() == Some(role))
                    .count()
                {
                    0 => missing.push(role),
                    1 => (),
                    _ => ambiguous.push(role),
                }
            }
            let item = &mut data["recipes"][i];
            item["roles_ready"] = json!(missing.is_empty() && ambiguous.is_empty());
            item["missing"] = json!(missing);
            item["ambiguous"] = json!(ambiguous);
        }
    }
    Ok(data)
}

pub fn draft(mut s: Snapshot, a: &Value) -> Result<crate::service::Output> {
    let mut sel = selection(a)?;
    if a.get("skin").is_some() && a["preview"] != true {
        return Err("skin requires preview".into());
    }
    let r = sel.rig(&s.project)?;
    let id = luma_core::ClipId::new();
    let (motion, duration, amplitude, options) = recipe_args(a)?;
    let name = a["name"].as_str().ok_or("Missing name")?.to_owned();
    let candidate =
        luma_document::motion::draft(r, id, name, motion, duration, amplitude, options)?;
    let rig = r.id;
    let cmd = Command::AddClip {
        rig,
        clip: candidate.clip,
    };
    s.project = luma_document::Document::new(s.project, s.revision)?.apply(
        s.revision,
        std::slice::from_ref(&cmd),
        true,
    )?;
    let mut out = if a["preview"] == true {
        sel.clip = Some(id);
        crate::preview::preview(&s, &json!({"frames":8,"size":144}), sel, true)?
    } else {
        crate::service::Output::from(
            json!({"document_id":s.project.id,"revision":s.revision,"rig":rig,"clip":id}),
        )
    };
    out.data["dry_run"] = json!(true);
    out.data["command"] = json!(cmd);
    out.data["metrics"] = json!(candidate.metrics);
    Ok(out)
}
