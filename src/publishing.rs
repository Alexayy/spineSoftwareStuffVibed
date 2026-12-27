//! Desktop profile editor. The CLI and MCP workers consume the same versioned data.
use crate::Shared;
use gtk::{ApplicationWindow, Box as Panel, gio, glib, prelude::*};
use luma_core::{ClipId, Result, RigId, SkinId};
use luma_io::{ExportProfile, Media};
use std::{
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc,
    },
    time::Duration,
};

const FORMATS: [(&str, Option<Media>); 10] = [
    ("Runtime bundle", None),
    ("PNG sequence", Some(Media::Png)),
    ("JPEG sequence", Some(Media::Jpeg)),
    ("Sprite sheet", Some(Media::Sheet)),
    ("Packed frame atlas", Some(Media::Packed)),
    ("Animated PNG", Some(Media::Apng)),
    ("GIF", Some(Media::Gif)),
    ("Layered PSD", Some(Media::Psd)),
    ("MOV   /   RGBA PNG", Some(Media::Mov)),
    ("AVI   /   RGBA PNG", Some(Media::Avi)),
];
struct Form {
    name: gtk::Entry,
    format: gtk::DropDown,
    frames: gtk::Entry,
    size: gtk::Entry,
    quality: gtk::Entry,
    range: [gtk::Entry; 2],
    loops: gtk::Entry,
    preroll: gtk::Entry,
    sample: gtk::DropDown,
    last: gtk::CheckButton,
    audio: gtk::CheckButton,
    background: gtk::Entry,
    page: gtk::Entry,
    padding: gtk::Entry,
    extrusion: gtk::Entry,
    packing: [gtk::CheckButton; 3],
    selected: [gtk::CheckButton; 3],
    rig: RigId,
    clip: Option<ClipId>,
    skin: Option<SkinId>,
}
fn row(panel: &Panel, label: &str) -> Panel {
    let line = Panel::new(gtk::Orientation::Horizontal, 6);
    let title = gtk::Label::new(Some(label));
    title.set_width_chars(16);
    title.set_xalign(0.);
    line.append(&title);
    panel.append(&line);
    line
}
fn entry(panel: &Panel, hint: &str) -> gtk::Entry {
    let input = gtk::Entry::builder()
        .hexpand(true)
        .width_chars(7)
        .max_width_chars(24)
        .placeholder_text(hint)
        .build();
    input.update_property(&[gtk::accessible::Property::Label(hint)]);
    input.set_tooltip_text(Some(hint));
    panel.append(&input);
    input
}
fn toggle(panel: &Panel, label: &str) -> gtk::CheckButton {
    let button = gtk::CheckButton::with_label(label);
    panel.append(&button);
    button
}
impl Form {
    fn new(panel: &Panel, state: &Shared) -> Self {
        let s = state.borrow();
        let name = entry(&row(panel, "Profile name"), "Reusable preset name");
        let format = gtk::DropDown::from_strings(&FORMATS.map(|t| t.0));
        format.update_property(&[gtk::accessible::Property::Label("Export format")]);
        format.set_hexpand(true);
        row(panel, "Output").append(&format);
        let line = row(panel, "Use selection");
        let selected = ["Rig", "Clip", "Skin"].map(|name| toggle(&line, name));
        let line = row(panel, "Frames / side px");
        let frames = entry(&line, "Frame count");
        let size = entry(&line, "Square frame side in pixels");
        let line = row(panel, "Start / end ticks");
        let range = [entry(&line, "First tick"), entry(&line, "Clip end")];
        let last = toggle(&line, "Include end");
        let line = row(panel, "Supersampling");
        let sample = gtk::DropDown::from_strings(&["1×", "2×", "4×"]);
        sample.update_property(&[gtk::accessible::Property::Label("Supersampling")]);
        line.append(&sample);
        let background = entry(&line, "RRGGBBAA or transparent");
        let line = row(panel, "Plays / JPEG %");
        let loops = entry(&line, "0 repeats forever");
        let preroll = entry(
            &row(panel, "Physics preroll"),
            "Warm up with 0 to 16 complete clip cycles",
        );
        let quality = entry(&line, "JPEG quality from 1 to 100");
        let atlas = row(panel, "Page / pad / bleed");
        let page = entry(&atlas, "Auto side");
        let padding = entry(&atlas, "Border pixels per side");
        let extrusion = entry(&atlas, "Edge extrusion in pixels");
        let audio = toggle(&row(panel, "Event audio"), "Include sounds");
        let flags = row(panel, "Texture atlas");
        let packing = ["Trim", "Rotate", "Aliases"].map(|name| toggle(&flags, name));
        let f = Self {
            name,
            format: format.clone(),
            frames,
            size,
            quality,
            range,
            loops,
            preroll,
            sample,
            last,
            audio: audio.clone(),
            background,
            page,
            padding,
            extrusion,
            packing,
            selected,
            rig: s.rig,
            clip: s.clip,
            skin: s.skin,
        };
        let media_fields = [
            f.frames.clone(),
            f.preroll.clone(),
            f.size.clone(),
            f.range[0].clone(),
            f.range[1].clone(),
            f.background.clone(),
        ];
        let sample = f.sample.clone();
        let last = f.last.clone();
        let loops = f.loops.clone();
        let quality = f.quality.clone();
        let selection = f.selected.clone();
        let (clip, skin) = (s.clip.is_some(), s.skin.is_some());
        let update = move |drop: &gtk::DropDown| {
            let Some((_, media)) = FORMATS.get(drop.selected() as usize) else {
                return;
            };
            let pack = matches!(media, None | Some(Media::Packed));
            atlas.set_sensitive(pack);
            flags.set_sensitive(pack);
            for w in &media_fields {
                w.set_sensitive(media.is_some());
            }
            last.set_sensitive(media.is_some());
            audio.set_sensitive(matches!(media, None | Some(Media::Mov | Media::Avi)));
            sample.set_sensitive(media.is_some());
            loops.set_sensitive(matches!(media, Some(Media::Gif | Media::Apng)));
            quality.set_sensitive(*media == Some(Media::Jpeg));
            selection[1].set_sensitive(clip);
            selection[2].set_sensitive(skin);
        };
        update(&format);
        format.connect_selected_notify(update);
        f
    }
    fn fill(&self, p: &ExportProfile) -> Result<()> {
        if p.rig.is_some_and(|id| id != self.rig)
            || p.clip.is_some() && p.clip != self.clip
            || p.skin.is_some() && p.skin != self.skin
        {
            return Err(
                "This profile pins another selection. Select its rig, clip and skin first.".into(),
            );
        }
        self.name.set_text(&p.name);
        self.format.set_selected(
            FORMATS
                .iter()
                .position(|t| t.1 == p.media)
                .ok_or("Unsupported output")? as u32,
        );
        for (button, value) in
            self.selected
                .iter()
                .zip([p.rig.is_some(), p.clip.is_some(), p.skin.is_some()])
        {
            button.set_active(value);
        }
        self.frames.set_text(&p.frames.to_string());
        self.preroll.set_text(&p.preroll_cycles.to_string());
        self.size.set_text(&p.size.to_string());
        self.quality.set_text(&p.jpeg_quality.to_string());
        self.range[0].set_text(&p.start_tick.to_string());
        self.range[1].set_text(&p.end_tick.map(|v| v.to_string()).unwrap_or_default());
        self.last.set_active(p.include_last);
        self.audio.set_active(p.audio);
        self.loops.set_text(&p.loops.to_string());
        self.sample.set_selected(p.supersample.trailing_zeros());
        self.background.set_text(
            &p.background
                .map(|c| c.map(|v| format!("{v:02X}")).join(""))
                .unwrap_or_default(),
        );
        self.page
            .set_text(&p.page_size.map(|v| v.to_string()).unwrap_or_default());
        self.padding.set_text(&p.padding.to_string());
        self.extrusion.set_text(&p.extrusion.to_string());
        for (button, value) in self.packing.iter().zip([p.trim, p.rotate, p.aliases]) {
            button.set_active(value);
        }
        Ok(())
    }
    fn read(&self) -> Result<ExportProfile> {
        fn num<T: std::str::FromStr>(entry: &gtk::Entry) -> Result<T> {
            entry.text().trim().parse().map_err(|_| {
                format!(
                    "Invalid number for {}",
                    entry.placeholder_text().unwrap_or_default()
                )
            })
        }
        let mut p = ExportProfile::runtime(None);
        p.name = self.name.text().trim().into();
        p.media = FORMATS
            .get(self.format.selected() as usize)
            .ok_or("Choose output")?
            .1;
        if self.selected[0].is_active() {
            p.rig = Some(self.rig);
        }
        if self.selected[1].is_active() {
            p.clip = self.clip;
        }
        if self.selected[2].is_active() {
            p.skin = self.skin;
        }
        p.frames = num(&self.frames)?;
        if p.media.is_some() {
            p.preroll_cycles = num(&self.preroll)?;
        }
        p.size = num(&self.size)?;
        p.start_tick = num(&self.range[0])?;
        if !self.range[1].text().trim().is_empty() {
            p.end_tick = Some(num(&self.range[1])?);
        }
        p.include_last = self.last.is_active();
        p.audio = self.audio.is_sensitive() && self.audio.is_active();
        p.jpeg_quality = num(&self.quality)?;
        p.loops = num(&self.loops)?;
        p.supersample = 1 << self.sample.selected().min(2);
        let bg = self.background.text();
        let bg = bg.trim().trim_start_matches('#');
        if !bg.is_empty() {
            if bg.len() != 8 {
                return Err("Use eight hexadecimal digits for RRGGBBAA".into());
            }
            p.background = Some(
                u32::from_str_radix(bg, 16)
                    .map_err(|_| "Invalid RRGGBBAA")?
                    .to_be_bytes(),
            );
        }
        if !self.page.text().trim().is_empty() {
            p.page_size = Some(num(&self.page)?);
        }
        p.padding = num(&self.padding)?;
        p.extrusion = num(&self.extrusion)?;
        [p.trim, p.rotate, p.aliases] = self.packing.each_ref().map(|b| b.is_active());
        p.validate()?;
        Ok(p)
    }
}

