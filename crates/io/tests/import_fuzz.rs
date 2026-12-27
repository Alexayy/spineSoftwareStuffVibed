//! Offline import mutation and property checks. Each numbered case is
//! independent. See docs/quality.md for controls and reproduction.
#[path = "support/psd.rs"]
mod psd;

use image::{ExtendedColorType, RgbaImage, codecs::jpeg::JpegEncoder};
use luma_core::{Asset, AssetId, Result};
use luma_io::{import_image_bytes, import_psd_bytes, import_skeleton_bytes, unpack_atlas_bytes};
use serde_json::{Value, json};
use std::{
    env,
    panic::{AssertUnwindSafe, catch_unwind},
};

const DEFAULT_CASES: u64 = 512;
const LIMIT: u64 = 1_000_000;

// Generate the same case regardless of target pointer width or execution order.
struct Rand(u64);
impl Rand {
    fn pick(&mut self, n: usize) -> usize {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        (x % n as u64) as usize
    }

    fn mutate(&mut self, original: &[u8]) -> Vec<u8> {
        let mut bytes = original.to_vec();
        let index = self.pick(bytes.len());
        let count = (self.pick(8) + 1).min(bytes.len() - index);
        match self.pick(7) {
            0 => bytes.truncate(index),
            1 => bytes[index] ^= 1 << self.pick(8),
            2 => bytes[index] = self.pick(256) as u8,
            3 => bytes[index..index + count].fill([0, 0x80, 0xff][self.pick(3)]),
            4 => {
                bytes.drain(index..index + count);
            }
            5 => {
                bytes.splice(index..index, original[index..index + count].iter().copied());
            }
            _ => {
                let values: [&[u8]; 6] =
                    [b"1e309", b"-1", b"NaN", b"4294967295", b"../", b"\x00\xff"];
                bytes.splice(
                    index..index + count,
                    values[self.pick(values.len())].iter().copied(),
                );
            }
        }
        bytes
    }
}

fn setting(key: &str) -> Option<u64> {
    env::var_os(key).map(|s| {
        s.to_str()
            .and_then(|s| s.parse().ok())
            .unwrap_or_else(|| panic!("{key} must be an unsigned integer"))
    })
}

fn sweep(
    name: &str,
    mut generate: impl FnMut(u64, &mut Rand) -> Vec<u8>,
    check: impl Fn(u64, &[u8]) -> Result<()>,
) {
    let count = setting("LUMA_IMPORT_CASES").unwrap_or(DEFAULT_CASES);
    assert!(
        (1..=LIMIT).contains(&count),
        "LUMA_IMPORT_CASES must be 1..={LIMIT}"
    );
    let range = if let Some(index) = setting("LUMA_IMPORT_CASE") {
        assert!(index < LIMIT, "LUMA_IMPORT_CASE must be below {LIMIT}");
        index..index + 1
    } else {
        0..count
    };
    let total = (range.end - range.start) as usize;
    let mut accepted = 0;
    for index in range {
        let exercise = || {
            let mut rng = Rand((index + 1).wrapping_mul(0x9e3779b97f4a7c15));
            let bytes = generate(index, &mut rng);
            assert!(bytes.len() < 4096);
            let result = check(index, &bytes);
            if index == 0 {
                assert!(result.is_ok(), "Invalid baseline: {result:?}");
            }
            if let Err(e) = &result {
                assert!(!e.trim().is_empty());
            }
            result.is_ok()
        };
        let outcome = catch_unwind(AssertUnwindSafe(exercise)).unwrap_or_else(|_| {
            panic!(
                "Replay with LUMA_IMPORT_CASE={index} cargo test --offline --locked -p luma-io \
                 --test import_fuzz {name} -- --exact"
            )
        });
        accepted += usize::from(outcome);
    }
    if total >= DEFAULT_CASES as usize {
        assert!(
            accepted > 1 && accepted < total,
            "Need valid and invalid cases"
        );
    }
    eprintln!("{name}: {accepted} accepted, {} rejected", total - accepted);
}

fn synthetic(name: &str) -> Asset {
    Asset {
        id: AssetId::new(),
        name: name.into(),
        width: 5,
        height: 4,
        pixels: (0..20)
            .flat_map(|i| [i, 20 - i, 0, 255])
            .collect::<Vec<_>>()
            .into(),
    }
}

