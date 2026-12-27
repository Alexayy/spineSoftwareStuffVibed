use image::{AnimationDecoder, Rgba, RgbaImage, codecs::gif::GifDecoder};
use luma_core::*;
use luma_io::*;
use std::{fs, path::PathBuf, sync::atomic::AtomicBool};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("luma-{}", ProjectId::new()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn path(&self, file: &str) -> PathBuf {
        self.0.join(file)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fixture() -> Project {
    let mut image = RgbaImage::new(4, 6);
    for row in 1..5 {
        image.put_pixel(1, row, Rgba([32 * row as u8, 0, 255, 255]));
        image.put_pixel(2, row, Rgba([0, 128, 255, 128]));
    }
    let textured = import_image_bytes(&png(&image).unwrap(), "Ruka žuta.png").unwrap();
    let duplicate = Asset {
        id: AssetId::new(),
        ..textured.clone()
    };
    let square = Asset {
        id: AssetId::new(),
        name: "Back".into(),
        width: 4,
        height: 4,
        pixels: [200, 50, 5, 255].repeat(16).into(),
    };
    let empty = Asset {
        id: AssetId::new(),
        name: "Blank".into(),
        width: 2,
        height: 2,
        pixels: vec![0; 16].into(),
    };
    let bone = BoneId::new();
    let mut clip = Clip::new("Translate", TICKS_PER_SECOND);
    let keys = [(0, 0.), (TICKS_PER_SECOND, 12.)]
        .into_iter()
        .map(|(tick, value)| Key {
            id: KeyId::new(),
            components: Default::default(),
            automatic: Default::default(),
            tick,
            value: Value::Scalar(value),
            curve: Curve::Linear,
        })
        .collect();
    clip.tracks.push(Track {
        id: TrackId::new(),
        target: Target::Bone {
            bone,
            channel: Channel::X,
        },
        keys,
    });
    let mut rig = Rig {
        name: "One".into(),
        bones: vec![Bone {
            id: bone,
            name: "Root".into(),
            rest: Transform::default(),
            parent: None,
            length: 5.,
            role: None,
            inherit: Inherit::Full,
        }],
        clips: vec![clip],
        ..Rig::default()
    };
    for (i, a) in [&textured, &square, &duplicate].iter().enumerate() {
        let slot = SlotId::new();
        let id = AttachmentId::new();
        rig.slots.push(Slot {
            dark: [0.; 4],
            id: slot,
            name: format!("Slot{i}"),
            bone,
            attachment: Some(id),
            color: WHITE,
            blend: Blend::Normal,
        });
        rig.attachments.push(Attachment {
            id,
            slot,
            name: a.name.clone(),
            transform: Transform {
                x: i as f64 * 2.,
                ..Default::default()
            },
            shape: Shape::Region {
                asset: a.id,
                width: a.width.into(),
                height: a.height.into(),
            },
        });
    }
    Project {
        id: ProjectId::new(),
        name: "Pipeline".into(),
        rigs: vec![rig],
        assets: vec![textured, square, duplicate, empty],
    }
}

#[test]
fn atomic_portable_project_undoable_backup_and_corruption() {
    let dir = Temp::new();
    let path = dir.path("test.rigproj");
    let original = fixture();
    save(&path, &original, 7, false).unwrap();
    assert_eq!(load(&path).unwrap(), (original.clone(), 7));
    assert!(save(&path, &original, 8, false).is_err());
    let mut edited = original.clone();
    edited.name = "Renamed".into();
    assert!(save(&path, &edited, 7, true).is_err());
    save(&path, &edited, 8, true).unwrap();
    assert_eq!(
        load(&dir.path("test.rigproj.bak")).unwrap(),
        (original.clone(), 7)
    );
    assert!(save(&path, &original, 7, true).is_err());
    let mut damaged = edited.clone();
    damaged.assets[0].pixels = vec![42].into();
    assert!(save(&path, &damaged, 9, true).is_err());
    assert_eq!(load(&path).unwrap(), (edited, 8));
    let bytes = fs::read(&path).unwrap();
    assert_eq!(&bytes[..4], b"PK\x03\x04");
    for n in [0, 60, bytes.len() / 2, bytes.len() - 1] {
        assert!(load_bytes(&bytes[..n]).is_err());
    }
    let mut corrupt = bytes;
    corrupt[36] ^= 4;
    fs::write(&path, &corrupt).unwrap();
    assert!(save(&path, &original, 10, true).is_err());
    assert_eq!(fs::read(&path).unwrap(), corrupt);
}

#[cfg(unix)]
#[test]
fn backup_symlink_never_overwrites_a_target() {
    let dir = Temp::new();
    let path = dir.path("scene.rigproj");
    let scene = fixture();
    save(&path, &scene, 1, false).unwrap();
    let other = dir.path("other");
    fs::write(&other, b"safe").unwrap();
    std::os::unix::fs::symlink(&other, dir.path("scene.rigproj.bak")).unwrap();
    assert!(save(&path, &scene, 2, true).is_err());
    assert_eq!(fs::read(other).unwrap(), b"safe");
    assert_eq!(load(&path).unwrap(), (scene, 1));
}

#[test]
fn multi_page_atlas_alias_extrude_rotate_trim_and_reassemble() {
    let dir = Temp::new();
    let path = dir.path("runtime");
    let scene = fixture();
    assert!(export_with_page_size(&path, &scene, 5).is_err());
    assert!(!path.exists());
    export_with_page_size(&path, &scene, 6).unwrap();
    let atlas: luma_runtime::Atlas =
        serde_json::from_slice(&fs::read(path.join("textures.rigatlas.json")).unwrap()).unwrap();
    let r = &atlas.regions;
    assert!(atlas.pages.len() >= 2);
    assert!(r[0].clockwise);
    assert_eq!(r[0].trim, [1, 1]);
    assert_eq!(r[0].rect, [1, 1, 4, 2]);
    assert_eq!(r[0].page, r[2].page);
    assert_eq!(r[0].rect, r[2].rect);
    assert_ne!(r[0].page, r[1].page);
    let page = image::open(path.join(&atlas.pages[r[0].page].file))
        .unwrap()
        .into_rgba8();
    assert_eq!(page.get_pixel(0, 0), page.get_pixel(1, 1));
    assert_eq!(page.get_pixel(5, 3), page.get_pixel(4, 2));
    let json = luma_runtime::load(&path).unwrap();
    let binary = luma_runtime::load_binary(&path).unwrap();
    assert_eq!(scene, json);
    assert_eq!(scene, binary);
    let clip = scene.rigs[0].clips[0].id;
    for tick in [0, 73, 60_000, 109_294, 120_000] {
        let pose = scene.rigs[0].sample(Some(clip), tick, None).unwrap();
        assert_eq!(pose.draws.len(), 3);
        let camera = Camera::fit(&pose, 30, 30);
        for copy in [&json, &binary] {
            let sampled = copy.rigs[0].sample(Some(clip), tick, None).unwrap();
            assert_eq!(sampled, pose);
            assert_eq!(
                render(&scene, &pose, camera).unwrap(),
                render(copy, &sampled, camera).unwrap()
            );
        }
    }
    let path2 = dir.path("other");
    export_with_page_size(&path2, &scene, 6).unwrap();
    for entry in fs::read_dir(&path).unwrap() {
        let file = entry.unwrap();
        assert_eq!(
            fs::read(file.path()).unwrap(),
            fs::read(path2.join(file.file_name())).unwrap()
        );
    }
    fs::write(path.join("skeleton.rigbin"), b"oops").unwrap();
    assert!(luma_runtime::load_binary(&path).is_err());
    assert!(export(&path, &scene).is_err());
    fs::write(path.join("page-0000.png"), b"oops").unwrap();
    assert!(luma_runtime::load(&path).is_err());
}

fn quad(asset: AssetId) -> Draw {
    Draw {
        dark: [0.; 4],
        slot: SlotId::new(),
        attachment: AttachmentId::new(),
        asset,
        vertices: vec![[-2., 2.], [2., 2.], [2., -2.], [-2., -2.]],
        uvs: vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
        indices: vec![0, 1, 2, 0, 2, 3],
        color: WHITE,
        blend: Blend::Normal,
        clips: vec![],
    }
}

#[test]
fn signed_winding_uvs_concave_clipping_and_translucent_edge_ownership() {
    let mut scene = fixture();
    let a = &mut scene.assets[3];
    a.pixels = vec![
        255, 0, 0, 128, 0, 255, 0, 128, 0, 0, 255, 128, 255, 255, 0, 128,
    ]
    .into();
    let mut pose = Pose {
        draws: vec![quad(a.id)],
        ..Default::default()
    };
    let cam = Camera {
        width: 4,
        height: 4,
        center: [0., 0.],
        zoom: 1.,
    };
    assert_eq!(cam.world(cam.screen([-1., 2.5])), [-1., 2.5]);
    let image = render(&scene, &pose, cam).unwrap();
    assert!(image.pixels().all(|p| p[3] == 128));
    assert_eq!(image.get_pixel(0, 0).0, [255, 0, 0, 128]);
    assert_eq!(image.get_pixel(3, 0).0, [0, 255, 0, 128]);
    assert_eq!(image.get_pixel(0, 3).0, [0, 0, 255, 128]);
    for p in &mut pose.draws[0].vertices {
        p[0] *= -1.;
    }
    pose.draws[0].clips.push(vec![
        [-2., 2.],
        [2., 2.],
        [2., 0.],
        [0., 0.],
        [0., -2.],
        [-2., -2.],
    ]);
    let image = render(&scene, &pose, cam).unwrap();
    assert_eq!(image.get_pixel(0, 0).0, [0, 255, 0, 128]);
    assert_eq!(image.get_pixel(3, 3).0, [0; 4]);
    assert_eq!(image.pixels().filter(|p| p[3] > 0).count(), 12);
    pose.draws[0].indices[0] = 999;
    assert!(render(&scene, &pose, cam).is_err());
    assert!(
        render(
            &scene,
            &pose,
            Camera {
                width: u32::MAX,
                ..cam
            }
        )
        .is_err()
    );
}

#[test]
fn supersampling_checks_scaled_dimensions_and_factors() {
    let scene = fixture();
    let pose = Pose::default();
    let camera = Camera {
        width: 33,
        height: 23,
        center: [1., 3.],
        zoom: 1.,
    };
    for factor in [0, 3, 5] {
        assert!(render_supersampled(&scene, &pose, camera, factor).is_err());
    }
    for (width, height) in [(u32::MAX, 1), (1, 4097), (2049, 2049)] {
        let oversized = Camera {
            width,
            height,
            ..camera
        };
        assert!(render_supersampled(&scene, &pose, oversized, 4).is_err());
    }
    assert_eq!(
        render_supersampled(&scene, &pose, camera, 4)
            .unwrap()
            .dimensions(),
        (33, 23)
    );
}

#[test]
fn golden_draw_order_blend_and_tint() {
    let mut scene = fixture();
    scene.assets[3].pixels = [0, 100, 255, 255].repeat(4).into();
    let mut pose = Pose {
        draws: vec![quad(scene.assets[1].id), quad(scene.assets[3].id)],
        ..Default::default()
    };
    let camera = Camera {
        width: 4,
        height: 4,
        center: [0., 0.],
        zoom: 1.,
    };
    pose.draws[1].color = [1., 0.5, 1., 1.];
    for (blend, expected) in [
        (Blend::Normal, [0, 50, 255, 255]),
        (Blend::Add, [200, 100, 255, 255]),
        (Blend::Multiply, [0, 10, 5, 255]),
        (Blend::Screen, [200, 90, 255, 255]),
    ] {
        pose.draws[1].blend = blend;
        assert_eq!(
            render(&scene, &pose, camera).unwrap().get_pixel(0, 1).0,
            expected
        );
    }
    pose.draws.reverse();
    assert_eq!(
        render(&scene, &pose, camera).unwrap().get_pixel(0, 1).0,
        [200, 50, 5, 255]
    );
}

#[test]
fn media_half_open_fixed_camera_metadata_and_cancellation() {
    let dir = Temp::new();
    let scene = fixture();
    let rig = &scene.rigs[0];
    let clip = rig.clips[0].id;
    let path = dir.path("art");
    assert!(
        export_images_with_cancel(
            &path,
            &scene,
            rig,
            clip,
            None,
            4,
            32,
            Media::Png,
            &AtomicBool::new(true)
        )
        .is_err()
    );
    assert!(!path.exists());
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 0);
    for media in [Media::Png, Media::Jpeg, Media::Gif, Media::Sheet] {
        let path = dir.path(&format!("{media:?}"));
        export_images(&path, &scene, rig, clip, None, 4, 32, media).unwrap();
        let metadata: serde_json::Value =
            serde_json::from_slice(&fs::read(path.join("frames.json")).unwrap()).unwrap();
        assert_eq!(metadata["frames"][3]["tick"], 90_000);
        match media {
            Media::Gif => {
                let decoder = GifDecoder::new(std::io::BufReader::new(
                    fs::File::open(path.join("animation.gif")).unwrap(),
                ))
                .unwrap();
                let frames = decoder.into_frames().collect_frames().unwrap();
                assert_eq!(frames.len(), 4);
                assert_eq!(frames[0].delay().numer_denom_ms(), (250, 1));
            }
            Media::Sheet => {
                let image = image::open(path.join("sheet.png")).unwrap().into_rgba8();
                assert_eq!(image.dimensions(), (64, 64));
                assert_eq!(image, sheet(&scene, rig, clip, None, 4, 32).unwrap());
                assert_eq!(
                    metadata["frames"][3]["rect"],
                    serde_json::json!([32, 32, 32, 32])
                );
            }
            _ => {
                let ext = if media == Media::Jpeg { "jpg" } else { "png" };
                let frame = |n: u32| {
                    image::open(path.join(format!("frame-{n:04}.{ext}")))
                        .unwrap()
                        .into_rgba8()
                };
                assert_ne!(frame(0), frame(3));
                assert_eq!(frame(3).dimensions(), (32, 32));
                assert!(!path.join(format!("frame-0004.{ext}")).exists());
                if media == Media::Jpeg {
                    let file = path.join("frame-0000.jpg");
                    assert_eq!(import_image(&file).unwrap().width, 32);
                    assert!(import_image_bytes(&fs::read(file).unwrap(), "wrong.png").is_err());
                }
            }
        }
    }
}

#[test]
fn compare_and_swap_rejects_missing_stale_or_unrelated_backup() {
    let dir = Temp::new();
    let path = dir.path("source.rigproj");
    let project = fixture();
    assert!(save_checked(&path, &project, 1, 0).is_err());
    save(&path, &project, 0, false).unwrap();
    save_checked(&path, &project, 2, 0).unwrap();
    assert!(save_checked(&path, &project, 3, 0).is_err());
    save_checked(&path, &project, 4, 2).unwrap();
    let backup = dir.path("source.rigproj.bak");
    fs::write(&backup, b"unrelated data").unwrap();
    assert!(save_checked(&path, &project, 5, 4).is_err());
    assert_eq!(fs::read(backup).unwrap(), b"unrelated data");
    assert_eq!(load(&path).unwrap().1, 4);
}

#[test]
fn loader_rejects_new_versions_traversal_and_bad_region_bounds_with_valid_digests() {
    let dir = Temp::new();
    let path = dir.path("runtime");
    export(&path, &fixture()).unwrap();
    let atlas_path = path.join("textures.rigatlas.json");
    let manifest_path = path.join("manifest.json");
    let original: serde_json::Value =
        serde_json::from_slice(&fs::read(&atlas_path).unwrap()).unwrap();
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    for (pointer, value) in [
        ("/version", serde_json::json!(99)),
        ("/pages/0/file", serde_json::json!("../page-0000.png")),
        ("/regions/0/rect/0", serde_json::json!(u32::MAX)),
        ("/regions/0/trim/1", serde_json::json!(u32::MAX)),
        ("/regions/0/page", serde_json::json!(12345)),
    ] {
        let mut test = original.clone();
        *test.pointer_mut(pointer).unwrap() = value;
        let altered = serde_json::to_vec(&test).unwrap();
        manifest["atlas_sha256"] = luma_runtime::digest(&altered).into();
        fs::write(&atlas_path, altered).unwrap();
        fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert!(luma_runtime::load(&path).is_err());
        assert!(luma_runtime::load_binary(&path).is_err());
    }
}

#[test]
fn profile_selection_timing_sampling_and_lossless_outputs() -> Result<()> {
    let dir = Temp::new();
    let p = fixture();
    let mut profile = ExportProfile::images(Media::Png, 4, 40);
    profile.start_tick = 10_000;
    profile.end_tick = Some(100_000);
    profile.include_last = true;
    profile.supersample = 2;
    profile.loops = 3;
    profile.page_size = Some(48);
    profile.padding = 3;
    profile.extrusion = 2;
    let file = dir.path("print.rigexport.json");
    save_profile(&file, &profile)?;
    assert_eq!(load_profile(&file)?, profile);
    assert!(save_profile(&file, &profile).is_err());
    for format in [Media::Png, Media::Apng, Media::Psd, Media::Packed] {
        profile.media = Some(format);
        let path = dir.path(&format!("{format:?}"));
        export_profile(&path, &p, &profile, &false.into())?;
        let meta: serde_json::Value =
            serde_json::from_slice(&fs::read(path.join("frames.json")).unwrap()).unwrap();
        assert_eq!(meta["frames"][0]["tick"], 10_000);
        assert_eq!(meta["frames"][3]["tick"], 100_000);
        assert_eq!(meta["seconds_per_frame"], serde_json::json!([1, 4]));
        assert_eq!(load_profile(&path.join("profile.rigexport.json"))?, profile);
    }
    let frame = |i: usize| {
        image::open(dir.path(&format!("Png/frame-{i:04}.png")))
            .unwrap()
            .to_rgba8()
    };
    let psd = import_psd(&dir.path("Psd/frames.psd"))?;
    assert_eq!(psd.layers.len(), 4);
    assert!(psd.warnings.is_empty());
    let atlas: luma_runtime::Atlas =
        serde_json::from_slice(&fs::read(dir.path("Packed/textures.rigatlas.json")).unwrap())
            .unwrap();
    let packed = atlas.read(&dir.path("Packed"))?;
    assert_eq!(packed.len(), 4);
    let bytes = fs::read(dir.path("Apng/animation.png")).unwrap();
    let mut apng = png::Decoder::new(std::io::Cursor::new(bytes))
        .read_info()
        .unwrap();
    let control = apng.info().animation_control.unwrap();
    assert_eq!(control.num_plays, 3);
    assert_eq!(control.num_frames, 4);
    let mut buf = vec![0; 40 * 40 * 4];
    for (i, asset) in packed.iter().enumerate() {
        let expected = frame(i);
        let layer = &psd.layers[i];
        assert_eq!(layer.visible, i == 0);
        assert_eq!(layer.center, [0., 0.]);
        assert!(layer.asset.name.starts_with(&format!("Frame {i:04}")));
        assert_eq!(&*layer.asset.pixels, expected.as_raw());
        assert_eq!(&*asset.pixels, expected.as_raw());
        apng.next_frame(&mut buf).unwrap();
        let ctrl = apng.info().frame_control.unwrap();
        assert_eq!((ctrl.delay_num, ctrl.delay_den), (1, 4));
        assert_eq!(&buf, expected.as_raw());
    }
    Ok(())
}

#[test]
fn profile_runtime_scope_atlas_controls_and_batch_rollback() -> Result<()> {
    let dir = Temp::new();
    let mut p = fixture();
    p.rigs[0].clips.push(Clip::new("Pruned", FRAME));
    let old = p.clone();
    let mut preset = ExportProfile::runtime(Some(24));
    preset.rig = Some(p.rigs[0].id);
    preset.clip = Some(p.rigs[0].clips[0].id);
    preset.trim = false;
    preset.rotate = false;
    preset.aliases = false;
    preset.padding = 2;
    preset.extrusion = 0;
    let bundle = dir.path("runtime");
    export_profile(&bundle, &p, &preset, &false.into())?;
    assert_eq!(p, old);
    let result = luma_runtime::load_binary(&bundle)?;
    assert_eq!(result.assets.len(), 3);
    assert_eq!(result.rigs[0].clips.len(), 1);
    let a: luma_runtime::Atlas =
        serde_json::from_slice(&fs::read(bundle.join("textures.rigatlas.json")).unwrap()).unwrap();
    assert_ne!(a.regions[0].rect, a.regions[1].rect);
    for r in &a.regions {
        assert!(!r.clockwise);
        assert_eq!(r.trim, [0, 0]);
        assert_eq!([r.rect[2], r.rect[3]], r.original);
    }
    let path = dir.path("source.rigproj");
    save(&path, &p, 42, false)?;
    let out = dir.path("batch");
    assert!(
        export_batch(
            &out,
            &[path.clone(), dir.path("missing")],
            &preset,
            &false.into()
        )
        .is_err()
    );
    assert!(!out.exists());
    export_batch(&out, &[path.clone(), path], &preset, &false.into())?;
    assert!(out.join("batch.json").is_file());
    for folder in ["project-0000", "project-0001"] {
        assert_eq!(luma_runtime::load(&out.join(folder))?, result);
    }
    Ok(())
}

#[test]
fn reject_bad_profile_fields_unrepresentable_timing_and_invalid_selection() {
    let dir = Temp::new();
    let p = fixture();
    let profile = ExportProfile::images(Media::Apng, 4, 40);
    for (field, value) in [
        ("version", serde_json::json!(2)),
        ("script", serde_json::json!("foo")),
        ("padding", serde_json::json!(99)),
        ("supersample", serde_json::json!(3)),
        ("size", serde_json::json!(0)),
        ("frames", serde_json::json!(0)),
    ] {
        let mut obj = serde_json::to_value(&profile).unwrap();
        obj[field] = value;
        assert!(ExportProfile::from_bytes(&serde_json::to_vec(&obj).unwrap()).is_err());
    }
    for bad in [
        ExportProfile {
            end_tick: Some(1),
            ..profile.clone()
        },
        ExportProfile {
            skin: Some(SkinId::new()),
            ..profile.clone()
        },
        ExportProfile {
            clip: Some(ClipId::new()),
            ..profile.clone()
        },
        ExportProfile {
            start_tick: TICKS_PER_SECOND + 1,
            ..profile.clone()
        },
        ExportProfile {
            page_size: Some(4),
            padding: 4,
            ..profile.clone()
        },
    ] {
        let out = dir.path("bad");
        assert!(export_profile(&out, &p, &bad, &false.into()).is_err());
        assert!(!out.exists());
    }
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 0);
}