pub fn open(win: &ApplicationWindow, state: &Shared) {
    if let Some((dialog, _)) = dialog(win, state) {
        dialog.present();
    }
}

fn dialog(win: &ApplicationWindow, state: &Shared) -> Option<(gtk::Window, Rc<Form>)> {
    let mut initial = ExportProfile::runtime(None);
    {
        let mut s = state.borrow_mut();
        if s.job.is_some() || !s.staged.is_empty() {
            s.status =
                "Finish the active operation or key the pending pose before exporting".into();
            return None;
        }
        s.playing = false;
        s.refresh();
        if let Some(c) = s.clip() {
            initial = ExportProfile::images(
                Media::Apng,
                (c.duration / luma_core::FRAME).clamp(1, 256) as u32,
                256,
            );
            initial.rig = Some(s.rig);
            initial.clip = s.clip;
            initial.skin = s.skin;
            initial.name = "Animation".into();
        }
    }
    let dialog = gtk::Window::builder()
        .title("Publish   /   Luma Studio")
        .transient_for(win)
        .modal(true)
        .default_width(520)
        .default_height(590)
        .destroy_with_parent(true)
        .build();
    dialog.add_css_class("luma");
    let root = Panel::new(gtk::Orientation::Vertical, 9);
    root.add_css_class("sidebar");
    let form = Rc::new(Form::new(&root, state));
    form.fill(&initial)
        .expect("Initial selection matches the active rig");
    let info = gtk::Label::new(Some(
        "Unchecked selections use the first rig, first clip and base skin for images. Runtime export keeps all unchecked items. 120,000 ticks = 1 s.",
    ));
    info.set_wrap(true);
    info.set_xalign(0.);
    info.set_max_width_chars(54);
    root.append(&info);
    let actions = Panel::new(gtk::Orientation::Horizontal, 6);
    root.append(&actions);
    for (action, label) in ["Load preset", "Save preset", "Publish…"]
        .into_iter()
        .enumerate()
    {
        let button = gtk::Button::with_label(label);
        button.set_hexpand(true);
        if action == 2 {
            button.add_css_class("primary");
        }
        actions.append(&button);
        let weak = dialog.downgrade();
        let form = form.clone();
        let info = info.clone();
        let state = state.clone();
        button.connect_clicked(move |_| {
            let Some(dialog) = weak.upgrade() else { return };
            let file = gtk::FileDialog::new();
            if action == 0 {
                file.set_title("Load a .rigexport.json preset");
                let form = form.clone();
                let info = info.clone();
                file.open(Some(&dialog), gio::Cancellable::NONE, move |result| {
                    if let Ok(file) = result
                        && let Some(path) = file.path()
                    {
                        match luma_io::load_profile(&path).and_then(|p| form.fill(&p)) {
                            Ok(()) => info
                                .set_text("Preset loaded. Check the selection before publishing."),
                            Err(e) => info.set_text(&e),
                        }
                    }
                });
                return;
            }
            let p = match form.read() {
                Ok(p) => p,
                Err(e) => {
                    info.set_text(&e);
                    return;
                }
            };
            if action == 1 {
                file.set_title("Save a new preset");
                file.set_initial_name(Some("export.rigexport.json"));
            } else {
                file.set_title("Choose a new output directory name");
                file.set_initial_name(Some("published"));
            }
            let state = state.clone();
            let info = info.clone();
            let weak = dialog.downgrade();
            file.save(Some(&dialog), gio::Cancellable::NONE, move |result| {
                if let Ok(file) = result
                    && let Some(path) = file.path()
                {
                    if action == 1 {
                        match luma_io::save_profile(&path, &p) {
                            Ok(()) => info.set_text("Saved export preset"),
                            Err(e) => info.set_text(&e),
                        }
                    } else {
                        if let Some(w) = weak.upgrade() {
                            w.close();
                        }
                        launch(&state, path, p);
                    }
                }
            });
        });
    }
    let import = gtk::Button::with_label("Import exported skeleton JSON…");
    import.set_tooltip_text(Some(
        "3.8.x, 4.1.x and 4.2.x subsets • place each texture PNG next to the JSON",
    ));
    root.append(&import);
    let weak = dialog.downgrade();
    let owner = win.downgrade();
    let session = state.clone();
    import.connect_clicked(move |_| {
        let (Some(panel), Some(owner)) = (weak.upgrade(), owner.upgrade()) else {
            return;
        };
        let dialog = gtk::FileDialog::new();
        dialog.set_title("Choose exported JSON with adjacent PNG textures");
        let weak = panel.downgrade();
        let session = session.clone();
        dialog.open(Some(&panel), gio::Cancellable::NONE, move |result| {
            if let Ok(file) = result
                && let Some(path) = file.path()
            {
                if let Some(panel) = weak.upgrade() {
                    panel.close();
                }
                preview_import(&owner, &session, path);
            }
        });
    });
    dialog.set_child(Some(&gtk::ScrolledWindow::builder().child(&root).build()));
    Some((dialog, form))
}

