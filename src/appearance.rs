//! Slot assignment, discrete switches, tint keys and alternate skin mappings.
use crate::{Shared, panels::*, session::State};
use gtk::{Box as Panel, prelude::*};
use luma_core::*;
use luma_document::Command;

fn keyed(s: &State, target: Target) -> Option<Value> {
    s.clip()?
        .tracks
        .iter()
        .find(|t| t.target == target)?
        .sample(s.tick)
}
fn set_key(s: &mut State, target: Target, value: Value) -> Result<()> {
    let clip = s.clip.ok_or("Select a clip")?;
    s.apply(&[Command::Key {
        rig: s.rig,
        clip,
        target,
        tick: s.tick,
        value,
        curve: s.curve,
    }])
}
pub fn rebind(s: &mut State, id: SlotId, bone: BoneId) -> Result<()> {
    if s.clip.is_some() {
        return Err("Rebind slots in setup".into());
    }
    let r = s.rig();
    let mut slot = r
        .slots
        .iter()
        .find(|s| s.id == id)
        .ok_or("Unknown slot")?
        .clone();
    let world = r.setup_world()?;
    let relative = world.get(&bone).ok_or("Unknown bone")?.inverse()? * world[&slot.bone];
    let mut cmds = vec![];
    for a in r.attachments.iter().filter(|a| a.slot == id) {
        let mut attachment = a.clone();
        attachment.transform = (relative * a.transform.matrix()).decompose();
        cmds.push(Command::PutAttachment {
            rig: s.rig,
            attachment,
        });
    }
    slot.bone = bone;
    cmds.push(Command::PutSlot { rig: s.rig, slot });
    s.apply(&cmds)?;
    s.select(bone);
    Ok(())
}

