//! Bounded read-only PSD layer importer. The merged composite is never substituted
//! for a missing layer. See docs/formats.md for supported Photoshop features.
use flate2::{Decompress, FlushDecompress, Status};
use luma_core::*;
use luma_runtime::{MAX_PIXELS, MAX_SIDE, read_limited};
use std::path::Path;

pub const MAX_PSD_BYTES: usize = 128 << 20;

#[derive(Debug)]
pub struct LayeredArt {
    pub layers: Vec<ArtLayer>,
    pub warnings: Vec<String>,
}
#[derive(Debug)]
pub struct ArtLayer {
    pub asset: Asset,
    pub center: Point,
    pub visible: bool,
    pub opacity: f64,
    pub blend: Blend,
}

struct Bytes<'a>(&'a [u8]);
impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (value, tail) = self.0.split_at_checked(n).ok_or("Truncated PSD section")?;
        self.0 = tail;
        Ok(value)
    }
    fn tag(&mut self) -> Result<[u8; 4]> {
        Ok(self.take(4)?.try_into().unwrap())
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_be_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_be_bytes(self.tag()?))
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_be_bytes(self.tag()?))
    }
    fn block(&mut self) -> Result<Self> {
        let len = self.u32()?;
        Ok(Self(self.take(len as usize)?))
    }
}

struct Record {
    top: i32,
    left: i32,
    width: u32,
    height: u32,
    channels: Vec<(i16, usize)>,
    name: String,
    opacity: f64,
    visible: bool,
    blend: Blend,
    divider: u32,
}

fn record(input: &mut Bytes<'_>, id: usize, warnings: &mut Vec<String>) -> Result<Record> {
    let top = input.i32()?;
    let left = input.i32()?;
    let bottom = input.i32()?;
    let right = input.i32()?;
    let width = right.checked_sub(left).ok_or("PSD layer width overflow")? as u32;
    let height = bottom.checked_sub(top).ok_or("PSD layer height overflow")? as u32;
    if width > MAX_SIDE
        || height > MAX_SIDE
        || left.unsigned_abs() > 1_000_000
        || top.unsigned_abs() > 1_000_000
    {
        return Err(format!("Layer {id} dimensions out of bounds"));
    }
    let channels_len = input.u16()?;
    if channels_len > 56 {
        return Err("Too many PSD channels".into());
    }
    let mut channels = Vec::new();
    for _ in 0..channels_len {
        let channel = input.u16()? as i16;
        if channels.iter().any(|&(c, _)| c == channel) {
            return Err("Duplicate PSD layer channel".into());
        }
        channels.push((channel, input.u32()? as usize));
    }
    if input.tag()? != *b"8BIM" {
        return Err("Missing PSD layer blend signature".into());
    }
    let key = input.tag()?;
    let blend = match &key {
        b"norm" | b"pass" => Blend::Normal,
        b"mul " => Blend::Multiply,
        b"scrn" => Blend::Screen,
        _ => {
            warnings.push(format!(
                "Layer {id} uses unsupported blend {}, using normal",
                String::from_utf8_lossy(&key)
            ));
            Blend::Normal
        }
    };
    let opacity = f64::from(input.u8()?) / 255.;
    if input.u8()? != 0 {
        warnings.push(format!("Layer {id} clipping mask ignored"))
    }
    let flags = input.u8()?;
    let visible = flags & 2 == 0;
    input.u8()?;
    let mut extra = input.block()?;
    if !extra.block()?.0.is_empty() {
        warnings.push(format!("Layer {id} mask ignored"))
    }
    extra.block()?; // Blend ranges.
    let n = extra.u8()? as usize;
    let mut name = String::from_utf8_lossy(extra.take(n)?).into_owned();
    extra.take((n + 1).next_multiple_of(4) - n - 1)?;
    let mut divider = 0;
    let mut ignored = false;
    let mut tags = 0;
    while extra.0.len() >= 12 {
        tags += 1;
        if tags > 1024 {
            return Err("Too many layer metadata tags".into());
        }
        if !matches!(&extra.tag()?, b"8BIM" | b"8B64") {
            return Err("Invalid PSD layer metadata signature".into());
        }
        let key = extra.tag()?;
        let mut value = extra.block()?;
        if value.0.len() % 2 != 0 && extra.0.first() == Some(&0) {
            extra.take(1)?;
        }
        match &key {
            b"luni" => {
                let count = value.u32()?;
                if count > 1024 {
                    return Err("PSD layer name too long".into());
                }
                let text = (0..count)
                    .map(|_| value.u16())
                    .collect::<Result<Vec<_>>>()?;
                name = String::from_utf16_lossy(&text);
            }
            b"lsct" | b"lsdk" => divider = value.u32()?,
            b"lyid" | b"lclr" | b"lyvr" | b"lspf" | b"clbl" | b"infx" | b"knko" => (),
            _ => ignored = true,
        }
    }
    if extra.0.iter().any(|&b| b != 0) {
        return Err("Truncated PSD layer metadata".into());
    }
    if ignored {
        warnings.push(format!(
            "Layer {id} contains extra tags or effects. Only raster pixels were imported"
        ))
    }
    name = name.trim_matches(['\0', ' ']).to_owned();
    if name.is_empty() {
        name = format!("Layer {id}")
    }
    Ok(Record {
        top,
        left,
        width,
        height,
        channels,
        name,
        opacity,
        visible,
        blend,
        divider,
    })
}

