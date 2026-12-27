//! Compile one rig's evaluated geometry to a fixed-rate Godot playback stream.
//! Textures remain in the runtime atlas. No editor crates are linked.
use luma_core::*;
use luma_runtime::clipping;
use luma_runtime::{digest, load_binary, read_limited};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::Path,
};

const USAGE: &str = "godot BUNDLE_DIR [FPS [RIG_UUID [SKIN_UUID]]] [--base-only | --skin NAME_OR_UUID ...] [--clip NAME_OR_UUID ...]";

#[derive(Serialize)]
struct Sample {
    tick: i64,
    draws: Vec<Draw>,
    // Matrix columns and translation in the same order as Stream::bones.
    transforms: Vec<[f64; 6]>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    inactive: Vec<usize>,
    hits: BTreeMap<AttachmentId, Vec<Point>>,
}
#[derive(Serialize)]
struct Animation<'a> {
    id: ClipId,
    name: &'a str,
    duration: i64,
    events: &'a [Event],
    samples: Vec<Sample>,
}
#[derive(Serialize)]
struct Variant<'a> {
    id: SkinId,
    name: &'a str,
    clips: Vec<Animation<'a>>,
}
#[derive(Serialize)]
struct Stream<'a> {
    version: u32,
    ticks_per_second: i64,
    fps: i64,
    manifest_sha256: String,
    rig: RigId,
    skin: Option<SkinId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    skin_name: Option<&'a str>,
    bones: Vec<&'a str>,
    // Preserve the v1 default list for existing clients. Each additional
    // skin has the exact same clip IDs and sample times, with its own poses.
    clips: Vec<Animation<'a>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    skins: Vec<Variant<'a>>,
}

#[derive(Default)]
struct Options {
    positional: Vec<String>,
    base_only: bool,
    skins: BTreeSet<String>,
    clips: BTreeSet<String>,
}
impl Options {
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self> {
        let mut options = Self::default();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--base-only" => options.base_only = true,
                "--skin" | "--clip" => {
                    let value = args
                        .next()
                        .filter(|v| !v.is_empty() && !v.starts_with("--"))
                        .ok_or_else(|| format!("{arg} requires a name or UUID"))?;
                    if arg == "--skin" {
                        options.skins.insert(value);
                    } else {
                        options.clips.insert(value);
                    }
                }
                opt if opt.starts_with("--") => {
                    return Err(format!("Unknown option {opt}. Usage: {USAGE}"));
                }
                _ => options.positional.push(arg),
            }
        }
        if options.positional.is_empty() || options.positional.len() > 4 {
            return Err(format!("Usage: {USAGE}"));
        }
        if usize::from(options.positional.len() == 4)
            + usize::from(!options.skins.is_empty())
            + usize::from(options.base_only)
            > 1
        {
            return Err("Choose just one skin mode: fixed SKIN_UUID, --skin or --base-only".into());
        }
        Ok(options)
    }
}

fn selected<'a, T>(
    items: &'a [T],
    names: &BTreeSet<String>,
    kind: &str,
    identify: impl Fn(&T) -> (String, &str),
) -> Result<Vec<&'a T>> {
    if names.is_empty() {
        return Ok(items.iter().collect());
    }
    let mut include = BTreeSet::new();
    for q in names {
        let mut matches = items.iter().enumerate().filter(|(_, v)| {
            let (id, name) = identify(v);
            id == *q || name == q
        });
        let (i, _) = matches
            .next()
            .ok_or_else(|| format!("Unknown {kind} {q:?}"))?;
        if matches.next().is_some() {
            return Err(format!("Ambiguous {kind} {q:?}"));
        }
        include.insert(i);
    }
    Ok(include.into_iter().map(|i| &items[i]).collect())
}

