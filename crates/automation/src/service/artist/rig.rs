use super::*;
use luma_core::{Inherit, Shape, Transform};

pub(super) fn propose(r: &Rig, a: &Value) -> Result<Proposal> {
    let rig = r.id;
    let root = r
        .bones
        .iter()
        .find(|b| b.parent.is_none())
        .ok_or("Missing root")?
        .id;
    let mut commands = Vec::new();
    let mut bones = r.bones.clone();
    let mut world = r.setup_world()?;
    let mut edited = BTreeSet::new();
    let mut added = Vec::new();
    let mut roles = Vec::new();
    let mut bindings = Vec::new();
    // Resolve role changes against the original skeleton, allowing swaps.
    for change in items(a, "roles") {
        let id = bone(
            &r.bones,
            change["bone"].as_str().ok_or("Missing role target")?,
        )?
        .id;
        if !edited.insert(id) {
            return Err(format!("Duplicate role assignment for bone {id}"));
        }
        let b = bones
            .iter_mut()
            .find(|b| b.id == id)
            .ok_or("Missing bone")?;
        b.role = Some(field(change, "role")?);
        roles.push(json!({"id":id,"name":b.name,"role":b.role}));
        commands.push(Command::UpdateBone {
            rig,
            bone: b.clone(),
        });
    }
    for (i, v) in items(a, "bones").enumerate() {
        let name: String = field(v, "name")?;
        if bones.iter().any(|b| b.name == name) {
            return Err(format!(
                "bones[{i}].name {name:?} is already used. Choose a new name."
            ));
        }
        let parent = match v["parent"].as_str() {
            None => root,
            Some(q) => {
                bone(&bones, q)
                    .map_err(|e| format!("{e} Parent of bones[{i}] must exist or appear earlier."))?
                    .id
            }
        };
        let b = Bone {
            id: BoneId::new(),
            name,
            parent: Some(parent),
            length: field(v, "length")?,
            rest: Transform {
                x: v["x"].as_f64().unwrap_or(0.),
                y: v["y"].as_f64().unwrap_or(0.),
                rotation: v["rotation"].as_f64().unwrap_or(0.),
                ..Default::default()
            },
            role: field(v, "role")?,
            inherit: Inherit::Full,
        };
        world.insert(b.id, world[&parent].compose(b.rest, b.inherit));
        edited.insert(b.id);
        added.push(json!({"id":b.id,"name":b.name,"parent":parent,"role":b.role}));
        commands.push(Command::AddBone {
            rig,
            bone: b.clone(),
        });
        bones.push(b);
    }
    for b in bones.iter().filter(|b| edited.contains(&b.id)) {
        if let Some(role) = &b.role
            && bones
                .iter()
                .any(|v| v.id != b.id && v.role.as_ref() == Some(role))
        {
            return Err(format!(
                "NAME_AMBIGUOUS: Role {role:?} must identify a single bone."
            ));
        }
    }
    let mut slots = BTreeSet::new();
    for binding in items(a, "bindings") {
        let mut slot = slot(r, binding["slot"].as_str().ok_or("Missing slot")?)?.clone();
        if !slots.insert(slot.id) {
            return Err("Provide each slot binding once".into());
        }
        let target = bone(&bones, binding["bone"].as_str().ok_or("Missing bone")?)?.id;
        let preserve = binding["preserve_world"] != false;
        let previous = slot.bone;
        let grid: Option<[u32; 2]> = field(binding, "grid")?;
        let mut influences = Vec::new();
        for q in items(binding, "influences") {
            let id = bone(&bones, q.as_str().ok_or("Expected a bone reference")?)?.id;
            if influences.contains(&id) {
                return Err("Repeated influence in a binding".into());
            }
            influences.push(id);
        }
        if !influences.is_empty() && grid.is_none() {
            return Err("Supply grid [columns, rows] to bind mesh influences.".into());
        }
        if grid.is_some() && slot.attachment.is_none() {
            return Err("Activate a region on this slot before creating a mesh".into());
        }
        slot.bone = target;
        if previous != target {
            commands.push(Command::PutSlot {
                rig,
                slot: slot.clone(),
            });
        }
        for art in r.attachments.iter().filter(|v| v.slot == slot.id) {
            if !matches!(art.shape, Shape::Region { .. }) {
                return Err(format!(
                    "Slot {:?} contains non-region artwork. Inspect attachments and use apply_commands for an explicit binding.",
                    slot.name
                ));
            }
            if previous != target && preserve {
                let mut attachment = art.clone();
                let old = world[&previous] * attachment.transform.matrix();
                attachment.transform = world[&target].to_local(old, Inherit::Full)?;
                commands.push(Command::PutAttachment { rig, attachment });
            }
            if slot.attachment == Some(art.id)
                && let Some([columns, rows]) = grid
            {
                commands.push(Command::MeshGrid {
                    rig,
                    attachment: art.id,
                    columns,
                    rows,
                });
                if !influences.is_empty() {
                    commands.push(Command::Bind {
                        rig,
                        attachment: art.id,
                        bones: influences.clone(),
                    });
                }
            }
            if commands.len() > 256 {
                return Err(
                    "Binding exceeds 256 edits. Split the slots into smaller groups.".into(),
                );
            }
        }
        bindings.push(json!({"slot":slot.id,"name":slot.name,"bone":slot.bone,"attachment":slot.attachment,"preserve_world":preserve,"grid":grid,"influences":influences}));
    }
    Ok(Proposal {
        commands,
        clip: None,
        details: json!({"bones":added,"roles":roles,"bindings":bindings}),
    })
}
