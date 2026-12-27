//! Portable project, bounded import, software reference renderer and export.
mod psd;
pub use psd::{ArtLayer, LayeredArt, MAX_PSD_BYTES, import_psd, import_psd_bytes};
mod archive;
mod migration;
pub use migration::{Migration, PROJECT_SCHEMA, migrate};
pub mod audio;
mod unpack;
pub use unpack::{AtlasEntry, MAX_ATLAS_TEXT, UnpackedAtlas, unpack_atlas, unpack_atlas_bytes};
mod interchange;
pub use interchange::{
    Conversion, ConversionReport, MAX_SKELETON_JSON, import_skeleton, import_skeleton_bytes,
    supports_skeleton_version,
};
mod profile;
pub use profile::{
    ExportProfile, MAX_PROFILE_BYTES, export_batch, export_profile, export_profile_tracked,
    load_profile, save_profile,
};
mod bundle;
mod media;

/// External encoders are selected by the operator, never by imported data.
/// Do not search PATH or the working directory of the document or export.
fn ffmpeg() -> Result<std::process::Command> {
    #[cfg(windows)]
    let path = {
        let configured = std::env::var_os("LUMA_FFMPEG").map(std::path::PathBuf::from);
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let candidate = configured.unwrap_or_else(|| exe.with_file_name("ffmpeg.exe"));
        if !candidate.is_absolute() || !candidate.is_file() {
            return Err("Configure LUMA_FFMPEG with an absolute path to ffmpeg.exe, or place ffmpeg.exe beside Luma".into());
        }
        candidate
    };
    #[cfg(not(windows))]
    let path = "/usr/bin/ffmpeg";
    let mut command = std::process::Command::new(path);
    command.env_clear();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
        if let Some(windows) = std::env::var_os("SystemRoot") {
            command.env("SystemRoot", windows);
        }
    }
    Ok(command)
}
mod publish;
mod render;
pub use bundle::{export, export_with_page_size};
pub use media::{Media, export_images, export_images_with_cancel, sheet};
pub use render::{Camera, render, render_supersampled};

use image::{ImageEncoder, ImageFormat, RgbaImage, codecs::png::PngEncoder};
use luma_core::*;
use luma_runtime::{MAX_JSON, MAX_PAGE, MAX_PIXELS, decode, digest, read_limited};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

pub fn import_image(path: &Path) -> Result<Asset> {
    import_image_bytes(
        &read_limited(path, MAX_PAGE)?,
        path.file_name()
            .and_then(|x| x.to_str())
            .ok_or("Expected a UTF-8 file name")?,
    )
}

pub fn import_image_bytes(bytes: &[u8], name: &str) -> Result<Asset> {
    let format = image::guess_format(bytes).map_err(|e| e.to_string())?;
    if ImageFormat::from_path(name).ok() != Some(format) {
        return Err("Image extension and content differ".into());
    }
    let image = decode(bytes, format)?;
    let asset = Asset {
        id: AssetId::new(),
        name: name.to_owned(),
        width: image.width(),
        height: image.height(),
        pixels: image.into_raw().into(),
    };
    asset.validate()?;
    Ok(asset)
}

fn rgba_png(data: &[u8], w: u32, h: u32) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes)
        .write_image(data, w, h, image::ExtendedColorType::Rgba8)
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}

pub fn png(image: &RgbaImage) -> Result<Vec<u8>> {
    rgba_png(image.as_raw(), image.width(), image.height())
}
pub fn save_png(path: &Path, image: &RgbaImage) -> Result<()> {
    publish::bytes(path, &png(image)?, false)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: String,
    schema_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ticks_per_second: Option<i64>,
    minimum_reader_version: u32,
    creator: String,
    project_id: ProjectId,
    revision: u64,
    document_sha256: String,
    index_sha256: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    asset: AssetId,
    sha256: String,
}

