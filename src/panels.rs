use crate::{Shared, session::*};
use gtk::{
    Box as Panel, Button, Label,
    Orientation::{Horizontal, Vertical},
    prelude::*,
};
use luma_core::*;
use luma_document::{Command, blank};

pub fn row() -> Panel {
    Panel::new(Horizontal, 5)
}
pub fn column() -> Panel {
    Panel::new(Vertical, 6)
}
pub fn pack(parent: &Panel, item: &impl IsA<gtk::Widget>) {
    item.set_hexpand(true);
    parent.append(item)
}
pub fn clear(panel: &Panel) {
    while let Some(child) = panel.first_child() {
        panel.remove(&child)
    }
}
pub fn text(name: &str) -> Label {
    let t = Label::new(Some(name));
    t.set_xalign(0.);
    t.set_ellipsize(gtk::pango::EllipsizeMode::End);
    t
}
pub fn title(parent: &Panel, name: &str) {
    let t = text(name);
    t.add_css_class("section");
    parent.append(&t);
}
pub fn button(
    parent: &Panel,
    s: &Shared,
    name: &str,
    f: impl Fn(&mut State) -> Result<()> + 'static,
) -> Button {
    let b = Button::with_label(name);
    let description = match name {
        "|◀" => Some("First frame"),
        "◀" => Some("Previous frame"),
        "▶" => Some("Next frame"),
        "▶ Play" => Some("Play animation"),
        "↶ Undo" => Some("Undo"),
        "↷ Redo" => Some("Redo"),
        "◆ Key" => Some("Insert key"),
        "◆" => Some("Update key"),
        "◇" => Some("Insert key"),
        "×" => Some("Remove"),
        "↑" => Some("Move up"),
        "↓" => Some("Move down"),
        _ => None,
    };
    if let Some(label) = description {
        b.update_property(&[gtk::accessible::Property::Label(label)]);
    }
    let state = s.clone();
    b.connect_clicked(move |_| state.borrow_mut().action(&f));
    parent.append(&b);
    b
}
pub fn choice(
    parent: &Panel,
    s: &Shared,
    name: &str,
    labels: &[String],
    selected: usize,
    f: impl Fn(&mut State, usize) -> Result<()> + 'static,
) {
    let list = gtk::DropDown::from_strings(&labels.iter().map(String::as_str).collect::<Vec<_>>());
    list.update_property(&[gtk::accessible::Property::Label(name)]);
    list.set_selected(selected as u32);
    let state = s.clone();
    list.connect_selected_notify(move |list| {
        if list.selected() != gtk::INVALID_LIST_POSITION {
            state
                .borrow_mut()
                .action(|s| f(s, list.selected() as usize))
        }
    });
    pack(parent, &list);
}
fn entry(parent: &Panel, value: &str) -> gtk::Entry {
    let input = gtk::Entry::builder()
        .width_chars(6)
        .max_width_chars(22)
        .text(value)
        .hexpand(true)
        .build();
    parent.append(&input);
    input
}
pub fn field(
    parent: &Panel,
    state: &Shared,
    key: &str,
    value: &str,
    f: impl Fn(&mut State, &str) -> Result<()> + 'static,
) {
    let line = row();
    let t = text(key);
    t.set_width_chars(9);
    line.append(&t);
    let input = entry(&line, value);
    input.update_relation(&[gtk::accessible::Relation::LabelledBy(&[t.upcast_ref()])]);
    input.update_property(&[gtk::accessible::Property::Description(
        "Press Enter to commit",
    )]);
    input.set_tooltip_text(Some("Press Enter to commit"));
    let st = state.clone();
    input.connect_activate(move |i| st.borrow_mut().action(|s| f(s, i.text().trim())));
    parent.append(&line);
}
struct SharedPixels(std::sync::Arc<Vec<u8>>);
impl AsRef<[u8]> for SharedPixels {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}
pub(crate) fn thumbnail(asset: &Asset, size: i32) -> gtk::Picture {
    let tex = gtk::gdk::MemoryTexture::new(
        asset.width as i32,
        asset.height as i32,
        gtk::gdk::MemoryFormat::R8g8b8a8,
        &gtk::glib::Bytes::from_owned(SharedPixels(asset.pixels.clone())),
        asset.width as usize * 4,
    );
    let img = gtk::Picture::for_paintable(&tex);
    img.set_size_request(size, size);
    img.set_content_fit(gtk::ContentFit::Contain);
    img.update_property(&[gtk::accessible::Property::Label(&asset.name)]);
    img
}
pub fn hierarchy(panel: &Panel, st: &Shared) {
    clear(panel);
    let s = st.borrow();
    let r = s.rig();
    let rigs = &s.doc.project().rigs;
    let ids = rigs.iter().map(|r| r.id).collect::<Vec<_>>();
    let selected = ids.iter().position(|id| *id == r.id).unwrap_or(0);
    let line = row();
    choice(
        &line,
        st,
        "Active skeleton",
        &rigs.iter().map(|r| r.name.clone()).collect::<Vec<_>>(),
        selected,
        move |s, i| s.switch_rig(ids[i]),
    );
    button(&line, st, "+", |s| {
        let mut definition = blank("Rig").rigs.remove(0);
        definition.name = format!("Rig {}", s.doc.project().rigs.len() + 1);
        let id = definition.id;
        s.apply(&[Command::AddRig { definition }])?;
        s.switch_rig(id)
    })
    .set_tooltip_text(Some("Create a skeleton"));
    panel.append(&line);
    if s.clip.is_none() {
        let line = row();
        button(&line, st, "+ Child", |s| {
            let p = s.bone();
            let id = BoneId::new();
            let mut i = s.rig().bones.len();
            while s.rig().bones.iter().any(|b| b.name == format!("Bone {i}")) {
                i += 1;
            }
            let bone = Bone {
                id,
                parent: Some(p.id),
                name: format!("Bone {i}"),
                rest: Transform {
                    x: p.length,
                    ..Default::default()
                },
                length: 50.,
                inherit: Inherit::Full,
                role: None,
            };
            s.apply(&[Command::AddBone { rig: s.rig, bone }])?;
            s.select(id);
            Ok(())
        })
        .set_hexpand(true);
        button(&line, st, "Remove", |s| {
            s.apply(&[Command::DeleteBone {
                rig: s.rig,
                bone: s.bone,
            }])
        })
        .set_sensitive(s.bone().parent.is_some());
        panel.append(&line);
    }
    title(
        panel,
        &format!(
            "HIERARCHY    {} / {}",
            s.view.extra.len() + 1,
            r.bones.len()
        ),
    );
    crate::workspace::hierarchy_options(panel, st, &s);
    let mut by_parent = std::collections::BTreeMap::new();
    for b in r.bones.iter().rev() {
        by_parent.entry(b.parent).or_insert_with(Vec::new).push(b)
    }
    let mut stack = by_parent
        .remove(&None)
        .unwrap_or_default()
        .into_iter()
        .map(|b| (b, 0))
        .collect::<Vec<_>>();
    while let Some((b, depth)) = stack.pop() {
        let id = b.id;
        let branch = by_parent.contains_key(&Some(id));
        let folded = s.view.folded.contains(&id);
        if (!folded || !s.search.is_empty() || s.view.stars)
            && let Some(children) = by_parent.remove(&Some(id))
        {
            stack.extend(children.into_iter().map(|b| (b, depth + 1)))
        }
        if (!b.name.to_lowercase().contains(&s.search)
            && !b
                .role
                .as_ref()
                .is_some_and(|r| r.to_lowercase().contains(&s.search)))
            || s.view.stars && !s.view.favorites.contains(&id)
        {
            continue;
        }
        let line = row();
        line.set_margin_start(depth.min(7) * 8);
        if branch {
            let disclosure = button(&line, st, if folded { "▸" } else { "▾" }, move |s| {
                if !s.view.folded.remove(&id) {
                    s.view.folded.insert(id);
                }
                s.refresh();
                Ok(())
            });
            disclosure.add_css_class("tree");
            disclosure.update_property(&[gtk::accessible::Property::Label(&format!(
                "{} {}",
                if folded { "Expand" } else { "Collapse" },
                b.name
            ))]);
            disclosure.update_state(&[gtk::accessible::State::Expanded(Some(!folded))]);
        } else {
            line.set_margin_start(line.margin_start() + 22);
        }
        let item = button(&line, st, "", move |s| {
            s.select(id);
            Ok(())
        });
        let mark = if s.view.hidden.contains(&id) {
            "○ "
        } else if s.view.locked.contains(&id) {
            "▣ "
        } else if s.view.favorites.contains(&id) {
            "★ "
        } else {
            ""
        };
        item.set_child(Some(&text(&format!("{}{}", mark, b.name))));
        item.set_hexpand(true);
        item.set_tooltip_text(Some(&b.name));
        let mut details = vec![];
        if s.is_selected(id) {
            details.push("selected")
        }
        if s.view.hidden.contains(&id) {
            details.push("hidden")
        }
        if s.view.locked.contains(&id) {
            details.push("locked")
        }
        if s.view.favorites.contains(&id) {
            details.push("favorite")
        }
        item.update_property(&[gtk::accessible::Property::Label(&format!(
            "Bone {}, level {} {}",
            b.name,
            depth + 1,
            details.join(", ")
        ))]);
        item.add_css_class(if s.is_selected(id) { "chosen" } else { "tree" });
        let toggle = button(
            &line,
            st,
            if s.is_selected(id) { "−" } else { "+" },
            move |s| {
                s.toggle_bone(id, false);
                Ok(())
            },
        );
        toggle.add_css_class("tree");
        toggle.update_property(&[gtk::accessible::Property::Label(&format!(
            "{} {}",
            if s.is_selected(id) {
                "Deselect"
            } else {
                "Add to selection"
            },
            b.name
        ))]);
        panel.append(&line);
    }
    title(panel, &format!("DRAW ORDER     {}", r.slots.len()));
    crate::appearance::group_order(panel, st, &s);
    let order = slot_order(&s);
    let slots: std::collections::BTreeMap<_, _> = r.slots.iter().map(|v| (v.id, v)).collect();
    for (i, slot_id) in order.iter().enumerate().rev() {
        let slot = slots[slot_id];
        let line = row();
        let id = slot.bone;
        let item = button(&line, st, "", move |s| {
            s.select(id);
            Ok(())
        });
        item.set_child(Some(&text(&slot.name)));
        item.set_hexpand(true);
        item.add_css_class(if s.bone == id { "chosen" } else { "tree" });
        {
            for (label, j) in [("↑", i + 1), ("↓", i.wrapping_sub(1))] {
                let move_slot = button(&line, st, label, move |s| {
                    let mut order = slot_order(s);
                    if i >= order.len() || j >= order.len() {
                        return Err("Draw order changed".into());
                    }
                    order.swap(i, j);
                    let command = if let Some(clip) = s.clip {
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
                    s.apply(&[command])
                });
                move_slot.set_sensitive(j < r.slots.len());
                move_slot.update_property(&[gtk::accessible::Property::Label(&format!(
                    "Move {} {} in draw order",
                    slot.name,
                    if label == "↑" { "up" } else { "down" }
                ))]);
            }
        }
        panel.append(&line);
    }
    title(
        panel,
        &format!("ASSETS     {}", s.doc.project().assets.len()),
    );
    if s.clip.is_none() {
        let files = row();
        crate::file_button(&files, st, "Import files", crate::Request::Import);
        crate::file_button(&files, st, "Import folder", crate::Request::ImportFolder);
        panel.append(&files);
    }
    if !s.doc.project().assets.is_empty() {
        crate::file_button(
            panel,
            st,
            "Browse all artwork",
            crate::Request::Assets(None),
        );
    }
    for asset in s.doc.project().assets.iter().take(16) {
        let line = row();
        let img = thumbnail(asset, 25);
        let open = crate::file_button(&line, st, "", crate::Request::Assets(Some(asset.id)));
        open.set_child(Some(&img));
        open.add_css_class("tree");
        open.set_tooltip_text(Some("Preview, rename and find attachments"));
        open.update_property(&[gtk::accessible::Property::Label(&format!(
            "Inspect {}",
            asset.name
        ))]);
        let t = text(&asset.name);
        t.set_tooltip_text(Some(&format!("{} × {} px", asset.width, asset.height)));
        pack(&line, &t);
        crate::sources::controls(&line, st, &s, asset.id);
        panel.append(&line);
    }
}

pub fn inspector(panel: &Panel, st: &Shared) {
    clear(panel);
    let s = st.borrow();
    let b = s.bone();
    if s.tool == Tool::Paint {
        title(panel, "PAINT SELECTED BONE");
        field(panel, st, "Radius", &s.radius.to_string(), |s, v| {
            let n = v.parse::<f64>().map_err(|_| "Invalid radius")?;
            if !(2. ..=500.).contains(&n) {
                return Err("Radius must be between 2 and 500 px".into());
            }
            s.radius = n;
            s.redraw = true;
            Ok(())
        });
        field(panel, st, "Strength", &s.strength.to_string(), |s, v| {
            let n = v.parse::<f64>().map_err(|_| "Invalid strength")?;
            if !(0. ..=1.).contains(&n) {
                return Err("Strength must be in [0,1]".into());
            }
            s.strength = n;
            Ok(())
        });
    }
    crate::mesh_tools::inspector(panel, st, &s);
    title(
        panel,
        if s.clip.is_none() {
            "BONE   /   SETUP"
        } else {
            "BONE   /   ANIMATION"
        },
    );
    if s.clip.is_none() {
        field(panel, st, "Name", &b.name, |s, v| {
            let mut bone = s.bone().clone();
            bone.name = v.into();
            s.apply(&[Command::UpdateBone { rig: s.rig, bone }])
        });
        field(
            panel,
            st,
            "Role",
            b.role.as_deref().unwrap_or(""),
            |s, v| {
                let mut bone = s.bone().clone();
                bone.role = (!v.is_empty()).then(|| v.to_owned());
                s.apply(&[Command::UpdateBone { rig: s.rig, bone }])
            },
        );
        title(panel, "KEEP IN PLACE   /   BIND POSE");
        let line = row();
        crate::timing::toggle(&line, st, "Children", s.compensation.children, |s| {
            s.compensation.children ^= true
        });
        crate::timing::toggle(&line, st, "Artwork", s.compensation.artwork, |s| {
            s.compensation.artwork ^= true
        });
        panel.append(&line);
        if !s.rig().clips.is_empty() {
            let note = text("Rest edits affect playback. Keys stay intact.");
            note.set_tooltip_text(Some("Drag to preview before releasing. Escape cancels. Compensation applies before constraints."));
            panel.append(&note);
        }
        field(panel, st, "Length", &b.length.to_string(), |s, v| {
            let length = crate::workspace::gizmo::numeric(v, s.bone().length)?;
            s.set_length(length, false)
        });
        if let Some(parent) = b.parent {
            let modes = [
                Inherit::Full,
                Inherit::Translation,
                Inherit::NoRotation,
                Inherit::NoScale,
                Inherit::NoReflection,
            ];
            title(panel, "INHERITANCE   /   PRESERVE WORLD");
            let labels = [
                "Full",
                "Translation only",
                "No rotation",
                "No scale",
                "No reflection",
            ]
            .map(str::to_owned);
            choice(
                panel,
                st,
                "Transform inheritance",
                &labels,
                modes.iter().position(|m| *m == b.inherit).unwrap_or(0),
                move |s, i| {
                    let mut bone = s.bone().clone();
                    let world = s.rig().setup_world()?;
                    bone.inherit = modes[i];
                    bone.rest = luma_document::setup::local_preserving_turns(
                        world[&parent],
                        world[&bone.id],
                        bone.inherit,
                        bone.rest,
                    )?;
                    s.apply(&s.rest_edits([(bone.id, bone)].into())?)
                },
            );
            let bones = &s.rig().bones;
            let ids = bones.iter().map(|b| b.id).collect::<Vec<_>>();
            title(panel, "PARENT   /   PRESERVE WORLD");
            choice(
                panel,
                st,
                "Parent bone",
                &bones.iter().map(|b| b.name.clone()).collect::<Vec<_>>(),
                ids.iter().position(|id| *id == parent).unwrap_or(0),
                move |s, i| {
                    s.apply(&[Command::Reparent {
                        rig: s.rig,
                        bone: s.bone,
                        parent: ids[i],
                        preserve_world: true,
                    }])
                },
            );
        }
    } else {
        let t = text(&b.name);
        t.add_css_class("name");
        panel.append(&t);
    }
    if let Ok(pose) = s.pose(s.tick)
        && let Some(m) = pose.world.get(&s.bone)
    {
        let world = m.decompose();
        if b.parent.is_some()
            && let Some(parent) = pose.locals.get(&s.bone)
        {
            let solved = text(&format!(
                "Parent   {:.3}, {:.3}    {:.3}°",
                parent.x, parent.y, parent.rotation
            ));
            solved.set_tooltip_text(Some(&format!("Evaluated in parent space. X {}   Y {}   Rotation {}°   Scale {}, {}   Shear {}°, {}°",parent.x,parent.y,parent.rotation,parent.scale_x,parent.scale_y,parent.shear_x,parent.shear_y)));
            panel.append(&solved);
        }
        let line = text(&format!(
            "World   {:.1}, {:.1}    {:.1}°",
            world.x, world.y, world.rotation
        ));
        line.set_tooltip_text(Some(&format!(
            "World X scale {:.4}, Y scale {:.4}, shear {:.3}°",
            world.scale_x, world.scale_y, world.shear_y
        )));
        panel.append(&line);
    }
    title(panel, "LOCAL TRANSFORM");
    let t = s.transform();
    for (ch, name) in Channel::ALL.into_iter().zip([
        "X", "Y", "Rotation", "Scale X", "Scale Y", "Shear X", "Shear Y",
    ]) {
        let line = row();
        let selector = button(&line, st, name, move |s| {
            s.focus_curve(None);
            s.channel = ch;
            s.timing.selection.clear();
            s.selected_key = None;
            s.refresh();
            Ok(())
        });
        selector.set_size_request(78, -1);
        if s.channel == ch {
            selector.add_css_class("chosen")
        }
        let input = entry(&line, &t.get(ch).to_string());
        input.update_property(&[
            gtk::accessible::Property::Label(&format!("Local {name}")),
            gtk::accessible::Property::Description(
                "Enter to apply a local value. Relative arithmetic is supported.",
            ),
        ]);
        input.set_tooltip_text(Some(
            "Enter to apply a local value. Relative input accepts +=, -=, *= and /=.",
        ));
        let state = st.clone();
        input.connect_activate(move |i| {
            state.borrow_mut().action(|s| {
                let value = crate::workspace::gizmo::numeric(&i.text(), s.transform().get(ch))?;
                s.timing.selection.clear();
                s.selected_key = None;
                s.focus_curve(None);
                s.channel = ch;
                s.change(&[(ch, value)], false, false)
            })
        });
        if s.clip.is_some() {
            let keyed = s.key_at(ch).is_some();
            let staged = s.staged.contains_key(&(s.bone, ch));
            let k = button(
                &line,
                st,
                if staged {
                    "●"
                } else if keyed {
                    "◆"
                } else {
                    "◇"
                },
                move |s| {
                    s.focus_curve(None);
                    s.channel = ch;
                    s.timing.selection.clear();
                    s.selected_key = None;
                    if !s.staged.is_empty() {
                        s.insert()
                    } else if s.key_at(ch).is_some() {
                        s.delete_key()
                    } else {
                        s.change(&[(ch, s.transform().get(ch))], false, true)
                    }
                },
            );
            k.set_tooltip_text(Some(if staged {
                "Insert pending keys"
            } else if keyed {
                "Delete this key"
            } else {
                "Key this property"
            }));
            if let Some(hint) = k.tooltip_text() {
                k.update_property(&[gtk::accessible::Property::Label(&format!(
                    "{name} · {hint}"
                ))]);
            }
            if staged {
                k.add_css_class("chosen")
            } else if keyed {
                k.add_css_class("key")
            }
        }
        panel.append(&line);
    }
    if s.clip.is_some() {
        curve(panel, st, &s);
        crate::constraints::animation(panel, st, &s);
    } else {
        attachments(panel, st, &s);
        crate::constraints::inspector(panel, st, &s);
    }
    crate::appearance::skins(panel, st, &s);
    if s.clip.is_some() {
        title(panel, "LAYER PREVIEW");
        let mut names = vec!["Off".to_owned()];
        names.extend(s.rig().clips.iter().map(|c| c.name.clone()));
        let i = s
            .rig()
            .clips
            .iter()
            .position(|c| Some(c.id) == s.layer)
            .map_or(0, |i| i + 1);
        choice(panel, st, "Preview animation layer", &names, i, |s, i| {
            s.layer = s.rig().clips.get(i.wrapping_sub(1)).map(|v| v.id);
            s.redraw = true;
            Ok(())
        });
        field(panel, st, "Mix", &s.alpha.to_string(), |s, v| {
            let n = v.parse::<f64>().map_err(|_| "Enter 0 to 1")?;
            if !(0. ..=1.).contains(&n) {
                return Err("Mix must be in [0,1]".into());
            }
            s.alpha = n;
            s.redraw = true;
            Ok(())
        });
    }
    crate::appearance::slots(panel, st, &s);
    library(panel, st, &s);
}

fn curve(panel: &Panel, st: &Shared, s: &State) {
    title(panel, "OUTGOING CURVE");
    let mode = s.key_at(s.channel).map_or(s.curve, |k| k.curve);
    let line = row();
    for (label, kind) in [
        ("Linear", Curve::Linear),
        ("Step", Curve::Step),
        (
            "Ease",
            Curve::Bezier {
                outgoing: [0.4, 0.],
                incoming: [0.6, 1.],
            },
        ),
    ] {
        let b = button(&line, st, label, move |s| set_curve(s, kind));
        b.set_hexpand(true);
        if std::mem::discriminant(&mode) == std::mem::discriminant(&kind) {
            b.add_css_class("chosen")
        }
    }
    panel.append(&line);
    if let Curve::Bezier { outgoing, incoming } = mode {
        for (i, key) in ["Out x, y", "In x, y"].into_iter().enumerate() {
            let [x, y] = [outgoing, incoming][i];
            field(panel, st, key, &format!("{x}, {y}"), move |s, v| {
                let (x, y) = v.split_once(',').ok_or("Enter x, y")?;
                let mut p = [outgoing, incoming];
                p[i] = [
                    x.trim().parse().map_err(|_| "Invalid handle X")?,
                    y.trim().parse().map_err(|_| "Invalid handle Y")?,
                ];
                set_curve(
                    s,
                    Curve::Bezier {
                        outgoing: p[0],
                        incoming: p[1],
                    },
                )
            });
        }
    }
    if let Some(c) = s.clip() {
        field(
            panel,
            st,
            "Frames",
            &s.timing.rate.frames(c.duration).to_string(),
            |s, v| {
                let n = v.parse::<f64>().map_err(|_| "Invalid frame count")?;
                if !n.is_finite() || n < 0. {
                    return Err("Invalid frame count".into());
                }
                s.apply(&[Command::Duration {
                    rig: s.rig,
                    clip: s.clip.unwrap(),
                    duration: s.timing.rate.ticks(n),
                }])
            },
        );
        field(panel, st, "Event", "", |s, v| {
            s.apply(&[Command::AddEvent {
                rig: s.rig,
                clip: s.clip.unwrap(),
                event: Event {
                    audio: None,
                    id: KeyId::new(),
                    tick: s.tick,
                    name: v.to_owned(),
                },
            }])
        });
    }
}
fn set_curve(s: &mut State, curve: Curve) -> Result<()> {
    if let Some(k) = s.key_at(s.channel) {
        s.apply(&[Command::EditTimeline {
            rig: s.rig,
            clip: s.clip.unwrap(),
            keys: vec![k.id],
            edit: luma_document::timeline::Edit::Curve { curve },
        }])?;
    }
    s.curve = curve;
    s.refresh();
    Ok(())
}

fn attachments(panel: &Panel, st: &Shared, s: &State) {
    for slot in s.rig().slots.iter().filter(|slot| slot.bone == s.bone) {
        let Some(a) = s
            .rig()
            .attachments
            .iter()
            .find(|a| Some(a.id) == slot.attachment)
        else {
            continue;
        };
        title(panel, &format!("ART    /    {}", slot.name));
        let id = a.id;
        for (ch, label) in [
            (Channel::X, "Offset X"),
            (Channel::Y, "Offset Y"),
            (Channel::Rotation, "Angle"),
            (Channel::ScaleX, "Scale X"),
            (Channel::ScaleY, "Scale Y"),
        ] {
            field(
                panel,
                st,
                label,
                &a.transform.get(ch).to_string(),
                move |s, v| {
                    let mut attachment = s
                        .rig()
                        .attachments
                        .iter()
                        .find(|a| a.id == id)
                        .ok_or("Missing attachment")?
                        .clone();
                    attachment
                        .transform
                        .set(ch, v.parse().map_err(|_| "Invalid transform")?);
                    s.apply(&[Command::PutAttachment {
                        rig: s.rig,
                        attachment,
                    }])
                },
            );
        }
        match &a.shape {
            Shape::Region { .. } => {
                button(panel, st, "Convert to 4 × 4 mesh", move |s| {
                    s.apply(&[Command::MeshGrid {
                        rig: s.rig,
                        attachment: id,
                        columns: 4,
                        rows: 4,
                    }])?;
                    s.tool = Tool::Mesh;
                    Ok(())
                });
            }
            Shape::Mesh { vertices, .. } => {
                panel.append(&text(&format!("{} vertices", vertices.len())));
                button(panel, st, "Bind to bone and children", move |s| {
                    if crate::mesh_tools::has_locks(s) {
                        return Err("Unlock all influences before replacing this binding".into());
                    }
                    let bones = s
                        .rig()
                        .bones
                        .iter()
                        .filter(|b| b.id == s.bone || b.parent == Some(s.bone))
                        .map(|b| b.id)
                        .collect();
                    s.apply(&[Command::Bind {
                        rig: s.rig,
                        attachment: id,
                        bones,
                    }])
                });
            }
            _ => {}
        }
    }
}

fn library(panel: &Panel, st: &Shared, s: &State) {
    crate::recipes::controls(panel, st, s);
    let poses = row();
    let save = crate::file_button(&poses, st, "Save pose", Request::SavePose);
    save.set_hexpand(true);
    save.set_tooltip_text(Some(
        "Save local bone transforms before constraints and preview layers",
    ));
    let load = crate::file_button(&poses, st, "Apply pose", Request::LoadPose);
    load.set_sensitive(s.clip.is_some());
    load.set_hexpand(true);
    load.set_tooltip_text(Some(
        "Key every mapped bone in the selected clip at this frame",
    ));
    panel.append(&poses);
    crate::poses::controls(panel, st, s);
    if let Some(c) = s.clip() {
        field(panel, st, "Clip name", &c.name, |s, v| {
            s.apply(&[Command::RenameClip {
                rig: s.rig,
                clip: s.clip.unwrap(),
                name: v.into(),
            }])
        });
        let line = row();
        for (label, reverse, mirror) in [
            ("Copy", false, false),
            ("Reverse", true, false),
            ("Mirror", false, true),
        ] {
            button(&line, st, label, move |s| {
                let id = ClipId::new();
                let c = s.clip().ok_or("Select a clip")?;
                s.apply(&[Command::DuplicateClip {
                    rig: s.rig,
                    clip: c.id,
                    id,
                    name: format!("{} {label} {}", c.name, s.rig().clips.len() + 1),
                    reverse,
                    mirror,
                }])?;
                s.select_clip(Some(id));
                Ok(())
            })
            .set_hexpand(true);
        }
        panel.append(&line);
        crate::file_button(panel, st, "Export clip", Request::SaveClip);
        button(panel, st, "Delete clip", |s| {
            s.apply(&[Command::DeleteClip {
                rig: s.rig,
                clip: s.clip.ok_or("Select a clip")?,
            }])
        });
    }
}

pub(crate) fn slot_order(s: &State) -> Vec<SlotId> {
    if let Some(Value::Order(order)) = s
        .clip()
        .and_then(|c| c.tracks.iter().find(|t| t.target == Target::Order))
        .and_then(|t| t.sample(s.tick))
    {
        order
    } else {
        s.rig().slots.iter().map(|v| v.id).collect()
    }
}
