//! Reader for the documented unversioned atlas text grammar. Region names
//! are metadata, never output paths. Page names are restricted to siblings.
use super::{Conversion, import_image, import_skeleton_bytes, png, publish};
use image::RgbaImage;
use luma_core::{Asset, AssetId, Result};
use luma_runtime::{MAX_PIXELS, MAX_SIDE, read_limited};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

pub const MAX_ATLAS_TEXT: usize = 2 << 20;
pub struct AtlasEntry {
    pub page: String,
    pub name: String,
    pub index: i32,
    pub asset: Asset,
    pub bounds: [u32; 4],
    pub offsets: [u32; 4],
    pub degrees: u32,
}
pub struct UnpackedAtlas {
    pub regions: Vec<AtlasEntry>,
    pub warnings: Vec<String>,
}
impl UnpackedAtlas {
    pub fn report(&self) -> Value {
        let regions = self
            .regions
            .iter()
            .enumerate()
            .map(|(i, r)| {
                json!({"file":format!("region-{i:04}.png"),"name":r.name,"index":r.index,
            "page":r.page,"bounds":r.bounds,"offsets":r.offsets,"degrees":r.degrees})
            })
            .collect::<Vec<_>>();
        json!({"version":1,"format":"luma.unpacked","warnings":self.warnings,"regions":regions})
    }
    pub fn publish(&self, out: &Path) -> Result<()> {
        publish::directory(out, |stage| {
            for (i, r) in self.regions.iter().enumerate() {
                let image =
                    RgbaImage::from_raw(r.asset.width, r.asset.height, (*r.asset.pixels).clone())
                        .ok_or("Invalid extracted image")?;
                std::fs::write(stage.join(format!("region-{i:04}.png")), png(&image)?)
                    .map_err(|e| e.to_string())?;
            }
            let manifest = serde_json::to_vec_pretty(&self.report()).map_err(|e| e.to_string())?;
            std::fs::write(stage.join("regions.json"), manifest).map_err(|e| e.to_string())
        })
    }
    pub fn convert(self, json: &[u8], name: &str) -> Result<Conversion> {
        let mut art = BTreeMap::new();
        for r in self.regions {
            if r.index != -1 {
                return Err(
                    "Indexed sequence regions can be unpacked, not matched to a single image"
                        .into(),
                );
            }
            art.insert(r.name, r.asset);
        }
        let mut c = import_skeleton_bytes(json, name, |key| {
            art.remove(key)
                .ok_or_else(|| format!("Missing atlas region '{key}'"))
        })?;
        c.report.warnings.extend(self.warnings);
        if !art.is_empty() {
            c.report
                .warnings
                .push(format!("{} unreferenced atlas regions omitted", art.len()));
        }
        Ok(c)
    }
}

type Fields<'a> = BTreeMap<&'a str, &'a str>;
fn properties<'a>(lines: &mut &[&'a str], allowed: &[&str]) -> Result<Fields<'a>> {
    let mut fields = BTreeMap::new();
    while let Some((k, v)) = lines.first().and_then(|l| l.split_once(':')) {
        let key = k.trim();
        if !allowed.contains(&key) || fields.insert(key, v.trim()).is_some() {
            return Err(format!("Unknown or repeated atlas field '{key}'"));
        }
        *lines = &lines[1..];
    }
    Ok(fields)
}
fn nums<const N: usize>(s: &str) -> Result<[u32; N]> {
    let mut out = [0; N];
    let mut values = s.split(',');
    for n in &mut out {
        *n = values
            .next()
            .ok_or("Missing atlas coordinate")?
            .trim()
            .parse()
            .map_err(|_| "Invalid atlas coordinate")?;
    }
    if values.next().is_some() {
        return Err("Too many atlas coordinates".into());
    }
    Ok(out)
}
fn budget(w: u32, h: u32, left: &mut u64) -> Result<()> {
    if !(1..=MAX_SIDE).contains(&w) || !(1..=MAX_SIDE).contains(&h) {
        return Err("Atlas dimensions out of range".into());
    }
    *left = left
        .checked_sub(u64::from(w) * u64::from(h))
        .ok_or("Atlas image pixel budget exceeded")?;
    Ok(())
}