fn blob(hash: &str) -> String {
    format!("assets/blobs/{hash}.png")
}
fn encode(project: &Project, revision: u64) -> Result<Vec<u8>> {
    project.validate()?;
    let mut files = BTreeMap::new();
    let mut entries = vec![];
    let mut count = 0u64;
    for a in &project.assets {
        count += u64::from(a.width) * u64::from(a.height);
        if a.width > luma_runtime::MAX_SIDE
            || a.height > luma_runtime::MAX_SIDE
            || count > MAX_PIXELS
        {
            return Err("Embedded image limit exceeded".into());
        }
        let bytes = rgba_png(&a.pixels, a.width, a.height)?;
        let hash = digest(&bytes);
        files.insert(blob(&hash), bytes);
        entries.push(Entry {
            asset: a.id,
            sha256: hash,
        });
    }
    audio::store(&mut files, project)?;
    let index = migration::index(project, entries)?;
    let document = serde_json::to_vec(project).map_err(|e| e.to_string())?;
    if document.len() > MAX_JSON {
        return Err("Document exceeds JSON size limit".into());
    }
    let manifest = Manifest {
        format: "luma.project".into(),
        schema_version: PROJECT_SCHEMA,
        minimum_reader_version: PROJECT_SCHEMA,
        ticks_per_second: Some(TICKS_PER_SECOND),
        creator: env!("CARGO_PKG_VERSION").into(),
        project_id: project.id,
        revision,
        document_sha256: digest(&document),
        index_sha256: digest(&index),
    };
    files.insert(
        "manifest.json".into(),
        serde_json::to_vec(&manifest).map_err(|e| e.to_string())?,
    );
    files.insert("document.json".into(), document);
    files.insert("assets/index.json".into(), index);
    archive::encode(files)
}

pub fn load(path: &Path) -> Result<(Project, u64)> {
    load_bytes(&read_limited(path, archive::MAX_BYTES)?)
}
pub fn load_bytes(bytes: &[u8]) -> Result<(Project, u64)> {
    read_project(bytes).map(|(project, revision, _)| (project, revision))
}
fn read_project(bytes: &[u8]) -> Result<(Project, u64, u32)> {
    let mut files = archive::decode(bytes)?;
    let m = files.remove("manifest.json").ok_or("Missing manifest")?;
    if m.len() > 4096 {
        return Err("Manifest too large".into());
    }
    let manifest: Manifest = serde_json::from_slice(m).map_err(|e| e.to_string())?;
    if manifest.format != "luma.project"
        || manifest.minimum_reader_version != manifest.schema_version
        || !matches!(
            (manifest.schema_version, manifest.ticks_per_second),
            (1, None) | (PROJECT_SCHEMA, Some(TICKS_PER_SECOND))
        )
    {
        return Err("Unsupported project format or schema version".into());
    }
    let d = files.remove("document.json").ok_or("Missing document")?;
    let i = files
        .remove("assets/index.json")
        .ok_or("Missing asset index")?;
    if d.len() > MAX_JSON
        || i.len() > 1 << 20
        || digest(d) != manifest.document_sha256
        || digest(i) != manifest.index_sha256
    {
        return Err("Project metadata checksum or size mismatch".into());
    }
    let mut project: Project = serde_json::from_slice(d).map_err(|e| e.to_string())?;
    let entries = migration::read_index(manifest.schema_version, &project, i)?;
    if project.id != manifest.project_id
        || entries.len() != project.assets.len()
        || entries.len() > 4096
    {
        return Err("Inconsistent project manifest".into());
    }
    let mut budget = MAX_PIXELS;
    let mut cache = BTreeMap::<String, (u32, u32, std::sync::Arc<Vec<u8>>)>::new();
    for (entry, a) in entries.into_iter().zip(&mut project.assets) {
        if a.id != entry.asset || entry.sha256.len() != 64 {
            return Err("Inconsistent asset index".into());
        }
        budget = budget
            .checked_sub(u64::from(a.width) * u64::from(a.height))
            .ok_or("Embedded asset pixel limit exceeded")?;
        if !cache.contains_key(&entry.sha256) {
            let data = files
                .remove(blob(&entry.sha256).as_str())
                .ok_or("Missing embedded asset")?;
            if digest(data) != entry.sha256 {
                return Err("Embedded image checksum mismatch".into());
            }
            let image = decode(data, ImageFormat::Png)?;
            cache.insert(
                entry.sha256.clone(),
                (image.width(), image.height(), image.into_raw().into()),
            );
        }
        let (w, h, pixels) = &cache[&entry.sha256];
        if (*w, *h) != (a.width, a.height) {
            return Err("Inconsistent embedded image dimensions".into());
        }
        a.pixels = pixels.clone();
    }
    audio::restore(&mut files, &mut project)?;
    if !files.is_empty() {
        return Err("Unexpected archive entries".into());
    }
    project.validate()?;
    Ok((project, manifest.revision, manifest.schema_version))
}

/// Save a frozen revision. Replacing data never bypasses model or archive checks.
pub fn save(path: &Path, project: &Project, revision: u64, overwrite: bool) -> Result<()> {
    save_impl(path, project, revision, overwrite, None, Baseline::Revision).map(|_| ())
}

/// Replace an existing project only if the expected revision still exists.
/// The comparison, backup and publication share one lock with cooperating writers.
pub fn save_checked(
    path: &Path,
    project: &Project,
    revision: u64,
    expected_disk_revision: u64,
) -> Result<()> {
    save_impl(
        path,
        project,
        revision,
        true,
        Some(expected_disk_revision),
        Baseline::Revision,
    )
    .map(|_| ())
}

