//! Project asset identity, source state, and explicit attachment references.
use super::*;
use gtk::ApplicationWindow;
use luma_document::Command;
use std::collections::{BTreeMap, BTreeSet};

const PAGE: usize = 16;
#[derive(Clone)]
struct Usage {
    rig: RigId,
    art: AttachmentId,
    name: Rc<String>,
}
fn usages(project: &Project) -> BTreeMap<AssetId, Vec<Usage>> {
    let mut map = BTreeMap::<AssetId, Vec<Usage>>::new();
    for r in &project.rigs {
        let slots = r
            .slots
            .iter()
            .map(|s| (s.id, &s.name))
            .collect::<BTreeMap<_, _>>();
        for a in &r.attachments {
            let ids = match &a.shape {
                Shape::Region { asset, .. }
                | Shape::Mesh { asset, .. }
                | Shape::Linked { asset, .. } => std::slice::from_ref(asset),
                Shape::Sequence { assets, .. } => assets.as_slice(),
                _ => continue,
            };
            let usage = Usage {
                rig: r.id,
                art: a.id,
                name: Rc::new(format!("{} / {} / {}", r.name, slots[&a.slot], a.name)),
            };
            for id in ids.iter().collect::<BTreeSet<_>>() {
                map.entry(*id).or_default().push(usage.clone());
            }
        }
    }
    map
}

struct Item {
    asset: Asset,
    keywords: String,
    uses: Vec<Usage>,
    source: Option<String>,
    state: &'static str,
}
fn inventory(s: &State) -> Vec<Item> {
    let mut used = usages(s.doc.project());
    s.doc
        .project()
        .assets
        .iter()
        .map(|asset| {
            let id = asset.id;
            let src = s.sources.get(&id);
            let source = src.map(|v| format!("{}\n{}", v.path.display(), v.stamp.description()));
            let state = match src {
                Some(src) if src.missing.get() => "Missing source",
                Some(_) if s.changed_art.contains(&id) => "Changed source",
                Some(src) if src.monitor.is_none() => "Manual link",
                Some(_) => "Watched",
                None => "Embedded",
            };
            let uses = used.remove(&id).unwrap_or_default();
            let mut keys = format!(
                "{} {} {}",
                asset.name,
                state,
                if uses.is_empty() { "unused" } else { "used" }
            );
            if let Some(source) = &source {
                keys.push(' ');
                keys.push_str(source);
            }
            Item {
                asset: asset.clone(),
                keywords: keys.to_lowercase(),
                uses,
                source,
                state,
            }
        })
        .collect()
}

enum Edit {
    Rename(String),
    Duplicate,
    Attach,
}
fn edit(s: &mut State, id: AssetId, op: Edit) -> Result<()> {
    if s.clip.is_some() || s.preview.is_some() || s.drag.is_some() || s.job.is_some() {
        return Err("Finish the active operation and select Setup first".into());
    }
    let mut a = s
        .doc
        .project()
        .assets
        .iter()
        .find(|a| a.id == id)
        .ok_or("Asset no longer exists")?
        .clone();
    if let Edit::Rename(value) = op {
        let name = value.trim();
        if name.is_empty() || name.len() > 4096 || name.chars().any(char::is_control) {
            return Err("Enter a nonempty display name without control characters".into());
        }
        if name == a.name {
            return Ok(());
        }
        if s.doc
            .project()
            .assets
            .iter()
            .any(|b| b.id != id && b.name.to_lowercase() == name.to_lowercase())
        {
            return Err("An image already uses this name".into());
        }
        a.name = name.into();
        return s.apply(&[Command::ReplaceAsset { asset: a }]);
    }
    if s.view.locked.contains(&s.bone) {
        return Err("Unlock the selected joint first".into());
    }
    let rig = s.rig;
    let bone = s.bone;
    let slot = SlotId::new();
    let attachment = AttachmentId::new();
    let mut names = s
        .rig()
        .slots
        .iter()
        .map(|slot| slot.name.to_lowercase())
        .collect::<BTreeSet<_>>();
    if matches!(op, Edit::Duplicate) {
        names.extend(s.doc.project().assets.iter().map(|a| a.name.to_lowercase()));
        a.id = AssetId::new();
        a.name = crate::files::art::unique(&format!("Copy of {}", a.name), &mut names);
        return s.apply(&[Command::Import {
            rig,
            bone,
            asset: a,
            slot,
            attachment,
        }]);
    }
    let name = crate::files::art::unique(&a.name, &mut names);
    s.apply(&[
        Command::PutSlot {
            rig,
            slot: Slot {
                id: slot,
                name: name.clone(),
                bone,
                attachment: Some(attachment),
                color: [1.; 4],
                dark: [0.; 4],
                blend: Blend::Normal,
            },
        },
        Command::PutAttachment {
            rig,
            attachment: Attachment {
                id: attachment,
                name,
                slot,
                transform: Transform::default(),
                shape: Shape::Region {
                    asset: id,
                    width: a.width.into(),
                    height: a.height.into(),
                },
            },
        },
    ])
}

