#![cfg_attr(windows, windows_subsystem = "windows")]

mod accessibility;
mod appearance;
mod audio;
mod browser;
mod canvas;
mod constraints;
mod files;
mod mesh;
mod mesh_tools;
mod panels;
mod poses;
mod preview;
mod publishing;
mod recipes;
mod recovery;
mod renderer;
mod session;
mod shortcuts;
mod sources;
mod timing;
mod workspace;
use gtk::{
    Application, ApplicationWindow, Box as Panel,
    Orientation::{Horizontal, Vertical},
    gdk, gio, glib,
    prelude::*,
};
use luma_core::*;
use luma_document::{Command, blank, demo};
use panels::*;
use session::*;
use std::{cell::RefCell, path::PathBuf, rc::Rc, sync::atomic::Ordering, time::Duration};

type Shared = Rc<RefCell<State>>;

mod dock;
use dock::{Dock, Layout};
#[derive(Clone)]
enum LiveMode {
    #[cfg(target_os = "linux")]
    Private(PathBuf),
    Stdio,
}
fn main() -> glib::ExitCode {
    let mut project = None;
    let mut live = None;
    let mut empty = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                println!(
                    "luma-studio [PROJECT.rigproj | --new] [--live NEW_PRIVATE_DIRECTORY | --live-stdio]"
                );
                return glib::ExitCode::SUCCESS;
            }
            "--new" => empty = true,
            "--live-stdio" if live.is_none() => live = Some(LiveMode::Stdio),
            #[cfg(target_os = "linux")]
            "--live" if live.is_none() => match args.next() {
                Some(v) if !v.starts_with('-') => live = Some(LiveMode::Private(PathBuf::from(v))),
                _ => {
                    eprintln!("Missing session directory");
                    return glib::ExitCode::FAILURE;
                }
            },
            _ if !arg.starts_with('-') && project.is_none() => project = Some(PathBuf::from(arg)),
            _ => {
                eprintln!("Unknown argument {arg}");
                return glib::ExitCode::FAILURE;
            }
        }
    }
    if empty && project.is_some() {
        eprintln!("Choose either --new or a project path");
        return glib::ExitCode::FAILURE;
    }
    renderer::start();
    let app = Application::builder()
        .application_id("studio.luma.Animator")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();
    let failed = Rc::new(std::cell::Cell::new(false));
    let startup_failed = failed.clone();
    app.connect_activate(move |app| {
        if let Some(win) = app.active_window() {
            win.present();
            return;
        }
        style();
        let start = if let Some(p) = &project {
            luma_io::load(p)
        } else {
            Ok((if empty { blank("Untitled") } else { demo() }, 0))
        };
        if let Err(e) = start.and_then(|(p, v)| window(app, p, v, project.clone(), live.clone())) {
            eprintln!("Could not open Luma Studio: {e}");
            // A client waiting for initialize must see EOF on launch failure.
            // Never silently attach its grant to a fallback document.
            if matches!(live, Some(LiveMode::Stdio)) {
                startup_failed.set(true);
                app.quit();
                return;
            }
            let _ = window(app, blank("Untitled"), 0, None, None);
            gtk::AlertDialog::builder()
                .message("Could not open the requested document or session")
                .detail(e)
                .build()
                .show(app.active_window().as_ref());
        }
    });
    let result = app.run_with_args(&["luma-studio"]);
    if failed.get() {
        glib::ExitCode::FAILURE
    } else {
        result
    }
}