/// Compare the original editable snapshot as well as its revision. Independent
/// copies of an archive can have the same UUID and revision but different data.
pub fn save_checked_snapshot(
    path: &Path,
    project: &Project,
    revision: u64,
    expected_disk_revision: u64,
    original: &Project,
) -> Result<()> {
    save_impl(
        path,
        project,
        revision,
        true,
        Some(expected_disk_revision),
        Baseline::Snapshot(original),
    )
    .map(|_| ())
}

/// Supply the exact digest of the original file for replacement or None to
/// create a new file. Returns the digest of the verified bytes written.
pub fn save_with_digest(
    path: &Path,
    project: &Project,
    revision: u64,
    expected: Option<(u64, &str)>,
) -> Result<String> {
    let baseline = expected.map_or(Baseline::Revision, |(_, hash)| Baseline::Digest(hash));
    save_impl(
        path,
        project,
        revision,
        expected.is_some(),
        expected.map(|(r, _)| r),
        baseline,
    )
}

enum Baseline<'a> {
    Revision,
    Snapshot(&'a Project),
    Digest(&'a str),
}

fn save_impl(
    path: &Path,
    project: &Project,
    revision: u64,
    overwrite: bool,
    expected: Option<u64>,
    baseline: Baseline<'_>,
) -> Result<String> {
    let data = encode(project, revision)?;
    let (decoded, rev) = load_bytes(&data)?;
    if &decoded != project || rev != revision {
        return Err("Project round-trip validation failed".into());
    }
    drop(decoded);
    let directory = publish::lock(path)?;
    let exists = publish::exists(path)?;
    if !exists && expected.is_some() {
        return Err("REVISION_CONFLICT: destination removed, save a copy".into());
    }
    let mut backup_data = None;
    if exists {
        if !overwrite {
            return Err("OUTPUT_EXISTS".into());
        }
        let previous = read_limited(path, archive::MAX_BYTES)?;
        if let Baseline::Digest(hash) = baseline
            && digest(&previous) != hash
        {
            return Err("REVISION_CONFLICT: file contents changed, save a copy".into());
        }
        let (old, old_revision) = load_bytes(&previous)?;
        if matches!(baseline,Baseline::Snapshot(original) if original != &old)
            || expected.is_some_and(|v| v != old_revision)
            || old.id != project.id
            || old_revision > revision
            || (old_revision == revision && &old != project)
        {
            return Err("REVISION_CONFLICT: destination changed, save a copy".into());
        }
        if previous == data {
            return Ok(digest(&data));
        }
        let mut backup = path.as_os_str().to_owned();
        backup.push(".bak");
        let backup = std::path::PathBuf::from(backup);
        let replace = publish::exists(&backup)?;
        if replace {
            let (older, rev) = load(&backup)?;
            if older.id != project.id || rev > old_revision || (rev == old_revision && older != old)
            {
                return Err("Backup destination belongs to a different or newer project".into());
            }
        }
        backup_data = Some((backup, previous, replace));
    }
    publish::staged_bytes(path, &data, exists, || {
        if let Some((backup, previous, replace)) = backup_data {
            publish::bytes(&backup, &previous, replace)?;
            let _ = directory.sync_all();
        }
        Ok(())
    })?;
    let _ = directory.sync_all();
    Ok(digest(&data))
}

pub const MAX_MOTION_BYTES: usize = 2 << 20;

fn motion_path(path: &Path) -> Result<()> {
    let file = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("Invalid motion name")?
        .to_ascii_lowercase();
    if !file.ends_with(".rigclip")
        && !file.ends_with(".rigpreset.json")
        && !file.ends_with(".rigpose")
    {
        return Err("Expected .rigclip, .rigpose or .rigpreset.json".into());
    }
    Ok(())
}

/// Read only a bounded native clip, pose or recipe. The document layer validates its schema.
pub fn read_motion(path: &Path) -> Result<Vec<u8>> {
    motion_path(path)?;
    read_limited(path, MAX_MOTION_BYTES)
}

/// Publish a clip, pose or recipe from the document library, never replacing existing files.
pub fn save_motion(path: &Path, data: &[u8]) -> Result<()> {
    motion_path(path)?;
    if data.is_empty() || data.len() > MAX_MOTION_BYTES {
        return Err("Expected a nonempty motion file of at most 2 MiB".into());
    }
    let directory = publish::lock(path)?;
    publish::bytes(path, data, false)?;
    let _ = directory.sync_all();
    Ok(())
}

#[cfg(test)]
mod regression;
