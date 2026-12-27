use crate::motion::{self, MotionFile};
use crate::{MAX_REQUEST, Selection, Snapshot, err, import_command};
use luma_core::{Result, TICKS_PER_SECOND};
use luma_document::{Command, Document, blank, demo};
use luma_io::{ExportProfile, export, import_image, load, save, save_png};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env,
    fs::File,
    io::{self, Read, Write},
    path::Path,
    str::FromStr,
};

const HELP: &str = r#"Luma headless tools

luma-cli new FILE.rigproj [--name NAME]
luma-cli demo FILE.rigproj
luma-cli inspect FILE.rigproj [--summary]
luma-cli validate FILE.rigproj
luma-cli migrate FILE.rigproj NEW.rigproj (--dry-run | --create)
luma-cli import FILE.rigproj IMAGE [--rig UUID] [--bone UUID] EDIT
luma-cli import FILE.rigproj SOUND.wav|mp3|ogg [--rig UUID] [--clip UUID]
    (--name NAME --ticks N | --event UUID) [--gain N] [--balance N] EDIT
luma-cli import FILE.rigproj MOTION.rigclip|PRESET.rigpreset.json --name NAME [--rig UUID] EDIT
luma-cli export-pose FILE.rigproj POSE.rigpose [--rig UUID] [--clip UUID | --setup] [--ticks N] [--dry-run]
luma-cli import FILE.rigproj POSE.rigpose --ticks N [--rig UUID] [--clip UUID] EDIT
luma-cli export-clip FILE.rigproj MOTION.rigclip [--rig UUID] [--clip UUID]
luma-cli export-preset PRESET.rigpreset.json --motion TYPE [--duration TICKS] [--amplitude N]
luma-cli apply FILE.rigproj COMMANDS.json EDIT
luma-cli sample FILE.rigproj VIEW [--ticks N] [--setup] [--preroll-cycles N]
luma-cli render FILE.rigproj FRAME.png VIEW [--ticks N] [--setup] [--size N]
luma-cli sheet FILE.rigproj SHEET.png VIEW [--frames N] [--size N]
luma-cli frames FILE.rigproj NEW_DIR VIEW [--frames N] [--size N] [--format MEDIA] [--preroll-cycles N]
luma-cli profile PRESET.rigexport.json --format runtime|MEDIA VIEW [--name NAME]
    [--size N] [--frames N] [--start N] [--end N] [--include-last] [--quality N] [--audio]
    [--supersample 1|2|4] [--preroll-cycles N] [--loops N] [--background RRGGBBAA]
    [--page-size N] [--padding N] [--extrusion N] [--no-trim] [--no-rotate] [--no-aliases]
luma-cli export FILE.rigproj NEW_DIR [--profile PRESET.rigexport.json]
luma-cli batch PRESET.rigexport.json NEW_DIR FILE.rigproj [FILE.rigproj ...]
luma-cli convert EXPORTED.json NEW.rigproj [--images DIRECTORY | --atlas PAGE.atlas] (--dry-run | --create)
luma-cli unpack PAGE.atlas NEW_DIR (--dry-run | --create)
luma-cli verify PACKAGE_DIR

MEDIA  png|jpeg|gif|sheet|apng|packed|psd|mov|avi
VIEW   [--rig UUID] [--clip UUID] [--skin UUID]   Defaults to first rig and clip, base skin.
EDIT   [--expected-revision N] (--dry-run | --overwrite)
A dry run returns the proposed project without writing. 120000 ticks per second.
All export destinations must be new. Output is JSON. Run luma-mcp --help for MCP."#;

