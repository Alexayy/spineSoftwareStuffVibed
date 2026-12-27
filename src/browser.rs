//! Project-wide search. Keep only typed IDs and labels between document revisions.
//! Dependency work is deferred until a user asks for a single object's links.
use crate::{
    Shared,
    panels::*,
    session::{State, Tool},
};
use gtk::{Box as Panel, gio, prelude::*};
use luma_core::*;
use luma_document::Command;
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

const PAGE: usize = 32;
const DIAGNOSTICS: usize = 8;
const TYPES: [&str; 9] = [
    "All kinds",
    "Rig",
    "Bone",
    "Slot",
    "Attachment",
    "Constraint",
    "Skin",
    "Clip",
    "Diagnostics",
];
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Object {
    Rig,
    Bone(BoneId),
    Slot(SlotId),
    Art(AttachmentId),
    Constraint(ConstraintId),
    Skin(SkinId),
    Clip(ClipId),
}
impl Object {
    fn kind(self) -> usize {
        match self {
            Self::Rig => 1,
            Self::Bone(_) => 2,
            Self::Slot(_) => 3,
            Self::Art(_) => 4,
            Self::Constraint(_) => 5,
            Self::Skin(_) => 6,
            Self::Clip(_) => 7,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Key(RigId, Object);
struct Record {
    key: Key,
    name: String,
    description: String,
    search: String,
}
fn index(p: &Project) -> Vec<Record> {
    let mut out = vec![];
    for r in &p.rigs {
        let mut push = |object: Object, name: &str, detail: &str| {
            let tag = TYPES[object.kind()];
            let description = if detail.is_empty() {
                format!("{tag}  ·  {}", r.name)
            } else {
                format!("{tag}  ·  {detail}  ·  {}", r.name)
            };
            out.push(Record {
                key: Key(r.id, object),
                name: name.into(),
                search: format!("{description} {name}").to_lowercase(),
                description,
            });
        };
        push(Object::Rig, &r.name, "");
        for b in &r.bones {
            push(Object::Bone(b.id), &b.name, b.role.as_deref().unwrap_or(""))
        }
        for v in &r.slots {
            push(Object::Slot(v.id), &v.name, "")
        }
        for a in &r.attachments {
            let subtype = match a.shape {
                Shape::Mesh { .. } => "Mesh",
                Shape::Linked { .. } => "Link",
                Shape::Clip { .. } => "Mask",
                Shape::Hit { .. } => "Hit",
                Shape::Sequence { .. } => "Sequence",
                Shape::Region { .. } => "Region",
                Shape::Path { .. } => "Path",
                Shape::Point => "Point",
            };
            push(Object::Art(a.id), &a.name, subtype);
        }
        for c in &r.constraints {
            push(Object::Constraint(c.id), &c.name, "")
        }
        for s in &r.skins {
            push(Object::Skin(s.id), &s.name, "")
        }
        let mut clips = r.clips.iter().collect::<Vec<_>>();
        clips.sort_by_key(|c| &c.name);
        for c in clips {
            push(Object::Clip(c.id), &c.name, "")
        }
    }
    out
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Direction {
    uses: bool,
    used_by: bool,
}
fn links(r: &Rig, subject: Object) -> BTreeMap<Object, Direction> {
    use Object::*;
    let mut map = BTreeMap::<Object, Direction>::new();
    let mut edge = |source: Object, target: Object| {
        if subject == source {
            map.entry(target).or_default().uses = true
        }
        if subject == target {
            map.entry(source).or_default().used_by = true
        }
    };
    for b in &r.bones {
        if let Some(parent) = b.parent {
            edge(Bone(b.id), Bone(parent))
        }
    }
    for s in &r.slots {
        edge(Slot(s.id), Bone(s.bone));
        if let Some(id) = s.attachment {
            edge(Slot(s.id), Art(id))
        }
    }
    for a in &r.attachments {
        let src = Art(a.id);
        edge(src, Slot(a.slot));
        match &a.shape {
            Shape::Linked { source, .. } => edge(src, Art(*source)),
            Shape::Clip { end: Some(id), .. } => edge(src, Slot(*id)),
            _ => {}
        }
        if matches!(subject, Bone(_)) || src == subject {
            let mut weights = |w: &Influences| {
                for &id in w.keys() {
                    edge(src, Bone(id))
                }
            };
            if let Shape::Mesh { vertices, .. } = &a.shape {
                for v in vertices {
                    weights(&v.weights)
                }
            } else if let Some((_, all)) = a.shape.control_points() {
                for w in all {
                    weights(w)
                }
            }
        }
    }
    for c in &r.constraints {
        let src = Constraint(c.id);
        edge(src, Bone(crate::constraints::owner(&c.solver).0));
        match c.solver {
            Solver::IkChain { tip, target, .. } => {
                edge(src, Bone(tip));
                edge(src, Bone(target))
            }
            Solver::Ik { child, target, .. } => {
                if let Some(id) = child {
                    edge(src, Bone(id))
                }
                edge(src, Bone(target))
            }
            Solver::Copy { target, .. } | Solver::Transform { target, .. } => {
                edge(src, Bone(target))
            }
            Solver::Follow { path, .. } => edge(src, Art(path)),
            Solver::PathChain { tip, path, .. } => {
                edge(src, Bone(tip));
                edge(src, Art(path))
            }
            Solver::Physics {
                force_bone: Some(b),
                ..
            }
            | Solver::Dynamics {
                force_bone: Some(b),
                ..
            } => edge(src, Bone(b)),
            Solver::Slider { clip, .. } | Solver::Driver { clip, .. } => edge(src, Clip(clip)),
            Solver::Physics { .. } | Solver::Dynamics { .. } | Solver::Spring { .. } => {}
        }
    }
    for s in &r.skins {
        let src = Skin(s.id);
        for b in &s.bones {
            edge(src, Bone(*b))
        }
        for c in &s.constraints {
            edge(src, Constraint(*c))
        }
        for (from, to) in &s.mappings {
            edge(src, Art(*from));
            edge(src, Art(*to))
        }
    }
    for c in &r.clips {
        let src = Clip(c.id);
        for t in &c.tracks {
            match t.target {
                Target::Bone { bone, .. } => edge(src, Bone(bone)),
                Target::Tint { slot } | Target::Dark { slot } | Target::Attachment { slot } => {
                    edge(src, Slot(slot))
                }
                Target::Mix { constraint } | Target::Parameter { constraint, .. } => {
                    edge(src, Constraint(constraint))
                }
                Target::Sequence { attachment } | Target::Deform { attachment } => {
                    edge(src, Art(attachment))
                }
                Target::Order => {}
            }
            if matches!(t.target, Target::Attachment { .. } | Target::Order)
                && (src == subject || matches!(subject, Art(_) | Slot(_)))
            {
                for key in &t.keys {
                    match &key.value {
                        Value::Attachment(Some(id)) => edge(src, Art(*id)),
                        Value::Order(order) => {
                            for id in order {
                                edge(src, Slot(*id))
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
    }
    map
}

pub(crate) fn visit_art(s: &mut State, rig: RigId, id: AttachmentId) -> Result<()> {
    navigate(s, Key(rig, Object::Art(id)))
}
fn navigate(s: &mut State, Key(rig, object): Key) -> Result<()> {
    if !s.staged.is_empty() || s.drag.is_some() || s.preview.is_some() {
        return Err("Finish the current edit before navigating".into());
    }
    let r = s.doc.project().rig(rig)?;
    let slot_bone = |id| {
        r.slots
            .iter()
            .find(|v| v.id == id)
            .map(|v| v.bone)
            .ok_or("Slot was removed")
    };
    let mut surface = None;
    let bone = match object {
        Object::Bone(id) => Some(r.bone(id)?.id),
        Object::Slot(id) => Some(slot_bone(id)?),
        Object::Art(id) => {
            let a = r
                .attachments
                .iter()
                .find(|v| v.id == id)
                .ok_or("Attachment was removed")?;
            if !matches!(a.shape, Shape::Point | Shape::Sequence { .. }) {
                surface = Some(id)
            }
            Some(slot_bone(a.slot)?)
        }
        Object::Constraint(id) => {
            let c = r
                .constraints
                .iter()
                .find(|c| c.id == id)
                .ok_or("Constraint was removed")?;
            Some(crate::constraints::owner(&c.solver).0)
        }
        Object::Skin(id) if !r.skins.iter().any(|v| v.id == id) => {
            return Err("Skin was removed".into());
        }
        Object::Clip(id) => {
            r.clip(id)?;
            None
        }
        _ => None,
    };
    if s.rig != rig {
        s.switch_rig(rig)?
    }
    if let Some(id) = bone {
        s.select(id);
        s.tool = Tool::Move;
        if let Some(art) = surface {
            s.mesh_settings.pick(art, 0);
            if s.clip.is_none() {
                s.tool = Tool::Mesh
            }
        }
    }
    match object {
        Object::Skin(id) => crate::appearance::select_skin(s, Some(id))?,
        Object::Clip(id) if s.clip != Some(id) => s.select_clip(Some(id)),
        _ => {}
    }
    s.refresh();
    Ok(())
}
fn path(value: &str) -> Result<&str> {
    let value = value.trim();
    if value.len() > 4096
        || value.contains(char::is_control)
        || value
            .split('/')
            .any(|part| matches!(part, "" | "." | "..") || part.trim() != part)
    {
        return Err("Use names separated by / with no empty, dot or padded parts".into());
    }
    Ok(value)
}
fn rename(
    s: &mut State,
    rig: RigId,
    id: ClipId,
    folder: Option<&str>,
    value: &str,
    revision: u64,
) -> Result<()> {
    if s.doc.revision() != revision {
        return Err("The project changed. Select the clip again".into());
    }
    let r = s.doc.project().rig(rig)?;
    let clip = r.clip(id)?;
    let mut commands = vec![];
    if let Some(folder) = folder {
        let prefix = format!("{}/", path(folder)?);
        if !clip.name.starts_with(&prefix) {
            return Err("The selected clip moved".into());
        }
        let target = if value.trim().is_empty() {
            String::new()
        } else {
            format!("{}/", path(value)?)
        };
        if target == prefix {
            return Ok(());
        }
        if target.starts_with(&prefix) {
            return Err("A folder cannot move into itself".into());
        }
        for c in &r.clips {
            if let Some(rest) = c.name.strip_prefix(&prefix) {
                commands.push(Command::RenameClip {
                    rig,
                    clip: c.id,
                    name: path(&format!("{target}{rest}"))?.into(),
                });
            }
        }
    } else {
        let name = path(value)?;
        if clip.name == name {
            return Ok(());
        }
        commands.push(Command::RenameClip {
            rig,
            clip: id,
            name: name.into(),
        });
    }
    s.apply(&commands)?;
    s.status = format!("Updated {} clip paths", commands.len());
    Ok(())
}

// Advisory checks on committed setup data. Never claim art is unassigned
// before checking the entire rig's keys, default slots, skins and links.
const CHECK_LIMIT: usize = 100_000;
const FINDING_LIMIT: usize = 1024;
#[derive(Default)]
struct Report {
    notes: BTreeMap<Key, Vec<&'static str>>,
    partial: bool,
}
impl Report {
    fn inspect(p: &Project, limit: usize) -> Self {
        let mut report = Self::default();
        report.partial = report.scan(p, limit).is_none();
        report
    }
    fn scan(&mut self, p: &Project, mut remaining: usize) -> Option<()> {
        let mut visit = || {
            remaining = remaining.checked_sub(1)?;
            Some(())
        };
        let mut findings = 0;
        for r in &p.rigs {
            visit()?;
            let mut note = |object, message: &'static str| {
                let key = Key(r.id, object);
                if self.notes.get(&key).is_some_and(|v| v.contains(&message)) {
                    return Some(());
                }
                if findings >= FINDING_LIMIT {
                    return None;
                }
                self.notes.entry(key).or_default().push(message);
                findings += 1;
                Some(())
            };
            if r.clips.is_empty() {
                note(Object::Rig, "No clips. Add a clip to animate this rig.")?;
            }
            let mut roles = BTreeMap::new();
            for b in &r.bones {
                visit()?;
                let obj = Object::Bone(b.id);
                if b.rest.matrix().inverse().is_err() {
                    note(obj, "Collapsed setup axes. Check scale and shear.")?;
                }
                if let Some(role) = &b.role {
                    if let Some(other) = roles.insert(role, obj) {
                        for item in [obj, other] {
                            note(item, "Duplicate role. Set unique roles before retargeting.")?;
                        }
                    }
                } else {
                    note(obj, "Missing role. Set a role before retargeting.")?;
                }
            }
            let mut assigned = BTreeSet::new();
            for slot in &r.slots {
                visit()?;
                assigned.extend(slot.attachment);
                if slot.color[3] == 0. {
                    note(
                        Object::Slot(slot.id),
                        "Invisible in setup. Check slot alpha.",
                    )?;
                }
            }
            for skin in &r.skins {
                visit()?;
                if skin.mappings.is_empty() && skin.bones.is_empty() && skin.constraints.is_empty()
                {
                    note(
                        Object::Skin(skin.id),
                        "Empty skin. Add a mapping or a control.",
                    )?;
                }
                for (&from, &to) in &skin.mappings {
                    visit()?;
                    assigned.extend([from, to]);
                }
            }
            for c in &r.clips {
                visit()?;
                let mut empty = c.events.is_empty();
                for t in &c.tracks {
                    visit()?;
                    empty &= t.keys.is_empty();
                    if matches!(t.target, Target::Attachment { .. }) {
                        for k in &t.keys {
                            visit()?;
                            if let Value::Attachment(Some(id)) = k.value {
                                assigned.insert(id);
                            }
                        }
                    }
                }
                if empty {
                    note(Object::Clip(c.id), "Empty clip. Add keys or events.")?;
                }
            }
            for a in &r.attachments {
                visit()?;
                if let Shape::Linked { source, .. } = a.shape {
                    assigned.insert(source);
                }
            }
            for a in &r.attachments {
                visit()?;
                let obj = Object::Art(a.id);
                if a.transform.matrix().inverse().is_err() {
                    note(obj, "Collapsed attachment axes. Check scale and shear.")?;
                }
                if matches!(
                    a.shape,
                    Shape::Region { .. }
                        | Shape::Mesh { .. }
                        | Shape::Linked { .. }
                        | Shape::Sequence { .. }
                ) && !assigned.contains(&a.id)
                {
                    note(obj, "Unassigned art. Check slot, skin or attachment keys.")?;
                }
            }
        }
        Some(())
    }
}
#[derive(Default)]
struct View {
    revision: Option<u64>,
    report: Option<Report>,
    rows: Vec<Record>,
    selected: Option<Key>,
    dependents: Option<Key>,
    related: BTreeMap<Object, Direction>,
    query: String,
    kind: usize,
    page: usize,
    dirty: bool,
}
type SharedView = Rc<RefCell<View>>;
impl View {
    fn lookup(&self, key: Key) -> Option<&Record> {
        self.rows.iter().find(|r| r.key == key)
    }
    fn update(&mut self, s: &State) -> bool {
        let rev = s.doc.revision();
        let changed = self.revision != Some(rev);
        if changed {
            self.report = None;
            self.rows = index(s.doc.project());
            self.revision = Some(rev);
            if self.selected.is_some_and(|k| self.lookup(k).is_none()) {
                self.selected = None
            }
            if let Some(key) = self.dependents {
                if self.lookup(key).is_none() {
                    self.dependents = None
                } else {
                    self.dependencies(s, key)
                }
            }
        }
        let scan = self.kind == DIAGNOSTICS && self.report.is_none();
        if scan {
            self.report = Some(Report::inspect(s.doc.project(), CHECK_LIMIT));
        }
        std::mem::take(&mut self.dirty) || changed || scan
    }
    fn dependencies(&mut self, s: &State, key: Key) {
        self.dependents = Some(key);
        self.page = 0;
        self.related = match (key.1, s.doc.project().rig(key.0)) {
            (Object::Rig, _) | (_, Err(_)) => BTreeMap::new(),
            (object, Ok(r)) => links(r, object),
        };
        self.dirty = true
    }
    fn matches(&self) -> Vec<usize> {
        let words = self.query.split_whitespace().collect::<Vec<_>>();
        self.rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                let visible = if let Some(Key(rig, kind)) = self.dependents {
                    r.key.0 == rig
                        && r.key.1 != kind
                        && (kind == Object::Rig || self.related.contains_key(&r.key.1))
                } else if self.kind == DIAGNOSTICS {
                    self.report
                        .as_ref()?
                        .notes
                        .get(&r.key)
                        .is_some_and(|notes| {
                            words.iter().all(|w| {
                                r.search.contains(w)
                                    || notes.iter().any(|n| n.to_lowercase().contains(w))
                            })
                        })
                } else {
                    (self.kind == 0 || self.kind == r.key.1.kind())
                        && words.iter().all(|w| r.search.contains(w))
                };
                visible.then_some(i)
            })
            .collect()
    }
}
fn clip_fields(panel: &Panel, st: &Shared, key: Key, revision: u64, name: &str) {
    let Key(rig, Object::Clip(id)) = key else {
        return;
    };
    title(panel, "CLIP   /   ENTER TO APPLY");
    field(panel, st, "Path", name, move |s, v| {
        rename(s, rig, id, None, v, revision)
    });
    let ancestors = name
        .match_indices('/')
        .map(|(i, _)| &name[..i])
        .collect::<Vec<_>>();
    if let Some(folder) = ancestors.last() {
        title(panel, "MOVE FOLDER AND CONTENTS");
        let selector = gtk::DropDown::from_strings(&ancestors);
        selector.set_selected((ancestors.len() - 1) as u32);
        panel.append(&selector);
        let path = gtk::Entry::builder()
            .text(*folder)
            .placeholder_text("Empty moves to root")
            .width_chars(8)
            .build();
        path.set_tooltip_text(Some("Enter a destination folder or clear this field for the root. Press Enter to commit the whole subtree."));
        panel.append(&path);
        let entry = path.downgrade();
        selector.connect_selected_notify(move |list| {
            if let Some(input) = entry.upgrade()
                && let Some(item) = list.selected_item().and_downcast::<gtk::StringObject>()
            {
                input.set_text(&item.string())
            }
        });
        let st = st.clone();
        path.connect_activate(move |e| {
            if let Some(item) = selector.selected_item().and_downcast::<gtk::StringObject>() {
                st.borrow_mut()
                    .action(|s| rename(s, rig, id, Some(&item.string()), &e.text(), revision));
            }
        });
    }
}
fn draw(panel: &Panel, st: &Shared, state: &SharedView) {
    let mut view = state.borrow_mut();
    if !view.update(&st.borrow()) {
        return;
    }
    clear(panel);
    if let Some(key) = view.selected
        && let Some(r) = view.lookup(key)
    {
        clip_fields(panel, st, key, view.revision.unwrap(), &r.name);
    }
    if let Some(key) = view.dependents
        && let Some(subject) = view.lookup(key)
    {
        title(panel, &format!("LINKS   /   {}", subject.name));
        let v = state.clone();
        button(panel, st, "Back to search", move |s| {
            let mut v = v.borrow_mut();
            v.dependents = None;
            v.page = 0;
            v.dirty = true;
            s.refresh();
            Ok(())
        });
    }
    let diagnostics = view.kind == DIAGNOSTICS && view.dependents.is_none();
    if diagnostics && let Some(report) = &view.report {
        title(
            panel,
            if report.partial {
                "ADVISORIES   /   PARTIAL SCAN"
            } else {
                "SETUP ADVISORIES"
            },
        );
        if report.partial {
            let label = text("Limit reached. Some items were not checked.");
            label.set_wrap(true);
            label.set_ellipsize(gtk::pango::EllipsizeMode::None);
            panel.append(&label);
        }
    }
    let matches = view.matches();
    let pages = matches.len().div_ceil(PAGE).max(1);
    view.page = view.page.min(pages - 1);
    let top = row();
    pack(
        &top,
        &text(&format!(
            "{} found    {} / {}",
            matches.len(),
            view.page + 1,
            pages
        )),
    );
    for (name, delta) in [("‹", -1), ("›", 1)] {
        let v = state.clone();
        let next = view.page.saturating_add_signed(delta).min(pages - 1);
        button(&top, st, name, move |s| {
            let mut v = v.borrow_mut();
            v.page = next;
            v.dirty = true;
            s.refresh();
            Ok(())
        })
        .set_sensitive(next != view.page);
    }
    panel.append(&top);
    for &i in matches.iter().skip(view.page * PAGE).take(PAGE) {
        let rec = &view.rows[i];
        let key = rec.key;
        let hint = if view.dependents.is_some() {
            let relation = match view.related.get(&key.1) {
                Some(Direction {
                    uses: true,
                    used_by: true,
                }) => "Both",
                Some(Direction { uses: true, .. }) => "Uses",
                Some(_) => "Used by",
                None => "Contains",
            };
            format!("{relation}  ·  {}", TYPES[key.1.kind()])
        } else {
            rec.description.clone()
        };
        let line = row();
        let v = state.clone();
        let mut detail = format!("{}    /    {}", TYPES[key.1.kind()], rec.name);
        let notices = if diagnostics {
            view.report
                .as_ref()
                .and_then(|r| r.notes.get(&key))
                .map(|n| n.join("\n"))
        } else {
            None
        };
        if let Some(n) = &notices {
            detail.push_str("    ");
            detail.push_str(&n.replace('\n', " "));
        }
        let open = button(&line, st, "", move |s| {
            navigate(s, key)?;
            let mut v = v.borrow_mut();
            v.selected = Some(key);
            v.dirty = true;
            s.status = detail.clone();
            Ok(())
        });
        let labels = Panel::new(gtk::Orientation::Vertical, 0);
        labels.append(&text(&rec.name));
        let ty = text(&hint);
        ty.add_css_class("dim-label");
        labels.append(&ty);
        if let Some(n) = notices {
            let label = text(&n);
            label.set_wrap(true);
            label.set_max_width_chars(24);
            label.set_ellipsize(gtk::pango::EllipsizeMode::None);
            labels.append(&label);
        }
        open.set_child(Some(&labels));
        open.set_hexpand(true);
        open.set_tooltip_text(Some(&format!("{}\n{}", rec.name, rec.description)));
        open.add_css_class(if view.selected == Some(key) {
            "chosen"
        } else {
            "tree"
        });
        let v = state.clone();
        button(&line, st, "Links", move |s| {
            v.borrow_mut().dependencies(s, key);
            s.refresh();
            Ok(())
        })
        .set_tooltip_text(Some("Show direct dependencies and objects using this item"));
        panel.append(&line);
    }
}
pub fn browser(st: &Shared) -> Panel {
    let panel = column();
    panel.add_css_class("sidebar");
    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some("Find across rigs"));
    search.set_tooltip_text(Some(
        "Search by type, name, bone role, clip path or diagnostic message",
    ));
    panel.append(&search);
    let kind = gtk::DropDown::from_strings(&TYPES);
    panel.append(&kind);
    let list = column();
    panel.append(&crate::scroller(&list));
    let data = Rc::new(RefCell::new(View::default()));
    let action = gio::SimpleAction::new("update", None);
    let group = gio::SimpleActionGroup::new();
    group.add_action(&action);
    panel.insert_action_group("browse", Some(&group));
    let v = data.clone();
    let shared = st.clone();
    action.connect_activate(move |_, _| draw(&list, &shared, &v));
    let update = action.clone();
    panel.connect_map(move |_| update.activate(None));
    let update = action.clone();
    let v = data.clone();
    search.connect_search_changed(move |entry| {
        {
            let mut v = v.borrow_mut();
            v.query = entry.text().to_lowercase();
            v.page = 0;
            v.dependents = None;
            v.dirty = true;
        }
        update.activate(None);
    });
    kind.connect_selected_notify(move |selector| {
        {
            let mut v = data.borrow_mut();
            v.kind = selector.selected() as usize;
            v.page = 0;
            v.dependents = None;
            v.dirty = true;
        }
        action.activate(None);
    });
    panel
}
pub fn refresh(panel: &Panel, _st: &Shared) {
    if panel.is_mapped() {
        let _ = panel.activate_action("browse.update", None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn state() -> State {
        State::new(luma_document::demo(), 0, None).unwrap()
    }
    #[test]
    fn search_navigation_and_link_directions_use_stable_ids() -> Result<()> {
        let mut s = state();
        let original = s.doc.project().clone();
        let other = luma_document::blank("Second").rigs.remove(0);
        let second = other.id;
        let primary = s.rig;
        s.apply(&[Command::AddRig { definition: other }])?;
        let mut v = View::default();
        assert!(v.update(&s));
        assert!(!v.update(&s));
        v.query = "beacon SCARF".to_lowercase();
        let results = v.matches();
        assert!(results.iter().any(|&i| v.rows[i].key.1.kind() == 5));
        assert!(results.iter().any(|&i| v.rows[i].key.1.kind() == 2));
        let rig = &original.rigs[0];
        let solver = &rig.constraints[0];
        let key = Key(primary, Object::Constraint(solver.id));
        v.dependencies(&s, key);
        assert_eq!(v.matches().len(), 2);
        let owner = crate::constraints::owner(&solver.solver).0;
        assert!(v.related[&Object::Bone(owner)].uses);
        let targets = links(rig, Object::Bone(owner));
        assert!(targets[&key.1].used_by);
        assert!(targets[&Object::Clip(rig.clips[0].id)].used_by);
        navigate(&mut s, Key(second, Object::Rig))?;
        assert_eq!(s.rig, second);
        navigate(&mut s, key)?;
        assert_eq!(s.bone, owner);
        let art = &rig.attachments[0];
        let slot = rig.slots.iter().find(|v| v.id == art.slot).unwrap();
        s.select_clip(None);
        navigate(&mut s, Key(primary, Object::Art(art.id)))?;
        assert!(s.mesh_settings.is_target(art.id));
        assert_eq!(s.bone, slot.bone);
        navigate(&mut s, Key(primary, Object::Slot(slot.id)))?;
        assert_eq!(s.bone, slot.bone);
        navigate(&mut s, Key(primary, Object::Bone(owner)))?;
        assert_eq!(s.bone, owner);
        navigate(&mut s, Key(primary, Object::Skin(rig.skins[0].id)))?;
        assert_eq!(s.skin, Some(rig.skins[0].id));
        navigate(&mut s, Key(primary, Object::Clip(rig.clips[1].id)))?;
        assert_eq!(s.clip, Some(rig.clips[1].id));
        assert_eq!(s.doc.revision(), 1);
        Ok(())
    }
    #[test]
    fn diagnostics_are_lazy_searchable_and_revision_bound() -> Result<()> {
        let mut s = state();
        let mut view = View::default();
        assert!(view.update(&s));
        assert!(view.report.is_none());
        view.kind = DIAGNOSTICS;
        view.query = "empty clip".into();
        assert!(view.update(&s));
        assert!(!view.update(&s));
        assert!(view.matches().is_empty());
        let clip = Clip::new("Check me", FRAME);
        let key = Key(s.rig, Object::Clip(clip.id));
        s.apply(&[Command::AddClip { rig: s.rig, clip }])?;
        assert!(view.update(&s));
        let rows = view.matches();
        assert_eq!(rows.len(), 1);
        assert_eq!(view.rows[rows[0]].key, key);
        navigate(&mut s, key)?;
        assert_eq!(s.clip().unwrap().name, "Check me");
        assert_eq!(s.doc.revision(), 1);
        s.history(false)?;
        assert!(view.update(&s));
        assert!(view.matches().is_empty());
        Ok(())
    }
    #[test]
    fn setup_checks_avoid_partial_reference_claims() {
        let mut p = luma_document::demo();
        let r = &mut p.rigs[0];
        r.bones[0].role = None;
        r.bones[0].rest.scale_x = 0.;
        r.bones[1].role = Some("duplicate".into());
        r.bones[2].role = Some("duplicate".into());
        r.slots[0].color[3] = 0.;
        let mut art = r.attachments[0].clone();
        art.id = AttachmentId::new();
        let id = art.id;
        r.attachments.push(art);
        let owner = r.id;
        let bone = Key(owner, Object::Bone(r.bones[0].id));
        let duplicate = Key(owner, Object::Bone(r.bones[1].id));
        let slot = Key(owner, Object::Slot(r.slots[0].id));
        let art = Key(owner, Object::Art(id));
        let short = Report::inspect(&p, 2);
        assert!(short.partial && !short.notes.contains_key(&art));
        let full = Report::inspect(&p, CHECK_LIMIT);
        assert!(!full.partial);
        assert_eq!(full.notes[&bone].len(), 2);
        assert!(full.notes[&duplicate][0].contains("Duplicate"));
        assert!(full.notes[&slot][0].contains("Invisible"));
        assert!(full.notes[&art][0].contains("Unassigned"));
        let original = p.rigs[0].attachments[0].id;
        let target = p.rigs[0].attachments[0].slot;
        p.rigs[0].skins[0].mappings.insert(original, id);
        assert!(!Report::inspect(&p, CHECK_LIMIT).notes.contains_key(&art));
        p.rigs[0].skins[0].mappings.remove(&original);
        p.rigs[0].clips[0].tracks.push(Track {
            id: TrackId::new(),
            target: Target::Attachment { slot: target },
            keys: vec![luma_core::Key {
                automatic: Default::default(),
                components: Default::default(),
                id: KeyId::new(),
                tick: FRAME,
                value: Value::Attachment(Some(id)),
                curve: Curve::Step,
            }],
        });
        assert!(!Report::inspect(&p, CHECK_LIMIT).notes.contains_key(&art));
        p.rigs[0].clips[0].tracks.pop();
        p.rigs[0]
            .slots
            .iter_mut()
            .find(|s| s.id == target)
            .unwrap()
            .attachment = Some(id);
        assert!(!Report::inspect(&p, CHECK_LIMIT).notes.contains_key(&art));
        let mut p = luma_document::blank("many");
        p.rigs[0].clips = (0..=FINDING_LIMIT)
            .map(|i| Clip::new(format!("Empty {i}"), FRAME))
            .collect();
        let report = Report::inspect(&p, CHECK_LIMIT);
        assert!(report.partial);
        assert_eq!(report.notes.len(), FINDING_LIMIT);
    }
    #[test]
    fn recursive_folder_move_conflicts_are_atomic_and_undoable() -> Result<()> {
        let mut s = state();
        let rig = s.rig;
        let [a, b, c] = [0, 1, 2].map(|i| s.rig().clips[i].id);
        rename(&mut s, rig, a, None, "Body/Idle", 0)?;
        rename(&mut s, rig, b, None, "Body/Fast/Walk", 1)?;
        rename(&mut s, rig, c, None, "Body2/Run", 2)?;
        let before = s.doc.project().clone();
        for bad in ["Body/Inside", "../Bad", "/Bad", "A//B", "A/.."] {
            assert!(rename(&mut s, rig, b, Some("Body"), bad, 3).is_err());
        }
        assert!(rename(&mut s, rig, c, None, "Body/Idle", 3).is_err());
        assert_eq!(&before, s.doc.project());
        rename(&mut s, rig, b, Some("Body"), "Act/Body", 3)?;
        assert_eq!(s.rig().clip(a)?.name, "Act/Body/Idle");
        assert_eq!(s.rig().clip(b)?.name, "Act/Body/Fast/Walk");
        assert_eq!(s.rig().clip(c)?.name, "Body2/Run");
        assert!(rename(&mut s, rig, a, None, "Stale", 3).is_err());
        s.history(false)?;
        assert_eq!(&before, s.doc.project());
        rename(&mut s, rig, b, Some("Body"), "", 5)?;
        assert_eq!(s.rig().clip(a)?.name, "Idle");
        assert_eq!(s.rig().clip(b)?.name, "Fast/Walk");
        Ok(())
    }
    #[test]
    #[ignore = "requires GTK display"]
    fn native_project_browser() {
        gtk::init().unwrap();
        crate::style();
        let st = Rc::new(RefCell::new(state()));
        let panel = browser(&st);
        let win = gtk::Window::builder()
            .child(&panel)
            .default_width(340)
            .default_height(680)
            .build();
        win.present();
        let pump = || {
            let ctx = gtk::glib::MainContext::default();
            for _ in 0..80 {
                ctx.iteration(false);
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        };
        pump();
        let select = panel
            .first_child()
            .unwrap()
            .next_sibling()
            .unwrap()
            .downcast::<gtk::DropDown>()
            .unwrap();
        select.set_selected(7);
        let list = panel
            .last_child()
            .unwrap()
            .downcast::<gtk::ScrolledWindow>()
            .unwrap()
            .child()
            .unwrap()
            .downcast::<gtk::Viewport>()
            .unwrap()
            .child()
            .unwrap();
        let first = list.first_child().unwrap().next_sibling().unwrap();
        let links = first
            .last_child()
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap();
        links.emit_clicked();
        refresh(&panel, &st);
        let back = list
            .first_child()
            .unwrap()
            .next_sibling()
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap();
        assert_eq!(back.label().as_deref(), Some("Back to search"));
        back.emit_clicked();
        refresh(&panel, &st);
        let first = list.first_child().unwrap().next_sibling().unwrap();
        first
            .first_child()
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        refresh(&panel, &st);
        let path = list
            .first_child()
            .unwrap()
            .next_sibling()
            .unwrap()
            .last_child()
            .unwrap()
            .downcast::<gtk::Entry>()
            .unwrap();
        path.set_text("Act/Motion/Test");
        path.emit_activate();
        refresh(&panel, &st);
        pump();
        assert_eq!(st.borrow().clip().unwrap().name, "Act/Motion/Test");
        let rig = st.borrow().rig;
        st.borrow_mut()
            .apply(&[Command::AddClip {
                rig,
                clip: Clip::new("Review", FRAME),
            }])
            .unwrap();
        select.set_selected(DIAGNOSTICS as u32);
        let line = list.last_child().unwrap();
        line.first_child()
            .unwrap()
            .downcast::<gtk::Button>()
            .unwrap()
            .emit_clicked();
        assert_eq!(st.borrow().clip().unwrap().name, "Review");
        assert!(st.borrow().status.contains("Empty clip"));
        win.destroy();
        pump();
    }
}
