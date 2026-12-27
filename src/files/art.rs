//! Decode selected files on a worker. Only the reviewed commands can touch
//! the document, and they target the original selection and revision.
use super::*;
use crate::{session::State, sources::Stamp};
use luma_io::ArtLayer;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
};
mod review;
#[cfg(test)]
mod tests;

const PARTS: usize = 1024;
const VISITS: usize = 8192;
const BYTES: usize = 256 << 20;

#[derive(Clone, Copy, PartialEq)]
struct Context {
    project: ProjectId,
    revision: u64,
    rig: RigId,
    bone: BoneId,
}
impl Context {
    fn get(s: &State) -> Result<Self> {
        if s.clip.is_some() {
            return Err("Select Setup before importing artwork".into());
        }
        if s.job.is_some() || s.preview.is_some() || s.drag.is_some() || !s.staged.is_empty() {
            return Err("Finish the current operation before importing artwork".into());
        }
        if s.view.locked.contains(&s.bone) {
            return Err("Unlock the selected joint before attaching artwork".into());
        }
        Ok(Self {
            project: s.doc.project().id,
            revision: s.doc.revision(),
            rig: s.rig,
            bone: s.bone,
        })
    }
    fn check(self, s: &State) -> Result<()> {
        if self != Self::get(s)? {
            return Err("Project, revision or selection changed. Reopen the import.".into());
        }
        Ok(())
    }
}

struct Part {
    layer: ArtLayer,
    selected: bool,
    stamp: Stamp,
    path: Option<PathBuf>,
}
#[derive(Default)]
struct Batch {
    parts: Vec<Part>,
    warnings: Vec<String>,
}
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Slots,
    Bones,
    Sequence,
}

fn numbered(name: &str) -> Option<(&str, u64)> {
    let stem = name.rsplit_once('.')?.0;
    let prefix = stem.trim_end_matches(|ch: char| ch.is_ascii_digit());
    Some((prefix, stem[prefix.len()..].parse().ok()?))
}
fn check_cancel(flag: &AtomicBool) -> Result<()> {
    if flag.load(Ordering::Relaxed) {
        Err("Artwork import cancelled".into())
    } else {
        Ok(())
    }
}
fn collect(
    paths: Vec<PathBuf>,
    warnings: &mut Vec<String>,
    cancel: &AtomicBool,
) -> Result<Vec<(String, PathBuf)>> {
    if paths.len() > PARTS {
        return Err("Select at most 1,024 files".into());
    }
    let mut seen = BTreeSet::new();
    let mut files = vec![];
    let mut skipped = 0;
    let mut budget = VISITS;
    for root in paths {
        let base = root.parent().unwrap_or(Path::new(""));
        let mut work = vec![(root.as_path().to_owned(), 0usize)];
        while let Some((p, depth)) = work.pop() {
            check_cancel(cancel)?;
            let md = fs::symlink_metadata(&p).map_err(|e| format!("{} · {e}", p.display()))?;
            if md.is_dir() {
                if depth >= 32 {
                    return Err("Folder nesting exceeds 32 levels".into());
                }
                for item in fs::read_dir(&p).map_err(|e| format!("{} · {e}", p.display()))? {
                    budget = budget
                        .checked_sub(1)
                        .ok_or("Folder exceeds 8,192 entries. Select a smaller folder.")?;
                    let item = item.map_err(|e| e.to_string())?;
                    if item.file_name().as_encoded_bytes().starts_with(b".") {
                        skipped += 1;
                        continue;
                    }
                    work.push((item.path(), depth + 1));
                }
                continue;
            }
            let ext = p
                .extension()
                .and_then(|x| x.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if !md.is_file() || !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "psd") {
                if depth == 0 {
                    return Err(format!(
                        "Select a regular PNG, JPEG or PSD file. Cannot import {}",
                        p.display()
                    ));
                }
                skipped += 1;
                continue;
            }
            if !seen.insert(p.clone()) {
                skipped += 1;
                continue;
            }
            let name = p
                .strip_prefix(base)
                .unwrap_or(&p)
                .to_str()
                .ok_or("Use UTF-8 image paths")?
                .to_owned();
            files.push((name, p));
            if files.len() > PARTS {
                return Err("Select at most 1,024 image files".into());
            }
        }
    }
    if files.is_empty() {
        return Err("No supported artwork found".into());
    }
    if skipped > 0 {
        warnings.push(format!(
            "Skipped {skipped} hidden, duplicate, unsupported or non-regular entries."
        ));
    }
    files.sort_by_cached_key(|(name, path)| {
        let (prefix, n) = numbered(name).unwrap_or((name, 0));
        (prefix.to_lowercase(), n, name.clone(), path.clone())
    });
    Ok(files)
}