#[derive(Default)]
struct Options(BTreeMap<String, Option<String>>);
impl Options {
    fn parse(args: impl Iterator<Item = String>) -> Result<Self> {
        let mut options = BTreeMap::new();
        let mut args = args.peekable();
        while let Some(key) = args.next() {
            if !key.starts_with("--") {
                return Err(format!("Unexpected argument {key}"));
            }
            let val = args.next_if(|v| !v.starts_with("--"));
            if options.insert(key.clone(), val).is_some() {
                return Err(format!("Repeated {key}"));
            }
        }
        Ok(Self(options))
    }
    fn get<T: FromStr>(&mut self, key: &str) -> Result<Option<T>> {
        self.0
            .remove(key)
            .map(|v| {
                v.and_then(|v| v.parse().ok())
                    .ok_or_else(|| format!("Invalid value for {key}"))
            })
            .transpose()
    }
    fn flag(&mut self, key: &str) -> Result<bool> {
        match self.0.remove(key) {
            None => Ok(false),
            Some(None) => Ok(true),
            Some(Some(_)) => Err(format!("{key} expects no value")),
        }
    }
    fn finish(self) -> Result<()> {
        if let Some(k) = self.0.keys().next() {
            Err(format!("Unexpected option {k}"))
        } else {
            Ok(())
        }
    }
}

fn output(value: impl std::fmt::Display) -> Result<()> {
    let mut stream = io::stdout().lock();
    match writeln!(stream, "{value}").and_then(|()| stream.flush()) {
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        res => res.map_err(err),
    }
}

pub fn run() -> Result<()> {
    let mut args = env::args().skip(1);
    let action = args.next().unwrap_or_else(|| "--help".to_owned());
    if matches!(action.as_str(), "--help" | "help" | "-h") {
        return output(HELP);
    }
    if action == "--version" {
        return output(crate::VERSION);
    }
    let path = args
        .next()
        .ok_or_else(|| "Missing project or package path".to_owned())?;
    if action == "batch" {
        let profile = luma_io::load_profile(Path::new(&path))?;
        let dest = args.next().ok_or("Missing batch output directory")?;
        let files = args.map(std::path::PathBuf::from).collect::<Vec<_>>();
        luma_io::export_batch(Path::new(&dest), &files, &profile, &false.into())?;
        return output(json!({"path":dest,"count":files.len(),"profile":profile.name}));
    }
    let extra = if matches!(
        action.as_str(),
        "convert"
            | "migrate"
            | "unpack"
            | "import"
            | "apply"
            | "render"
            | "sheet"
            | "export"
            | "frames"
            | "export-clip"
            | "export-pose"
    ) {
        args.next()
            .filter(|s| !s.starts_with("--"))
            .ok_or_else(|| "Missing input or output path".to_owned())?
    } else {
        String::new()
    };
    let result = execute(
        &action,
        Path::new(&path),
        Path::new(&extra),
        Options::parse(args)?,
    )?;
    output(result)
}

