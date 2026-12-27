//! Headless controls. Only the owner of the document runs transactions.
//! Live connections submit the same requests to the editor's event loop.
use luma_core::{
    AttachmentId, BoneId, ClipId, Project, ProjectId, Result, Rig, RigId, SkinId, SlotId,
    TICKS_PER_SECOND,
};
use luma_document::{Command, Document};
use luma_io::{Camera, render, sheet};
use serde_json::{Value, json};

mod artifacts;
mod audio;
mod catalog;
mod cli;
mod codex;
mod cutout;
#[cfg(any(target_os = "linux", windows))]
mod live;
mod motion;
mod preview;
mod protocol;
mod review;
mod schema;
mod service;
mod workspace;
pub use cli::run as run_cli;
pub use codex::run as run_mcp;
#[cfg(any(target_os = "linux", windows))]
pub use live::LiveSession;

const MAX_REQUEST: u64 = 2 * 1024 * 1024;
const MAX_RESPONSE: usize = 8 * 1024 * 1024;
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

struct Snapshot {
    project: Project,
    baseline: Option<Project>,
    revision: u64,
    dirty: bool,
    undo: Vec<String>,
    redo: Vec<String>,
}

impl Snapshot {
    fn read(doc: &Document) -> Self {
        Self::with_project(doc, doc.project().clone())
    }

    fn with_project(doc: &Document, project: Project) -> Self {
        Self {
            project,
            baseline: None,
            revision: doc.revision(),
            dirty: doc.dirty(),
            undo: doc.undo_labels().map(str::to_owned).collect(),
            redo: doc.redo_labels().map(str::to_owned).collect(),
        }
    }

    fn summary(&self) -> Value {
        let rigs = self.project.rigs.iter().map(|r| json!({
            "id": r.id, "name": r.name,
            "root": r.bones.iter().find(|b|b.parent.is_none()).map(|b|b.id),
            "bones": r.bones.len(), "slots": r.slots.len(), "attachments":r.attachments.len(),
            "skins":r.skins.len(), "constraints":r.constraints.len(), "clips":r.clips.len()
        })).collect::<Vec<_>>();
        json!({
            "document_id":self.project.id, "revision":self.revision, "dirty":self.dirty,
            "name":self.project.name, "rigs":rigs, "assets":self.project.assets.len(),
            "ticks_per_second": TICKS_PER_SECOND
        })
    }
}

#[derive(Default)]
struct Selection {
    rig: Option<RigId>,
    clip: Option<ClipId>,
    skin: Option<SkinId>,
    tick: i64,
    setup: bool,
    layers: Vec<luma_core::Layer>,
}

impl Selection {
    fn rig<'a>(&self, p: &'a Project) -> Result<&'a Rig> {
        match self.rig {
            Some(id) => p.rig(id),
            None => p
                .rigs
                .first()
                .ok_or_else(|| "Project contains no rig".to_owned()),
        }
    }
    fn clip(&self, rig: &Rig) -> Result<Option<ClipId>> {
        if !self.layers.is_empty() {
            return Ok(None);
        }
        if self.setup && self.clip.is_some() {
            return Err("Select a clip or request setup, not both".into());
        }
        if self.setup {
            return Ok(None);
        }
        Ok(match self.clip {
            Some(id) => Some(rig.clip(id)?.id),
            None => rig.clips.first().map(|c| c.id),
        })
    }
    fn animation(&self, rig: &Rig) -> Result<ClipId> {
        self.clip(rig)?
            .ok_or_else(|| "Animation requires a clip".to_owned())
    }
    fn pose(&self, rig: &Rig) -> Result<luma_core::Pose> {
        if self.layers.is_empty() {
            rig.sample(self.clip(rig)?, self.tick, self.skin)
        } else {
            rig.sample_layers(&self.layers, self.skin)
        }
    }
    fn frame(&self, p: &Project, size: u32) -> Result<(image::RgbaImage, Camera)> {
        let rig = self.rig(p)?;
        let pose = self.pose(rig)?;
        let camera = Camera::fit(&pose, size, size);
        Ok((render(p, &pose, camera)?, camera))
    }
    fn contact(&self, p: &Project, size: u32, frames: u32) -> Result<image::RgbaImage> {
        let rig = self.rig(p)?;
        sheet(p, rig, self.animation(rig)?, self.skin, frames, size)
    }
}

fn import_target(p: &Project, rig: Option<RigId>, bone: Option<BoneId>) -> Result<(RigId, BoneId)> {
    let r = Selection {
        rig,
        ..Default::default()
    }
    .rig(p)?;
    let bone = bone
        .or_else(|| r.bones.iter().find(|b| b.parent.is_none()).map(|b| b.id))
        .ok_or_else(|| "Root bone missing".to_owned())?;
    r.bone(bone)?;
    Ok((r.id, bone))
}

