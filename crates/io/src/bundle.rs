use std::{collections::BTreeMap, fs, io::Write, path::Path};

use super::{ExportProfile, media::check, png, publish};
use flate2::{Compression, write::ZlibEncoder};
use image::{Rgba, RgbaImage};
use luma_core::*;
use luma_runtime::{
    Atlas, MAGIC, MAX_JSON, MAX_PIXELS, MAX_SIDE, Manifest, Page, Region, Skeletons, VERSION,
    digest,
};
use sha2::{Digest, Sha256};
use std::sync::atomic::AtomicBool;

fn binary(data: &Skeletons) -> Result<Vec<u8>> {
    let raw = serde_json::to_vec(data).map_err(|e| e.to_string())?;
    if raw.len() > MAX_JSON {
        return Err("Runtime data too large".into());
    }
    let mut bytes = MAGIC.to_vec();
    bytes.extend((raw.len() as u32).to_le_bytes());
    bytes.extend(Sha256::digest(&raw));
    let mut compressor = ZlibEncoder::new(bytes, Compression::default());
    compressor.write_all(&raw).map_err(|e| e.to_string())?;
    compressor.finish().map_err(|e| e.to_string())
}

/// Only trim completely clear black pixels, preserving hidden RGB on reassembly.
fn crop(a: &Asset) -> [u32; 4] {
    let (mut x, mut y, mut max_x, mut max_y) = (a.width, a.height, 0, 0);
    for (i, rgba) in a.pixels.as_chunks::<4>().0.iter().enumerate() {
        if *rgba == [0, 0, 0, 0] {
            continue;
        }
        let col = i as u32 % a.width;
        let row = i as u32 / a.width;
        x = x.min(col);
        y = y.min(row);
        max_x = max_x.max(col + 1);
        max_y = max_y.max(row + 1);
    }
    if max_x == 0 {
        [0, 0, 1, 1]
    } else {
        [x, y, max_x - x, max_y - y]
    }
}

#[derive(Default)]
struct Shelf {
    width: u32,
    height: u32,
    x: u32,
    y: u32,
    items: Vec<(usize, Region)>,
}
impl Shelf {
    fn place(&mut self, w: u32, h: u32, side: u32) -> Option<[u32; 2]> {
        if self.x + w > side {
            self.x = 0;
            self.y = self.height;
        }
        if self.y + h > side {
            return None;
        }
        let pos = [self.x, self.y];
        self.x += w;
        self.width = self.width.max(self.x);
        self.height = self.height.max(self.y + h);
        Some(pos)
    }
    fn image(&self, assets: &[Asset], border: u32) -> RgbaImage {
        let mut out = RgbaImage::new(self.width, self.height);
        for (id, region) in &self.items {
            let a = &assets[*id];
            let [x, y, w, h] = region.rect;
            let [tx, ty] = region.trim;
            // Replicate edge texels, including corners.
            for row in 0..h + 2 * border {
                for col in 0..w + 2 * border {
                    let u = col.saturating_sub(border).min(w - 1);
                    let v = row.saturating_sub(border).min(h - 1);
                    let (i, j) = if region.clockwise {
                        (v, w - 1 - u)
                    } else {
                        (u, v)
                    };
                    let off = (((ty + j) * a.width + tx + i) * 4) as usize;
                    let rgba = std::array::from_fn(|k| a.pixels[off + k]);
                    out.put_pixel(x + col - border, y + row - border, Rgba(rgba));
                }
            }
        }
        out
    }
}
pub(crate) fn pack(
    path: &Path,
    assets: &[Asset],
    profile: &ExportProfile,
    cancel: &AtomicBool,
) -> Result<Atlas> {
    let pad = profile.padding;
    let side = profile.page_size.unwrap_or_else(|| {
        let largest = assets
            .iter()
            .map(|a| a.width.max(a.height))
            .max()
            .unwrap_or(0);
        (largest + 2 * pad).clamp(1024, MAX_SIDE)
    });
    if !(3..=MAX_SIDE).contains(&side) {
        return Err("Atlas side is out of range".into());
    }
    let mut shelves = Vec::<Shelf>::new();
    let mut placed = BTreeMap::<(u32, u32, String), Region>::new();
    let mut entries = Vec::new();
    let mut ordered = assets
        .iter()
        .enumerate()
        .map(|(id, a)| {
            (
                id,
                if profile.trim {
                    crop(a)
                } else {
                    [0, 0, a.width, a.height]
                },
            )
        })
        .collect::<Vec<_>>();
    ordered.sort_by_key(|(_, [_, _, w, h])| std::cmp::Reverse(((*w).min(*h), (*w).max(*h))));
    for (id, [tx, ty, w, h]) in ordered {
        check(cancel)?;
        let a = &assets[id];
        let key = (a.width, a.height, digest(&a.pixels));
        if profile.aliases
            && let Some(source) = placed.get(&key)
        {
            entries.push((
                id,
                Region {
                    asset: a.id,
                    name: a.name.clone(),
                    ..source.clone()
                },
            ));
            continue;
        }
        let clockwise = profile.rotate && h > w;
        let (pw, ph) = if clockwise { (h, w) } else { (w, h) };
        if pw + 2 * pad > side || ph + 2 * pad > side {
            return Err(format!(
                "Asset '{}' exceeds atlas side {side} including a {pad}px border",
                a.name
            ));
        }
        let pos = shelves
            .last_mut()
            .and_then(|s| s.place(pw + 2 * pad, ph + 2 * pad, side));
        let [x, y] = match pos {
            Some(pos) => pos,
            None => {
                let mut s = Shelf::default();
                let pos = s
                    .place(pw + 2 * pad, ph + 2 * pad, side)
                    .ok_or("Atlas placement failed")?;
                shelves.push(s);
                pos
            }
        };
        let page = shelves.len() - 1;
        let r = Region {
            asset: a.id,
            name: a.name.clone(),
            page,
            rect: [x + pad, y + pad, pw, ph],
            original: [a.width, a.height],
            trim: [tx, ty],
            clockwise,
        };
        shelves[page].items.push((id, r.clone()));
        entries.push((id, r.clone()));
        placed.insert(key, r);
    }
    entries.sort_by_key(|(id, _)| *id);
    let regions = entries.into_iter().map(|(_, r)| r).collect();
    let mut pages = Vec::new();
    let mut budget = MAX_PIXELS * 2;
    for (i, s) in shelves.into_iter().enumerate() {
        if i >= 1024 {
            return Err("Atlas page count limit exceeded".into());
        }
        budget = budget
            .checked_sub(u64::from(s.width) * u64::from(s.height))
            .ok_or("Atlas pixel limit exceeded")?;
        check(cancel)?;
        let bytes = png(&s.image(assets, profile.extrusion))?;
        let file = format!("page-{i:04}.png");
        fs::write(path.join(&file), &bytes).map_err(|e| e.to_string())?;
        pages.push(Page {
            file,
            width: s.width,
            height: s.height,
            sha256: digest(&bytes),
        });
    }
    Ok(Atlas {
        version: VERSION,
        alpha: "straight".into(),
        sampling: "nearest".into(),
        color_space: "sRGB".into(),
        pages,
        regions,
    })
}

