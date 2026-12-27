//! The single edit boundary shared by the studio, CLI and MCP.
use luma_core::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
mod fixture;
pub mod library;
pub mod mesh;
pub mod motion;
pub mod pose;
pub mod setup;
pub mod timeline;
pub use fixture::{blank, demo};
pub use mesh::normalize;
pub use motion::{Motion, generate};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    /// Raw RGBA only enters via the local image decoder.
    #[serde(skip)]
    AddAsset {
        asset: Asset,
    },
    #[serde(skip)]
    ReplaceAsset {
        asset: Asset,
    },
    AddRig {
        definition: Rig,
    },
    RemoveRig {
        rig: RigId,
    },
    AddBone {
        rig: RigId,
        bone: Bone,
    },
    UpdateBone {
        rig: RigId,
        bone: Bone,
    },
    Reparent {
        rig: RigId,
        bone: BoneId,
        parent: BoneId,
        preserve_world: bool,
    },
    DeleteBone {
        rig: RigId,
        bone: BoneId,
    },
    Import {
        rig: RigId,
        bone: BoneId,
        asset: Asset,
        slot: SlotId,
        attachment: AttachmentId,
    },
    PutSlot {
        rig: RigId,
        slot: Slot,
    },
    PutAttachment {
        rig: RigId,
        attachment: Attachment,
    },
    DeleteSkin {
        rig: RigId,
        id: SkinId,
    },
    OrderSkins {
        rig: RigId,
        order: Vec<SkinId>,
    },
    PutSkin {
        rig: RigId,
        skin: Skin,
    },
    PutConstraint {
        rig: RigId,
        constraint: Constraint,
    },
    DeleteConstraint {
        rig: RigId,
        id: ConstraintId,
    },
    OrderConstraints {
        rig: RigId,
        order: Vec<ConstraintId>,
    },
    DrawOrder {
        rig: RigId,
        order: Vec<SlotId>,
    },
    EditMesh {
        rig: RigId,
        attachment: AttachmentId,
        edit: mesh::Edit,
    },
    MeshGrid {
        rig: RigId,
        attachment: AttachmentId,
        columns: u32,
        rows: u32,
    },
    SetWeights {
        rig: RigId,
        attachment: AttachmentId,
        vertex: VertexId,
        weights: BTreeMap<BoneId, f64>,
    },
    Bind {
        rig: RigId,
        attachment: AttachmentId,
        bones: Vec<BoneId>,
    },
    AddClip {
        rig: RigId,
        clip: Clip,
    },
    DeleteClip {
        rig: RigId,
        clip: ClipId,
    },
    RenameClip {
        rig: RigId,
        clip: ClipId,
        name: String,
    },
    Duration {
        rig: RigId,
        clip: ClipId,
        duration: i64,
    },
    Generate {
        rig: RigId,
        id: ClipId,
        name: String,
        motion: Motion,
        duration: i64,
        amplitude: f64,
    },
    DuplicateClip {
        rig: RigId,
        clip: ClipId,
        id: ClipId,
        name: String,
        #[serde(default)]
        reverse: bool,
        #[serde(default)]
        mirror: bool,
    },
    SetKey {
        rig: RigId,
        clip: ClipId,
        bone: BoneId,
        channel: Channel,
        tick: i64,
        value: f64,
        #[serde(default)]
        curve: Curve,
    },
    Key {
        rig: RigId,
        clip: ClipId,
        target: Target,
        tick: i64,
        value: Value,
        #[serde(default)]
        curve: Curve,
    },
    /// Internal clipboard insert keeps full outgoing component metadata.
    #[serde(skip)]
    InsertKey {
        rig: RigId,
        clip: ClipId,
        target: Target,
        key: Key,
    },
    EditTimeline {
        rig: RigId,
        clip: ClipId,
        keys: Vec<KeyId>,
        edit: timeline::Edit,
    },
    DeleteKey {
        rig: RigId,
        clip: ClipId,
        key: KeyId,
    },
    MoveKeys {
        rig: RigId,
        clip: ClipId,
        keys: Vec<KeyId>,
        delta: i64,
        #[serde(default)]
        copy: bool,
    },
    #[serde(skip)]
    ReplaceEvent {
        rig: RigId,
        clip: ClipId,
        event: Event,
    },
    AddEvent {
        rig: RigId,
        clip: ClipId,
        event: Event,
    },
}

pub struct Document {
    current: Project,
    saved: Project,
    past: VecDeque<(Project, String)>,
    future: Vec<(Project, String)>,
    revision: u64,
}