fn scroller(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .child(child)
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .build()
}
fn split(
    orientation: gtk::Orientation,
    a: &impl IsA<gtk::Widget>,
    b: &impl IsA<gtk::Widget>,
    position: i32,
) -> gtk::Paned {
    let pane = gtk::Paned::new(orientation);
    pane.set_start_child(Some(a));
    pane.set_end_child(Some(b));
    pane.set_position(position);
    pane.set_shrink_start_child(false);
    pane.set_shrink_end_child(false);
    pane
}
fn file_button(panel: &Panel, state: &Shared, label: &str, req: Request) -> gtk::Button {
    button(panel, state, label, move |s| {
        s.request = Some(req);
        Ok(())
    })
}
fn window(
    app: &Application,
    p: Project,
    rev: u64,
    path: Option<PathBuf>,
    live: Option<LiveMode>,
) -> Result<()> {
    open_window(app, p, rev, path, live, false)
}
fn open_window(
    app: &Application,
    p: Project,
    rev: u64,
    path: Option<PathBuf>,
    live: Option<LiveMode>,
    recovered: bool,
) -> Result<()> {
    let mut model = State::new(p, rev, path)?;
    model.recovered = recovered;
    if recovered {
        model.status = "Recovery copy opened. Save under a new name.".into()
    }
    model.view.recovery_interval = 120;
    if let Some(path) = model.file.as_deref() {
        recovery::remember(path)
    }
    let state = Rc::new(RefCell::new(model));
    #[cfg(any(target_os = "linux", windows))]
    let mut bridge = match &live {
        #[cfg(target_os = "linux")]
        Some(LiveMode::Private(dir)) => Some(luma_automation::LiveSession::start(dir)?),
        Some(LiveMode::Stdio) => Some(luma_automation::LiveSession::start_stdio()?),
        None => None,
    };
    #[cfg(not(any(target_os = "linux", windows)))]
    if live.is_some() {
        return Err("Live sessions currently require Linux or Windows".into());
    }
    let layout = Layout::load();
    let win = ApplicationWindow::builder()
        .application(app)
        .title("Luma Studio")
        .default_width(layout.width)
        .default_height(layout.height)
        .build();
    win.add_css_class("luma");
    let root = Panel::new(Vertical, 2);
    let header = row();
    header.add_css_class("toolbar");
    let logo = text("◈  LUMA");
    logo.set_ellipsize(gtk::pango::EllipsizeMode::None);
    logo.add_css_class("brand");
    header.append(&logo);
    for (name, req) in [
        ("New", Request::New),
        ("Open", Request::Open),
        ("Save", Request::Save),
        ("Save as", Request::SaveAs),
    ] {
        file_button(&header, &state, name, req);
    }
    recovery::projects(&win, &state, &header, app.windows().len() <= 1);
    let undo = button(&header, &state, "↶ Undo", |s| s.history(false));
    let redo = button(&header, &state, "↷ Redo", |s| s.history(true));
    let name = text("");
    name.set_xalign(0.5);
    pack(&header, &name);
    let import = file_button(&header, &state, "Import art", Request::Import);
    file_button(&header, &state, "PNG", Request::Frame);
    let sheet = file_button(&header, &state, "Sheet", Request::Sheet);
    file_button(&header, &state, "Bundle", Request::Export)
        .set_tooltip_text(Some("Export the full runtime package"));
    file_button(&header, &state, "Preview", Request::Preview);
    file_button(&header, &state, "Publish", Request::Publish).add_css_class("primary");
    root.append(&header);
    let left = column();
    left.add_css_class("sidebar");
    left.set_size_request(190, -1);
    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some("Find bones"));
    search.update_property(&[gtk::accessible::Property::Label(
        "Find bones by name or role",
    )]);
    let st = state.clone();
    search.connect_search_changed(move |i| {
        let mut s = st.borrow_mut();
        s.search = i.text().to_lowercase();
        s.rebuild = true;
    });
    left.append(&search);
    let tree = Panel::new(Vertical, 2);
    left.append(&scroller(&tree));
    let left_book = gtk::Notebook::new();
    let history = column();
    history.add_css_class("sidebar");
    left_book.append_page(&left, Some(&gtk::Label::new(Some("Rig"))));
    let browse_panel = browser::browser(&state);
    left_book.append_page(&browse_panel, Some(&text("Browse")));
    left_book.append_page(&scroller(&history), Some(&gtk::Label::new(Some("History"))));
    let right = column();
    right.add_css_class("sidebar");
    let props = scroller(&right);
    props.set_size_request(260, -1);
    let tabs = gtk::Notebook::new();
    let keys_panel = column();
    keys_panel.add_css_class("sidebar");
    let view_panel = column();
    view_panel.add_css_class("sidebar");
    tabs.append_page(&props, Some(&text("Inspector")));
    tabs.append_page(&scroller(&keys_panel), Some(&text("Keys")));
    tabs.append_page(&scroller(&view_panel), Some(&text("View")));
    let center = Panel::new(Vertical, 0);
    let tools = row();
    tools.add_css_class("toolbar");
    center.append(&tools);
    let area = gtk::DrawingArea::builder()
        .hexpand(true)
        .vexpand(true)
        .focusable(true)
        .content_width(280)
        .content_height(180)
        .build();
    center.append(&area);
    let middle = split(Horizontal, &center, &tabs, layout.middle);
    middle.set_resize_end_child(false);
    let workspace = split(Horizontal, &left_book, &middle, layout.left);
    workspace.set_resize_start_child(false);
    let bottom = Panel::new(Vertical, 0);
    let transport = row();
    transport.add_css_class("toolbar");
    bottom.append(&transport);
    let time = gtk::DrawingArea::builder()
        .hexpand(true)
        .vexpand(true)
        .content_height(115)
        .build();
    bottom.append(&time);
    let panes = split(Vertical, &workspace, &bottom, layout.timeline);
    panes.set_resize_end_child(false);
    panes.set_vexpand(true);
    root.append(&panes);
    let footer = row();
    footer.add_css_class("status");
    win.set_child(Some(&root));
    accessibility::regions(
        &win,
        &[
            (header.upcast_ref(), "File and export actions"),
            (left_book.upcast_ref(), "Left panel"),
            (tools.upcast_ref(), "Pose tools"),
            (area.upcast_ref(), "Rig viewport"),
            (tabs.upcast_ref(), "Right panel"),
            (transport.upcast_ref(), "Animation controls"),
            (time.upcast_ref(), "Animation timeline"),
            (footer.upcast_ref(), "Layout and status"),
        ],
    );
    let docks = Dock::new(&win, [left_book, tabs], [workspace, middle, panes], &layout);
    docks.menu(&win, &footer, &state);
    let status = gtk::Label::builder()
        .accessible_role(gtk::AccessibleRole::Status)
        .xalign(0.)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .build();
    pack(&footer, &status);
    let readout = text("");
    readout.set_ellipsize(gtk::pango::EllipsizeMode::None);
    readout.add_css_class("readout");
    footer.append(&readout);
    file_button(&footer, &state, "Open demo", Request::Demo);
    root.append(&footer);
    connect_input(&win, &state, &area, &time);
    let st = state.clone();
    win.connect_close_request(move |win| {
        docks.save(win);
        let s = st.borrow();
        if s.job.is_some() {
            gtk::AlertDialog::builder()
                .message("A file operation is still running")
                .detail("Wait for the job, or press Escape to cancel an import or sheet export.")
                .build()
                .show(Some(win));
            return glib::Propagation::Stop;
        }
        if !s.recovered && !s.doc.dirty() && s.staged.is_empty() {
            return glib::Propagation::Proceed;
        }
        let w = win.clone();
        let revision = s.doc.revision();
        let shared = st.clone();
        gtk::AlertDialog::builder()
            .message("Discard unsaved changes?")
            .detail("Choose Keep editing to save your work.")
            .buttons(["Keep editing", "Discard"])
            .cancel_button(0)
            .default_button(0)
            .build()
            .choose(Some(win), gio::Cancellable::NONE, move |choice| {
                if choice == Ok(1) && shared.borrow().doc.revision() == revision {
                    w.destroy()
                }
            });
        glib::Propagation::Stop
    });
    let weak = win.downgrade();
    let mut autobackup = recovery::Autosave::new();
    let mut live_active = live.is_some();
    glib::timeout_add_local(Duration::from_millis(16), move || {
        let Some(win) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        if !win.is_visible() {
            return glib::ControlFlow::Break;
        }
        let mut s = state.borrow_mut();
        #[cfg(any(target_os = "linux", windows))]
        let editing = s.view.marquee.is_some()
            || s.drag.is_some()
            || s.input.is_some()
            || s.preview.is_some()
            || !s.staged.is_empty();
        #[cfg(any(target_os = "linux", windows))]
        if let Some(b) = bridge.as_ref() {
            let (changed, view) = b.poll_with_view(&mut s.doc, editing);
            if changed {
                s.normalize();
                s.status = "Live session applied an edit".into();
            }
            if let Some(view) = view {
                if s.rig != view.rig {
                    s.rig = view.rig;
                    s.normalize();
                    s.fit = true;
                }
                s.select_clip(Some(view.clip));
                s.seek(view.tick);
                if view.play {
                    s.action(|s| s.play());
                }
            }
        }
        #[cfg(any(target_os = "linux", windows))]
        if bridge.as_ref().is_some_and(|b| b.is_closed()) {
            bridge.take();
            live_active = false;
            s.status = "Live session ended. Edits remain in this window.".into();
            s.redraw = true;
        }
        s.redraw |= renderer::poll();
        autobackup.poll(&mut s);
        sources::poll(&mut s);
        let req = s.request.take();
        s.advance();
        if let Err(e) = s.audio.reap() {
            s.status = e;
        }
        let rebuild = std::mem::take(&mut s.rebuild);
        let redraw = std::mem::take(&mut s.redraw);
        if rebuild || redraw {
            area.queue_draw();
            time.queue_draw();
            if !s.playing && (rebuild || time.has_focus()) {
                time.update_property(&[gtk::accessible::Property::Label(&accessibility::summary(
                    &s,
                ))]);
            }
            readout.set_text(&format!(
                "F {:05.1}    {:.3} s     r{}{}",
                s.timing.rate.frames(s.tick),
                s.tick as f64 / TICKS_PER_SECOND as f64,
                s.doc.revision(),
                if live_active { "    LIVE" } else { "" }
            ));
        }
        let msg = s.status.replace('\0', "");
        if status.text().as_str() != msg {
            status.set_text(&msg);
            status.set_tooltip_text(Some(&msg));
            if msg.starts_with("Error") {
                status.add_css_class("warn")
            } else {
                status.remove_css_class("warn")
            }
        }
        if rebuild || req.is_some() {
            let label = if s.job.is_some() {
                "Saving or processing…".into()
            } else {
                format!(
                    "{}{}",
                    s.file
                        .as_ref()
                        .and_then(|p| p.file_name()?.to_str())
                        .unwrap_or(&s.doc.project().name),
                    if s.recovered || s.doc.dirty() || !s.staged.is_empty() {
                        "  ●"
                    } else {
                        ""
                    }
                )
            };
            if name.text().as_str() != label {
                name.set_text(&label);
                win.set_title(Some(&format!("{label}  ·  Luma Studio")))
            }
        }
        if rebuild {
            undo.set_sensitive(s.doc.can_undo());
            redo.set_sensitive(s.doc.can_redo());
            import.set_sensitive(s.clip.is_none());
            sheet.set_sensitive(s.clip.is_some());
        }
        drop(s);
        if rebuild {
            hierarchy(&tree, &state);
            browser::refresh(&browse_panel, &state);
            dock::history(&history, &state, &state.borrow());
            inspector(&right, &state);
            timing::inspector(&keys_panel, &state, &state.borrow());
            clear(&view_panel);
            workspace::inspector(&view_panel, &state, &state.borrow());
            timing::playback(&view_panel, &state, &state.borrow());
            audio::panel(&keys_panel, &state, &state.borrow());
            toolbar(&tools, &transport, &state);
        }
        if let Some(req) = req {
            files::request(&win, &state, req)
        }
        glib::ControlFlow::Continue
    });
    win.present();
    Ok(())
}