pub fn slots(panel: &Panel, st: &Shared, s: &State) {
    let r = s.rig();
    for slot in r.slots.iter().filter(|v| v.bone == s.bone) {
        let id = slot.id;
        let target = Target::Attachment { slot: id };
        let current = match keyed(s, target) {
            Some(Value::Attachment(id)) => id,
            _ => slot.attachment,
        };
        let mut names = vec!["Hidden".to_string()];
        let mut ids = vec![None];
        for a in r.attachments.iter().filter(|a| a.slot == id) {
            names.push(a.name.clone());
            ids.push(Some(a.id))
        }
        title(
            panel,
            &format!(
                "{}   /   {}",
                if s.clip.is_some() { "KEY SLOT" } else { "SLOT" },
                slot.name
            ),
        );
        let index = ids.iter().position(|v| *v == current).unwrap_or(0);
        let values = ids.clone();
        let def = slot.clone();
        choice(panel, st, "Slot attachment", &names, index, move |s, i| {
            if s.clip.is_some() {
                set_key(s, target, Value::Attachment(values[i]))
            } else {
                let mut slot = def.clone();
                slot.attachment = values[i];
                s.apply(&[Command::PutSlot { rig: s.rig, slot }])
            }
        });
        let tint = Target::Tint { slot: id };
        let color = match keyed(s, tint) {
            Some(Value::Color(v)) => v,
            _ => slot.color,
        };
        let shadow = Target::Dark { slot: id };
        let dark = match keyed(s, shadow) {
            Some(Value::Color(v)) => v,
            _ => slot.dark,
        };
        for (label, property, initial) in [("RGBA", tint, color), ("Dark", shadow, dark)] {
            let next = slot.clone();
            field(
                panel,
                st,
                label,
                &initial
                    .map(|v| format!("{:02x}", (v * 255.).round() as u8))
                    .join(""),
                move |s, v| {
                    let v = v.trim_start_matches('#');
                    if v.len() != 8 || !v.bytes().all(|b| b.is_ascii_hexdigit()) {
                        return Err(
                            "Enter eight hex digits. Dark uses the last byte as strength".into(),
                        );
                    }
                    let rgba = u32::from_str_radix(v, 16)
                        .map_err(|_| "Invalid RGBA")?
                        .to_be_bytes()
                        .map(|b| f64::from(b) / 255.);
                    if s.clip.is_some() {
                        set_key(s, property, Value::Color(rgba))
                    } else {
                        let mut slot = next.clone();
                        if property == shadow {
                            slot.dark = rgba
                        } else {
                            slot.color = rgba
                        }
                        s.apply(&[Command::PutSlot { rig: s.rig, slot }])
                    }
                },
            );
        }
        if s.clip.is_some() {
            let line = row();
            button(&line, st, "Key current", move |s| {
                set_key(s, target, Value::Attachment(current))
            })
            .set_hexpand(true);
            button(&line, st, "Key dark", move |s| {
                set_key(s, shadow, Value::Color(dark))
            })
            .set_hexpand(true);
            button(&line, st, "Key tint", move |s| {
                set_key(s, tint, Value::Color(color))
            })
            .set_hexpand(true);
            panel.append(&line);
            continue;
        }
        title(panel, "OWNER   /   PRESERVE WORLD");
        let bone_ids = r.bones.iter().map(|b| b.id).collect::<Vec<_>>();
        choice(
            panel,
            st,
            "Attachment owner bone",
            &r.bones.iter().map(|b| b.name.clone()).collect::<Vec<_>>(),
            bone_ids.iter().position(|b| *b == s.bone).unwrap_or(0),
            move |s, i| rebind(s, id, bone_ids[i]),
        );
        let blend = [Blend::Normal, Blend::Add, Blend::Multiply, Blend::Screen];
        let def = slot.clone();
        choice(
            panel,
            st,
            "Blend mode",
            &blend.map(|b| format!("{b:?}")),
            blend.iter().position(|v| *v == slot.blend).unwrap_or(0),
            move |s, i| {
                let mut slot = def.clone();
                slot.blend = blend[i];
                s.apply(&[Command::PutSlot { rig: s.rig, slot }])
            },
        );
        if names.len() > 1
            && let Some(skin) = r.skins.iter().find(|skin| Some(skin.id) == s.skin)
        {
            mapping_panel(panel, st, skin, names, ids, index);
        }
        let mut options = vec!["Add art variant…".to_string()];
        options.extend(s.doc.project().assets.iter().map(|a| a.name.clone()));
        choice(
            panel,
            st,
            "Add artwork variant",
            &options,
            0,
            move |s, i| {
                if i == 0 {
                    return Ok(());
                }
                let asset = s.doc.project().assets.get(i - 1).ok_or("Missing asset")?;
                let attachment = Attachment {
                    id: AttachmentId::new(),
                    name: format!("{} {}", asset.name, s.rig().attachments.len() + 1),
                    slot: id,
                    transform: Transform::default(),
                    shape: Shape::Region {
                        asset: asset.id,
                        width: asset.width as f64,
                        height: asset.height as f64,
                    },
                };
                s.apply(&[Command::PutAttachment {
                    rig: s.rig,
                    attachment,
                }])
            },
        );
    }
}

fn set_mapping(
    s: &mut State,
    id: SkinId,
    logical: AttachmentId,
    replacement: Option<AttachmentId>,
) -> Result<()> {
    let mut skin = s
        .rig()
        .skins
        .iter()
        .find(|v| v.id == id)
        .ok_or("Missing skin")?
        .clone();
    if skin.mappings.get(&logical).copied() == replacement {
        return Ok(());
    }
    if let Some(other) = replacement {
        skin.mappings.insert(logical, other);
    } else {
        skin.mappings.remove(&logical);
    }
    s.apply(&[Command::PutSkin { rig: s.rig, skin }])
}

// The logical attachment can also be shown by an animation key, even when
// this slot is hidden in setup. Changing the source only inspects its mapping.
fn mapping_panel(
    panel: &Panel,
    st: &Shared,
    skin: &Skin,
    mut names: Vec<String>,
    ids: Vec<Option<AttachmentId>>,
    index: usize,
) {
    let skin_id = skin.id;
    names[0] = "Inherit previous skin or base".into();
    let labels = names.iter().map(String::as_str).collect::<Vec<_>>();
    let source = gtk::DropDown::from_strings(&labels[1..]);
    let target = gtk::DropDown::from_strings(&labels);
    source.set_enable_search(true);
    target.set_enable_search(true);
    let positions = ids
        .iter()
        .enumerate()
        .filter_map(|(i, &id)| id.map(|id| (id, i as u32)))
        .collect::<std::collections::BTreeMap<_, _>>();
    let current = ids
        .iter()
        .skip(1)
        .map(|id| {
            id.and_then(|id| skin.mappings.get(&id))
                .and_then(|id| positions.get(id))
                .copied()
                .unwrap_or(0)
        })
        .collect::<Vec<_>>();
    let selected = index.saturating_sub(1);
    source.set_selected(selected as u32);
    target.set_selected(current[selected]);
    let linked = target.clone();
    source.connect_selected_notify(move |list| {
        if let Some(&i) = current.get(list.selected() as usize) {
            linked.set_selected(i);
        }
    });
    title(panel, "SKIN OVERRIDE   /   FROM");
    pack(panel, &source);
    title(panel, "REPLACE WITH");
    pack(panel, &target);
    button(panel, st, "Apply mapping", move |s| {
        let logical = ids
            .get(1 + source.selected() as usize)
            .copied()
            .flatten()
            .ok_or("Select a logical attachment")?;
        let replacement = ids
            .get(target.selected() as usize)
            .copied()
            .ok_or("Select a replacement")?;
        set_mapping(s, skin_id, logical, replacement)
    });
}