fn read(path: &Path, limit: usize) -> Result<(Vec<u8>, Stamp)> {
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let md = file.metadata().map_err(|e| e.to_string())?;
    if !md.is_file() || md.len() > limit as u64 {
        return Err("Expected a regular file within the size limit".into());
    }
    let mut bytes = vec![];
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 != md.len() {
        return Err("File size changed while reading".into());
    }
    let stamp = Stamp {
        modified: md.modified().ok(),
        digest: digest(&bytes),
    };
    Ok((bytes, stamp))
}
fn digest(bytes: &[u8]) -> String {
    glib::compute_checksum_for_data(glib::ChecksumType::Sha256, bytes)
        .expect("SHA-256 supported by GLib")
        .into()
}
pub(super) fn read_image(path: &Path) -> Result<(Asset, Stamp)> {
    let (bytes, stamp) = read(path, 80 << 20)?;
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("Use a UTF-8 filename")?;
    Ok((luma_io::import_image_bytes(&bytes, name)?, stamp))
}
fn clean(s: &str) -> String {
    let mut s = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>();
    if s.len() > 4000 {
        s.truncate(s.floor_char_boundary(4000));
    }
    if s.trim().is_empty() {
        "Artwork".into()
    } else {
        s
    }
}
pub(crate) fn unique(name: &str, used: &mut BTreeSet<String>) -> String {
    let base = clean(name);
    let mut name = base.clone();
    let mut n = 2;
    while !used.insert(name.to_lowercase()) {
        name = format!("{base} ({n})");
        n += 1;
    }
    name
}
fn load(paths: Vec<PathBuf>, existing: &[Asset], cancel: &AtomicBool) -> Result<Batch> {
    let mut batch = Batch::default();
    let files = collect(paths, &mut batch.warnings, cancel)?;
    let mut bytes = 0;
    let mut names = BTreeSet::new();
    let mut images = BTreeMap::new();
    let fingerprint = |a: &Asset| (a.width, a.height, digest(&a.pixels));
    for a in existing {
        check_cancel(cancel)?;
        bytes += a.pixels.len();
        names.insert(a.name.to_lowercase());
        images.insert(fingerprint(a), a.name.clone());
    }
    for (label, path) in files {
        check_cancel(cancel)?;
        let (layers, stamp, source) = if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("psd"))
        {
            let (data, stamp) =
                read(&path, luma_io::MAX_PSD_BYTES).map_err(|e| format!("{label} · {e}"))?;
            let mut psd = luma_io::import_psd_bytes(&data).map_err(|e| format!("{label} · {e}"))?;
            if psd.layers.is_empty() {
                return Err(format!("{label} contains no usable raster layers"));
            }
            batch
                .warnings
                .extend(psd.warnings.into_iter().map(|w| format!("{label} · {w}")));
            for layer in &mut psd.layers {
                layer.asset.name = format!("{label}/{}", layer.asset.name);
            }
            (psd.layers, stamp, None)
        } else {
            let (mut asset, stamp) = read_image(&path).map_err(|e| format!("{label} · {e}"))?;
            asset.name = label;
            (
                vec![ArtLayer {
                    asset,
                    center: [0., 0.],
                    visible: true,
                    opacity: 1.,
                    blend: Blend::Normal,
                }],
                stamp,
                Some(path),
            )
        };
        for mut layer in layers {
            check_cancel(cancel)?;
            if batch.parts.len() >= PARTS || existing.len() + batch.parts.len() >= 4096 {
                return Err("Import exceeds 1,024 parts or the project's 4,096 asset limit".into());
            }
            let a = &mut layer.asset;
            bytes += a.pixels.len();
            if bytes > BYTES {
                return Err("Decoded artwork exceeds 256 MiB. Select fewer files.".into());
            }
            let name = unique(&a.name, &mut names);
            if a.name != name {
                batch
                    .warnings
                    .push(format!("Renamed {} to {name}.", a.name));
            }
            a.name = name;
            if let Some(old) = images.insert(fingerprint(a), a.name.clone()) {
                batch.warnings.push(format!(
                    "{} has identical pixels to {old}. Each keeps a separate ID.",
                    a.name
                ));
            }
            batch.parts.push(Part {
                layer,
                selected: true,
                path: source.clone(),
                stamp: stamp.clone(),
            });
        }
    }
    Ok(batch)
}