fn sibling(name: &str) {
    assert!(!name.is_empty() && !name.starts_with('.') && !name.contains(['/', '\\', ':']));
    assert_eq!(name.trim(), name);
    assert!(!name.chars().any(char::is_control));
}

#[test]
fn layered_psd() {
    let seed = psd::fixture();
    sweep(
        "layered_psd",
        |i, rng| {
            if i == 0 {
                return seed.clone();
            }
            if i % 3 != 0 {
                return rng.mutate(&seed);
            }
            // Keep the outer sections intact and change a record field or codec payload.
            let mut data = seed.clone();
            let end = seed.len() - (2 + 8 * 12 * 4);
            let pos = 42 + rng.pick(end - 42);
            data[pos] ^= 1 << rng.pick(8);
            data
        },
        |_, bytes| {
            let art = import_psd_bytes(bytes)?;
            assert!((1..=1024).contains(&art.layers.len()));
            let mut total = 0;
            for layer in art.layers {
                layer.asset.validate().unwrap();
                assert!(layer.center.into_iter().all(f64::is_finite));
                assert!((0.0..=1.).contains(&layer.opacity));
                total += u64::from(layer.asset.width) * u64::from(layer.asset.height);
            }
            assert!(total <= luma_runtime::MAX_PIXELS);
            Ok(())
        },
    );
}

fn skeleton() -> Value {
    json!({
        "skeleton":{"spine":"3.8.24"},
        "bones":[{"name":"root"},{"name":"lever","parent":"root","length":2}],
        "slots":[{"name":"board","bone":"lever","attachment":"badge"}],
        "skins":[{"name":"default","attachments":{"board":{
            "badge":{"type":"linkedmesh","parent":"mesh","path":"blue"},
            "mesh":{"type":"mesh","path":"blue","uvs":[0,0,1,0,0,1],"triangles":[0,1,2],
            "vertices":[2,0,0,0,0.5,1,0,0,0.5,1,1,2,0,1,1,1,0,2,1]}
        }}}],
        "animations":{"Swing":{
            "bones":{"lever":{"rotate":[{"curve":[0.25,0,0.75,1]},{"time":1,"angle":30}]}},
            "deform":{"default":{"board":{"mesh":[{},{"time":1,"offset":4,"vertices":[1,0]}]}}},
            "draworder":[{"offsets":[{"slot":"board","offset":0}]}]
        }}
    })
}

#[test]
fn skeleton_json() {
    skeleton_cases(false)
}

#[test]
fn modern_skeleton_json() {
    skeleton_cases(true)
}

