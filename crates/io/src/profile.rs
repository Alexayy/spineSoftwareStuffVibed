//! Export presets contain only typed parameters. An invocation supplies the
//! output path, so a document cannot redirect writes or supply encoder flags.
use crate::{Media, bundle, media, publish};
use luma_core::*;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    path::Path,
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
};

pub const MAX_PROFILE_BYTES: usize = 32 << 10;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ExportProfile {
    pub format: String,
    pub version: u32,
    pub name: String,
    /// None selects a runtime package.
    pub media: Option<Media>,
    pub rig: Option<RigId>,
    pub clip: Option<ClipId>,
    pub skin: Option<SkinId>,
    pub frames: u32,
    pub size: u32,
    pub start_tick: i64,
    pub end_tick: Option<i64>,
    pub include_last: bool,
    /// Complete clip cycles for fixed-step physics before tick zero.
    #[serde(default)]
    pub preroll_cycles: u8,
    #[serde(default)]
    pub audio: bool,
    pub jpeg_quality: u8,
    pub loops: u16,
    pub supersample: u8,
    pub background: Option<[u8; 4]>,
    pub page_size: Option<u32>,
    pub padding: u32,
    pub extrusion: u32,
    pub trim: bool,
    pub rotate: bool,
    pub aliases: bool,
}

impl ExportProfile {
    pub fn runtime(page_size: Option<u32>) -> Self {
        Self {
            format: "luma.export".into(),
            version: 1,
            name: "Runtime".into(),
            media: None,
            rig: None,
            clip: None,
            skin: None,
            frames: 1,
            size: 256,
            start_tick: 0,
            end_tick: None,
            include_last: false,
            preroll_cycles: 0,
            audio: false,
            jpeg_quality: 95,
            loops: 0,
            supersample: 1,
            background: None,
            page_size,
            padding: 1,
            extrusion: 1,
            trim: true,
            rotate: true,
            aliases: true,
        }
    }
    pub fn images(format: Media, frames: u32, size: u32) -> Self {
        Self {
            media: Some(format),
            name: format!("{format:?}"),
            frames,
            size,
            ..Self::runtime(None)
        }
    }
    pub fn validate(&self) -> Result<()> {
        if self.format != "luma.export" || self.version != 1 {
            return Err("Expected luma.export version 1".into());
        }
        if self.name.trim().is_empty()
            || self.name.len() > 256
            || self.name.chars().any(char::is_control)
        {
            return Err("Invalid profile name".into());
        }
        if self.padding > 32
            || self.extrusion > self.padding
            || self.page_size.is_some_and(|v| {
                !(3..=luma_runtime::MAX_SIDE).contains(&v) || v <= 2 * self.padding
            })
        {
            return Err(
                "Atlas padding must be 0 to 32, at least the extrusion, and fit the page".into(),
            );
        }
        if self.start_tick < 0
            || self.end_tick.is_some_and(|end| end < self.start_tick)
            || !(1..=100).contains(&self.jpeg_quality)
            || !(1..=4096).contains(&self.size)
            || !(1..=1024).contains(&self.frames)
            || !matches!(self.supersample, 1 | 2 | 4)
        {
            return Err("Invalid frame count, size, range, JPEG quality or supersampling".into());
        }
        if self.audio && !matches!(self.media, None | Some(Media::Mov | Media::Avi)) {
            return Err("Audio requires a runtime bundle, AVI or MOV".into());
        }
        if self.preroll_cycles > 16 || (self.media.is_none() && self.preroll_cycles > 0) {
            return Err("Physics preroll is available for media only, up to 16 cycles".into());
        }
        if self.include_last && self.frames < 2 {
            return Err("Including both endpoints needs at least two frames".into());
        }
        let pixels = (self.size as u64 * self.supersample as u64).pow(2);
        if pixels > 64 << 20 || pixels * self.frames as u64 > 256 << 20 {
            return Err("Export exceeds the raster pixel budget".into());
        }
        if self.media.is_none()
            && self.rig.is_none()
            && (self.clip.is_some() || self.skin.is_some())
        {
            return Err("Select a specific rig before filtering runtime clips or skins".into());
        }
        Ok(())
    }
    pub fn from_bytes(data: &[u8]) -> Result<Self> {
        if data.len() > MAX_PROFILE_BYTES {
            return Err("Export profile exceeds 32 KiB".into());
        }
        let p: Self = serde_json::from_slice(data).map_err(|e| e.to_string())?;
        p.validate()?;
        Ok(p)
    }
    pub(crate) fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        serde_json::to_vec_pretty(self).map_err(|e| e.to_string())
    }
    pub fn selection<'a>(&self, p: &'a Project) -> Result<(&'a Rig, ClipId)> {
        let r = match self.rig {
            Some(id) => p.rig(id)?,
            None => p.rigs.first().ok_or("No rigs")?,
        };
        let clip = match self.clip {
            Some(id) => r.clip(id)?,
            None => r.clips.first().ok_or("No clips")?,
        };
        if self
            .skin
            .is_some_and(|id| !r.skins.iter().any(|s| s.id == id))
        {
            return Err("Unknown profile skin".into());
        }
        if self.end_tick.unwrap_or(clip.duration) > clip.duration || self.start_tick > clip.duration
        {
            return Err("Export range exceeds selected clip".into());
        }
        Ok((r, clip.id))
    }
    /// Filter a runtime snapshot with the same validation as bundle export.
    pub fn runtime_project(&self, project: &Project) -> Result<Project> {
        let Some(id) = self.rig else {
            return Ok(project.clone());
        };
        let mut rig = project.rig(id)?.clone();
        if let Some(clip) = self.clip {
            rig.clip(clip)?;
            let mut keep = BTreeSet::from([clip]);
            for c in &rig.constraints {
                if let Solver::Driver { clip, .. } | Solver::Slider { clip, .. } = c.solver {
                    keep.insert(clip);
                }
            }
            rig.clips.retain(|c| keep.contains(&c.id));
        }
        if let Some(id) = self.skin {
            let selected = rig
                .skins
                .iter()
                .find(|s| s.id == id)
                .ok_or("Unknown profile skin")?;
            if rig.skins.iter().any(|s| {
                !s.bones.is_subset(&selected.bones)
                    || !s.constraints.is_subset(&selected.constraints)
            }) {
                return Err("Export all skins to preserve the activation rules for skin-specific bones and constraints".into());
            }
            rig.skins.retain(|s| s.id == id);
            if rig.skins.is_empty() {
                return Err("Unknown profile skin".into());
            }
        }
        let mut used = BTreeSet::new();
        for a in &rig.attachments {
            match &a.shape {
                Shape::Region { asset, .. }
                | Shape::Mesh { asset, .. }
                | Shape::Linked { asset, .. } => {
                    used.insert(*asset);
                }
                Shape::Sequence { assets, .. } => used.extend(assets.iter().copied()),
                _ => (),
            }
        }
        let filtered = Project {
            id: project.id,
            name: project.name.clone(),
            rigs: vec![rig],
            assets: project
                .assets
                .iter()
                .filter(|a| used.contains(&a.id))
                .cloned()
                .collect(),
        };
        filtered.validate()?;
        Ok(filtered)
    }
}