fn launch(state: &Shared, path: PathBuf, profile: ExportProfile) {
    let mut s = state.borrow_mut();
    if s.job.is_some() {
        s.status = "Another file operation is active".into();
        return;
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let project = s.doc.project().clone();
    let revision = s.doc.revision();
    s.job = Some(cancel.clone());
    s.status = format!("Publishing revision {revision}. Escape cancels.");
    s.refresh();
    drop(s);
    let (send, recv) = mpsc::channel();
    let rendered = Arc::new(AtomicU32::new(0));
    let counter = rendered.clone();
    let total = profile.media.map(|_| profile.frames);
    std::thread::spawn(move || {
        let result = luma_io::export_profile_tracked(&path, &project, &profile, &cancel, &counter)
            .map(|()| format!("Published revision {revision} to {}", path.display()));
        let _ = send.send(result);
    });
    let state = state.clone();
    let mut previous = 0;
    glib::timeout_add_local(Duration::from_millis(50), move || {
        let result = match recv.try_recv() {
            Ok(v) => v,
            Err(mpsc::TryRecvError::Empty) => {
                let n = rendered.load(Ordering::Relaxed);
                if let Some(count) = total
                    && previous != n
                {
                    let mut s = state.borrow_mut();
                    s.status = format!(
                        "Publishing revision {revision}. Rendered {n} of {count} frames. Escape cancels."
                    );
                    s.refresh();
                    previous = n;
                }
                return glib::ControlFlow::Continue;
            }
            Err(_) => Err("Export worker stopped unexpectedly".into()),
        };
        let mut s = state.borrow_mut();
        s.job = None;
        s.status = result.unwrap_or_else(|e| format!("Error   {e}"));
        s.refresh();
        glib::ControlFlow::Break
    });
}

fn preview_import(win: &ApplicationWindow, state: &Shared, path: PathBuf) {
    let mut s = state.borrow_mut();
    if s.job.is_some() {
        s.status = "Finish the active operation first".into();
        return;
    }
    let cancel = Arc::new(AtomicBool::new(false));
    s.job = Some(cancel.clone());
    s.status = "Reading exported skeleton and adjacent textures…".into();
    s.refresh();
    drop(s);
    let (send, recv) = mpsc::channel();
    std::thread::spawn(move || {
        let parent = path.parent().unwrap_or(std::path::Path::new("."));
        let _ = send.send(luma_io::import_skeleton(&path, parent));
    });
    let state = state.clone();
    let win = win.clone();
    glib::timeout_add_local(Duration::from_millis(50), move || {
        let result = match recv.try_recv() {
            Ok(v) => v,
            Err(mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
            Err(_) => Err("Import worker stopped unexpectedly".into()),
        };
        let mut s = state.borrow_mut();
        s.job = None;
        s.refresh();
        s.status.clear();
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            s.status = "Import cancelled".into();
            return glib::ControlFlow::Break;
        }
        match result {
            Err(e) => s.status = format!("Error   {e}"),
            Ok(converted) => {
                let r = converted.report;
                let detail = format!(
                    "Source {}  •  {} bones, {} slots, {} attachments, {} clips, {} textures.\n\n{}\n\nSave the new document as a .rigproj to keep it.",
                    r.source_version,
                    r.bones,
                    r.slots,
                    r.attachments,
                    r.clips,
                    r.assets,
                    r.warnings.join("\n")
                );
                let app = win.application();
                let shared = state.clone();
                gtk::AlertDialog::builder()
                    .message("Open the converted skeleton in a new window?")
                    .detail(detail)
                    .buttons(["Cancel", "Open copy"])
                    .default_button(0)
                    .cancel_button(0)
                    .build()
                    .choose(Some(&win), gio::Cancellable::NONE, move |response| {
                        if response == Ok(1)
                            && let Some(app) = app
                            && let Err(e) = crate::window(&app, converted.project, 0, None, None)
                        {
                            shared.borrow_mut().status = format!("Error   {e}");
                        }
                    });
            }
        }
        glib::ControlFlow::Break
    });
}

#[cfg(test)]
pub(crate) fn native_actions(
    win: &ApplicationWindow,
    state: &Shared,
    dir: &std::path::Path,
    pump: fn(),
) {
    let (dialog, form) = dialog(win, state).unwrap();
    dialog.present();
    pump();
    let mut initial = form.read().unwrap();
    assert_eq!(initial.media, Some(Media::Apng));
    assert_eq!(initial.clip, state.borrow().clip);
    assert!(form.loops.is_sensitive() && !form.quality.is_sensitive());
    for (index, (_, media)) in FORMATS.iter().enumerate() {
        form.format.set_selected(index as u32);
        assert_eq!(form.read().unwrap().media, *media);
        assert_eq!(form.quality.is_sensitive(), *media == Some(Media::Jpeg));
        assert_eq!(
            form.page.is_sensitive(),
            matches!(media, None | Some(Media::Packed))
        );
    }
    form.background.set_text("invalid");
    assert!(form.read().is_err());
    initial.background = Some([3, 5, 7, 100]);
    initial.supersample = 2;
    initial.frames = 3;
    initial.preroll_cycles = 2;
    initial.size = 48;
    initial.include_last = true;
    let preset = dir.join("native.rigexport.json");
    luma_io::save_profile(&preset, &initial).unwrap();
    form.fill(&luma_io::load_profile(&preset).unwrap()).unwrap();
    assert_eq!(form.read().unwrap(), initial);
    let dest = dir.join("published");
    launch(state, dest.clone(), form.read().unwrap());
    dialog.close();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while state.borrow().job.is_some() {
        assert!(std::time::Instant::now() < deadline, "Publisher timed out");
        pump();
    }
    let s = state.borrow();
    assert!(s.status.starts_with("Published revision"), "{}", s.status);
    assert!(dest.join("animation.png").is_file());
    assert_eq!(
        luma_io::load_profile(&dest.join("profile.rigexport.json")).unwrap(),
        initial
    );
}