impl Batch {
    fn selected(&self) -> impl Iterator<Item = &Part> {
        self.parts.iter().filter(|part| part.selected)
    }
    fn gaps(&self) -> Vec<String> {
        let mut groups = BTreeMap::<&str, BTreeSet<u64>>::new();
        for part in self.selected() {
            if let Some((prefix, n)) = numbered(&part.layer.asset.name) {
                groups.entry(prefix).or_default().insert(n);
            }
        }
        let mut gaps = vec![];
        for (prefix, set) in groups {
            for (a, b) in set.iter().zip(set.iter().skip(1)) {
                if b - a > 1 {
                    gaps.push(format!(
                        "{prefix} · missing frames {} through {}",
                        a + 1,
                        b - 1
                    ));
                }
            }
        }
        gaps
    }
    fn commands(&self, ctx: Context, r: &Rig, mode: Mode) -> Result<Vec<Command>> {
        let rig = ctx.rig;
        let mut slots = r.slots.iter().map(|s| s.name.to_lowercase()).collect();
        let mut bones = r.bones.iter().map(|s| s.name.to_lowercase()).collect();
        let mut commands = vec![];
        let first = self.selected().next().ok_or("Select at least one image")?;
        if mode == Mode::Sequence {
            let asset = &first.layer.asset;
            let name = unique(&format!("Sequence · {}", asset.name), &mut slots);
            // Import normally creates a region and slot. Keep those temporary
            // objects on a staging rig removed inside this same transaction.
            let definition = blank("Sequence staging").rigs.remove(0);
            let staging = definition.id;
            let root = definition.bones[0].id;
            commands.push(Command::AddRig { definition });
            let mut ids = vec![];
            for part in self.selected() {
                let a = &part.layer.asset;
                if part.path.is_none() || a.width != asset.width || a.height != asset.height {
                    return Err("Sequences need equally sized PNG or JPEG images".into());
                }
                ids.push(a.id);
                commands.push(Command::Import {
                    rig: staging,
                    bone: root,
                    asset: a.clone(),
                    slot: SlotId::new(),
                    attachment: AttachmentId::new(),
                });
            }
            if ids.len() < 2 {
                return Err("Select at least two sequence images".into());
            }
            commands.push(Command::RemoveRig { rig: staging });
            let slot = SlotId::new();
            let id = AttachmentId::new();
            commands.push(Command::PutSlot {
                rig,
                slot: Slot {
                    id: slot,
                    name: name.clone(),
                    bone: ctx.bone,
                    attachment: Some(id),
                    color: [1.; 4],
                    dark: [0.; 4],
                    blend: Blend::Normal,
                },
            });
            commands.push(Command::PutAttachment {
                rig,
                attachment: Attachment {
                    id,
                    slot,
                    name,
                    transform: Transform::default(),
                    shape: Shape::Sequence {
                        assets: ids,
                        width: asset.width.into(),
                        height: asset.height.into(),
                    },
                },
            });
            return Ok(commands);
        }
        for part in self.selected() {
            let layer = &part.layer;
            let asset = &layer.asset;
            let slot = SlotId::new();
            let id = AttachmentId::new();
            let name = unique(&asset.name, &mut slots);
            let mut owner = ctx.bone;
            let mut transform = Transform {
                x: layer.center[0],
                y: layer.center[1],
                ..Default::default()
            };
            if mode == Mode::Bones {
                owner = BoneId::new();
                let name = unique(asset.name.rsplit('/').next().unwrap_or(&name), &mut bones);
                commands.push(Command::AddBone {
                    rig,
                    bone: Bone {
                        id: owner,
                        parent: Some(ctx.bone),
                        name,
                        rest: transform,
                        length: asset.width as f64 / 2.,
                        inherit: Inherit::Full,
                        role: None,
                    },
                });
                transform = Transform::default();
            }
            commands.push(Command::Import {
                rig,
                bone: owner,
                asset: asset.clone(),
                slot,
                attachment: id,
            });
            // A regular centered image already has these defaults after Import.
            if name == asset.name
                && transform == Transform::default()
                && layer.visible
                && layer.opacity == 1.
                && layer.blend == Blend::Normal
            {
                continue;
            }
            commands.push(Command::PutAttachment {
                rig,
                attachment: Attachment {
                    id,
                    slot,
                    name: name.clone(),
                    transform,
                    shape: Shape::Region {
                        asset: asset.id,
                        width: asset.width.into(),
                        height: asset.height.into(),
                    },
                },
            });
            commands.push(Command::PutSlot {
                rig,
                slot: Slot {
                    id: slot,
                    name,
                    bone: owner,
                    attachment: layer.visible.then_some(id),
                    color: [1., 1., 1., layer.opacity],
                    dark: [0.; 4],
                    blend: layer.blend,
                },
            });
        }
        Ok(commands)
    }
    fn apply(&self, ctx: Context, s: &mut State, mode: Mode, watch: bool) -> Result<()> {
        ctx.check(s)?;
        let commands = self.commands(ctx, s.rig(), mode)?;
        s.apply(&commands)?;
        if watch {
            for part in self.selected() {
                if let Some(path) = &part.path {
                    let source = crate::sources::Source::new(path, part.stamp.clone());
                    s.sources.insert(part.layer.asset.id, source);
                }
            }
        }
        s.fit = true;
        s.status = format!("Imported {} images in one edit", self.selected().count());
        Ok(())
    }
}