impl Document {
    pub fn new(project: Project, revision: u64) -> Result<Self> {
        project.validate()?;
        Ok(Self {
            saved: project.clone(),
            current: project,
            past: VecDeque::new(),
            future: vec![],
            revision,
        })
    }
    pub fn saved(&self) -> &Project {
        &self.saved
    }
    pub fn project(&self) -> &Project {
        &self.current
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn dirty(&self) -> bool {
        self.current != self.saved
    }
    pub fn mark_saved(&mut self) {
        self.saved = self.current.clone()
    }
    /// Background saves must use the snapshot that actually reached disk.
    /// Edits and history navigation can happen while the worker is writing.
    pub fn mark_saved_snapshot(&mut self, snapshot: Project) -> Result<()> {
        if snapshot.id != self.current.id {
            return Err("Save result belongs to a different project".into());
        }
        self.saved = snapshot;
        Ok(())
    }
    pub fn undo_labels(&self) -> impl Iterator<Item = &str> {
        self.past.iter().rev().map(|(_, label)| label.as_str())
    }
    pub fn redo_labels(&self) -> impl Iterator<Item = &str> {
        self.future.iter().rev().map(|(_, label)| label.as_str())
    }
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }
    fn next(&self, expected: u64) -> Result<u64> {
        if self.revision != expected {
            return Err(format!(
                "REVISION_CONFLICT: expected {expected}, current {}",
                self.revision
            ));
        }
        expected
            .checked_add(1)
            .ok_or_else(|| "Revision limit reached".into())
    }
    pub fn undo(&mut self, expected: u64) -> Result<()> {
        let next = self.next(expected)?;
        let (previous, label) = self.past.pop_back().ok_or("No edits to undo")?;
        self.future
            .push((std::mem::replace(&mut self.current, previous), label));
        self.revision = next;
        Ok(())
    }
    pub fn redo(&mut self, expected: u64) -> Result<()> {
        let next = self.next(expected)?;
        let (future, label) = self.future.pop().ok_or("No edits to redo")?;
        self.past
            .push_back((std::mem::replace(&mut self.current, future), label));
        self.revision = next;
        Ok(())
    }
    pub fn apply(&mut self, expected: u64, commands: &[Command], dry_run: bool) -> Result<Project> {
        let next = self.next(expected)?;
        if commands.is_empty() || commands.len() > 4096 {
            return Err("Expected 1 to 4096 commands".into());
        }
        let mut draft = self.current.clone();
        let mut items_left = 1_000_000usize;
        for (i, cmd) in commands.iter().enumerate() {
            // Bound operations that expand a small request into many objects.
            let growth = match cmd {
                Command::EditMesh {
                    rig,
                    attachment,
                    edit,
                } => mesh::cost(&draft, *rig, *attachment, edit)?,
                Command::MeshGrid { columns, rows, .. } => {
                    (*columns as usize + 1).saturating_mul(*rows as usize + 1)
                }
                Command::DuplicateClip { rig, clip, .. } => {
                    let src = draft.rig(*rig)?.clip(*clip)?;
                    let mut total = 1 + src.events.len();
                    for t in &src.tracks {
                        total += 1 + t.keys.len();
                        for k in &t.keys {
                            total += match &k.value {
                                Value::Deform(v) => v.len(),
                                Value::Order(o) => o.len(),
                                _ => 0,
                            }
                        }
                    }
                    total
                }
                Command::Bind {
                    rig,
                    attachment,
                    bones,
                } => mesh::bind_count(draft.rig(*rig)?, *attachment)?.saturating_mul(bones.len()),
                Command::MoveKeys { keys, .. } | Command::EditTimeline { keys, .. } => keys.len(),
                _ => 1,
            };
            items_left = items_left
                .checked_sub(growth)
                .ok_or("Batch exceeds generated geometry or key budget")?;
            execute(&mut draft, cmd.clone()).map_err(|e| format!("Command {}: {e}", i + 1))?;
        }
        timeline::refresh_automatic(&mut draft, &self.current)?;
        draft.validate()?;
        if !dry_run {
            if self.past.len() >= 64 {
                self.past.pop_front();
            }
            let label = match &commands[0] {
                Command::SetKey { channel, .. } => format!("Key {channel:?}"),
                Command::Key { .. } => "Key property".into(),
                Command::EditTimeline { .. } => "Edit selected keys".into(),
                Command::AddClip { clip, .. } => format!("New clip {}", clip.name),
                Command::RenameClip { name, .. } => format!("Rename clip to {name}"),
                Command::UpdateBone { bone, .. } => format!("Edit {}", bone.name),
                Command::AddBone { bone, .. } => format!("New bone {}", bone.name),
                Command::AddAsset { asset } => format!("Add artwork {}", asset.name),
                Command::ReplaceAsset { asset } => format!("Update art {}", asset.name),
                Command::Import { asset, .. } => format!("Import {}", asset.name),
                Command::PutSlot { slot, .. } => format!("Edit slot {}", slot.name),
                Command::PutAttachment { attachment, .. } => format!("Edit {}", attachment.name),
                Command::PutSkin { skin, .. } => format!("Edit skin {}", skin.name),
                Command::PutConstraint { constraint, .. } => {
                    format!("Edit solver {}", constraint.name)
                }
                Command::Generate { name, .. } => format!("Generate {name}"),
                Command::SetWeights { .. } => "Paint weights".into(),
                Command::Reparent { .. } => "Reparent bone".into(),
                Command::DeleteBone { .. } => "Delete bone".into(),
                Command::MoveKeys { .. } => "Move or duplicate keys".into(),
                Command::ReplaceEvent { event, .. } | Command::AddEvent { event, .. } => {
                    format!("Event {}", event.name)
                }
                Command::MeshGrid { .. } => "Mesh grid".into(),
                Command::DrawOrder { .. } => "Draw order".into(),
                Command::DuplicateClip { name, .. } => format!("Duplicate to {name}"),
                Command::DeleteKey { .. } => "Delete key".into(),
                _ => "Document edit".into(),
            };
            let label = if commands.len() > 1 {
                format!("{label}  +{}", commands.len() - 1)
            } else {
                label
            };
            self.past
                .push_back((std::mem::replace(&mut self.current, draft.clone()), label));
            self.future.clear();
            self.revision = next;
        }
        Ok(draft)
    }
}