#[test]
fn ffmpeg_lossless_rgba_movies_roundtrip_with_original_cadence() -> Result<()> {
    use std::process::Command;
    if !std::path::Path::new("/usr/bin/ffmpeg").is_file() {
        let dir = Temp::new();
        let err = export_profile(
            &dir.path("movie"),
            &fixture(),
            &ExportProfile::images(Media::Mov, 4, 48),
            &false.into(),
        )
        .unwrap_err();
        assert!(err.contains("FFmpeg unavailable"));
        return Ok(());
    }
    let dir = Temp::new();
    let p = fixture();
    let mut profile = ExportProfile::images(Media::Png, 4, 48);
    export_profile(&dir.path("frames"), &p, &profile, &false.into())?;
    let mut expected = Vec::new();
    for i in 0..4 {
        expected.extend(
            image::open(dir.path(&format!("frames/frame-{i:04}.png")))
                .unwrap()
                .to_rgba8()
                .into_raw(),
        );
    }
    for (media, name) in [(Media::Mov, "mov"), (Media::Avi, "avi")] {
        profile.media = Some(media);
        export_profile(&dir.path(name), &p, &profile, &false.into())?;
        let path = dir.path(&format!("{name}/animation.{name}"));
        let res = Command::new("/usr/bin/ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(&path)
            .args([
                "-pix_fmt", "rgba", "-f", "rawvideo", "-threads", "1", "pipe:1",
            ])
            .output()
            .unwrap();
        assert!(
            res.status.success(),
            "{}",
            String::from_utf8_lossy(&res.stderr)
        );
        assert_eq!(res.stdout.len(), expected.len());
        assert!(
            res.stdout == expected,
            "decoded {name} pixels did not match original RGBA"
        );
        if std::path::Path::new("/usr/bin/ffprobe").is_file() {
            let info = Command::new("/usr/bin/ffprobe")
                .args([
                    "-v",
                    "error",
                    "-show_entries",
                    "stream=avg_frame_rate",
                    "-of",
                    "csv=p=0",
                ])
                .arg(&path)
                .output()
                .unwrap();
            assert_eq!(String::from_utf8_lossy(&info.stdout).trim(), "4/1");
        }
    }
    Ok(())
}

#[test]
fn two_color_slot_preserves_coverage_and_keys_shadow_strength() {
    let mut scene = fixture();
    let a = &mut scene.assets[3];
    a.pixels = vec![
        0, 0, 0, 128, 255, 255, 255, 128, 0, 128, 255, 128, 0, 0, 0, 0,
    ]
    .into();
    let mut draw = quad(a.id);
    draw.color = [1., 0., 0., 1.];
    draw.dark = [0., 0., 1., 0.5];
    let pose = Pose {
        draws: vec![draw],
        ..Default::default()
    };
    let cam = Camera {
        width: 4,
        height: 4,
        center: [0., 0.],
        zoom: 1.,
    };
    let out = render(&scene, &pose, cam).unwrap();
    assert_eq!(out.get_pixel(0, 0).0, [0, 0, 128, 128]);
    assert_eq!(out.get_pixel(3, 0).0, [255, 0, 0, 128]);
    assert_eq!(out.get_pixel(3, 3).0, [0; 4]);
    let mut p = luma_document::demo();
    let rig = &mut p.rigs[0];
    let slot = rig.slots[0].id;
    let clip = rig.clips[0].id;
    rig.clips[0].tracks.push(Track {
        id: TrackId::new(),
        target: Target::Dark { slot },
        keys: [0, 1]
            .into_iter()
            .map(|i| Key {
                id: KeyId::new(),
                components: Default::default(),
                automatic: Default::default(),
                tick: i * FRAME,
                value: Value::Color([0., 0., 1., i as f64]),
                curve: Curve::Linear,
            })
            .collect(),
    });
    p.validate().unwrap();
    let layer = Layer {
        clip,
        tick: FRAME / 2,
        alpha: 0.5,
        additive: false,
    };
    let result = p.rigs[0].sample_layers(&[layer], None).unwrap();
    let d = result.draws.iter().find(|d| d.slot == slot).unwrap();
    assert_eq!(d.dark, [0., 0., 0.5, 0.25]);
}