fn packbits(bytes: &[u8], width: usize, out: &mut Vec<u8>) -> Result<()> {
    let mut row = Bytes(bytes);
    let end = out.len() + width;
    while !row.0.is_empty() {
        let op = row.u8()?;
        match op {
            0..=127 => out.extend_from_slice(row.take(usize::from(op) + 1)?),
            128 => (),
            n => out.resize(out.len() + 257 - usize::from(n), row.u8()?),
        }
        if out.len() > end {
            return Err("PSD RLE scanline overrun".into());
        }
    }
    if out.len() != end {
        return Err("Short PSD RLE scanline".into());
    }
    Ok(())
}

fn decode(bytes: &[u8], width: u32, height: u32) -> Result<Vec<u8>> {
    let mut input = Bytes(bytes);
    let encoding = input.u16()?;
    let size = width as usize * height as usize;
    let mut out = Vec::with_capacity(size + 1);
    match encoding {
        0 => out.extend_from_slice(input.take(size)?),
        1 => {
            let rows = (0..height)
                .map(|_| input.u16())
                .collect::<Result<Vec<_>>>()?;
            for len in rows {
                packbits(input.take(usize::from(len))?, width as usize, &mut out)?
            }
        }
        2 | 3 => {
            let mut decoder = Decompress::new(true);
            let status = decoder
                .decompress_vec(input.0, &mut out, FlushDecompress::Finish)
                .map_err(|e| e.to_string())?;
            input.take(decoder.total_in() as usize)?;
            if status != Status::StreamEnd || out.len() != size {
                return Err("PSD ZIP channel length mismatch".into());
            }
            if encoding == 3 {
                for row in out.chunks_mut(width as usize) {
                    for i in 1..row.len() {
                        row[i] = row[i].wrapping_add(row[i - 1]);
                    }
                }
            }
        }
        _ => return Err("Unsupported PSD channel compression".into()),
    }
    if !matches!(input.0, [] | [0]) {
        return Err("Unexpected PSD channel data".into());
    }
    Ok(out)
}

pub fn import_psd(path: &Path) -> Result<LayeredArt> {
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("psd"))
    {
        return Err("Expected .psd extension".into());
    }
    import_psd_bytes(&read_limited(path, MAX_PSD_BYTES)?)
}

pub fn import_psd_bytes(bytes: &[u8]) -> Result<LayeredArt> {
    if bytes.len() > MAX_PSD_BYTES {
        return Err("PSD exceeds input limit".into());
    }
    let mut input = Bytes(bytes);
    if input.tag()? != *b"8BPS" || input.u16()? != 1 || input.take(6)? != [0; 6] {
        return Err("Expected PSD version 1".into());
    }
    let channels = input.u16()?;
    let height = input.u32()?;
    let width = input.u32()?;
    if !(3..=56).contains(&channels)
        || !(1..=30_000).contains(&width)
        || !(1..=30_000).contains(&height)
        || input.u16()? != 8
        || input.u16()? != 3
    {
        return Err("Expected 8-bit RGB PSD with a supported canvas".into());
    }
    input.block()?; // Color mode data.
    input.block()?; // Image resources.
    let mut layer_mask = input.block()?;
    let mut info = layer_mask.block()?;
    let count = (info.u16()? as i16).unsigned_abs() as usize;
    if !(1..=1024).contains(&count) {
        return Err("Expected 1 to 1024 PSD layers".into());
    }
    let mut warnings = Vec::new();
    let mut records = (1..=count)
        .map(|id| record(&mut info, id, &mut warnings))
        .collect::<Result<Vec<_>>>()?;
    // Records are in painter order. Group headers follow their children.
    let mut visibility = vec![true];
    for r in records.iter_mut().rev() {
        r.visible &= visibility.last().copied().unwrap_or(true);
        match r.divider {
            1 | 2 => {
                warnings.push(format!(
                    "Flattening group '{}' without its effects or opacity",
                    r.name
                ));
                visibility.push(r.visible);
            }
            3 if visibility.len() > 1 => {
                visibility.pop();
            }
            _ => (),
        }
    }
    let mut layers = Vec::new();
    let mut remaining = MAX_PIXELS;
    for r in records {
        if r.divider != 0
            || r.width == 0
            || r.height == 0
            || !(0..3).all(|id| r.channels.iter().any(|&(c, _)| c == id))
        {
            for (_, len) in r.channels {
                info.take(len)?;
            }
            if r.divider == 0 {
                warnings.push(format!("Skipped '{}' without an RGB raster", r.name));
            }
            continue;
        }
        let size = u64::from(r.width) * u64::from(r.height);
        remaining = remaining
            .checked_sub(size)
            .ok_or("PSD decoded pixel limit exceeded")?;
        let mut pixels = vec![255; size as usize * 4];
        for (channel, len) in r.channels {
            let source = info.take(len)?;
            let offset = match channel {
                -1 => 3,
                0..=2 => channel as usize,
                _ => continue,
            };
            let plane = decode(source, r.width, r.height)?;
            for (dest, p) in pixels[offset..].iter_mut().step_by(4).zip(plane) {
                *dest = p;
            }
        }
        let asset = Asset {
            id: AssetId::new(),
            name: r.name,
            width: r.width,
            height: r.height,
            pixels: pixels.into(),
        };
        asset.validate()?;
        let center = [
            f64::from(r.left) + (f64::from(r.width) - f64::from(width)) * 0.5,
            (f64::from(height) - f64::from(r.height)) * 0.5 - f64::from(r.top),
        ];
        layers.push(ArtLayer {
            asset,
            center,
            visible: r.visible,
            opacity: r.opacity,
            blend: r.blend,
        });
    }
    if layers.is_empty() {
        return Err("PSD contains no supported raster layers".into());
    }
    if info.0.len() > 3 || info.0.iter().any(|b| *b != 0) {
        return Err("Trailing layer information".into());
    }
    Ok(LayeredArt { layers, warnings })
}