struct Browser {
    items: Vec<Item>,
    revision: u64,
    project: ProjectId,
    shared: Shared,
    parent: gtk::glib::WeakRef<gtk::Window>,
    rows: Panel,
    page: Cell<usize>,
    previous: gtk::Button,
    next: gtk::Button,
    count: gtk::Label,
    detail: Panel,
    warning: gtk::Label,
}
impl Browser {
    fn action(
        self: &Rc<Self>,
        line: &Panel,
        label: &str,
        f: impl Fn(&mut State) -> Result<()> + 'static,
    ) -> gtk::Button {
        let b = gtk::Button::with_label(label);
        let weak = Rc::downgrade(self);
        b.connect_clicked(move |_| {
            let Some(view) = weak.upgrade() else {
                return;
            };
            let result = {
                let mut s = view.shared.borrow_mut();
                if view.revision != s.doc.revision() || view.project != s.doc.project().id {
                    Err("Project changed. Reopen the asset browser.".into())
                } else {
                    f(&mut s)
                }
            };
            match result {
                Ok(()) => {
                    if let Some(win) = view.parent.upgrade() {
                        win.close();
                    }
                }
                Err(e) => view.warning.set_text(&e),
            }
        });
        line.append(&b);
        b
    }
    fn show(self: &Rc<Self>, i: usize) {
        clear(&self.detail);
        self.warning.set_text("");
        let Some(item) = self.items.get(i) else {
            self.detail.append(&text("No matching artwork"));
            return;
        };
        let a = &item.asset;
        let id = a.id;
        let preview = thumbnail(a, 170);
        preview.set_vexpand(true);
        self.detail.append(&preview);
        let info = text(&format!(
            "{} × {} px   ·   {}   ·   {} uses",
            a.width,
            a.height,
            item.state,
            item.uses.len()
        ));
        self.detail.append(&info);
        let uuid = text(&id.to_string());
        uuid.set_selectable(true);
        uuid.add_css_class("dim-label");
        self.detail.append(&uuid);
        if let Some(source) = &item.source {
            let path = text(source);
            path.set_tooltip_text(Some(source));
            path.set_selectable(true);
            path.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            self.detail.append(&path);
        }
        let setup = self.shared.borrow().clip.is_none();
        let line = row();
        let name = gtk::Entry::builder()
            .text(&a.name)
            .editable(setup)
            .width_chars(10)
            .build();
        name.update_property(&[gtk::accessible::Property::Label("Asset display name")]);
        pack(&line, &name);
        let rename = self.action(&line, "Rename", move |s| {
            edit(s, id, Edit::Rename(name.text().to_string()))
        });
        rename.set_sensitive(setup);
        self.detail.append(&line);
        if setup {
            let line = row();
            self.action(&line, "Attach", move |s| edit(s, id, Edit::Attach))
                .set_tooltip_text(Some(
                    "Attach this image to the selected joint using the same asset ID",
                ));
            self.action(&line, "Duplicate and attach", move |s| {
                edit(s, id, Edit::Duplicate)
            })
            .set_tooltip_text(Some(
                "Make an independent embedded copy on the selected joint",
            ));
            self.detail.append(&line);
            let line = row();
            self.action(&line, "Replace or relink", move |s| {
                s.request = Some(Request::LinkAsset(id));
                Ok(())
            });
            if item.source.is_some() {
                self.action(&line, "Reload", move |s| {
                    s.request = Some(Request::RefreshAsset(id));
                    Ok(())
                });
                self.action(&line, "Unlink", move |s| {
                    s.sources.remove(&id);
                    s.changed_art.remove(&id);
                    s.refresh();
                    Ok(())
                });
            }
            self.detail.append(&line);
        }
        if item.uses.is_empty() {
            self.detail
                .append(&text("Unused by attachments in this project"));
        } else {
            title(&self.detail, "RIG / SLOT / ATTACHMENT");
            let names = item
                .uses
                .iter()
                .map(|u| u.name.as_str())
                .collect::<Vec<_>>();
            let options = gtk::DropDown::from_strings(&names);
            options.update_property(&[gtk::accessible::Property::Label(
                "Attachment using this image",
            )]);
            self.detail.append(&options);
            let uses = item.uses.clone();
            self.action(&self.detail, "Go to attachment", move |s| {
                let u = uses
                    .get(options.selected() as usize)
                    .ok_or("Select an attachment")?;
                crate::browser::visit_art(s, u.rig, u.art)
            });
        }
    }
    fn render(self: &Rc<Self>, query: &str) {
        let query = query.to_lowercase();
        let matches = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                query.split_whitespace().all(|q| {
                    item.keywords.contains(q)
                        || item.uses.iter().any(|u| u.name.to_lowercase().contains(q))
                })
            })
            .collect::<Vec<_>>();
        let pages = matches.len().div_ceil(PAGE).max(1);
        let page = self.page.get().min(pages - 1);
        self.page.set(page);
        self.count.set_text(&format!(
            "{} assets   ·   {} / {}",
            matches.len(),
            page + 1,
            pages
        ));
        self.previous.set_sensitive(page > 0);
        self.next.set_sensitive(page + 1 < pages);
        clear(&self.rows);
        for &(i, item) in matches.iter().skip(page * PAGE).take(PAGE) {
            let b = gtk::Button::new();
            let line = row();
            line.append(&thumbnail(&item.asset, 32));
            let description = column();
            description.append(&text(&item.asset.name));
            description.append(&text(&format!(
                "{}   ·   {} uses",
                item.state,
                item.uses.len()
            )));
            pack(&line, &description);
            b.set_child(Some(&line));
            b.set_tooltip_text(Some(&item.asset.name));
            b.update_property(&[gtk::accessible::Property::Label(&item.asset.name)]);
            let weak = Rc::downgrade(self);
            b.connect_clicked(move |_| {
                if let Some(view) = weak.upgrade() {
                    view.show(i);
                }
            });
            self.rows.append(&b);
        }
        self.show(matches.get(page * PAGE).map_or(usize::MAX, |v| v.0));
    }
}
pub(crate) fn open(
    parent: &ApplicationWindow,
    shared: &Shared,
    selected: Option<AssetId>,
) -> gtk::Window {
    let w = gtk::Window::builder()
        .transient_for(parent)
        .modal(true)
        .destroy_with_parent(true)
        .title("Project artwork")
        .default_width(800)
        .default_height(630)
        .build();
    w.add_css_class("luma");
    let root = row();
    let left = column();
    let right = column();
    for p in [&left, &right] {
        p.add_css_class("sidebar");
    }
    left.set_width_request(290);
    root.append(&left);
    pack(&root, &right);
    w.set_child(Some(&root));
    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some("Image, folder, usage or status"));
    search.update_property(&[gtk::accessible::Property::Label("Search project artwork")]);
    left.append(&search);
    let nav = row();
    let count = text("");
    pack(&nav, &count);
    let previous = gtk::Button::with_label("‹");
    let next = gtk::Button::with_label("›");
    previous.update_property(&[gtk::accessible::Property::Label("Previous asset page")]);
    next.update_property(&[gtk::accessible::Property::Label("Next asset page")]);
    nav.append(&previous);
    nav.append(&next);
    left.append(&nav);
    let rows = column();
    let scroll = crate::scroller(&rows);
    scroll.set_vexpand(true);
    left.append(&scroll);
    let s = shared.borrow();
    title(&right, &format!("ACTIVE JOINT   /   {}", s.bone().name));
    let detail = column();
    detail.set_vexpand(true);
    right.append(&detail);
    let warning = text("");
    warning.add_css_class("warn");
    right.append(&warning);
    let items = inventory(&s);
    let index = items.iter().position(|i| Some(i.asset.id) == selected);
    let view = Rc::new(Browser {
        items,
        revision: s.doc.revision(),
        project: s.doc.project().id,
        shared: shared.clone(),
        parent: w.downgrade(),
        rows,
        page: Cell::new(index.unwrap_or_default() / PAGE),
        previous,
        next,
        count,
        detail,
        warning,
    });
    drop(s);
    view.render("");
    if let Some(i) = index {
        view.show(i);
    }
    for (b, d) in [(&view.previous, -1), (&view.next, 1)] {
        let weak = Rc::downgrade(&view);
        let search = search.downgrade();
        b.connect_clicked(move |_| {
            if let (Some(v), Some(e)) = (weak.upgrade(), search.upgrade()) {
                v.page.set(v.page.get().saturating_add_signed(d));
                v.render(&e.text());
            }
        });
    }
    search.connect_search_changed(move |s| {
        view.page.set(0);
        view.render(&s.text());
    });
    w.present();
    w
}