fn toolbar(tools: &Panel, transport: &Panel, st: &Shared) {
    clear(tools);
    clear(transport);
    let s = st.borrow();
    let setup = button(tools, st, "Setup", |s| {
        s.select_clip(None);
        Ok(())
    });
    if s.clip.is_none() {
        setup.add_css_class("primary")
    }
    for (label, tool) in [
        ("Move", Tool::Move),
        ("Rotate", Tool::Rotate),
        ("Scale", Tool::Scale),
        ("Shear", Tool::Shear),
        (if s.clip.is_some() { "Deform" } else { "Mesh" }, Tool::Mesh),
        ("Weights", Tool::Paint),
    ] {
        if tool == Tool::Paint && s.clip.is_some() {
            continue;
        }
        let b = button(tools, st, label, move |s| {
            s.tool = tool;
            s.refresh();
            Ok(())
        });
        if matches!(tool, Tool::Scale | Tool::Shear) {
            b.set_tooltip_text(Some(
                "Select a joint and drag the X or Y handle. Alt adjusts in finer increments.",
            ))
        }
        if s.tool == tool {
            b.add_css_class("chosen")
        }
    }
    button(tools, st, "Fit", |s| {
        s.fit = true;
        s.redraw = true;
        Ok(())
    })
    .set_tooltip_text(Some("F   Frame all artwork"));
    for (label, on) in [("Grid", s.grid), ("Bones", s.bones), ("Ghosts", s.ghosts)] {
        let b = button(tools, st, label, move |s| {
            match label {
                "Grid" => s.grid = !s.grid,
                "Bones" => s.bones = !s.bones,
                _ => s.ghosts = !s.ghosts,
            }
            s.refresh();
            Ok(())
        });
        if on {
            b.add_css_class("chosen")
        }
        if label == "Ghosts" {
            b.set_sensitive(s.clip.is_some())
        }
    }
    let mut labels = vec!["Setup pose".to_string()];
    labels.extend(s.rig().clips.iter().map(|c| c.name.clone()));
    let i = s
        .rig()
        .clips
        .iter()
        .position(|c| Some(c.id) == s.clip)
        .map_or(0, |i| i + 1);
    choice(transport, st, "Active animation", &labels, i, |s, i| {
        let clip = s.rig().clips.get(i.wrapping_sub(1)).map(|c| c.id);
        s.select_clip(clip);
        Ok(())
    });
    button(transport, st, "+ Clip", |s| {
        let mut n = s.rig().clips.len() + 1;
        while s.rig().clips.iter().any(|c| c.name == format!("Clip {n}")) {
            n += 1
        }
        let clip = Clip::new(format!("Clip {n}"), TICKS_PER_SECOND);
        let id = clip.id;
        s.apply(&[Command::AddClip { rig: s.rig, clip }])?;
        s.select_clip(Some(id));
        Ok(())
    });
    if s.clip.is_none() {
        return;
    }
    button(transport, st, "|◀", |s| {
        s.seek(0);
        Ok(())
    })
    .set_tooltip_text(Some("First frame"));
    button(transport, st, "◀", |s| {
        s.frame_step(-1);
        Ok(())
    })
    .set_tooltip_text(Some("Previous frame"));
    button(
        transport,
        st,
        if s.playing { "Pause" } else { "▶ Play" },
        State::play,
    )
    .add_css_class("primary");
    button(transport, st, "▶", |s| {
        s.frame_step(1);
        Ok(())
    })
    .set_tooltip_text(Some("Next frame"));
    let b = button(transport, st, "Loop", |s| {
        s.looping = !s.looping;
        s.refresh();
        Ok(())
    });
    if s.looping {
        b.add_css_class("chosen")
    }
    button(transport, st, &format!("{}×", s.speed), |s| {
        s.speed = if s.speed == 1. {
            2.
        } else if s.speed == 2. {
            0.5
        } else {
            1.
        };
        s.refresh();
        Ok(())
    });
    let auto = button(transport, st, "Auto key", |s| {
        s.auto_key = !s.auto_key;
        s.refresh();
        Ok(())
    });
    if s.auto_key {
        auto.add_css_class("chosen")
    }
    button(transport, st, "◆ Key", State::insert).add_css_class("key");
    button(transport, st, "Delete key", State::delete_key)
        .set_sensitive(!s.selection_keys().is_empty() || s.active_key().is_some());
    button(
        transport,
        st,
        if s.graph { "Dope sheet" } else { "Graph" },
        |s| {
            s.graph = !s.graph;
            s.refresh();
            Ok(())
        },
    );
}