pub(crate) fn start(win: &ApplicationWindow, shared: &Shared, paths: Vec<PathBuf>) {
    let mut s = shared.borrow_mut();
    let ctx = match Context::get(&s) {
        Ok(c) => c,
        Err(e) => {
            s.status = e;
            return;
        }
    };
    let existing = s.doc.project().assets.clone();
    let cancel = Arc::new(AtomicBool::new(false));
    s.job = Some(cancel.clone());
    s.status = "Reading artwork for review…".into();
    s.refresh();
    drop(s);
    let (tx, rx) = mpsc::channel();
    let stop = cancel.clone();
    std::thread::spawn(move || {
        let _ = tx.send(load(paths, &existing, &stop));
    });
    let weak = win.downgrade();
    let state = shared.clone();
    glib::timeout_add_local(Duration::from_millis(35), move || {
        let Some(win) = weak.upgrade() else {
            cancel.store(true, Ordering::Relaxed);
            return glib::ControlFlow::Break;
        };
        let result = match rx.try_recv() {
            Ok(batch) => batch,
            Err(mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
            Err(_) => Err("Artwork worker stopped".into()),
        };
        let mut s = state.borrow_mut();
        s.job = None;
        s.refresh();
        match result.and_then(|b| {
            check_cancel(&cancel)?;
            ctx.check(&s)?;
            Ok(b)
        }) {
            Ok(batch) => {
                s.status = format!("Review {} images before importing", batch.parts.len());
                drop(s);
                review::open(&win, &state, ctx, batch);
            }
            Err(e) => s.status = format!("Error   {e}"),
        }
        glib::ControlFlow::Break
    });
}

pub(super) fn choose(win: &ApplicationWindow, state: &Shared, folder: bool) {
    let original = Context::get(&state.borrow());
    let original = match original {
        Ok(c) => c,
        Err(e) => {
            state.borrow_mut().status = e;
            return;
        }
    };
    let dialog = gtk::FileDialog::new();
    let parent = win.clone();
    let state = state.clone();
    let begin = move |files: Option<Vec<PathBuf>>| {
        let guard = original.check(&state.borrow());
        match (guard, files) {
            (Ok(()), Some(files)) => start(&parent, &state, files),
            (Err(e), _) => state.borrow_mut().status = e,
            (_, None) => {
                state.borrow_mut().status = "Select local artwork files or a folder".into()
            }
        }
    };
    if folder {
        dialog.set_title("Import artwork from a folder and its subfolders");
        dialog.select_folder(Some(win), gio::Cancellable::NONE, move |result| {
            if let Ok(file) = result {
                begin(file.path().map(|p| vec![p]));
            }
        });
    } else {
        dialog.set_title("Select one or more PNG, JPEG or PSD files");
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("PNG, JPEG and layered PSD artwork"));
        for ext in ["png", "jpg", "jpeg", "psd"] {
            filter.add_suffix(ext);
        }
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        dialog.set_filters(Some(&filters));
        dialog.set_default_filter(Some(&filter));
        dialog.open_multiple(Some(win), gio::Cancellable::NONE, move |result| {
            if let Ok(items) = result {
                let paths = (0..items.n_items())
                    .map(|i| items.item(i)?.downcast::<gio::File>().ok()?.path())
                    .collect::<Option<Vec<_>>>();
                begin(paths);
            }
        });
    }
}