#[cfg(test)]
mod tests {
    use super::*;
    use luma_document::demo;
    #[test]
    fn rename_reuse_duplicate_and_undo_preserve_source_identity() -> Result<()> {
        let mut s = State::new(demo(), 0, None)?;
        let id = s.doc.project().assets[0].id;
        let second = s.doc.project().assets[1].name.clone();
        assert!(edit(&mut s, id, Edit::Rename("head".into())).is_err());
        s.select_clip(None);
        let p = s.doc.project().clone();
        let original = usages(&p)[&id].len();
        assert!(original > 0);
        assert!(edit(&mut s, id, Edit::Rename(second)).is_err());
        edit(&mut s, id, Edit::Rename("parts/Orion ü.png".into()))?;
        assert_eq!(s.doc.project().assets[0].id, id);
        assert_eq!(s.rig(), &p.rigs[0]);
        assert!(inventory(&s)[0].keywords.contains("parts/orion"));
        edit(&mut s, id, Edit::Attach)?;
        assert_eq!(usages(s.doc.project())[&id].len(), original + 1);
        assert_eq!(s.doc.project().assets.len(), p.assets.len());
        edit(&mut s, id, Edit::Duplicate)?;
        let copy = s.doc.project().assets.last().unwrap();
        assert_ne!(copy.id, id);
        assert_eq!(copy.pixels, p.assets[0].pixels);
        assert_eq!(usages(s.doc.project())[&copy.id].len(), 1);
        for _ in 0..3 {
            s.history(false)?;
        }
        assert_eq!(s.doc.project(), &p);
        Ok(())
    }
    #[test]
    fn inventory_distinguishes_unused_art_and_follows_shared_references() -> Result<()> {
        let mut p = demo();
        let mut extra = p.assets[0].clone();
        extra.id = AssetId::new();
        p.assets.push(extra);
        let mut s = State::new(p, 0, None)?;
        let items = inventory(&s);
        assert!(items.last().unwrap().keywords.contains("unused"));
        let usage = &items[0].uses[0];
        crate::browser::visit_art(&mut s, usage.rig, usage.art)?;
        assert_eq!(s.doc.revision(), 0);
        assert_eq!(s.rig, usage.rig);
        Ok(())
    }
}