fn import_command(
    p: &Project,
    asset: luma_core::Asset,
    rig: Option<RigId>,
    bone: Option<BoneId>,
) -> Result<Command> {
    let (rig, bone) = import_target(p, rig, bone)?;
    Ok(Command::Import {
        rig,
        bone,
        asset,
        slot: SlotId::new(),
        attachment: AttachmentId::new(),
    })
}

/// Convert decoded PSD layers to a single atomic edit. Layer centres use the
/// same Y-up coordinates as the rest pose under the chosen parent.
pub fn import_layers(
    rig: RigId,
    bone: BoneId,
    art: luma_io::LayeredArt,
) -> Result<(Vec<Command>, Vec<String>)> {
    use luma_core::{Attachment, Shape, Slot, Transform};
    if art.layers.is_empty() {
        return Err("No supported raster layers".into());
    }
    let mut commands = Vec::with_capacity(art.layers.len() * 3);
    for (n, layer) in art.layers.into_iter().enumerate() {
        let slot = SlotId::new();
        let attachment = AttachmentId::new();
        let name = format!("{} • {}", layer.asset.name, n + 1);
        let shape = Shape::Region {
            asset: layer.asset.id,
            width: layer.asset.width as f64,
            height: layer.asset.height as f64,
        };
        commands.push(Command::Import {
            rig,
            bone,
            asset: layer.asset,
            slot,
            attachment,
        });
        commands.push(Command::PutAttachment {
            rig,
            attachment: Attachment {
                id: attachment,
                slot,
                name: name.clone(),
                shape,
                transform: Transform {
                    x: layer.center[0],
                    y: layer.center[1],
                    ..Default::default()
                },
            },
        });
        commands.push(Command::PutSlot {
            rig,
            slot: Slot {
                dark: [0.; 4],
                id: slot,
                name,
                bone,
                attachment: layer.visible.then_some(attachment),
                color: [1., 1., 1., layer.opacity],
                blend: layer.blend,
            },
        });
    }
    Ok((commands, art.warnings))
}

/// Audio metadata alone cannot recreate an editable event. Audio cue bytes
/// are deliberately absent from raw JSON commands.
fn check_embedded_audio(commands: &[Command]) -> Result<()> {
    let missing = |event: &luma_core::Event| event.audio.as_ref().is_some_and(|a| a.pcm.is_empty());
    if commands.iter().any(|cmd| match cmd {
        Command::AddEvent { event, .. } | Command::ReplaceEvent { event, .. } => missing(event),
        Command::AddClip { clip, .. } => clip.events.iter().any(missing),
        Command::AddRig { definition } => {
            definition.clips.iter().flat_map(|c| &c.events).any(missing)
        }
        _ => false,
    }) {
        return Err("Use headless import_audio or the editor to embed audio on an event".into());
    }
    Ok(())
}

struct Guard {
    document_id: ProjectId,
    expected_revision: u64,
}

impl Guard {
    fn check(&self, doc: &Document) -> Result<()> {
        if doc.project().id != self.document_id || doc.revision() != self.expected_revision {
            Err(format!(
                "REVISION_CONFLICT: active document {} revision {}",
                doc.project().id,
                doc.revision()
            ))
        } else {
            Ok(())
        }
    }
}

enum Edit {
    Undo,
    Redo,
    Apply {
        commands: Vec<Command>,
        dry_run: bool,
    },
}

/// A request to select and scrub a clip in the connected desktop only.
/// No project fields, revision counters or history entries are changed.
#[derive(Clone, Copy, serde::Serialize)]
pub struct PlaybackView {
    pub rig: RigId,
    pub clip: ClipId,
    pub tick: i64,
    pub play: bool,
}
enum Request {
    #[cfg(any(target_os = "linux", windows))]
    Show(Guard, PlaybackView),
    Read,
    Compare,
    Edit(Guard, Edit),
}

impl Request {
    fn execute(self, doc: &mut Document) -> Result<Snapshot> {
        #[cfg(any(target_os = "linux", windows))]
        if let Self::Show(ref guard, view) = self {
            guard.check(doc)?;
            let clip = doc.project().rig(view.rig)?.clip(view.clip)?;
            if view.tick < 0 || view.tick > clip.duration || (view.play && clip.duration == 0) {
                return Err("INVALID_TIME: Cannot show this time in the selected clip".into());
            }
        }
        if let Self::Compare = self {
            let mut snapshot = Snapshot::read(doc);
            snapshot.baseline = Some(doc.saved().clone());
            return Ok(snapshot);
        }
        if let Self::Edit(guard, edit) = self {
            guard.check(doc)?;
            let rev = guard.expected_revision;
            match edit {
                Edit::Undo => doc.undo(rev)?,
                Edit::Redo => doc.redo(rev)?,
                Edit::Apply { commands, dry_run } => {
                    let project = doc.apply(rev, &commands, dry_run)?;
                    return Ok(Snapshot::with_project(doc, project));
                }
            }
        }
        Ok(Snapshot::read(doc))
    }
}