pub fn export(path: &Path, project: &Project) -> Result<()> {
    write(
        path,
        project,
        &ExportProfile::runtime(None),
        &AtomicBool::new(false),
    )
}
pub fn export_with_page_size(path: &Path, project: &Project, side: u32) -> Result<()> {
    write(
        path,
        project,
        &ExportProfile::runtime(Some(side)),
        &AtomicBool::new(false),
    )
}
pub(crate) fn write(
    path: &Path,
    project: &Project,
    profile: &ExportProfile,
    cancel: &AtomicBool,
) -> Result<()> {
    project.validate()?;
    profile.validate()?;
    publish::directory(path, |stage| {
        let atlas = pack(stage, &project.assets, profile, cancel)?;
        fs::write(stage.join("profile.rigexport.json"), profile.encode()?)
            .map_err(|e| e.to_string())?;
        let atlas = serde_json::to_vec_pretty(&atlas).map_err(|e| e.to_string())?;
        let mut expected = project.clone();
        if profile.audio {
            let mut pcm = BTreeMap::new();
            crate::audio::store(&mut pcm, project)?;
            for (name, bytes) in pcm {
                check(cancel)?;
                let filename = Path::new(&name)
                    .file_name()
                    .ok_or("Missing audio filename")?;
                fs::write(stage.join(filename), bytes).map_err(|e| e.to_string())?;
            }
        } else {
            for cue in expected
                .rigs
                .iter_mut()
                .flat_map(|r| &mut r.clips)
                .flat_map(|c| &mut c.events)
                .filter_map(|e| e.audio.as_mut())
            {
                cue.pcm = Default::default();
                cue.peaks = Default::default();
            }
        }
        let data = Skeletons {
            embedded_audio: profile.audio,
            version: VERSION,
            ticks_per_second: TICKS_PER_SECOND,
            source: project.id,
            name: project.name.clone(),
            rigs: project.rigs.clone(),
        };
        let readable = serde_json::to_vec_pretty(&data).map_err(|e| e.to_string())?;
        let compact = binary(&data)?;
        let manifest = Manifest {
            format: "luma.bundle".into(),
            version: VERSION,
            json_sha256: digest(&readable),
            binary_sha256: digest(&compact),
            atlas_sha256: digest(&atlas),
        };
        let manifest = serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?;
        for (name, bytes) in [
            ("manifest.json", manifest),
            ("skeleton.rig.json", readable),
            ("skeleton.rigbin", compact),
            ("textures.rigatlas.json", atlas),
        ] {
            fs::write(stage.join(name), bytes).map_err(|e| e.to_string())?;
        }
        if luma_runtime::load(stage)? != expected || luma_runtime::load_binary(stage)? != expected {
            return Err("Runtime verification mismatch".into());
        }
        check(cancel)
    })
}
