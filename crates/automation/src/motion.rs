//! Reusable motion interchange, shared by CLI and workspace-scoped tools.
use crate::{Selection, err};
use luma_core::{Project, Result, Rig};
use luma_document::{Command, library};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MotionFile {
    Clip,
    Preset,
}

impl MotionFile {
    pub fn detect(path: &Path) -> Option<Self> {
        let file = path.file_name()?.to_str()?.to_ascii_lowercase();
        if file.ends_with(".rigclip") {
            Some(Self::Clip)
        } else if file.ends_with(".rigpreset.json") {
            Some(Self::Preset)
        } else {
            None
        }
    }
    pub fn check(self, path: &Path) -> Result<()> {
        if Self::detect(path) != Some(self) {
            return Err(match self {
                Self::Clip => "Expected .rigclip",
                Self::Preset => "Expected .rigpreset.json",
            }
            .into());
        }
        Ok(())
    }
    pub fn import(self, rig: &Rig, bytes: &[u8], name: String) -> Result<Command> {
        match self {
            Self::Clip => {
                library::import_clip_with_audio(rig, bytes, name, luma_io::audio::from_pcm)
            }
            Self::Preset => library::import_preset(rig, bytes, name),
        }
    }
}

pub fn export_clip(path: &Path, p: &Project, sel: &Selection) -> Result<()> {
    MotionFile::Clip.check(path)?;
    let rig = sel.rig(p)?;
    let bytes =
        library::export_clip_with_audio(rig, sel.animation(rig)?, luma_io::audio::from_pcm)?;
    luma_io::save_motion(path, &bytes)
}

pub fn export_preset(path: &Path, motion: &str, duration: i64, amplitude: f64) -> Result<()> {
    MotionFile::Preset.check(path)?;
    let motion = serde_json::from_value(serde_json::json!(motion)).map_err(err)?;
    let bytes = library::export_preset(motion, duration, amplitude)?;
    luma_io::save_motion(path, &bytes)
}

/// Capture local channels before constraints. Dry runs serialize and validate
/// exactly the same payload without creating a destination.
pub fn export_pose(path: &Path, p: &Project, sel: &Selection, dry: bool) -> Result<usize> {
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("rigpose"))
    {
        return Err("Expected .rigpose".into());
    }
    let rig = sel.rig(p)?;
    let bytes = luma_document::pose::export_pose(rig, sel.clip(rig)?, sel.tick)?;
    if !dry {
        luma_io::save_motion(path, &bytes)?;
    }
    Ok(bytes.len())
}

pub fn import_pose(p: &Project, sel: &Selection, bytes: &[u8]) -> Result<Vec<Command>> {
    let rig = sel.rig(p)?;
    luma_document::pose::import_pose(rig, sel.animation(rig)?, sel.tick, bytes)
}