// The pin order belongs to the viewport. Saving a combination creates an
// independent skin that the image exporter can select by one stable ID.
fn combined(
    s: &State,
) -> (
    std::collections::BTreeMap<AttachmentId, AttachmentId>,
    usize,
) {
    let mut merged = std::collections::BTreeMap::new();
    let mut conflicts = 0;
    for id in s.active_skins() {
        if let Some(skin) = s.rig().skins.iter().find(|v| v.id == id) {
            for (&source, &target) in &skin.mappings {
                if merged
                    .insert(source, target)
                    .is_some_and(|prior| prior != target)
                {
                    conflicts += 1;
                }
            }
        }
    }
    (merged, conflicts)
}

// Linked meshes can opt into the source's deformation track. Independent
// variants use their own geometry even when vertex counts happen to match.
fn independent_deforms(
    s: &State,
    mappings: &std::collections::BTreeMap<AttachmentId, AttachmentId>,
) -> usize {
    let rig = s.rig();
    let deformation_tracks = rig
        .clips
        .iter()
        .flat_map(|c| &c.tracks)
        .filter_map(|track| match track.target {
            Target::Deform { attachment } => Some(attachment),
            _ => None,
        })
        .collect::<std::collections::BTreeSet<_>>();
    let owners = rig
        .attachments
        .iter()
        .map(|a| {
            (
                a.id,
                match a.shape {
                    Shape::Linked {
                        source,
                        share_deform: true,
                        ..
                    } => source,
                    _ => a.id,
                },
            )
        })
        .collect::<std::collections::BTreeMap<_, _>>();
    mappings
        .iter()
        .filter(|(logical, replacement)| {
            let (Some(a), Some(b)) = (owners.get(logical), owners.get(replacement)) else {
                return false;
            };
            a != b && deformation_tracks.contains(a)
        })
        .count()
}

