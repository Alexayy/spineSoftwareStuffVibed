use super::{Camera, ExportProfile, bundle, png, publish, render, render::Bounds};
use image::{
    Delay, Frame, RgbaImage,
    codecs::{
        gif::{GifEncoder, Repeat},
        jpeg::JpegEncoder,
    },
};
use luma_core::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    fs,
    io::{BufWriter, Write},
    path::Path,
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
};
mod layered;
mod video;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Media {
    Png,
    Jpeg,
    Gif,
    Sheet,
    Apng,
    Mov,
    Avi,
    Psd,
    Packed,
}

pub(crate) fn check(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        Err("JOB_CANCELLED".into())
    } else {
        Ok(())
    }
}
fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}

struct Sequence<'a> {
    project: &'a Project,
    rig: &'a Rig,
    clip: ClipId,
    profile: &'a ExportProfile,
    ticks: Vec<i64>,
    camera: Camera,
    cancel: &'a AtomicBool,
    rendered: &'a AtomicU32,
    // Reduced rational number of seconds per sample. The optional endpoint
    // receives one full frame of exposure, just like every other sample.
    period: (u64, u64),
}

fn fraction(mut n: u64, mut d: u64) -> (u64, u64) {
    let (a, b) = (n, d);
    while d != 0 {
        (n, d) = (d, n % d)
    }
    (a / n, b / n)
}
impl<'a> Sequence<'a> {
    fn new(
        project: &'a Project,
        rig: &'a Rig,
        clip: ClipId,
        profile: &'a ExportProfile,
        cancel: &'a AtomicBool,
        rendered: &'a AtomicU32,
    ) -> Result<Self> {
        profile.validate()?;
        let (start, frames, size) = (profile.start_tick, profile.frames, profile.size);
        let end = profile.end_tick.unwrap_or(rig.clip(clip)?.duration);
        if end > rig.clip(clip)?.duration || end < start {
            return Err("Invalid clip range".into());
        }
        if profile
            .skin
            .is_some_and(|id| !rig.skins.iter().any(|s| s.id == id))
        {
            return Err("Unknown skin".into());
        }
        let steps = frames - u32::from(profile.include_last);
        let mut ticks = Vec::new();
        let mut bounds = Bounds::default();
        for i in 0..frames {
            check(cancel)?;
            let tick = start + ((end - start) as i128 * i as i128 / steps as i128) as i64;
            bounds.include(&rig.sample_preroll(
                clip,
                tick,
                profile.skin,
                profile.preroll_cycles,
            )?);
            ticks.push(tick);
        }
        let period = if end == start {
            (1, 30)
        } else {
            fraction((end - start) as u64, steps as u64 * TICKS_PER_SECOND as u64)
        };
        Ok(Self {
            project,
            rig,
            clip,
            profile,
            ticks,
            camera: bounds.fit(size, size),
            cancel,
            rendered,
            period,
        })
    }
    fn frame(&self, i: usize) -> Result<RgbaImage> {
        check(self.cancel)?;
        let pose = self.rig.sample_preroll(
            self.clip,
            self.ticks[i],
            self.profile.skin,
            self.profile.preroll_cycles,
        )?;
        let factor = u32::from(self.profile.supersample);
        let mut camera = self.camera;
        camera.width *= factor;
        camera.height *= factor;
        camera.zoom *= f64::from(factor);
        let mut image = render(self.project, &pose, camera)?;
        // Average premultiplied channel values to avoid dark transparent edges.
        if factor > 1 {
            image = RgbaImage::from_fn(self.camera.width, self.camera.height, |x, y| {
                let mut c = [0u32; 4];
                for j in 0..factor {
                    for i in 0..factor {
                        let p = image.get_pixel(x * factor + i, y * factor + j);
                        let alpha = u32::from(p[3]);
                        for k in 0..3 {
                            c[k] += alpha * u32::from(p[k]);
                        }
                        c[3] += alpha;
                    }
                }
                let n = factor * factor;
                let a = (c[3] + n / 2) / n;
                image::Rgba(std::array::from_fn(|k| {
                    if k == 3 {
                        a as u8
                    } else if a == 0 {
                        0
                    } else {
                        ((c[k] + c[3] / 2) / c[3]) as u8
                    }
                }))
            });
        }
        if let Some(bg) = self.profile.background {
            let mut base = RgbaImage::from_pixel(image.width(), image.height(), image::Rgba(bg));
            image::imageops::overlay(&mut base, &image, 0, 0);
            image = base;
        }
        self.rendered.fetch_add(1, Ordering::Relaxed);
        Ok(image)
    }

