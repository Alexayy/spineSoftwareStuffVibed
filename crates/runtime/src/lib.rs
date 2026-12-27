//! Independent bundle consumer. No authoring, document history, or window dependencies.
use flate2::{Decompress, FlushDecompress, Status};
use image::{ImageFormat, ImageReader, RgbaImage};
use luma_core::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Cursor, Read},
    path::Path,
};

mod atlas;
pub mod clipping;
pub use atlas::{Atlas, Page, Region};
pub use luma_core as core;

pub const VERSION: u32 = 1;
pub const MAGIC: &[u8; 8] = b"LUMARIG\x01";
pub const MAX_JSON: usize = 32 << 20;
pub const MAX_PAGE: usize = 80 << 20;
pub const MAX_PIXELS: u64 = 64 * 1024 * 1024;
pub const MAX_SIDE: u32 = 4096;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub format: String,
    pub version: u32,
    pub json_sha256: String,
    pub binary_sha256: String,
    pub atlas_sha256: String,
}

/// Deliberately separate from a saved document. Asset dimensions live in the atlas.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Skeletons {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub embedded_audio: bool,
    pub version: u32,
    pub ticks_per_second: i64,
    pub source: ProjectId,
    pub name: String,
    pub rigs: Vec<Rig>,
}

pub fn from_pcm(data: Vec<u8>) -> Result<AudioCue> {
    if data.is_empty() || data.len() > 60 * 48_000 * 4 || !data.len().is_multiple_of(4) {
        return Err("Audio requires up to 60 seconds of stereo PCM at 48 kHz".into());
    }
    let peaks = data
        .chunks(480 * 4)
        .map(|b| {
            b.as_chunks::<2>()
                .0
                .iter()
                .map(|n| i16::from_le_bytes(*n).unsigned_abs())
                .max()
                .unwrap_or(0)
        })
        .collect();
    Ok(AudioCue {
        sha256: digest(&data),
        frames: (data.len() / 4) as u32,
        pcm: std::sync::Arc::new(data),
        peaks: std::sync::Arc::new(peaks),
        gain: 1.,
        balance: 0.,
    })
}

pub fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut hash = String::with_capacity(64);
    for b in Sha256::digest(bytes) {
        write!(&mut hash, "{b:02x}").expect("formatting hex to string");
    }
    hash
}
pub fn read_limited(path: &Path, max: usize) -> Result<Vec<u8>> {
    let meta = path.symlink_metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > max as u64 {
        return Err("Expected a regular file within size limits".into());
    }
    let mut data = Vec::new();
    #[cfg(target_os = "linux")]
    let file = {
        use rustix::fs::{Mode, OFlags, open};
        File::from(
            open(
                path,
                OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK,
                Mode::empty(),
            )
            .map_err(|e| e.to_string())?,
        )
    };
    #[cfg(not(target_os = "linux"))]
    let file = File::open(path).map_err(|e| e.to_string())?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("Expected a regular file".into());
    }
    file.take((max as u64).saturating_add(1))
        .read_to_end(&mut data)
        .map_err(|e| e.to_string())?;
    if data.len() > max {
        return Err("File exceeds limit".into());
    }
    Ok(data)
}
fn checked(path: &Path, max: usize, hash: &str) -> Result<Vec<u8>> {
    let data = read_limited(path, max)?;
    if digest(&data) != hash {
        return Err("Bundle checksum mismatch".into());
    }
    Ok(data)
}