fn skeleton_cases(modern: bool) {
    let mut original = skeleton();
    let angle = if modern { "value" } else { "angle" };
    if modern {
        original["skeleton"]["spine"] = json!("4.2.13");
        let anim = &mut original["animations"]["Swing"];
        anim["bones"]["lever"]["rotate"] =
            json!([{"curve":[0.25,0,0.75,30]},{"time":1,"value":30}]);
        anim["slots"] = json!({"board":{
            "rgb":[{"color":"000000"},{"time":1,"color":"ffffff"}],
            "alpha":[{"curve":[0.25,0,0.75,1]},{"time":1,"value":1}]
        }});
        let map = anim.as_object_mut().unwrap();
        let keys = map.remove("deform").unwrap()["default"]["board"]["mesh"].take();
        map.insert(
            "attachments".into(),
            json!({"default":{"board":{"mesh":{"deform":keys}}}}),
        );
        let order = map.remove("draworder").unwrap();
        map.insert("drawOrder".into(), order);
    }
    let seed = serde_json::to_vec(&original).unwrap();
    let fields = [
        "/bones/1/parent",
        "/bones/1/length",
        "/skeleton/spine",
        "/slots/0/attachment",
        "/skins/0/attachments/board/badge/parent",
        "/skins/0/attachments/board/mesh/path",
        "/skins/0/attachments/board/mesh/vertices/0",
        "/skins/0/attachments/board/mesh/vertices/5",
        "/skins/0/attachments/board/mesh/triangles/0",
        "/animations/Swing/bones/lever/rotate/0/curve",
        "/animations/Swing/bones/lever/rotate/1/time",
        if modern {
            "/animations/Swing/attachments/default/board/mesh/deform/1/offset"
        } else {
            "/animations/Swing/deform/default/board/mesh/1/offset"
        },
        if modern {
            "/animations/Swing/drawOrder/0/offsets/0/offset"
        } else {
            "/animations/Swing/draworder/0/offsets/0/offset"
        },
        if modern {
            "/animations/Swing/slots/board/rgb/0/color"
        } else {
            "/animations/Swing/bones/lever/rotate/1/angle"
        },
        if modern {
            "/animations/Swing/slots/board/alpha/1/time"
        } else {
            "/animations/Swing/bones/lever/rotate/0/curve/0"
        },
    ];
    sweep(
        if modern {
            "modern_skeleton_json"
        } else {
            "skeleton_json"
        },
        |i, rng| {
            if i == 0 {
                return seed.clone();
            }
            if i % 3 == 1 {
                return rng.mutate(&seed);
            }
            let mut data = original.clone();
            if i % 3 == 0 {
                data["bones"][1]["rotation"] = json!(rng.pick(360));
                let degrees = rng.pick(if modern { 720 } else { 179 });
                let rot = &mut data["animations"]["Swing"]["bones"]["lever"]["rotate"];
                rot[1][angle] = json!(degrees);
                if modern {
                    rot[0]["curve"][3] = json!(degrees);
                }
            } else {
                let values = [
                    json!(null),
                    json!({}),
                    json!([]),
                    json!(-1),
                    json!(1e300),
                    json!(0.25),
                    json!(u64::MAX),
                    json!("../art"),
                    json!("lever"),
                    json!(rng.pick(8)),
                ];
                *data.pointer_mut(fields[rng.pick(fields.len())]).unwrap() =
                    values[rng.pick(values.len())].clone();
            }
            serde_json::to_vec(&data).unwrap()
        },
        |index, bytes| {
            let mut loads = 0;
            let converted = import_skeleton_bytes(bytes, "Generated", |key| {
                sibling(key);
                loads += 1;
                if key != "blue" {
                    return Err("Missing test texture".into());
                }
                Ok(synthetic(key))
            });
            if index % 3 == 0 {
                assert!(
                    converted.is_ok(),
                    "Valid skeleton rejected: {:?}",
                    converted.err()
                );
            }
            let converted = converted?;
            let source: Value = serde_json::from_slice(bytes).unwrap();
            assert_eq!(source["skeleton"]["spine"], converted.report.source_version);
            assert!(luma_io::supports_skeleton_version(
                &converted.report.source_version
            ));
            assert_eq!(loads, converted.report.assets);
            converted.project.validate().unwrap();
            let rig = &converted.project.rigs[0];
            if index % 3 == 0 {
                // The second vertex is attached only to the lever, two units
                // along its X axis. The sparse key adds one unit by the end.
                // Evaluate expected positions directly from the source angles.
                let rest = source["bones"][1]
                    .get("rotation")
                    .and_then(Value::as_f64)
                    .unwrap_or_default();
                let swing = source["animations"]["Swing"]["bones"]["lever"]["rotate"][1][angle]
                    .as_f64()
                    .unwrap();
                for (n, progress) in [0., 0.5, 1.].into_iter().enumerate() {
                    let pose = rig
                        .sample(Some(rig.clips[0].id), n as i64 * 60_000, None)
                        .unwrap();
                    if modern {
                        for v in pose.draws[0].color {
                            assert!((v - progress).abs() < 1e-7);
                        }
                    }
                    let [x, y] = pose.draws[0].vertices[1];
                    let (s, c) = (rest + swing * progress).to_radians().sin_cos();
                    let length = 2. + progress;
                    assert!((x - length * c).hypot(y - length * s) < 1e-8);
                }
                return Ok(());
            }
            for c in &rig.clips {
                for tick in [0, c.duration / 2, c.duration] {
                    let pose = rig.sample(Some(c.id), tick, None).unwrap();
                    assert!(
                        pose.draws
                            .iter()
                            .flat_map(|d| &d.vertices)
                            .flatten()
                            .all(|v| v.is_finite())
                    );
                }
            }
            Ok(())
        },
    );
}

