//! Compare native IDs, never display names or serialized art. Changed parents
//! remain visible when their child collections change. Bound the reply while
//! still counting every change, including key, event and vertex IDs.
use super::*;
use luma_core::Project;
use std::collections::BTreeMap;

fn walk<'a, T: PartialEq>(
    old: &'a [T],
    new: &'a [T],
    id: impl Fn(&T) -> Uuid,
    mut visit: impl FnMut(Uuid, &'static str, Option<&'a T>, Option<&'a T>),
) {
    let mut by_id = old
        .iter()
        .enumerate()
        .map(|(i, x)| (id(x), (i, x)))
        .collect::<BTreeMap<_, _>>();
    for (i, item) in new.iter().enumerate() {
        let key = id(item);
        match by_id.remove(&key) {
            None => visit(key, "created", None, Some(item)),
            Some((_, old)) if old != item => visit(key, "changed", Some(old), Some(item)),
            Some((before, old)) if before != i => visit(key, "moved", Some(old), Some(item)),
            _ => (),
        }
    }
    for (key, (_, item)) in by_id {
        visit(key, "removed", Some(item), None);
    }
}

pub(super) fn compare(before: &Project, after: &Project, args: &Value) -> Value {
    let offset = args["offset"].as_u64().unwrap_or(0);
    let limit = args["limit"].as_u64().unwrap_or(128);
    let mut total = 0u64;
    let mut items = Vec::new();
    let mut row = |kind: &str, id: Uuid, parent: Uuid, status: &str| {
        if (offset..offset + limit).contains(&total) {
            items.push(json!({"kind":kind,"id":id,"parent":parent,"change":status}));
        }
        total += 1;
    };
    walk(
        &before.assets,
        &after.assets,
        |a| a.id.0,
        |id, status, _, _| row("asset", id, after.id.0, status),
    );
    walk(
        &before.rigs,
        &after.rigs,
        |r| r.id.0,
        |id, status, old, new| {
            row("rig", id, after.id.0, status);
            let empty = luma_core::Rig::default();
            let old = old.unwrap_or(&empty);
            let new = new.unwrap_or(&empty);
            walk(
                &old.bones,
                &new.bones,
                |x| x.id.0,
                |x, s, _, _| row("bone", x, id, s),
            );
            walk(
                &old.slots,
                &new.slots,
                |x| x.id.0,
                |x, s, _, _| row("slot", x, id, s),
            );
            walk(
                &old.constraints,
                &new.constraints,
                |x| x.id.0,
                |x, s, _, _| row("constraint", x, id, s),
            );
            walk(
                &old.skins,
                &new.skins,
                |x| x.id.0,
                |x, s, _, _| row("skin", x, id, s),
            );
            walk(
                &old.attachments,
                &new.attachments,
                |x| x.id.0,
                |x, s, a, b| {
                    row("attachment", x, id, s);
                    fn vertices(a: Option<&luma_core::Attachment>) -> &[luma_core::Vertex] {
                        match a.map(|v| &v.shape) {
                            Some(luma_core::Shape::Mesh { vertices, .. }) => vertices,
                            _ => &[],
                        }
                    }
                    walk(
                        vertices(a),
                        vertices(b),
                        |v| v.id.0,
                        |v, s, _, _| row("vertex", v, x, s),
                    );
                },
            );
            walk(
                &old.clips,
                &new.clips,
                |x| x.id.0,
                |x, s, a, b| {
                    row("clip", x, id, s);
                    walk(
                        a.map_or(&[][..], |c| &c.events),
                        b.map_or(&[][..], |c| &c.events),
                        |ev| ev.id.0,
                        |e, s, _, _| row("event", e, x, s),
                    );
                    walk(
                        a.map_or(&[][..], |c| &c.tracks),
                        b.map_or(&[][..], |c| &c.tracks),
                        |t| t.id.0,
                        |t, s, a, b| {
                            row("track", t, x, s);
                            walk(
                                a.map_or(&[][..], |t| &t.keys),
                                b.map_or(&[][..], |t| &t.keys),
                                |k| k.id.0,
                                |k, s, _, _| row("key", k, t, s),
                            );
                        },
                    );
                },
            );
        },
    );
    json!({"offset":offset,"total":total,"items":items,
        "next_offset":(offset+limit<total).then_some(offset+limit),"name_changed":before.name!=after.name})
}