fn crop(
    page: &Asset,
    name: &str,
    fields: Fields<'_>,
    pma: bool,
    left: &mut u64,
) -> Result<AtlasEntry> {
    if name.len() > 512 || name.chars().any(char::is_control) {
        return Err("Invalid region name".into());
    }
    let index = fields
        .get("index")
        .unwrap_or(&"-1")
        .parse::<i32>()
        .map_err(|_| "Invalid region index")?;
    if index < -1 {
        return Err("Invalid region index".into());
    }
    let degrees = match fields.get("rotate").copied() {
        None | Some("false" | "0" | "360") => 0,
        Some("true" | "90") => 90,
        Some("180") => 180,
        Some("270") => 270,
        _ => return Err("Expected quarter-turn rotation".into()),
    };
    let bounds = match (fields.get("bounds"), fields.get("xy"), fields.get("size")) {
        (Some(b), None, None) => nums::<4>(b)?,
        (None, Some(xy), Some(size)) => {
            let [x, y] = nums(xy)?;
            let [w, h] = nums(size)?;
            [x, y, w, h]
        }
        _ => return Err("Expected bounds or a complete xy/size pair".into()),
    };
    let [x, y, w, h] = bounds;
    let offsets = match (
        fields.get("offsets"),
        fields.get("orig"),
        fields.get("offset"),
    ) {
        (Some(o), None, None) => nums::<4>(o)?,
        (None, Some(orig), Some(offset)) => {
            let [dx, dy] = nums(offset)?;
            let [a, b] = nums(orig)?;
            [dx, dy, a, b]
        }
        (None, None, None) => [0, 0, w, h],
        _ => return Err("Ambiguous or incomplete trim offsets".into()),
    };
    let [tx, bottom, width, height] = offsets;
    budget(width, height, left)?;
    let (tw, th) = if matches!(degrees, 90 | 270) {
        (h, w)
    } else {
        (w, h)
    };
    if w == 0
        || h == 0
        || x.saturating_add(tw) > page.width
        || y.saturating_add(th) > page.height
        || tx.saturating_add(w) > width
        || bottom.saturating_add(h) > height
    {
        return Err(format!(
            "Atlas bounds outside page or original canvas for '{name}'"
        ));
    }
    let mut pixels = vec![0; (width * height * 4) as usize];
    let ty = height - bottom - h;
    for j in 0..h {
        for i in 0..w {
            let (px, py) = match degrees {
                90 => (j, w - 1 - i),
                180 => (w - 1 - i, h - 1 - j),
                270 => (h - 1 - j, i),
                _ => (i, j),
            };
            let src = (((y + py) * page.width + x + px) * 4) as usize;
            let dest = (((ty + j) * width + tx + i) * 4) as usize;
            let rgba = &mut pixels[dest..dest + 4];
            rgba.copy_from_slice(&page.pixels[src..src + 4]);
            if pma {
                let a = rgba[3] as u32;
                for value in &mut rgba[..3] {
                    if u32::from(*value) > a {
                        return Err("PMA channel exceeds alpha".into());
                    }
                    *value = (u32::from(*value) * 255 + a / 2)
                        .checked_div(a)
                        .unwrap_or(0) as u8;
                }
            }
        }
    }
    let asset = Asset {
        id: AssetId::new(),
        name: name.into(),
        width,
        height,
        pixels: pixels.into(),
    };
    asset.validate()?;
    Ok(AtlasEntry {
        page: page.name.clone(),
        name: name.to_owned(),
        index,
        asset,
        bounds,
        offsets,
        degrees,
    })
}

pub fn unpack_atlas_bytes(
    bytes: &[u8],
    mut read: impl FnMut(&str) -> Result<Asset>,
) -> Result<UnpackedAtlas> {
    if bytes.len() > MAX_ATLAS_TEXT {
        return Err("Atlas exceeds 2 MiB".into());
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "Expected UTF-8 atlas text")?;
    let rows = text.lines().map(str::trim).collect::<Vec<_>>();
    let mut atlas = UnpackedAtlas {
        regions: vec![],
        warnings: vec![
            "Atlas page sampling and wrap settings are omitted from unpacked PNGs.".into(),
        ],
    };
    let mut pages = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let (mut remaining, mut page_budget) = (MAX_PIXELS, 2 * MAX_PIXELS);
    let mut pma_seen = false;
    for block in rows.split(|s| s.is_empty()).filter(|b| !b.is_empty()) {
        let name = block[0];
        if name.starts_with('.')
            || name.len() > 240
            || name.contains(['/', '\\', ':'])
            || name.chars().any(char::is_control)
            || !name.ends_with(".png")
            || !pages.insert(name.to_lowercase())
            || pages.len() > 1024
        {
            return Err("Expected unique sibling PNG pages, at most 1024".into());
        }
        let mut lines = &block[1..];
        let fields = properties(&mut lines, &["size", "format", "filter", "repeat", "pma"])?;
        let pma = match fields.get("pma").copied() {
            None | Some("false") => false,
            Some("true") => true,
            _ => return Err("Invalid pma flag".into()),
        };
        pma_seen |= pma;
        let page = read(name)?;
        page.validate()?;
        budget(page.width, page.height, &mut page_budget)?;
        if let Some(size) = fields.get("size")
            && nums::<2>(size)? != [page.width, page.height]
        {
            return Err(format!(
                "Atlas page '{name}' dimensions differ from declaration"
            ));
        }
        if lines.is_empty() {
            return Err("Empty atlas page".into());
        }
        while let Some((&key, rest)) = lines.split_first() {
            lines = rest;
            let fields = properties(
                &mut lines,
                &[
                    "bounds", "offsets", "rotate", "index", "xy", "size", "orig", "offset",
                ],
            )?;
            let region = crop(&page, key, fields, pma, &mut remaining)?;
            if !seen.insert((key.to_lowercase(), region.index)) || seen.len() > 4096 {
                return Err(
                    "Duplicate or case-colliding region/index, or over 4096 regions".into(),
                );
            }
            atlas.regions.push(region);
        }
    }
    if atlas.regions.is_empty() {
        return Err("Expected at least one region".into());
    }
    if pma_seen {
        atlas.warnings.push("Unpremultiplied RGB channels with integer rounding. Original hidden RGB cannot be recovered.".into());
    }
    Ok(atlas)
}
pub fn unpack_atlas(path: &Path) -> Result<UnpackedAtlas> {
    if path.extension().is_none_or(|ext| ext != "atlas") {
        return Err("Expected .atlas text".into());
    }
    let parent = publish::parent(path)?;
    unpack_atlas_bytes(&read_limited(path, MAX_ATLAS_TEXT)?, |name| {
        import_image(&parent.join(name))
    })
}