#[test]
fn text_atlas() {
    sweep(
        "text_atlas",
        |i, rng| {
            let degrees = rng.pick(4) * 90;
            let (w, h) = (rng.pick(3) + 1, rng.pick(3) + 1);
            let mut bounds = format!("1,1,{w},{h}");
            if i % 4 == 1 {
                bounds = format!("{},1,{w},{h}", [0, 4, 5, u32::MAX][rng.pick(4)]);
            }
            let seed = format!(
                "art.png\nsize: 5,4\npma: true\nshape\nrotate: {degrees}\nbounds: {bounds}\noffsets: 1,1,5,5\nindex: -1\n"
            );
            if i % 4 >= 2 {
                rng.mutate(seed.as_bytes())
            } else {
                seed.into_bytes()
            }
        },
        |index, bytes| {
            let unpacked = unpack_atlas_bytes(bytes, |key| {
                sibling(key);
                assert!(key.ends_with(".png"));
                if key != "art.png" {
                    return Err("Missing test page".into());
                }
                Ok(synthetic(key))
            });
            if index % 4 == 0 {
                assert!(
                    unpacked.is_ok(),
                    "Valid atlas rejected: {:?}",
                    unpacked.err()
                );
            }
            let unpacked = unpacked?;
            assert!(!unpacked.regions.is_empty());
            for r in unpacked.regions {
                r.asset.validate().unwrap();
                let [x, y, w, h] = r.bounds;
                let [left, bottom, width, height] = r.offsets;
                assert_eq!([width, height], [r.asset.width, r.asset.height]);
                // Project each packed texel back onto the original canvas. This
                // independently checks the reader's destination-to-source mapping.
                let (pw, ph) = if r.degrees % 180 == 0 { (w, h) } else { (h, w) };
                assert!(pw <= 5 && ph <= 4 && x + pw <= 5 && y + ph <= 4);
                for j in 0..ph {
                    for i in 0..pw {
                        let (u, v) = match r.degrees {
                            0 => (i, j),
                            90 => (w - 1 - j, i),
                            180 => (w - 1 - i, h - 1 - j),
                            270 => (j, h - 1 - i),
                            _ => panic!("Unexpected angle"),
                        };
                        let start = ((height - bottom - h + v) * width + left + u) as usize * 4;
                        let n = ((y + j) * 5 + x + i) as u8;
                        assert_eq!(r.asset.pixels[start..start + 4], [n, 20 - n, 0, 255]);
                    }
                }
                assert_eq!(
                    r.asset
                        .pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .filter(|p| p[3] != 0)
                        .count(),
                    (w * h) as usize
                );
            }
            Ok(())
        },
    );
}

fn image_cases(name: &str, extension: &str, seed: Vec<u8>) {
    sweep(
        name,
        |i, rng| {
            if i == 0 {
                return seed.clone();
            }
            if i % 2 == 0 {
                return rng.mutate(&seed);
            }
            let mut data = seed.clone();
            if extension == "png" {
                // Recompute the IHDR checksum to exercise validated dimensions.
                let n = [0, 1, 4, 5, luma_runtime::MAX_SIDE + 1, u32::MAX][rng.pick(6)];
                data[16..20].copy_from_slice(&n.to_be_bytes());
                let crc = crc32fast::hash(&data[12..29]);
                data[29..33].copy_from_slice(&crc.to_be_bytes());
            } else {
                // Damage a scan or quantization table after the file signature.
                let pos = 2 + rng.pick(data.len() - 2);
                data[pos] ^= 1 << rng.pick(8);
            }
            data
        },
        |index, bytes| {
            let image = import_image_bytes(bytes, &format!("test.{extension}"));
            if extension == "png" && index % 2 == 1 {
                let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
                if !(1..=luma_runtime::MAX_SIDE).contains(&width) {
                    assert!(image.is_err());
                }
            }
            let image = image?;
            image.validate().unwrap();
            assert!(
                image.width <= luma_runtime::MAX_SIDE && image.height <= luma_runtime::MAX_SIDE
            );
            Ok(())
        },
    );
}

#[test]
fn png_image() {
    let image = RgbaImage::from_raw(5, 4, (*synthetic("seed").pixels).clone()).unwrap();
    image_cases("png_image", "png", luma_io::png(&image).unwrap());
}
#[test]
fn jpeg_image() {
    let mut data = Vec::new();
    let rgb = synthetic("seed")
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| p[..3].iter().copied())
        .collect::<Vec<_>>();
    JpegEncoder::new(&mut data)
        .encode(&rgb, 5, 4, ExtendedColorType::Rgb8)
        .unwrap();
    image_cases("jpeg_image", "jpg", data);
}
