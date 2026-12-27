//! Guarded wrappers around native edits. Decode every input and compute the
//! proposal from a snapshot, then check the same guard on the owner thread.
use super::*;
use luma_core::{AttachmentId, BoneId, Shape};
use luma_document::mesh::{self, Brush, Stroke};
use std::collections::BTreeSet;

pub(super) fn edit(host: &mut Host, name: &str, args: &Value) -> Result<Value> {
    let guard = guard(args)?;
    let s = host.read()?;
    if s.project.id != guard.document_id || s.revision != guard.expected_revision {
        return Err("REVISION_CONFLICT: active document or revision changed".into());
    }
    let dry_run = args["dry_run"] == true;
    let (command, mut result) = match name {
        "paint_weights" => paint(&s, args)?,
        "update_event" => event(&s, args)?,
        _ => return Err("UNKNOWN_TOOL".into()),
    };
    let out = host.dispatch(Request::Edit(
        guard,
        Edit::Apply {
            commands: vec![command],
            dry_run,
        },
    ))?;
    result["document_id"] = json!(out.project.id);
    result["base_revision"] = json!(s.revision);
    result["revision"] = json!(out.revision);
    result["dry_run"] = json!(dry_run);
    Ok(result)
}

fn event(s: &Snapshot, args: &Value) -> Result<(Command, Value)> {
    let sel = selection(args)?;
    let r = sel.rig(&s.project)?;
    let clip = r.clip(sel.animation(r)?)?;
    let id = field::<luma_core::KeyId>(args, "event")?;
    let original = clip
        .events
        .iter()
        .find(|e| e.id == id)
        .ok_or("Unknown event")?;
    let mut event = original.clone();
    if let Some(name) = args["name"].as_str() {
        event.name = name.into();
    }
    if let Some(tick) = args["tick"].as_i64() {
        event.tick = tick;
    }
    if args["detach_audio"] == true {
        if args.get("gain").is_some() || args.get("balance").is_some() {
            return Err(
                "INVALID_ARGUMENT: detach_audio cannot be combined with gain or balance".into(),
            );
        }
        event.audio = None;
    } else if args.get("gain").is_some() || args.get("balance").is_some() {
        let audio = event.audio.as_mut().ok_or("This event has no audio cue")?;
        if let Some(gain) = args["gain"].as_f64() {
            audio.gain = gain as f32
        }
        if let Some(balance) = args["balance"].as_f64() {
            audio.balance = balance as f32
        }
    }
    if event == *original {
        return Err("INVALID_ARGUMENT: event settings are unchanged".into());
    }
    let report = json!({"rig":r.id,"clip":clip.id,"before":original,"event":event});
    Ok((
        Command::ReplaceEvent {
            rig: r.id,
            clip: clip.id,
            event,
        },
        report,
    ))
}

fn paint(s: &Snapshot, a: &Value) -> Result<(Command, Value)> {
    let r = selection(a)?.rig(&s.project)?;
    let id: AttachmentId = field(a, "attachment")?;
    let original = r
        .attachments
        .iter()
        .find(|v| v.id == id)
        .ok_or("Unknown attachment")?;
    let owner = r
        .slots
        .iter()
        .find(|v| v.id == original.slot)
        .ok_or("Unknown slot")?
        .bone;
    let bone: BoneId = field(a, "bone")?;
    r.bone(bone)?;
    let locks: BTreeSet<BoneId> = field::<Option<_>>(a, "locked")?.unwrap_or_default();
    for &id in &locks {
        r.bone(id)?;
    }
    let mode: Brush = field(a, "mode")?;
    if (mode == Brush::Replace) != a.get("value").is_some() {
        return Err("INVALID_ARGUMENT: supply value only and always for replace".into());
    }
    let value = a["value"].as_f64().unwrap_or(1.);
    let strength = a["strength"].as_f64().unwrap_or(1.);
    let cx: f64 = field(a, "x")?;
    let cy: f64 = field(a, "y")?;
    let radius: f64 = field(a, "radius")?;
    let hardness = a["hardness"].as_f64().unwrap_or(0.);
    let falloff = |[x, y]: [f64; 2]| {
        let distance = (x - cx).hypot(y - cy) / radius;
        if distance <= hardness {
            1.
        } else if distance >= 1. {
            0.
        } else {
            (1. - distance) / (1. - hardness)
        }
    };
    let mut attachment = original.clone();
    let coverage: Vec<_> = match &attachment.shape {
        Shape::Mesh { vertices, .. } => vertices.iter().map(|v| falloff(v.position)).collect(),
        shape => shape
            .control_points()
            .ok_or("Expected a mesh owner, path, clipping or hit polygon")?
            .0
            .iter()
            .copied()
            .map(falloff)
            .collect(),
    };
    let stroke = Stroke {
        bone,
        owner,
        mode,
        locks: &locks,
        strength,
        value,
        coverage: &coverage,
    };
    match &mut attachment.shape {
        Shape::Mesh {
            vertices, indices, ..
        } => mesh::paint(vertices, indices, stroke)?,
        shape => mesh::paint_points(shape, stroke)?,
    }
    let mut count = 0;
    let mut preview = Vec::new();
    fn weights(shape: &Shape, i: usize) -> Option<&luma_core::Influences> {
        match shape {
            Shape::Mesh { vertices, .. } => Some(&vertices[i].weights),
            _ => shape.control_points()?.1.get(i),
        }
    }
    for (i, c) in coverage.iter().enumerate() {
        if *c == 0. {
            continue;
        }
        let before = weights(&original.shape, i).filter(|m| !m.is_empty());
        let after = weights(&attachment.shape, i).filter(|m| !m.is_empty());
        if before == after {
            continue;
        }
        if count < 64 {
            let influence = |col: Option<&luma_core::Influences>| {
                col.map_or(if bone == owner { 1. } else { 0. }, |m| {
                    m.get(&bone).copied().unwrap_or(0.)
                })
            };
            preview.push(json!({"index":i,"before":influence(before),"after":influence(after)}));
        }
        count += 1;
    }
    if count == 0 {
        return Err("INVALID_ARGUMENT: no weights changed. Check the local brush center, radius and locked bones".into());
    }
    Ok((
        Command::PutAttachment {
            rig: r.id,
            attachment,
        },
        json!({"rig":r.id,"attachment":id,"bone":bone,"changed_points":count,"samples":preview}),
    ))
}