pub(crate) fn select_skin(s: &mut State, id: Option<SkinId>) -> Result<()> {
    if let Some(id) = id
        && !s.rig().skins.iter().any(|v| v.id == id)
    {
        return Err("Missing skin".into());
    }
    let was = s.skin;
    s.skin = id;
    if let Err(e) = s.pose(s.tick) {
        s.skin = was;
        return Err(e);
    }
    s.refresh();
    Ok(())
}
fn toggle_pin(s: &mut State, id: SkinId) -> Result<()> {
    let old = s.skin_stack.clone();
    if let Some(i) = s.skin_stack.iter().position(|&skin| skin == id) {
        s.skin_stack.remove(i);
    } else {
        if s.skin_stack.len() >= 63 {
            return Err("Keep at most 63 pinned skins".into());
        }
        s.skin_stack.push(id);
    }
    if let Err(e) = s.pose(s.tick) {
        s.skin_stack = old;
        return Err(e);
    }
    s.refresh();
    Ok(())
}
fn reorder_pin(s: &mut State, i: usize, j: usize) -> Result<()> {
    if i >= s.skin_stack.len() || j >= s.skin_stack.len() {
        return Err("Pin order changed".into());
    }
    s.skin_stack.swap(i, j);
    if let Err(e) = s.pose(s.tick) {
        s.skin_stack.swap(i, j);
        return Err(e);
    }
    s.refresh();
    Ok(())
}
fn skin_name(name: &str) -> Result<String> {
    let parts = name.split('/').map(str::trim).collect::<Vec<_>>();
    if parts.len() > 32
        || parts
            .iter()
            .any(|n| n.is_empty() || *n == "." || *n == ".." || n.chars().any(char::is_control))
    {
        return Err("Use a skin or folder/skin name without empty path segments".into());
    }
    Ok(parts.join("/"))
}
fn add_skin(s: &mut State, name: &str, sources: &[SkinId]) -> Result<()> {
    let id = SkinId::new();
    let mut skin = Skin {
        id,
        name: skin_name(name)?,
        mappings: Default::default(),
        bones: Default::default(),
        constraints: Default::default(),
    };
    for source in sources {
        let src = s
            .rig()
            .skins
            .iter()
            .find(|v| v.id == *source)
            .ok_or("Missing skin")?;
        skin.mappings.extend(&src.mappings);
        skin.bones.extend(&src.bones);
        skin.constraints.extend(&src.constraints);
    }
    s.apply(&[Command::PutSkin { rig: s.rig, skin }])?;
    s.skin = Some(id);
    Ok(())
}
fn next_name(s: &State, base: &str) -> String {
    let mut n = 1;
    loop {
        let name = if n == 1 {
            base.to_owned()
        } else {
            format!("{base} {n}")
        };
        if !s.rig().skins.iter().any(|v| v.name == name) {
            return name;
        }
        n += 1;
    }
}
fn copy_skin(s: &mut State, id: SkinId) -> Result<()> {
    let skin = s
        .rig()
        .skins
        .iter()
        .find(|v| v.id == id)
        .ok_or("Missing skin")?;
    let name = next_name(s, &format!("{} copy", skin.name));
    add_skin(s, &name, &[id])
}
fn merge_skin(s: &mut State) -> Result<()> {
    let sources = s.active_skins();
    if sources.is_empty() {
        return Err("Select a skin first".into());
    }
    let name = next_name(s, "Combined");
    add_skin(s, &name, &sources)?;
    s.skin_stack.clear();
    Ok(())
}
fn reorder_skin(s: &mut State, id: SkinId, offset: isize) -> Result<()> {
    let mut order = s.rig().skins.iter().map(|v| v.id).collect::<Vec<_>>();
    let i = order.iter().position(|&v| v == id).ok_or("Missing skin")?;
    let j = i
        .checked_add_signed(offset)
        .filter(|&j| j < order.len())
        .ok_or("Already at the end of the list")?;
    order.swap(i, j);
    s.apply(&[Command::OrderSkins { rig: s.rig, order }])
}
fn rename_skin(s: &mut State, id: SkinId, name: &str) -> Result<()> {
    let mut skin = s
        .rig()
        .skins
        .iter()
        .find(|v| v.id == id)
        .ok_or("Missing skin")?
        .clone();
    skin.name = skin_name(name)?;
    s.apply(&[Command::PutSkin { rig: s.rig, skin }])
}
fn rename_folder(s: &mut State, folder: &str, path: &str) -> Result<()> {
    let prefix = format!("{folder}/");
    let mut cmds = vec![];
    let dir = if path.is_empty() {
        String::new()
    } else {
        format!("{}/", skin_name(path)?)
    };
    for skin in &s.rig().skins {
        if let Some(inner) = skin.name.strip_prefix(&prefix) {
            let mut renamed = skin.clone();
            renamed.name = skin_name(&format!("{dir}{inner}"))?;
            cmds.push(Command::PutSkin {
                rig: s.rig,
                skin: renamed,
            });
        }
    }
    s.apply(&cmds)
}