struct Compiler<'a> {
    rig: &'a Rig,
    clips: Vec<&'a Clip>,
    fps: i64,
    samples_left: usize,
    geometry_left: usize,
    mask_budget: usize,
    hit_ids: BTreeSet<AttachmentId>,
}
impl<'a> Compiler<'a> {
    fn bake(&mut self, skin: Option<SkinId>) -> Result<Vec<Animation<'a>>> {
        let mut animations = Vec::new();
        for &clip in &self.clips {
            if clip.events.len() > 65534 {
                return Err(format!(
                    "Clip {:?} has too many events for the player",
                    clip.name
                ));
            }
            let mut animation = Animation {
                id: clip.id,
                name: &clip.name,
                duration: clip.duration,
                events: &clip.events,
                samples: vec![],
            };
            for i in 0.. {
                self.samples_left = self.samples_left.checked_sub(1).ok_or(
                    "Playback stream exceeds 16,384 samples across all skins. \
                     Reduce FPS or select fewer clips or skins.",
                )?;
                let tick = (i * TICKS_PER_SECOND / self.fps).min(clip.duration);
                let mut pose = self.rig.sample(Some(clip.id), tick, skin)?;
                for draw in &mut pose.draws {
                    clipping::bake(draw, &mut self.mask_budget)
                        .map_err(|e| format!("Clip '{}' at tick {tick}: {e}", clip.name))?;
                    self.geometry_left = self
                        .geometry_left
                        .checked_sub(4 + draw.indices.len() + draw.vertices.len())
                        .ok_or("Geometry stream exceeds limit. Select fewer clips or skins.")?;
                }
                pose.draws.retain(|d| !d.indices.is_empty());
                pose.auxiliary.retain(|id, _| self.hit_ids.contains(id));
                self.geometry_left = self
                    .geometry_left
                    .checked_sub(
                        self.rig.bones.len() * 3
                            + pose.auxiliary.values().map(Vec::len).sum::<usize>(),
                    )
                    .ok_or("Gameplay sample stream exceeds limit")?;
                animation.samples.push(Sample {
                    tick,
                    transforms: self
                        .rig
                        .bones
                        .iter()
                        .map(|b| {
                            let m = pose.world[&b.id];
                            [m.a, m.b, m.c, m.d, m.x, m.y]
                        })
                        .collect(),
                    inactive: self
                        .rig
                        .bones
                        .iter()
                        .enumerate()
                        .filter_map(|(i, b)| pose.inactive_bones.contains(&b.id).then_some(i))
                        .collect(),
                    hits: pose.auxiliary,
                    draws: pose.draws,
                });
                if tick == clip.duration {
                    break;
                }
            }
            animations.push(animation);
        }
        Ok(animations)
    }
}

// Serialize into a bounded temporary stream. No large extra JSON buffer and
// no partial publication on write failures or aggregate quota exhaustion.
struct Writer<W> {
    inner: W,
    left: usize,
}
impl<W: Write> Write for Writer<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() > self.left {
            return Err(io::Error::other(
                "Playback stream exceeds 64 MiB. Reduce FPS or select fewer skins or clips.",
            ));
        }
        let n = self.inner.write(buf)?;
        self.left -= n;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}
fn publish(dir: &Path, stream: &Stream<'_>) -> Result<()> {
    let out = dir.join("playback.rigpose.json");
    let temp = dir.join(format!(".luma-{}.tmp", ProjectId::new()));
    let file = File::create_new(&temp).map_err(|e| e.to_string())?;
    let result = (|| -> Result<()> {
        let mut w = Writer {
            inner: BufWriter::new(file),
            left: 64 << 20,
        };
        serde_json::to_writer(&mut w, stream).map_err(|e| e.to_string())?;
        w.flush()
            .and_then(|()| w.inner.get_ref().sync_all())
            .map_err(|e| e.to_string())?;
        drop(w);
        fs::hard_link(&temp, &out).map_err(|e| e.to_string())
    })();
    let _ = fs::remove_file(temp);
    result?;
    println!(
        "{} clips, {} appearance(s) at {} FPS in {}",
        stream.clips.len(),
        stream.skins.len() + 1,
        stream.fps,
        out.display()
    );
    Ok(())
}

