//! MCP only sees non-hidden, ordinary, direct children of one explicit root.
//! On Linux hold the directory open and resolve inputs with openat + NOFOLLOW.
mod cutout;
mod documents;
pub(crate) mod list;
mod recovery;
mod texture;
use crate::motion::{self, MotionFile};
use crate::{
    Guard, Snapshot, err, import_command,
    service::{guard, media, selection},
};
pub(crate) use documents::MAX_DOCUMENTS;
use luma_core::Result;
use luma_document::{Document, blank, demo};
use luma_io::{ExportProfile, export, import_image_bytes, load_bytes, save_with_digest};
use luma_runtime::{MAX_PAGE, digest};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
    },
    thread::{self, JoinHandle},
};
use uuid::Uuid;

const MAX_PROJECT: usize = 336 << 20;
const DENIED: &str =
    "PATH_OUTSIDE_WORKSPACE: expected an ordinary filename directly in the workspace";

// Win32 resolves device names even with extensions. Keep workspace names
// portable and reject NTFS aliases before any filesystem operation.
fn reserved_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "AUX" | "NUL" | "PRN" | "CONIN$" | "CONOUT$"
    ) || stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"))
        .is_some_and(|n| {
            matches!(
                n,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
}
fn ordinary(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    meta.is_file()
}

struct Job {
    handle: Option<JoinHandle<Result<()>>>,
    cancel: Arc<AtomicBool>,
    rendered: Arc<AtomicU32>,
    report: Value,
    disconnected: Arc<AtomicBool>,
}
impl Job {
    fn poll(&mut self, request_cancel: bool) -> Value {
        if self.handle.as_ref().is_some_and(JoinHandle::is_finished) {
            if let Some(handle) = self.handle.take() {
                self.report["recoverable"] = json!(false);
                match handle
                    .join()
                    .unwrap_or_else(|_| Err("Image worker stopped unexpectedly".into()))
                {
                    Ok(()) => self.report["state"] = json!("completed"),
                    Err(msg) if msg == "JOB_CANCELLED" => self.report["state"] = json!("cancelled"),
                    Err(msg) => {
                        self.report["state"] = json!("failed");
                        self.report["message"] = json!(msg)
                    }
                }
            }
        } else if request_cancel && self.handle.is_some() {
            self.cancel.store(true, Ordering::Release);
            self.report["state"] = json!("cancelling");
        }
        self.report["rendered_frames"] = json!(self.rendered.load(Ordering::Relaxed));
        self.report.clone()
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        if !self.cancel.load(Ordering::Acquire) {
            self.disconnected.store(true, Ordering::Release);
        }
        self.cancel.store(true, Ordering::Release);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

pub(crate) struct Workspace {
    pub doc: Option<Document>,
    pub allow_overwrite: bool,
    source: Option<documents::Source>,
    parked: Vec<documents::Parked>,
    job: Option<Job>,
    root: PathBuf,
    #[cfg(target_os = "linux")]
    anchor: File,
}

impl Workspace {
    pub fn new(root: &Path, allow_overwrite: bool) -> Result<Self> {
        let root = root.canonicalize().map_err(err)?;
        if !root.is_dir() || root.parent().is_none() {
            return Err("Choose a workspace directory below the filesystem root".into());
        }
        #[cfg(target_os = "linux")]
        let (root, anchor) = {
            use std::os::fd::AsRawFd;
            let anchor = File::open(root).map_err(err)?;
            let path = PathBuf::from(format!("/proc/self/fd/{}", anchor.as_raw_fd()));
            if !path.is_dir() {
                return Err("Linux workspace requires /proc/self/fd".into());
            }
            (path, anchor)
        };
        Ok(Self {
            doc: None,
            allow_overwrite,
            source: None,
            parked: Vec::new(),
            job: None,
            root,
            #[cfg(target_os = "linux")]
            anchor,
        })
    }

    fn filename(&self, name: &str, extensions: &[&str]) -> Result<PathBuf> {
        if name.is_empty()
            || name.starts_with('.')
            || name.ends_with('.')
            || reserved_name(name)
            || name.contains(['/', '\\', ':'])
            || name.chars().any(char::is_control)
            || name.len() > 240
            || name.trim() != name
            || Path::new(name).file_name() != Some(name.as_ref())
        {
            return Err(DENIED.into());
        }
        let path = self.root.join(name);
        if !extensions.is_empty()
            && !path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| extensions.iter().any(|ext| ext.eq_ignore_ascii_case(e)))
        {
            return Err("Unsupported filename extension".into());
        }
        Ok(path)
    }

    fn output_exists(&self, name: &str) -> Result<bool> {
        // Existing directories, including a publication that completed just
        // before a crash, must remain visible to recovery. Never follow links.
        let path = self.filename(name, &[])?;
        match path.symlink_metadata() {
            Ok(_) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(err(e)),
        }
    }

    fn path(&self, name: &str, extensions: &[&str]) -> Result<PathBuf> {
        let path = self.filename(name, extensions)?;
        if let Ok(meta) = path.symlink_metadata()
            && !ordinary(&meta)
        {
            return Err(DENIED.into());
        }
        Ok(path)
    }

    // Caller has checked self.path or constructed a reserved journal filename.
    fn open_root(&self, name: &str) -> Result<File> {
        #[cfg(target_os = "linux")]
        let file = {
            use rustix::fs::{Mode, OFlags, openat};
            File::from(
                openat(
                    &self.anchor,
                    name,
                    OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::RDONLY | OFlags::CLOEXEC,
                    Mode::empty(),
                )
                .map_err(err)?,
            )
        };
        #[cfg(windows)]
        let file = {
            use std::os::windows::fs::OpenOptionsExt;
            // FILE_FLAG_OPEN_REPARSE_POINT. Validate the opened handle too.
            File::options()
                .read(true)
                .custom_flags(0x0020_0000)
                .open(self.root.join(name))
                .map_err(err)?
        };
        #[cfg(not(any(target_os = "linux", windows)))]
        let file = File::open(self.root.join(name)).map_err(err)?;
        Ok(file)
    }

    fn read(&self, name: &str, max: usize) -> Result<Vec<u8>> {
        self.path(name, &[])?;
        let file = self.open_root(name)?;
        let meta = file.metadata().map_err(err)?;
        if !ordinary(&meta) || meta.len() > max as u64 {
            return Err("Input is not a regular file or exceeds quota".into());
        }
        let mut bytes = vec![];
        file.take(max as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(err)?;
        if bytes.len() > max {
            return Err("Input exceeds quota".into());
        }
        Ok(bytes)
    }

    fn atlas(&self, name: &str) -> Result<luma_io::UnpackedAtlas> {
        self.path(name, &["atlas"])?;
        luma_io::unpack_atlas_bytes(&self.read(name, luma_io::MAX_ATLAS_TEXT)?, |page| {
            self.path(page, &["png"])?;
            import_image_bytes(&self.read(page, MAX_PAGE)?, page)
        })
    }
    fn read_profile(&self, name: &str) -> Result<ExportProfile> {
        self.path(name, &["json"])?;
        if !name.ends_with(".rigexport.json") {
            return Err("Expected .rigexport.json".into());
        }
        let profile = ExportProfile::from_bytes(&self.read(name, luma_io::MAX_PROFILE_BYTES)?)?;
        Self::check_profile(&profile)?;
        Ok(profile)
    }

    fn check_profile(profile: &ExportProfile) -> Result<()> {
        profile.validate()?;
        if profile.media.is_some() && (!(16..=1024).contains(&profile.size) || profile.frames > 256)
        {
            return Err(
                "MCP profile requires 16 to 1024 pixels per side and at most 256 frames".into(),
            );
        }
        Ok(())
    }

    fn active(&mut self, guard: Guard) -> Result<&mut Document> {
        let doc = self.doc.as_mut().ok_or("NO_PROJECT")?;
        guard.check(doc)?;
        Ok(doc)
    }

    pub fn call(&mut self, method: &str, a: &Value) -> Result<Value> {
        let name = a["path"].as_str().unwrap_or_default();
        match method {
            "list_workspace" => self.list_workspace(a),
            "list_projects" => {
                let mut files = vec![];
                for item in fs::read_dir(&self.root).map_err(err)?.take(4096) {
                    let entry = item.map_err(err)?;
                    if entry.file_type().map_err(err)?.is_file()
                        && let Some(n) = entry.file_name().to_str()
                        && self.path(n, &["rigproj"]).is_ok()
                    {
                        files.push(n.to_owned());
                    }
                }
                files.sort();
                Ok(json!({"files":files,"scan_limit":4096}))
            }
            "clean_texture" => self.clean_texture(name, a),
            "unpack_atlas" => {
                let destination = a["destination"].as_str().ok_or("Missing destination")?;
                let output = self.path(destination, &[])?;
                if output.try_exists().map_err(err)? {
                    return Err("OUTPUT_EXISTS".into());
                }
                let atlas = self.atlas(name)?;
                let dry = a["dry_run"] == true;
                if !dry {
                    atlas.publish(&output)?;
                }
                Ok(json!({"path":destination,"dry_run":dry,"atlas":atlas.report()}))
            }
            "import_skeleton_json" => {
                let dry = a["dry_run"] == true;
                if !dry {
                    self.check_new_tab(a)?;
                }
                let path = self.path(name, &["json"])?;
                let title = path
                    .file_stem()
                    .and_then(|n| n.to_str())
                    .ok_or("Invalid source name")?;
                let data = self.read(name, luma_io::MAX_SKELETON_JSON)?;
                let conversion = if let Some(atlas) = a["atlas"].as_str() {
                    self.atlas(atlas)?.convert(&data, title)?
                } else {
                    luma_io::import_skeleton_bytes(&data, title, |key| {
                        let filename = if key.ends_with(".png") {
                            key.to_owned()
                        } else {
                            format!("{key}.png")
                        };
                        self.path(&filename, &["png"])?;
                        import_image_bytes(&self.read(&filename, MAX_PAGE)?, &filename)
                    })?
                };
                let mut result = json!({"dry_run":dry,"conversion":conversion.report});
                if !dry {
                    let doc = Document::new(conversion.project, 0)?;
                    result = self.install(doc, None)?;
                    result["conversion"] = json!(conversion.report);
                    result["dry_run"] = json!(false);
                }
                Ok(result)
            }
            "create_project" | "open_project" => {
                self.check_new_tab(a)?;
                let (doc, source) = if method == "open_project" {
                    self.path(name, &["rigproj"])?;
                    let bytes = self.read(name, MAX_PROJECT)?;
                    let (p, rev) = load_bytes(&bytes)?;
                    (
                        Document::new(p, rev)?,
                        Some((name.to_owned(), digest(&bytes), rev)),
                    )
                } else {
                    let mut p = if a["demo"] == true {
                        demo()
                    } else {
                        blank("Untitled")
                    };
                    if let Some(n) = a["name"].as_str() {
                        p.name = n.to_owned()
                    }
                    (Document::new(p, 0)?, None)
                };
                self.install(doc, source)
            }
            "list_documents" => Ok(self.documents()),
            "switch_document" => self.switch(a),
            "duplicate_project" => self.duplicate(a),
            "retarget_clip" => self.retarget(a),
            "reimport_image" => self.reimport(a),
            "close_project" => self.close(a),
            "save_project" => {
                let path = self.path(name, &["rigproj"])?;
                let overwrite = a["overwrite"] == true;
                let doc = self.doc.as_ref().ok_or("NO_PROJECT")?;
                guard(a)?.check(doc)?;
                let expected = if overwrite {
                    if !self.allow_overwrite {
                        return Err("PERMISSION_DENIED: overwrite is disabled".into());
                    }
                    let Some((old, hash, disk_revision)) = &self.source else {
                        return Err("Save to a new file first".into());
                    };
                    if old != name {
                        return Err(
                            "REVISION_CONFLICT: source changed, save to a new filename".into()
                        );
                    }
                    Some((*disk_revision, hash.as_str()))
                } else {
                    None
                };
                let saved = save_with_digest(&path, doc.project(), doc.revision(), expected)?;
                self.source = Some((name.to_owned(), saved, doc.revision()));
                let doc = self.doc.as_mut().ok_or("NO_PROJECT")?;
                doc.mark_saved();
                Ok(
                    json!({"path":name,"document_id":doc.project().id,"revision":doc.revision(),"dirty":false}),
                )
            }
            "export_pose" | "import_pose" => {
                let path = self.path(name, &["rigpose"])?;
                let doc = self.doc.as_ref().ok_or("NO_PROJECT")?;
                guard(a)?.check(doc)?;
                let sel = selection(a)?;
                let rig = sel.rig(doc.project())?;
                let dry = a["dry_run"] == true;
                let mut report = json!({"path":name,"document_id":doc.project().id,"revision":doc.revision(),"rig":rig.id,"clip":sel.clip(rig)?,"tick":sel.tick,"dry_run":dry});
                if method == "export_pose" {
                    report["bytes"] = json!(motion::export_pose(&path, doc.project(), &sel, dry)?);
                } else {
                    let commands = motion::import_pose(
                        doc.project(),
                        &sel,
                        &self.read(name, luma_io::MAX_MOTION_BYTES)?,
                    )?;
                    let doc = self.doc.as_mut().ok_or("NO_PROJECT")?;
                    doc.apply(doc.revision(), &commands, dry)?;
                    report["revision"] = json!(doc.revision());
                    report["command_count"] = json!(commands.len());
                    if dry {
                        report["first_commands"] = json!(&commands[..commands.len().min(14)]);
                    }
                }
                Ok(report)
            }
            "export_clip" | "save_motion_preset" => {
                let path = self.path(name, &[])?;
                let doc = self.active(guard(a)?)?;
                if method == "export_clip" {
                    motion::export_clip(&path, doc.project(), &selection(a)?)?;
                } else if a.get("options").is_some() {
                    MotionFile::Preset.check(&path)?;
                    let (motion, duration, amplitude, options) = crate::review::recipe_args(a)?;
                    let bytes = luma_document::library::export_recipe(
                        motion, duration, amplitude, options,
                    )?;
                    luma_io::save_motion(&path, &bytes)?;
                } else {
                    motion::export_preset(
                        &path,
                        a["motion"].as_str().ok_or("Missing motion")?,
                        a["duration"]
                            .as_i64()
                            .unwrap_or(luma_core::TICKS_PER_SECOND),
                        a["amplitude"].as_f64().unwrap_or(1.),
                    )?;
                }
                Ok(json!({"path":name,"document_id":doc.project().id,"revision":doc.revision()}))
            }
            "import_clip" | "apply_motion_preset" => {
                let kind = if method == "import_clip" {
                    MotionFile::Clip
                } else {
                    MotionFile::Preset
                };
                let path = self.path(name, &[])?;
                kind.check(&path)?;
                let doc = self.doc.as_ref().ok_or("NO_PROJECT")?;
                guard(a)?.check(doc)?;
                let rig = selection(a)?.rig(doc.project())?;
                let rig_id = rig.id;
                let clip_name = a["name"].as_str().ok_or("Missing clip name")?.to_owned();
                let command =
                    kind.import(rig, &self.read(name, luma_io::MAX_MOTION_BYTES)?, clip_name)?;
                crate::check_embedded_audio(std::slice::from_ref(&command))?;
                let clip_id = match &command {
                    luma_document::Command::AddClip { clip, .. } => clip.id,
                    luma_document::Command::Generate { id, .. } => *id,
                    _ => return Err("Expected a clip creation command".into()),
                };
                let dry = a["dry_run"] == true;
                let doc = self.doc.as_mut().ok_or("NO_PROJECT")?;
                let result = doc.apply(doc.revision(), &[command], dry)?;
                let mut report = json!({"document_id":doc.project().id,"revision":doc.revision(),"dry_run":dry,"rig":rig_id,"clip":clip_id});
                if dry {
                    report["draft"] = json!(result.rig(rig_id)?.clip(clip_id)?);
                }
                Ok(report)
            }
            "import_audio" => {
                let doc = self.doc.as_ref().ok_or("NO_PROJECT")?;
                guard(a)?.check(doc)?;
                let input = crate::audio::CueInput {
                    event: a
                        .get("event")
                        .map(|id| serde_json::from_value(id.clone()).map_err(err))
                        .transpose()?,
                    name: a["name"].as_str().map(str::to_owned),
                    tick: a["tick"].as_i64(),
                    gain: a["gain"].as_f64(),
                    balance: a["balance"].as_f64(),
                };
                let edit = input.plan(doc.project(), &selection(a)?, || {
                    let path = self.path(name, &["wav", "mp3", "ogg"])?;
                    let format = path
                        .extension()
                        .and_then(|s| s.to_str())
                        .ok_or("Missing audio extension")?;
                    luma_io::audio::import_bytes(
                        self.read(name, luma_io::audio::MAX_INPUT_BYTES)?,
                        format,
                    )
                })?;
                let dry = a["dry_run"] == true;
                let mut report = json!({"document_id":doc.project().id,"dry_run":dry,"rig":edit.rig,"clip":edit.clip,"event":edit.event});
                let command = edit.command();
                let doc = self.doc.as_mut().ok_or("NO_PROJECT")?;
                doc.apply(doc.revision(), &[command], dry)?;
                report["revision"] = json!(doc.revision());
                Ok(report)
            }
            "import_cutout" => self.import_cutout(name, a),
            "import_layered_art" => {
                let doc = self.doc.as_ref().ok_or("NO_PROJECT")?;
                guard(a)?.check(doc)?;
                self.path(name, &["psd"])?;
                let (rig, bone) = crate::import_target(
                    doc.project(),
                    selection(a)?.rig,
                    serde_json::from_value(a["bone"].clone()).map_err(err)?,
                )?;
                let art = luma_io::import_psd_bytes(&self.read(name, luma_io::MAX_PSD_BYTES)?)?;
                let count = art.layers.len();
                let (commands, warnings) = crate::import_layers(rig, bone, art)?;
                let dry = a["dry_run"] == true;
                let doc = self.doc.as_mut().ok_or("NO_PROJECT")?;
                doc.apply(doc.revision(), &commands, dry)?;
                let layers = commands
                    .iter()
                    .filter_map(|c| {
                        if let luma_document::Command::Import {
                            asset,
                            slot,
                            attachment,
                            ..
                        } = c
                        {
                            Some(json!({"asset":asset.id,"slot":slot,"attachment":attachment}))
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>();
                Ok(
                    json!({"document_id":doc.project().id,"revision":doc.revision(),"dry_run":dry,"layers":layers,"layer_count":count,"warnings":warnings}),
                )
            }
            "import_image" => {
                let doc = self.doc.as_mut().ok_or("NO_PROJECT")?;
                guard(a)?.check(doc)?;
                self.path(name, &["png", "jpeg", "jpg"])?;
                let asset = import_image_bytes(&self.read(name, MAX_PAGE)?, name)?;
                let bone = a
                    .get("bone")
                    .map(|v| serde_json::from_value(v.clone()))
                    .transpose()
                    .map_err(err)?;
                let doc = self.doc.as_mut().ok_or("NO_PROJECT")?;
                let command = import_command(doc.project(), asset, selection(a)?.rig, bone)?;
                let dry = a["dry_run"] == true;
                doc.apply(doc.revision(), std::slice::from_ref(&command), dry)?;
                Ok(
                    json!({"import":command,"dry_run":dry,"document_id":doc.project().id,"revision":doc.revision()}),
                )
            }
            "read_export_profile" => Ok(json!({"path":name,"profile":self.read_profile(name)?})),
            "save_export_profile" => {
                let path = self.path(name, &["json"])?;
                let doc = self.active(guard(a)?)?;
                let profile = profile_arguments(a)?;
                luma_io::save_profile(&path, &profile)?;
                Ok(
                    json!({"path":name,"revision":doc.revision(),"document_id":doc.project().id,"profile":profile}),
                )
            }
            "export_runtime" | "export_images" | "export_with_profile" | "validate_export" => {
                if self.output_exists(name)? {
                    return Err("OUTPUT_EXISTS".into());
                }
                let path = self.path(name, &[])?;
                let doc = self.active(guard(a)?)?;
                if method == "export_runtime" {
                    export(&path, doc.project())?;
                    luma_runtime::load(&path)?.validate()?;
                    luma_runtime::load_binary(&path)?.validate()?;
                    return Ok(
                        json!({"path":name,"document_id":doc.project().id,"revision":doc.revision(),"verified":true}),
                    );
                }
                let snapshot = Snapshot::read(doc);
                let profile = if matches!(method, "export_with_profile" | "validate_export") {
                    self.read_profile(a["profile"].as_str().ok_or("Missing profile")?)?
                } else {
                    profile_arguments(a)?
                };
                if method == "validate_export" {
                    if a["recoverable"] == true {
                        self.verified_source(&snapshot)?;
                    }
                    snapshot.project.validate()?;
                    let mut result = json!({"document_id":snapshot.project.id,"revision":snapshot.revision,"path":name,
                        "valid":true,"profile":profile});
                    if profile.media.is_some() {
                        let (rig, clip) = profile.selection(&snapshot.project)?;
                        result["rig"] = json!(rig.id);
                        result["clip"] = json!(clip);
                    } else {
                        let p = profile.runtime_project(&snapshot.project)?;
                        result["assets"] = json!(p.assets.len());
                        result["rigs"] = json!(p.rigs.len());
                    }
                    return Ok(result);
                }
                self.start_job(a, path, snapshot, profile, None)
            }
            "job_get" | "job_cancel" => self.job_status(a, method == "job_cancel"),
            "list_jobs" => self.list_jobs(),
            "recover_job" => self.recover_job(a),
            _ => Err("UNKNOWN_TOOL".into()),
        }
    }

    fn check_idle(&mut self) -> Result<()> {
        if let Some(job) = &mut self.job {
            job.poll(false);
            if job.handle.is_some() {
                return Err("A job is still running".into());
            }
        }
        Ok(())
    }

    fn start_job(
        &mut self,
        a: &Value,
        path: PathBuf,
        snapshot: Snapshot,
        profile: ExportProfile,
        resume: Option<(Uuid, recovery::Journal)>,
    ) -> Result<Value> {
        self.check_idle()?;
        Self::check_profile(&profile)?;
        if profile.media.is_some() {
            profile.selection(&snapshot.project)?;
        }
        let recovered = resume.is_some();
        let (job_id, journal) = if let Some((id, journal)) = resume {
            (id, Some(journal))
        } else {
            let id = Uuid::new_v4();
            let journal = if a["recoverable"] == true {
                Some(self.create_journal(
                    id,
                    a["path"].as_str().ok_or("Missing output path")?,
                    &snapshot,
                    &profile,
                )?)
            } else {
                None
            };
            (id, journal)
        };
        let disconnected = Arc::new(AtomicBool::new(false));
        let preserve = disconnected.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker = cancel.clone();
        let rendered = Arc::new(AtomicU32::new(0));
        let counter = rendered.clone();
        let frames = if profile.media.is_some() {
            profile.frames
        } else {
            0
        };
        let report = json!({"job_id":job_id,"recoverable":journal.is_some(),"recovered":recovered,"state":"running","path":a["path"],
            "document_id":snapshot.project.id,"revision":snapshot.revision,"frames":frames,"rendered_frames":0,"size":profile.size,"format":profile.media,"profile_name":profile.name});
        let handle = thread::Builder::new()
            .name("luma-images".into())
            .spawn(move || {
                let result = luma_io::export_profile_tracked(
                    &path,
                    &snapshot.project,
                    &profile,
                    &worker,
                    &counter,
                );
                if let Some(journal) = journal
                    && !(result.as_ref().err().map(String::as_str) == Some("JOB_CANCELLED")
                        && preserve.load(Ordering::Acquire))
                {
                    let _ = journal.clear();
                }
                result
            })
            .map_err(err)?;
        self.job = Some(Job {
            handle: Some(handle),
            cancel,
            rendered,
            disconnected,
            report: report.clone(),
        });
        Ok(report)
    }
}

fn profile_arguments(a: &Value) -> Result<ExportProfile> {
    let kind = a["format"].as_str().ok_or("Missing output format")?;
    let mut p = if kind == "runtime" {
        ExportProfile::runtime(None)
    } else {
        ExportProfile::images(
            media(kind)?,
            a["frames"].as_u64().unwrap_or(12) as u32,
            a["size"].as_u64().unwrap_or(256) as u32,
        )
    };
    let sel = selection(a)?;
    p.rig = sel.rig;
    p.clip = sel.clip;
    p.skin = sel.skin;
    if let Some(name) = a["name"].as_str() {
        p.name = name.into();
    }
    p.start_tick = a["start_tick"].as_i64().unwrap_or(0);
    p.end_tick = a["end_tick"].as_i64();
    p.include_last = a["include_last"] == true;
    p.preroll_cycles = a["preroll_cycles"].as_u64().unwrap_or(0) as u8;
    p.audio = a["audio"] == true;
    p.jpeg_quality = a["jpeg_quality"].as_u64().unwrap_or(95) as u8;
    p.loops = a["loops"].as_u64().unwrap_or(0) as u16;
    p.supersample = a["supersample"].as_u64().unwrap_or(1) as u8;
    p.background = a["background"]
        .as_str()
        .map(crate::service::background)
        .transpose()?;
    p.page_size = a["page_size"].as_u64().map(|n| n as u32);
    p.padding = a["padding"].as_u64().unwrap_or(1) as u32;
    p.extrusion = a["extrusion"].as_u64().unwrap_or(1) as u32;
    p.trim = a["trim"].as_bool().unwrap_or(true);
    p.rotate = a["rotate"].as_bool().unwrap_or(true);
    p.aliases = a["aliases"].as_bool().unwrap_or(true);
    p.validate()?;
    Ok(p)
}

#[cfg(test)]
mod names {
    #[test]
    fn devices_and_aliases_cannot_be_project_names() {
        for v in [
            "con.rigproj",
            "LPT1.png",
            "Com¹.jpg",
            "PRN .png",
            "nul.foo.json",
            "aux",
        ] {
            assert!(super::reserved_name(v));
        }
        for v in ["control.png", "com10.png", "prnt.png"] {
            assert!(!super::reserved_name(v))
        }
    }
}
