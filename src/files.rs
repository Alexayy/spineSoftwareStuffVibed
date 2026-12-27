pub(crate) mod art;
use crate::{Shared, session::Request, window};
use gtk::{ApplicationWindow, gio, glib, prelude::*};
use luma_core::*;
use luma_document::{Command, blank, demo, library};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

pub fn data_dir() -> PathBuf {
    glib::user_data_dir().join("luma-studio")
}
pub fn recovery_dir() -> PathBuf {
    data_dir().join("recovery")
}

pub fn request(win: &ApplicationWindow, state: &Shared, req: Request) {
    use Request::*;
    if let Assets(id) = req {
        crate::sources::library::open(win, state, id);
        return;
    }
    if matches!(req, Import | ImportFolder) {
        art::choose(win, state, req == ImportFolder);
        return;
    }
    if let RefreshAsset(id) = req {
        let source = state.borrow().sources.get(&id).map(|v| v.path.clone());
        if let Some(path) = source {
            dispatch(win, state, req, path)
        }
        return;
    }
    if req == Preview {
        if let Some(app) = win.application() {
            crate::preview::open(&app, state)
        }
        return;
    }
    if req == Publish {
        if !state.borrow().staged.is_empty() {
            state.borrow_mut().status = "Insert keys with K or discard unkeyed edits first".into();
            return;
        }
        crate::publishing::open(win, state);
        return;
    }
    if matches!(req, New | Demo) {
        let p = if req == New {
            blank("Untitled")
        } else {
            demo()
        };
        if let Err(e) = window(&win.application().unwrap(), p, 0, None, None) {
            state.borrow_mut().status = e
        }
        return;
    }
    if matches!(req, LoadPose | SavePose | SaveSelection | Frame) {
        let mut s = state.borrow_mut();
        s.playing = false;
        s.refresh();
    }
    if req == Save
        && let Some(path) = state.borrow().file.clone()
    {
        let s = state.clone();
        let w = win.clone();
        glib::idle_add_local_once(move || dispatch(&w, &s, req, path));
        return;
    }
    let dialog = gtk::FileDialog::new();
    let (title, filename) = match req {
        Open => ("Open a project in a new window", ""),
        SaveSelection => ("Save selected bones to a pose", "selection.rigpose"),
        SavePose => ("Save the current bone pose", "pose.rigpose"),
        LoadPose => ("Key a .rigpose in the current clip", ""),
        LoadMotion => ("Load .rigclip or .rigpreset.json as a new clip", ""),
        SaveClip => ("Save bone animation and events", "animation.rigclip"),
        SavePreset(..) => ("Save template settings", "motion.rigpreset.json"),
        Recover => ("Open a recovery snapshot as a copy", ""),
        LinkAsset(_) => ("Replace artwork and watch local PNG or JPEG", ""),
        ImportAudio(_) => ("Link WAV, MP3 or OGG to an animation event", ""),

        SaveCopy => ("Save a copy without switching projects", "copy.rigproj"),
        Save | SaveAs => ("Save a new project", "untitled.rigproj"),
        Frame => ("Save the current pose", "pose.png"),
        Export => ("Choose a new package directory name", "runtime"),
        Sheet => ("Choose a new sheet directory name", "frames"),
        _ => return,
    };
    dialog.set_title(title);
    if req == Recover {
        let _ = std::fs::create_dir_all(recovery_dir());
        dialog.set_initial_folder(Some(&gio::File::for_path(recovery_dir())));
    }
    let w = win.clone();
    let shared = state.clone();
    let callback = move |result: std::result::Result<gio::File, glib::Error>| {
        if let Ok(file) = result
            && let Some(path) = file.path()
        {
            dispatch(&w, &shared, req, path)
        }
    };
    if filename.is_empty() {
        dialog.open(Some(win), gio::Cancellable::NONE, callback)
    } else {
        dialog.set_initial_name(Some(filename));
        dialog.save(Some(win), gio::Cancellable::NONE, callback)
    }
}