/// Decode trusted formats only. Limit dimensions before allocating the output.
pub fn decode(bytes: &[u8], format: ImageFormat) -> Result<RgbaImage> {
    if bytes.len() > MAX_PAGE || !matches!(format, ImageFormat::Png | ImageFormat::Jpeg) {
        return Err("Unsupported or oversized image".into());
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(192 << 20);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    reader
        .decode()
        .map(|img| img.into_rgba8())
        .map_err(|e| e.to_string())
}

fn unpack(bytes: &[u8]) -> Result<Vec<u8>> {
    if bytes.len() < 44 || &bytes[..8] != MAGIC {
        return Err("Unsupported runtime binary magic/version".into());
    }
    let size = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
    if size > MAX_JSON {
        return Err("Runtime binary expands beyond limit".into());
    }
    let mut raw = Vec::with_capacity(size + 1);
    let mut decoder = Decompress::new(true);
    let status = decoder
        .decompress_vec(&bytes[44..], &mut raw, FlushDecompress::Finish)
        .map_err(|e| e.to_string())?;
    if status != Status::StreamEnd
        || decoder.total_in() as usize != bytes.len() - 44
        || raw.len() != size
        || Sha256::digest(&raw)[..] != bytes[12..44]
    {
        return Err("Invalid runtime binary length or digest".into());
    }
    Ok(raw)
}

pub fn load(path: &Path) -> Result<Project> {
    load_variant(path, false)
}
pub fn load_binary(path: &Path) -> Result<Project> {
    load_variant(path, true)
}
fn load_variant(path: &Path, binary: bool) -> Result<Project> {
    let m: Manifest = serde_json::from_slice(&read_limited(&path.join("manifest.json"), 4096)?)
        .map_err(|e| e.to_string())?;
    if m.format != "luma.bundle" || m.version != VERSION {
        return Err("Unsupported runtime bundle version".into());
    }
    let raw = if binary {
        unpack(&checked(
            &path.join("skeleton.rigbin"),
            MAX_JSON + 65536,
            &m.binary_sha256,
        )?)?
    } else {
        checked(&path.join("skeleton.rig.json"), MAX_JSON, &m.json_sha256)?
    };
    let data: Skeletons = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    if data.version != VERSION || data.ticks_per_second != TICKS_PER_SECOND {
        return Err("Unsupported skeleton version or timebase".into());
    }
    let atlas: Atlas = serde_json::from_slice(&checked(
        &path.join("textures.rigatlas.json"),
        MAX_JSON,
        &m.atlas_sha256,
    )?)
    .map_err(|e| e.to_string())?;
    let mut project = Project {
        id: data.source,
        name: data.name,
        rigs: data.rigs,
        assets: atlas.read(path)?,
    };
    project.validate()?;
    if data.embedded_audio {
        let mut cache = std::collections::BTreeMap::<String, AudioCue>::new();
        let mut budget = 96usize << 20;
        for a in project
            .rigs
            .iter_mut()
            .flat_map(|r| &mut r.clips)
            .flat_map(|c| &mut c.events)
            .filter_map(|e| e.audio.as_mut())
        {
            if !cache.contains_key(&a.sha256) {
                let n = a.frames as usize * 4;
                budget = budget
                    .checked_sub(n)
                    .ok_or("Bundle audio budget exceeded")?;
                let bytes = read_limited(&path.join(format!("{}.pcm", a.sha256)), n)?;
                let resolved = from_pcm(bytes)?;
                if resolved.sha256 != a.sha256 {
                    return Err("Audio checksum mismatch".into());
                }
                cache.insert(a.sha256.clone(), resolved);
            }
            let cue = &cache[&a.sha256];
            if cue.frames != a.frames {
                return Err("Audio frame count mismatch".into());
            }
            a.pcm = cue.pcm.clone();
            a.peaks = cue.peaks.clone();
        }
    }
    Ok(project)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::ZlibEncoder};
    use std::io::Write;

    #[test]
    fn rejects_corrupt_binary_even_without_outer_manifest() {
        let payload = b"runtime test";
        let mut bytes = MAGIC.to_vec();
        bytes.extend((payload.len() as u32).to_le_bytes());
        bytes.extend(Sha256::digest(payload));
        let mut z = ZlibEncoder::new(bytes, Compression::default());
        z.write_all(payload).unwrap();
        let bytes = z.finish().unwrap();
        assert_eq!(unpack(&bytes).unwrap(), payload);
        for i in 0..bytes.len() {
            assert!(unpack(&bytes[..i]).is_err());
        }
        for i in [0, 7, 8, 13, 44, bytes.len() - 1] {
            let mut bad = bytes.clone();
            bad[i] ^= 1;
            assert!(unpack(&bad).is_err());
        }
        let mut bad = bytes.clone();
        bad[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(unpack(&bad).is_err());
        let mut tail = bytes;
        tail.push(0);
        assert!(unpack(&tail).is_err());
    }
}