fn end_drag(s: &mut State, x: f64, y: f64) -> Result<()> {
    let shared_pivot = s.view.pivot_start.is_some();
    let result = s.drag_to(x, y, true);
    if result.is_err() {
        // Failed transforms must not discard earlier manual work. Shared
        // pivot gestures already restore the accepted pose on rejection.
        if !shared_pivot {
            if s.staged.is_empty() {
                s.cancel();
            } else {
                s.preview = None;
                s.change(&[], true, false)?;
            }
        }
        s.refresh();
    }
    result
}

fn connect_input(
    win: &ApplicationWindow,
    state: &Shared,
    area: &gtk::DrawingArea,
    time: &gtk::DrawingArea,
) {
    let st = state.clone();
    area.set_draw_func(move |_, c, w, h| {
        let mut s = st.borrow_mut();
        if let Err(e) = canvas::viewport(c, &mut s, w, h) {
            s.status = format!("Error   {e}")
        }
    });
    let st = state.clone();
    time.set_draw_func(move |_, c, w, h| canvas::timeline(c, &st.borrow(), w, h));
    workspace::picker::attach(area, state);
    accessibility::timeline(time, state);
    let drag = gtk::GestureDrag::new();
    drag.set_button(0);
    let st = state.clone();
    drag.connect_drag_begin(move |g, x, y| {
        if g.current_button() == 3 {
            g.set_state(gtk::EventSequenceState::Denied);
            return;
        }
        if let Some(w) = g.widget() {
            w.grab_focus();
        }
        let mods = g.current_event_state();
        st.borrow_mut().action(|s| {
            s.view.fine = mods.contains(gdk::ModifierType::ALT_MASK);
            s.view.modify = mods.contains(gdk::ModifierType::SHIFT_MASK);
            s.view.subtract = mods.contains(gdk::ModifierType::CONTROL_MASK);
            s.begin([x, y], g.current_button())
        });
    });
    let st = state.clone();
    drag.connect_drag_update(move |_, x, y| st.borrow_mut().action(|s| s.drag_to(x, y, false)));
    let st = state.clone();
    drag.connect_drag_end(move |_, x, y| st.borrow_mut().action(|s| end_drag(s, x, y)));
    area.add_controller(drag);
    let motion = gtk::EventControllerMotion::new();
    let st = state.clone();
    motion.connect_motion(move |_, x, y| {
        let mut s = st.borrow_mut();
        s.cursor = [x, y];
        if s.tool == Tool::Paint {
            s.redraw = true;
        }
    });
    area.add_controller(motion);
    for (widget, is_time) in [(area, false), (time, true)] {
        let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        let st = state.clone();
        scroll.connect_scroll(move |g, _, dy| {
            let mut s = st.borrow_mut();
            let mods = g.current_event_state();
            if is_time
                && (mods.contains(gdk::ModifierType::CONTROL_MASK)
                    || mods.contains(gdk::ModifierType::SHIFT_MASK))
            {
                if let Some(w) = g.widget() {
                    let pan = mods.contains(gdk::ModifierType::SHIFT_MASK);
                    let duration = s.clip().map_or(0, |c| c.duration);
                    let u = ((s.timing.pointer[0] - 156.) / (w.width() as f64 - 174.).max(1.))
                        .clamp(0., 1.);
                    s.timing.zoom(
                        duration,
                        u,
                        if pan { 1. } else { 1.25f64.powf(dy) },
                        if pan { dy * 0.12 } else { 0. },
                    );
                    s.redraw = true;
                }
            } else if is_time && s.graph {
                if mods.contains(gdk::ModifierType::ALT_MASK) {
                    s.timing.value_offset += dy * 0.05;
                } else {
                    s.timing.value_zoom =
                        (s.timing.value_zoom * 1.15_f64.powf(-dy)).clamp(0.05, 100.);
                }
                s.redraw = true;
            } else if is_time {
                let max = s.clip().map_or(0, |c| c.tracks.len().saturating_sub(1));
                s.offset = s
                    .offset
                    .saturating_add_signed(dy.signum() as isize)
                    .min(max);
                s.redraw = true;
            } else {
                s.zoom(dy)
            }
            glib::Propagation::Stop
        });
        widget.add_controller(scroll);
    }
    let cursor = gtk::EventControllerMotion::new();
    let st = state.clone();
    cursor.connect_motion(move |_, x, y| st.borrow_mut().timing.pointer = [x, y]);
    time.add_controller(cursor);
    let scrub = gtk::GestureDrag::new();
    let st = state.clone();
    scrub.connect_drag_begin(move |g, x, y| {
        if let Some(w) = g.widget() {
            w.grab_focus();
            let mods = g.current_event_state();
            st.borrow_mut()
                .action(|s| canvas::start_scrub(s, w.width(), w.height(), x, y, mods))
        }
    });
    let follow = |st: Shared, done| {
        move |g: &gtk::GestureDrag, dx: f64, dy: f64| {
            let origin = st.borrow().input.map(|d| d.start);
            if let (Some(w), Some([x, y])) = (g.widget(), origin) {
                st.borrow_mut().action(|s| {
                    canvas::scrub(s, w.width(), w.height(), x + dx, y + dy, false, done)
                })
            }
        }
    };
    scrub.connect_drag_update(follow(state.clone(), false));
    scrub.connect_drag_end(follow(state.clone(), true));
    time.add_controller(scrub);
    shortcuts::attach(win, state, Some(time));
    let drop = gtk::DropTarget::new(gio::File::static_type(), gdk::DragAction::COPY);
    drop.set_types(&[gdk::FileList::static_type(), gio::File::static_type()]);
    let st = state.clone();
    let weak = win.downgrade();
    drop.connect_drop(move |_, value, _, _| {
        let Some(w) = weak.upgrade() else {
            return false;
        };
        let paths = if let Ok(list) = value.get::<gdk::FileList>() {
            list.files()
                .iter()
                .map(|f| f.path())
                .collect::<Option<Vec<_>>>()
        } else {
            value
                .get::<gio::File>()
                .ok()
                .and_then(|f| f.path())
                .map(|p| vec![p])
        };
        if let Some(mut paths) = paths
            && !paths.is_empty()
        {
            if paths.len() > 1 {
                files::art::start(&w, &st, paths);
                return true;
            }
            let p = paths.remove(0);
            let req =
                if p.extension().is_some_and(|e| e == "rigproj") {
                    Request::Open
                } else if p.extension().and_then(|e| e.to_str()).is_some_and(|v| {
                    matches!(v.to_ascii_lowercase().as_str(), "wav" | "mp3" | "ogg")
                }) {
                    Request::ImportAudio(None)
                } else {
                    Request::Import
                };
            files::dispatch(&w, &st, req, p);
            true
        } else {
            false
        }
    });
    win.add_controller(drop);
}

#[cfg(test)]
mod tests;

fn style() {
    let css = gtk::CssProvider::new();
    css.load_from_data(include_str!("style.css"));
    gtk::style_context_add_provider_for_display(
        &gdk::Display::default().unwrap(),
        &css,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}