fn suffix(path: &Path) -> Result<()> {
    if !path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.ends_with(".rigexport.json"))
    {
        return Err("Expected a .rigexport.json filename".into());
    }
    Ok(())
}
pub fn load_profile(path: &Path) -> Result<ExportProfile> {
    suffix(path)?;
    ExportProfile::from_bytes(&luma_runtime::read_limited(path, MAX_PROFILE_BYTES)?)
}
pub fn save_profile(path: &Path, profile: &ExportProfile) -> Result<()> {
    suffix(path)?;
    let _lock = publish::lock(path)?;
    publish::bytes(path, &profile.encode()?, false)
}
pub fn export_profile(
    path: &Path,
    project: &Project,
    profile: &ExportProfile,
    cancel: &AtomicBool,
) -> Result<()> {
    export_profile_tracked(path, project, profile, cancel, &AtomicU32::new(0))
}

/// Updates `rendered` after rasterizing each media frame. The job may still
/// be encoding, verifying or publishing the result after the last frame.
pub fn export_profile_tracked(
    path: &Path,
    project: &Project,
    profile: &ExportProfile,
    cancel: &AtomicBool,
    rendered: &AtomicU32,
) -> Result<()> {
    rendered.store(0, Ordering::Relaxed);
    media::check(cancel)?;
    project.validate()?;
    profile.validate()?;
    if profile.media.is_some() {
        let (rig, clip) = profile.selection(project)?;
        media::write(path, project, rig, clip, profile, cancel, rendered)
    } else {
        bundle::write(path, &profile.runtime_project(project)?, profile, cancel)
    }
}

/// All-or-nothing batch publication. Only one project's decoded art is held
/// at a time. The manifest ties each output to the input revision and digest.
pub fn export_batch(
    path: &Path,
    inputs: &[std::path::PathBuf],
    profile: &ExportProfile,
    cancel: &AtomicBool,
) -> Result<()> {
    if !(1..=64).contains(&inputs.len()) {
        return Err("Expected 1 to 64 input project files".into());
    }
    profile.validate()?;
    publish::directory(path, |stage| {
        let mut items = vec![];
        for (index, file) in inputs.iter().enumerate() {
            media::check(cancel)?;
            let bytes = luma_runtime::read_limited(file, super::archive::MAX_BYTES)?;
            let hash = luma_runtime::digest(&bytes);
            let (p, rev) = super::load_bytes(&bytes)?;
            drop(bytes);
            let name = format!("project-{index:04}");
            export_profile(&stage.join(&name), &p, profile, cancel)
                .map_err(|e| format!("Project {index}: {e}"))?;
            items.push(serde_json::json!({"project_id":p.id,"name":p.name,"revision":rev,"sha256":hash,"directory":name}));
        }
        let manifest = serde_json::json!({"version":1,"format":"luma.batch","items":items});
        let bytes = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
        std::fs::write(stage.join("batch.json"), bytes).map_err(|e| e.to_string())?;
        media::check(cancel)
    })
}