enum Outcome {
    Loaded(Project, u64),
    Saved(Project),
    Sound(Vec<Command>, KeyId),
    Pose(Vec<Command>),
    Motion(Command, ClipId),
    Replaced(Asset, String, crate::sources::Stamp),
    Published,
}
pub fn dispatch(win: &ApplicationWindow, state: &Shared, req: Request, mut path: PathBuf) {
    if matches!(req, Request::Import | Request::ImportFolder) {
        art::start(win, state, vec![path]);
        return;
    }
    let mut s = state.borrow_mut();
    if s.job.is_some() {
        s.status = "Finish the active file operation first".into();
        return;
    }
    if !s.staged.is_empty()
        && matches!(
            req,
            Request::Save
                | Request::SaveAs
                | Request::SaveCopy
                | Request::Export
                | Request::Sheet
                | Request::SaveClip
                | Request::LoadPose
                | Request::ImportAudio(_)
                | Request::LoadMotion
        )
    {
        s.status = "Insert keys with K or discard the unkeyed pose with Escape first".into();
        return;
    }
    if matches!(
        req,
        Request::Import | Request::LinkAsset(_) | Request::RefreshAsset(_)
    ) && s.clip.is_some()
    {
        s.status = "Switch to Setup before attaching artwork".into();
        return;
    }
    if matches!(req, Request::Save | Request::SaveAs | Request::SaveCopy)
        && path.extension().is_none()
    {
        path.set_extension("rigproj");
    }
    if matches!(req, Request::Save | Request::SaveAs | Request::SaveCopy)
        && path.extension().is_none_or(|e| e != "rigproj")
    {
        s.status = "Use the .rigproj extension for authoring projects".into();
        return;
    }
    let rev = s.doc.revision();
    let disk = s.disk_revision;
    let selection = (req == Request::SaveSelection).then(|| crate::poses::selection(&s));
    let mix = s.library.mix;
    let p = if matches!(req, Request::SavePose | Request::SaveSelection) {
        s.source()
    } else {
        s.doc.project()
    }
    .clone();
    let tick = s.tick;
    let rig = s.rig;
    let clip = s.clip;
    let skin = s.skin;
    let pose = if req == Request::Frame {
        Some(s.pose(s.tick))
    } else {
        None
    };
    let expected =
        (req == Request::Save && s.file.as_ref() == Some(&path)).then(|| s.doc.saved().clone());
    let cancel = Arc::new(AtomicBool::new(false));
    s.job = Some(cancel.clone());
    s.refresh();
    s.status = format!("Working on revision {rev}…");
    drop(s);
    let dest = path.clone();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        use Request::*;
        let result = (|| -> Result<Outcome> {
            match req {
                Open | Recover => {
                    let (p, v) = luma_io::load(&dest)?;
                    return Ok(Outcome::Loaded(p, v));
                }
                Save | SaveAs | SaveCopy => {
                    if let Some(snapshot) = expected.as_ref() {
                        luma_io::save_checked_snapshot(&dest, &p, rev, disk, snapshot)?
                    } else {
                        luma_io::save(&dest, &p, rev, false)?
                    }
                    return Ok(Outcome::Saved(p));
                }
                LinkAsset(id) | RefreshAsset(id) => {
                    let (mut asset, stamp) = art::read_image(&dest)?;
                    let old = p
                        .assets
                        .iter()
                        .find(|a| a.id == id)
                        .ok_or("Missing asset")?;
                    asset.id = id;
                    asset.name = old.name.clone();
                    let msg = format!(
                        "Artwork refreshed at {} × {}. Attachment dimensions and UVs preserved.",
                        asset.width, asset.height
                    );
                    if cancel.load(Ordering::Relaxed) {
                        return Err("Reload cancelled".into());
                    }
                    return Ok(Outcome::Replaced(asset, msg, stamp));
                }
                ImportAudio(id) => {
                    let clip = clip.ok_or("Select a clip for the sound")?;
                    let sound = luma_io::audio::import(&dest)?;
                    if cancel.load(Ordering::Relaxed) {
                        return Err("Audio import cancelled".into());
                    }
                    let event = if let Some(id) = id {
                        let mut e = p
                            .rig(rig)?
                            .clip(clip)?
                            .events
                            .iter()
                            .find(|e| e.id == id)
                            .ok_or("Missing event")?
                            .clone();
                        e.audio = Some(sound);
                        e
                    } else {
                        Event {
                            id: KeyId::new(),
                            name: dest
                                .file_stem()
                                .and_then(|s| s.to_str())
                                .unwrap_or("sound")
                                .to_owned(),
                            tick,
                            audio: Some(sound),
                        }
                    };
                    let commands = crate::audio::edit(rig, clip, event.clone(), id.is_some());
                    return Ok(Outcome::Sound(commands, event.id));
                }
                SavePose | SaveSelection => {
                    if dest.extension().is_none_or(|ext| ext != "rigpose") {
                        return Err("Expected .rigpose".into());
                    }
                    let bytes = luma_document::pose::export_subset(
                        p.rig(rig)?,
                        clip,
                        tick,
                        selection.as_ref(),
                    )?;
                    luma_io::save_motion(&dest, &bytes)?;
                }
                LoadPose => {
                    let bytes = luma_io::read_motion(&dest)?;
                    let commands = luma_document::pose::import_blended(
                        p.rig(rig)?,
                        clip.ok_or("Select a clip first")?,
                        tick,
                        &bytes,
                        mix,
                    )?;
                    return Ok(Outcome::Pose(commands));
                }
                LoadMotion => {
                    let rig = p.rig(rig)?;
                    let bytes = luma_io::read_motion(&dest)?;
                    let file = dest
                        .file_name()
                        .and_then(|v| v.to_str())
                        .ok_or("Invalid motion filename")?;
                    let base = file
                        .split('.')
                        .next()
                        .filter(|part| !part.is_empty())
                        .unwrap_or("Motion");
                    let mut name = base.to_owned();
                    let mut n = 2;
                    while rig.clips.iter().any(|c| c.name == name) {
                        name = format!("{base} {n}");
                        n += 1;
                    }
                    let cmd = if file.to_lowercase().ends_with(".rigclip") {
                        library::import_clip_with_audio(
                            rig,
                            &bytes,
                            name,
                            luma_io::audio::from_pcm,
                        )?
                    } else {
                        library::import_preset(rig, &bytes, name)?
                    };
                    let id = match &cmd {
                        Command::AddClip { clip, .. } => clip.id,
                        Command::Generate { id, .. } => *id,
                        _ => return Err("Unexpected motion command".into()),
                    };
                    return Ok(Outcome::Motion(cmd, id));
                }
                SaveClip => {
                    if dest.extension().is_none_or(|ext| ext != "rigclip") {
                        return Err("Expected .rigclip".into());
                    }
                    let bytes = library::export_clip_with_audio(
                        p.rig(rig)?,
                        clip.ok_or("Select a clip")?,
                        luma_io::audio::from_pcm,
                    )?;
                    luma_io::save_motion(&dest, &bytes)?;
                }
                SavePreset(motion, duration, amplitude, options) => {
                    if !dest.to_string_lossy().ends_with(".rigpreset.json") {
                        return Err("Expected .rigpreset.json".into());
                    }
                    let bytes = library::export_recipe(motion, duration, amplitude, options)?;
                    luma_io::save_motion(&dest, &bytes)?;
                }
                Export => luma_io::export(&dest, &p)?,
                Sheet => {
                    let id = clip.ok_or("Select an animation first")?;
                    let count = (p.rig(rig)?.clip(id)?.duration / FRAME).clamp(1, 64) as u32;
                    luma_io::export_images_with_cancel(
                        &dest,
                        &p,
                        p.rig(rig)?,
                        id,
                        skin,
                        count,
                        256,
                        luma_io::Media::Sheet,
                        &cancel,
                    )?;
                }
                Frame => {
                    let pose = pose.ok_or("No preview")??;
                    luma_io::save_png(
                        &dest,
                        &luma_io::render(&p, &pose, luma_io::Camera::fit(&pose, 1024, 1024))?,
                    )?;
                }
                _ => return Err("Unknown operation".into()),
            }
            Ok(Outcome::Published)
        })();
        let _ = tx.send(result);
    });
    let w = win.clone();
    let shared = state.clone();
    glib::timeout_add_local(Duration::from_millis(50), move || {
        let result = match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
            Err(_) => Err("File worker stopped unexpectedly".to_string()),
            Ok(v) => v,
        };
        let mut s = shared.borrow_mut();
        s.job = None;
        s.refresh();
        s.action(|s| {
            match result? {
                Outcome::Loaded(p, rev) => crate::open_window(
                    &w.application().ok_or("Window closed")?,
                    p,
                    rev,
                    (req == Request::Open).then(|| path.clone()),
                    None,
                    req == Request::Recover,
                )?,
                Outcome::Replaced(asset, info, stamp) => {
                    if s.clip.is_some() || s.rig != rig {
                        return Err(
                            "Setup context changed during replacement. Retry in Setup.".into()
                        );
                    }
                    let id = asset.id;
                    s.doc
                        .apply(rev, &[Command::ReplaceAsset { asset }], false)?;
                    s.normalize();
                    s.sources
                        .insert(id, crate::sources::Source::new(&path, stamp));
                    s.changed_art.remove(&id);
                    s.status = info;
                }
                Outcome::Motion(cmd, id) => {
                    if s.rig != rig {
                        return Err("Skeleton changed during import".into());
                    }
                    s.doc.apply(rev, &[cmd], false)?;
                    s.select_clip(Some(id));
                    s.status = "Imported editable motion as a new clip".into();
                }
                Outcome::Sound(commands, id) => {
                    if s.rig != rig || s.clip != clip || !s.staged.is_empty() {
                        return Err("Animation changed during audio import".into());
                    }
                    s.doc.apply(rev, &commands, false)?;
                    s.normalize();
                    s.select_keys([id]);
                    s.status = "Audio linked to event".into();
                }
                Outcome::Pose(commands) => {
                    if commands.iter().any(
                        |c| matches!(c,Command::SetKey{bone,..} if s.view.locked.contains(bone)),
                    ) {
                        return Err("The pose includes locked bones".into());
                    }
                    if s.rig != rig || s.clip != clip || s.tick != tick || !s.staged.is_empty() {
                        return Err("Animation context changed during pose import".into());
                    }
                    s.doc.apply(rev, &commands, false)?;
                    s.normalize();
                    s.status = format!(
                        "Applied {} pose keys at frame {:.1}",
                        commands.len(),
                        s.timing.rate.frames(tick)
                    );
                }
                Outcome::Saved(snapshot) => {
                    crate::recovery::remember(&path);
                    if req == Request::SaveCopy {
                        s.status = format!("Saved a copy at revision {rev}");
                        return Ok(());
                    }
                    s.recovered = false;
                    s.doc.mark_saved_snapshot(snapshot)?;
                    s.file = Some(path.clone());
                    s.disk_revision = rev;
                    s.status = format!("Saved revision {rev} to {}", path.display());
                }
                Outcome::Published => {
                    s.status = format!("Exported revision {rev} to {}", path.display())
                }
            }
            Ok(())
        });
        glib::ControlFlow::Break
    });
}