    fn grid(&self) -> Result<(RgbaImage, u32)> {
        let size = self.camera.width;
        let n = self.ticks.len() as u32;
        let columns = (f64::from(n).sqrt().ceil() as u32).min(8);
        let (w, h) = (columns * size, n.div_ceil(columns) * size);
        if u64::from(w) * u64::from(h) > 64 * 1024 * 1024 || w > 16384 || h > 16384 {
            return Err("Sheet dimensions exceed limit".into());
        }
        let mut output = RgbaImage::new(w, h);
        for i in 0..n {
            image::imageops::replace(
                &mut output,
                &self.frame(i as usize)?,
                i64::from(i % columns * size),
                i64::from(i / columns * size),
            );
        }
        Ok((output, columns))
    }
    fn gif(&self, path: &Path) -> Result<()> {
        let mut out = BufWriter::new(fs::File::create_new(path).map_err(error)?);
        let mut encoder = GifEncoder::new_with_speed(&mut out, 10);
        match self.profile.loops {
            0 => encoder.set_repeat(Repeat::Infinite).map_err(error)?,
            1 => (),
            n => encoder.set_repeat(Repeat::Finite(n - 1)).map_err(error)?,
        }
        let (num, den) = self.period;
        let centiseconds = |i: u64| (i * num * 100 + den / 2) / den;
        for i in 0..self.ticks.len() {
            let cs = centiseconds(i as u64 + 1) - centiseconds(i as u64);
            if !(1..=65535).contains(&cs) {
                return Err("GIF frame delay must fit 1 to 65535 centiseconds".into());
            }
            let mut image = self.frame(i)?;
            for pixel in image.pixels_mut() {
                pixel[3] = if pixel[3] < 128 { 0 } else { 255 };
            }
            let frame =
                Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(cs as u32 * 10, 1));
            encoder.encode_frame(frame).map_err(error)?;
        }
        drop(encoder);
        out.flush().map_err(error)
    }
    fn apng(&self, path: &Path) -> Result<()> {
        let mut out = BufWriter::new(fs::File::create_new(path).map_err(error)?);
        let mut encoder = png::Encoder::new(&mut out, self.camera.width, self.camera.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .set_animated(self.profile.frames, u32::from(self.profile.loops))
            .map_err(error)?;
        let (num, den) = self.period;
        encoder
            .set_frame_delay(
                num.try_into()
                    .map_err(|_| "APNG frame duration numerator exceeds 65535")?,
                den.try_into()
                    .map_err(|_| "APNG frame duration denominator exceeds 65535")?,
            )
            .map_err(error)?;
        let mut writer = encoder.write_header().map_err(error)?;
        for i in 0..self.ticks.len() {
            writer.write_image_data(&self.frame(i)?).map_err(error)?;
        }
        writer.finish().map_err(error)?;
        out.flush().map_err(error)
    }
    fn packed(&self, path: &Path) -> Result<luma_runtime::Atlas> {
        let size = self.camera.width;
        if u64::from(size).pow(2) * self.ticks.len() as u64 > luma_runtime::MAX_PIXELS {
            return Err("Frame atlas exceeds 64 Mi pixels".into());
        }
        let mut assets = vec![];
        for i in 0..self.ticks.len() {
            let image = self.frame(i)?;
            // Frame IDs are namespaced to this clip and reproducible by index.
            let mut id = self.clip.0.as_u128();
            id ^= i as u128 + 1;
            assets.push(Asset {
                id: AssetId(format!("{id:032x}").parse().map_err(error)?),
                name: format!("frame-{i:04}"),
                width: size,
                height: size,
                pixels: image.into_raw().into(),
            });
        }
        let atlas = bundle::pack(path, &assets, self.profile, self.cancel)?;
        let bytes = serde_json::to_vec_pretty(&atlas).map_err(error)?;
        fs::write(path.join("textures.rigatlas.json"), bytes).map_err(error)?;
        if atlas.read(path)? != assets {
            return Err("Frame atlas verification failed".into());
        }
        Ok(atlas)
    }
}

pub fn sheet(
    project: &Project,
    rig: &Rig,
    clip: ClipId,
    skin: Option<SkinId>,
    frames: u32,
    size: u32,
) -> Result<RgbaImage> {
    let profile = ExportProfile {
        skin,
        ..ExportProfile::images(Media::Sheet, frames, size)
    };
    Sequence::new(
        project,
        rig,
        clip,
        &profile,
        &AtomicBool::new(false),
        &AtomicU32::new(0),
    )?
    .grid()
    .map(|(img, _)| img)
}