fn dependencies(panel: &Panel, st: &Shared, s: &State, skin: &Skin) {
    let id = skin.id;
    let label = format!(
        "Members   {} bones, {} solvers",
        skin.bones.len(),
        skin.constraints.len()
    );
    let expander = gtk::Expander::new(Some(&label));
    let form = column();
    let help = text(
        "Members run only while one of their skins is active. Removing the last membership makes that item shared.",
    );
    help.set_wrap(true);
    help.set_ellipsize(gtk::pango::EllipsizeMode::None);
    form.append(&help);
    let change = std::rc::Rc::new(std::cell::RefCell::new(skin.clone()));
    if s.bone().parent.is_some() {
        let branch = gtk::CheckButton::with_label("Include selected bone and descendants");
        let bone = s.bone;
        branch.set_active(skin.bones.contains(&bone));
        let draft = change.clone();
        let subtree = s.rig().skin_branch(bone).unwrap_or_default();
        branch.connect_toggled(move |widget| {
            let mut draft = draft.borrow_mut();
            for &member in &subtree {
                if widget.is_active() {
                    draft.bones.insert(member);
                } else {
                    draft.bones.remove(&member);
                }
            }
        });
        form.append(&branch);
    } else {
        form.append(&text("Select a child bone to include its branch."));
    }
    if !skin.bones.is_empty() {
        let names = s
            .rig()
            .bones
            .iter()
            .filter(|b| skin.bones.contains(&b.id))
            .map(|b| b.name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let current = text(&names);
        current.set_tooltip_text(Some(&names));
        form.append(&current);
    }
    if !s.rig().constraints.is_empty() {
        let names = s
            .rig()
            .constraints
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>();
        let ids = s.rig().constraints.iter().map(|c| c.id).collect::<Vec<_>>();
        let list = gtk::DropDown::from_strings(&names);
        list.set_enable_search(true);
        let include = gtk::CheckButton::with_label("Include this constraint");
        include.set_active(skin.constraints.contains(&ids[0]));
        let button = include.clone();
        let choices = ids.clone();
        let draft = change.clone();
        list.connect_selected_notify(move |list| {
            if let Some(id) = choices.get(list.selected() as usize) {
                let checked = draft.borrow().constraints.contains(id);
                button.set_active(checked);
            }
        });
        let picker = list.downgrade();
        let draft = change.clone();
        include.connect_toggled(move |button| {
            if let Some(list) = picker.upgrade()
                && let Some(&id) = ids.get(list.selected() as usize)
            {
                if button.is_active() {
                    draft.borrow_mut().constraints.insert(id);
                } else {
                    draft.borrow_mut().constraints.remove(&id);
                }
            }
        });
        form.append(&list);
        form.append(&include);
    }
    let revision = s.doc.revision();
    button(&form, st, "Apply dependencies", move |s| {
        if s.skin != Some(id) || s.doc.revision() != revision || s.clip.is_some() {
            return Err("Skin changed. Reopen the membership controls.".into());
        }
        let skin = change.borrow().clone();
        if s.rig().skins.contains(&skin) {
            return Ok(());
        }
        s.apply(&[Command::PutSkin { rig: s.rig, skin }])
    });
    expander.set_child(Some(&form));
    panel.append(&expander);
}

pub(crate) fn skins(panel: &Panel, st: &Shared, s: &State) {
    let r = s.rig();
    title(panel, "SKIN");
    let mut labels = vec![if s.skin_stack.is_empty() {
        "Base".to_owned()
    } else {
        "Pinned only".to_owned()
    }];
    labels.extend(r.skins.iter().map(|v| v.name.replace('/', "  /  ")));
    let current = r.skins.iter().position(|v| Some(v.id) == s.skin);
    choice(
        panel,
        st,
        "Active skin",
        &labels,
        current.map_or(0, |i| i + 1),
        |s, i| {
            let id = s.rig().skins.get(i.wrapping_sub(1)).map(|v| v.id);
            select_skin(s, id)
        },
    );
    let mut folders = std::collections::BTreeMap::<String, SkinId>::new();
    for v in &r.skins {
        for (i, _) in v.name.match_indices('/') {
            folders.entry(v.name[..i].to_owned()).or_insert(v.id);
        }
    }
    if !folders.is_empty() {
        let mut names = vec!["Go to folder…".to_owned()];
        names.extend(folders.keys().map(|name| name.replace('/', "  /  ")));
        let ids = folders.values().copied().collect::<Vec<_>>();
        choice(panel, st, "Skin folder", &names, 0, move |s, i| {
            if i == 0 {
                return Ok(());
            }
            select_skin(s, Some(ids[i - 1]))
        });
    }
    if let Some(i) = current {
        let skin = &r.skins[i];
        let id = skin.id;
        let pinned = s.skin_stack.contains(&id);
        let label = if pinned {
            "Unpin current skin"
        } else {
            "Pin current skin"
        };
        button(panel, st, label, move |s| toggle_pin(s, id))
            .set_tooltip_text(Some("Pinned skins remain in the preview as you choose other skins. The last matching mapping wins."));
    }
    let (mappings, conflicts) = combined(s);
    if !mappings.is_empty() {
        let skipped = independent_deforms(s, &mappings);
        if skipped > 0 {
            let warning = text(&format!("{skipped} variants skip source deformation"));
            warning.add_css_class("warn");
            warning.set_tooltip_text(Some("These replacements use independent deformation. Create a mesh link with shared deformation to follow the source keys."));
            panel.append(&warning);
        }
    }
    if !s.skin_stack.is_empty() {
        title(panel, "PINNED    /    LAST WINS");
        for (i, &id) in s.skin_stack.iter().enumerate() {
            let Some(skin) = r.skins.iter().find(|v| v.id == id) else {
                continue;
            };
            let line = row();
            let select = button(&line, st, "", move |s| select_skin(s, Some(id)));
            select.set_child(Some(&text(&skin.name)));
            select.set_hexpand(true);
            for (label, j) in [("↑", i.wrapping_sub(1)), ("↓", i + 1)] {
                button(&line, st, label, move |s| reorder_pin(s, i, j))
                    .set_sensitive(j < s.skin_stack.len());
            }
            button(&line, st, "×", move |s| toggle_pin(s, id))
                .set_tooltip_text(Some("Unpin this skin"));
            panel.append(&line);
        }
        if conflicts > 0 {
            let warning = text(&format!("{conflicts} overridden mappings"));
            warning.add_css_class("warn");
            warning.set_tooltip_text(Some("Multiple visible skins replace the same logical attachment. The last match wins. An unpinned selection is last."));
            panel.append(&warning);
        }
        let line = row();
        button(&line, st, "Clear preview", |s| {
            s.skin_stack.clear();
            select_skin(s, None)
        })
        .set_hexpand(true);
        if s.clip.is_none() {
            button(&line, st, "Save combined", merge_skin).set_hexpand(true);
        }
        panel.append(&line);
    }
    if s.clip.is_some() {
        return;
    }
    field(panel, st, "New skin", "", |s, name| add_skin(s, name, &[]));
    if let Some(i) = current {
        let skin = &r.skins[i];
        let id = skin.id;
        field(panel, st, "Skin path", &skin.name, move |s, v| {
            rename_skin(s, id, v)
        });
        if let Some((folder, _)) = skin.name.rsplit_once('/') {
            let name = folder.to_owned();
            field(panel, st, "Move folder", folder, move |s, v| {
                rename_folder(s, &name, v)
            });
        }
        let line = row();
        button(&line, st, "Copy", move |s| copy_skin(s, id)).set_hexpand(true);
        button(&line, st, "↑", move |s| reorder_skin(s, id, -1)).set_sensitive(i > 0);
        button(&line, st, "↓", move |s| reorder_skin(s, id, 1))
            .set_sensitive(i + 1 < r.skins.len());
        button(&line, st, "Remove", move |s| {
            s.apply(&[Command::DeleteSkin { rig: s.rig, id }])
        })
        .set_tooltip_text(Some(
            "Remove this skin. Artwork remains in its slot. Members with no other skins become shared. Undo restores the skin.",
        ));
        panel.append(&line);
        panel.append(&text(&format!("{} slot overrides", skin.mappings.len())));
        dependencies(panel, st, s, skin);
    }
}

#[derive(Clone, Copy)]
enum Move {
    Up,
    Down,
    Front,
    Back,
}
fn move_slots(s: &mut State, direction: Move) -> Result<()> {
    let mut order = crate::panels::slot_order(s);
    let initial = order.clone();
    let group = s
        .rig()
        .slots
        .iter()
        .filter(|slot| s.is_selected(slot.bone))
        .map(|slot| slot.id)
        .collect::<std::collections::BTreeSet<_>>();
    if group.is_empty() {
        return Err("Select bones with slots".into());
    }
    match direction {
        Move::Front => order.sort_by_key(|id| group.contains(id)),
        Move::Back => order.sort_by_key(|id| !group.contains(id)),
        Move::Up => {
            for i in (1..order.len()).rev() {
                if group.contains(&order[i - 1]) && !group.contains(&order[i]) {
                    order.swap(i - 1, i)
                }
            }
        }
        Move::Down => {
            for i in 1..order.len() {
                if group.contains(&order[i]) && !group.contains(&order[i - 1]) {
                    order.swap(i - 1, i)
                }
            }
        }
    }
    if order == initial {
        return Err("Already at the limit".into());
    }
    let cmd = if let Some(clip) = s.clip {
        Command::Key {
            rig: s.rig,
            clip,
            target: Target::Order,
            tick: s.tick,
            value: Value::Order(order),
            curve: Curve::Step,
        }
    } else {
        Command::DrawOrder { rig: s.rig, order }
    };
    s.apply(&[cmd])
}
pub(crate) fn group_order(panel: &Panel, st: &Shared, s: &State) {
    let count = s
        .rig()
        .slots
        .iter()
        .filter(|v| s.is_selected(v.bone))
        .count();
    if count == 0 || count == s.rig().slots.len() {
        return;
    }
    let line = row();
    for (label, direction) in [
        ("Back", Move::Back),
        ("↓", Move::Down),
        ("↑", Move::Up),
        ("Front", Move::Front),
    ] {
        let b = button(&line, st, label, move |s| move_slots(s, direction));
        b.set_tooltip_text(Some(&format!(
            "Move {count} slots on selected bones. In Animate this creates a step key."
        )));
        b.set_hexpand(true);
    }
    panel.append(&line);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panels::slot_order;
    use luma_document::demo;

    #[test]
    fn pins_have_last_mapping_priority_and_do_not_reset_time() -> Result<()> {
        let mut s = State::new(demo(), 0, None)?;
        let lagoon = s.rig().skins[0].id;
        let logical = *s.rig().skins[0].mappings.keys().next().unwrap();
        let mut other = s.rig().skins[0].clone();
        other.id = SkinId::new();
        other.name = "Spring/Amber".into();
        other.mappings.insert(logical, logical);
        let second = other.id;
        s.apply(&[Command::PutSkin {
            rig: s.rig,
            skin: other,
        }])?;
        s.tick = 9 * FRAME;
        s.playing = true;
        let still = s.pose(s.tick)?;
        select_skin(&mut s, Some(lagoon))?;
        toggle_pin(&mut s, lagoon)?;
        let alternate = s.pose(s.tick)?;
        assert_ne!(still, alternate);
        select_skin(&mut s, Some(second))?;
        assert_eq!(combined(&s).1, 1);
        let layered = s.pose(s.tick)?;
        assert_ne!(alternate, layered);
        toggle_pin(&mut s, second)?;
        assert_eq!(s.pose(s.tick)?, layered);
        reorder_pin(&mut s, 0, 1)?;
        assert_eq!(s.pose(s.tick)?, alternate);
        assert!(s.playing);
        assert_eq!(s.tick, 9 * FRAME);
        assert_eq!(s.doc.revision(), 1);
        s.layer = Some(s.rig().clips[1].id);
        let blended = s.pose(s.tick)?;
        s.select_clip(None);
        merge_skin(&mut s)?;
        assert!(s.skin_stack.is_empty());
        s.select_clip(Some(s.rig().clips[0].id));
        s.layer = Some(s.rig().clips[1].id);
        s.seek(9 * FRAME);
        assert_eq!(s.pose(s.tick)?, blended);
        Ok(())
    }
    #[test]
    fn mapped_alternatives_retain_their_logical_identity_and_reject_wrong_slots() -> Result<()> {
        let mut s = State::new(demo(), 0, None)?;
        s.select_clip(None);
        let skin = s.rig().skins[0].id;
        let (&logical, &variant) = s.rig().skins[0].mappings.first_key_value().unwrap();
        let slot = s
            .rig()
            .attachments
            .iter()
            .find(|a| a.id == logical)
            .unwrap()
            .slot;
        let wrong = s
            .rig()
            .attachments
            .iter()
            .find(|a| a.slot != slot)
            .unwrap()
            .id;
        set_mapping(&mut s, skin, variant, Some(logical))?;
        assert_eq!(s.rig().skins[0].mappings[&logical], variant);
        assert_eq!(s.rig().skins[0].mappings[&variant], logical);
        assert!(set_mapping(&mut s, skin, variant, Some(wrong)).is_err());
        assert_eq!(s.doc.revision(), 1);
        set_mapping(&mut s, skin, variant, None)?;
        assert!(!s.rig().skins[0].mappings.contains_key(&variant));
        Ok(())
    }

    #[test]
    fn copy_merge_and_export_preserve_activation_rules() -> Result<()> {
        let mut p = demo();
        let r = &mut p.rigs[0];
        let scarf = r.bones.iter().find(|b| b.name == "scarf").unwrap().id;
        r.skins[0].bones = r.skin_branch(scarf)?;
        r.skins[0].constraints.insert(r.constraints[0].id);
        let first = r.skins[0].id;
        let mut s = State::new(p, 0, None)?;
        s.select_clip(None);
        let off = s.pose(0)?;
        assert!(off.inactive_bones.contains(&scarf));
        select_skin(&mut s, Some(first))?;
        let expected = s.pose(0)?;
        assert_eq!(off.draws.len() + 1, expected.draws.len());
        copy_skin(&mut s, first)?;
        assert_eq!(s.pose(0)?, expected);
        let copy = s.skin.unwrap();
        toggle_pin(&mut s, copy)?;
        add_skin(&mut s, "Shared", &[])?;
        let shared = s.skin;
        merge_skin(&mut s)?;
        assert_eq!(s.pose(0)?, expected);
        let mut profile = luma_io::ExportProfile::runtime(None);
        profile.rig = Some(s.rig);
        profile.skin = shared;
        let path = std::env::temp_dir().join(format!("luma-skins-{}", ProjectId::new()));
        assert!(
            luma_io::export_profile(&path, s.doc.project(), &profile, &false.into())
                .unwrap_err()
                .contains("Export all skins")
        );
        assert!(!path.exists());
        profile.skin = s.skin;
        luma_io::export_profile(&path, s.doc.project(), &profile, &false.into())?;
        std::fs::remove_dir_all(path).map_err(|e| e.to_string())?;
        Ok(())
    }

    #[test]
    fn skin_folders_rename_and_reorder_atomically_then_delete_without_orphans() -> Result<()> {
        let mut s = State::new(demo(), 0, None)?;
        s.select_clip(None);
        let first = s.rig().skins[0].id;
        rename_skin(&mut s, first, "Armour / Light / Lagoon")?;
        copy_skin(&mut s, first)?;
        let second = s.skin.unwrap();
        assert_ne!(first, second);
        rename_folder(&mut s, "Armour", "Adventuring")?;
        assert_eq!(s.rig().skins[1].name, "Adventuring/Light/Lagoon copy");
        let rev = s.doc.revision();
        assert!(rename_skin(&mut s, first, "Adventuring/Light/Lagoon copy").is_err());
        assert_eq!(s.doc.revision(), rev);
        assert!(rename_folder(&mut s, "Adventuring", "Bad//Move").is_err());
        reorder_skin(&mut s, second, -1)?;
        assert_eq!(s.rig().skins[0].id, second);
        toggle_pin(&mut s, second)?;
        let before = s.doc.project().clone();
        s.apply(&[Command::DeleteSkin {
            rig: s.rig,
            id: second,
        }])?;
        assert!(s.skin.is_none() && s.skin_stack.is_empty());
        assert_eq!(s.rig().skins.len(), 1);
        s.pose(0)?;
        s.history(false)?;
        assert_eq!(s.doc.project(), &before);
        Ok(())
    }
    #[test]
    fn multi_slot_moves_preserve_internal_order_and_key_without_changing_setup() -> Result<()> {
        let mut s = State::new(demo(), 0, None)?;
        let rest = slot_order(&s);
        s.bone = s.rig().slots[1].bone;
        s.view.extra.insert(s.rig().slots[3].bone);
        s.seek(9 * FRAME);
        move_slots(&mut s, Move::Front)?;
        let animated = slot_order(&s);
        assert_eq!(&animated[animated.len() - 2..], &[rest[1], rest[3]]);
        s.seek(8 * FRAME);
        assert_eq!(slot_order(&s), rest);
        s.select_clip(None);
        assert_eq!(slot_order(&s), rest);
        move_slots(&mut s, Move::Up)?;
        let mut expected = rest.clone();
        expected.swap(1, 2);
        expected.swap(3, 4);
        assert_eq!(slot_order(&s), expected);
        move_slots(&mut s, Move::Down)?;
        assert_eq!(slot_order(&s), rest);
        move_slots(&mut s, Move::Back)?;
        assert_eq!(&slot_order(&s)[..2], &[rest[1], rest[3]]);
        s.history(false)?;
        assert_eq!(slot_order(&s), rest);
        Ok(())
    }
}