fn edit(p: &mut Project, id: RigId) -> Result<&mut Rig> {
    p.rigs
        .iter_mut()
        .find(|r| r.id == id)
        .ok_or_else(|| format!("Unknown rig {id}"))
}
fn clip_mut(r: &mut Rig, id: ClipId) -> Result<&mut Clip> {
    r.clips
        .iter_mut()
        .find(|c| c.id == id)
        .ok_or_else(|| format!("Unknown clip {id}"))
}
fn remove_item<T>(items: &mut Vec<T>, test: impl Fn(&T) -> bool) -> Result<()> {
    let pos = items.iter().position(test).ok_or("Unknown entity")?;
    items.remove(pos);
    Ok(())
}
fn put<T>(items: &mut Vec<T>, new: T, test: impl Fn(&T) -> bool) {
    match items.iter_mut().find(|x| test(x)) {
        Some(existing) => *existing = new,
        None => items.push(new),
    }
}

fn execute(p: &mut Project, cmd: Command) -> Result<()> {
    use Command::*;
    match cmd {
        AddRig { definition } => p.rigs.push(definition),
        RemoveRig { rig } => remove_item(&mut p.rigs, |r| r.id == rig)?,
        AddBone { rig, bone } => edit(p, rig)?.bones.push(bone),
        UpdateBone { rig, bone } => {
            let old = edit(p, rig)?
                .bones
                .iter_mut()
                .find(|b| b.id == bone.id)
                .ok_or("Unknown bone")?;
            if old.parent != bone.parent {
                return Err("Use reparent to change a parent".into());
            }
            *old = bone;
        }
        Reparent {
            rig,
            bone,
            parent,
            preserve_world,
        } => {
            let r = edit(p, rig)?;
            let mut replacement = r.bone(bone)?.clone();
            if replacement.parent.is_none() {
                return Err("Cannot move the root".into());
            }
            r.bone(parent)?;
            if preserve_world {
                let world = r.setup_world()?;
                replacement.rest = setup::local_preserving_turns(
                    world[&parent],
                    world[&bone],
                    replacement.inherit,
                    replacement.rest,
                )?;
            }
            replacement.parent = Some(parent);
            put(&mut r.bones, replacement, |b| b.id == bone);
        }
        DeleteBone { rig, bone } => {
            let r = edit(p, rig)?;
            if r.bone(bone)?.parent.is_none() {
                return Err("Cannot remove the root".into());
            }
            remove_item(&mut r.bones, |b| b.id == bone)?;
        }
        AddAsset { asset } => {
            asset.validate()?;
            if p.assets.iter().any(|a| a.id == asset.id) {
                return Err("Duplicate artwork ID".into());
            }
            p.assets.push(asset);
        }
        ReplaceAsset { asset } => {
            asset.validate()?;
            let old = p
                .assets
                .iter_mut()
                .find(|a| a.id == asset.id)
                .ok_or("Artwork was removed")?;
            *old = asset;
        }
        Import {
            rig,
            bone,
            asset,
            slot,
            attachment,
        } => {
            asset.validate()?;
            let r = edit(p, rig)?;
            let mut name = asset.name.clone();
            let mut n = 2;
            while r.slots.iter().any(|s| s.name == name) {
                name = format!("{} {n}", asset.name);
                n += 1;
            }
            r.slots.push(Slot {
                dark: [0.; 4],
                id: slot,
                name: name.clone(),
                bone,
                attachment: Some(attachment),
                color: WHITE,
                blend: Blend::Normal,
            });
            r.attachments.push(Attachment {
                id: attachment,
                name,
                slot,
                transform: Transform::default(),
                shape: Shape::Region {
                    asset: asset.id,
                    width: asset.width as f64,
                    height: asset.height as f64,
                },
            });
            p.assets.push(asset)
        }
        PutSlot { rig, slot } => {
            let id = slot.id;
            put(&mut edit(p, rig)?.slots, slot, |s| s.id == id)
        }
        PutAttachment { rig, attachment } => {
            let id = attachment.id;
            let r = edit(p, rig)?;
            mesh::check_topology(r, &attachment)?;
            put(&mut r.attachments, attachment, |a| a.id == id)
        }
        DeleteSkin { rig, id } => remove_item(&mut edit(p, rig)?.skins, |s| s.id == id)?,
        OrderSkins { rig, order } => reorder(&mut edit(p, rig)?.skins, order, |s| s.id)?,
        PutSkin { rig, skin } => {
            let id = skin.id;
            put(&mut edit(p, rig)?.skins, skin, |s| s.id == id)
        }
        PutConstraint { rig, constraint } => {
            let id = constraint.id;
            put(&mut edit(p, rig)?.constraints, constraint, |c| c.id == id)
        }
        DeleteConstraint { rig, id } => {
            remove_item(&mut edit(p, rig)?.constraints, |c| c.id == id)?
        }
        DrawOrder { rig, order } => reorder(&mut edit(p, rig)?.slots, order, |s| s.id)?,
        OrderConstraints { rig, order } => {
            reorder(&mut edit(p, rig)?.constraints, order, |c| c.id)?
        }
        EditMesh {
            rig,
            attachment,
            edit,
        } => mesh::execute(p, rig, attachment, edit)?,
        MeshGrid {
            rig,
            attachment,
            columns,
            rows,
        } => mesh::grid(edit(p, rig)?, attachment, columns, rows)?,
        Bind {
            rig,
            attachment,
            bones,
        } => mesh::bind(edit(p, rig)?, attachment, &bones)?,
        SetWeights {
            rig,
            attachment,
            vertex,
            mut weights,
        } => {
            normalize(&mut weights)?;
            let verts = mesh::vertices(edit(p, rig)?, attachment)?;
            verts
                .iter_mut()
                .find(|v| v.id == vertex)
                .ok_or("Unknown vertex")?
                .weights = weights;
        }
        AddClip { rig, clip } => edit(p, rig)?.clips.push(clip),
        DeleteClip { rig, clip } => remove_item(&mut edit(p, rig)?.clips, |c| c.id == clip)?,
        RenameClip { rig, clip, name } => clip_mut(edit(p, rig)?, clip)?.name = name,
        Duration {
            rig,
            clip,
            duration,
        } => clip_mut(edit(p, rig)?, clip)?.duration = duration,
        Generate {
            rig,
            id,
            name,
            motion,
            duration,
            amplitude,
        } => {
            let r = edit(p, rig)?;
            let clip = generate(r, id, name, motion, duration, amplitude)?;
            r.clips.push(clip);
        }
        DuplicateClip {
            rig,
            clip,
            id,
            name,
            reverse,
            mirror,
        } => {
            let r = edit(p, rig)?;
            let new = motion::duplicate(r, clip, id, name, reverse, mirror)?;
            r.clips.push(new)
        }
        SetKey {
            rig,
            clip,
            bone,
            channel,
            tick,
            value,
            curve,
        } => key(
            clip_mut(edit(p, rig)?, clip)?,
            Target::Bone { bone, channel },
            tick,
            Value::Scalar(value),
            curve,
        ),
        Key {
            rig,
            clip,
            target,
            tick,
            value,
            curve,
        } => key(clip_mut(edit(p, rig)?, clip)?, target, tick, value, curve),
        InsertKey {
            rig,
            clip,
            target,
            key: k,
        } => {
            let c = clip_mut(edit(p, rig)?, clip)?;
            if let Some(t) = c.tracks.iter_mut().find(|t| t.target == target) {
                let index = t.keys.partition_point(|old| old.tick < k.tick);
                t.keys.insert(index, k);
            } else {
                c.tracks.push(Track {
                    id: TrackId::new(),
                    target,
                    keys: vec![k],
                });
            }
        }
        EditTimeline {
            rig,
            clip,
            keys,
            edit: operation,
        } => timeline::apply(clip_mut(edit(p, rig)?, clip)?, keys, operation)?,
        DeleteKey { rig, clip, key } => {
            let clip = clip_mut(edit(p, rig)?, clip)?;
            if let Some(i) = clip
                .tracks
                .iter()
                .position(|t| t.keys.iter().any(|k| k.id == key))
            {
                remove_item(&mut clip.tracks[i].keys, |k| k.id == key)?;
                if clip.tracks[i].keys.is_empty() {
                    clip.tracks.remove(i);
                }
            } else {
                remove_item(&mut clip.events, |e| e.id == key)?
            }
        }
        MoveKeys {
            rig,
            clip,
            keys,
            delta,
            copy,
        } => {
            let clip = clip_mut(edit(p, rig)?, clip)?;
            let mut wanted: BTreeSet<_> = keys.into_iter().collect();
            if wanted.is_empty() {
                return Err("Select keys to move".into());
            }
            for track in &mut clip.tracks {
                let mut extra = vec![];
                for k in &mut track.keys {
                    if wanted.remove(&k.id) {
                        let tick = k.tick.checked_add(delta).ok_or("Time overflow")?;
                        if copy {
                            extra.push(luma_core::Key {
                                tick,
                                id: KeyId::new(),
                                ..k.clone()
                            })
                        } else {
                            k.tick = tick
                        }
                    }
                }
                track.keys.extend(extra);
                track.keys.sort_by_key(|k| k.tick);
            }
            let mut more = Vec::new();
            for e in &mut clip.events {
                if wanted.remove(&e.id) {
                    let tick = e.tick.checked_add(delta).ok_or("Time overflow")?;
                    if copy {
                        more.push(Event {
                            id: KeyId::new(),
                            tick,
                            ..e.clone()
                        });
                    } else {
                        e.tick = tick;
                    }
                }
            }
            clip.events.extend(more);
            clip.events.sort_by_key(|e| e.tick);
            if !wanted.is_empty() {
                return Err("Selection includes an unknown key".into());
            }
        }
        ReplaceEvent { rig, clip, event } => {
            let c = clip_mut(edit(p, rig)?, clip)?;
            let found = c
                .events
                .iter_mut()
                .find(|e| e.id == event.id)
                .ok_or("Unknown event")?;
            *found = event;
            c.events.sort_by_key(|e| e.tick);
        }
        AddEvent { rig, clip, event } => {
            let c = clip_mut(edit(p, rig)?, clip)?;
            c.events.push(event);
            c.events.sort_by_key(|e| e.tick);
        }
    }
    Ok(())
}
fn key(c: &mut Clip, target: Target, tick: i64, value: Value, curve: Curve) {
    let index = c
        .tracks
        .iter()
        .position(|t| t.target == target)
        .unwrap_or_else(|| {
            c.tracks.push(Track {
                id: TrackId::new(),
                target,
                keys: vec![],
            });
            c.tracks.len() - 1
        });
    let keys = &mut c.tracks[index].keys;
    match keys.binary_search_by_key(&tick, |k| k.tick) {
        Ok(i) => {
            keys[i].value = value;
            keys[i].curve = curve;
        }
        Err(i) => keys.insert(
            i,
            Key {
                automatic: Default::default(),
                components: Default::default(),
                id: KeyId::new(),
                tick,
                value,
                curve,
            },
        ),
    }
}

fn reorder<T, Id: Ord>(items: &mut Vec<T>, order: Vec<Id>, id: impl Fn(&T) -> Id) -> Result<()> {
    if order.len() != items.len() {
        return Err("Order must contain every ID exactly once".into());
    }
    let mut map: BTreeMap<_, _> = items.drain(..).map(|s| (id(&s), s)).collect();
    for id in order {
        items.push(map.remove(&id).ok_or("Unknown or repeated ID in order")?)
    }
    Ok(())
}