fn main() -> Result<()> {
    if matches!(env::args().nth(1).as_deref(), Some("--help" | "-h")) {
        println!(
            "Usage: {USAGE}\nDefault: first rig, base plus all authored skins, all clips, 30 FPS. Repeat --skin and --clip to select subsets."
        );
        return Ok(());
    }
    let args = Options::parse(env::args().skip(1))?;
    let dir = Path::new(&args.positional[0]);
    let fps = args
        .positional
        .get(1)
        .map_or(Ok(30), |s| s.parse::<i64>().map_err(|_| "Invalid FPS"))?;
    if !(1..=120).contains(&fps) {
        return Err("Expected 1 to 120 FPS".into());
    }
    let p = load_binary(dir)?;
    let rig = if let Some(id) = args.positional.get(2) {
        p.rig(id.parse().map_err(|_| "Invalid rig ID")?)?
    } else {
        p.rigs.first().ok_or("Empty bundle")?
    };
    if rig.clips.is_empty() {
        return Err("Choose a rig with clips".into());
    }
    let fixed = args
        .positional
        .get(3)
        .map(|s| s.parse::<SkinId>().map_err(|_| "Invalid skin ID"))
        .transpose()?;
    // Resolve the full selection before sampling, so a misspelled name cannot
    // spend the geometry budget or hide behind an unrelated evaluation error.
    let variants = if fixed.is_some() || args.base_only {
        Vec::new()
    } else {
        selected(&rig.skins, &args.skins, "skin", |s| {
            (s.id.to_string(), &s.name)
        })?
    };
    let mut compiler = Compiler {
        rig,
        fps,
        clips: selected(&rig.clips, &args.clips, "clip", |c| {
            (c.id.to_string(), &c.name)
        })?,
        samples_left: 16384,
        geometry_left: 2_000_000,
        mask_budget: 64_000_000,
        hit_ids: rig
            .attachments
            .iter()
            .filter(|a| matches!(a.shape, Shape::Hit { .. }))
            .map(|a| a.id)
            .collect(),
    };
    let mut stream = Stream {
        version: 1,
        ticks_per_second: TICKS_PER_SECOND,
        fps,
        manifest_sha256: digest(&read_limited(&dir.join("manifest.json"), 4096)?),
        rig: rig.id,
        skin: fixed,
        skin_name: fixed
            .and_then(|id| rig.skins.iter().find(|v| v.id == id))
            .map(|s| s.name.as_str()),
        bones: rig.bones.iter().map(|b| b.name.as_str()).collect(),
        clips: compiler.bake(fixed)?,
        skins: vec![],
    };
    for skin in variants {
        let clips = compiler
            .bake(Some(skin.id))
            .map_err(|e| format!("Skin {:?}: {e}", skin.name))?;
        stream.skins.push(Variant {
            id: skin.id,
            name: &skin.name,
            clips,
        });
    }
    publish(dir, &stream)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selectors_are_scoped_and_do_not_change_authored_order() {
        let args = Options::parse(
            ["dir", "--clip", "Walk", "--clip", "Idle", "--skin", "Blue"]
                .map(String::from)
                .into_iter(),
        )
        .unwrap();
        let clips = [
            Clip::new("Idle", 120),
            Clip::new("Other", 120),
            Clip::new("Walk", 120),
        ];
        let result =
            selected(&clips, &args.clips, "clip", |c| (c.id.to_string(), &c.name)).unwrap();
        assert_eq!(result, [&clips[0], &clips[2]]);
        assert!(selected(&clips, &args.skins, "clip", |c| (c.id.to_string(), &c.name)).is_err());
        assert!(
            Options::parse(
                ["dir", "--base-only", "--skin", "Blue"]
                    .map(String::from)
                    .into_iter()
            )
            .is_err()
        );
    }
    #[test]
    fn writer_rejects_excess_without_appending() {
        let mut w = Writer {
            inner: vec![],
            left: 3,
        };
        w.write_all(b"ok").unwrap();
        assert!(w.write_all(b"xx").is_err());
        assert_eq!(w.inner, b"ok");
    }
}