fn execute(action: &str, path: &Path, extra: &Path, mut args: Options) -> Result<Value> {
    match action {
        "new" | "demo" => {
            let p = if action == "new" {
                blank(
                    &args
                        .get::<String>("--name")?
                        .unwrap_or_else(|| "Untitled".into()),
                )
            } else {
                demo()
            };
            args.finish()?;
            save(path, &p, 0, false)?;
            return Ok(json!({"path":path,"revision":0,"document_id":p.id}));
        }
        "convert" | "unpack" | "migrate" => {
            let dry = args.flag("--dry-run")?;
            if dry == args.flag("--create")? {
                return Err("Choose exactly one of --dry-run or --create".into());
            }
            if action == "migrate" {
                args.finish()?;
                let report = luma_io::migrate(path, extra, dry)?;
                return Ok(json!({"dry_run":dry,"path":extra,"migration":report}));
            }
            if action == "unpack" {
                args.finish()?;
                let atlas = luma_io::unpack_atlas(path)?;
                if !dry {
                    atlas.publish(extra)?;
                }
                return Ok(json!({"dry_run":dry,"path":extra,"atlas":atlas.report()}));
            }
            let atlas = args.get::<String>("--atlas")?;
            let images = args.get::<String>("--images")?;
            if images.is_some() && atlas.is_some() {
                return Err("Choose --atlas or --images".into());
            }
            args.finish()?;
            if extra.extension().is_none_or(|v| v != "rigproj") {
                return Err("Choose an output .rigproj".into());
            }
            let result = if let Some(atlas) = atlas {
                if path.extension().is_none_or(|ext| ext != "json") {
                    return Err("Expected exported JSON".into());
                }
                let bytes = luma_runtime::read_limited(path, luma_io::MAX_SKELETON_JSON)?;
                let title = path
                    .file_stem()
                    .and_then(|n| n.to_str())
                    .ok_or("Invalid filename")?;
                luma_io::unpack_atlas(Path::new(&atlas))?.convert(&bytes, title)?
            } else {
                let images = images
                    .map(std::path::PathBuf::from)
                    .unwrap_or_else(|| path.parent().unwrap_or(Path::new(".")).to_owned());
                luma_io::import_skeleton(path, &images)?
            };
            if !dry {
                save(extra, &result.project, 0, false)?;
            }
            return Ok(json!({"dry_run":dry,"conversion":result.report,"path":extra}));
        }
        "profile" => {
            let kind = args.get::<String>("--format")?.ok_or("Missing --format")?;
            let mut profile = if kind == "runtime" {
                ExportProfile::runtime(None)
            } else {
                ExportProfile::images(
                    crate::service::media(&kind)?,
                    args.get("--frames")?.unwrap_or(12),
                    args.get("--size")?.unwrap_or(256),
                )
            };
            profile.name = args.get("--name")?.unwrap_or(profile.name);
            profile.rig = args.get("--rig")?;
            profile.clip = args.get("--clip")?;
            profile.skin = args.get("--skin")?;
            if profile.media.is_some() {
                profile.preroll_cycles = args.get("--preroll-cycles")?.unwrap_or(0);
                profile.start_tick = args.get("--start")?.unwrap_or(0);
                profile.end_tick = args.get("--end")?;
                profile.include_last = args.flag("--include-last")?;
                profile.jpeg_quality = args.get("--quality")?.unwrap_or(95);
                profile.supersample = args.get("--supersample")?.unwrap_or(1);
                profile.loops = args.get("--loops")?.unwrap_or(0);
                if let Some(color) = args.get::<String>("--background")? {
                    profile.background = Some(crate::service::background(&color)?);
                }
            }
            profile.audio = args.flag("--audio")?;
            profile.page_size = args.get("--page-size")?;
            profile.padding = args.get("--padding")?.unwrap_or(1);
            profile.extrusion = args.get("--extrusion")?.unwrap_or(1);
            profile.trim = !args.flag("--no-trim")?;
            profile.rotate = !args.flag("--no-rotate")?;
            profile.aliases = !args.flag("--no-aliases")?;
            args.finish()?;
            luma_io::save_profile(path, &profile)?;
            return Ok(json!({"path":path,"profile":profile}));
        }
        "export-preset" => {
            let recipe = args.get::<String>("--motion")?.ok_or("Missing --motion")?;
            let duration = args.get("--duration")?.unwrap_or(TICKS_PER_SECOND);
            let amplitude = args.get("--amplitude")?.unwrap_or(1.);
            args.finish()?;
            motion::export_preset(path, &recipe, duration, amplitude)?;
            return Ok(
                json!({"path":path,"motion":recipe,"duration":duration,"amplitude":amplitude}),
            );
        }
        "verify" => {
            args.finish()?;
            let p = luma_runtime::load(path)?;
            p.validate()?;
            if p != luma_runtime::load_binary(path)? {
                return Err("Runtime JSON and binary differ".into());
            }
            return Ok(json!({"valid":true,"rigs":p.rigs.len(),"assets":p.assets.len()}));
        }
        "export-pose" | "export-clip" | "inspect" | "validate" | "apply" | "import" | "export"
        | "sample" | "render" | "sheet" | "frames" => (),
        _ => return Err(format!("Unknown operation {action}. See luma-cli --help")),
    }
    // Serialize cooperating CLI writers for the complete read/modify/save operation.
    let _lock = if matches!(action, "import" | "apply") {
        let file = File::open(path).map_err(err)?;
        file.try_lock().map_err(|_| "DOCUMENT_LOCKED".to_owned())?;
        Some(file)
    } else {
        None
    };
    let (project, revision) = load(path)?;
    let mut doc = Document::new(project, revision)?;
    let p = doc.project();
    match action {
        "inspect" => {
            let summary = args.flag("--summary")?;
            args.finish()?;
            Ok(if summary {
                Snapshot::read(&doc).summary()
            } else {
                json!({"project":p,"revision":revision})
            })
        }
        "validate" => {
            args.finish()?;
            p.validate()?;
            Ok(json!({"valid":true,"revision":revision,"document_id":p.id}))
        }
        "export-pose" => {
            let sel = Selection {
                rig: args.get("--rig")?,
                clip: args.get("--clip")?,
                tick: args.get("--ticks")?.unwrap_or(0),
                setup: args.flag("--setup")?,
                ..Default::default()
            };
            let dry = args.flag("--dry-run")?;
            args.finish()?;
            let bytes = motion::export_pose(extra, p, &sel, dry)?;
            Ok(json!({"revision":revision,"path":extra,"dry_run":dry,"bytes":bytes}))
        }
        "export-clip" => {
            let sel = Selection {
                rig: args.get("--rig")?,
                clip: args.get("--clip")?,
                ..Default::default()
            };
            args.finish()?;
            motion::export_clip(extra, p, &sel)?;
            Ok(json!({"revision":revision,"path":extra}))
        }
        "apply" | "import" => {
            let expected = args.get("--expected-revision")?.unwrap_or(revision);
            let dry = args.flag("--dry-run")?;
            if args.flag("--overwrite")? == dry {
                return Err("Specify exactly one of --overwrite or --dry-run".into());
            }
            if expected != revision {
                return Err(format!(
                    "REVISION_CONFLICT: expected {expected}, current {revision}"
                ));
            }
            let mut warnings = Vec::new();
            let commands = if action == "import" {
                let rig = args.get("--rig")?;
                if extra
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("rigpose"))
                {
                    let sel = Selection {
                        rig,
                        clip: args.get("--clip")?,
                        tick: args
                            .get("--ticks")?
                            .ok_or("Pose import requires destination --ticks")?,
                        ..Default::default()
                    };
                    motion::import_pose(p, &sel, &luma_io::read_motion(extra)?)?
                } else if extra.extension().is_some_and(|e| {
                    ["wav", "mp3", "ogg"]
                        .iter()
                        .any(|v| e.eq_ignore_ascii_case(v))
                }) {
                    let sel = Selection {
                        rig,
                        clip: args.get("--clip")?,
                        ..Default::default()
                    };
                    let input = crate::audio::CueInput {
                        event: args.get("--event")?,
                        name: args.get("--name")?,
                        tick: args.get("--ticks")?,
                        gain: args.get("--gain")?,
                        balance: args.get("--balance")?,
                    };
                    vec![
                        input
                            .plan(p, &sel, || luma_io::audio::import(extra))?
                            .command(),
                    ]
                } else if let Some(kind) = MotionFile::detect(extra) {
                    let name = args
                        .get::<String>("--name")?
                        .ok_or("Motion import requires --name")?;
                    let sel = Selection {
                        rig,
                        ..Default::default()
                    };
                    let bytes = luma_io::read_motion(extra)?;
                    vec![kind.import(sel.rig(p)?, &bytes, name)?]
                } else if extra
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("psd"))
                {
                    let (rig, bone) = crate::import_target(p, rig, args.get("--bone")?)?;
                    let (commands, details) =
                        crate::import_layers(rig, bone, luma_io::import_psd(extra)?)?;
                    warnings = details;
                    commands
                } else {
                    vec![import_command(
                        p,
                        import_image(extra)?,
                        rig,
                        args.get("--bone")?,
                    )?]
                }
            } else {
                let mut data = Vec::new();
                File::open(extra)
                    .map_err(err)?
                    .take(MAX_REQUEST + 1)
                    .read_to_end(&mut data)
                    .map_err(err)?;
                if data.len() as u64 > MAX_REQUEST {
                    return Err("Batch exceeds 2 MiB".into());
                }
                serde_json::from_slice::<Vec<Command>>(&data).map_err(err)?
            };
            args.finish()?;
            crate::check_embedded_audio(&commands)?;
            let original = doc.project().clone();
            let result = doc.apply(expected, &commands, dry)?;
            if !dry {
                luma_io::save_checked_snapshot(path, &result, doc.revision(), revision, &original)?;
            }
            Ok(
                json!({"base_revision":revision,"revision":doc.revision(),"project":result,"dry_run":dry,"warnings":warnings}),
            )
        }
        "export" => {
            let profile = args.get::<String>("--profile")?;
            args.finish()?;
            if let Some(file) = profile {
                let profile = luma_io::load_profile(Path::new(&file))?;
                luma_io::export_profile(extra, p, &profile, &false.into())?;
                return Ok(
                    json!({"revision":revision,"path":extra,"profile":profile.name,"format":profile.media}),
                );
            }
            export(extra, p)?;
            luma_runtime::load(extra)?.validate()?;
            Ok(json!({"revision":revision,"path":extra,"verified":true}))
        }
        _ => {
            let mut sel = Selection {
                rig: args.get("--rig")?,
                clip: args.get("--clip")?,
                skin: args.get("--skin")?,
                ..Default::default()
            };
            if matches!(action, "sample" | "render") {
                sel.tick = args.get("--ticks")?.unwrap_or(0);
                sel.setup = args.flag("--setup")?;
                if sel.tick < 0 {
                    return Err("--ticks must be nonnegative".into());
                }
            }
            if action == "sample" {
                let preroll = args.get("--preroll-cycles")?.unwrap_or(0);
                args.finish()?;
                let r = sel.rig(p)?;
                let pose = match sel.clip(r)? {
                    Some(clip) => r.sample_preroll(clip, sel.tick, sel.skin, preroll)?,
                    None if preroll == 0 => r.sample(None, sel.tick, sel.skin)?,
                    None => return Err("Physics preroll requires an animation".into()),
                };
                return Ok(
                    json!({"pose":pose,"tick":sel.tick,"ticks_per_second":TICKS_PER_SECOND,"revision":revision}),
                );
            }
            let size = args
                .get("--size")?
                .unwrap_or(if action == "sheet" { 192 } else { 512 });
            let frames = if action == "render" {
                1
            } else {
                args.get("--frames")?.unwrap_or(8)
            };
            if size == 0 || size > 4096 || frames == 0 || frames > 1024 {
                return Err("Invalid size or frame count".into());
            }
            if action == "frames" {
                let format = crate::service::media(
                    &args
                        .get::<String>("--format")?
                        .unwrap_or_else(|| "png".into()),
                )?;
                let preroll_cycles = args.get("--preroll-cycles")?.unwrap_or(0);
                args.finish()?;
                let r = sel.rig(p)?;
                let profile = ExportProfile {
                    rig: Some(r.id),
                    clip: Some(sel.animation(r)?),
                    skin: sel.skin,
                    preroll_cycles,
                    ..ExportProfile::images(format, frames, size)
                };
                luma_io::export_profile(extra, p, &profile, &false.into())?;
            } else {
                args.finish()?;
                let pixels = if action == "sheet" {
                    sel.contact(p, size, frames)?
                } else {
                    sel.frame(p, size)?.0
                };
                save_png(extra, &pixels)?;
            }
            Ok(json!({"revision":revision,"path":extra,"frames":frames}))
        }
    }
}
