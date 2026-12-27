//! Direct incoming and outgoing references. Walk typed fields, including
//! keys and weights, so a UUID in a display name is never treated as a link.
use super::*;
use luma_core::{Shape, Solver, Target, Value as KeyValue};

pub(super) fn inspect(s: &Snapshot, args: &Value) -> Result<Value> {
    let id: Uuid = field(args, "entity")?;
    let offset = args["offset"].as_u64().unwrap_or(0);
    let limit = args["limit"].as_u64().unwrap_or(64);
    let direction = args["direction"].as_str().unwrap_or("both");
    let mut items = Vec::new();
    let mut total = 0;
    let mut found = s.project.id.0 == id;
    let mut edge = |from: Uuid, to: Uuid, relation: &str| {
        let side = if from == id {
            "outgoing"
        } else if to == id {
            "incoming"
        } else {
            return;
        };
        found = true;
        if direction != "both" && direction != side {
            return;
        }
        if (offset..offset + limit).contains(&total) {
            items.push(json!({"from":from,"to":to,"relation":relation,"direction":side}));
        }
        total += 1;
    };
    let p = &s.project;
    for a in &p.assets {
        edge(p.id.0, a.id.0, "asset");
    }
    for r in &p.rigs {
        edge(p.id.0, r.id.0, "rig");
        for b in &r.bones {
            edge(r.id.0, b.id.0, "bone");
            if let Some(parent) = b.parent {
                edge(b.id.0, parent.0, "parent");
            }
        }
        for slot in &r.slots {
            edge(r.id.0, slot.id.0, "slot");
            edge(slot.id.0, slot.bone.0, "bound_to");
            if let Some(attachment) = slot.attachment {
                edge(slot.id.0, attachment.0, "setup_attachment");
            }
        }
        for a in &r.attachments {
            let owner = a.id.0;
            edge(r.id.0, owner, "attachment");
            edge(owner, a.slot.0, "slot_owner");
            match &a.shape {
                Shape::Mesh {
                    asset, vertices, ..
                } => {
                    edge(owner, asset.0, "texture");
                    for v in vertices {
                        edge(owner, v.id.0, "vertex");
                        for bone in v.weights.keys() {
                            edge(v.id.0, bone.0, "influence");
                        }
                    }
                }
                Shape::Linked { asset, source, .. } => {
                    edge(owner, asset.0, "texture");
                    edge(owner, source.0, "mesh_source");
                }
                Shape::Region { asset, .. } => edge(owner, asset.0, "texture"),
                Shape::Sequence { assets, .. } => {
                    for asset in assets {
                        edge(owner, asset.0, "frame");
                    }
                }
                Shape::Clip {
                    end: Some(slot), ..
                } => edge(owner, slot.0, "end_slot"),
                Shape::Clip { .. } | Shape::Hit { .. } | Shape::Path { .. } | Shape::Point => (),
            }
            if let Some((_, weights)) = a.shape.control_points() {
                let bones = weights
                    .iter()
                    .flat_map(|w| w.keys())
                    .collect::<std::collections::BTreeSet<_>>();
                for bone in bones {
                    edge(owner, bone.0, "control_influence");
                }
            }
        }
        for skin in &r.skins {
            let owner = skin.id.0;
            edge(r.id.0, owner, "skin");
            for (from, to) in &skin.mappings {
                edge(owner, from.0, "placeholder");
                edge(owner, to.0, "replacement");
            }
            for b in &skin.bones {
                edge(owner, b.0, "active_bone");
            }
            for c in &skin.constraints {
                edge(owner, c.0, "active_constraint");
            }
        }
        for c in &r.constraints {
            let owner = c.id.0;
            edge(r.id.0, owner, "constraint");
            let bone = match c.solver {
                Solver::IkChain {
                    bone, tip, target, ..
                } => {
                    edge(owner, tip.0, "chain_tip");
                    edge(owner, target.0, "target");
                    bone
                }
                Solver::Ik {
                    bone,
                    child,
                    target,
                    ..
                } => {
                    if let Some(b) = child {
                        edge(owner, b.0, "chain_tip");
                    }
                    edge(owner, target.0, "target");
                    bone
                }
                Solver::Copy { bone, target, .. } | Solver::Transform { bone, target, .. } => {
                    edge(owner, target.0, "target");
                    bone
                }
                Solver::PathChain {
                    bone, path, tip, ..
                } => {
                    edge(owner, path.0, "path");
                    edge(owner, tip.0, "chain_tip");
                    bone
                }
                Solver::Follow { bone, path, .. } => {
                    edge(owner, path.0, "path");
                    bone
                }
                Solver::Dynamics {
                    bone, force_bone, ..
                }
                | Solver::Physics {
                    bone, force_bone, ..
                } => {
                    if let Some(b) = force_bone {
                        edge(owner, b.0, "force_bone");
                    }
                    bone
                }
                Solver::Spring { bone, .. } => bone,
                Solver::Slider { source, clip, .. } | Solver::Driver { source, clip, .. } => {
                    edge(owner, clip.0, "driven_clip");
                    edge(owner, source.0, "driver");
                    continue;
                }
            };
            edge(owner, bone.0, "constrained_bone");
        }
        for clip in &r.clips {
            edge(r.id.0, clip.id.0, "clip");
            for e in &clip.events {
                edge(clip.id.0, e.id.0, "event");
            }
            for t in &clip.tracks {
                let owner = t.id.0;
                edge(clip.id.0, owner, "track");
                let target = match t.target {
                    Target::Bone { bone, .. } => Some(bone.0),
                    Target::Tint { slot } | Target::Dark { slot } | Target::Attachment { slot } => {
                        Some(slot.0)
                    }
                    Target::Sequence { attachment } | Target::Deform { attachment } => {
                        Some(attachment.0)
                    }
                    Target::Mix { constraint } | Target::Parameter { constraint, .. } => {
                        Some(constraint.0)
                    }
                    Target::Order => None,
                };
                if let Some(to) = target {
                    edge(owner, to, "property_target");
                }
                for k in &t.keys {
                    edge(owner, k.id.0, "key");
                    match &k.value {
                        KeyValue::Attachment(Some(a)) => edge(k.id.0, a.0, "keyed_attachment"),
                        KeyValue::Order(order) => {
                            for slot in order {
                                edge(k.id.0, slot.0, "draw_order");
                            }
                        }
                        _ => (),
                    }
                }
            }
        }
    }
    if !found {
        return Err("ENTITY_NOT_FOUND: no entity with that ID".into());
    }
    Ok(
        json!({"document_id":p.id,"revision":s.revision,"entity":id,"offset":offset,"total":total,
        "items":items,"next_offset":(offset+limit<total).then_some(offset+limit)}),
    )
}