#[allow(clippy::too_many_arguments)]
pub fn export_images(
    path: &Path,
    project: &Project,
    rig: &Rig,
    clip: ClipId,
    skin: Option<SkinId>,
    frames: u32,
    size: u32,
    format: Media,
) -> Result<()> {
    export_images_with_cancel(
        path,
        project,
        rig,
        clip,
        skin,
        frames,
        size,
        format,
        &AtomicBool::new(false),
    )
}

#[allow(clippy::too_many_arguments)]
pub fn export_images_with_cancel(
    path: &Path,
    project: &Project,
    rig: &Rig,
    clip: ClipId,
    skin: Option<SkinId>,
    frames: u32,
    size: u32,
    format: Media,
    cancel: &AtomicBool,
) -> Result<()> {
    let profile = ExportProfile {
        rig: Some(rig.id),
        clip: Some(clip),
        skin,
        ..ExportProfile::images(format, frames, size)
    };
    super::export_profile(path, project, &profile, cancel)
}

pub(crate) fn write(
    path: &Path,
    project: &Project,
    rig: &Rig,
    clip: ClipId,
    profile: &ExportProfile,
    cancel: &AtomicBool,
    rendered: &AtomicU32,
) -> Result<()> {
    let format = profile.media.ok_or("Expected a media profile")?;
    publish::directory(path, |stage| {
        let seq = Sequence::new(project, rig, clip, profile, cancel, rendered)?;
        let (frames, size) = (profile.frames, profile.size);
        let mut columns = 1;
        let mut atlas = None;
        match format {
            Media::Sheet => {
                let (image, cols) = seq.grid()?;
                columns = cols;
                fs::write(stage.join("sheet.png"), png(&image)?).map_err(error)?;
            }
            Media::Gif => seq.gif(&stage.join("animation.gif"))?,
            Media::Apng => seq.apng(&stage.join("animation.png"))?,
            Media::Packed => atlas = Some(seq.packed(stage)?),
            Media::Psd => layered::encode(&seq, &stage.join("frames.psd"))?,
            Media::Mov | Media::Avi => video::encode(&seq, stage, format)?,
            Media::Jpeg | Media::Png => {
                for i in 0..frames {
                    let image = seq.frame(i as usize)?;
                    let (ext, data) = if format == Media::Png {
                        ("png", png(&image)?)
                    } else {
                        let rgb = image::RgbImage::from_fn(size, size, |x, y| {
                            let pixel = image.get_pixel(x, y);
                            image::Rgb(std::array::from_fn(|k| {
                                ((u16::from(pixel[k]) * u16::from(pixel[3]) + 127) / 255) as u8
                            }))
                        });
                        let mut bytes = Vec::new();
                        JpegEncoder::new_with_quality(&mut bytes, profile.jpeg_quality)
                            .encode_image(&rgb)
                            .map_err(error)?;
                        ("jpg", bytes)
                    };
                    fs::write(stage.join(format!("frame-{i:04}.{ext}")), data).map_err(error)?;
                }
            }
        }
        let samples=seq.ticks.iter().enumerate().map(|(i,t)|{
            if let Some(a)=&atlas {
                let region=&a.regions[i];
                return json!({"index":i,"tick":t,"rect":region.rect,"page":region.page,"trim":region.trim,"clockwise":region.clockwise,"asset":region.asset});
            }
            let cell=if format==Media::Sheet{i as u32}else{0};
            json!({"index":i,"tick":t,"rect":[(cell%columns)*size,(cell/columns)*size,size,size]})
        }).collect::<Vec<_>>();
        let manifest = json!({"version":1,"preroll_cycles":profile.preroll_cycles,"rig":rig.id,"clip":clip,"skin":profile.skin,"format":format,"camera":seq.camera,
            "ticks_per_second":TICKS_PER_SECOND,"duration":rig.clip(clip)?.duration,"seconds_per_frame":seq.period,"frames":samples});
        fs::write(stage.join("profile.rigexport.json"), profile.encode()?).map_err(error)?;
        fs::write(
            stage.join("frames.json"),
            serde_json::to_vec_pretty(&manifest).map_err(error)?,
        )
        .map_err(error)?;
        check(cancel)
    })
}
