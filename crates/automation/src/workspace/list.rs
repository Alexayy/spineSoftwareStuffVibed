//! Discovery exposes only approved input names, sizes and the tool to use.
//! No canonical paths, directory structure, private JSON names or file data.
use super::*;
use serde::{Deserialize, de::IgnoredAny};

pub(crate) const KINDS: [&str; 7] = [
    "project",
    "image",
    "audio",
    "export_profile",
    "skeleton",
    "atlas",
    "motion",
];
pub(crate) const SCAN_LIMIT: usize = 4096;
const JSON_SCAN_BYTES: usize = 32 << 20;

struct Source {
    kind: &'static str,
    tool: &'static str,
    max: usize,
}

fn source(name: &str) -> Option<Source> {
    let path = Path::new(name);
    let (kind, tool, max) = match MotionFile::detect(path) {
        Some(MotionFile::Clip) => ("motion", "import_clip", luma_io::MAX_MOTION_BYTES),
        Some(MotionFile::Preset) => ("motion", "apply_motion_preset", luma_io::MAX_MOTION_BYTES),
        None => match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "rigproj" => ("project", "open_project", MAX_PROJECT),
            "png" | "jpeg" | "jpg" => ("image", "import_image", MAX_PAGE),
            "psd" => ("image", "import_layered_art", luma_io::MAX_PSD_BYTES),
            "wav" | "ogg" | "mp3" => ("audio", "import_audio", luma_io::audio::MAX_INPUT_BYTES),
            "rigpose" => ("motion", "import_pose", luma_io::MAX_MOTION_BYTES),
            "atlas" => ("atlas", "unpack_atlas", luma_io::MAX_ATLAS_TEXT),
            "json" if name.ends_with(".rigexport.json") => (
                "export_profile",
                "read_export_profile",
                luma_io::MAX_PROFILE_BYTES,
            ),
            "json" => (
                "skeleton",
                "import_skeleton_json",
                luma_io::MAX_SKELETON_JSON,
            ),
            _ => return None,
        },
    };
    Some(Source { kind, tool, max })
}

// No unique skeleton extension exists. Ignore arbitrary JSON files without
// exposing their names or parsing project contents into an unbounded DOM.
fn skeleton(bytes: &[u8]) -> bool {
    #[derive(Deserialize)]
    struct Header {
        spine: String,
    }
    #[derive(Deserialize)]
    struct Candidate {
        skeleton: Header,
        bones: Vec<IgnoredAny>,
    }
    serde_json::from_slice::<Candidate>(bytes)
        .is_ok_and(|c| luma_io::supports_skeleton_version(&c.skeleton.spine) && !c.bones.is_empty())
}

fn visible(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM
        if meta.file_attributes() & 0x6 != 0 {
            return false;
        }
    }
    ordinary(meta)
}

impl Workspace {
    pub(super) fn list_workspace(&self, a: &Value) -> Result<Value> {
        let filter = a["kind"].as_str();
        let offset = a["offset"].as_u64().unwrap_or(0) as usize;
        let limit = a["limit"].as_u64().unwrap_or(64) as usize;
        let mut directory = fs::read_dir(&self.root).map_err(err)?;
        let mut candidates = Vec::new();
        for entry in directory.by_ref().take(SCAN_LIMIT) {
            let Ok(name) = entry.map_err(err)?.file_name().into_string() else {
                continue;
            };
            let Some(input) = source(&name) else {
                continue;
            };
            if filter.is_some_and(|kind| kind != input.kind) {
                continue;
            }
            let Ok(path) = self.path(&name, &[]) else {
                continue;
            };
            let Ok(meta) = path.symlink_metadata() else {
                continue;
            };
            if visible(&meta) && meta.len() <= input.max as u64 {
                candidates.push((name, input, meta.len()));
            }
        }
        let mut truncated = directory.next().is_some();
        candidates.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        let mut json_left = JSON_SCAN_BYTES;
        let mut total = 0;
        let mut files = Vec::new();
        for (name, input, bytes) in candidates {
            if input.kind == "skeleton" {
                let Some(left) = json_left.checked_sub(bytes as usize) else {
                    truncated = true;
                    continue;
                };
                json_left = left;
                // Reopen through the anchored workspace reader, bound by the
                // size already charged. Skip inputs changed since scanning.
                if !self
                    .read(&name, bytes as usize)
                    .is_ok_and(|data| data.len() as u64 == bytes && skeleton(&data))
                {
                    continue;
                }
            }
            if total >= offset && files.len() < limit {
                files.push(json!({"path":name,"kind":input.kind,"tool":input.tool,"bytes":bytes}));
            }
            total += 1;
        }
        let end = offset + files.len();
        Ok(
            json!({"files":files,"offset":offset,"limit":limit,"total":total,
            "next_offset":(end < total).then_some(end),"scan_limit":SCAN_LIMIT,"truncated":truncated}),
        )
    }
}
